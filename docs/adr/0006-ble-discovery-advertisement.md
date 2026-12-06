# 0006 — BLE discovery advertisements: one UUID, 10-byte payload budget

- **Status:** proposed — Linux side measured, cross-device checks pending
- **Date:** 2026-12-06
- **Deciders:** project owner
- **Related:** PLAN.md §0.2 (spike S1), [spike notes](../../tools/spikes/S1-ble-advertising.md)

## Context

S1 asked what a Linux advertiser can carry over BLE, and how much room is left once Qurb's
128-bit service UUID is in the advertisement. Measured on the dev adapter `F4:8C:50:9F:86:47`
(`hci0`) through BlueZ, using [`tools/ble-probe`](../../tools/ble-probe/README.md):

| Layout | AD bytes | Registration |
|---|---|---|
| Flags + service UUIDs list (UUID only) | 21 | accepted |
| Flags + UUID list **and** service data for that UUID, 1 data byte | 40 | rejected |
| Flags + service data keyed by the UUID, *n* data bytes | 21 + *n* | accepted for *n* ≤ 10, rejected at *n* = 11 |

Facts behind the table:

- A 128-bit UUID costs 18 of the 31 legacy AD bytes (length, type, 16-byte value); flags add 3.
- BlueZ does not truncate an oversized advertisement or move the overflow into the scan response:
  the kernel rejects it (`Invalid Parameters (0x0d)`, `src/advertising.c:add_client_complete()`).
- The controller reports `MaxAdvLen` 31, `MaxScnRspLen` 31, and no extended-advertising capability.
- The Android side of S1 has not been measured yet, so its payload limits and prompts are unknown.

## Decision

1. **The UUID appears once per advertisement.** When an advertisement carries a discovery payload,
   the Qurb service UUID is the key of the Service Data field and is *not* also listed in the
   Service UUIDs list. Without a payload, the UUID is listed instead.
2. **Receivers accept both forms.** An advertisement is Qurb's if the Qurb UUID is either in the AD
   service-UUID list or a key of the Service Data field. No receiver may assume the UUID is listed,
   because the layout that carries data does not list it.
3. **The discovery payload is designed for a 10-byte budget.** Behind a 128-bit UUID, 10 bytes of
   service data is all a legacy-only controller accepts. Whatever the spec puts in the
   advertisement must fit that; anything larger needs an explicit alternative in the spec — scan
   response, a 16-bit UUID, or extended advertising where both ends support it — not an implicit
   assumption that it will fit.
4. **Legacy advertising is the baseline.** Extended advertising is optional, used only when both ends
   report support for it; the design must not require it.

Deliberately **not** decided here: the Qurb UUID value, the byte layout of the discovery payload,
the rotation scheme for ephemeral IDs, and the visibility modes. Those belong to the spec
(PLAN.md §0.3) and stay open until the phone side of S1 is measured.

## Consequences

Easier:

- Advertisements fit every controller that does legacy advertising, which is the whole target
  hardware set, and leave the largest available payload for discovery data.
- One rule covers both the payload-carrying and the payload-less "presence" advertisement, so the
  same matching code works for both.

Harder, and follow-ups:

- An Android `ScanFilter` on a `ParcelUuid` will **not** match a data-carrying advertisement,
  because the UUID is not in the UUID list. The Android side has to filter on service data or scan
  unfiltered and match in code, which costs battery. Verify this in S1 before relying on it.
- 10 bytes is tight. If the spec later needs more — for example a protocol version plus a rotating
  ID plus capability flags — it has to define a fallback rather than grow the advertisement.
- The advertisement cannot grow silently in a future version, and the 10-byte budget may not leave
  room for an in-payload version field; versioning may have to come from the UUID or from GATT.
- Cross-device measurement could invalidate points 1–2, for example if Android will not reliably
  surface a service-data-keyed match. The fallback then is a UUID-list-only advertisement carrying
  no discovery data, with discovery details moved behind GATT.

## Verification

Pending in the spike notes: Android advertiser ↔ Linux scanner, Linux advertiser ↔ Android
scanner, and Android's own payload limits and per-model prompts. This ADR stays `proposed` until
those are measured; the measurements go into
[`tools/spikes/S1-ble-advertising.md`](../../tools/spikes/S1-ble-advertising.md) and
[`docs/device-matrix.md`](../device-matrix.md).
