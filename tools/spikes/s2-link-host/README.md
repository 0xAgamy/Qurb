# Spike S2 — host the direct link from Linux

Answers ADR-0003's first question: **can the laptop host a Wi-Fi link for the phone while staying
on its own Wi-Fi?** One phase, one question — see `PLAN.md` §S2 and
[`docs/adr/0003-direct-link-hosting.md`](../../../docs/adr/0003-direct-link-hosting.md).

Standalone crate: `tools/spikes` is excluded from the workspace, and nothing in `crates/` imports
it. Only `anyhow` is used, so it builds offline from the workspace cache.

## What it does

| Subcommand | Touches the radio? | Purpose |
|---|---|---|
| `inspect` | no | Radio modes, interface combinations, IR channels, station channel, NM/polkit state, and a verdict per route. |
| `inspect --probe-privileges` | tries, cleans up | Attempts to create `ap0`, then deletes it — proves whether the two-interface route needs privileges. |
| `plan` | no | The exact commands each route would run, plus the `LINK_OFFER` fields it fills. |
| `host --route nm-hotspot` | **yes, drops the station link** | Creates and serves the AP, prints its `LINK_OFFER` shape, then tears down and restores the station. |
| `teardown` | yes | Cleans up after a killed run (ADR-0003 exit criterion 4). |
| `guard --target <ip>` | no | Pings continuously and reports gaps — "did the station link survive?" (criterion 1). |

`host` refuses to run without `--sacrifice-wifi`: the no-privilege route puts `wlan0` into AP mode,
so the laptop's own Wi-Fi is down for as long as the link is up. That is the whole reason this spike
exists.

## Routes

**A. `nm-hotspot` — no privileges, one interface.** `nmcli device wifi hotspot` takes `wlan0` over.
Works for an isolated transfer, but the station link is gone until teardown, so it cannot satisfy
"the laptop stays on its own Wi-Fi". NetworkManager serves DHCP with `dnsmasq`; the address is read
back from NM rather than assumed.

**B. `second-iface` — keeps `wlan0` online, needs one privileged step.** An AP on a second
interface (`ap0`) while `wlan0` stays a station is what the ADR wants, and this phy allows the
combination. Creating `ap0` needs `CAP_NET_ADMIN`:

```
iw phy phy0 interface add ap0 type __ap      # refused for a normal user: Operation not permitted
```

That is a one-off privilege, not runtime root: once `ap0` exists, NetworkManager can own it and the
link can be created through polkit-authorized `nmcli` calls. Not implemented in this revision —
`host --route second-iface` stops with that explanation.

## What it measured (2026-12-08)

Full write-up and numbers: [`../S2-link-host.md`](../S2-link-host.md).

- An AP **can** be hosted with no privileges: NetworkManager brings it up in **0.7 s** on
  5 GHz channel 149 or 2.4 GHz channel 1, with `10.42.0.1/24` and `dnsmasq` on udp/67.
- It only works after `nmcli device disconnect` on that interface. Activating an AP profile over
  a live station link fails with `802.1X supplicant took too long to authenticate`.
- With the uplink on a second adapter, the station link survived hosting: **42/42** samples
  connected, and the `guard` ping loss matched its no-AP baseline (both ~30%, an artefact of
  `ping -I` with two NICs on one subnet).
- A WPA2-only AP is **not** reachable here: `wpa-psk` advertises `WPA2 WPA3`, and `pmf 0/2`
  changes nothing. This needs a spec decision (see the write-up §8).
- Teardown removes the profile and restores the previous network; autoconnect can otherwise
  pick a different saved network, so teardown activates and verifies the original one.

## Radio facts this spike established (read-only)

Measured on this host, 2026-12-08, `iw 6.17`, NetworkManager 1.58.1:

- The phy supports `managed`, `AP`, `AP/VLAN`, `P2P-client`, `P2P-GO`, `IBSS`, `monitor`.
- Interface combinations matter more than "AP is supported":

  ```
  #{ managed } <= 1, #{ P2P-client, P2P-GO } <= 1, #{ P2P-device } <= 1, total <= 3, #channels <= 2
  #{ managed } <= 1, #{ AP, P2P-client, P2P-GO } <= 1, #{ P2P-device } <= 1, total <= 3, #channels <= 1
  ```

  So **a station plus an AP must share one channel**, while a station plus a P2P group may use two.
- Regulatory `EG`: the 5 GHz channels allowed to initiate are only 149/153/157/161 (5745–5805 MHz);
  the rest are `no IR` and/or DFS. 2.4 GHz 1–13 are all `IR`.
- With the station on 2.4 GHz channel 1 (this host's router), an AP on that channel is legal, but a
  **5 GHz AP is not reachable while the station sits on 2.4 GHz** — one channel only. The routes
  that get a 5 GHz link are: station on 149–161 with the AP beside it, or a P2P group on another
  channel.
- `WIFI-PROPERTIES.AP: yes`, `dnsmasq` present, and polkit `wifi.share.protected`/`wifi.share.open`
  are `allow_active=yes` — so a hotspot needs no password prompt for the logged-in user.

## Usage

```sh
cd tools/spikes/s2-link-host
cargo run --offline -- inspect
cargo run --offline -- plan
# only when losing Wi-Fi for a minute is acceptable:
cargo run --offline -- host --route nm-hotspot --sacrifice-wifi
# or, keeping it up for a phone to join, then cleaning up by hand:
cargo run --offline -- host --route nm-hotspot --sacrifice-wifi --keep
cargo run --offline -- teardown
```

## Measuring (ADR-0003 exit criteria)

1. **Criterion 1** needs route B: start `guard` against the router, host the link, and require no
   gap in the pings for ≥ 60 s. Route A cannot pass it by construction and is measured only to
   document what it costs.
2. **Criterion 4**: kill `host` with `SIGKILL`, then `teardown` and check the station returns. A
   normal exit, an error and a cancel all run `LinkGuard::drop`, which removes the profile and
   reconnects the previous connection.

## Notes

- No `unwrap()`/`expect()`: this crate follows the project's rules even though it is a spike.
- The SSID is spike-local (`Qurb-S2-<6 chars>`); the spec carries `LINK_OFFER.ssid` as opaque bytes,
  so no protocol constant is invented here. The secret is 32 random bytes from `/dev/urandom`
  encoded as 43 base64url characters, matching spec §9.2.
- `port = 0` in the printed offer: S2 hosts the link only, there is no TCP endpoint until S3.
