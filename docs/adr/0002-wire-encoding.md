# 0002 — Wire encoding: explicit binary layout, not protobuf

- **Status:** proposed
- **Date:** 2026-12-07
- **Deciders:** project owner
- **Related:** [spec §2, §8.2–8.4](../spec/qurb-protocol.md)

## Context

`qurb-proto` needs a message encoding that two independent implementations (Rust via `qurb-core`,
Kotlin on Android through the same core and, later, native transports) can agree on, and that can be
pinned down by known-answer test vectors. PLAN.md left the choice open ("protobuf via `prost`, or
another schema chosen in the spec").

What the encoding has to carry is modest and fixed: four session-control messages, five transfer
messages, three link-upgrade messages, two pairing messages and an error, with small fixed fields
and one length-prefixed optional string. Every message is already inside a Noise transport message
with its own AEAD tag, and every frame is length-prefixed.

## Options

| Option | Strengths | Costs |
|---|---|---|
| **Explicit binary layout in the spec** (chosen) | One normative table per message; offsets fixed; trivial to vector; no codegen; both languages read the spec directly; smallest possible frame overhead. | Hand-written encode/decode in Rust and Kotlin; every change is a spec edit; no automatic compatibility tooling. |
| `prost`/protobuf | Mature tooling, schema evolution, generated code. | Wire format has degrees of freedom (field order, packed repeated, unknown fields, varint encodings) that make byte-exact vectors depend on encoder behaviour; `.proto` becomes a second source of truth next to the spec; needs codegen in the Android build; unknown-field handling has to be pinned anyway. |
| CBOR (`ciborium`) | Self-describing, easy to debug, schema-free. | Canonicalisation rules must be specified separately to get identical bytes; tag overhead per field; more parser surface to fuzz. |
| JSON lines | Human readable. | Verbose, fragile, ambiguous numbers, no place inside a 16 KiB chunk stream. |

## Decision

Messages are described field-by-field in the specification (§8.2–8.4) and encoded directly:
little-endian fixed-width integers, `u8` length prefixes for short strings, a QUIC-style varint for
the two genuinely variable fields, and **no optional/unknown fields inside a message** — extension
happens by adding new message types and by appending fields when a major version changes.

`qurb-proto` codes these tables once, for both languages, by generating nothing: the Rust types and
their `encode`/`decode` are hand-written against the same tables the specification shows.

## Consequences

Easier:

- Byte-exact conformance vectors (Appendix B) that pin both implementations.
- No build-time codegen, no `.proto` to keep in step with a spec that is the actual source of truth;
  a reviewer can check a decoder against the table above it.
- Frame overhead is exactly known: 4-byte header, no per-field tags.

Harder:

- Hand-written parsers are a fuzz target (Phase 7) and need careful length validation — the spec
  requires validating each length before allocation.
- Adding a field means a protocol minor/major decision, not a free schema edit. That is intended:
  the wire is deliberately rigid.
- If a future feature needs deeply nested structures, this encoding becomes uncomfortable. Nothing
  in the roadmap does.

## Revisit

Revisit in Phase 7 if the schema work outgrows hand-written tables (for example if resume, folders
and multi-session transfers all land at once).
