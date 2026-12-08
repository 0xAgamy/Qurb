# Spike S2 — hosting the direct link from Linux

**Status: complete for the hosting question.** S3 (phone joins) and S4 (Linux joins an
Android-hosted link) are still open, and one spec decision came out of this spike — see
§8. Question and exit criteria: [ADR-0003](../adr/0003-direct-link-hosting.md).

Tool: [`s2-link-host/`](s2-link-host/) — `inspect`, `plan`, `host`, `teardown`, `guard`.
Host: Intel 8260 (`iwlwifi`, `phy0`, `wlan0`), NetworkManager 1.58.1, wpa_supplicant 2.12,
`iw` 6.17, country `EG`. Phone results are S3's, not here.

## 1. What the radios allow

`iw phy0 info`, 2026-12-08:

```
valid interface combinations:
  * #{ managed } <= 1, #{ P2P-client, P2P-GO } <= 1, #{ P2P-device } <= 1, total <= 3, #channels <= 2
  * #{ managed } <= 1, #{ AP, P2P-client, P2P-GO } <= 1, #{ P2P-device } <= 1, total <= 3, #channels <= 1
```

The second line is the constraint that decides the design: **a station and an AP on the same
phy must share one channel**, while a station and a P2P group may use two. IR (allowed to
initiate, i.e. to be an AP) channels under `EG`: 2.4 GHz 1–13, 5 GHz only **149, 153, 157, 161** —
everything else in 5 GHz is `no IR` and/or DFS.

Consequences, which hold regardless of NetworkManager:

- With the router on 2.4 GHz (this host: channel 1), a **5 GHz AP beside a 2.4 GHz station is
  impossible** on one phy.
- A 5 GHz AP is possible when the phy hosts *only* the AP, or when the station is itself on
  149–161.
- A P2P group is the only single-phy option that keeps a station on one band and a group on
  another.

## 2. The privilege wall (single radio)

Keeping `wlan0` a station and adding an AP needs a second interface:

```
$ iw phy phy0 interface add ap0 type __ap
command failed: Operation not permitted (-1)
```

No privileges, no second interface — and NetworkManager will not create one. So on a
single-radio host the choices are "AP on the only radio" or "root once to create `ap0`".

## 3. A second adapter does not help *hosting*

A TP-Link TL-WN722N v2/v3 (RTL8188EUS, `rtl8xxxu`, `phy1`, `wlan1`) was connected for this
spike:

```
driver modes: managed, monitor          # no AP, no P2P-GO
NM: AP=no 2.4GHz=yes 5GHz=no
```

It can be a **station** (121.5 Mbit/s, its own default route, internet at 42 ms) but it can
never be the AP. It is still useful: it is what makes §5 possible without losing the host's
uplink.

## 4. NetworkManager needs the station disconnected first

`nmcli device wifi hotspot` against an interface that is *currently a station* fails:

```
Error: Connection activation failed: 802.1X supplicant took too long to authenticate.
```

The supplicant is still attached to the old BSS. With an explicit `nmcli device disconnect`
first, the same configuration activates — so the sequence matters more than the command:

```sh
nmcli device disconnect wlan0          # required when wlan0 is a station
nmcli con add type wifi ifname wlan0 con-name qurb-s2 ssid <ssid> \
    802-11-wireless.mode ap 802-11-wireless.band a 802-11-wireless.channel 149 \
    wifi-sec.key-mgmt wpa-psk wifi-sec.psk <43-char secret> ipv4.method shared
nmcli con up qurb-s2
```

Measured bring-up: **0.7 s** to `type AP`, on both 5 GHz 149 and 2.4 GHz 1.

## 5. The link itself

| Check | Result |
|---|---|
| AP mode | `iw dev wlan0 info` → `type AP`, 20 MHz width |
| 5 GHz | channel 149 (5745 MHz) |
| 2.4 GHz | channel 1 (2412 MHz) |
| Address | `10.42.0.1/24` (NetworkManager default for shared mode) |
| DHCP | `dnsmasq` listening on `0.0.0.0:67` while the AP is up |
| Beacon, seen from the independent 2.4 GHz radio | `Qurb-S2-qv7QOE  1  WPA1 WPA2 WPA3  100` |
| Uplink during the AP | `wlan1` stayed `connected` in **42/42** one-second samples |

The beacon check is real but has a caveat: `nmcli dev wifi list` keeps cached BSSes, so a
vanished SSID can still be listed; the first sighting of the AP's own SSID is the evidence.

## 6. Did the host's connectivity survive? (exit criterion 1)

With the uplink on `wlan1` and the AP on `wlan0`:

| Run | pings to the router | failed | worst gap |
|---|---|---|---|
| baseline, no AP | 97 | 29 (30%) | 1.2 s |
| during the AP (5 GHz 149) | 176 | 58 (33%) | 1.1 s |
| during the AP (2.4 GHz 1) | 122 | 40 (33%) | 1.1 s |

The ~30% loss is **not** caused by hosting: it is present in the baseline with no AP at all,
and it is an artefact of `ping -I <addr>` on a host with two interfaces on the same L2 subnet
(replies can arrive on the other NIC — ARP flux). The measurement that actually answers the
criterion is link state: `GENERAL.STATE:100 (connected)` for every one of 42 samples, and
`iw dev wlan1 link` still shows the same BSS at the end.

**Criterion 1 verdict:** met on this host *when the station is on a different radio from the
AP* — 5 GHz IR channel 149 AP, station untouched. Not met on a single radio without
`CAP_NET_ADMIN` (§2); the fallback there is P2P-GO, which allows two channels.

## 7. Cleanup (exit criterion 4)

Normal exit, an error path and `--keep` + `teardown` all remove the profile, and the station
returns on its own network:

```
== teardown
  wlan0 back on "NULL"
-- after teardown:
wlan0:connected:NULL   192.168.1.7/24   type managed   channel 1
no qurb profiles left
```

One race was found and fixed: after the AP goes down, NetworkManager's autoconnect can pick a
*different* saved network (it chose `WE` instead of the `NULL` in use before), so teardown now
activates the original profile explicitly and verifies `GENERAL.CONNECTION` rather than
trusting autoconnect. `teardown --restore <profile>` covers the `SIGKILL` case, where the
spike has no memory of the previous connection.

## 8. Finding that needs a decision: the AP advertises WPA3

Spec §9.2 defines `kind = 2` as **WPA2-PSK** and reserves SAE for `kind = 3`, and §9.2 rule 3
says the joiner MUST require WPA2-PSK. NetworkManager cannot produce a WPA2-only soft AP here:

| Configuration | Advertised security |
|---|---|
| `wifi-sec.key-mgmt wpa-psk` (defaults) | `WPA1 WPA2 WPA3` |
| `+ proto rsn, pairwise ccmp, group ccmp` | `WPA2 WPA3` |
| `+ pmf 0` | `WPA2 WPA3` |
| `+ pmf 2` | `WPA2 WPA3` |
| `key-mgmt sae` alone | AP did not come up |

So a `wpa-psk` AP here always offers SAE in transition mode, and the joiner could legitimately
negotiate WPA3-SAE while the spec calls that `kind = 3`. That is a spec ambiguity, not
something the spike may resolve:

- either §9.2 rule 3 stays strict (the joiner must refuse a SAE negotiation for `kind = 2`,
  and S3 must check what Android actually does), or
- `kind = 2` relaxes to "WPA2-PSK or WPA2/WPA3 transition", and the `kind` values in §9.2 and
  spec §14 decision 3 are updated.

Recorded as **DECISION NEEDED**; S3 will show which of the two is realistic on the phone side
(the phone is the one that has to pick).

## 9. What S2 leaves open

1. Phone-side join (`WifiNetworkSpecifier`, prompts, mobile data kept) — **S3**.
2. Linux joining an Android-hosted link — **S4**.
3. P2P-GO hosting from Linux, the route that keeps a 5 GHz group beside a 2.4 GHz station
   without privileges — not attempted; `wpa_supplicant`'s D-Bus API needs privileges here, and
   NetworkManager will not create the group.
4. Whether `ap0` (one privileged `iw` call, then NM-managed) is acceptable for the product, or
   whether hosting should require a second radio.

## 10. Reproduce

```sh
cd tools/spikes/s2-link-host
cargo run --offline -- inspect                 # radio, combos, IR channels, privileges
cargo run --offline -- plan                    # exact commands, LINK_OFFER fields
cargo run --offline -- guard --iface wlan1 --seconds 60 &   # station health
cargo run --offline -- host --iface wlan0 --channel 149 --sacrifice-wifi --keep
nmcli -f SSID,CHAN,SECURITY dev wifi list ifname wlan1 --rescan yes
cargo run --offline -- teardown --iface wlan0 --restore <previous-profile>
```
