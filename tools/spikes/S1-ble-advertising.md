# S1 — BLE advertising: Linux-side notes

- **Status:** complete on both sides (2026-12-07) — only the exact extended-advertising ceiling
  (≥ 100 B measured) and non-Huawei phones remain; decision recorded in
  [ADR-0006](../../docs/adr/0006-ble-discovery-advertisement.md)
- **Date:** 2026-12-06
- **Hardware:** dev laptop adapter `F4:8C:50:9F:86:47` (`hci0`), BlueZ on Fedora-class host

Question (PLAN.md §0.2): what can a Linux advertiser and an Android advertiser carry, how reliably
does each side see the other, and what payload size/format is practical (legacy vs extended
advertising)?

Tool: [`../ble-probe`](../ble-probe/README.md) — `scan` writes JSONL captures, `advertise`
registers a BlueZ LE advertisement through `bluer`.

## What the controller reports

`busctl introspect org.bluez /org/bluez/hci0 org.bluez.LEAdvertisingManager1`:

| Property | Value |
|---|---|
| `MaxAdvLen` | 31 bytes |
| `MaxScnRspLen` | 31 bytes |
| `SupportedInstances` | 5 |
| `SupportedIncludes` | `appearance`, `local-name` |
| `SupportedCapabilities` | only the two lengths above — no extended-advertising advertisement of support |

So this adapter is a **legacy advertising** device as far as BlueZ exposes it; extended advertising
was not available to test.

## Measured payload limits (Linux advertiser)

Commands: `ble-probe advertise --uuid 6d2f9c1e-…-8a7b6c5d4e3f --data <n bytes> --duration 1`,
repeating with growing payloads until registration failed.

| Layout | Bytes used | Registers? |
|---|---|---|
| Service UUIDs list only (3 flags + 18 UUID) | 21 | yes |
| UUID list **+** service data for the same UUID, 1 byte of data | 40 | no |
| Service data only (3 flags + 18 UUID + *n* data) | 21 + *n* | yes for *n* ≤ 10 |

Failures show up as `Failed to register advertisement`, with `bluetoothd` logging
`src/advertising.c:add_client_complete() Failed to add advertisement: Invalid Parameters (0x0d)` —
i.e. the kernel rejects the payload, BlueZ does not silently truncate or move it to the scan
response.

**Ceiling with a 128-bit UUID: 10 bytes of service data.** 11 bytes fails.

Implication for the protocol (to settle in the spec phase, not here): a 128-bit UUID plus a
non-trivial payload does not fit a legacy advertisement if the UUID is listed twice. The choices are
a 16-bit UUID (4 bytes of air time), putting the payload in the scan response, or extended
advertising where the controller supports it. Nothing about the Qurb UUID or payload format has
been decided by this spike.

## Measured scanning (Linux scanner)

`ble-probe scan --duration 8`, then `--duration 6` with duplicate reporting enabled:

- Records are emitted for real advertisements, including service data and manufacturer data, e.g.
  `IK-W152` at −94 dBm with `service_data: {"0000feea-…": "4c505103040011"}` and
  `manufacturer_data: {"0xf0ef": "d2008eee7649"}`.
- BlueZ's cached devices appear once with `rssi: null`; they are not currently in range and must not
  be counted as detections.
- No `property_changed` lines were captured here. The only live advertiser was a weak (−94 dBm),
  slow advertiser, and `bluetoothctl scan on` reported the same volume, so this is the environment,
  not the probe. Repeat-detection and latency numbers still need a cooperating advertiser.

## Cross-device runs (Huawei P10, Android 10 / SDK 29)

Phone: Huawei P10 `AQM-LX1`, build `AQM-L21A 12.0.0.239(C185E5R4P1)`, Android 10 (SDK 29). Adapter
capabilities as reported by the app with Bluetooth **on**:

```
adapter=true enabled=true advertiser=true isMultipleAdvertisementSupported=true
isLeExtendedAdvertisingSupported=true isLe2MPhySupported=true isLeCodedPhySupported=false
```

### (a) Android advertiser payload ceiling — layout 1, service data key

Grown one byte at a time, restarting the app each time, `TX power level` off, connectable on:

| Mode | Bytes accepted | First failure |
|---|---|---|
| Legacy | **10** | 11 B → `ADVERTISE_FAILED_DATA_TOO_LARGE (code 1)` |
| Extended | **≥ 100** | not reached: at 200 and 400 requested bytes the app started with `payload=100 B`, i.e. its own input path stopped growing |

So the 10-byte budget that ADR-0006 set from the Linux measurement is the same number on Android's
legacy advertiser: a 128-bit UUID in the service-data field leaves 10 payload bytes on both ends.
Extended advertising is available on this phone and carries at least 100 bytes.

### (b) Does Android receive the full service data of a BlueZ advertisement?

Linux: `ble-probe advertise --uuid 6d2f9c1e-… --data 0102030405060708090a` (10 bytes, layout 1).
Phone, unfiltered scan:

```json
{"event":"device_added","address":"F4:8C:50:9F:86:47","uuids":[],
 "service_data":{"6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f":"0102030405060708090a"},
 "rssi":-52,"tx_power":null}
```

The full 10 bytes arrive, keyed by the UUID, with the UUID **absent from the service-UUID list** —
exactly the layout ADR-0006 chose. Nothing is truncated and no `tx_power` is invented.

### (c) Discovery rate in both directions

| Direction | Settings | Records | Inter-arrival |
|---|---|---|---|
| Linux → Android | BlueZ `advertise` (defaults), Android unfiltered scan 43 s | 9 | median **3 859 ms**, min 1 264, max 8 987 |
| Android → Linux | phone legacy, low-latency, connectable, 1-byte payload; `ble-probe scan --uuid` 20 s | 144 | median **105.6 ms**, min 2.1, max 521.5 |

The asymmetry is large and matters for discovery UX: a BlueZ advertisement reaches an Android
scanner a few times per ten seconds, while an Android low-latency advertisement reaches BlueZ ~10
times per second. Clock caveat: only intervals *within* one capture are meaningful; the two devices'
clocks are not synchronised.

### (d) Screen-off behaviour

Both directions, 20–35 s windows, with `mWakefulness` checked either side of the transition:

| Direction | Screen on | Screen off |
|---|---|---|
| **Phone advertising → laptop scanning** | 120 records / 15 s (8.0/s, median gap 104.8 ms) | **246 records / 29.9 s (8.2/s, median gap 103.9 ms)** — no change |
| **Phone scanning ← laptop advertising** | 3 records in the 12 s before sleep; 5 records in the 15 s after wake | **0 records in 35 s asleep** |

Advertising survives the screen going off; **scanning does not**. The scan was started in the
foreground, the screen turned off, the phone received nothing for the whole 35 s even though a
BlueZ advertiser was running at full rate, and it resumed immediately on wake. This is spike S6 in
miniature and settles a design assumption: a receiver that must hear a peer while the phone is in a
pocket needs a **foreground service** (PLAN.md Phase 5), because a plain foreground activity is not
enough on this Android 10 / EMUI 12 device.

### (e) Filter matrix — the important one

Every row is one scan start of 20 s against a Linux advertiser, with the phone's filter mode verified
from the `scan_started` line (a mis-tapped radio shows up as `Unfiltered`, which invalidated one run
and had to be repeated):

| Linux advertisement | Phone filter | Device records | Verdict |
|---|---|---|---|
| Layout 2 — UUID in the service-UUID list, no payload | `setServiceUuid` | 4 | **matches** |
| Layout 2 | `setServiceData` `0102`, no mask | 0 | no match (no service data present) |
| Layout 1 — UUID as service-data key, payload `0102` | `setServiceUuid` | 0 | **misses** |
| Layout 1 | `setServiceData` `0102`, no mask | 4 | **matches** |
| Layout 1 | `setServiceData` `01`, mask `ff` | 3 | **matches** (prefix + mask) |
| Layout 1 | `setServiceData` `ffff` | 0 | no match (deliberate mismatch) |

The consequence for Qurb: a scanner that wants to find a peer whose advertisement *carries data* must
filter on **service data** (or scan unfiltered and match in code); a service-UUID filter silently finds
nothing. A scanner that also wants to find the payload-less "presence" form needs both — which is the
honest cost of ADR-0006 decision 2 ("receivers accept both forms"): one `ScanFilter` set can cover
both (`setServiceUuid` **and** `setServiceData` are OR'ed by Android when both are added), or the
receiver scans unfiltered.

Also confirmed here: the Linux scanner reports a layout-1 advertisement with the UUID *absent* from
its own service-UUID list when the scan record is read on Android (`uuids: []`), so the two platforms
agree on the wire and differ only in how BlueZ aggregates `Device1.UUIDs`.

**Re-check after the scanner change.** The app now always calls the `startScan(filters, settings,
callback)` overload, passing an empty list for `Unfiltered` (an empty list means "report everything";
the settings still apply). A clean rebuild — `./gradlew clean assembleDebug`, APK
`c19e6894…` vs `4a108d85…` before — re-ran three rows with the filter mode read back from
`scan_started`: `Unfiltered` against layout 1 → 5 records, `setServiceData` `0102` against layout 1 →
3, `setServiceUuid` against layout 2 → 3, all matching the laptop's own advertiser, no `scan_failed`.
Behaviour is identical to the previous binary, so the table above stands for this build.

This machine had no JDK on `PATH`: the build used Temurin 17 unpacked to `/tmp/qurb-jdk/jdk` as
`JAVA_HOME`, an untracked `local.properties` with `sdk.dir=/home/agamy/android-sdk`, and
`ANDROID_HOME` pointed at the same SDK.

### (f) Device information

Recorded in [`docs/device-matrix.md`](../../docs/device-matrix.md) §2.

## Operational quirks observed on the phone

Worth keeping: they will bite the real app too.

1. **Capability reads with Bluetooth off lie.** With the adapter off the Advertise tab reported
   `isLeExtendedAdvertisingSupported=false` and `isMultipleAdvertisementSupported=false`; with
   Bluetooth on, both are `true`. Qurb must read capabilities only when the adapter is on, and must
   re-read them after the adapter state changes.
2. **A stale adapter reference breaks scanning.** The app was launched while Bluetooth was off; after
   enabling Bluetooth its `adapter.bluetoothLeScanner` was still null and the scan failed with
   `no BluetoothLeScanner on this device` until the app was restarted. Whatever Qurb does, it must
   re-acquire the scanner/advertiser after `STATE_ON`, not cache it across an off/on cycle.
3. **EMUI cannot be scripted into turning Bluetooth on.** `svc bluetooth enable` was killed (exit
   137) and `cmd bluetooth_manager enable` does not exist; `am broadcast
   REQUEST_ENABLE` returned result 0 and changed nothing. The toggle has to be pressed by a human.
4. **`ble-probe`'s `uuids` field is not a faithful AD service-UUID list for remote devices.** A phone
   advertising layout 1 appeared with the UUID *both* in `uuids` and as the service-data key, while
   the same layout seen from Android showed `uuids: []`. BlueZ's `Device1.UUIDs` aggregates what it
   has learned, so `uuids` must not be used to infer the advertisement layout; `service_data` is the
   reliable signal.
5. **One capture file per app run, appended across scans.** Runs are separated only by restarting
   the app, so intervals must be computed inside a single `scan_started` … `scan_stopped` window.

## Runs, as executed

```sh
# Linux side, 10-byte payload for 60 s
cargo run -p ble-probe -- advertise --uuid 6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f \
  --data 0102030405060708090a --duration 60

# Phone side: adb install -r app-debug.apk, bluetooth on, Scan tab, filter Unfiltered, Start scan
adb shell run-as org.qurb.spike.blepeer cat files/captures/ble-<ts>-android.jsonl
```

Captures live in `docs/captures/*.jsonl` on the Linux side (git-ignored) and in the app's private
storage on the phone. The numbers above are reproducible from them.

## Still open (not blocking)

- The exact extended-advertising ceiling: ≥ 100 B measured, and the spike app's input path stops
growing there, so the radio was never pushed to its limit. Legacy (10 B) is the number the protocol
is designed against, so this does not block ADR-0006.
- Any OEM other than Huawei/EMUI 12 (Samsung, Pixel, Xiaomi background policies differ).
- Whether a foreground service keeps **scanning** alive with the screen off — the obvious next test,
  but it needs a service, which this spike deliberately does not have (PLAN.md S6).
