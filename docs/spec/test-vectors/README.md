# Test vectors

Known-answer vectors shared by every Qurb implementation, so a Rust and a Kotlin (or any third-party)
implementation can be checked against the same data instead of against each other
([spec Appendix B](../qurb-protocol.md), PLAN.md §0.3).

**Status:** format fixed, vectors not generated yet. They are produced in Phase 1 together with
`qurb-proto`, from the same code that the tests exercise, and then frozen as files here.

## Format

One JSON file per group, `NN-<group>.json`:

```json
{
  "group": "adv-id",
  "spec": "0.1",
  "generated": "2026-12-07",
  "vectors": [
    {
      "id": "adv-id-trusted-epoch-zero",
      "description": "TRUSTED advertisement id for the fixed adv_key at epoch 0",
      "inputs": { "adv_key": "00…", "epoch": 0 },
      "expected": { "adv_id": "…", "adv_flags": 1 }
    }
  ]
}
```

Rules:

- Byte strings are lowercase hex, no `0x`, no separators. Integers are JSON numbers (values stay
  below 2^53 so no precision is lost).
- `inputs` and `expected` are named, not positional: a vector names each field exactly as the spec
  does.
- **Negative vectors are vectors too**: they carry `"expected_error": "<ERROR_CODE>"` instead of
  `expected`, e.g. a frame whose `body_len` disagrees with its body, or a non-minimal varint.
- A vector file is never edited in place once an implementation depends on it; a changed expectation
  is a spec change with a changelog entry, and gets a new `id`.
- Every vector carries the `spec` version it was generated for.

## Inventory

| File | Covers | Spec |
|---|---|---|
| `00-identity.json` | `DeviceId` derivation from fixed static public keys; name sanitization accept/reject cases. | §4.1, §4.2 |
| `01-advertisement.json` | 10-byte payload encode/decode: both layouts (service-UUID list and service-data key), each flag combination, reserved bytes ignored, future version nibble ignored. | §5.1.1 |
| `02-adv-id.json` | `adv_key` and `adv_id(e)` for fixed pair secrets and epochs `0`, `1`, `2^32`, plus `e-1`/`e+1` skew matches and a mismatch. | §5.1.4 |
| `03-sas.json` | SAS codes for fixed handshake hashes, including padding (`000123`) and the 8-byte modulo boundary. | §7.3 |
| `04-qr-proof.json` | `qr_proof` for fixed secrets and `h_after_msg2`; wrong-secret and reused-secret cases. | §7.5 |
| `05-frames.json` | Byte-exact encoding of every message type in §8.4: `OFFER` with 0/1/many items, `DATA` at `CHUNK_SIZE`, `ACK`, `COMPLETE`, `CANCEL`, `ERROR`, `LINK_OFFER` with and without credentials, `PING`. | §8.2–8.4 |
| `06-frames-invalid.json` | Truncated bodies, `body_len` > `FRAME_BODY_MAX`, unknown type in `0x40–0x7F` (ignored), non-minimal varint, `ITEM_NAME_MAX_BYTES` overflow, name with `/`, `\`, NUL, `.`, `..`. | §2.1, §8.2, §10.1 |
| `07-handshake-xx.json` | Full `XX` transcript with `snow`'s test-only fixed ephemeral keys and the `qurb/v0` prologue: message bytes, handshake hash, SAS, and the first transport message in each direction. | §7.1–7.3 |
| `08-handshake-kk.json` | The same for `KK` with a stored pair of static keys, plus a wrong-static-key case that must fail with `AUTHENTICATION_FAILED`. | §7.1, §7.4 |
| `09-errors.json` | Code ↔ name table, completeness check (every code in §11.2 has a vector entry) and unknown-code handling. | §11.2 |

## Generating handshake vectors

Noise normally randomises ephemeral keys, so `XX`/`KK` transcripts are not reproducible. `snow` has
`Builder::fixed_ephemeral_key_for_testing_only`, which is what the vector generator uses and what a
conforming implementation must use when replaying `07`/`08`. Production code must never call it; the
vectors exist to prove the *composition* (pattern, prologue, payload layout, SAS derivation), not to
reproduce randomness.

## What vectors do not cover

Timing, discovery reliability, platform prompts, direct-link behaviour and BLE payload limits belong
to the spikes and the device matrix, not here.
