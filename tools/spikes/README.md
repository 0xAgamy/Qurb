# Spikes

Throwaway Phase 0 feasibility experiments (S1–S6 in PLAN.md §0.2). Each spike is time-boxed and
ends with notes or an ADR entry.

Spike code is never imported by production crates. This directory is excluded from the Cargo
workspace on purpose.

## Contents

- `S1-ble-advertising.md` — Linux-side notes and measurements for spike S1.
- `android-ble-peer/` — the phone side of S1: a throwaway Kotlin app that advertises in both
  ADR-0006 layouts and scans in three filter modes, writing JSONL captures comparable with
  `tools/ble-probe`. Its own README has the build/install steps and the test script.
