# S1 — BLE advertising: Linux-side notes

- **Status:** both sides measured (2026-12-07) — remaining gaps: screen-off behaviour, the extended
  ceiling, and the two filter modes not yet exercised; decision recorded in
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

### (e) Filter behaviour — the important one

With the Linux advertiser sending layout 1 (10-byte payload), on the phone:

| Phone filter | Window | Device records | Laptop hits |
|---|---|---|---|
| Unfiltered | 43 s | 9 | 9 |
| `ScanFilter.setServiceUuid` | 24 s | **0** | **0** |

This confirms the risk ADR-0006 flagged: an Android scanner filtering on the service UUID sees
**nothing** from a data-carrying Qurb advertisement, because the UUID is the service-data *key* and
not in the UUID list. Discovery on Android therefore has to be unfiltered (with a code-side match)
or filtered on service data, and that decision affects battery — it is now a measured constraint, not
a guess.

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

## Still open

- Screen-off behaviour in both directions (S1 item (d), the small version of S6).
- The extended-advertising ceiling itself (≥ 100 B measured; the spike app cannot type more).
- `ScanFilter.setServiceData` (with and without a mask) and layout 2 against both filter modes.
- Any OEM other than Huawei/EMUI 12.
