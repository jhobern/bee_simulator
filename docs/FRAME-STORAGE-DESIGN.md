# Protected frame storage

Status: implemented and approved after parent review, 30 November 2026.
Validation and its limits are recorded in
[PLAYTEST-IMPLEMENTATION-PLAN.md](PLAYTEST-IMPLEMENTATION-PLAN.md#implementation-and-approval-record-30-november-2026).

The owner approved the following rules after the initial feasibility discussion:

- Free, unlimited storage at each yard.
- Store brood-free, queen-free frames, preserving all their food and comb.
- Protected storage: contents do not age, spoil or feed a colony while stored.
- Blank foundation frames are free. No new foundation inventory or purchases.
- Use the existing frame-bench drag/drop interaction.
- Extraction of stored frames is included, using keeper jobs and that yard's
  extractor. The output goes into bulk for later packing or contracts.
- Assembly of future splits from frames taken from several hives is a possible
  extension, not part of this release. Living brood cannot be banked in storage.

## Interaction

Drag a hive frame onto the storage area to queue its removal. Its hive slot is
replaced with free bare foundation of the same depth at completion.

Drag a stored frame onto a hive slot to queue its return. A pristine bare frame
can be replaced freely. A developed frame is exchanged into storage rather
than discarded; it must also be brood-free and queen-free. Compatible depths
are required. Provide click/button alternatives to dragging.

Show stored frame composition, depth, honey, storage date and queued status.
The rack remains accessible at an empty yard. Do not represent the rack as a
fake hive or bypass keeper time, travel and daylight rules.

Stored extraction has a confirmation showing yield, nectar discarded and bulk
output. It preserves drawn comb, syrup, pollen and provenance according to
existing extraction rules. Stored honey is not colony food or contract-ready
bulk until the relevant transfer/extraction occurs.

## Ownership and safety

Conserve developed comb and its contents, not free blank hardware. Drawing and
banking more comb is legitimate production paid for by the bees' food and work.
Do not silently overwrite drawn comb, food, brood, cocoon history or provenance.

Use stable stored identities and stable queued hive-frame identity. Render
generations and slot indexes alone are insufficient: rearrangement while a job
is pending must not cause the wrong physical frame to be removed. Biological
changes may make a previously valid frame ineligible; check again at execution.

Reserve the relevant frames across queued/current work for all keepers.
Cancellation releases those claims. Protect against existing harvest, split,
frame and box work consuming a replacement frame unexpectedly. All failed
operations leave both locations intact and report a clear reason.

Reject storing eggs, larvae, capped brood or the queen's frame. No bees or
queen are moved with a stored frame. Do not delete disallowed contents to make
the operation succeed.

## Implementation boundaries

Core model/app:

- Yard inventory in `sim/apiary.rs`; preserve `Frame` cell/depth/cocoon/pollen/
  honey-mix serialization.
- Backward-compatible identities/defaults, load-time index rebuilding and
  explicit handling of malformed or incompatible stored frames.
- `app/frame_storage.rs` contains validation, queue helpers and atomic actions.
- Keeper work variants for store, restore/exchange and stored extraction.
- Source identity follows legitimate frame movements or invalidates an
  outstanding storage plan safely.
- Preserve existing biology and box/equipment prices.

GUI:

- A storage panel alongside the hive stacks, not a separate transfer mechanism.
- Existing live-frame drag payload remains supported; a typed stored-frame
  payload identifies origin yard, stored ID and depth.
- Green/red drop feedback, clear failure reasons and queued labels.
- Empty-yard access, narrow-screen scrolling, drag ghosts and extraction
  confirmation.
- UI gestures enqueue jobs; they never move frame contents directly.

## Acceptance

1. Store/return empty drawn comb and food frames across a season and reload,
   preserving depth, contents, cocoons and provenance.
2. Storing leaves free foundation, not duplicate drawn comb. Returning to
   developed comb exchanges it into storage.
3. Mixed honey, nectar, syrup and pollen are protected while stored. Extraction
   obeys the same conversion rules as hive extraction and never sells syrup.
4. Queen/brood present at queueing or appearing before completion causes clear,
   atomic failure. Depth mismatches, moved/replaced targets and empty-yard
   extraction without an extractor are handled explicitly.
5. Two keepers cannot claim the same frame. Conflicting queued mutations,
   cancellation, death/movement of the target and reload cannot duplicate or
   destroy frames.
6. Drag a live frame into storage, then drag it back or exchange it with another
   brood-free frame. Controls work at desktop and narrow sizes.
7. Old saves load with no invented stored frames. New saves retain the rack,
   frame identities, queued operations and extraction results.
8. Storage is not income, production, bulk honey or food available to bees.
   Seasonal reporting separates custody changes from actual harvest/sale.

## Future split assembly

Stored drawn comb and protected food frames can later become inputs to a split
planner drawing from several donors. Brood frames would need direct,
time-bounded transfers between living colonies, not frozen storage. Such a
planner must validate brood age, adult bee support, food and queen provision,
reserve every donor contribution and handle partial failure deliberately.
This storage release should preserve frame identity/provenance so that work
does not require discarding the new model, but must not implement splitting
semantics speculatively.
