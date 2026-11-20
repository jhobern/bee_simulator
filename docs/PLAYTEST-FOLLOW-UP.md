# Playtest follow-up plans

Status: **implemented**, 20 November 2026.

These plans address five UX findings from an actual production-browser playtest
and two bugs. The user authorized the approved plan and both bug fixes after
the behavior decisions below. The original delivery criteria remain here for
traceability; implementation evidence and remaining limits follow.

### User-confirmed behavior

On 20 November 2026, the user selected:

- **Next completion:** restore the starting state on completion. Starting
  paused returns to pause; starting while running resumes that speed.
- **Manual harvest default:** pack available jars, preserving current behavior.
  Keep in bulk is an explicit alternative; existing queued jobs are unchanged.

### Delivered

- Theme-aware control/readout text, including weak explanatory text and
  successful results, with measured light/dark/striped-background contrast.
- Next completion restores its starting state, respects alert/manual stops
  and explicit speed choices, and clears stale frame-time backlog.
- A shared manual-harvest confirmation defaults to packing and offers bulk
  output. Its current-yield preview includes lost nectar, remaining food,
  available jars and existing bulk. The dashboard does not expose hidden comb
  information. Contracts show matching unreserved stock across all yards.
- Instrument benefits, collection route, stored readings and age are visible.
  Projections explain field-specific visit spacing, stale data and excessive
  uncertainty. Inspection results summarize the actual completed observation.
- Shop, Keepers and calendar use taller desktop defaults while retaining
  bounded scrolling. Keeper status/latest result stay above the scrolling
  body. Calendar flower names stay fixed while months scroll.
- Itinerary headers use separate keeper-name IDs, not visible `##` suffixes.
  Independent expansion survives selection and dismissal/index changes.
- Simultaneous same-parent split daughters now use independent deterministic
  seeds from a persisted per-parent split sequence. This also covers direct
  split callers, unlike allocating a keeper work ID alone. Old saves default
  the sequence to zero; existing queens are not rewritten.

### Verification and remaining limits

Focused regressions cover preview/execution agreement, reservations and
cancellation, cross-yard contract availability, forecast readiness, skip
interruptions, frozen calendar labels and keeper identity. The library suite
exposed one old exact-queen expectation that needed the new split-event seed;
that expectation was updated and passes, and the rest of the suite passed.
Native/wasm production Clippy, formatting and the production browser build pass.

An isolated production Chromium run used the ordinary $1,000 start. It bought
records, installed a scale, inspected, advanced from pause with a previous
256x speed, bought jars/a pine kit and harvested 385 g into bulk. The skip
stopped at its completion tick and stayed paused; the harvest packed no jars.
A subsequent default-packing queue survived reload/load along with clock,
wallet, workforce and business state. Actual 360x360 and 480x360 interactions
covered harvest confirmation, calendar month navigation and scrolled keeper
results. See `BROWSER.md` for captures, scaling and runtime limitations.

No economy constants were changed. This follow-up did not replay swarm recovery
or a remote-yard campaign; existing regression coverage is not a new human
assessment of those loops. Physical touch, current-build Firefox/WebKit,
long-session reliability and human enjoyment/readability approval remain open.
High-DPI emulation rendered and accepted input, but transient blank captures
after changing emulation prevent a full scaling reliability claim.

## Evidence and boundaries

The agent played an ordinary $1,000 start for about ten real minutes and six
game days at 1280x800. It completed eight keeper jobs, harvested honey, sold
three jars for $85, and recovered a swarm. It ended with $523 and two hives.
Progression worked; the findings concern clarity and interaction cost, not
proof that the economy is broken.

This was one short, early-game session. Staff, breeding, winter and remote-yard
management were not played through. Do not remove instruments, simplify away
the bulk/retail distinction, or rebalance prices on this evidence alone.
Preserve the visible colony growth, useful job queue and swarm-recovery loop.
Development remains GUI-focused; keep existing terminal behavior intact.

## 1. Readable controls and results

**Observed:** Available shop products, successful job results and some
dashboard readings appeared very faint against the light UI background.

**Approved outcome:** Ordinary information is readable in both light and dark
themes; disabled controls are distinguishable without making important
explanations illegible.

**Implementation plan**

1. Inventory explicit text colors in `src/gui/mod.rs`, `keepers.rs`,
   `operation.rs` and management sections against their actual backgrounds.
   Include striped rows, selection, hover, disabled states and result notices.
2. Replace ordinary hard-coded pale text with egui's theme-aware text colors.
   Use a small shared semantic color helper only where success, warning,
   uncertainty or error needs a consistent theme-specific treatment.
3. Keep status words/icons alongside color. Do not make a successful result
   appear disabled, or use muted text as the only indication of availability.
4. Leave terrain, comb and bee-art palettes alone; this is a control/readout
   contrast repair, not a visual redesign or forced-dark-mode workaround.

**Acceptance**

- Target at least 4.5:1 contrast for normal-size essential text on its rendered
  background, including important explanatory text. Measure actual
  composited colors, not just uncomposited RGB constants.
- Focused light/dark palette checks and browser captures cover the shop,
  dashboard and job results. Existing art contrast thresholds are not relaxed.
- Repeat the pine-kit purchase task without confusing purchasable and disabled
  rows. Human judgement remains necessary for final readability approval.

**Scope:** Small. Independent of the other plans.

## 2. A predictable stopping point for Next completion

**Observed:** Invoking Next completion from pause resumes the old running
speed afterward, including 256x. Reviewing the result requires another pause.

**Implemented behavior**

| How skipping started or ended | Result |
|---|---|
| Started paused; completion or queue exhaustion | Return to pause |
| Started running; completion or queue exhaustion | Restore the starting speed |
| Stop skip or explicit pause | Stop advancing and remain paused |
| Failure/alert pauses the simulation | Keep that pause; never override it |
| Explicit speed choice during skipping | End skipping and honor that choice |
| Load/new game | Clear the transient skip state |

**Implementation plan**

1. Replace the completion-counter-only `GuiApp::skipping` state with the
   counter plus the speed to restore. Keep this UI-only state out of saves.
2. Give the top-bar entry action and `run_skip()` one shared finish/cancel
   path. Clear elapsed-time backlog so an extra ordinary frame cannot advance
   immediately after a paused completion.
3. Preserve the existing per-frame work budget, alert handling, autosave
   checks and ability to stop an overnight trip. Keep the control's width
   stable when its label changes.
4. Explain the stopping behavior in the button tooltip and surface the
   completion summary without requiring the user to hunt through the queue.

**Acceptance**

- From paused states with previous speeds 1x and 256x, the first eligible
  completion ends the skip and subsequent frames do not advance the clock.
- Starting while running restores the intended speed; manual stop, alert
  pause, multiple same-tick completions, no-work and load/new-game paths
  behave as specified.
- Repeat inspection -> Next completion -> read result in the browser without
  needing an additional Space press.

**Scope:** Small. No simulation-speed or job-duration rebalance.

## 3. Harvest output choices and visible contract progress

**Observed:** A super harvest yielded only 25 g despite kilograms of total
comb stores. A later 1.4 kg harvest automatically packed six jars, competing
with an accepted 5 kg bulk-honey contract. Contract progress was not visible.

**Approved outcome:** Before committing keeper time, the player can understand
which frames are targeted, what is currently harvestable, and whether the
output stays bulk or is packed.

**Implementation plan**

1. Introduce a shared harvest preview using the execution path's eligibility
   rules and units: target frames, capped harvestable amount, stores remaining,
   available jars, estimated packed amount and bulk remainder. Explicitly
   distinguish all comb stores from selected-frame/super yield.
2. Label the preview as current or estimated, not a promise: bees, other jobs,
   moved frames and reservations can change the outcome before execution.
   Preserve existing observation boundaries; a dashboard or standing-order
   preview must not reveal hidden live hive state.
3. Add a clearly labeled output choice at the manual harvest entry points:
   **Keep in bulk** or **Pack available jars**, defaulting to packing as
   confirmed by the user. Use the existing
   `Work::Harvest.max_jars`/`Assignment::packing_limit()` behavior:
   `Some(0)` already expresses no packing. Preserve existing saved jobs and
   automatic-order limits instead of introducing a duplicate job type.
4. Make queue labels and completion summaries reflect the choice. Account for
   the fact that current packing can also consume pre-existing bulk stores;
   never imply that only the newly harvested honey will be packed.
5. In `src/gui/business.rs`, show deliverable bulk / required quantity,
   variety and time remaining. Share the availability calculation with
   `deliver_honey_contract()`: it sums matching unreserved bulk across all
   yards, not just the selected yard. Packed jars do not count.
6. Explain shortages beside Deliver, including reservations where relevant.
   Retain execution-time validation and explicit error reporting.

**Acceptance**

- With unchanged state, preview and execution agree for empty supers,
  mixed/uncapped frames, available/reserved jars and existing bulk inventory.
- Keep in bulk packs and reserves zero jars. Packing respects its limit;
  cancelling either job returns only its actual reservations.
- Contract progress agrees with delivery across multiple yards and honey
  varieties; queue/cancel/packing changes update it without stale values.
- A player can complete a harvest intended for a bulk contract without
  accidentally converting it to retail jars. Existing save fixtures load
  without changing the meaning of queued jobs.

**Scope:** Medium. No automatic contract stock locking, unpacking jars,
partial deliveries or economic rebalance in this pass.

## 4. Show what monitoring buys, and when it becomes useful

**Observed:** A $150 scale was marked Installed without a prominent first
reading. $300 records initially showed `?` projections. Inspection completion
could read `completed: []`, leaving the useful result unclear.

**Approved outcome:** Purchase descriptions explain the new information and
collection conditions; results explain what is known, missing or stale.

**Implementation plan**

1. Add concise benefit/prerequisite text beside instrument and record-keeping
   purchases in `src/gui/records.rs`, using the actual model's semantics.
   Do not call a stores estimate gross hive weight or a moisture proxy %RH.
2. Show each installed device's latest collected reading, units, collection
   age and collection source, or a specific waiting reason. Do not invent a
   trend when no previous comparable reading is retained.
3. Explain on-site collection versus gateway updates before purchase and after
   installation. Clearly distinguish direct colony-view information from the
   dashboard's recorded/remote knowledge; do not remove either in this pass.
4. Expose projection readiness from `src/sim/observation.rs` alongside the
   existing forecast calculation. Reuse its eligible-reading selection rather
   than duplicating the three-visit/half-day-spacing rule in the GUI.
5. Show field-specific readiness, such as qualifying visits collected,
   earliest useful next visit, missing brood inspection, stale data or excess
   uncertainty. Three qualifying readings must not falsely promise that every
   projection is available.
6. Replace debug-style concern lists in inspection completion messages with a
   concise observed summary and either actionable concerns or "No concerns
   found." Use the completed inspection, not subsequently changed live values.

**Acceptance**

- A new instrument displays a reading or an accurate collection prerequisite,
  including when the keeper is away and no gateway is installed.
- Readiness agrees with actual forecasts for quick/full inspections,
  too-close visits, old readings and uncertain projections.
- Healthy and concerning inspections both give understandable results;
  no player-facing `[]` or raw concern-enum formatting.
- Revisit instrument value with a small remote-yard scenario before deciding
  that any device is redundant or changing its price.

**Scope:** Medium. Presentation and shared readiness logic, not new sensor
accuracy, free remote knowledge or a new tutorial system.

## 5. Use desktop space without reintroducing inaccessible controls

**Observed:** On a 1280x800 desktop, management and shop windows still used
roughly 420 px of height. Expanding sections displaced results. Scrolling the
calendar to September moved the plant names out of view.

**Implementation plan**

1. Give long-content dialogs viewport-relative default heights, with a cap and
   comfortable margins. Apply this selectively to shop/keepers/calendar; do
   not enlarge short confirmations and prompts needlessly.
2. Preserve stable top-left positions, stable action rows, retained user
   resizing and all existing narrow-screen scrolling. `layout.rs` currently
   fixes minimum and maximum width to the same value: adjust that constraint
   deliberately only for dialogs intended to support user resizing.
3. Keep a compact current-job/latest-result summary outside the Keepers
   scrolling body, with full queues/history still in the body. On short
   screens, reduce the summary rather than starving the scrollable controls.
   Reuse existing job/result data; do not build a second notification system.
4. Freeze calendar species names and align a horizontally scrolling month
   section beside them. Keep one coordinated vertical layout so names and
   values cannot drift apart.
5. On first open, bring the current month into view; after manual scrolling,
   preserve the user's position. Offer a small "Current month" action rather
   than snapping the scroll position back every frame.

**Acceptance**

- At 1280x800, inspecting job results and switching management sections takes
  fewer scroll/collapse operations than the recorded playtest sequence.
- September and later months remain readable beside the correct species.
  Month changes and reopening do not unexpectedly steal scroll position.
- At 360x360 and 480x360, all actions and close/cancel controls remain
  reachable by wheel and scrollbar drag. Resize an already open desktop
  window down to these sizes, then back up.
- Repeat moving-target checks after purchases, section expansion and job
  completion. Include light/dark themes and a high-DPI/scaled viewport.

**Scope:** Medium. No wholesale navigation redesign or new tabs unless this
bounded experiment fails to reduce the demonstrated friction.

## 6. Remove the exposed itinerary identity suffix

**Fixed low-severity cosmetic bug:** Keepers previously displayed
`Itinerary and estimated arrival times##0`.

**Implementation plan**

1. In `src/gui/keepers.rs`, supply a clean visible title and a separate egui
   ID scope/explicit collapsing-header ID for the keeper.
2. Keep the ID unique and stable across selection and supported keeper-list
   mutations; use an existing stable keeper identity where available.
3. Preserve independent expansion state for each keeper.

**Acceptance:** Two keeper itineraries show no internal suffix, expand
independently, and do not transfer the wrong expansion state after dismissal
or selection changes.

**Scope:** Small. Implemented.

## 7. Distinct identities for simultaneous split daughters

**Fixed medium-severity, pre-existing bug:** Two queenless keeper
splits of the same parent completed on the same tick called `Queen::daughter()`
with identical inputs. The daughters receive identical IDs and trait draws.
The scenario was reproduced end-to-end before the fix.

**Implementation plan**

1. First reproduce through two equally skilled, co-located keepers with
   separate eligible frame selections, two kits and sufficient yard capacity.
   Establish that both splits succeed and complete on the same tick.
2. Allocate a distinct deterministic offspring seed per successful split,
   then use the existing `daughter_seeded()` path. Prefer the existing
   persisted colony-identity allocation if it can be assigned before daughter
   creation and covers the real split entry points; do not seed from wall
   time, frame indices, vector positions or tick alone.
3. Trace direct split callers and natural daughter creation before choosing the
   minimal API change. Ensure independent split events cannot reuse the same
   seed; preserve maternal lineage and queenless maturation timing.
4. If a separate event counter is genuinely required, persist it with a
   backward-compatible default and define deterministic initialization for
   older saves. Keep unrelated world RNG streams unchanged.
5. Do not silently rewrite queens already present in saved games. Any repair
   of existing duplicate identities would be a separate migration decision.

**Acceptance**

- The reproduced simultaneous splits have distinct queen identities and
  independent deterministic inheritance draws. Do not require every trait
  value to differ: clamping can legitimately produce matching values.
- Replaying from the same saved pre-split state yields the same offspring;
  save/reload between successive splits does not reuse an event seed.
- Purchased-queen splits, failed/cancelled jobs, ordinary single splits,
  breeding batches and lineage tracking retain their intended behavior.

**Scope:** Medium. Reproduced and fixed; no migration of existing queens.

## Suggested delivery order and release gate

1. **Low-risk clarity:** plans 1 and 6.
2. **Control and feedback:** plans 2 and 4.
3. **Informed economic decisions:** plan 3.
4. **Navigation efficiency:** plan 5, integrating the compact summaries from
   plans 2 and 4 without duplicating them.
5. **Correctness track:** reproduce plan 7 early once bug work is authorized;
   fix independently rather than treating UX work as a prerequisite.

Plans 1, 2, 3, 4 and 6 have no strict implementation dependency on one another.
The final pinned-summary integration in plan 5 depends on the chosen result
presentation from plans 2 and 4; calendar and sizing work can proceed alone.
Plan 7 is independent.

For each implementation, add focused failing-before/passing-after regressions,
run the affected suites and existing formatting/lint/build checks, and retain
the previous control-accessibility regressions. Use isolated browser profiles
and temporary save locations only.

Finally repeat the ordinary-budget play sequence: inspect -> advance to
completion -> read result -> choose harvest output -> check contract progress
-> interpret an instrument -> recover a swarm. Record clicks, scrolling,
unexpected time advancement and incorrect assumptions, not just screenshots.
Keep economy/mechanics changes out of that comparison. Human enjoyment and
device usability remain separate approval gates, not conclusions from one
agent playthrough.
