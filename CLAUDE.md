# Qurb — project rules
- Languages: Rust (stable, edition 2021+) and Kotlin. Follow PLAN.md; work on ONE phase/task at a time.
- The protocol is OUR OWN, defined in docs/spec/qurb-protocol.md. Code follows the spec; if the spec is
  missing or ambiguous, stop and propose a spec change (as an edit to the spec/ADR) instead of improvising.
- Never invent constants (UUIDs, field numbers, timeouts, sizes) silently: define them in the spec first.
- No invented cryptography. Use Noise (`snow`) and audited crates as specified; never hand-roll primitives.
- `qurb-core` stays free of I/O and platform dependencies; all I/O goes through traits.
- Every change: add/adjust tests; run `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`.
- No `unwrap()`/`expect()` outside tests. Errors via `thiserror` (libs) / `anyhow` (binaries).
- Public items get doc comments. Log with `tracing`; never log secrets or keys.
- Spike code lives in tools/spikes/ and is documented, never imported by production crates.
- Record significant decisions as ADRs in docs/adr/.
- Never run commands needing sudo without explaining why first.
- Commits are the author's: never add AI/tool attribution — no `Generated with …` line, no
  `Co-Authored-By: …` trailer, no tool byline. Subject in the imperative with the prefixes already
  in use (`feat:`, `fix:`, `docs(spec):`, `spike(s1):`, …); the body explains why the change was
  made, not what files moved.
