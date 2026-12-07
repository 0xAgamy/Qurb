# Device Matrix

Results of testing Qurb on real hardware. Every claim here comes from a command or a capture that
can be repeated; anything unmeasured says "not tested" rather than guessing.

Rows are filled in as phases reach devices: BLE results with spike S1, direct-link results with S2–S4
and Phase 3, transfer numbers with S5, background behaviour with S6.

## 1. Linux test hosts

### 1.1 Dev laptop (primary)

| Item | Value |
|---|---|
| Distro / session | Fedora-class host, KDE Plasma (Wayland) |
| Wi-Fi adapter | Intel 8260, `iwlwifi`, MAC `F4:8C:50:9F:86:47` (`wlan0`, `hci0` for BT) |
| Interface combinations | `#{managed} <= 1, #{P2P-client, P2P-GO} <= 1, #{P2P-device} <= 1, #channels <= 2` → managed + P2P-GO/AP concurrently |
| Available modes | `AP`, `P2P-client`, `P2P-GO`, `P2P-device` |
| Bluetooth | BlueZ 5.88, `bluetoothctl` 5.88; controller supports `le` + `advertising` |
| BLE advertising | `MaxAdvLen` 31, `MaxScnRspLen` 31, `SupportedInstances` 5, no extended-advertising support reported; payload ceiling 10 bytes of service data behind a 128-bit UUID (spike S1) |
| NetworkManager | 1.58.1 (`nmcli` 1.58.1-3) |
| wpa_supplicant | 2.12, on the **system** bus as `fi.w1.wpa_supplicant1` (verified with `busctl --system list`) |
| P2P interface | `p2p-dev-wlan0` present |

### 1.2 Regulatory state (recorded 2026-12-07)

`iw reg get` → global `country EG: DFS-ETSI`, and `phy#0 (self-managed)` with its own
`country EG: DFS-UNSET` table. The per-phy table is what matters for choosing a direct-link channel:

| Range (MHz) | Channels | Flags that matter for an AP/P2P-GO |
|---|---|---|
| 2402–2483 | 1–13 | usable, 40 MHz restricted at the band edges |
| 5170–5250 | 36–48 | `NO-IR` — **cannot initiate** (no AP, no P2P-GO), passive scan only |
| 5250–5350 | 52–64 | `NO-IR` + DFS — cannot initiate |
| 5490–5730 | 100–144 | `NO-IR` + DFS — cannot initiate |
| **5735–5815** | **149, 153, 157, 161** | **no `NO-IR` flag → usable as AP / P2P-GO** |
| 5825 | 165 | `NO-IR` |
| 5925–6425 | 6 GHz band in the global table | support of this phy **not tested** |

**Conclusion for Phase 3:** a 5 GHz direct link on this host must select one of 149/153/157/161 and
must read the regulatory domain at runtime instead of hard-coding a channel; DFS channels are not
usable as a host. The default must be "5 GHz if an `IR` channel exists, else 2.4 GHz", and the
chosen channel must be telegraphed in `LINK_OFFER.channel`.

## 2. Android devices

| Device | OS | BLE advertise (legacy / extended) | BLE scan limits | Join `WifiNetworkSpecifier` | Host link | Notes |
|---|---|---|---|---|---|---|
| **Huawei P10** (`AQM-LX1`, build `AQM-L21A 12.0.0.239(C185E5R4P1)`, brand HUAWEI) | Android 10 (SDK 29), security patch 2020-11-01, EMUI 12 | **legacy: 10-byte payload ceiling** (11 B → `ADVERTISE_FAILED_DATA_TOO_LARGE`); **extended: supported, ≥ 100 B accepted** | works unfiltered and with `setServiceData`; `setServiceUuid` misses a data-carrying advertisement; **stops delivering when the screen sleeps** (resumes on wake) | not tested | not tested | Connected over USB (`adb`, serial `YFF6R20519008791`). Capabilities with Bluetooth on: `isMultipleAdvertisementSupported=true isLeExtendedAdvertisingSupported=true isLe2MPhySupported=true isLeCodedPhySupported=false`. Measurements in [`tools/spikes/S1-ble-advertising.md`](../tools/spikes/S1-ble-advertising.md). |

Fill this from the `capture_header` line of an `android-ble-peer` capture
(`device_model`, `device_manufacturer`, `android_release`, `sdk_int`) plus the capability line shown
in the app (`isMultipleAdvertisementSupported`, `isLeExtendedAdvertisingSupported`,
`isLe2MPhySupported`, `isLeCodedPhySupported`).

## 3. Results log

| Date | Phase / spike | What was run | Result |
|---|---|---|---|
| 2026-12-06 | S1 (Linux) | `ble-probe advertise` with growing payloads | 10 bytes of service data accepted behind a 128-bit UUID; 11 rejected by the kernel. See [`tools/spikes/S1-ble-advertising.md`](../tools/spikes/S1-ble-advertising.md). |
| 2026-12-06 | S1 (Linux) | `ble-probe scan` | Real advertisements captured with service and manufacturer data; cached devices appear with `rssi: null`. No cooperating advertiser yet, so no repeat-rate numbers. |
| 2026-12-07 | S0.1 | `iw reg get`, `iw phy0 info`, `busctl --system list`, `nmcli --version` | Recorded in §1.1–1.2 above. |
| 2026-12-07 | S1 (Android setup) | `android-ble-peer` installed on the P10 via `adb` | App runs. With Bluetooth **off** it reported `isLeExtendedAdvertisingSupported = false`; after enabling Bluetooth the same screen reports `true`, so capability reads are only valid with the adapter on. |
| 2026-12-07 | S1 (a) | Payload grown 1 byte at a time, app restarted per run | Legacy ceiling **10 bytes**, 11 → `ADVERTISE_FAILED_DATA_TOO_LARGE (code 1)`; extended accepted 11/30/60/100 B (app input caps there). Matches the Linux measurement, so ADR-0006's budget holds on both ends. |
| 2026-12-07 | S1 (b) | `ble-probe advertise --data 0102030405060708090a` → phone unfiltered scan | Full 10 bytes received as `service_data` keyed by the UUID, `uuids: []`, `tx_power: null`. |
| 2026-12-07 | S1 (c) | Both directions, 20–43 s windows | Linux → Android: 9 records, median gap 3 859 ms. Android → Linux: 144 records, median gap 105.6 ms. |
| 2026-12-07 | S1 (e) | `ScanFilter.setServiceUuid` against a layout-1 advertisement | **0 records** in 24 s while unfiltered saw the same advertiser — Android discovery must not filter on the service UUID. |
| 2026-12-07 | S1 (e, matrix) | layout 1 vs layout 2 × `setServiceUuid` / `setServiceData` (exact, `01`+mask `ff`, mismatched `ffff`) | Layout 2 + UUID filter: 4 records. Layout 1 + UUID filter: 0. Layout 1 + data `0102`: 4. Layout 1 + `01`/mask `ff`: 3. Mismatched data: 0. |
| 2026-12-07 | S1 (d) | Screen off during advertising, then during scanning (`mWakefulness=Asleep` verified) | Advertising unchanged (8.2 rec/s asleep vs 8.0 awake); **scanning delivered 0 records in 35 s asleep** and resumed on wake — a receiver needs a foreground service. |

## 4. How to reproduce a row

```sh
# BLE capabilities
bluetoothctl --version
busctl introspect org.bluez /org/bluez/hci0 org.bluez.LEAdvertisingManager1

# Regulatory domain and channels usable for hosting
iw reg get
iw phy0 info | sed -n '/Band 2/,/Band 3/p'

# System services Qurb's Linux transport depends on
busctl --system list | grep -E 'wpa_supplicant|NetworkManager'
nmcli --version
```
