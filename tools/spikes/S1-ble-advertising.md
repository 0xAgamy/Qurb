# S1 — BLE advertising: Linux-side notes

- **Status:** in progress — Linux side implemented and measured, cross-device checks pending;
  decision recorded in [ADR-0006](../../docs/adr/0006-ble-discovery-advertisement.md)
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

## Pending (needs the phone)

1. Android advertiser ↔ Linux scanner: does `ble-probe scan --uuid <uuid>` see the phone
   repeatedly, and at what interval? Note that a payload-carrying advertisement carries the UUID in
   the Service Data field, so an Android `ScanFilter` on the service UUID may not match it.
2. Linux advertiser ↔ Android scanner: with `--data`, is the phone's `ScanFilter` able to select the
   advertisement, and what does it deliver for service data?
3. Android's own legacy/extended limits and the user prompts/quirks per phone model.
4. Record the phone model and Android version in `docs/device-matrix.md`.

Capture files live in `docs/captures/*.jsonl` and are not committed; attach the relevant ones to the
spike result when the cross-device runs happen.
