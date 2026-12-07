# 0004 — Noise patterns, SAS and QR pairing, trusted reconnects

- **Status:** proposed
- **Date:** 2026-12-07
- **Deciders:** project owner
- **Related:** [spec §7](../spec/qurb-protocol.md), PLAN.md decisions D6/D7,
  [threat model](../spec/threat-model.md)

## Context

Every session must be confidential, integrity-protected and mutually authenticated, and there are
two situations to cover:

1. **First contact** between two devices that have never met. Nothing is trusted, including the
   peer's long-term key, so a human must take part — otherwise an active MITM is indistinguishable
   from the peer.
2. **Later sessions** with a device the user has paired. No human should be asked anything; the
   stored long-term keys must authenticate silently, and should not be re-established from scratch.

PLAN.md fixes the framework (Noise via `snow`) and the pairing idea (numeric comparison or QR), and
forbids hand-rolled primitives. This ADR picks the patterns and the derivation details, which the
spec then states normatively.

## Options

### Handshake pattern

| Pattern | First contact | Later sessions | Notes |
|---|---|---|---|
| `XX` only, everywhere | Works: static keys exchanged and authenticated, then SAS. | Works, but reveals the responder's static key to anyone who connects, and reads as a "new device" every time. | Simplest code path; loses identity hiding on reconnects. |
| **`XX` for pairing, `KK` for trusted** (chosen) | `XX` gives mutual authentication with no prior knowledge. | `KK` authenticates both sides from the first message and hides both static keys; failure is exactly "this key is not the one I stored". | Two patterns to wire, but the same crypto parameters; `snow` supports both. |
| `XX` + `IK` | `XX`. | `IK` hides the initiator's identity and needs only the responder's key — but the responder learns the initiator only in message 3 and cannot refuse early. | Saves nothing over `KK` here: both are paired, both have both keys. |
| `NN` (no authentication) | No. | No. | Would rely entirely on the SAS; rejected as too weak. |

Parameters for both: `25519`, `ChaChaPoly`, `SHA-256`. ChaChaPoly because it is fast without AES
hardware (the Android side may lack a usable AES-GCM path in the chosen implementation) and
constant-time in software; SHA-256 because it is the Noise default, is needed for the file digests
anyway, and keeps the dependency surface small.

### First-contact verification

| Method | Security | Usability | Notes |
|---|---|---|---|
| **Numeric comparison (SAS)** (chosen as default) | MitM detectable with probability `1 - 10^-6` per attempt; requires both users to compare 6 digits. | One glance and one tap on each side. | Works with no camera, no extra permission, on any phone. |
| **QR** (chosen as the second method) | Physical-channel authentication of both sides in one scan, if the QR carries a per-pairing secret that the scanner must prove. | Fastest when the phone is already in hand and the laptop screen is visible. | Needs a camera permission and a screen; the proof binds it to the handshake. |
| SAS typed from one screen into the other | Equivalent security to comparing. | Slowest and error-prone. | Rejected for v0. |
| No verification ("trust on first use") | A MITM at first contact is undetectable. | Very easy. | Rejected: violates PLAN.md §3. |

## Decision

1. **`Noise_XX_25519_ChaChaPoly_SHA256`** for first contact; **`Noise_KK_25519_ChaChaPoly_SHA256`**
   for sessions with a stored trusted device. Prologue is the ASCII string `qurb/v0` in both cases.
2. **SAS**: `sas_material = HMAC-SHA256(key = handshake_hash, message = "qurb/v0/sas")`, code is the
   first 8 bytes big-endian modulo 10^6, zero-padded to six digits. It is displayed on both devices
   and both users must confirm; a confirmation is a session-layer message, sent after the handshake
   completes.
3. **QR**: the displaying device generates `qr_secret` (32 random bytes) valid for 120 s and puts its
   `DeviceId`, static public key, name and secret in the URI. The scanning device runs `XX`, pins the
   responder's static key from the QR, and proves it saw the secret with
   `HMAC-SHA256(qr_secret, "qurb/v0/qr-proof" || h_after_msg2)` inside its handshake payload. One
   scan authenticates both directions; the responder refuses a reused secret.
4. **Trusted reconnect binds both keys**: the trusted record holds the peer's static key; a `KK`
   failure is `AUTHENTICATION_FAILED`, surfaced to the user, and never triggers an automatic re-pair.
5. **Per-pair advertisement key**: `adv_key = HMAC-SHA256(pair_handshake_hash, "qurb/v0/adv-key")`,
   used for the rotating 48-bit `adv_id` in BLE advertisements. Deriving it from the pairing
   transcript avoids a second key agreement and keeps one root of pair secrecy.

`XX` message 1's payload is empty and carries nothing trusted, because in `XX` that payload is not
covered by any MAC.

## Consequences

Easier:

- Two clear cases internally: "unknown peer" and "known peer", each with one pattern and one code
  path in `qurb-core`.
- Reconnects need no UI at all, and identity is hidden on the wire in the `KK` case.
- SAS and QR share the same handshake, so the QR flow costs only a proof field and a key pin — no
  second pattern, no second transcript.

Harder:

- Two Noise patterns and their state machines must both be tested (states, failures, re-attach).
- `KK` requires the peer's static key *before* connecting, so a lost trust record means a re-pair;
  there is deliberately no "cached session" fallback.
- The QR secret is a bearer token for 120 s; the UI must not keep a QR on screen indefinitely, and
  the responder must invalidate it after one successful proof.
- SAS confirmation is a protocol state (both sides must confirm before an offer is accepted), which
  adds two messages and a timeout to the session state machine.

## Revisit

If a later version adds multi-device pairing (one user, several devices), the QR path is the natural
place to hang a group key — the pattern choice itself does not need to change.
