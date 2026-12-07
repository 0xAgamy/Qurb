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
| *model TBD* | *Android version TBD* | not tested | not tested | not tested | not tested | The only phone-side measurements so far are pending: S1 items (a)–(f) in ADR-0006. |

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
