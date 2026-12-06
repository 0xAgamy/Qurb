# android-ble-peer — the phone side of spike S1

Throwaway Kotlin app that mirrors [`../../ble-probe`](../../ble-probe/README.md) on Android, so both
directions of PLAN.md §0.2 spike S1 can be measured:

- **Advertise**: legacy or extended `BluetoothLeAdvertiser` using the same 128-bit UUID as
  `ble-probe`, in either of the two layouts recorded in
  [ADR-0006](../../../docs/adr/0006-ble-discovery-advertisement.md) — UUID as the Service Data key,
  or UUID in the service-UUID list only.
- **Scan**: `BluetoothLeScanner` unfiltered, with `ScanFilter.setServiceUuid`, or with
  `ScanFilter.setServiceData` (data plus optional mask).
- Every event is appended to a JSONL capture in app-private storage and can be shared off the phone.

This is spike code. It is not imported by any production crate, it does not decide protocol
constants, and it deliberately has no foreground service, no Rust and no UniFFI.

## Build requirements

| Thing | Version used here |
|---|---|
| JDK | 17 |
| Android SDK platform | 35 (`compileSdk`/`targetSdk`) |
| Android build tools | whatever AGP 8.7.3 resolves |
| Gradle | supplied by `./gradlew` (8.9) |
| Device | Android 8.0+ (`minSdk` 26) with BLE |

Point Gradle at your SDK with `ANDROID_HOME`/`ANDROID_SDK_ROOT` or an untracked
`local.properties` containing `sdk.dir=/path/to/Android/Sdk`.

```sh
cd tools/spikes/android-ble-peer
./gradlew assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

`./gradlew` needs network access the first time: it downloads the Gradle distribution and the
Android Gradle Plugin. Nothing else in the repository builds this app — it is outside the Cargo
workspace and outside CI.

## Using it

1. Launch **Qurb BLE peer**. Missing permissions are listed at the top with a **Grant** button.
   - Android 12+: `BLUETOOTH_SCAN` (declared `neverForLocation`), `BLUETOOTH_ADVERTISE`,
     `BLUETOOTH_CONNECT`.
   - Android 11 and older: `ACCESS_FINE_LOCATION`, and location services must be **on** or scans
     return nothing. The UI says so when they are off.
2. **Advertise** tab:
   - Layout 1 carries the UUID as the Service Data key, together with the hex payload.
   - Layout 2 lists the UUID only and refuses a non-empty payload, because listing both does not
     fit a legacy advertisement (measured in S1).
   - Extended advertising is selectable only when `isLeExtendedAdvertisingSupported` is true.
   - Start/stop report the real `AdvertiseCallback` / `AdvertisingSetCallback` result, e.g.
     `ADVERTISE_FAILED_DATA_TOO_LARGE (code 1)`. Nothing is swallowed.
   - "Include TX power level in the advertisement" is **off** by default, so the payload budget
     matches the BlueZ measurement, which had no TX-power field.
3. **Scan** tab: pick a filter mode, start, and watch results with timestamp, address, RSSI, name,
   service UUIDs and full service data as hex. Adapter capabilities are shown below the buttons.

### Captures

The first logged event creates `captures/ble-<UTC>-android.jsonl` in the app's private files
directory; **Share capture** sends it through the system share sheet (FileProvider, read-only).
Every line is flushed immediately, so force-stopping the app keeps what it saw.

Three line kinds, all JSON objects:

- **Header** (first line):
  `{"ts","event":"capture_header","source":"android","device_model","device_manufacturer","android_release","sdk_int","spike_service_uuid","app_package"}`
- **Device** — the same keys as `ble-probe`'s `DeviceRecord`, plus `source`:
  `{"ts","event":"device_added"|"property_changed","source":"android","address","address_type","name","uuids","service_data","manufacturer_data","rssi","tx_power"}`
  `address_type` is always `null` (Android's `ScanResult` does not expose the controller's
  public/random type); `tx_power` is `null` when the advertisement has no TX-power field.
  `service_data`/`manufacturer_data` values are lowercase hex; manufacturer keys are `0xNNNN`.
- **Control** — `{"ts","event","source":"android","detail","code"}` for `scan_started`,
  `scan_stopped`, `scan_failed`, `advertise_started`, `advertise_stopped`, `advertise_failed`.
  `code` is the verbatim callback status.

First sighting of an address in a scan is `device_added`, later ones are `property_changed`, which
matches how `ble-probe` classifies BlueZ's repeated events.

**Scan throttling:** Android limits scan starts — about five per 30 seconds per app on recent
versions — and returns `SCAN_FAILED_SCANNING_TOO_FREQUENTLY (code 6)` or throws. The app logs the
failure instead of hiding it, and shows the note on the Scan tab.

## Test script for S1 / ADR-0006

Record the phone model and Android version first (Settings → About phone). Sizes below are grown
one byte at a time; the ceiling is whatever the phone reports, not a number assumed here.

### (a) Android advertiser payload ceiling, per layout and legacy/extended

1. On the phone, Advertise tab: layout 1, payload `01`, legacy, TX power level medium, include TX
   power off.
2. Start. Then grow the payload by one byte (`0102`, `010203`, …) and restart until the callback
   reports `ADVERTISE_FAILED_DATA_TOO_LARGE (code 1)`. Record the largest accepted size.
3. Repeat with extended advertising (enable it), same payloads, and stop at the same failure code.
4. Repeat both with layout 2 (payload empty). Layout 2 either starts or fails with
   `ADVERTISE_FAILED_DATA_TOO_LARGE`; record which.
5. Record, for every accepted size, the exact `advertise_started` line the app logged.

### (b) Does Android receive the full service data of a BlueZ advertisement?

1. Linux: `cargo run -p ble-probe -- advertise --uuid 6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f --data 0102 --duration 60`
2. Phone: Scan tab, **Unfiltered**, start for ~20 s, stop, share the capture.
3. Check each device line for the laptop: `service_data` must contain
   `"6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f": "0102"`, `rssi`, `tx_power` (null is expected here)
   and an empty `uuids` list. `ble-probe` with no `--data` should instead show the UUID in `uuids`.
4. Compare the Android hex with the bytes passed on the command line; note any truncation.

### (c) Discovery latency in both directions

1. **Android → Linux:** phone advertises layout 1 with `01`; Linux runs
   `cargo run -p ble-probe -- scan --uuid 6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f --duration 60`.
   From the capture, report the inter-arrival interval between that address's lines
   (`property_changed`) — median, min and max.
2. **Linux → Android:** Linux advertises as in (b); phone scans unfiltered for 60 s. Report the
   same interval statistics from the phone capture.
3. State the clock caveat: the two devices' clocks are not synchronised, so only intervals within
   one capture are meaningful; cross-device one-way latency needs a shared time source.

### (d) Screen-off behaviour

Repeat (c) in both directions with the phone's screen off (advertising started, then screen off;
and scanning started, then screen off). Keep the app in the foreground when turning the screen off.
Record whether adverts/scans continue, pause, or stop, and after how long. This is the S6 question
in miniature — no foreground service is used here on purpose.

### (e) Filter behaviour

1. Linux advertises **layout 1** with `--data 0102`.
   - Phone: filter `setServiceUuid` on the spike UUID. Expected: **no** matches, because the UUID is
     not in the UUID list. Record what actually happens.
   - Phone: filter `setServiceData` with data `0102`, mask blank; then data `01`, mask `ff`; then a
     deliberate mismatch. Record matches and non-matches.
2. Linux advertises **layout 2** (no `--data`).
   - Phone: `setServiceUuid` should match; `setServiceData` should not.
3. Phone advertises each layout in turn; Linux scans with
   `cargo run -p ble-probe -- scan --uuid …`. `ble-probe` matches either form, so both must appear.
4. Record which filter mode is required for each layout, per Android version.

### (f) Device information

Fill the header line's `device_model`, `device_manufacturer`, `android_release`, `sdk_int` into
`docs/device-matrix.md`, together with the capability line shown in the app
(`isMultipleAdvertisementSupported`, `isLeExtendedAdvertisingSupported`, `isLe2MPhySupported`,
`isLeCodedPhySupported`).

## What this app does not do

- No foreground service, no boot receiver, no persistence of settings.
- No GATT connection, no file transfer, no Noise, no UniFFI.
- No protocol decisions: the UUID is `ble-probe`'s spike value and ADR-0006 stays `proposed`
  until the measurements above are recorded.
