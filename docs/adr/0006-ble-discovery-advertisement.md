# 0006 — BLE discovery advertisements: one UUID, provisional 10-byte payload budget

- **Status:** **accepted** (2026-12-07) — Linux and Android both measured; the decisions below are
  confirmed by the phone-side results
- **Date:** 2026-12-06
- **Deciders:** project owner
- **Related:** PLAN.md §0.2 (spike S1), [spike notes](../../tools/spikes/S1-ble-advertising.md)

## Context

S1 asked what a Linux advertiser can carry over BLE, and how much room is left once Qurb's
128-bit service UUID is in the advertisement. Every measurement below comes from the **Linux side
only** — the Intel 8260 radio (`F4:8C:50:9F:86:47`, `hci0`) under BlueZ 5.88, using
[`tools/ble-probe`](../../tools/ble-probe/README.md). No Android device has been measured yet, so
the 10-byte figure is a provisional lowest common denominator, not an established limit:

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
- The Android side of S1 has not been measured yet, so its advertiser limits, how much of a
  received service data payload it exposes, and its prompts are all unknown. The budget could
  shrink or grow once a phone is in the loop.

## Decision

1. **The UUID appears once per advertisement.** When an advertisement carries a discovery payload,
   the Qurb service UUID is the key of the Service Data field and is *not* also listed in the
   Service UUIDs list. Without a payload, the UUID is listed instead.
2. **Receivers accept both forms.** An advertisement is Qurb's if the Qurb UUID is either in the AD
   service-UUID list or a key of the Service Data field. No receiver may assume the UUID is listed,
   because the layout that carries data does not list it.
3. **The discovery payload is designed for a provisional 10-byte budget.** Behind a 128-bit UUID,
   10 bytes of service data is all this legacy-only controller accepts. That figure is provisional:
   it is the lowest common denominator measured so far, on Linux only, and it stands until Android
   advertising is measured. Whatever the spec puts in the advertisement must fit it; needing more
   requires an explicit alternative in the spec — scan response data, or extended advertising where
   both ends support it — not an implicit assumption that the advertisement can carry it.
4. **Legacy advertising is the baseline.** Extended advertising is optional, used only when both ends
   report support for it; the design must not require it.

Deliberately **not** decided here: the Qurb UUID value, the byte layout of the discovery payload,
the rotation scheme for ephemeral IDs, and the visibility modes. Those belong to the spec
(PLAN.md §0.3) and stay open until the phone side of S1 is measured.

## Alternatives considered

- **A 16-bit (or 32-bit) service UUID.** A 16-bit UUID would cost 4 AD bytes instead of 18 and
  leave far more payload room, so it looks tempting. Rejected: 16-bit and 32-bit UUIDs are
  assigned by the Bluetooth SIG and reserved for its members, so Qurb must not pick one for itself
  or squat on an assigned value. Qurb uses only its own randomly generated 128-bit UUID.
- **Listing the UUID and its service data together.** Rejected by measurement: 40 AD bytes with a
  single data byte, refused by the kernel instead of being truncated.
- **Moving the payload to the scan response.** Kept only as a spec alternative for payloads that do
  not fit the advertisement; whether Android scanners deliver it reliably is unmeasured.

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
- The provisional 10-byte budget is tight. If the spec later needs more — for example a protocol
  version plus a rotating ID plus capability flags — it has to define an explicit fallback rather
  than grow the advertisement, and the number may still drop once Android is measured.
- The advertisement cannot grow silently in a future version, and the 10-byte budget may not leave
  room for an in-payload version field; versioning may have to come from the UUID or from GATT.
- Cross-device measurement could invalidate points 1–2, for example if Android will not reliably
  surface a service-data-keyed match. The fallback then is a UUID-list-only advertisement carrying
  no discovery data, with discovery details moved behind GATT.

## Verification results

Measured 2026-12-07 on a Huawei P10 (`AQM-LX1`, Android 10 / SDK 29); full detail and commands in
[the spike notes](../../tools/spikes/S1-ble-advertising.md).

- [x] **(a) Android advertiser ceiling.** Legacy: **10 bytes accepted**, 11 rejected with
      `ADVERTISE_FAILED_DATA_TOO_LARGE (code 1)` — the same ceiling as the Linux controller, so the
      10-byte budget is no longer Linux-only. Extended advertising is supported on this phone and
      accepted **≥ 100 bytes**; the exact ceiling was not reached because the spike app's input path
      stops growing there.
- [x] **(b) Full service data arrives.** A 10-byte BlueZ payload was received intact as
      `service_data{uuid: 0102030405060708090a}`, with `uuids: []`, `tx_power: null`.
- [x] **(c) Discovery rates.** Linux → Android: 9 records / 43 s, median gap 3 859 ms. Android →
      Linux: 144 records / 20 s, median gap 105.6 ms (low-latency, connectable). Asymmetry is large
      and is a UX input, not a protocol constant.
- [x] **(e) UUID filters miss layout 1.** `ScanFilter.setServiceUuid` returned **0 records** in 24 s
      while the same advertiser was being received unfiltered. The risk in "Consequences" below is
      real: Android discovery cannot filter on the service UUID when a payload is present.
- [x] **(f) Device recorded** in [`docs/device-matrix.md`](../device-matrix.md).
- [x] **(d) Screen-off behaviour.** Advertising continues unchanged with the screen off (8.2/s
      asleep vs 8.0/s awake); **scanning stops** — 0 records in 35 s asleep, resuming instantly on
      wake. A receiver must run in a foreground service; an activity alone cannot hear a peer in a
      pocket.
- [x] **(e, remainder) Filter matrix.** `setServiceData` matches a layout-1 advertisement (exact, and
      with a mask), rejects a deliberate mismatch, and matches nothing on layout 2; `setServiceUuid`
      matches layout 2 and misses layout 1. So one filter mode per layout, or an unfiltered scan.

Decision 3 ("designed for a 10-byte budget") still stands and is now backed by both ends. Decision 1
and 2 (one UUID per advertisement, receivers accept both forms) are consistent with every
measurement: the UUID arrived as the service-data key and never in the list. Decision 4 (legacy
baseline) is reinforced: extended advertising exists on the test phone but the protocol must never
require it, and legacy gives 10 bytes on both platforms.

The filter matrix is the practical price of decision 2: because a data-carrying advertisement has the
UUID in the service-data field rather than the UUID list, an Android scanner must either combine both
filters (Android ORs them) or scan unfiltered and match in code. This is recorded here so no
implementation "optimises" discovery into a UUID filter and then quietly sees nothing.

One operational caveat worth carrying into the spec: `ble-probe`'s `uuids` field is BlueZ's
aggregated view and listed the UUID even for layout 1, so it must not be used to infer the
advertisement layout. See the spike notes §"Operational quirks".

Accepted. Reopen only if a later platform (OEM or Android version) breaks one of the four decisions;
the extended-advertising ceiling is deliberately not a blocker, because legacy advertising is the
baseline and extended is optional.
