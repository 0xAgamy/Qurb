# 0003 — Direct-link method: who hosts, and how the other side joins

- **Status:** proposed — **not decided**; spikes S2–S4 must answer it
- **Date:** 2026-12-07
- **Deciders:** project owner, after S2–S4
- **Related:** [spec §9](../spec/qurb-protocol.md), PLAN.md §0.2, §Phase 3

## Context

The differentiator is a transfer with **no shared network**, while the laptop stays on its own
Wi-Fi. That needs a direct link between the two devices, created for the transfer and torn down
afterwards, with no manual hotspot setup and no loss of the laptop's connectivity.

Facts we have (PLAN.md §1 and this host's Phase 0.1 checks):

- Intel 8260 (`iwlwifi`): interface combinations allow `{managed} <= 1` **and** `{P2P-client,
  P2P-GO} <= 1` and `AP`; managed + P2P-GO/AP concurrently is the case we need.
- Regulatory domain here is `EG`/DFS-ETSI, and on this phy the 5 GHz channels with `IR` (allowed to
  initiate, i.e. to be an AP) are 149/153/157/161 (5745–5805 MHz). Channels 36–48 and 100–144 are
  `no IR`; 52–64 and 100–144 are DFS. So a 5 GHz direct link must be able to pick 149–161, and the
  implementation must read the regulatory state instead of assuming a channel.
- NetworkManager 1.58.1, wpa_supplicant 2.12 (`fi.w1.wpa_supplicant1` present on the system bus).
- Android: `WifiNetworkSpecifier` joins an **infrastructure** SSID per-app (with a system prompt,
  and it keeps mobile data/other Wi-Fi for the rest of the device); `WifiP2pManager` creates a P2P
  group; `LocalOnlyHotspot` hosts from the phone. Which of these behaves acceptably, per OEM, is
  exactly what S3/S4 measure.

## Options

| # | Method | Host | Join | Notes |
|---|---|---|---|---|
| A | wpa_supplicant **P2P-GO** | Linux | Android `WifiP2pManager` | Standard Wi-Fi Direct, no DHCP surprises beyond P2P's own; Android P2P UI prompts are heavier; joining a GO from an app is not the "per-app network" model. |
| B | **Soft AP** (NetworkManager hotspot or wpa_supplicant AP mode) | Linux | Android `WifiNetworkSpecifier` | The phone sees an ordinary WPA2 network and binds only its app traffic to it, which matches "keep mobile data" measured in S3. Needs the AP up while the station link stays up (supported combination per §1), and needs a permission path on Linux (NM polkit, or a narrow unmanaged drop-in). |
| C | **LocalOnlyHotspot / P2P group** | Android | Linux via NM/wpa_supplicant | Removes Linux AP privileges but hands hosting to the phone, where OEM background policy can kill it (S6); Linux joining needs privileged D-Bus calls anyway. |
| D | Existing LAN endpoint | either | either | Not a direct link; already the first channel (§6.1). |
| E | QR-assisted join | either | either | Not a method by itself: an assist for A–C when a prompt needs to be disambiguated. Keep as fallback. |

Choosing the role also decides a protocol field (`LINK_OFFER.host`), so the spec cannot freeze §9
before this ADR is decided. The spec's step order — host creates the link, sends credentials inside
the encrypted channel, joiner re-attaches with `channel_epoch + 1` — holds for every option, which
is why `qurb-core` can be written and tested against a fake transport now.

## Provisional preference (to be confirmed by S2–S4)

**Option B with a Linux fallback to A**: Linux hosts a soft AP on a 5 GHz `IR` channel while
`wlan0` remains a station; the phone joins with `WifiNetworkSpecifier`, prompted once, and keeps its
own connectivity. Reasons: the per-app binding is the behaviour the phone gives us for free, the
Linux side is a single well-understood interface (NM hotspot or wpa_supplicant AP), and the
privilege surface can be one narrow polkit action instead of a broad P2P API.

If S2 shows NM cannot keep the station link up while the AP is running, the fallback is P2P-GO via
`wpa_supplicant`'s D-Bus API with NM taught to leave that interface unmanaged. If S3 shows
`WifiNetworkSpecifier` is unreliable or its prompt is too intrusive on target phones, the fallback is
A (P2P group), and if S4 shows Android hosting is reliable, C becomes the preferred direction for
phones that can host.

## What the spikes must show (exit criteria for this ADR)

1. **S2:** a group/AP is up on a 5 GHz `IR` channel with `wlan0` still connected — a continuous
   `ping` to the router keeps succeeding, and the AP survives at least 60 s.
2. **S3:** the phone joins programmatically, opens a TCP connection to the laptop, and states exactly
   which prompts appeared and whether mobile data/other Wi-Fi kept working — per phone model.
3. **S4:** either a documented, reproducible Linux-join of an Android-hosted link, or a documented
   "not viable on this hardware" with the reason.
4. Power: the link comes up and down cleanly, with the station link unaffected, on success, failure,
   cancel and after a killed process (startup sweep).

## S2 results (2026-12-08)

Measured with [`tools/spikes/s2-link-host`](../../tools/spikes/s2-link-host/README.md); full numbers
in [`tools/spikes/S2-link-host.md`](../../tools/spikes/S2-link-host.md).

- A soft AP **is** hostable with no privileges: NetworkManager 1.58.1 brings it up in 0.7 s on a
  5 GHz `IR` channel (149) or on 2.4 GHz channel 1, serving `10.42.0.1/24` with `dnsmasq` on
  udp/67. `wifi.share.protected` is `allow_active=yes`, so no password prompt.
- The ordering matters: activating an AP profile while the interface is still a station fails
  (`802.1X supplicant took too long to authenticate`); `nmcli device disconnect` first, then the
  AP activates.
- Criterion 1 is met **when the station and the AP are on different radios**: with a USB
  2.4 GHz adapter carrying the uplink, `wlan0` hosted a 5 GHz AP and the station stayed connected
  in 42/42 one-second samples. On a single radio it is not met without privileges, because a
  second interface needs `CAP_NET_ADMIN` (`iw ... interface add ap0 type __ap` → `Operation not
  permitted`), and a station plus an AP on one phy must share a channel (`#channels <= 1`).
- This phy allows `managed + P2P-GO` with `#channels <= 2`, which remains the only no-root,
  single-radio way to keep a link on a different channel than the station.
- The USB adapter tested (RTL8188EUS, `rtl8xxxu`) supports `managed`/`monitor` only, so a second
  adapter is a station at best, never the AP.
- Criterion 4 is met for normal exit, error paths and `--keep` + teardown; a `SIGKILL`ed run is
  cleaned by `teardown --restore <profile>`. Found and fixed: autoconnect may restore a
  *different* saved network, so teardown activates the original profile explicitly.
- New input for §9.2 rule 3: `wpa-psk` APs on this stack always advertise `WPA2 WPA3` (SAE
  transition), and no NM property narrows that to WPA2 only. Whether `kind = 2` must tolerate
  that, or the joiner must refuse SAE, is a spec decision recorded in the S2 write-up §8 — it is
  not decided here.

Still open: S3 (phone joins, prompts, mobile-data behaviour) and S4 (Linux joins an
Android-hosted link).

## Consequences (of the provisional preference)

- `LINK_HOST` capability is set by the Linux side when the radio supports `AP` + `managed`
  concurrently and the regulatory domain allows at least one `IR` channel in the chosen band.
- `LINK_OFFER.kind = 2` (soft AP) is the primary value; `kind = 1` exists for hosts that can only do
  P2P-GO. The spec keeps both so either decision is a value, not a redesign.
- Android must request `NEARBY_WIFI_DEVICES` (API 33+) / fine location (older) and handle the system
  prompt; a declined prompt is `LINK_JOIN_FAILED`, not a retry loop.
- Linux needs a privilege path; if polkit is unavoidable it is scoped to creating and removing one
  connection profile, documented in Phase 3, with no root at runtime.
