//! Qurb protocol core: handshake, framing and state machines.
//!
//! This crate is pure. It has no I/O, platform or transport dependencies; every
//! external effect is injected through traits (see `docs/architecture.md`).
