# Qurb Protocol Specification

| | |
|---|---|
| Document version | 0 (draft, unreviewed) |
| Protocol version | `0.1` (see §12) |
| Date | 2026-12-07 |
| Status | **Draft for review.** Nothing here is frozen; the items indexed in §14 are open. |
| Normative language | RFC 2119 keywords (`MUST`, `SHOULD`, `MAY`, …) |

This document is the source of truth for what Qurb speaks. Implementations follow it, not the other
way round. Where it is silent or ambiguous, the correct action is to amend this document or an ADR —
not to improvise on the wire.

## 1. Introduction

### 1.1 Goal

Qurb moves files between two nearby devices — a Linux computer and an Android phone — with as little
user work as possible, including when the two devices share **no network at all**: the laptop keeps
its own Wi-Fi connection while a direct link to the phone is created for the transfer.

### 1.2 Non-goals (v0)

- Interoperability with Google Quick Share/Nearby or any other existing protocol.
- Multi-hop, many-to-many or cloud relaying. A session is always exactly two devices.
- Streaming or remote file access. Transfers are whole files with an explicit accept step.
- Folders, symbolic links, permissions and extended attributes.
- Resumable transfers. v0 reserves space for them (§11.6) but does not implement them.
- Anonymity. Peers learn each other's long-term public keys and device names when they pair.

### 1.3 Design constraints

1. **Specification first.** Every constant on the wire is defined here (§3) before it is coded.
2. **No new cryptography.** Qurb composes the Noise Protocol Framework (X25519 + ChaChaPoly +
   SHA-256) with standard KDF/MAC constructions from audited libraries. It defines no primitive,
   no mode and no key schedule of its own beyond what §7 describes.
3. **Small core, injected I/O.** Discovery, links and file I/O are traits; the protocol is pure.
4. **Legacy-advertising baseline.** Ble advertisements fit a legacy 31-byte advertisement with a
   single 10-byte service-data payload (ADR-0006).
5. **Consent before bytes on disk.** A receiver writes nothing but an empty temporary file before the
   user accepts an offer.

## 2. Conventions

- `MUST`, `MUST NOT`, `SHOULD`, `REQUIRED`, `SHALL`, `SHOULD NOT`, `RECOMMENDED`, `MAY`,
  `OPTIONAL`.
- **Byte order:** every multi-byte integer is **little-endian**. Both target languages run on
  little-endian hardware; the choice is fixed here so vectors are unambiguous.
- **Integer types:** `u8`, `u16`, `u32`, `u64` are unsigned, fixed width. `varint` is a QUIC-style
  base-128 varint (§2.1).
- **Byte strings** are raw octets. **Text** is UTF-8; implementations MUST reject invalid UTF-8 in
  place of replacing it (a peer must not be able to smuggle undecodable names into a filesystem).
- **`[16]`, `[32]`** denote fixed-length byte strings.
- **Hex** in this document is lowercase unless stated otherwise.
- **"MUST close"** means: send an `ERROR` frame if a session exists and the channel is usable, then
  close the channel; never half-close silently.
- A receiver of an unknown **message type** ignores the frame (and MAY log it); an unknown **field**
  inside a known message is impossible, because the field layout of a type is fixed within a
  protocol major version (§12).

### 2.1 Varint

```
0xxxxxxx                             7-bit value, 1 byte
1xxxxxxx xxxxxxxx                    14-bit value, 2 bytes
...
```

Up to 8 bytes total (56-bit value). A decoder MUST reject encodings longer than necessary
(non-minimal) and values above 2^56−1. Varints are used only where a length or count is genuinely
variable; fixed message fields stay fixed-width so field offsets never depend on earlier values.

### 2.2 Terminology

| Term | Meaning |
|---|---|
| **Device** | One installation of Qurb. Owns one long-term static key pair. |
| **Peer** | Another device seen or connected to. |
| **Session** | One authenticated, encrypted conversation between two devices, possibly carried over several successive *channels*. |
| **Channel** | One transport instance carrying a session's frames: a TCP connection on a LAN, or a BLE GATT link. |
| **Direct link** | A Wi-Fi link created for the transfer itself (P2P group or soft AP), independent of any existing network. |
| **Offer** | A request to transfer a manifest of items, which the receiver accepts or rejects. |
| **Item** | One file in an offer. |

## 3. Constants registry

Every constant on the wire, every timeout and every size limit has an ID. Code refers to these IDs in
comments. Values marked **provisional** are choices not yet validated by a spike or benchmark and may
change before the protocol is frozen; changing one is a spec change, not a code change.

### 3.1 Identity and discovery

| ID | Name | Value | Notes |
|---|---|---|---|
| C1 | `QURB_SERVICE_UUID` | `b8399b4e-5aa0-4b96-96f7-84bd32efb690` | Randomly generated 128-bit UUID; 16-bit UUIDs are SIG-assigned and must not be used (ADR-0006). |
| C2 | `DEVICE_ID_BYTES` | 16 | `DeviceId`; see §4.1. |
| C3 | `ADV_PAYLOAD_BYTES` | 10 | Service-data budget: measured as the legacy ceiling on both BlueZ and an Android 10 advertiser (S1). Extended advertising carries more but is never required. |
| C4 | `ADV_VERSION` | 0 | High nibble of byte 0. |
| C5 | `ADV_EPOCH_SECONDS` | 900 | AdvId rotation period (provisional). |
| C6 | `ADV_EPOCH_SKEW` | 1 | Receiver accepts epochs `e-1 … e+1`. |
| C7 | `ADV_ID_BYTES` | 6 | Truncated MAC / random nonce. |
| C8 | `MDNS_SERVICE` | `_qurb._tcp.local` | LAN discovery; see §5.2. |
| C9 | `TRUSTED_DEVICES_MAX` | 128 | Bounds the work done per advertisement: 3 × 128 MACs. |
| C10 | `DEVICE_NAME_MAX_BYTES` | 64 | UTF-8, sanitized (§4.2). |
| C11 | `QR_TTL_SECONDS` | 120 | Lifetime of a QR pairing window (§7.5). |
| C12 | `LAN_FRESHNESS_SECONDS` | 60 | How long an mDNS sighting counts as "reachable on this LAN" (§6.1). |

### 3.2 Channels, handshake and session

| ID | Name | Value | Notes |
|---|---|---|---|
| C20 | `RECORD_LEN_BYTES` | 2 | Length prefix on every Noise message (§6.3). |
| C21 | `HANDSHAKE_TIMEOUT_MS` | 10 000 | From first byte on a channel to handshake complete. |
| C22 | `FRAME_HEADER_BYTES` | 4 | §8.2. |
| C23 | `FRAME_BODY_MAX` | 32 768 | Largest message body. |
| C24 | `PING_INTERVAL_MS` | 30 000 | Keepalive on an idle session. |
| C25 | `FRAME_IDLE_TIMEOUT_MS` | 120 000 | No frame at all → close the session. |
| C26 | `SESSION_ID_BYTES` | 16 | Chosen by the initiator. |
| C27 | `SAS_DIGITS` | 6 | Numeric comparison code. |
| C28 | `MAX_SESSIONS_PER_DEVICE` | 1 | v0 allows one active session; extras are refused (provisional). |
| C29 | `PAIRING_TIMEOUT_MS` | 120 000 | From `PAIR_CONFIRM_REQ` to both confirmations (§7.5, §11.3). |

### 3.3 Transfer

| ID | Name | Value | Notes |
|---|---|---|---|
| C40 | `CHUNK_SIZE` | 16 384 | Data bytes per `DATA` frame (provisional; benchmark in S5). |
| C41 | `ACK_WINDOW_CHUNKS` | 16 | Sender may have this many unacknowledged chunks in flight. |
| C42 | `ACK_EVERY_CHUNKS` | 8 | Receiver acks at least this often. |
| C43 | `ITEMS_MAX_PER_OFFER` | 256 | |
| C44 | `ITEM_NAME_MAX_BYTES` | 255 | §10.1. |
| C45 | `OFFER_MAX_BYTES` | 1 TiB (2^40) | Total of all items; larger offers are rejected. |
| C46 | `BLE_ONLY_MAX_BYTES` | 262 144 | Largest offer Qurb may push over BLE alone (provisional, §9.6). |
| C47 | `MIME_MAX_BYTES` | 127 | Optional media type. |
| C48 | `ERROR_DETAIL_MAX_BYTES` | 200 | |

### 3.4 Direct link

| ID | Name | Value | Notes |
|---|---|---|---|
| C60 | `LINK_SECRET_BYTES` | 32 | Random per-session link secret; encoded for the chosen link kind. |
| C61 | `LINK_ATTACH_TIMEOUT_MS` | 20 000 | Host waits this long for the joiner's new channel. |
| C62 | `LINK_VALIDITY_SECONDS` | 60 | Credentials expire; expiry is checked inside the encrypted session. |

## 4. Identities

### 4.1 Keys and identifiers

Each device generates, once, a **static key pair** for the Noise DH (`25519`) and stores the private
key encrypted at rest on its platform (Linux: file with mode 0600 in the user's config dir; Android:
Keystore-backed storage). Leaking the static key is equivalent to impersonating the device.

```
DeviceId = SHA-256("qurb/v0/device-id" || 0x00 || static_public_key)[0..16]
```

`DeviceId` is stable, public and non-secret: it is present in LAN announcements and inside the
encrypted session. It is **not** an authentication token — the static key is.

### 4.2 Device name

A human label (`DEVICE_NAME_MAX_BYTES`), set by the user, shown in pairing and transfer UI. It is
**untrusted input**:

- Reject invalid UTF-8 and any byte `< 0x20` or `= 0x7F`.
- Trim leading/trailing ASCII whitespace; an empty result becomes `"Unknown device"` at display time.
- Receivers MUST NOT use the peer's name to choose a path, a link or an identity.

A peer's name may change between sessions; `DeviceId` may not. When they disagree, `DeviceId` wins.

### 4.3 Trusted device record

Created only by a completed pairing (§7.5):

| Field | Meaning |
|---|---|
| `device_id` | `[16]` |
| `static_public` | `[32]` |
| `name` | Last seen name (informational). |
| `adv_key` | `[32]` per-pair advertisement key, derived in §5.1.4. |
| `paired_at` | Unix seconds. |
| `verified_via` | `sas` or `qr`. |

Records are used for exactly three things: verifying advertisements, choosing the Noise `KK`
pattern, and showing a familiar name. They are not a general-purpose ACL.

## 5. Discovery

Two channels carry discovery: BLE advertisements (works with no shared network) and mDNS (only on a
LAN). Neither is authenticated; both are hints that lead to a handshake that is.

### 5.1 BLE advertisement

#### 5.1.1 Layout

Per ADR-0006 the service UUID appears **once** per advertisement, as the key of the Service Data
field, and the payload is 10 bytes:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 1 | `version_flags` | high nibble: `ADV_VERSION` (0). low nibble: flags below. |
| 1 | 1 | `capabilities` | Low 8 bits of the capability bitmap (§5.1.2). |
| 2 | 6 | `adv_id` | `ADV_ID_BYTES`. |
| 8 | 2 | `reserved` | Senders MUST set zero; receivers MUST ignore. |

Flags (low nibble of byte 0):

| Bit | Name | Meaning |
|---|---|---|
| 0x1 | `TRUSTED` | `adv_id` is the MAC form of §5.1.4, verifiable by paired peers. |
| 0x2 | `PAIRING` | This device currently accepts new pairings. |
| 0x4 | `VISIBLE_ALL` | Advertising beyond paired peers (mode "visible"). |
| 0x8 | reserved | MUST be 0; receivers MUST ignore. |

An advertisement with `version_flags >> 4 != 0` is a newer protocol version: a receiver MUST ignore
it rather than guess (§12).

#### 5.1.2 Capability bitmap

| Bit | Name | Meaning |
|---|---|---|
| 0x0001 | `LAN_TCP` | Reachable over mDNS + TCP on a shared LAN. |
| 0x0002 | `BLE_GATT` | Accepts sessions over a BLE GATT link (§6.4). |
| 0x0004 | `LINK_HOST` | Can host a direct link (may be absent when the radio cannot do AP + station). |
| 0x0008 | `LINK_JOIN` | Can join a direct link hosted by the peer. |
| 0x0010 | `QR_PAIRING` | Can display a pairing QR (§7.5). |
| 0x0020 | `RESUME` | Reserved; MUST be 0 in v0. |
| 0x0040–0x8000 | reserved | MUST be 0 in v0. |

Capabilities are **hints**: they are unauthenticated until the handshake. A session MUST NOT skip
authentication because an advertisement claimed a capability, and MUST fall back (§9.6) when the
capability turns out to be wrong.

#### 5.1.3 Epoch

`epoch = floor(unix_seconds / ADV_EPOCH_SECONDS)`, as a `u64`. Both devices must be within
`ADV_EPOCH_SKEW` epochs of each other for a `TRUSTED` advertisement to be recognised; phones and
laptops normally agree well within 15 minutes. A device that is off by more than one epoch sees an
unknown peer instead of a trusted one — the session then requires pairing again, which is the safe
failure.

#### 5.1.4 `adv_id` derivation

Per pair, the advertisement key is derived from the **pairing handshake hash** (which already binds
both static keys, §7.2):

```
adv_key = HMAC-SHA256(key = pair_handshake_hash, message = "qurb/v0/adv-key")
adv_id(e) = HMAC-SHA256(key = adv_key, message = "qurb/v0/adv-id" || le64(e))[0..6]
```

Deriving from the handshake hash rather than from a static-static DH keeps one source of pair
secrecy: the same value the SAS was shown from cannot be recomputed by an observer, and nothing new
is invented.

`adv_id` is then truncated to 48 bits, so a match has a false-positive probability of about
`2^-48` per peer per attempt. A match is a *hint*: it selects which stored device to authenticate
against, and the session must still succeed with `KK` against that device's static key before
anything is transferred. Receivers MUST verify by attempting `adv_key` for epochs
`e-ADV_EPOCH_SKEW … e+ADV_EPOCH_SKEW` and MUST stop after `TRUSTED_DEVICES_MAX` candidates.

#### 5.1.5 Public (unpaired) mode

When `TRUSTED` is not set, `adv_id` is 6 fresh random bytes per epoch. It is not linkable to any
identity and MUST NOT be used for anything except de-duplicating sightings while it lasts. A device
in this mode is authenticated only by the pairing flow; until pairing completes, the SAS/QR step is
MANDATORY.

#### 5.1.6 Visibility modes

| Mode | Advertisement | Notes |
|---|---|---|
| Hidden | None. `MUST NOT` advertise; stop any registration. | |
| Visible (10 min) | `VISIBLE_ALL` + `PAIRING` while the window is open, random `adv_id`. | Window length is a UI policy, not a protocol value. |
| Trusted only | `TRUSTED`; `PAIRING` set only while a pairing window is open. | Default after the first pairing. |

A device MUST stop advertising when its visibility window ends, on session teardown if it was
advertising only for that session, and on process exit.

#### 5.1.7 Matching, as a receiver

```
1. Qurb UUID present as service-data key (or, for legacy peers, in the service-UUID list)?
   No  -> not ours.
2. Payload shorter than ADV_PAYLOAD_BYTES? -> not usable; MAY still show as "unknown Qurb peer".
3. version nibble != 0? -> ignore (future version).
4. TRUSTED set? -> try adv_id against stored adv_keys for the accepted epochs.
                    match -> known peer (alone is not authentication)
                    no match -> unknown peer
   TRUSTED clear? -> unknown peer, random id.
5. Surface the peer to the UI, with its capabilities; discovery never blocks on I/O.
```

> **Measured constraint (S1, 2026-12-07).** An Android `ScanFilter.setServiceUuid` returned **zero**
> records for a payload-carrying advertisement while an unfiltered scan on the same phone saw that
> advertiser 9 times in 43 s. Because the UUID is the service-data *key* and not in the UUID list,
> a scanner MUST match on service data (or scan unfiltered and match in code). A UUID-list filter
> alone cannot discover Qurb and is an implementation bug, not a tuning choice.
>
> The reverse direction is asymmetric by an order of magnitude — the same phone's legacy
> advertisement reached a BlueZ scanner every ~106 ms, while a BlueZ advertisement reached the phone
> every ~3.9 s. Discovery timeouts and UI "still searching" states must be sized for the slower
> direction, not the faster one.
>
> A `setServiceData` filter matches a layout-1 advertisement (exact, and with a mask), and
> `setServiceUuid` matches layout 2 — so an Android implementation MAY add both filters (Android ORs
> them) or scan unfiltered; what it MUST NOT do is filter on the UUID alone.
>
> Measured screen-off behaviour (S1): advertising continues unchanged, **scanning stops** — 0 records
> in 35 s with the screen asleep, resuming on wake. A receiver MUST therefore run discovery inside a
> foreground service (Phase 5); an activity alone cannot hear a peer while the phone is in a pocket.

#### 5.1.8 Advertising behaviour

- With a payload, the UUID goes into the Service Data field; without one, into the service-UUID
  list. Receivers MUST accept both (ADR-0006).
- No local name and no TX-power field in advertisements that carry the discovery payload: a legacy
  advertisement has no room for them next to an 18-byte UUID.
- A device MUST re-register its advertisement at each epoch boundary so `adv_id` rotates, and MUST
  keep the advertisement registered while transferring if it is the one being discovered.
- Extended advertising is optional and MUST only be used when both ends are known to support it
  (never inferred from an advertisement).

### 5.2 LAN discovery (mDNS)

On a shared network, a device MAY publish `_qurb._tcp.local` (C8) with:

| Record | Value |
|---|---|
| `SRV` | target host and the TCP port it listens on. |
| `TXT` `id` | `DeviceId`, 32 hex characters. |
| `TXT` `v` | `0.1` — protocol major.minor. |
| `TXT` `n` | Device name, UTF-8, already sanitized as in §4.2. |

Rules:

- mDNS results are unauthenticated. `id` selects which trusted record to try; it never proves
  anything.
- A device with more than one interface MAY publish on each; a listener MUST ignore records whose
  SRV target is not routable from the interface it heard them on.
- Implementations MUST NOT treat mDNS as a discovery substitute: a device that is visible on the
  LAN still advertises over BLE when it wants to be found without a shared network.

## 6. Channels

### 6.1 Choosing the first channel

```
1. Peer known on the LAN (mDNS heard within `LAN_FRESHNESS_SECONDS`, C12) and both peers have LAN_TCP?
   -> TCP, initiator connects.                     [preferred: fastest to establish]
2. Else peer advertises BLE_GATT? -> connect the GATT link (§6.4) and handshake there.
3. Else -> fail with NO_CHANNEL (§11.2).
```

Whichever side started a session is the **initiator** for handshake purposes; the other is the
**responder**. Either side MAY initiate; both sides MUST implement both roles.

A device MUST NOT initiate more than one session to the same peer at a time
(`MAX_SESSIONS_PER_DEVICE`), and MUST coalesce a double-initiation (both sides connecting
simultaneously) by keeping the session whose `SessionId` compares lower bytewise and closing the
other with `ERROR(DUPLICATE_SESSION)`.

### 6.2 TCP link

- The listener accepts only on addresses of interfaces owned by Qurb's transport layer. Bridged
  Docker/libvirt interfaces and loopback are excluded by configuration, not by protocol.
- A channel is a byte stream: `MUST` be treated exactly as described in §6.3; no favour to TCP's
  packet boundaries.
- TLS is not used; Noise provides confidentiality, integrity and authentication.
- TCP keepalive and Nagle are transport details; Qurb's own `PING`/timeout rules (§8.5) apply
  regardless.

### 6.3 Channel framing

Every Noise message — handshake message or transport message — is preceded by its length:

```
record := le16(len) || noise_message[len]
```

`len` counts the bytes of `noise_message`, which is the ciphertext **including** its 16-byte AEAD
tag. `len` MUST be at least 16 (an empty plaintext still carries a tag) and at most 65 535. A reader
MUST reject `len` below 16 or above the Noise maximum for the negotiated parameters and close the
channel.

Recording the length outside the encryption is what Noise itself prescribes (`snow` truncates its
output to this size), and it leaks nothing but message sizes, which are fixed by `CHUNK_SIZE` during
transfers.

### 6.4 BLE GATT link

The advertising device is the GATT **peripheral** (server); the scanner is the **central** (client).
Appendix A defines the service and characteristics. The GATT link is a byte stream in each
direction:

- central → peripheral: writes to `c2p`;
- peripheral → central: notifications on `p2c`.

`c2p` writes use **Write Request** (ATT response) in v0, not Write Without Response: the ATT
response is the flow control, and BLE only carries handshakes and link-upgrade traffic. A writer
MUST NOT have more than one outstanding Write Request. `p2c` notifications MUST be enabled
(CCCD = 0x0001) before the peripheral sends anything; the peripheral MUST NOT send before the
central subscribes.

A GATT link exists to reach the peer without any network. It MUST NOT be used for bulk transfer
when a better channel exists (§9).

## 7. Handshake

### 7.1 Pattern choice

| Situation | Pattern | Why |
|---|---|---|
| Unknown peer (first contact) | `Noise_XX_25519_ChaChaPoly_SHA256` | Both static keys are exchanged and authenticated inside the handshake; nothing is trusted a priori. |
| Paired peer | `Noise_KK_25519_ChaChaPoly_SHA256` | Both static keys are already known; `KK` authenticates both sides from the first message and hides identities from an observer. |

Rationale and rejected alternatives: ADR-0004. Prologue: the ASCII bytes `qurb/v0` (9 bytes), with
no additional data. It keeps the two applications of these patterns (Qurb pairing, Qurb trusted
reconnect) from being confused with any other use of the same pattern.

### 7.2 Handshake payloads

`XX` messages 2 and 3, and both `KK` messages, carry a payload. Message 1 of `XX` carries an
**empty** payload: it is not covered by any MAC, so nothing may be trusted from it. `KK` message 1
is already encrypted and authenticated, so it carries a payload.

Payload encoding (`HO` = handshake offer, `HA` = handshake answer):

```
HO (initiator -> responder)
  proto_major      u16
  proto_minor      u16
  session_id       [16]        chosen by the initiator, random
  device_id        [16]
  capabilities     u16
  intent           u8          0x01 send, 0x02 receive, 0x03 either
  name_len         u8
  name             [name_len]  UTF-8, DEVICE_NAME_MAX_BYTES
  qr_proof_len     u8          0 in the SAS flow; 32 in the QR flow (HMAC, §7.5)
  qr_proof         [qr_proof_len]

HA (responder -> initiator)
  proto_major      u16
  proto_minor      u16
  session_id       [16]        echo of HO.session_id
  device_id        [16]
  capabilities     u16
  intent           u8
  name_len         u8
  name             [name_len]
  channel_epoch    u32         0 on the first channel; previous + 1 on a re-attach (§9.4)
  switch_reason    u8          0 none, 1 link_upgrade, 2 network_change
```

Rules:

- A peer MUST reject a payload whose `session_id` differs from the one it knows for this channel, or
  whose `channel_epoch` is not the expected value.
- `intent` is a hint for UI ordering; a `send` vs `receive` clash MUST be resolved by the side that
  initiated (the initiator's intent wins; the responder MUST adapt or fail with
  `INTENT_CONFLICT`).
- Unknown `intent` values MUST be treated as `either`.
- Field lengths are checked before allocation; `name` is sanitized (§4.2) and truncated to
  `DEVICE_NAME_MAX_BYTES`, never trusted as a path.
- In `XX`, once the responder's static key is known (after message 2), a peer that is pairing via QR
  MUST compare it with the QR's key and abort *before* sending message 3 (§7.5).

### 7.3 SAS derivation

After the handshake finishes, both sides hold the same handshake hash `h` (32 bytes, as returned by
the Noise implementation).

```
sas_material = HMAC-SHA256(key = h, message = "qurb/v0/sas")
sas_code     = be64(sas_material[0..8]) mod 10^6     // zero-padded to SAS_DIGITS
```

Using 64 bits before the modulo keeps the bias negligible (`2^64 mod 10^6` over `2^64`), so no
rejection sampling is needed. Both devices display the same `sas_code`; each user MUST confirm that
the other screen shows it (or press "codes match"). Only after both confirmations does the session
count as *pairing*.

SAS confirmation is carried at the session layer (`PAIR_*`, §8.4), not inside Noise: the handshake
must be allowed to finish before a human is asked anything.

### 7.4 Trusted reconnects

With a stored record, the initiator runs `KK`; both sides verify the peer's static public key
against the record before the handshake completes (Noise does this by failing the decryption). A
`KK` handshake that fails MUST be reported as `AUTHENTICATION_FAILED`, MUST NOT fall back to `XX`
automatically, and MUST be surfaced to the user (a key change is either a re-install or an attack).

### 7.5 Pairing flows

Both flows end by creating a trusted device record on **both** sides with the same `adv_key`.

**SAS flow (default).** `XX` handshake, empty `qr_proof`, then `PAIR_CONFIRM_REQ` /
`PAIR_CONFIRM` at the session layer; both sides send `PAIR_CONFIRM{accept=1}` and only then write
the record. A `reject`, a timeout (`PAIRING_TIMEOUT_MS`, §11.3) or a disconnect means no record is
written on either side.

**QR flow (`QR_PAIRING`).** The displaying device generates `qr_secret` (32 random bytes), shows a
QR valid for `QR_TTL_SECONDS`, and advertises with `PAIRING`. The payload:

```
qurb:v0:id=<32 hex>&pk=<64 hex>&n=<percent-encoded name>&s=<base64url(qr_secret)>
```

The scanner verifies `id == SHA-256("qurb/v0/device-id" || 0x00 || pk)[0..16]`, then runs `XX`
pinning `pk`, and sends in `HO`:

```
qr_proof = HMAC-SHA256(key = qr_secret, message = "qurb/v0/qr-proof" || h_after_msg2)
```

`h_after_msg2` is the handshake hash both sides hold at that point. The responder MUST reject a
wrong proof with `PAIRING_PROOF_FAILED` and MUST NOT accept the same `qr_secret` twice. This gives
mutual authentication in a single scan: the scanner proved it saw the screen, the screen-bound key
proved the device. The SAS is still displayed in the QR flow but needs no confirmation.

### 7.6 What a session may do before pairing completes

Nothing but pairing traffic. `OFFER` before a record exists on both sides MUST be rejected with
`NOT_PAIRED`; a receiver MAY still show the offer after the pairing completes, in the same session,
if both sides confirmed.

## 8. Session layer

### 8.1 Session state

```
Idle -> Handshaking -> (Pairing) -> Established -> Closing -> Closed
                          |               |
                          +-> Failed <----+
```

- `Established` begins once the handshake completes and, for an unpaired peer, pairing confirms.
- One session carries one transfer at a time (`MAX_SESSIONS_PER_DEVICE`, one offer in flight).
- A session survives a channel switch (§9.4) and nothing else. Process restart, channel loss without
  re-attach, or `FRAME_IDLE_TIMEOUT_MS` ends it.

### 8.2 Frame format

After the handshake, every plaintext message is framed inside one Noise transport message:

```
type      u8
flags     u8     MUST be 0 in v0; receivers ignore unknown bits
body_len  u16    <= FRAME_BODY_MAX
body      [body_len]
```

The 4-byte header and body are encrypted together as one Noise message; `RECORD_LEN_BYTES` prefixes
the ciphertext (§6.3). A receiver MUST reject `body_len` > `FRAME_BODY_MAX`, and MUST reject a body
whose parsed length disagrees with `body_len`.

### 8.3 Message types

| Code | Name | Direction | Purpose |
|---|---|---|---|
| 0x01 | `PAIR_CONFIRM_REQ` | both | Ask the peer to confirm the SAS (§7.3). |
| 0x02 | `PAIR_CONFIRM` | both | Confirm or reject pairing. |
| 0x10 | `OFFER` | sender → receiver | Manifest of items (§10.1). |
| 0x11 | `ACCEPT` | receiver → sender | Accept the whole offer. |
| 0x12 | `REJECT` | receiver → sender | Refuse the offer. |
| 0x13 | `DATA` | sender → receiver | One chunk (§10.3). |
| 0x14 | `ACK` | receiver → sender | Cumulative acknowledgement (§10.3). |
| 0x15 | `CANCEL` | both | Abort the current item or transfer. |
| 0x16 | `COMPLETE` | both | Sender: last chunk sent. Receiver: item finalised (§10.4). |
| 0x17 | `ERROR` | both | Error and close (§11). |
| 0x18 | `LINK_OFFER` | host → joiner | Direct-link credentials (§9.2). |
| 0x19 | `LINK_READY` | joiner → host | Joined the link, about to re-attach. |
| 0x1A | `LINK_FAILED` | joiner → host | Could not join. |
| 0x1B | `PING` | both | Keepalive. |
| 0x1C | `PONG` | both | Keepalive answer. |
| 0x1D | `CHANNEL_CLOSE` | both | Announce the intent to move to a new channel. |

Reserved ranges: `0x00` invalid; `0x03–0x0F`, `0x1E–0x3F` reserved for this major version
(MUST NOT be sent); `0x40–0x7F` reserved for minor-version additions (a peer that does not know one
ignores the frame and logs it); `0x80–0xFF` reserved for a future major version.

### 8.4 Message bodies

All multi-byte integers little-endian; `[n]` fixed length; `var` is `len u16 || bytes`.

**`PAIR_CONFIRM_REQ`** (empty body) — the sender has the SAS and asks the other side to display/confirm
it.

**`PAIR_CONFIRM`**

| Field | Type | Meaning |
|---|---|---|
| `accept` | u8 | 1 confirmed, 0 rejected. |
| `method` | u8 | 1 SAS, 2 QR. |

**`OFFER`**

| Field | Type | Meaning |
|---|---|---|
| `offer_id` | u32 | Random, chosen by the sender. |
| `item_count` | u16 | ≤ `ITEMS_MAX_PER_OFFER`, ≥ 1. |
| `total_bytes` | u64 | Sum of item sizes; ≤ `OFFER_MAX_BYTES`. |
| `label_var` | var | Optional human summary (e.g. "3 photos"); may be empty. |
| `items` | … | `item_count` × item, below. |

Item:

| Field | Type | Meaning |
|---|---|---|
| `name_len` | u8 | 1…`ITEM_NAME_MAX_BYTES`. |
| `name` | `[name_len]` | Sanitized file name (§10.1). |
| `size` | u64 | Bytes. |
| `mime_len` | u8 | 0…`MIME_MAX_BYTES`. |
| `mime` | `[mime_len]` | Optional media type; a hint only. |
| `digest` | [32] | SHA-256 of the item's bytes, whole file. |
| `resume_token_len` | u8 | MUST be 0 in v0 (reserved, §11.6). |

**`ACCEPT`** — `offer_id u32`.
**`REJECT`** — `offer_id u32`, `code u16` (§11.2), `detail_var`.
**`DATA`** — `item_index u16`, `chunk_index u32`, `data_len u16` (1…`CHUNK_SIZE`), `data`.
**`ACK`** — `offer_id u32`, `item_index u16`, `next_chunk u32` (cumulative: next expected chunk),
`window_free u16` (advisory).
**`CANCEL`** — `item_index u16` (0xFFFF = whole offer), `code u16`, `detail_var`.
**`COMPLETE`** — `offer_id u32`, `item_index u16`, `status u8` (sender→receiver: 1 = all chunks sent;
receiver→sender: 1 = verified and stored, 0 = failed), `detail_var`.
**`ERROR`** — `code u16`, `scope u8` (1 session, 2 channel), `detail_var`.
**`LINK_OFFER`** — §9.2.
**`LINK_READY`** — `kind u8` (1 = attaching now).
**`LINK_FAILED`** — `code u16`, `detail_var`.
**`PING`/`PONG`** — `nonce u32`.

### 8.5 Keepalive and idle handling

- A session with no frame for `PING_INTERVAL_MS` sends `PING{nonce}`; the peer answers
  `PONG{nonce}`.
- No frame of any kind for `FRAME_IDLE_TIMEOUT_MS` → close with `ERROR(TIMEOUT)`.
- A `PONG` whose nonce does not match an outstanding `PING` is ignored.
- While a transfer is active, `DATA`/`ACK` traffic counts as liveness; pings stop.
- During an offer awaiting a human, pings continue indefinitely: the remote user is allowed to take
  minutes to decide.

## 9. Link upgrade (direct link)

**Status: mechanism defined, choices open.** Which side hosts, and how the other side joins, is
ADR-003 — decided after spikes S2–S4. This section fixes the message flow and the security
properties that any choice must satisfy, so the core can be implemented and tested against a fake
transport while the platform decision is pending.

### 9.1 Why upgrade

The first channel is chosen for reachability, not speed: BLE carries handshakes, not files. When the
transfer is larger than what BLE should carry (`BLE_ONLY_MAX_BYTES`), the session SHOULD upgrade to a
direct Wi-Fi link — even if a LAN exists, the direct link is the path that works when the two devices
share no network.

### 9.2 `LINK_OFFER` body

| Field | Type | Meaning |
|---|---|---|
| `kind` | u8 | 1 = WPA2-PSK P2P group, 2 = WPA2-PSK soft AP, 3 = WPA3-SAE (reserved in v0), 4 = existing LAN TCP endpoint. |
| `host` | u8 | 1 = sender hosts, 2 = receiver hosts. |
| `band` | u8 | 0 any, 1 = 2.4 GHz, 2 = 5 GHz. |
| `channel` | u8 | 0 any; otherwise the Wi-Fi channel number. |
| `ssid_len` | u8 | 0…32. |
| `ssid` | `[ssid_len]` | Opaque; MAY be empty for `kind = 4`. |
| `secret_len` | u8 | 0…`LINK_SECRET_BYTES` as encoded by `kind`; 0 for `kind = 4`. |
| `secret` | `[secret_len]` | Opaque; for WPA2-PSK, 43 base64url characters representing 32 random bytes. |
| `addr_hint` | [4] | IPv4 address the host will have on the link, or zeros. |
| `port` | u16 | TCP port on the link; 0 for `kind = 4`. |
| `validity_s` | u16 | ≤ `LINK_VALIDITY_SECONDS`; the joiner MUST stop trying after it. |

Security rules, independent of the platform choice:

1. Credentials are **per session**, random (`LINK_SECRET_BYTES`), and sent only inside the
   authenticated channel. Never in an advertisement, a QR, a log or a filename.
2. Credentials expire (`validity_s`), and the host MUST tear the link down when the session ends,
   fails, is cancelled or times out.
3. The joiner MUST require WPA2-PSK with the supplied secret; it MUST NOT fall back to an open
   network or to a different BSS it happens to find with the same SSID.
4. `kind` and `host` values the receiver does not implement MUST be answered with
   `LINK_FAILED(UNSUPPORTED_LINK)` and MUST NOT be silently downgraded.

### 9.3 Choosing the host

Both sides know the capabilities of the peer from the handshake. The rule v0 proposes (pending
ADR-003):

```
if sender.LINK_HOST and receiver.LINK_JOIN -> sender hosts
else if receiver.LINK_HOST and sender.LINK_JOIN -> receiver hosts
else -> no upgrade; continue on the first channel (BLE-only limit applies)
```

A `host` value that contradicts what the peer can do is a protocol error
(`LINK_FAILED(LINK_ROLE_MISMATCH)`), not a reason to retry blindly.

### 9.4 Attaching the new channel

A channel switch is a **fresh handshake on the new channel bound to the existing session**:

```
1. Host creates the link, sends LINK_OFFER.
2. Joiner joins, opens TCP to (addr_hint, port), sends LINK_READY on the old channel.
3. Both sides close the old channel with CHANNEL_CLOSE (reason = link_upgrade).
4. On the new channel the joiner starts a KK handshake, HA carries
   session_id = current session, channel_epoch = previous + 1, switch_reason = link_upgrade.
5. Host verifies session_id and epoch, replies; the session continues.
```

Rules:

- `channel_epoch` MUST increase by exactly one per switch; an out-of-order or repeated epoch is
  `PROTOCOL_VIOLATION`.
- Only one channel is active at a time. The side whose epoch wins keeps it; the loser closes.
  Overlap is limited to `LINK_ATTACH_TIMEOUT_MS`, then the old channel is closed anyway.
- Application state (an offer, unacked chunks) lives in the session, not the channel: after
  re-attach the sender resumes from the receiver's last cumulative `ACK`.
- A switch MUST NOT reset pairing or trust; the peer's static key is the same by construction.
- The initiator of the new handshake MUST be the joiner (the side that has a TCP client role). This
  removes a race between two simultaneous attaches.

### 9.5 Teardown guarantees

Whoever created a link tears it down, always: success, failure, cancel, panic, or process start
(cleanup of leftovers from a crash). "Tearing down" means deleting the P2P group / stopping the AP,
restoring the interface to its previous state, and never leaving the machine's other connectivity
changed. This is a MUST: a protocol implementation that cannot guarantee it MUST NOT offer
`LINK_HOST`.

### 9.6 Fallbacks

```
1. LAN TCP, if both support it and the peer is reachable.
2. Direct link, if either side can host and the other can join.
3. BLE GATT only, for offers up to BLE_ONLY_MAX_BYTES.
```

Ordering above the *first* channel: a LAN channel is never upgraded to a direct link if a LAN
channel is already established and the offer fits comfortably — an upgrade costs a disconnect and a
Wi-Fi prompt on the phone. Before starting a transfer, the sender MUST check the size against the
channel: an offer larger than `BLE_ONLY_MAX_BYTES` on a BLE-only session MUST be refused locally with
`OFFER_TOO_LARGE` and the UI MUST offer the direct link instead.

Failure of an upgrade is not failure of the session: the peers stay on the old channel and apply the
BLE-only limit.

## 10. Transfer

### 10.1 Offer and metadata

- `OFFER` names every item before any bytes move. Sizes are known upfront (no streaming without a
  size).
- Names are **untrusted**. A sender MUST send only a base name; a receiver MUST apply all of:
  1. reject a name containing `/`, `\`, NUL or any byte `< 0x20`/`0x7F`;
  2. reject `.`, `..`, and any name starting with `.`;
  3. truncate to `ITEM_NAME_MAX_BYTES` **bytes** on a UTF-8 boundary;
  4. after truncation, apply its own collision policy (suffix ` (2)`, etc.) inside the chosen
     directory.
- A receiver MUST NOT join a peer-supplied name onto a path before steps 1–3, and MUST write only
  inside its configured download directory.
- `total_bytes` MUST equal the sum of item sizes; a mismatch is `PROTOCOL_VIOLATION`.
- Sum above `OFFER_MAX_BYTES`, or more than `ITEMS_MAX_PER_OFFER` items → `REJECT(OFFER_TOO_LARGE)`.
- `mime` is a display hint. Implementations MUST NOT choose a handler, execute, or auto-open a file
  based on it.

### 10.2 Consent

- Nothing is written to the user's download directory before `ACCEPT`. A temporary file, named
  without the peer's name (e.g. `.qurb-tmp-<random>`), MAY be created after `ACCEPT`.
- The receiver's accept step covers the whole offer in v0.
- A rejected offer changes nothing on disk.
- `ACCEPT`/`REJECT` are the receiver's decision only; no capability, name or size changes that.

### 10.3 Chunking and flow control

- Items are sent in the order given by the offer, chunk `0` first; item `i+1` starts only after
  `COMPLETE` for item `i`.
- Each `DATA` body carries at most `CHUNK_SIZE` bytes; `chunk_index` starts at 0 and increases by
  one with no gaps.
- The sender keeps at most `ACK_WINDOW_CHUNKS` unacknowledged chunks in flight.
- The receiver sends `ACK` with `next_chunk` = the first chunk it has not stored, at least every
  `ACK_EVERY_CHUNKS` chunks and on every window boundary. `ACK` is cumulative: a gap is never
  acknowledged.
- Reliability comes from the channel (TCP, ATT responses). Qurb does not retransmit within a
  channel; after a channel switch (§9.4) the sender resumes at `next_chunk` from the last `ACK`.
- `chunk_index` beyond the item size is `PROTOCOL_VIOLATION`; a `next_chunk` that moves backwards is
  ignored by the sender and logged.

### 10.4 Integrity and completion

- Per-chunk integrity is the Noise AEAD tag: every frame is authenticated, and a modified frame
  fails decryption and closes the channel with `CRYPTO_FAILURE`. A second per-chunk hash would add
  nothing but bytes, so there is none.
- Whole-item integrity is the `digest` in the offer: SHA-256 over the item's plaintext bytes.
- When the receiver has all chunks it writes the last bytes, flushes, verifies the digest, then
  sends `COMPLETE{status=1}` and moves the temporary file into place atomically (rename within the
  same directory).
- On a digest mismatch: delete the temporary file, send `COMPLETE{status=0}`, then
  `ERROR(INTEGRITY_FAILURE)`.
- The sender MAY consider the offer finished only after the last `COMPLETE{status=1}`. A transfer
  that loses its channel mid-item leaves a temporary file that the receiver MUST delete on session
  end.

### 10.5 Concurrency and limits

- One offer in flight per session, one item at a time within an offer.
- The receiver's disk limits are local policy; exceeding them is `INSUFFICIENT_SPACE`
  (`REJECT`/`ERROR` with that code).

### 10.6 Resume (reserved)

`resume_token` exists in the offer to keep the field layout stable, and MUST be empty in v0. A
receiver that sees a non-empty token MUST reject the offer as `UNSUPPORTED_FEATURE`. Resume will be
defined in a later minor version (§12) with an explicit handshake of what is on disk; v0 never
assumes a partial file is trustworthy.

## 11. Errors and timeouts

### 11.1 `ERROR` scope

`scope = 1` ends the session; `scope = 2` ends the channel and the session may re-attach. An
implementation MUST NOT continue after sending a session-scoped `ERROR`.

### 11.2 Codes

| Code | Name | Meaning |
|---|---|---|
| 0x0001 | `UNSUPPORTED_VERSION` | No common major version, or minor features the peer requires and we lack. |
| 0x0002 | `PAIRING_REQUIRED` | `OFFER` before a trusted record exists. |
| 0x0003 | `PAIRING_PROOF_FAILED` | QR proof wrong or `qr_secret` reused. |
| 0x0004 | `PAIRING_REJECTED` | A human declined. |
| 0x0005 | `AUTHENTICATION_FAILED` | `KK` handshake failed; the peer's key does not match the record. |
| 0x0006 | `PROTOCOL_VIOLATION` | Malformed frame, impossible field, inconsistent lengths. |
| 0x0007 | `UNSUPPORTED_MESSAGE` | A mandatory message this version does not know. |
| 0x0008 | `DUPLICATE_SESSION` | A session with this peer already exists. |
| 0x0009 | `CRYPTO_FAILURE` | AEAD tag mismatch, bad record length. |
| 0x000A | `TIMEOUT` | `HANDSHAKE_TIMEOUT_MS`, `FRAME_IDLE_TIMEOUT_MS`, `LINK_ATTACH_TIMEOUT_MS`. |
| 0x000B | `OFFER_TOO_LARGE` | Over `OFFER_MAX_BYTES`, `ITEMS_MAX_PER_OFFER`, or the channel's limit. |
| 0x000C | `INSUFFICIENT_SPACE` | Receiver cannot store the offer. |
| 0x000D | `INTEGRITY_FAILURE` | Whole-item digest mismatch. |
| 0x000E | `CANCELLED` | The other side cancelled. |
| 0x000F | `NO_CHANNEL` | No usable first channel. |
| 0x0010 | `UNSUPPORTED_LINK` | `LINK_OFFER.kind`/`host` not implemented. |
| 0x0011 | `LINK_ROLE_MISMATCH` | Host role contradicts advertised capabilities. |
| 0x0012 | `LINK_JOIN_FAILED` | The joiner could not join; includes a human declining a system prompt. |
| 0x0013 | `INTENT_CONFLICT` | Both sides want to send (or both receive) and neither can adapt. |
| 0x0014 | `UNSUPPORTED_FEATURE` | A reserved field that must be empty was not. |
| 0x0015 | `INTERNAL` | Local failure not covered above. |

Codes 0x0016–0x00FF are reserved for this major version; 0x0100–0xFFFF are free for
minor-version additions (receivers MUST treat an unknown code as `INTERNAL` and keep the numeric
value in logs).

### 11.3 Timeouts

| Constant | Applies to | On expiry |
|---|---|---|
| `HANDSHAKE_TIMEOUT_MS` (C21) | First byte to handshake complete, per channel | Send `ERROR(TIMEOUT)` if possible, close channel. |
| `FRAME_IDLE_TIMEOUT_MS` (C25) | Any silence on a session | Close with `ERROR(TIMEOUT)`; delete partial files. |
| `PAIRING_TIMEOUT_MS` (C29) | From `PAIR_CONFIRM_REQ` to both confirmations | `ERROR(PAIRING_REJECTED)`-equivalent: no record, session closed. |
| `LINK_ATTACH_TIMEOUT_MS` (C61) | `LINK_OFFER` to a usable new channel | `LINK_FAILED(TIMEOUT)`; stay on the old channel. |
| `QR_TTL_SECONDS` (C11) | QR display | Stop accepting that `qr_secret`; refresh or close. |
| `LINK_VALIDITY_SECONDS` (C62) | Link credentials | Stop joining; the host tears the link down. |

### 11.4 Logging

Never log: static private keys, `qr_secret`, `LINK_OFFER.secret`, session keys, or full file bytes.
`adv_id`, `session_id`, `DeviceId` and names may be logged; they are public or pseudonymous.

## 12. Versioning and extension

- The wire carries `proto_major` and `proto_minor` (`u16` each; v0 is `0.1`).
- **Major** must match exactly. A peer with a different major MUST be refused with
  `UNSUPPORTED_VERSION` before any session frame is sent. The advertisement version nibble lets a
  peer avoid the attempt entirely.
- **Minor** differences are compatible: both sides use `min(major.minor)` semantics, may send
  frames of types added in their own minor only when they know the peer's minor is at least theirs,
  and MUST ignore unknown types in `0x40–0x7F`.
- Fields are appended, never inserted or reordered. Reserved bytes stay reserved. A reserved byte
  that a future version defines must have had "MUST be zero" semantics here, so an old peer can
  detect nonsense.
- **Changing any constant in §3 is a spec change**, not an implementation tweak. Constants marked
  provisional are expected to change during Phase 0–3; each change is recorded in this document and,
  if it affects interoperability, in the changelog below.

### 12.1 Changelog

| Version | Date | Change |
|---|---|---|
| 0.1 | 2026-12-07 | First draft. Discovery from ADR-0006, Noise `XX`/`KK`, transfer layer, error table. |
| 0.1 | 2026-12-07 | S1 phone-side results folded in: C3 confirmed as a 10-byte legacy ceiling on both platforms; §5.1.7 now forbids UUID-only filters and states the measured discovery asymmetry. |
| 0.1 | 2026-12-07 | S1 complete: filter matrix (`setServiceData` for layout 1, `setServiceUuid` for layout 2) and the screen-off result (advertising survives, scanning does not) recorded in §5.1.7. |

## 13. Security considerations

Summarized here, analysed in [threat-model.md](threat-model.md):

- Authentication is only ever the handshake's: advertisements, mDNS records, `DeviceId`, names and
  capabilities are unauthenticated hints.
- First contact requires a human: SAS comparison or a scanned QR (`QR_TTL_SECONDS` window, single
  use).
- Trusted reconnects use `KK` with stored static keys; a changed key is an error, never a silent
  re-pair.
- All payloads, including link credentials, travel inside the encrypted channel; credentials are
  per-session and expire.
- Untrusted names never become paths; digests are verified before a file appears in the download
  directory; partial files are removed on any failure.
- Noise's replay protection covers the session; a channel epoch prevents reusing an old channel
  against a newer session.

## 14. Open items

Every unresolved choice is listed here and marked in place with **DECISION NEEDED**, so review has
one index to work through.

| # | Open question | Where | Blocked on |
|---|---|---|---|
| 1 | 10-byte budget and Android surfacing of service-data-keyed advertisements — **measured**: the legacy ceiling is 10 B on both ends and Android delivers the full payload | §5.1.1, §5.1.7, ADR-0006 | remaining: extended ceiling, screen-off |
| 2 | Which side hosts the direct link, and the join method per platform | §9.3, ADR-003 | S2 done (ADR-003 “S2 results”); remaining S3–S4 |
| 3 | `kind` values for the link (P2P group vs soft AP, WPA3 in or out) | §9.2 | S2: a `wpa-psk` AP here always advertises `WPA2 WPA3`; remaining S3–S4 |
| 4 | Noise patterns (`XX` + `KK`) and SAS/QR derivation as proposed | §7, ADR-0004 | review |
| 5 | `CHUNK_SIZE` and `ACK_WINDOW_CHUNKS` | §3.3 | benchmark S5 |
| 6 | `BLE_ONLY_MAX_BYTES` | §3.3 | S5 / device testing |
| 7 | `MAX_SESSIONS_PER_DEVICE = 1` for v0 | §3.2 | review |
| 8 | Varint vs fixed-width for the two `var` fields | §2.1 | review |
| 9 | Wire encoding: explicit binary layout instead of protobuf | ADR-0002 | review |
| 10 | LAN first vs direct link first when both are possible | §9.6 | review |
| 11 | Whether the QR flow keeps displaying the SAS | §7.5 | review |

S2 (2026-12-08) narrowed item 2 without settling it: NetworkManager hosts a soft AP with no
privileges on a 5 GHz `IR` channel (149 measured), but only when that radio is not itself a
station — and this phy allows a station together with an AP only on `#channels <= 1`. It also
added evidence to item 3: a `wpa-psk` access point on this stack advertises `WPA2 WPA3` (SAE
transition), and no NetworkManager property (`proto rsn`, `pmf 0`, `pmf 2`) narrows it to WPA2
only, while a SAE-only AP did not come up. Rule 3 of §9.2 says the joiner MUST require WPA2-PSK,
so either the joiner must refuse a SAE negotiation for `kind = 2` or `kind = 2` must tolerate the
transition mode. Not decided here: see ADR-003 and
[`tools/spikes/S2-link-host.md`](../tools/spikes/S2-link-host.md) §8.

## Appendix A — BLE GATT profile

| Item | UUID | Properties |
|---|---|---|
| Service | `b8399b4e-5aa0-4b96-96f7-84bd32efb690` (C1) | primary |
| Characteristic `c2p` | `49c2c795-c4a1-4af7-83c0-3f7af19344f4` | Write (Write Without Response allowed but unused in v0) — central → peripheral |
| Characteristic `p2c` | `87cdb63d-1196-4712-86f3-f740930509ef` | Notify — peripheral → central |
| CCCD on `p2c` | `0x2902` | Notifications MUST be enabled before use. |

- There is no read characteristic and no descriptor beyond the CCCD.
- Writes carry the raw channel byte stream (§6.3): the 2-byte record length and the Noise record may
  be split across writes and a write may contain part of the next record. The receiver reassembles.
- ATT MTU: the peripheral SHOULD request 247; any MTU ≥ 23 works because nothing depends on a record
  fitting one write.
- One GATT link at a time per device in v0.
- The peripheral MUST disconnect when the session ends, and MUST NOT accept a connection while it has
  no session capacity.

## Appendix B — Test vectors

See [test-vectors/README.md](test-vectors/README.md) for the file format and the vector inventory
(advertisement payloads, `DeviceId`, `adv_id` rotation, SAS, frame encodings, and full handshake
transcripts with fixed keys and nonces).

## Appendix C — Relationship to other documents

| Document | Role |
|---|---|
| [PLAN.md](../../PLAN.md) | Roadmap and phases. |
| [threat-model.md](threat-model.md) | Threats and mitigations this spec must satisfy. |
| [../adr/0004-noise-sas-and-trusted-devices.md](../adr/0004-noise-sas-and-trusted-devices.md) | Why `XX`/`KK`, why SAS/QR. |
| [../adr/0003-direct-link-hosting.md](../adr/0003-direct-link-hosting.md) | Direct-link method, open pending S2–S4. |
| [../adr/0006-ble-discovery-advertisement.md](../adr/0006-ble-discovery-advertisement.md) | Advertisement layout and payload budget. |
| [../architecture.md](../architecture.md) | Crate boundaries and traits (Phase 1). |
