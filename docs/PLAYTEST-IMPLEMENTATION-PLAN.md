# Playtest clarity and usability: implementation handoffs

Status: implemented and approved by the parent reviewer. Owner agreed to the proposed clarity and
usability improvements on 30 November 2026, then requested focused GPT-6 Astra
implementation agents with parent review and approval. This document defines
their bounded work packets; it does not authorize an unattended workflow.
Frame storage has its own approved contract in
[FRAME-STORAGE-DESIGN.md](FRAME-STORAGE-DESIGN.md).

## Evidence and scope

The 30 November browser campaign on `a544b7b` used the normal $1,000 start in
the North-West Coast and covered a year plus a season. It ended with two
surviving colonies, $2,861, no arrears, 110 jars sold and a completed honey
contract. Three reared queens returned; two were sold and one introduced.
These findings justify clearer decisions and feedback, not a general rebalance.

Specific observations:

- A caught swarm had foundation but no drawn comb or food. Feeding failed;
  transferring a food frame rescued it.
- Upgrade work could reserve nothing and consume working time before failing.
  Better stock arriving at the planned yard before execution can make it
  succeed; it is not an inherently impossible job.
- Standing orders choose one matching action per idle keeper each morning,
  from that keeper's beliefs. A blocked higher-priority action can prevent
  a lower-priority one being attempted.
- The final congested colonies had 32 and 24 frames and no queen excluders.
  Generic excluder advice was not a diagnosis of that case.
- Automatic harvest plans include only inspected frames above the first box
  with at least 80% capped-honey cells. Large mixed stores need not trigger it.
- Brood-temperature trouble was visible separately from inspection concerns.
- Late-summer queen rearing waited until the following spring to mate.

Cut comb also burns stores indirectly when bees rebuild: the current model
charges four food units per drawn cell; a full honey cell holds six units.
That can free additional cells elsewhere as food is consumed. This depends on
building actually proceeding, where food is taken, and incoming forage; it is
not guaranteed immediate queen-accessible space. Keep this legitimate trade-off
in explanations without recommending destruction of comb as the first response
to congestion or changing wax costs.

## Instructions included with every agent handoff

Implement only the assigned packet against the current checkout. Read the
canonical files and existing tests before editing: this is a starting map, not
permission to replace existing implementations wholesale. Do not launch other
agents. Do not commit unless separately asked.

- Preserve existing terminal behaviour and shared simulation semantics.
- Keep prices, loss probabilities, wax costs, harvest thresholds, scheduling
  cadence, biology and retail demand unchanged unless the packet explicitly
  authorizes a behavioural change.
- Do not reveal hidden live hive state through dashboards, order previews or
  forecasts. Use known inventory, settings, recorded observations and their age.
  Direct open-frame previews may keep their existing information access.
- Persist gameplay history and new observations with backward-compatible
  defaults. Missing old data means unknown/incomplete, never invented history.
- Preserve hive targets, resource reservations, refunds, manual-job priority,
  skip/pause behaviour and explicit errors. Do not silently purchase, retarget,
  discard work or change payment selection.
- Reuse `units`, calendar conversion, existing colour/layout helpers and the
  shared action paths. No raw agent counts in player-facing bee captions.
- Add focused behavioural regressions, including failures and old-save cases
  where relevant. Do not add tests that merely duplicate label constants.
- Work only in the assigned scope. Identify an integration patch for shared
  files instead of overwriting another packet's edits.
- Return changed files, behaviour delivered, checks actually run, remaining
  limitations, and any migration or integration requirements. Stop after the
  packet; do not implement attractive adjacent features.

## Coordination and dependencies

Each packet below is a separately delegable objective, not a request to start
all agents at once. Split large packets further where useful (crowding and
thermal diagnostics, for example). Use worktrees or sequential integration for overlapping
files; do not have multiple agents edit the same shared checkout files.

| Packet | Actual prerequisites | Primary ownership |
| --- | --- | --- |
| P1 Action readiness and swarm arrival | None | Keeper readiness/reservations and action entry points |
| P2 Observed crowding and thermal diagnosis | None | Observation model, concerns, colony advice |
| P3 Standing-order explanation and staffing | P1 readiness, P2 observation contracts | Staff evaluator and staff panel |
| P4 Breeding decisions and economics | None | Breeding model/panel and outcome accounting |
| P5 Useful regional outlooks | None | Forecast panel and record-based context |
| P6 Seasonal operation accounts | P4 result accounting contract | Persisted seasonal accounting and economy hooks |
| P7 Swarm incident history | None | Discovery/recovery history and incident panel |
| P8 Management navigation | P1-P7 integrated feature panels | Keeper window shell, navigation and layout |
| P9 Combined verification | P1-P8 | Integration and runtime evidence |

P1 and P2 overlap in `keepers.rs`; P2 and P5 overlap in `records.rs`; P4 and
P6 touch breeding accounting; P1 and P7 touch wild-work completion. These are
merge constraints, not reasons to invent logical dependencies. Stage the
interface changes before dependent work. P6's distributed economy hooks should
be integrated after other feature patches touching those same paths.

## P1: action readiness and swarm arrival

**Objective:** make known prerequisites and intended effects visible without
removing intentional advance planning.

**Read/own:** `src/app/keepers.rs`, `app/keepers/reservations.rs`,
`app/keepers/wild_work.rs`, `app/wild_jobs.rs`; upgrade/equipment functions in
`src/app.rs`; relevant action buttons in `gui/mod.rs`, `gui/keepers.rs` and
`gui/harvest.rs`. Extend existing keeper/control tests.

**Deliver:**

1. A small shared, non-mutating readiness result: target, known missing
   inventory, reserved supplies, intended changes and facts requiring an
   inspection. Reuse upgrade selection logic rather than maintaining two
   replacement algorithms.
2. For upgrades, show better parts available at the target yard, matching box
   depths and displaced parts returned to stock. Distinguish already-best
   equipment from a potentially satisfiable stock shortage.
3. Normal queueing surfaces an actionable missing-supply explanation before
   committing known-doomed work. Where the existing payment/reservation model
   permits future fulfilment, offer explicit "Queue for later - supplies
   required". Never imply absent goods are reserved. If another work type's
   up-front reservation requires stock now, explain that and expose the
   existing pay-when-performed choice; do not silently bypass reservations.
4. Recheck at work start and execution. Do not introduce an indefinite
   wait-for-stock scheduler: if still impossible at start, finish explicitly
   as blocked/failed without consuming the full onsite duration. Preserve
   failure notices, pause policy and refunds. State that late changes can
   still cause failure after work starts.
5. Audit upgrade, add-box, extraction/packing and instrument-install entry
   points for the same known-prerequisite problem. Use inspection-required
   wording for biological uncertainty rather than omniscient disabling.
6. On swarm arrival, explain foundation versus drawn comb, the need for food
   and the possibility that syrup cannot fit. Link to the colony/frame bench.
   Do not grant free food, alter swarm construction or automatically move a
   donor frame.

**Acceptance:** no-stock upgrade warns; explicit advance planning succeeds
if better stock arrives before start; another yard/hive cannot satisfy the
target by selection alone; same-tier/shallow stock is not misrepresented;
reserved parts are not double-counted; disappearance/cancellation/refund and
empty-yard paths are safe. Swarm guidance distinguishes inability to store
syrup from an unaffordable purchase. Delayed biological changes remain
execution-validated.

## P2: observed crowding and thermal diagnosis

**Objective:** explain what was observed, what it means and which actions
could help, without generic advice pretending to be a specific diagnosis.

**Read/own:** `sim/observation.rs`, `sim/hive.rs`, `sim/hive/instruments.rs`,
`app/keepers/alerts.rs`, relevant inspection recording in `app/keepers.rs`
and `app/staff.rs`; `gui/operation.rs`, colony summary/sidebar and records
rendering. Reuse harvest previews and frame transfer constraints.

**Deliver:**

1. Record the minimum additional inspection facts needed to distinguish
   queen-accessible drawn space, other drawn space, foundation, inspected
   excluder configuration and occupancy by food versus brood. Preserve the
   existing meaning of `storage_room` for standing orders and old saves;
   add fields instead of silently changing it.
2. Produce one shared observation-based diagnosis for inspection results and
   the dashboard. Include evidence age and unknown cases.
3. Advice branches: extract suitable honey to reopen drawn cells; move
   compatible empty drawn frames below an observed excluder; allow time and
   food for drawing existing foundation; add capacity when genuinely needed;
   review brood/pollen distribution or a suitable split when extraction is
   not the relevant remedy. Avoid excluder instructions when none was observed.
4. A recorded-frame recommendation is a plan, not a promise that the frame is
   unchanged. Execution and direct previews must revalidate it.
5. Explain extraction versus cut comb: immediate drawn cells versus foundation,
   delayed wax work/food burn, remaining stores and discarded nectar. Do not
   claim exact future space gains or recommend destroying brood/food blindly.
6. Capture thermal evidence at the observation boundary. Distinguish brood-core
   and box-air readings, probe coverage, whether brood was present, and age.
   Use existing thermal thresholds. Old saves and missing sensors remain
   unknown. Do not infer historical brood deaths from one cold reading.
7. Add observed thermal concerns to the established new/worsening/recurrence
   alert machinery. Avoid new repeated pauses from unchanged readings.
   Use "No concerns in the recorded checks" or equivalent when coverage is
   incomplete, not an unconditional health guarantee.

**Acceptance:** no-excluder food-bound hive, spare comb above excluder, foundation
without usable laying space, brood/pollen-heavy congestion, stale/legacy
observations, and no-brood cold hive produce different appropriate diagnoses.
Unchanged concerns do not repeatedly interrupt; recovery and recurrence do.
Dashboard access does not reveal an unseen temperature or current frame state.

## P3: standing-order explanation and staffing

**Objective:** make the existing scheduler and employee value understandable.

**Read/own:** `app/staff.rs`, `gui/staff.rs`, staff/keeper tests. Consume P1
readiness and P2 observations; do not duplicate their logic.

**Deliver:** put selected keeper and stationed yard directly above the editable
orders; show available cash versus reservations, daily wages, current/queued
work and utilisation with its measurement period. Before hire, show first-day
and recurring wages; do not promise utilisation from unknown future demand.

Extract a side-effect-free evaluation used by both scheduling and its preview.
Show candidate order/colony, why earlier rules do not match or block it, the
keeper's supporting inspection, and the next morning evaluation. If busy at
that morning, explain the skip rather than promising a precise completion.
Show the actual priority/tie ordering, one-action limit and manual precedence.
Explain automatic harvest's first-box exclusion and 80% observed capped-cell
threshold when relevant. Reordering rules must visibly change the preview.

**Non-goals:** no immediate post-job rescheduling, skipping blocked rules,
cross-keeper shared beliefs, changed harvest thresholds or automatic staffing.

**Acceptance:** empty beliefs, two keepers with different beliefs, hired but
unassigned keeper, busy-at-dawn, blocked top rule, restocking, manual priority,
ties, threshold edits and selecting/dismissing a keeper all agree between the
preview and the real scheduler. Looking at the preview changes no state.

## P4: breeding decisions, timing and economics

**Read/own:** `app/breeding.rs` and tests, `gui/breeding.rs`; reuse queen record
grading in `gui/records.rs` and duration modifiers in `app/keepers.rs`.

**Deliver:**

- Separate shared records cost ($300), one-time rearing unlock ($500), batch
  cost ($80), four intended queens, sale price ($60) and 10% loss per queen.
  Derive displayed numbers from constants; do not change those constants.
- Explain replacement supply, line development and surplus sales as three uses.
  Current temper affects keeper duration; productivity affects laying and
  hardiness affects winter-bee life. Do not repeat obsolete module comments
  claiming temper has no effect.
- Show stage dates using the game's compressed calendar: 10 days rearing plus
  4 to mating age, followed by eligible spring/summer dry daylight at >=12 C.
  Before queueing, label dates as estimates from a stated assumed graft time;
  once grafted, use the real start. Never imply an exact weather forecast.
- Highlight an autumn/winter crossing and the earliest seasonally eligible
  date. Keep colony prerequisites, queue/travel delays and local drone influence
  visible.
- Show all-sold scenarios: 0/1/2/3/4 returns give -$80/-$20/$40/$100/$160
  contribution before setup and wages. Expected 3.6 returns, $216 revenue and
  $136 contribution are long-run expectations, not guaranteed fractional queens.
  Approximate setup recovery: four all-sold batches for the unlock, six if
  attributing the entire records cost; label assumptions and exclude wages.
- Separate retained inventory and conditional avoided purchases from revenue.
  Reared queens are not automatically equivalent to purchased Select queens.
- Compare identities, breeder lineage and actually recorded broad grades.
  Untested daughters remain untested; generation is not a quality score.
  Reuse the existing three-observation knowledge rule; do not expose raw traits.
- Persist bounded batch outcomes and sales/introduction attribution, including
  partial results and setup inclusion. Define a small read-only accounting
  contract for P6. Old batches without origin detail are "unattributed", not
  assigned to a guessed breeder.
- Present partial return as completed with losses, not a failed keeper task.
  Retain existing pause-on-loss behaviour and notice compatibility in this
  packet; do not change it accidentally while improving labels.

**Acceptance:** stage/calendar boundary cases, all loss-count scenarios,
already-owned records/unlock, queued versus started timing, weather delay,
sale/reservation/cancellation/introduction, and reload preserve correct
accounting without duplicate income. Lost, sold, reserved and retained queens
remain distinct. A queen's inherited hidden traits stay hidden until the
existing observation rules support displaying a grade.

## P5: useful regional outlooks

**Read/own:** outlook-specific `app/records.rs` and `gui/records.rs`,
`sim/calendar.rs` as context. Reuse rather than rebuild the public-flora model.

**Deliver:** selected yard's region first; purchase/current/expiry dates and
cost adjacent to the bulletin; explain forage potential/site, units and ranges
with enough precision not to collapse small values to misleading integers.
Link named flowers to the free flow calendar. Compare public regional
potential, normals and season timing without claiming a relocation profit.
Keep any colony records shown alongside in a separately labelled, dated
section. "No usable yard observation" is different from poor regional forage.

**Non-goals:** predicting actual weather, true standing nectar, hidden stores,
guaranteed honey yield, automatic moving or changing the $50 price.

**Acceptance:** selected region, zero mapped sites, tiny/large ranges, expired
bulletin, unknown/stale colony records and buying twice in the same month
retain the actual purchase/model behaviour. New labels never imply the public
outlook is a colony-specific yield prediction.

## P6: seasonal operation accounts

**Objective:** explain the business without mislabelling stock changes as
production or cashflow as profit.

**Read/own:** existing `DayTotals`, `record_day`, rates, fees and retail in
`app.rs`; `app/business.rs`, staff wages, reservations, records costs and wild
job economy. Coordinate narrowly scoped hooks in other packets' action paths.
Inspect existing `gui/business.rs`, `gui/summary.rs`, `gui/operation.rs` before
choosing the report home.

**Deliver:**

1. Persist season aggregates with their actual coverage start/end and opening
   balances. Existing rolling day totals are a starting reference, not enough
   to reconstruct categories. Old saves start a labelled partial season.
2. Separate harvested honey, packed jars, sold jars, bulk/cut-comb sales,
   contracts, queen sales, supplies, equipment/site purchases, staffing,
   recurring fees, paid amounts and arrears. P4 owns batch-specific detail;
   do not count its income twice.
3. Distinguish wallet cash movements, reserved funds and expenses consumed.
   The existing refund-before-execution mechanism must not appear as fresh
   revenue followed by duplicate expenditure. Test season-crossing reservations.
4. Every player-affecting cash mutation in scope must either have an explicit
   category or a visible, explained legacy/unclassified category. Inventory
   transfers are not production or sales. Unpaid costs are not paid cash.
5. Present cashflow and operating contribution with definitions; do not call
   either net profit without inventory valuation/depreciation. Retained queens
   are not revenue. Include colony losses and related P7 events only through
   their existing summaries, not another independent event source.
6. Keep aggregates compact, with an explicit retention policy aligned with
   existing history patterns and a visible coverage boundary. No per-tick log.

**Acceptance:** harvest->pack->sale is accounted once; pure transfer changes no
income; failed/prepaid/cancelled actions reconcile balances; season-boundary
reservations and wages in arrears reconcile; old and new saves reload without
fabricating history. Cover native direct and GUI queued economy routes.

## P7: swarm incident history

**Read/own:** `sim/wild.rs`, `app/wild_jobs.rs`, `app/keepers/wild_work.rs`,
wild discovery UI and message paths. Inspect existing swarm IDs and discovery
flags before designing additional history.

**Deliver:** a compact persisted record for known incidents: observed source
where actually known, discovery time, observed population estimate, recovery
window, location and outcome (available, recovery queued, recovered, lost or
departed). Use stable event IDs to deduplicate sightings. Keep historical
incidents after live swarms disappear; mark old-save history as partial.

Link a recoverable incident to the existing recovery action and its readiness
checks. Show the relationship to a known colony population drop without
claiming an unknown source. Do not reveal undiscovered swarms, exact hidden
departure times or unobserved population changes; distinguish a known expiry
from a displayed estimate. Preserve existing live-object cleanup and recovery
costs. Use a documented compact retention policy, not unbounded message copies.

**Acceptance:** discovery without source, known owned-colony swarm, departure,
queued recovery arriving too late, successful capture, duplicate sightings,
reload and moved/dead source colony keep correct links and reveal no new map
knowledge. P1 arrival guidance and this history describe one recovery.

## P8: stable management navigation

**Read/own:** `gui/keepers.rs`, keeper-window state in `gui/mod.rs`,
`gui/layout.rs`, existing `gui/control_tests.rs`.

**Deliver:** stable sections for Jobs, Records, Staff, Breeding, Contracts,
Accounts and Incidents, grouping where it improves narrow-screen usability.
Reuse feature panels from P1-P7 rather than rebuilding their actions.
Keep selected keeper, current work, payment mode and latest result visible;
preserve section and per-section scroll state during ordinary navigation.
Clearly label global/latest-other-keeper results rather than implying they
belong to the selected keeper.

Retain safe keyboard focus, conditional-job editing, queue reorder/cancel,
Next completion, stable button positions, view-constrained sizing and
desktop restoration. Do not force a single horizontal tab row at 360px.
UI navigation persistence may use existing GUI persistence, but gameplay
reports and observations must live in the game save.

**Acceptance:** real egui interactions navigate all sections, select/dismiss
keepers, submit and cancel actions and recover scroll positions. At 360x360,
controls remain reachable, no horizontal clipping hides essential actions,
and restoring desktop recovers useful size without overriding deliberate
resizing. Desktop and narrow-screen light/dark text stays readable.

## P9: integration and release verification

Do not rewrite completed packets. Resolve actual interface/migration conflicts
and run targeted tests first, then one combined release gate.

```sh
cargo fmt --all -- --check
cargo test --locked --features gui --lib
cargo clippy --locked --features gui --lib --bins -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown \
  --no-default-features --features gui --lib --bin gui -- -D warnings
cargo build --locked --features gui --bins
trunk build --release --locked
```

Use the repository's existing targeted test selectors during packet work;
do not run this full set independently for every agent. Documentation-only
handoffs need no build.

Run the combined browser build in an isolated profile, never player saves:

1. Ordinary-budget start, swarm capture, failed-feed explanation and food-frame
   rescue; no free resources introduced.
2. Upgrade missing stock, explicit future fulfilment, stock purchase before
   start, cancellation/refund and another-yard mismatch.
3. Two keepers with distinct observations and orders, blocked top priority,
   restocking and accurate next-evaluation explanation.
4. Inspected food-bound hive without an excluder, observed thermal concern,
   recovery/recurrence, and stale observations not leaking current data.
5. Breeding stage crossing into autumn, later successful return, partial loss,
   two sales/one introduction and correct accounts.
6. Discovery/recovery incident history, seasonal closing accounts, save/reload
   across the boundary and loading a pre-change save.
7. 1440x900 and 360x360 management navigation, desktop restoration and light/dark
   labels. Keep screenshots and exact achieved outcomes; do not claim human,
   physical-device or multi-browser approval from headless emulation.

Use deterministic scenarios for hard-to-reach failures, then a fresh
year-plus-season campaign for the combined progression. Record which results
came from fixtures versus normal play. Stop bounded helper processes and leave
only deliberate repository changes and session evidence.

### Implementation and approval record (30 November 2026)

P1-P8 and protected frame storage were implemented in bounded GPT-6 Astra
worktrees, reviewed by the parent, corrected where necessary and integrated.
No price, biological threshold or standing-order cadence changes were approved.
Multi-donor splits and storage of living brood remain out of scope.

Review corrections included compact inspection results, bounded advice,
equipment-only readiness snapshots, malformed-grid preservation, typed drag
release handling, hidden-state-safe incident/account panels, narrow accounting
rows, guaranteed queen-sale payment and storage-aware order previews.
Final browser review also replaced unsupported arrow glyphs in account labels.

The freshly rebuilt integrated native suite passed **955 tests, with 34
ignored and no failures**. The final label-only correction then passed all
three account GUI tests. Native and WASM production Clippy, native executable
builds, formatting and the Trunk release build passed.

Isolated Chromium/software-WebGL checks exercised actual frame dragging,
keeper completion, queen/brood refusal, preservation of newly drawn outgoing
comb, and extraction of 1.6 kg into bulk while discarding 42 g of nectar.
A saved pending restore loaded and completed with the same physical identity.
The final build opened all seven management sections, resized to 360x360 and
back, and loaded a pre-accounts save with explicitly partial account coverage.
Same-origin save/reload matched clock, wallet, workforce, business, accounts
and protected frames. Reload automation needed to acknowledge the existing
before-unload prompt on its owning CDP connection; this was a harness correction.

These were targeted interaction and migration checks using isolated saves
from ordinary-budget play, not a second complete 60-day campaign. The original
year-plus-season campaign above remains the progression baseline; seasonal,
financial and biological regressions are covered by the integrated tests.
This is software review and headless emulation, not physical-device or
multi-browser approval. No player save files were used.
