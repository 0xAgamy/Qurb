# 0001 — Own protocol, no interoperability with Quick Share/Nearby

- **Status:** accepted
- **Date:** 2026-12-07
- **Deciders:** project owner (PLAN.md decision D1)
- **Related:** PLAN.md §0, [spec](../spec/qurb-protocol.md)

## Context

Qurb's headline feature needs three things at once: BLE discovery, a direct Wi-Fi link between a
Linux host and an Android phone, and a transfer protocol between two installations of the same
software, all while the laptop keeps its own network. Three routes were available:

1. **Interoperate with Google Quick Share/Nearby Sharing.** Maximum reach, but the protocol is not
   documented; using it means reverse engineering, tracking undocumented changes, and depending on
   Google Certificates/account attestation for some flows. It can break at any Play Services update,
   and the legal position of a clean-room implementation is uncomfortable for a GPL project.
2. **Interoperate with an open protocol (LocalSend-style).** Documented, but designed for
   device-to-device over an existing LAN: no BLE discovery, no direct-link upgrade, no pairing story
   of its own. Adopting it would leave the differentiator unimplemented.
3. **Define Qurb's own protocol, published as a specification.**

## Decision

Qurb defines and publishes its own protocol (`docs/spec/qurb-protocol.md`). It does not interoperate
with, nor reverse engineer, Quick Share/Nearby or any other third-party protocol. Interoperability
bridges may be added later as an explicitly separate, optional mode (PLAN.md Phase 9), only where
documented and legally clean.

## Consequences

Easier:

- Every design choice serves Qurb's requirements: BLE-first discovery, rotating identifiers, a
  direct-link upgrade, a consent model that fits file transfer.
- No dependency on Play Services, Google attestation or undocumented behaviour; no reverse
  engineering to maintain.
- The specification is a deliverable in its own right: reviewable, versioned, and implementable by
  others (including a second implementation for conformance testing).

Harder:

- **Both endpoints must run Qurb.** No transfer to a phone that does not have the app; adoption is
  the cost.
- We own the security of the protocol: handshake choice, pairing, framing and every error path. This
  is mitigated by composing Noise (`snow`) instead of designing crypto, by test vectors, by an
  early threat model and by public review before 1.0.
- We own the interoperability burden: two implementations (Rust, Kotlin) must agree on vectors, and
  a protocol change is a spec change.
- Time: roughly two extra weeks in Phase 0 compared with adopting an existing protocol, per PLAN.md.
