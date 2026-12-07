# Architecture Decision Records

Significant decisions are recorded here, one file per decision, numbered in order.

| ADR | Title | Status |
|---|---|---|
| `0000-template.md` | Template to copy. | — |
| `0001-own-protocol.md` | Own protocol; no Quick Share/Nearby interoperability. | accepted |
| `0002-wire-encoding.md` | Explicit binary layout on the wire instead of protobuf/CBOR. | proposed |
| `0003-direct-link-hosting.md` | Which side hosts the direct link and how the other joins. | **open** — pending spikes S2–S4 |
| `0004-noise-sas-and-trusted-devices.md` | Noise `XX` for pairing, `KK` for trusted peers; SAS and QR derivation. | proposed |
| `0005-name.md` | Availability of the name "Qurb". | proposed |
| `0006-ble-discovery-advertisement.md` | One 128-bit UUID per advertisement, provisional 10-byte payload budget. | proposed |
