# Qurb Threat Model

| | |
|---|---|
| Date | 2026-12-07 |
| Applies to | [qurb-protocol.md](qurb-protocol.md) v0.1 (draft) |
| Status | Draft for review |

Qurb moves files between devices that are physically near each other, often with no shared network,
between people who may never have met. This document states what we protect, from whom, and which
part of the protocol is responsible. It is reviewed before the spec is frozen and again in Phase 7.

## 1. Assets

| Asset | Why it matters | Where it lives |
|---|---|---|
| File contents in transit | The whole point of the product; often personal. | Encrypted frames only. |
| File contents at rest | A received file is as sensitive as the sent one. | Receiver's download directory, after consent. |
| Static private keys | Impersonation of a device, decryption of nothing retroactively, but full MITM ability afterwards. | Platform key storage (0600 / Keystore). |
| Trust store (`adv_key`, peer keys) | Represents the user's past pairing decisions. | Same storage. |
| Pairing codes and QR secrets | Short-lived authentication material. | Screen, memory only. |
| Link credentials (SSID/PSK) | Access to the temporary direct link. | Inside the encrypted session only. |
| Device identity and presence | Who is nearby, when, how often. | Advertisements (rotating), mDNS (LAN only). |
| Device names | Personal data (often a person's name). | mDNS TXT, handshake payload, UI. |

## 2. Adversaries

### A1 — Nearby stranger (no pairing)

Within BLE and Wi-Fi range, no shared trust, wants to read, inject or disrupt.

Capabilities: sees all advertisements and mDNS records; can advertise, scan, connect, and send
frames. Cannot break X25519/ChaCha20-Poly1305/SHA-256.

### A2 — Passive eavesdropper

Records traffic on the LAN or over the air, including a direct link they can observe.

### A3 — Active man-in-the-middle at first contact

Can relay, delay, reorder and modify everything between two devices that are pairing for the first
time. This is the hardest case, and the one the SAS/QR step exists for.

### A4 — Malicious sender

A paired (or freshly accepted) peer that sends hostile files, names or frames.

### A5 — Malicious receiver

A peer that accepts a transfer and then misuses what it receives, or attacks the sender's
implementation with crafted frames.

### A6 — Local attacker on either device

Another process or user on the same machine, or someone with the unlocked device. Out of scope
beyond "keys are not world-readable and not logged" (§5.6).

### A7 — Thief of a device

Has the device and its storage. Out of scope beyond platform key protection and "no plaintext keys
on disk"; user-visible trust records let the owner revoke.

## 3. Threats and mitigations

### 3.1 Discovery

| # | Threat | Mitigation |
|---|---|---|
| T1 | Advertisement or mDNS identifies a device persistently, enabling tracking. | `adv_id` rotates every `ADV_EPOCH_SECONDS`; in trusted mode it is a MAC keyed by a per-pair secret (§5.1.4); in public mode it is fresh random. mDNS `id` is a `DeviceId`, which is stable — accepted only on a LAN the user already joined, and never broadcast outside it. |
| T2 | Stranger learns the device name from advertisements. | The discovery payload contains no name (§5.1.8). Names appear only in mDNS TXT (LAN) and in the encrypted handshake. |
| T3 | Spoofed advertisement claims to be a trusted peer. | A match is a hint only: authentication is the `KK` handshake against the stored static key (§7.4). A forged `adv_id` gets an attacker a connection attempt, nothing more. |
| T4 | Advertisement floods / radio denial of service. | Rate-limit UI updates and connection attempts per address; advertisements cost the attacker their own battery. DoS on a shared radio band is not preventable and is not claimed. |
| T5 | Capability flags used to steer the victim into a weaker path. | Capabilities are hints; every path is authenticated identically, and a wrong capability must fail closed (`LINK_FAILED`), never downgrade to something weaker (§5.1.2, §9.2). |

### 3.2 Session establishment

| # | Threat | Mitigation |
|---|---|---|
| T6 | MITM during first pairing (A3). | SAS derived from the Noise handshake hash, which binds both static keys and the full transcript (`§7.3`); a MITM produces two different codes that users comparing screens will see. Six digits give a 1-in-10^6 blind guess per attempt, and a failed attempt is visible. QR flow authenticates in one scan (§7.5). |
| T7 | Attacker tricks a user into confirming a SAS they do not see. | The code is displayed on both devices and confirmation is required on both. UI must never auto-confirm, never put the code in a notification that hides the app, and never accept a code typed from the remote screen — text for §6.1 of the UI guidelines. |
| T8 | QR code photographed from a distance and used later. | `QR_TTL_SECONDS` = 120 s, single use of `qr_secret`, and the responder stops accepting the secret after use (§7.5). |
| T9 | QR proof replayed to a different session. | The proof is HMAC over `h_after_msg2` of *that* handshake, so it is bound to the transcript. |
| T10 | Silent re-pair after a key change (attacker swapped the peer's key in storage). | `KK` failure is `AUTHENTICATION_FAILED`, surfaced, never auto-falling back to `XX` (§7.4). |
| T11 | Downgrade to an older protocol version. | Major versions must match exactly; the advertisement version nibble prevents the attempt, and `UNSUPPORTED_VERSION` prevents the session (§12). |
| T12 | Replayed handshake from an earlier session. | Noise's ephemeral keys make every handshake unique; `session_id` is checked against the channel (§7.2). |
| T13 | Duplicate-session confusion (two sessions, one closed). | `MAX_SESSIONS_PER_DEVICE`; simultaneous initiations resolved by comparing `session_id` (§6.1). |

### 3.3 Channel and interception

| # | Threat | Mitigation |
|---|---|---|
| T14 | Passive eavesdropping on the LAN or the direct link. | Every byte after the handshake is ChaCha20-Poly1305 inside a Noise transport message. The direct-link PSK is a second, independent layer for the Wi-Fi link itself — it is not relied on for file confidentiality, because anyone who saw it could join. |
| T15 | Link credentials leak through logs, UI, QR or a filename. | Credentials are per-session, random, sent only inside the encrypted channel, and never logged (§9.2, §11.4). |
| T16 | A hostile network (evil twin with the same SSID) hijacks the direct link. | The joiner requires the exact `ssid` + PSK from `LINK_OFFER`; WPA2-PSK authentication fails against an unrelated AP. Even if the joiner lands on a hostile AP, the session's Noise channel is independent of it. |
| T17 | Records truncated or reordered to confuse framing. | Records are length-prefixed and AEAD-tagged; a wrong length is `CRYPTO_FAILURE`, not a guess (§6.3). |
| T18 | Channel switch used to attach an unauthenticated connection to a session. | A switch is a fresh `KK` handshake with the same `session_id` and `channel_epoch + 1`; only the peer holding the stored keys can do it (§9.4). |
| T19 | Stale channel from an earlier epoch replays an offer. | Epoch must increase by exactly one; older epochs are closed and refused. |

### 3.4 Transfers

| # | Threat | Mitigation |
|---|---|---|
| T20 | Path traversal or overwrite through a file name (`../../.bashrc`, absolute path, symlink). | Names are base names only; separators, NUL, control characters, leading `.`, `.` and `..` are rejected; writes are confined to the download directory and the temporary file uses a random name (§10.1). |
| T21 | Name collision overwrites an existing file. | Receiver-side collision policy (suffix), never a silent replace (§10.1). |
| T22 | Silent corruption. | SHA-256 per item in the offer, verified before the file is moved into place; a mismatch deletes the temporary file and closes with `INTEGRITY_FAILURE` (§10.4). |
| T23 | Partial file left behind, or content written before consent. | Nothing is written before `ACCEPT`; temporary files are deleted on any failure, cancel or session end (§10.2, §10.4). |
| T24 | Disk exhaustion by a huge or endless offer. | Sizes are declared upfront and bounded by `OFFER_MAX_BYTES`; the receiver checks free space before accepting (`INSUFFICIENT_SPACE`) (§10.5). |
| T25 | Malware delivered with a lurking media type (`text/html`, `.desktop`, `.AppImage`) and auto-opened. | `mime` is a display hint only; nothing is executed or auto-opened; the UI shows the real extension (§10.1). |
| T26 | Memory exhaustion from oversized or lying lengths. | `FRAME_BODY_MAX` on every frame, `CHUNK_SIZE` on data, field lengths validated before allocation, varints rejected when non-minimal (§2.1, §8.2). |
| T27 | Unsolicited offers used for harassment or as a UI-spam vector. | Every offer needs a human decision; the daemon rate-limits unsolicited offers per peer (implementation policy, not a wire rule); a rejected offer is remembered briefly. |
| T28 | Malicious frames crash or hang a peer (A5). | State machines with explicit states and error codes; fuzzing in Phase 1/7; no `unwrap()` in library code. |

### 3.5 Local compromise and operational security

| # | Threat | Mitigation |
|---|---|---|
| T29 | Keys or secrets in logs. | §11.4 lists what may never be logged; the daemon runs with `tracing` filters that exclude payload dumps. |
| T30 | Trust store readable by other users. | 0600 in the user's config dir; Android in Keystore-backed storage. A world-readable store is a bug, not a policy. |
| T31 | Leftover direct links keep the machine exposed after a crash. | Teardown on every path plus a startup sweep (§9.5). |
| T32 | Privileged helper becomes a general-purpose root tool. | The Linux side aims for no root at runtime; where a polkit rule is unavoidable it is scoped to specific D-Bus method calls, documented in Phase 3, not a shell. |

## 4. Residual risks (accepted)

1. **A3 during QR pairing without the user looking at the screen.** A QR is a physical proof; if the
   user scans a code printed on a poster instead of the device screen, the protocol cannot tell.
2. **Traffic analysis.** The number of frames and their timing reveal the size of a transfer and
   roughly when it happens. Padding every chunk was rejected: it costs bandwidth on a battery-powered
   link for little gain.
3. **`adv_id` linkability inside one epoch.** A 15-minute window is deliberately linkable so the UI
   does not show one device as several.
4. **LAN `DeviceId` stability.** Stable on a LAN by design; rotating it would break the "try the
   stored record" flow. Users who do not want to be visible on a LAN set visibility to hidden.
5. **Denial of service on the radio.** A nearby jammer stops BLE discovery; Qurb falls back to
   mDNS/QR and reports the failure honestly.
6. **A paired peer is trusted.** Once paired, a peer can offer files at will; the human accept step
   is the control. There is no per-file policy engine in v0.

## 5. Out of scope for v0

- Protection against a compromised OS or a rooted device; keyloggers; screen capture.
- Anonymity and metadata resistance beyond §3.1.
- Forward secrecy of the *static* keys: a stolen static key allows impersonation of that device
  against peers that trust it (until the user revokes it), even though past sessions' contents stay
  secret.
- Anti-virus scanning, sandboxing of received files.
- Multi-hop relaying, so no "attacker in the middle path" threats beyond A3.
- Timing side channels in the Noise implementation (`snow`) or the platform crypto.

## 6. Verification obligations

Each mitigation above is only real if something checks it. The spec and phases map them like this:

| Area | Check | Phase |
|---|---|---|
| §3.1 discovery rotation | unit vectors for `adv_id(e)`; capture shows rotation | 1, 2 |
| §3.2 handshake, SAS, QR | test vectors for `h`, SAS and `qr_proof`; simulated MITM with mismatched codes | 1 |
| §3.3 channel framing | malformed-length and truncation tests; fuzz target | 1, 7 |
| §3.4 transfers | traversal corpus, digest mismatch, cancel mid-transfer, disk-full | 1, 7 |
| §3.5 local | log review, permission checks in packaging tests | 4, 7 |
