# ble-probe

Throwaway Linux-side probe for Phase 0 spike S1 (see `PLAN.md` §0.2). It talks to BlueZ over D-Bus
through `bluer`, so `bluetoothd` must be running and your user must be allowed to control the
adapter. Nothing under `crates/` imports it.

## Build

```sh
cargo build -p ble-probe
```

## Scan

```sh
cargo run -p ble-probe -- scan --duration 15
```

Prints one JSON object per LE event to stdout and appends the same lines to
`docs/captures/ble-<UTC timestamp>.jsonl` (git-ignored). Run it from the repository root so the
default `--out-dir` lands in `docs/captures/`.

| Flag | Meaning |
|---|---|
| `--duration SECONDS` | Stop after N seconds; without it the scan runs until Ctrl-C. |
| `--uuid UUID` | Only report advertisements carrying this service UUID (client-side filter; other devices are still scanned). |
| `--adapter NAME` | Use a specific adapter, e.g. `hci0`; defaults to BlueZ's default. |
| `--out-dir DIR` | Capture directory, created if missing. |

Record fields: `ts` (UTC, RFC 3339), `event` (`device_added`, `property_changed`, `device_removed`),
`address`, `address_type`, `name`, `uuids`, `service_data`, `manufacturer_data`, `rssi`,
`tx_power`.

- Each repeated advertisement is reported as `property_changed`, so the capture shows how often and
  how promptly a peer is seen.
- BlueZ also lists cached devices it is not currently hearing: those appear with `rssi: null`.
- Service and manufacturer data payloads are lowercase hex; manufacturer keys are company
  identifiers in hex (`0x004c`).

## Advertise

```sh
cargo run -p ble-probe -- advertise \
  --uuid 6d2f9c1e-6a1b-4f2e-9c3d-8a7b6c5d4e3f \
  --data 0102ff \
  --duration 30
```

| Flag | Meaning |
|---|---|
| `--uuid UUID` | 128-bit service UUID to advertise (required). |
| `--data HEX` | Service data payload, lowercase or uppercase hex, optional. |
| `--name NAME` | Optional local name. |
| `--duration SECONDS` | Stop after N seconds; without it the advertisement stays until Ctrl-C. |
| `--adapter NAME` | Use a specific adapter. |

The advertisement lives as long as the process, in `Type::Peripheral` mode (connectable).

Layout depends on whether there is a payload, because a 128-bit UUID costs 18 of the 31 bytes a
legacy advertisement has:

- without `--data`: the UUID goes into the Service UUIDs list;
- with `--data`: the UUID is carried once, as the key of the Service Data field, together with the
  payload.

Listing the UUID *and* adding service data for it does not fit in 31 bytes; BlueZ rejects such a
registration. On a legacy-only controller the service-data form leaves 10 bytes of payload — see
[`../spikes/S1-ble-advertising.md`](../spikes/S1-ble-advertising.md) for the measurement.
