# Bee Simulator — Roadmap

Plans for growing the simulator into an incremental beekeeping-business game.
This is a working document. It records the decisions already made, fleshes out
how each feature could work, and lists the questions that are still open.

**5 November 2026 — core business systems implemented in the GUI.** Open
**Keepers** (`J`) for queues, payment options, instruments, records, staff,
standing orders and contracts. Comma/period selects a keeper; `I/F/P` queues
inspection/syrup/pollen in the dashboard or a yard/hive view; `R` repeats the
last manual job. The terminal UI retains its existing behaviour.

- Work and travel persist in saves. On-site work pauses overnight; **driving
  continues after dark**. Existing overnight hive migration remains separate.
- New jobs default to **pay up front and reserve supplies**, with a pay-later
  option. Unused reservations return on cancellation or failure. Completed
  travel and work time are not refunded. Prepayment protects resources, not a
  colony that dies, a swarm that leaves, or a yard that fills before arrival.
- Scales, counters and apiary gateways are purchasable installation jobs.
  Quick/full inspections, history, store trends, notebooks, queen marking and
  broad trait grades are available through record keeping.
- Staff bring work vehicles included in wages. Skills affect duration and
  reading accuracy; promotion raises wages. Morning standing orders use each
  keeper's own inspection history; manual queued work takes precedence.
- Contracts cover bulk honey deliveries and orchard pollination. Milestones
  award reputation; it unlocks staff grades and improves retail prices.
  Selling varietal jars unlocks remote leatherwood contracts, **not a new
  restriction on where apiaries can stand**.

**9 November finalisation:** headless egui checks exercise all three management
sections at 360×360, 480×360, 800×600 and 1600×900 with 32 keepers and 640 queued
jobs. Map markers group nearby keepers, showing the selected keeper's progress
and a count; hovering lists the group. This fixes later staff disappearing due
to a global vertical offset. No human visual review is claimed.

**10 November extensions:** per-box temperature/humidity probes, acoustic
monitors, three-reading projections, paid seasonal outlooks and conditional
inspection follow-ups are implemented in the GUI and saved state. Their
measurement limits and queue/payment semantics are documented below.
Hazard-related staff mistakes remain deferred.

**10 November balance pass:** stocked yards now itemise site/nucleus/kit costs;
purchased colony stores are nursery syrup, not a resellable crop. GUI inspection
times, retail margins and new feeding-order defaults were tuned against
deterministic budgets. See [§16](#16-measured-business-balance--10-november-2026)
for before/after accounting and the remaining playtest uncertainties.

**20 November breeding and finishing pass:** GUI queen rearing is implemented
under **Keepers > Queen breeding**; see the updated phase 2 in §11. A bounded
two-year simulation pass and Chromium persistence/error-path checks are recorded
in `FUTURE-WORK.md` and `BROWSER.md`. Human playtesting is still outstanding.

---

## 1. Guiding principles

- **The player's attention is the scarce resource. Honey is the score.**
  - You can't watch every hive. Every action takes in-game time, and a keeper
    has to be physically at the apiary to do it.
  - The game keeps running while you plan. An attentive, quick player who
    keeps every keeper's queue full, reacts to alerts quickly and routes well
    should get clearly more out of the same game-time than a slow one.
  - Growth means turning attention into more output: instruments, staff,
    standing orders and good routing.
- **No artificial action budget.** There is no weekly "run sheet" or action
  counter. The player starts every action (or queues it). Actions cost time,
  and the world keeps running while they happen.
- **Automation helps, but doesn't replace the player.** Standing orders (§9)
  are deliberately blunter than manual commands: they're slower to react, act
  on stale beliefs and can't do complex jobs. A hands-on player always does
  better.
- **No prestige reset.** The operation grows continuously. Long-term goals
  come from contracts, milestones and harder country.
- **No offline progress.** The world only moves while the game is running.
- **GUI development only.** The later ruling in `FUTURE-WORK.md` supersedes
  the original parity plan. Keep the terminal compiling and its existing
  tests passing, but do not extend it.
- **Bees stay real where they're watched.** Full agent simulation is kept for
  hives being viewed. Everything else can use a cheaper model, as long as its
  results stay statistically faithful (§3).
- **Balance comes later.** The numbers in this document are starting points.

---

## 2. What exists today

The incremental-game foundations came in with 0b3f8ca (simulation) and e34c9b8
(GUI port).

| Area | Today | Where |
|---|---|---|
| Fog of information | An inspection gives an exact snapshot, which then goes stale. Estimates widen (`STALE_TAU` 5 days) and drift along a trend from the last two visits. Concerns: Queenless, LowStores, Crowded, Unseen, Stale. | `src/sim/observation.rs` |
| Instruments | GUI keeper jobs install scales, counters and gateways; collected readings, histories and notebooks persist. | `src/app/records.rs`, `src/gui/records.rs` |
| Inspection cost | GUI queued quick/full inspections take 2/4 game-hours before skill/temper modifiers, plus travel from the keeper's position. Work advances with the clock, not a blocking fast-forward. Terminal inspection behaviour is unchanged. | `src/app/keepers.rs`, `src/app/staff.rs` |
| Economy | Hiveware tiers, queen ($120), nursery-fed nuc ($260), stocked apiary ($582 = $250 site + $260 nuc + $72 pine kit), per-hive levy, site fee, arrears, ledger, extractor, syrup and pollen patties, jars and a retail market. | `src/sim/apiary.rs` |
| Colony death | Starvation and queenlessness; syrup feeding as the fix for low stores. | `src/sim/hive/economy.rs` |
| Swarming | Half the bees leave and simply disappear. | `src/sim/hive/economy.rs` (~430) |
| Forage | Persistent per-tile forage with deficit-proportional regrowth and an active-set queue. | `src/sim/world.rs`, `src/sim/flora.rs` |
| Speeds | Paused, 1×–16×. 1× is 200 ms per tick; a day is 2000 ticks and a year is 48 days, so 16× is about 20 minutes per game-year. | `src/app.rs` `enum Speed` |

---

## 3. Level of detail (LOD) and faster speeds — *build first*

**Why first:** today every hive runs `economy_step` plus full bee agents on
every tick. A 30-hive operation at 64× won't hold frame rate. Almost every
later feature (more hives, wild colonies, migration, longer play) depends on
fixing this.

### Design

**Status: built (2026-10-31).** What was built differs from the count-based
sketch further down, for a reason found while building it.

**Why the fast tier keeps its bees.** A hive's roster (`Hive::bees`) is not
only the foragers: it is the colony's whole adult population. Economy adds
bees to it at emergence, removes them when they die, and counts them for
cluster heat, nurses and water duty. Folding the foragers into counts would
mean a second population model, plus a lossy conversion every time a hive
crosses tiers.

So the fast tier keeps every bee and steps her less often:
- **Detailed:** foragers are stepped every tick (`Hive::forage_step`),
  exactly as before.
- **Fast:** foragers are stepped once every `LOD_STEP` (10) ticks
  (`Hive::forage_span`, with `dt` from `Hive::forage_gap`).
  - Every event inside the span is **anchored at the tick it falls due**:
    landing, each flower visit, the end of unloading, and the next dispatch.
    So a bee stepped in spans does the same work as one stepped every tick.
    Only the consequences, depletion and news reaching the hive, lag by up to
    nine ticks.
  - Hives are staggered across the span (`(ai·7 + hi) % LOD_STEP`), so the
    cost is spread evenly over the ticks.
  - Weather, dusk and the pollen need are read once per span.
- **Switching tiers** is trivial and lossless: both tiers hold the same
  states, and `forage_gap` makes the first step after a switch cover exactly
  the ticks since the last one.

**Which tier (`App::hive_detailed`):**
- An open hive is always detailed.
- Otherwise, at 16× and slower, a hive is detailed if the front end lists its
  apiary in `App::watched`. At 32×, 64× and 256× (`Speed::is_fast_forward`),
  every hive that isn't open runs fast.
- The GUI sets `watched` every frame:
  - Map: apiaries within `WATCH_RANGE_TILES` (24, the default scout range) of
    the screen, when zoomed in to one tile a hexagon.
  - Forage scene: apiaries within that range of its tile.
  - Yard and bench: the selected apiary.
  - Hive and dashboard: none.
- A front end that sets nothing (`None`, as the terminal view does) gets
  every hive detailed.

**Map bees and fog** need no special case, since a fast hive's bees are
real:
- The map still draws each forager gliding along her flight. It interpolates
  from her `depart`/`arrive` ticks, so a coarse step doesn't make her jump.
- Scouts lift the fog at the same rate, nearest fog first, because they are
  the same scouts.
- The forage scene is cosmetic and puts looking pleasant before fidelity. A
  fast hive reports a span's comings and goings at once (and at 256× so does
  every frame), so the scene lets them in and out one at a time, spread over
  the time they built up over and never held back more than one flight
  (`Stagger` in `gui/forage.rs`). Bees never land in clumps.

**Calibration:**
- `the_fast_tier_keeps_pace_over_a_season` runs seeds 1 and 7 for a season,
  once all detailed and once all fast. Over the season, income, population,
  stores and explored tiles agree within ±10%. At the time of writing they
  were within 1–8%, and seed 7's population was the widest gap.
- That test is a blunt instrument. Season income is limited by flower supply,
  not bee time, so even dropping the anchoring moved income by only about 3%.
- The precise checks are:
  - `a_span_lands_a_forager_where_single_ticks_would`: one forager, stepped
    every tick and in spans, through landing, five visits, the flight home,
    unloading and resting, must pass through identical states.
  - `a_fast_hive_steps_its_foragers_once_a_span`: counts steps, not time.
  - `each_view_says_which_yards_it_shows`.

**Timings** (`lod_cost_report`, an ignored test: one apiary of 16 two-box
hives, about 28k bees, warmed 60 days into December, 4 days measured, release
build on a quiet machine. `LOD_HIVES`/`LOD_WARM` change the set-up.)

| | detailed µs/tick | fast µs/tick | fast max speed |
|---|---|---|---|
| As built | ~1320 | ~453 | ~430× |
| + seen disc, ahash | ~940 | ~370 | ~540× |

256× needs at most ~780 µs per tick for the sim alone, so a fast apiary of
this size has headroom; a watched one does not. Expect ±30% between runs.

**Re-timed 2 November 2026** (quiet machine, after wild colonies, the drone
pool and migration). Each old figure was re-run on the same machine at
`27a4570` to compare like with like:

| | `27a4570` | `b33e77f` |
|---|---|---|
| `lod_cost_report` bees | 28,376 | 20,291 |
| detailed µs/tick | ~895 | ~745 |
| fast µs/tick | ~327 | ~309 |
| one-hive game (Tasmania, seed 42), mean µs/tick | ~50.6 | ~61.6 |
| … overnight µs/tick | ~3.4 | ~8 |
| day-turn tick | ~27 ms | ~27 ms |

The big apiary costs less per tick in total. Its bees are fewer because of
the new competition, so per-bee comparisons don't hold up. The one-hive game
is ~22% dearer, split by timers in `App::tick` (since removed): the wild
colonies' own step ~3.8 µs, extra flower regrowth ~4.2 µs (wild colonies
drain patches the player's bees used to have to themselves), about 4 µs that
no probe caught, and forage 1.8 µs cheaper. That is the price of the features,
not a slip, and far inside the 256× budget. The ~27 ms day-turn tick is
unchanged and is still the single largest stall in the sim.

**How many hives fit 256×** (2 November 2026, `lod_cost_report` with
`LOD_HIVES`, fast tier, same set-up). The budget is ~780 µs per tick:

| Hives | Bees | fast µs/tick | fast max speed |
|---|---|---|---|
| 16 | 20,291 | ~329 | ~608× |
| 24 | 46,784 | ~516 | ~388× |
| 32 | 73,687 | ~975 | ~205× |

The crossover is about 28 hives. Cost follows bees, not hives, so a strong
summer apiary reaches it sooner. These are sim-only figures: they leave out
render cost, and hives spread over several apiaries were not measured.

Where the time goes (per tick, measured with temporary timers, now removed):
- **Forage dominates.** Before the tuning: detailed ~1200 (bee loop ~1010,
  dispatch ~130), fast ~360 (bee loop ~270, dispatch ~90).
- **Economy is not the main cost**, at ~95 µs in either tier, despite walking
  every roster each tick. Regen is ~12.
- The fast tier only cuts the bee loop about 4×, not 10×. Event work (landings,
  visits, hops, dispatches) is the same in both tiers. A coarse travel step
  also costs about 3× a fine one, because it walks a 10-tick stretch of hexes
  to lift the fog.

What was done about it:
- **`SeenAround`** (`hive.rs`): each hive keeps a count of the rings around it
  that are all seen, and a flight that stays inside them skips
  `reveal_segment`. It resets when any tile is fogged over (`World::refogged`;
  only tests and loading a save do that) or the hive moves. This cut the bee
  loop by about 30% in both tiers. `a_covered_flight_crosses_only_seen_ground`
  checks the geometry by brute force.
- **ahash** for `Hive::flower_ads` (read for every known flower on every
  dispatch) and `World::flora_at` (every flower lookup). Dispatch fell about
  24%, and the flower memory update fell about 35%. The save format is
  unchanged.

The bee loop is now about 24 ns per bee per tick in the detailed tier, and
about 65 ns per bee-step in the fast tier. Going further would need a
structural change, such as an event queue so idle bees aren't visited at all.

**New speeds:** `X64` and `X256` (keys 7 and 8 in the GUI). The frame pump's
catch-up budget is now per speed (`Speed::catch_up_budget`), so that 256× can
actually run 256×. The terminal view, out of scope, still caps at 32×.

**Still open:**
- Wild colonies (§12) need a genuinely aggregate, count-based forager model,
  since they have no roster. The sketch below is the starting point for that.
- A debug readout of each hive's tier (`App::hive_detailed` has the answer).

### Original sketch (superseded for player hives)

**Two fidelity tiers per colony:**
- **Detailed:** the current agent model. Used for any hive open in the
  interior view, and optionally for every hive at the apiary shown on the map.
- **Aggregate:** no individual foragers.
  - Each tick (or every N ticks), the hive's foragers are split across its
    `known_flowers`, weighted by `flower_ads × yield / trip_time`.
  - Each share depletes nectar and pollen from the real forage tiles, so
    depletion and competition still happen.
  - Where several hives (including wild ones, §12) use the same tile, it is
    split in proportion to the forager effort each one applies.
  - The comb interior keeps running through `economy_step`, which is already
    a whole-colony model. Only the foraging agents are replaced.

**Switching tiers:**
- Aggregate → detailed: spawn agents from the hive's counts, with foragers
  placed out in the field along their allocated routes.
- Detailed → aggregate: fold the agents back into counts.
- Neither switch may create or destroy bees, nectar or pollen.

**Rejected:** "super-bees" (one agent standing in for k bees). Rounding at
small colony sizes caused a measurable bias.

**Calibration harness:** a test runs the same seeded colony in both tiers over
a season. It asserts that income, population and stores stay within a
tolerance (e.g. ±10%). Run it in CI so later tuning can't silently push the two
models apart.

**New speeds:** add `X64` and `X256`.
- Above 16×, the interior and map animation can drop to sampled frames.
- At 256×, every hive that isn't being viewed runs in the aggregate tier.

**Loose end (done):** at the start of a new game, flora patches used to settle
for about 570 ms over the first three days: 19.9M patch steps across 814k
sites. Patches are now laid at full capacity, and the first settle puts each
one exactly on the day's ceiling (`World::lay_patch`), so a fresh island has
nothing to regrow. The same seed still builds the same world. Pinned by
`a_fresh_island_has_nothing_to_regrow`, which counts patch steps rather than
time.

### UI
- The speed selector gains 64× and 256× (GUI built; the terminal view is out
  of scope).
- An optional debug readout shows each hive's tier (not built).

### Map bees and the fog in the aggregate tier
Today the overworld shows real forager and scout agents flying out from each
apiary, and those scouts are what lift the fog of war (`Tile::explored`). An
aggregate hive has no individual bees, which raises two problems:
- **What the map draws.** Without agents, an aggregate apiary would have no
  bees in flight on the map.
- **What lifts the fog.** Without scouts, an aggregate hive would stop
  pushing back the fog.

Options:
1. **Detailed for whatever is on screen.** Any apiary inside the visible map
   area runs its hives in the detailed tier, so the bees you see are real.
   - Faithful, but the CPU cost depends on where you look: zoomed out over
     30 hives could be slow.
2. **Aggregate everywhere except open interiors; cosmetic map bees.** The map
   draws decorative bees along each hive's current forage allocation (the
   right flowers, in the right numbers), but they don't affect anything.
   - Cheapest, and the map still looks alive.
3. **Hybrid.** Use detailed for on-screen apiaries when zoomed in and at ≤16×;
   otherwise use aggregate with cosmetic bees.

In every option, the aggregate model also needs a **scouting term**: each
day, an aggregate hive reveals fog at a rate set by its scout count, using the
same "nearest fog first" rule as `scout_target`.

**Decided (2026-10-30), then built as above:**
- **Map bees:** option 3, hybrid. Apiaries on screen run detailed when zoomed
  in at ≤16×, and an open interior is always detailed. Because the fast tier
  keeps its bees, the map bees elsewhere are real, not cosmetic.
- **Speeds:** add both `X64` and `X256`.
- **Fog:** fast hives clear fog at the same rate as real scouts, nearest fog
  first.
- **Calibration:** the two tiers must agree within ±10% over a season on
  income, population and stores.

---

## 4. Keepers, job queues and the player's attention

This replaces the run sheet and the current "fast-forward on inspect"
behaviour. It is the core of the new design: staff, migration, wild-colony
capture and contracts all build on it.

### Keepers
- **Keepers are entities.** Each has a location (an apiary, base, or on the
  road) and a **job queue**.
- **You start with one keeper (yourself) and one vehicle.**
- **To act at an apiary, a keeper must be there.** There are two ways:
  - **Drive there.** Time is proportional to distance, as `travel_ticks` does
    today.
  - **Use a keeper already stationed there.** They can start immediately.
- **Time passes while keepers work.** A keeper is *busy* until a job finishes,
  and the game keeps running at the chosen speed. Results arrive when the job
  completes; an inspection snapshot reflects the hive at completion time.
- **Work hours:** keepers work in daylight only. Jobs pause at dusk and resume
  the next morning. A long drive can end with an overnight stay. Shorter winter
  days mean less work gets done.

### Job queues
- **Each keeper has an ordered queue.** Example: *inspect hive 1 → inspect
  hive 2 → inspect hive 3 → feed hive 2 → drive to Midlands → inspect hive 1*.
- **Queueing never pauses the game.** While one keeper works through the
  hives in one apiary, the player switches focus to another apiary or keeper
  and keeps queueing there.
- **Implicit travel:** queueing a job at another apiary inserts the drive
  automatically. The queue shows the drive as its own step with an ETA.
- **Editing:** jobs that haven't started can be reordered, removed or have
  others inserted before them. Cancelling the running job loses the progress
  made on it; the drive, if any, still counts.
- **Conditional follow-ups (implemented):** a job can queue a follow-up that
  depends on its own result. Examples:
  - "Inspect hive 2; if it's Crowded, add a super."
  - "If it's Queenless, give it a frame of eggs."
  These make a long queue smarter, but they act only on what the keeper sees,
  and can only be set up by the player.
  In **Instruments and records → Conditional follow-ups**, queue a full
  inspection followed by syrup, pollen, a selected-material deep super, or a
  standard queen. **Condition** on a pending feeding/super/requeen/frame-swap
  job adds or removes an inspection prerequisite without changing its
  reservation. Conditions are LowStores, Crowded, Queenless or PollenShort,
  using the existing concern thresholds. A frame swap tests the source
  colony; choose the recipient as the source when exchanging for a donor
  frame. Existing frame/queen movement rules still apply; this adds no new
  queen-rearing mechanics.
  The condition is evaluated **once, against that keeper's just-completed
  full inspection**, never the enqueue-time belief, a remote sensor, or
  another keeper's later inspection. If true, the action is inserted next
  for the same keeper and stable colony target. If false, it is skipped with
  a result notice. Queued and running stages survive saves.
  Up-front payment reserves the action's cash/supplies for the whole chain;
  activation transfers the reservation without refunding or charging again.
  Skipping, cancellation or failure returns unused resources exactly once.
  Pay-later actions can fail for lack of resources when performed. Inspection
  and travel time are never returned; ETAs include the possible action.
- **Queue length:** unlimited, but every job is planned against the hive as
  it was last seen. A long queue built from stale information can waste time,
  for example feeding a hive that has already died.

### Treating attention as a resource
The goal is that a more attentive, faster player sees real gains.
- **Idle keepers waste time.** A keeper with an empty queue does nothing
  (unless standing orders apply, §9) and still draws wages.
  - The UI highlights idle keepers and how long they've been idle.
  - The operation summary tracks **keeper utilisation %** as a KPI.
- **Things that need a reaction have short windows:**
  - A hanging swarm stays 1–3 days (§12).
  - Robbing collapses a weak hive within days (§10).
  - A queenless colony can only raise a new queen while it still has young
    larvae.
  - Contract deadlines (§13).
  Reacting quickly turns these into gains; missing them costs.
- **Results are worth more the sooner you act on them.** When an inspection
  finishes, its findings appear as an actionable notification ("Hive 3:
  Crowded — add super?"). Queueing the fix from the notification is one key
  or click. The keeper is often still on site, so acting immediately saves a
  return drive.
- **Fast input paths:**
  - Keyboard shortcuts: select keeper, then target, then action.
  - Multi-select ("inspect all hives in this apiary"; "feed every hive flagged
    LowStores here").
  - Repeat-last-action.
  - GUI keyboard queueing; no terminal command-bar extension.
  These should make an expert player much faster than menu-clicking.
- **No auto-pause by default.** Optional "pause on alert" settings exist as an
  accessibility and comfort option. Using them costs nothing; they just stop
  the clock.
- **"Skip to next completion"** is available when *every* keeper is busy.
  That way a single-keeper game isn't tedious, but skipping can't hide an idle
  keeper.

### Data sketch
```rust
struct Keeper {
    name: String,
    skill: Skill,               // §9
    at: KeeperLoc,              // Apiary(usize) | Base | Driving { from, to, arrive_tick }
    queue: VecDeque<QueuedJob>,
    current: Option<(QueuedJob, u64 /* done_tick */)>,
    idle_since: Option<u64>,
    vehicle: Option<VehicleId>,  // §8
    wage_per_day: u64,           // 0 for the owner
    orders: Vec<StandingOrder>,  // §9
}
struct QueuedJob { job: Job, then: Option<Conditional> }
enum Job {
    Drive(usize), Inspect(usize, usize), Feed(..), AddBox(..), Split(..),
    Harvest(..), PlaceBait(..), CaptureSwarm(..), CutOut(..), Requeen(..),
    Move(..), InstallInstrument(..), Explore((i32, i32)),
}
```
`App::truck_at` and `work_ticks` turn into a `Vec<Keeper>`. The current
`inspect()` stops calling `advance(cost)` and enqueues a job instead.

### UI (both front-ends)
- **Map:** keeper markers at apiaries or on the road, each with a progress bar
  for its current job and a badge showing queue length. Idle keepers are
  visibly flagged.
- **Keeper panel:** each keeper's location, current job, queue (with ETAs)
  and utilisation. Jobs can be reordered or removed in place.
- **Apiary view:** "queue for [keeper]" actions on each hive, plus
  multi-select.
- **Notifications:** completed jobs, along with any one-press follow-up action.

### Harvesting and selling
- **Harvest is one keeper job.** Taking off the supers, extracting and packing
  into jars happen together. The job's duration scales with the number of
  frames, and its result is finished jars (plus any bulk or comb honey).
  - Packing uses jar packs from stock. If there aren't enough jars, the rest
    goes to bulk.
  - The harvest job replaces today's separate extract and pack steps.
- **Selling is instant** and takes no keeper time.

### Open question
- **Resolved 5 November:** driving is allowed overnight; on-site work pauses
  at dusk and resumes in daylight.

---

## 5. Instruments shop (scales and counters)

`Observation` already models what these tell you; they just need to be
purchasable. Installing an instrument is a keeper job on site.

| Instrument | Effect | Notes |
|---|---|---|
| **Hive scale** | Reports stores (weight) exactly and never goes stale. | Fitted per hive. |
| **Entrance counter** | Narrows the population band and shows forager traffic. | Per hive. A sudden drop flags queen failure or robbing. |
| **Temperature/humidity probe** | Approximate temperature, a coarse moisture-load indicator and a rough brood-area band for the fitted box. | $40 per box; see measurement limits below. |
| **Acoustic monitor** | Flags possible queenless roar or swarm piping, with an actionable inspection notice. | $200 per hive; false positives are possible, not a confirmed queen diagnosis. |
| **Apiary gateway** (new) | Without one, readings are only collected when a keeper visits. With one, every instrument at the apiary reports live. | One per apiary, plus a small daily running cost. |

- **Rough costs:** scale ≈ $150, counter ≈ $80, probe ≈ $40, acoustic ≈ $200,
  gateway ≈ $120.
- **Optional:** instruments break and report stale data until a keeper
  services them.
- **UI:** a shop entry; instrument icons on the dashboard row; estimate bands
  visibly narrow.
- **Alerts:** instrument alerts feed the same actionable notifications as
  §4, so instruments turn attention into faster reactions.

**Implemented measurement limits:** probes and acoustic monitors sample about
hourly while a keeper or gateway is present, and immediately on installation
or an on-site job's completion. Without either, the persisted readings age;
opening a panel never refreshes them. Each probe shows its own collection age.
Temperature uses the existing brood/box-air model, rounded to degrees with a
displayed ±2 °C approximation. There is **no relative-humidity simulation**:
the humidity channel is explicitly a low/high uncapped-nectar moisture proxy
(high above one-quarter of the box's cells), not a fabricated %RH reading.
Brood is quantised into broad bands that widen with age; partial box coverage
does not claim a whole-colony total. Probes move with lifted/restacked boxes;
returning an empty box to stores retires its probe, as stated in the GUI.
An install targets the planned box slot, like other queued box work.

Acoustic warnings use existing queen status and crowding signals with
deterministic daily ambiguity (roughly 5% false roar / 4% false piping).
They expire after one day without a reading, do not set confirmed queen
status and offer an **inspection**, not an automatic intervention.
No new swarm, queen-failure, humidity or hazard physics is introduced here.

---

## 6. More information upgrades

These are attention multipliers that aren't hardware.

- **Record keeping (operation upgrade):** each inspection stores a history
  per colony: population, stores, brood, temper, and whether the queen was
  seen. This unlocks:
  - dashboard trend sparklines;
  - better projections (three data points give curvature, not just a slope);
  - queen age and lineage tracking, which genetics needs (§11).
- **Quick check vs full inspection:**
  - A quick check takes 2 game-hours and records only stores and population.
  - A full inspection takes 4 game-hours and also records the brood pattern,
    queen sighting and queen cells.
  - Both go in a keeper's queue. Choosing between them is an attention and
    time trade-off.
- **Queen marking:** a marked queen is spotted much more reliably, so "queen
  seen" can be trusted.
- **Apiary notebook:** free-text or tag notes per hive, shown on the dashboard.
- **Advanced projections (implemented):** record keeping includes a one-day
  population/stores/brood outlook. Three recorded visits at least half a game
  day apart fit curvature; brood needs three full readings. The band includes
  curvature uncertainty and ordinary age drift. Extrapolation beyond two
  days from the last reading, or an excessively wide band, displays `?`.
  Forecasting reads inspection history only, never live colony/sensor truth.
- **Seasonal forecast (implemented):** $50 buys one all-region bulletin for
  next month, with leading flowers, climate normals and broad nectar/pollen
  opportunity ranges per flowering site. Rebuying in the same purchase month
  does not charge again. The saved bulletin shows purchase age and expiry;
  buying the next bulletin replaces it. This is a planning summary of the
  public flow calendar and normal climate, **not** a peek at future weather,
  depleted patches or hidden colony yield. Actual harvest may fall outside
  the ranges; the existing free flow calendar remains available.

---

## 7. Honey by flower source (varietal honey)

**Status: built.** Leatherwood commands a premium. Purity depends on where a
hive sits and when its honey is harvested.

### Decision: a per-frame blend (owner's choice; supersedes per-box)
- **Each frame keeps its own honey mix** (`interior::HoneyMix`): the units of
  honey from each flower, keyed by `pollen::Source::code` (0 = unrecorded).
  - Nectar stored on a frame is credited to the flower the forager worked
    (`Hive::store` → `fill_cell_from` → `Frame::set_at_from`, `Gain::From`).
  - Honey eaten, ripened away or cut out leaves every flower's share in
    proportion (`HoneyMix::lose`).
  - Nectar carried off the brood frames (`clear_brood_nectar`) takes its
    source frame's mix with it (`Gain::Like`).
  - Frames moved between hives (bench, splits) carry the mix with them.
  - Any write that bypasses `set_at` is caught by `rebuild_bits`, which
    reconciles the mix to the honey actually on the frame; honey nobody
    recorded (an old save, a test fixture) becomes "unrecorded" and grades as
    blend.
  - Saved with the frame (`#[serde(default)]`), so old saves load as blend.
- **Why per frame:** a frame is what the player lifts, extracts or cuts, so
  grading what is in their hand reads naturally. It still rewards putting a
  fresh super on just before a flow.
- **Approximation:** grading uses the whole frame's mix, open nectar
  included.

### Variety threshold
- A frame sells as a variety if **at least 70%** (`LANDMARK_PURITY`) of its
  honey came from that flower (`Honey::purity`, one place to make a variety
  stricter). Otherwise it is "Wildflower blend".
- Price multipliers (`Honey::price_mul`), applied to **every channel** — cut
  comb, bulk and jars:

  | Honey | Multiplier |
  |---|---|
  | Leatherwood | ×2.5 |
  | Tea-tree | ×1.8 |
  | Blue Gum, Lavender | ×1.5 |
  | Clover | ×1.2 |
  | Blend | ×1.0 |
  | Canola | ×0.9 |

- Bulk honey and packed jars are kept **per variety** in `Stores`
  (`honey_kinds`/`jar_kinds`, a `Varieties` breakdown beside the totals; the
  rest of a total is blend, so old saves load as blend).
- Packing fills the dearest variety's jars first.
- **One shared retail round** (owner's choice): customers take the dearest
  jars first, and a variety only changes the price, not demand.

### UI
- Hive panel: the selected frame's variety with its share and multiplier,
  or "no flower reaches 70%"; the tooltip lists the full breakdown
  (`honey::breakdown`).
- Harvest and comb-sale toasts name the variety.
- Shop and the apiary supplies list bulk honey and jars by variety; the
  sell and pack estimates use `App::bulk_value`/`App::packable`.

---

## 8. Flow calendar and migration

### Flow calendar — built
- A per-region chart of bloom timing and strength (`sim::calendar`), opened
  from the status panel's "📅 Flow calendar" button.
- **Free and known from the start** (owner's choice, superseding "learned or
  bought"): a real beekeeper knows the district's honey flora, so it shows
  the whole island regardless of fog.
- Built from the world's flora: for every flowering site, the plant it
  presents in each month (`TilePlants::presented`) and that plant's nectar
  ceiling (`patch_cap × nectar share × bloom`), summed per region and
  divided by the region's flowering sites so regions compare. It is the
  season's offer, not today's standing crop.
  - A test settles the live world into four months and checks every
    region's patches hold what the calendar promised (within the capacity
    jitter).
  - Derived, never saved; the GUI builds it on first open and keeps it until
    the world changes (keyed by world seed and `worldgen_count`).
- The window: a region picker (defaulting to the selected apiary's), one row
  per species that contributes, ordered by when it peaks through the
  beekeeping year, shaded on one island-wide scale, with varieties marked by
  their price multiplier; then "All nectar" and "Pollen" rows. The current
  month is highlighted.

### Winter mortality KPI — built
- `App::winter` opens as the season turns to winter (Jun–Aug), counting the
  living colonies; each deadout during it adds a loss; spring files it into
  `App::winters`. Saved (`#[serde(default)]`).
- `Winter::loss_rate` caps losses at the colonies that went in, so colonies
  made during winter can't push it past 100%.
- Shown under the economy line in the status panel and the operation
  dashboard ("this winter 1 of 20 lost · last winter 12% lost"), red above
  20%, with every year on hover.

### Migration — built
Move hives between apiaries to chase flows (e.g. Midlands clover in spring,
then west-coast leatherwood in Jan–Feb). `sim::migration`, driven from
`App::book_move` / `App::step_moves`.

**Owner's choices** (supersede the earlier sketch):
- A move is a **scheduled overnight move that needs no keeper**. Keepers
  (§4) don't exist yet; when they do, a move can become a keeper job.
- **Vehicles are included.**
- **No temporary sites**: hives move between yards the player owns.

**Moving a hive:**
1. **Book** during the day: choose hives in the selected apiary, a vehicle and
   a destination. The hives are tagged (`Hive::bound_for`) and their places at
   the destination are held (`Apiary::inbound`, counted by `is_full`/`room`),
   so nothing can fill the yard from under the move. Booked moves can be
   cancelled until they leave.
2. **Depart at dusk** (the first dark evening tick, `Clock::is_evening`): the
   hives are closed up and lifted out of the yard. Any bee still out
   (travelling or gathering) is shut out and lost. The fuel for the round trip
   is charged now. If the money has gone by then, the move is called off.
3. **On the road**, the hives are carried in the move (`Stage::OnRoad`). Their
   colonies keep living (economy step, daily roll-over, winter tally, season
   levy) but don't forage. Saved with the game.
4. **Arrive** at the next sunrise, or later if loading, driving and unloading
   run past it: `max(dawn, dusk + 2 × load per hive + km ÷ 60 km/h)`. The
   hives are set down at the new yard; what they knew of the old landscape
   (`known_flowers`, dance ads, bees' news) is forgotten, and the bees start
   inside.
5. **Reorientation:** for one day after arrival the hive forages at
   `REORIENT_FACTOR` (0.5) of the weather's forage factor.

**Vehicles** (bought in the shop, under "Vehicles"; any number may be owned,
each makes one move at a time). Numbers are placeholders for the balance pass:

| Vehicle | Capacity | Price | Running cost | Loading |
|---|---|---|---|---|
| Ute | 2 hives | $900 | $0.25/km | 10 min/hive |
| Truck | 8 hives | $2,400 | $0.60/km | 10 min/hive |
| Truck + forklift | 24 hives | $5,500 | $0.80/km | 2 min/hive |

- Road distance is the hex distance × `KM_PER_HEX` × a 1.3 road factor. A
  trip is charged both ways.

### UI
- The calendar view (above).
- "🚚 Move hives…" in the status panel. It is greyed out with the reason
  (no vehicle; no second apiary) until a move is possible. The window lists the
  selected apiary's hives as tick boxes, a vehicle and a destination (with its
  room), and shows the estimate (km, fuel, departure, opening time) or why it
  can't be booked. Below are the booked and on-the-road moves, with Cancel on
  the booked ones.
- The map draws a booked move as a dashed route and a move on the road as a
  solid one, with the vehicle travelling along it.

---

## 9. Staff

### Hiring
Hire keepers (§4) from a candidate list that refreshes over time.

**Skill** (junior, experienced or expert) affects:
- **Speed:** job durations ×1.5 for juniors, ×1.0 for experienced, ×0.8 for
  experts.
- **Accuracy:** juniors produce noisier snapshots, can misread queen status
  ("thought I saw her"), and miss some swarm cells.
- **Mistakes:** juniors have a small chance of squashing the queen or leaving
  a hive badly closed (a robbing trigger, §10).

**Wages** are paid per day out of the ledger.

**Stationing:** a keeper can be based at an apiary, so they are already on
site when commanded.

**Skill growth:** skill grows with jobs done. A promoted keeper asks for a
raise.

### Standing orders
Simple rules a keeper follows when their queue is empty.
- Each order has a priority and a cost cap. Examples:
  - feed if estimated stores fall below X;
  - add a super if the hive is Crowded;
  - inspect any hive that has gone Stale;
  - harvest supers that are ≥ 80% capped;
  - place bait hives in swarm season.
- Orders act on the keeper's **own beliefs**, not the truth, so a junior's
  misreads lead to poor decisions.
- **Deliberately weaker than the player:**
  - Orders are only checked periodically (e.g. each morning).
  - They only cover simple single-hive jobs: no splits, requeening, moves or
    captures.
  - Manual queue jobs always take precedence.
  - This keeps an attentive player ahead (§1).

### UI
- Staff roster and hire screen.
- An order editor (rule + threshold + priority).
- A per-keeper activity log.

Staff never quit. Firing them is the player's choice.

---

## 10. Hazards

In scope: **queen failure** and **robbing** now, **varroa** later.

### Queen failure
Builds on the existing queenless handling (`QUEENLESS_TICKS`).

**Ageing:** a queen's laying declines after her second year, and her chance
of failing rises each year.

**Failure modes:**
- **Sudden death.** The colony goes queenless. If young larvae are present, it
  raises emergency cells; otherwise laying workers eventually take over.
- **Drone-laying queen.** All capped brood is drone brood.
- **Supersedure.** The colony replaces her itself, with a short gap in laying.

**Signals:**
- An inspection (plus record keeping) shows brood gaps, a drone-only pattern
  or queen cells.
- An acoustic monitor catches the queenless roar.
- A counter shows forager decline weeks later.

**Fixes:**
- Requeen.
- Combine the colony with a strong one.
- Give it a frame of eggs so it can raise its own queen.

### Robbing
Robbing emerges from conditions rather than being a dice roll.

**Triggers:**
- A dearth (no nearby flow).
- A weak or queenless colony close to strong ones, including wild colonies
  (§12).
- Exposed honey: sloppy extraction, spilled syrup, or a hive left badly closed.

**Effects:**
- The robbing foragers transfer honey from the weak hive to their own.
- The defenders lose bees fighting.
- A weak colony can collapse within days.
- A counter shows a traffic spike; a scale shows a rapid weight drop.

**Mitigations:**
- An entrance reducer (cheap, per hive).
- Robbing screens.
- Feeding at dusk or inside the hive.
- Careful placement of nucs.

### Varroa (deferred; only via cheap mainland queens)
Tasmania has no varroa, so it isn't an ambient threat.

**Later hook:** a mainland supplier sells queens at a fraction of the local
price.
- Each purchase carries a small, clearly stated chance of introducing varroa.

**If varroa gets in:**
- Mites breed in capped brood.
- They spread by drifting, robbing and swarms to nearby apiaries and wild
  colonies.
- Untreated colonies die within 1–2 years. This would be devastating.
- Detection needs sugar-shake or alcohol-wash monitoring, which is a keeper
  job.
- Treatment costs money and keeper time, and some treatments can't be used
  while honey supers are on.

**Intent:** a clear risk/reward choice, not a random punishment.

---

## 11. Genetics

### Phase 1 — bought graded queens
Suppliers sell queen grades, e.g. Standard ($120) and Select ($250).

Grades differ in the mean and spread of three hidden traits:
- **Temper:** gentle colonies make jobs faster; hot ones slow every job. This
  ties directly into keeper time (§4).
- **Productivity:** laying rate and/or forager efficiency.
- **Hardiness:** winter survival and food efficiency, plus disease resistance
  if varroa is ever added.

Traits are revealed gradually through record keeping (§6).

**Status: built** (`src/sim/queen.rs`). What exists:
- Every `Hive` has a `Queen { id, line, generation, born, source, traits }`.
  Traits run `-1..=1`, with 0 an ordinary queen. Saves from before this load
  with an average Stock queen.
- **Grades:** Standard ($120, `QUEEN_COST`) has trait mean 0 and sd 0.35.
  Select ($250, `SELECT_QUEEN_COST`) has mean 0.35 and sd 0.15. A bought
  nucleus comes with a Standard queen. The starting colony has an average
  Stock queen, which is what the calibration suite measures against.
- **Productivity** scales the laying rate by ±15% (`PRODUCTIVITY_LAY`).
- **Hardiness** scales winter-bee lifespan by ±15% (`HARDINESS_WINTER_LIFE`).
  Food efficiency is not wired yet: winter honey goes on cluster heat, which
  the queen does not touch.
- **Temper** modifies keeper duration on colony jobs by up to ±15%; gentler
  queens shorten work, in addition to the keeper's skill modifier.
- **Lineage:** a split rears a daughter of the parent's queen, who starts
  laying when the queenless spell ends. After a swarm, the colony that stays
  gets a daughter of the queen that left. A daughter keeps the line, lands
  half-way between her mother and the local drone pool (phase 2 below), and
  has sd 0.15 of her own chance. So a Select line drifts back
  unless it is bought in again.
- **GUI only:** a "Requeen: Standard / Select" pair in the hive panel, which
  replaces a queenright hive's queen, and a grade choice in the split window.
  The panel shows source, line, generation and age. Raw traits stay hidden;
  three recorded full observations of the same queen reveal broad grades.
  The terminal UI still buys a Standard queen on a
  split.
- Not done: mainland queens (§10).

Later, the mainland supplier (§10) offers cheaper queens with higher trait
variance and the varroa risk.

### Phase 2 — breeding your own
**Built, 20 November 2026** (`src/app/breeding.rs`, `src/gui/breeding.rs`).
- **Unlock:** record keeping plus the $500 queen-rearing upgrade.
- **Rearing:** select a breeder hive with a laying queen and eggs/larvae.
  A $80 keeper job takes four working hours before skill/temper modifiers.
  It starts four virgins: ten game-days rearing, then four to mating age.
  The keeper is free during development. One active batch per breeder,
  including after moving the breeder to another yard.
- **Mating:** wait for dry daylight at least 12 C in spring/summer. Daughters
  inherit independently from the captured mother and the grafting yard's
  current local drone pool, including wild colonies. Mother replacement before
  grafting fails the job; replacement afterwards does not change the batch.
- **Risk:** each virgin has a 10% mating-flight loss chance, disclosed before
  queueing. `MATING_LOSS_PERCENT` is the single balance switch: **set it to 0
  for every queen to return**, including batches already underway. Losses do
  not refund the batch fee; results appear in Job results.
- **Use/surplus:** mated queens stay at their nursery yard. Queue a two-hour
  introduction to the selected hive, or a one-hour sale for $60. Up-front jobs
  reserve the actual queen; cancellation or a failed target returns her.
  Pay-later jobs may lose their chosen queen to an earlier job and then fail.
- **Persistence/simplifications:** upgrades, batches, seeds, lineage, inventory
  and reserved queens survive saves. Nursery support is included in the fee:
  moving/losing the breeder after grafting does not destroy the nursery.
  Waiting virgins and stored mated queens do not expire. Queens cannot yet be
  shipped between yards as inventory; they can move inside requeened hives.

**30 November decision/accounting clarity (P4):** the breeding panel separates
replacement supply, line development and surplus sales. All-sold returns of
0–4 contribute -$80/-$20/$40/$100/$160 before setup and wages. Expected 3.6
returns, $216 revenue and $136 contribution are long-run assumptions, not a
guarantee: roughly four all-sold batches recover the unlock, or six when
attributing the full $300 shared records cost. Retained queens are not revenue;
avoided purchases are conditional and untested daughters are not Select-grade
equivalents. Comparisons reuse the records panel's three-observation rule.
Dates use the compressed four-day-month calendar, with an explicit assumed
graft time before execution and the actual graft time afterwards. Queue,
travel, daylight and weather can delay results; autumn/winter eligibility
rolls to spring. Mating outcomes say completed with losses, while preserving
the legacy warning flag and pause-on-loss policy.

**Read-only integration contract:** `Breeding::accounting()` exposes recorded
shared-records/rearing setup payments separately, bounded `BatchOutcome` rows
(stable ID, graft/completion ticks, optional breeder/line/cost, intended and
returned queens with final uses), and `QueenUseRecord` events (tick, yard,
queen, optional batch ID, actual sale revenue or introduction target work ID).
Recognize batch costs at successful grafting, not refundable reservation.
Setup is not included in each batch's contribution. Use events are the income
source; outcome uses are duplicate detail, not another revenue stream.
`App::reared_queen_status` distinguishes currently available and reserved stock.
New fields default to absent/empty in old saves; old costs and origins remain
unknown/unattributed. Both histories retain 128 rows and expose dropped counts;
long-running batches re-enter the bounded history on completion with their
original ID. This is not a complete lifetime or seasonal ledger: downstream
accounts must deduplicate IDs and disclose missing/evicted history rather than
invent earlier income. No prices, biology, demand or scheduling were changed.

**Seasonal accounts (P6):** `GuiApp::accounts_ui` provides a separate scrollable
management report (navigation wiring is separate from contracts), retaining
the latest 12 season aggregates, with actual coverage ticks and opening/closing
wallet, held cash, arrears and custody inventory. Older saves begin a visibly
partial period at load; no historical receipts are inferred from stock, queen
outcomes or the rolling daily snapshots. Unexpected wallet changes are shown
as unclassified adjustments, excluded from income and contribution.

Transactions categorize honey/jar/queen sales, contracts, feed, glass,
livestock, equipment, sites, transport/wild work, outlooks, setup, grafts,
wages, recurring fees and old-debt repayment. Reservations are cash held:
cancellation releases them, and refund-before-execution is not revenue or
a duplicate purchase. Native wild jobs recognize the reserved cost on
completion. Wage cost includes unpaid wages; immediate cash paid is separate.
Later repayment of mixed-category arrears settles existing costs rather than
charging them again. Operating contribution means receipts minus recognized
operating charges and supplies purchased, excluding site/equipment/setup
purchases; it is **not profit**, with no stock valuation or depreciation.

Breeding transaction hooks read the P4 accounting contract at actual setup,
graft and sale execution, never resumming duplicate `QueenReturn.usage`.
Reared/introduced/sold counts are separate from retained or reserved queens,
which have no revenue value in these accounts. Harvest output counts comb
sales and extraction (including protected frames); packing and storage moves
are transfers, not production. The report shows known external custody:
protected frames, reserved/bulk honey and packed jars. It does not reveal
unobserved live colony stores or brood; dated estimates remain in Records.
Internal custody snapshots also cover colonies in migration/keeper delivery.
Existing winter summaries remain
the source of colony-loss reporting; no new event ledger is invented.

**Drone pool — built** (`src/sim/drones.rs`). Every daughter (split, swarm,
failed cut-out, wild swarm) takes half her traits from her mother and half
from the pool where she mates:
- The pool is the weighted mean of every colony within `MATING_RANGE` 46
  hexes (~8 km), yours (by apiary) and wild alike, plus a `BACKGROUND` of 2
  colonies' worth of unseen ferals. A colony weighs adults / 2500.
- `FERAL` stock (wild queens, the background) is hardier but hotter:
  hardiness +0.3, temper −0.3, sd 0.2. Wild queens' traits now act on their
  laying and winter losses too.
- Pools are refreshed at each day rollover and saved, so a reload is exact.
- The hive panel shows "Local drones: X% yours · Y% wild · Z% unknown".
- **Drone congregation areas** (cosmetic): at most one per 24×24-hex block,
  on land. Each colony's flying drones (spring/summer only, weight × laying
  drive × crowding²) split among the DCAs within 24 hexes. The map draws
  swirling dots over explored DCAs on afternoons (11:00–18:00). Measured: a
  wild colony's drone output rises from 0.2 to 0.6–0.8 colonies' worth over
  the 2–4 days before it swarms, so a thickening swirl foreshadows a swarm.
- The unlock, rearing jobs, mating-flight losses and surplus sales are now
  implemented above. These numbers still need player-led balance assessment.

### Data
- `Queen { age, traits: [f32; 3], lineage: Option<QueenId>, marked: bool }`
  lives on `Hive`.
- After a split or a swarm, the daughter colony inherits a queen from the same
  line.

---

## 12. Wild colonies (swarms on the map)

### Built
`sim::wild` holds the model and the job types. `App::step_wild` and the rest
of `app/wild_jobs.rs` drive it: discovery, booking, and the jobs' outcomes.
The GUI has a "🐝 Wild colonies…" window and map markers. Saves carry it
(`#[serde(default)]`; older saves are seeded fresh). Here is how the build
differs from the design below. The owner chose every option on 20 Oct 2026:

- **Jobs have no keeper.** They are timed trips from the selected apiary,
  run one after another, in daylight only. Each costs fuel at 0.3 $/km plus
  a fee: a bait box is $60 and a cut-out is $120. The time is the round-trip
  drive plus hours on site: catch, bait and collect take 1 h, explore 4 h and
  a cut-out 6 h. A catch or cut-out takes a spare box, lid and floor, and
  holds a yard slot (`inbound`). The kit and the money come back if the job
  is cancelled before it starts, or if the swarm has gone.
- **The model is count-based, not the §3 forager model.** Each colony has
  summer and winter adults, three days of brood, stores, pollen, a cavity and
  a queen. Every 100 ticks it drains up to 3 nectar per forager per day
  (35% of the adults forage), scaled by its region's weather (daylight ×
  warmth × sky). It drains from the flower patches within 16 hexes,
  proportionally, never taking more than half of what is there in one pass.
  Once a day it lays (using the player hive's drive and egg cap), emerges,
  dies, eats and maybe swarms. A colony swarms when adults plus brood reach
  0.9 × cavity in spring or summer, with twice the swarm food floor in
  stores. Half its bees leave with the old queen and a daughter takes over.
  It dies below 20 bees. Cavities hold 2,500–5,000 bees. Over a measured
  year a colony fell to about 520 bees in winter and peaked at about 3,800.
- **Sparse.** A new game has 3 colonies per region and 3 within 90 hexes of
  home, none closer than 45, with at most 12 per region. The cost is about
  0.19 s of release time per game year with 27 colonies, against ~4.8 s for
  the whole game. That uses `World::flora_near`, which binary-searches each
  row of the sorted site list. The disc-scan version cost twice as much.
- **Your own swarms hang on the map too.** `Hive::swarm_out` hands the
  swarm over, and it hangs 1–2 hexes from the yard. It is always seen and
  raises an Alert banner ("… swarmed").
- **Swarms** hang for 1–3 days. Then a bait hive within 15 hexes takes one
  60% of the time; otherwise the swarm settles in a hollow (forest, town or
  hill) within 20 hexes, if the region has room.
- **Bait hives** can be set on any explored dry tile. One left full for 6
  days goes wild.
- **A cut-out** keeps the queen 70% of the time; otherwise the colony comes
  home queenless with a daughter cell. It brings its comb (2–6 frames of
  brood and stores), half its stores as Blend honey, and a 2-day setback.
- **Discovery** happens in three ways, checked every 100 ticks. Anything
  within 4 hexes of one of your yards is seen. So is anything within 2 hexes
  of a flower patch your foragers worked in the last day. An Explore job
  clears the fog within 6 hexes of its target and looks there. A dead colony
  or a swarm that has moved on stays on the map as a ghost, marked as last
  seen, until you look at that tile again.
- Map markers carry "today" / "Nd ago" under them when zoomed in (grey once
  3+ days old). Wild colonies feed the drone pool and DCAs (§11 phase 2).
- **Swarm incident notebook:** the Wild colonies window retains the newest
  60 discoveries, like the bounded colony log. Repeat sightings update the
  same stable swarm ID without reordering or resurrecting evicted entries.
  Records survive live-object cleanup and saves. Old saves import surviving
  sightings once, explicitly marked partial with unknown discovery time;
  vanished incidents and unknown sources are never reconstructed. Owned
  sources retain a historical label and stable colony identity across moves.
  Available means *last seen* available; queued state comes from the existing
  work queues, and capture/observed absence alone resolve an incident.
  Departure stamps mean when absence was observed, not hidden departure time.
  The 1–3-day hanging window is an estimate of total duration, never an expiry
  or a guarantee of remaining time. The notebook's Catch button uses only
  observed availability; readiness, payment and recovery checks run through
  the existing action when requested, never while reading the notebook.
  Queued recovery is disabled here. Capture is recorded once, including during the
  return trip. A swarm that leaves for an unknown fate is “departed”, not
  assumed dead or linked to an unseen bait hive.
- **Deferred:** robbing (§10), by the owner's choice. The tunables
  above are first guesses, so they belong in the balance pass.

### Lifecycle
1. **Swarm issued.** Any colony's swarm (yours or a wild colony's) forms a
   **swarm cluster** on the map near its parent. It hangs there for 1–3 days.
2. **Swarm moves in.** If not caught, it moves into a bait hive within range
   (if available), or a random suitable cavity within a few tiles.
3. **Wild colony.** Once established, it:
   - forages and competes for forage;
   - grows and stores honey;
   - can die over winter;
   - throws swarms of its own;
   - joins the local drone pool (§11);
   - can rob or be robbed (§10).

### Light simulation
Wild colonies are never inspected and their comb is never seen.
- **State:** a handful of numbers: population, stores, a brood estimate, the
  queen's age and traits, and cavity size.
- **Foraging:** uses an aggregate forager model, so it depletes the same
  forage tiles as your hives. This is the count-based sketch in §3, which is
  not yet built; player hives' fast tier keeps real bees.
- **Update rate:** once a day, not every tick.
- **Population cap:** a per-region cavity limit stops the map filling up.
- **New games:** a few wild colonies already exist.

### Capture (all three methods)

| Method | Cost | Window | Notes |
|---|---|---|---|
| **Catch a hanging swarm** | Cheap: a box plus keeper time. | 1–3 days | You have to notice it and get a keeper there in time. A prime reward for attentive play. |
| **Bait hive / swarm trap** | A box plus a placement job. | Passive | Each bait hive has a chance per swarm in range. Needs periodic checks. |
| **Cut-out** | Expensive: equipment, plus a day or more of keeper time, with risk to the queen. | Any time | Salvages comb, brood and honey. The colony is stressed for weeks afterwards. |

A captured swarm becomes a normal hive with its queen's traits, but no comb.

### Discovery
A wild colony (or hanging swarm) appears on the map only when **both**:
- its tile has been cleared from the fog of war (`Tile::explored`); and
- the colony has been **seen**.

A colony counts as seen when:
- one of your scout bees passes within a short range of it (aggregate hives,
  §3, roll for this as part of their scouting term); or
- a keeper is working at an apiary within a few tiles of it; or
- a keeper **explores** the area (below).

**Explore job:** a keeper job aimed at a map tile or area.
- The keeper drives there, then searches on foot for a set time.
- The search clears fog within a radius and reveals any wild colonies and
  hanging swarms in it.
- It costs keeper time like any other job, so it competes with hive work. It
  is also the way to scout a new apiary site before buying it.

**Once seen:**
- A wild colony stays on the map, but what you know about it goes stale like
  any other estimate. It may have died or swarmed since.
- Seeing it again refreshes the marker.
- Your own colonies' swarms are seen automatically if a keeper is at that
  apiary while the swarm hangs. Otherwise, you only learn that the hive
  swarmed at its next inspection or from an instrument (§5).

### UI
- **Map markers:** hanging swarms, discovered wild colonies and bait hives.
  Each marker shows how long ago it was seen.
- **Actions:** explore and capture are in the keeper command and queue menus.
  On the map, clicking a known swarm, colony or bait hive (or right-clicking
  any tile) opens a menu of that tile's trips. Unavailable trips are greyed out
  with the reason. Hovering the tile lists what is known there.
- **Forage scene:** a swarm the player has seen hangs in its tile's scene as
  a beard of bees on a bough, sized by the swarm. A seen wild colony is a
  hollow in an old gum at the edge of the frame, with bees at the hole while
  they fly (an empty hollow once it has died). A bait hive is a box on a post,
  with bees at its slot once a swarm has moved in. Over or beside a
  congregation area, a cloud of drones loops high overhead while they fly. The
  title strip names each one. Bees are only drawn where the player has seen them
  and they still are: a swarm that has flown, or one that moved into a bait
  hive unseen, is not drawn (the map keeps its last sighting).
- **Wild foragers on the map:** cosmetic, near-black bees fly out from each
  seen, living wild colony to what is in bloom within 4 hexes (or just nearby)
  and home again. There are more of them for bigger colonies in better flying
  weather, up to 12 a colony. The sim still forages for them in bulk.
- **Map bees by zoom:** far out, a bee is a dot. At mid zoom (hex 9–24 px) it
  is a pointed dart facing where it flies, with a fading trail in flight. Close
  in (hex ≥ 24 px) it is a sprite from the bee sheet, wings beating in flight.
  Wild bees are dark in every style. Sprites are capped below the full vector
  bee's size, so close-in zoom costs ~0.5 ms per 5,000 bees, down from ~14 ms
  for the old large circles.
- **Congregation areas:** hovering one explains what it is and how busy it is.
- **Alerts:** a newly seen hanging swarm is a time-limited, actionable
  notification.

---

## 13. Contracts and milestones

These give direction without a prestige reset.

### Contracts
Contracts arrive over time and expire. Examples:
- Deliver 200 kg of leatherwood by the end of March.
- Pollination: place 10 strong hives at an orchard during apple blossom.
- Supply 5 mated queens by November.

Each has a reward and a reputation gain. Failing one costs reputation.

### Reputation
Reputation gates better contracts, better staff candidates and premium retail
pricing.

### Milestones
One-time goals that unlock shop items and regions. Examples:
- first 1,000 jars;
- 10 colonies through one winter with no losses;
- first varietal honey sold;
- 50 hives under management.

### Unlockable regions
Distant country (e.g. remote leatherwood forest) is unlocked through
milestones or permits.

### UI
- A contracts board, a milestone list and a reputation meter.

---

## 14. Suggested build order

1. **LOD + 64×/256× speeds** (§3, built and timed: fast tier ~2.5×).
2. **Keepers, job queues and attention** (§4, core built).
3. **Instruments shop** (§5, scales/counters/gateways built) and **record
   keeping** (§6, including the bounded projections and seasonal outlook).
4. **Queen failure + robbing** (§10).
5. **Wild colonies** (§12, built; new GUI trips now use keeper queues).
6. **Staff + standing orders** (§9, core built; hazard-related mistakes remain).
7. **Genetics phase 1** (§11, built), then **varietal honey** (§7, built),
   then the **flow calendar + migration** (§8, built).
8. **Contracts / milestones** (§13, core built).
9. **Genetics phase 2** (built), then **varroa via mainland queens** (deferred).

### Smaller deferred items
- ~~Taper seasonal laying (`egg_rate` per season)~~: done. The queen's rate is
  `MAX_EGGS_DAY × day-length drive × pollen × nurses × food`
  (`hive/economy.rs`). `egg_rate` is kept only so old saves load.
- ~~Fix the flora settle cost at new-game start (§3)~~: done. See §3.
- Multi-season player testing of the measured business baseline (§16).

---

## 15. Decisions so far

| Topic | Decision |
|---|---|
| Action budget | None. Actions take time, and the player triggers or queues each one. |
| Player attention | A resource. Faster, more attentive play yields more; idle keepers and missed windows cost. |
| Job queues | Per keeper, editable. Queue at one apiary, then switch focus and keep queueing elsewhere. Travel is inserted automatically. |
| Time while working | Keepers are busy and the game keeps running. No auto-pause by default. |
| Being on site | A keeper must drive there or already be stationed there. |
| Staff autonomy | Simple standing orders, based on each keeper's own beliefs and weaker than manual play. |
| Simulation speed & LOD behaviour | Add 64× and 256×. Hybrid tiers: detailed for on-screen apiaries when zoomed in at ≤16×, otherwise a fast tier. Built as coarse steps of the real bees, so map bees and fog need no stand-ins. Tiers agree within ±10% over a season (§3). |
| Staff quitting | Never; only the player can let staff go. |
| Harvest & selling | Harvest is one keeper job: remove supers, extract, pack jars. Selling is instant. |
| Staff skill | Varies; affects speed, accuracy and mistakes. |
| Varietal tracking | Blend per frame (changed from per box). A frame is a variety only if at least 70% comes from that flower. Leatherwood ×2.5, Tea-tree ×1.8, Blue Gum/Lavender ×1.5, Clover ×1.2, Blend ×1.0, Canola ×0.9 on comb, bulk and jars alike. Stores keep bulk and jars per variety; one shared retail round, dearest jars first (§7). |
| Flow calendar | Free and known from the start, for the whole island: a real beekeeper knows the district's flora (§8). |
| Migration | A scheduled overnight move with no keeper: book by day, leave at dusk (losing foragers still out), open at dawn, forage at half rate for a day. Vehicles (ute, truck, truck + forklift) are bought; no temporary sites (§8). |
| Winter mortality | KPI: % of the colonies alive as winter (Jun–Aug) begins that die out before spring, filed per year (§8). |
| Hazards | Queen failure and robbing now. Varroa later, only through cheap mainland queens. |
| Genetics | Buy graded queens first, breed your own later. |
| Prestige | No prestige reset. |
| Offline progress | No. |
| Front-ends | GUI-only development, including fast keyboard queueing. Keep the terminal compiling and its existing behaviour/tests intact; no parity work. |
| Wild colonies (built) | Light simulation that competes for forage. Your own swarms become wild too. Capture by catching swarms, bait hives or cut-outs. Shown only once their tile is explored and they've been seen, by scouts, nearby keepers or an Explore job. |

---

## 16. Measured business balance — 10 November 2026

Reproduce the deterministic report with:

```sh
cargo test --locked --features gui --lib balance_scenario_report -- --ignored --nocapture
```

These are **cash and scheduling scenarios, not simulated harvest forecasts**.
The report uses procedural 64×64 maps, seeds 1/7/42/100 for purchases,
seed 42 for scheduling, neutral temper, September sunrise, fixed base prices,
and deliberately supplied inventory for the retail-capacity case. A game-day
is 2,000 ticks; four days are a month and 48 a year (about 7.61 real days per
game-day). Quoted work hours and food-days are **game** units, not real hours.
Money is deliberately game money, not a claim about Australian farm prices.

### Purchased colonies: close the source of the free crop

Previously `buy_apiary` charged $250 then called the *new-game* starter
constructor: 5,000 real bees, a pine hive, brood, pollen and sellable honey.
Cutting frames charged no time or sale fee, so immediate sale was repeatable.
On the seed-42 purchase path its comb returned **$341/$455/$569** at the
bounded market's low/base/high prices: **+$91/+$205/+$319 net** after buying
the yard. Across all four seeds the base-price gain was +$196–$211.
Seasonal site/hive fees ($30/$6) do not prevent an immediate repeat.
Standalone nuclei also supplied saleable initial stores, so fixing only the
yard price would leave another subsidised-crop purchase path.

Now a stocked yard costs **$582 = $250 site establishment + $260 nucleus +
$72 pine kit**, and supplies exactly that standard nucleus (2,500 real bees),
not a larger free starter. A nucleus in an existing yard costs $332/$422/$530
with a new pine/cedar/poly kit; already-owned components are consumed instead.
There is no extractor, spare kit or other saleable inventory hidden in the
yard bundle. The GUI shows the breakdown and nursery-feed description.

Purchased nuclei arrive on **nursery syrup and pollen**. Their previous
carbohydrate payload is preserved unit-for-unit in the same drawn cells;
brood, pollen, workers, queen and equipment are not removed. Syrup uses the
existing food pathway: bees eat it, but it does not ripen into honey or enter
comb, extraction, jar or contract sales. The reported new yards retain
3.4–3.5 kg of feed. Immediate liquidation returns **$0; net −$582** per yard,
or −$260 plus any purchased kit for a nucleus. No price, variety multiplier
or comb-grid scale can turn zero crop into a profit. This is provisioning,
not a ban on selling particular hives/frames, and genuine later honey sells
at the unchanged comb/bulk rates.

The new-game starter, wild colonies, existing saved stores and old harvested
honey are untouched. Regressions cover repeated purchases, both frontend
gates, market extrema, all three material tiers, every honey variety's later
crop, newly delivered nectar ripening and harvesting without selling feed,
refusal without charge, syrup consumption/non-ripening, save/load and
exactly-once unused-instrument refunds. The shared purchase changes are the
necessary **terminal exception**; GUI scheduling and retail tuning below do
not change terminal inspection timing or retail payouts.

### Time, wages and standing orders

Quick/full GUI inspections are **2/4 hours**, formerly 8/12. Conditional
inspection stages also take four hours, followed by the normal action if
triggered; existing in-progress jobs retain their saved remaining time.
Feed, super and instrument jobs remain about one hour; packing/requeening
two, splits eight, and harvesting half an hour per frame before modifiers.

Eight full inspections at one yard, with day/night pauses:

| Keeper | Wage/day (unchanged) | Before elapsed days | After elapsed days |
|---|---:|---:|---:|
| Junior | $10 | 10.399 | 3.470 |
| Experienced / owner | $20 / $0 | 7.220 | 2.328 |
| Expert | $35 | 6.004 | 2.063 |

An experienced keeper can now manually revisit eight colonies inside the
default three-day inspection interval; a junior is cheaper but cannot.
Expert speed is only 25% above experienced, at 75% higher wages: accuracy and
tight response windows, not cheap routine labour, are the reason to hire one.
The 20/60-job promotions and 0/5/20 reputation hiring gates remain.

Travel remains nine ticks per hex: 10/100/500 hexes take 1.08/10.8/54 game
hours one way. Night driving, daylight-only on-site work and separate
overnight hive migration are unchanged. Routing/stationing still matter
more than shaving the final hour off an expert's visit.

New feeding orders default to **12 food-days**, matching LowStores, rather
than waiting for three; inspection orders still default to three elapsed
days. Existing saved/custom thresholds are preserved. Crowding's existing
300-cell concern and the 80%-capped super harvest rule remain. Orders still
choose only one job each morning from their keeper's own beliefs: eight
colonies are not automatically inspected every three days. Repeated feeds
based on old readings can be costly; manual refresh and inspection priorities
remain valuable. This is not a claim of optimal autonomous husbandry.

### Sales, contracts and progression

At base prices 200 g pays $24 as cut comb, $10 as bulk, and formerly $20 in
a jar **before** its $1.50 glass cost. Retail was not the premium route its
description promised. GUI retail now applies a 1.4 factor: **$28 gross /
$26.50 after glass**, plus the existing reputation bonus (0.2% per point,
capped at +20%). The displayed GUI quotes include both factors; market drift
and variety multipliers still apply. The $200 extractor's nominal incremental
cash payback versus cut comb is 80 blend jars / 16 kg at zero reputation,
before valuing preserved wax or staff time. Market movements can reverse that
comparison; instant comb remains a useful outlet, not a nerfed one.

Continuous supplied retail, starting with no round, sells **361 jars / 72.2 kg**
in 48 days and ends at 15.48 jars/day. Base GUI gross is $10,108, glass $541.50;
fixed reputation 100 grosses $12,130 after per-day rounding. The old zero-rep
gross was $7,220. This is an upper supply scenario, not typical first-year
yield: reputation is fixed, prices do not drift and stock never runs out.
Retail belongs to the whole operation, so adding yards does not multiply it.

Contract terms were **retained** after comparison:
- Blend orders at reputation 0/5/20/100 ask for 5/10/25/35 kg and pay
  $313/$625/$1,563/$2,188 at the quoted base bulk price, with eight-day
  deadlines and new offers every four days. The 25% premium compensates for
  committing stock/variety without defeating slower retail. Quotes lock at
  offer time; the market's ±25% range can subsequently make bulk preferable.
- Pollination pays $300 and +3 reputation for two queenright colonies of
  at least 8,000 bees, within four hexes of blooming apples, for 12 daylight
  hours inside a four-day deadline. Bought nuclei cannot instantly qualify.
  Reward is $150 per qualifying hive; site fees alone do not consume it,
  but vehicle capital, travel, displaced forage and the short bloom matter.
- Honey awards +2 reputation (+5 leatherwood); missed accepted deadlines
  deduct that amount once. Five-point milestones are one-time. First crop
  unlocks experienced candidates; first varietal sales unlock leatherwood
  **contracts**, never placement permits. At reputation 20 retail earns only
  +4%, so contracts/milestones do not immediately trivialise income.

### Growth and optional information costs

Greenfield capital includes housed nuclei, one additional pine box per hive,
and an extractor per yard. Annual overhead includes four site/levy bills and
48 days of the listed experienced staff, but not feed, glass, vehicles or
replacement losses. The free starting operation is not charged again.

| Yards / hives / staff | Expansion capital | Annual overhead | All instruments + records | Optional annual upkeep |
|---|---:|---:|---:|---:|
| 1 / 1 / owner | $822 | $144 | $930 | $648 |
| 1 / 8 / 1 | $3,426 | $1,272 | $4,500 | $648 |
| 2 / 16 / 2 | $6,852 | $2,544 | $8,700 | $696 |

At base prices the eight-hive capital plus first-year overhead ($4,698)
needs 94 kg sold as bulk, or about 178 retail jars (35.6 kg), before the omitted
expenses. Adding every information upgrade and twelve forecasts raises this
to $9,846: roughly 372 jars, already beyond the ideal first-year retail round.
Expansion needs real crop, sustained customers, bulk/contracts or more time;
buying every instrument at once is not a self-financing opening.

Information prices are retained: $150 scale, $80 counter, $40 per-box probe,
$200 acoustic, $120 gateway and $300 operation-wide records. The table equips
both boxes with probes. Only the gateway charges recurring upkeep, $1/day;
the $50 monthly outlook covers **all regions**, not each yard ($600/year if
always bought). That is substantial for a single hive; the free calendar
remains an alternative. An outlook costs about two base-price jars, a probe
about 1.5, and an acoustic monitor about 7.5 after glass—but these are cash
equivalents, **not evidence that the information produces that much honey**.

No evidence justified making instruments omniscient or arbitrarily cheaper.
Three-reading projections still stop at two days; aged/partial probes retain
wide brood bands. Acoustic daily ambiguity remains ~5%/~4%: the report's
eight uncrowded, queenright colonies generated **29 warning colony-days/year**.
Inspecting every one would consume about 116 base work-hours plus travel.
This burden merits human alert-fatigue testing; the device remains optional
and its warnings are not automatic queen diagnoses or treatments.

### Limits

This pass verifies accounting, food conservation, scheduling and bounded
information, not multi-season playability or real-world profitability.
Unmeasured: human route/queue choices, crop and pollen shortfalls, intermittent
retail supply, contract opportunity frequency on varied landscapes, promotion
pacing and the value of forecast-driven decisions. Native/wasm build and
production lint checks accompany focused regressions; browser-engine/touch/
visual limitations remain in `BROWSER.md`. No hazards, breeding or varroa
were added and no player's save was rewritten.

Recovery validation passed: 49 selected balance/keeper/purchase regressions,
24 affected GUI/observation tests, five default-feature terminal/retail tests,
and the separately invoked deterministic report above. Native GUI/TUI builds,
the release Trunk build, native/wasm production Clippy (`-D warnings`),
formatting and diff checks passed. Default-feature tests retain two pre-existing
test-only dead-code warnings. No new browser runtime or human playtest is
claimed for this balance pass.
