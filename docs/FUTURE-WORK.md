# Remaining work

`docs/ROADMAP.md` says where the game is going. This file lists what is **still
to be done** and the decisions that constrain how it is done, so the work can be
picked up on another machine without re-deriving any of it.

Finished work is not recorded here — `git log` has it, and the reasoning is in
the commit messages and the comments beside the code. What is here is what is
left, and what a newcomer would otherwise get wrong.

A rule that governs this file as much as the code: **nobody working on this
project can see the screen.** "It looks better" is never evidence. Where a number
appears below it was measured, and where something is a guess it says so.

Current as of **20 November 2026**.

### Ordinary-budget playtest follow-up

[PLAYTEST-FOLLOW-UP.md](PLAYTEST-FOLLOW-UP.md) contains seven scoped,
implemented plans: control/readout contrast, completion-skip stopping
behavior, harvest output/contract clarity, monitoring feedback, desktop
navigation, the exposed itinerary ID suffix, and duplicate queen identities
from simultaneous splits. Each includes implementation boundaries and
acceptance criteria and verification limits. Both bugs are fixed; old saved
queens are not rewritten. Remaining work is human evaluation of readability,
enjoyment and remote-yard instrument value, plus physical-device/scaling and
long-session browser coverage. No price or simulation rebalance is justified
by the short playtest alone.

### Year-plus-season follow-up and downloadable builds

[YEAR-PLAYTEST-FOLLOW-UP.md](YEAR-PLAYTEST-FOLLOW-UP.md) records six completed
improvements following a normal-budget 60-day coastal browser campaign:
consistent bee counts, completion skipping with idle colleagues, separate
laying/storage advice, grouped alerts and visible blocked orders, pinned
calendar months and viewport-resize recovery. The campaign crossed the new
year with two surviving colonies and no reproduced annual-rollover defect;
it does not settle regional balance, winter difficulty or forecast value.
Remaining work is broader regional/human gameplay and physical-device review,
not another implementation pass on those six findings.

The cross-platform workflow and [download instructions](DOWNLOADS.md) are
ready. Linux GUI and portable web release builds were verified locally;
macOS Intel/Apple Silicon and Windows need their first GitHub runner builds
and platform runtime checks after pushing. Signing/notarization, installers,
automatic Releases and website deployment are not configured.

### Bounded finishing pass — 20 November

Queen breeding is implemented; mechanics and the zero-mating-loss switch are
in `ROADMAP.md` §11. Its initial prices, delays and lack of inventory expiry
still need human judgement.

`cargo test --release --locked --no-default-features --lib
multi_season_finishing_report -- --ignored --nocapture` runs two years through
the actual world/economy/keeper/breeding loops, not just accounting formulas.
These are seeded **64x64 procedural fixtures**, starting with $10,000,
established colonies, 1,000 jars, 12 spare boxes and an extractor; records,
breeding and sensors are then purchased. They do not measure a normal
new-game purchase budget or representative Tasmania routes.

| Two-year result | Seed 42: one colony, player | Seed 7: four colonies, player + hired junior |
|---|---:|---:|
| Surviving colonies | 1/1 | 4/4 |
| Ending wallet | $13,649 | $4,093 |
| Jars sold | 224 | 0 |
| Completed keeper jobs | 68 | 223 |
| Queens queued for sale | 10 | 12 |
| Queenright acoustic warnings / sampled colony-days | 7/96 | 14/378 |
| One-day food projections containing observed food | 16/22 | 139/143 |
| Single-box brood bands containing observed brood | 8/8 | 291/292 |

The junior reached Experienced by year one and Expert by year two.
Fifty contract offers appeared in each run, but fulfilling contracts and
route quality were not assessed. Four colonies surviving without a sale is
not evidence of a profitable yard. Sparse forecasts and different warning
rates are reasons for human evaluation, not grounds to retune forage or claim
calibrated confidence. No economic/sensor constants were changed by this pass.

The full GUI-enabled library suite passed (807 tests, 32 deliberately ignored),
including breeding jobs/reservations and management layouts. Chromium exercised
upgrade purchase, grafting, saved queues and mature queens, plus a 184-second
256x run (over two game-years). Storage-denial and asynchronous quota error
paths were fault-injected and visibly reported; durable data survived the
aborted write. See `BROWSER.md` for limitations, including the unresolved
intermittent automation stall and unverified mobile usability.

The subsequent menu/control audit fixed moving shop/instrument/time controls,
viewport overflow, narrow sidebar clipping, popup footers and split-control
scrolling. Save-menu confirmations preserve independent scroll state. Real
Chromium interactions at 360x360 and 480x360 confirmed scrolled actions,
scrollbar dragging and save-menu cancellation; see `BROWSER.md` for coverage.
This improves narrow-window access but does not replace human/touch review.

### Business systems follow-up

The core keeper, instruments/records, staff/orders and contracts/milestones
systems are now described at the top of `ROADMAP.md`. Still outstanding:

- Multi-season player testing of the measured baseline in `ROADMAP.md` §16:
  actual crop yields, route quality, staff utilisation/promotion pacing,
  retail supply interruptions and pollination/contract availability.
  The purchase/liquidation exploit is fixed, including standalone nuclei;
  deterministic accounting is not evidence that every landscape is profitable.
- Extension value and alert-fatigue testing at scale. Prices and uncertainty
  limits were reviewed, not calibrated against human decisions: $40/box
  probes, $200/hive acoustic monitors, $50 monthly outlook, one-hour installs,
  four-hour conditional inspections plus action time. Review whether the
  ~5%/~4% daily acoustic ambiguity earns its inspection burden, and whether
  probe brood-band ageing/two-day projection horizons are useful to players.
  Humidity remains a moisture proxy, not %RH; calibrated humidity is separate.
- Hazard-linked staff mistakes, alongside the deferred queen-failure and
  robbing work, rather than introducing those hazards incidentally here.
- Human visual judgement of keeper markers and management windows. Headless
  egui interaction/layout checks cover 360×360 through 1600×900, 32 keepers
  with 20 jobs each, expanded management sections and scrolling to job results.
  Nearby map markers now group around the selected keeper rather than pushing
  later staff offscreen. These checks are not a human visual review.
- Browser follow-up: Safari/WebKit, real touch devices and actual storage-
  exhaustion coverage. Chromium fault-injected denial/quota paths and earlier
  Firefox checks are documented in `BROWSER.md`. Production Chromium canvas, business controls
  and IndexedDB reload/load persistence are verified; see
  [browser build and validation instructions](BROWSER.md). Human visual
  review and low-end device performance testing remain outstanding. A later
  long-lived Chromium test session stopped responding to CDP; isolated
  restart/load recovered. Investigate with a longer stability run before
  claiming long-session reliability (cause not isolated).

---

## 1. Material that is not in this repository

Some of the reasoning behind the landscape work lives outside the tree and will
**not** travel with a clone:

| what | where | matters because |
|---|---|---|
| S12 Phase A design note, 1,667 lines | `~/Development/scratch/s12-spike/S12-phase-A-design-note.md` | §2.4 holds the per-region vegetation table the composition test asserts against; §2.5 holds the three independent derivations of the 2.26% inland-water figure; §9 holds 21 numbered recommendations (#7 struck) |
| S12 work-package plan | session state, `files/plans/S12-real-landscape-layers.md` | the amendment at its foot supersedes its body |
| TASVEG 5.0 shapefile and the spike `venv` | `~/Development/scratch/s12-spike/` | 1.78 GB. **Do not re-download it** if the machine already has it |
| Player save fixtures | session state, `files/save-archive/` | `bee_save.dat` (502 bees, day 52), `bee_save_auto.dat` (2,297 bees, day 73) |

The numbers those documents justify have been copied into the tests and their
comments, so the suite still binds without them. What would be lost is the
*provenance* — why a bound is 3.5% and not 4%. If this work is to be resumed
elsewhere, copy the design note across first.

The `bee_save.json` in the repository root is a stale untracked decoy. Ignore it.

The untracked `.scratch/` directory (190 MB) should be removed or ignored.

---

## 2. Decisions already made

These are settled. Re-opening one costs more than honouring it.

| ruling | consequence |
|---|---|
| Old saves are nice-to-have, not a requirement | `SAVE_VERSION` is bumped when world-gen changes and **no migration machinery is built** |
| Save-scumming to refill flowers is not a concern | No guard against it |
| **Render settings must never be load-bearing for interaction** | This killed an otherwise promising relief option — vertical offset with side walls — because it would have made some tiles unclickable unless a render setting was changed |
| An apiary may stand anywhere that is not open water | See §3 |
| Hives will become movable between apiaries | Not yet scoped, but already load-bearing for §3 |
| The finer coastline **is** worth pursuing | See §5 |
| Keep landscape calibration separate from business balance | The measured business baseline is in `ROADMAP.md` §16; do not retune per-class forage to make a financial scenario pass |

### 2.1 Why apiary placement is a denylist

`apiary_can_stand_on(terrain)` excludes only `Terrain::Water`. It is written as
an exclusion **on purpose**, so that a future terrain defaults to buildable and
the exclusion is the thing that has to be justified. Three tests sweep
`Terrain::ALL` to keep it that way.

It used to be an allowlist, written when `Hill` was 0.5% of the map and
excluding it cost nothing; nobody recorded a reason. Two things made that
untenable: the real landscape takes `Hill` to roughly **21%** of land, and
`Terrain::Moor` would have been excluded **by omission from a `matches!` arm**
rather than by any decision.

The rationale for opening it up: a hive forages a 12-hex disc, so the centre
tile's terrain is a crude proxy for forage quality that the simulation judges far
better. Buttongrass moor really is a forage desert — sedges are wind-pollinated —
but a moor tile with scrub in reach is a sound yard. And because hives will
become movable, a poor site costs the site fee but does not strand the bees:
**the mistake is cheap and reversible by design, so there is nothing to protect
the player from.** Do not "helpfully" narrow this back to an allowlist.

### 2.2 Data attribution — verified against the licence text

**Copernicus DEM GLO-90 has its own "Full, Free & Open" licence, separate from
the stricter GLO-30/EEA-10 terms.** The `(year of production)` placeholder form
belongs to GLO-30 and is wrong here; GLO-90 uses **fixed year literals**.

- Art. 6(b), modified data — verbatim:
  `produced using Copernicus WorldDEM™-90 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all rights reserved`
- Art. 6(c), for a `LICENSES`/`NOTICE` file:
  `The organisations in charge of the Copernicus programme by law or by delegation do not incur any liability for any use of the Copernicus WorldDEM™-90`
- Art. 6(d): must not imply endorsement — **do not write "powered by Copernicus".**
- TASVEG: `TASVEG 5.0 from www.theLIST.tas.gov.au ©State of Tasmania`, plus the
  CC BY logo or a link to the licence. (The full domain, not "theLIST".)
- OpenStreetMap under ODbL; Natural Earth is public domain and credited anyway.

**An About dialog the player can open is sufficient, in both front-ends. Do not
build a splash screen.** Article 6(a) requires informing the *General Public*, so
a Rust doc comment does not discharge it — but the GLO-90 section contains **no**
prominence language, whereas the GLO-30 licence in the same document demands its
credit be "conspicuously displayed". The drafters used that wording where they
meant it. ODbL §4.3's "manner customary for the medium" and CC BY's "reasonable
manner" agree.

---

## 3. Constraints that still bind

- **Ignore the terminal view (`src/ui/`).** Owner's ruling: it is stale, and
  work on it is wasted time and energy. Do not extend it, bring it to parity
  with the GUI, or treat a GUI change as incomplete because the terminal view
  lacks it. Only keep it compiling and its existing tests passing.

- **Elevation must never drive a terrain class.** 65.7% of land above 600 m is
  forest, while Highland treeless vegetation is already 99.9% above 600 m.
  Vegetation encodes "alpine"; elevation does not encode "treeless".
- **Pass 2 matches on the *base* terrain and never on `Terrain::Town`**, and the
  urban overlay applies only to `Grass | Meadow | Hill`. `World::site_plants` and
  pass 2 derive `want_tree` from different sources which must agree. Breaking
  this produces no compile error.
- **The pass-2 RNG draw-order rule was lifted for the landscape work only**,
  because terrain moved on nearly every tile and no draw-order discipline could
  have preserved `flora_sites`. `MAP-1`, `MAP-2` and `G15` are still bound by it.
- **Render settings must not gate interaction** (§2).
- **The memory budget measures a model, not the machine.** `worldgen_timing`
  reports ~61 MiB against a ~62.7 MiB budget, but that figure is *computed* —
  stored chunks × `size_of::<Tile>()`, plus flora and fog bytes. The real
  process, building the island once, is **94.6 MiB resident, 123.4 MiB peak**,
  with 69.7 MiB still held after the world is dropped (the baked statics). Treat
  the reported number as a regression tripwire for one data structure, not as
  what a weak machine or a browser tab has to find. Nobody has established what
  the original 57 MiB was ever meant to bound.
- **Band-streaming the elevation plane is load-bearing, not tidy.**
  Materialising the whole plane measured **+27.7 MiB RSS** (7,262,400 `f32`)
  against a 123.4 MiB peak — about 22% more peak. Do not "simplify" it away.

---

## 4. Verification discipline

- Clippy baseline is **19 warnings** (17 `manual_slice_fill`, 1
  `collapsible_if`, 1 `needless_range_loop`), all in `(lib test)`. **A second
  `cargo clippy` run reuses its cache and under-reports — `touch src/lib.rs`
  first.**
- Ground-palette contrast bars are **ΔE₀₀ ≥ 10 normal, ≥ 6 protan/deutan**,
  asserted at equal elevation with each tile's jitter swept independently. The
  binding pair is Grass/Hill at **7.2** under deuteranopia; the tightest normal
  pair is Hill/Town at **11.9**. Cross-elevation comparison is deliberately
  excluded — it is a picture the map cannot draw.
- World-gen budgets: `worldgen_timing` ≤ ~365 ms, memory ≤ ~62.7 MiB,
  `size_of::<Tile>() == 8`.
- Inland water is bounded **≤ 3.5% and ≥ 1.5%** of land. The real island is
  **2.26%**, confirmed three ways. Both bounds are load-bearing.
- **Never relax a bound to make a test pass.** The named-water-bodies test
  exists because an aggregate percentage test once passed happily while three
  major estuaries had vanished from the map: a percentage cannot tell you *which*
  water it counted. Prefer a test that names the thing a player would look for.

---

## 5. Remaining work

Ordered by what is most worth doing next.

### Finer coastline — done, and the brief for it was half wrong

Kept here rather than deleted, because the correction is the useful part.

The land mask is now cut from the **OpenStreetMap coastline** — the
`natural=coastline` ways over a box round Tasmania, fetched through Overpass by
`tools/fetch_tas_coastline.py` and chained into rings — instead of
`ne_10m_land`. 26 MB of Overpass JSON, against 880 MiB for the assembled land
polygons at osmdata.openstreetmap.de (measured by `Content-Length`, not
downloaded). The 23 MiB simplified variant of that bulk download was **not**
used and **not** checked: generalisation is the defect being fixed, so paying
for a generalised source to find out whether it had kept the feature would have
been the wrong experiment.

What this file used to say was that the Derwent at Bridgewater and at Hobart,
Macquarie Harbour and Port Davey were all dry land. Measured against the built
map before anything changed — a seven-by-seven hex window at each — Macquarie
Harbour, Port Davey, Bathurst Harbour and the Derwent at the Tasman Bridge were
**already 49 hexes of 49 open water**. Natural Earth carried all of them. One
reach was genuinely missing: the Derwent above Dowsing Point. Transected at
90 m intervals, Natural Earth's estuary ends at **-42.780** and OpenStreetMap's
runs a further 5.6 km north to **-42.730** at the Bridgewater causeway. At
Bridgewater that window now reads 38 wet hexes of 49, against 13.

Measured, before → after:

| | Natural Earth | OpenStreetMap |
|---|---|---|
| land hexes | 2,633,487 | 2,632,831 |
| inland water, share of land | 3.172% | **2.972%** |
| worst regional composition error | 2.6 pts | **1.6 pts** |
| urban hexes the coastline calls sea | 4,648 | **2,901** |
| hexes with no TASVEG class | 20 | 3,513 (0.13%) |
| land-mask asset | 24,186 B | 33,438 B |

The water ceiling came down from 3.5% to **3.2%** to suit. It was not taken to
the real 2.26%: the map is not there yet, and a bound that already fails is not
a bound.

The one real cost is the last row. The vegetation layer was baked against the
old coastline and fills every cell that mask called land, so ground the new
coastline adds has no TASVEG class and falls back to grass — 3,513 hexes,
0.13% of land, against 20 before. Re-baking the vegetation layer would clear
it, and that needs the 1.78 GB TASVEG shapefile, which is no longer on this
machine. It is not fixed here and it is not pretended away.

Two things worth knowing for next time. **The orientation trick did not
matter.** OSM coastline ways run with land on the left, so chaining them in
their own direction should separate island rings from rings drawn round
enclosed sea — but in this frame all 2,962 rings are counter-clockwise and
shapely's `linemerge`, which reverses lines freely, produces a geometrically
equal polygon (symmetric difference 0.0 deg²). The hand chaining is kept as a
precaution against a silent failure, not as a fix that earned its keep. And
**the Bruny test's goal coordinate was wrong all along**: 147.3315, -43.3470 is
in Adventure Bay, and only read as land because Natural Earth's shore sat east
of the real one. It is now the township on the western shore, which is land
under both masks.

**Check that any replacement source actually carries the features you want.**
Bruny Island's isthmus was assumed to be missing because the bake's cells are
coarser than the spit. That assumption was wrong: rasterising the Natural Earth
land polygons at 14 m — twenty times finer than the bake — still broke Bruny into
two islands, while TASVEG's polygons over the same box at the same resolution
carried the spit whole. Natural Earth's 1:10m generalisation had simply dropped
the feature, long before any cell grid was involved. The OpenStreetMap coastline
carries more of it but still not all: `bridge_the_neck` now adds 37 mask cells
where it added 86, and the flood-fill test still fails without it.

### Two terrain colours that do not read apart — set aside

**Do not pick this up.** `ui/theme.rs` is the terminal view's palette, and the
owner has ruled the terminal view out of scope (§3). Kept only as a record of
what the pinned figures mean.

`ui/theme.rs` now has the contrast test the GUI always had
(`every_terrain_reads_apart_from_every_other_terrain`, same bars: ΔE 10 at a
glance, 6 under protanopia and deuteranopia). Nineteen of the twenty-one pairs
clear it. Two do not, and are pinned at their measured values so they cannot
quietly get worse:

| pair | normal (bar 10) | protan (bar 6) | deutan (bar 6) |
|---|---|---|---|
| Grass / Meadow | **7.8** | 7.8 | 7.8 |
| Grass / Hill | 19.9 | **6.8** | **4.6** |

Grass and Meadow are `58,104,48` against `78,124,52` — the same hue at the same
chroma, twenty levels apart — and they are the island's two commonest grounds,
so this is the pair a player meets most. It reads 7.8 to everybody; colour-blind
vision is not the problem. Grass against Hill is the opposite case: fine at a
glance, and a classic red-green collapse otherwise, with 4.6 the worst figure in
the table under any vision.

Both predate S12 — Grass's colour dates to the initial commit — so this is an
old defect the test has only just made visible. The owner has seen the numbers
and chosen to queue the fix rather than hold the landscape work for it.

Whoever takes it: **retune the colours, do not relax the pins.** The GUI's
palette is the worked example — when its ramps were widened to sea level the
binding pair stayed at 7.2 deuteranopic and nothing was lost, because the
changes were measured pair by pair rather than eyeballed. Note also that S12's
own `Moor` clears the deuteranope bar by only 0.4 (6.4 against 6.0), so it is
the next thing to break and should be checked in the same pass.

### Yard scene: occlusion, background and size — owner-reported

Three complaints from the owner, in the order they should be taken. The first
is a defect, the second supplies the reference the third needs, and the third
is a judgement that should not be made before the second lands.

**All three are done on `work/yard-scene`.** What follows is kept as the
record of what was measured and why, with the outcome noted under each. What
is still open is listed at the end of the section.

**1. Hives hide each other. This is a defect, not a tuning question. (Done.)**

`YARD_SLOTS` (`src/sim/apiary.rs:241`) puts three of its eight slots on the
same lateral line: `(0, 0)`, `(0, 4)` and `(0, -4)` — hives 1, 4 and 5.
`spots()` (`src/gui/yard.rs:127`) reads a slot's `x` as lateral metres and its
`y` as depth (south is toward the viewer), then sorts by depth and draws back
to front. All three therefore land on exactly the same `cx`, stacked in the
order 5, 1, 4 with 4 nearest and drawn last:

| hive | slot | stands at | lateral offset |
|---|---|---|---|
| 5 | `(0, -4)` | `horizon + 0.300 * band` | 0 m |
| 1 | `(0, 0)` | `horizon + 0.425 * band` | 0 m |
| 4 | `(0, 4)` | `horizon + 0.550 * band` | 0 m |

So hive 4 covers hive 1, which covers hive 5. In the owner's screenshot hive 1
survives only because it happens to be a four-box stack standing behind a
single-box hive 4 — its upper boxes clear the top of what hides it. **A short
hive behind a tall one at the same slot column disappears entirely**, and
nothing in the layout prevents that.

This is not rare: **any apiary with four or more hives has hives drawn on top
of each other**, and `MAX_HIVES_PER_APIARY` is 8.

Fixed by rewriting `YARD_SLOTS` as `(column, depth)` with nine distinct
columns filled centre-outward on alternating rows, and by reading a column as
a **fixed screen column** of pitch `COLUMN_M` measured at the near row rather
than as a ground offset scaled by each hive's own `px_per_metre` — the latter
pulls the far row toward the middle until it hides behind the near one, and no
choice of column index prevents that at every panel shape. Nothing persists a
slot: `next_slot_offset` has two callers and both only test `is_none()`, so a
hive's slot is its index in `Apiary::hives` and `SAVE_VERSION` did not move.
Pinned by `a_hive_cannot_be_hidden_behind_another_one` (zero overlap area,
n = 1..=8, five panel shapes); against the old table hives 1 and 4 overlapped
by 2,570 px² of a 60.6 px stack.

**2. The background should read as the tile the yard stands on. (Done.)**

Today the yard draws a flat green ground band and a sky gradient, and nothing
about the tile reaches either. A yard on moor, under dry eucalypt and on
coastal pasture are drawn identically. The apiary knows its tile, the
`ground()` palette in `src/gui/terrain.rs` already answers "what colour is this
ground", and the forage scene already branches on terrain — so the data and the
palette both exist.

Built as `src/gui/backdrop.rs`: `Country::read` samples the apiary's tile and a
5x5 ring (24 `World::get` calls a frame, with `None` for unstored open sea
counted as water, which is what makes a coastal yard read as coastal) and
drives five layers — ridges, a sea strip, a treeline, graded ground from
`palette::terrain_color`, and per-terrain ground cover. Measured at 1600x1000
with eight hives, release: 7,764 to 11,444 vertices and under 0.5 ms a frame
against 3,420 and 0.08 ms for the flat band it replaces, and against forage's
100,417 vertices. No geometry cache: there is nothing worth keying at that
price. `TURF_BUDGET` is the one knob for a weak machine and it genuinely binds
— 300 marks is 6,172 vertices, 900 is 10,932, 1,100 is 12,592.

**3. Size — revisit only after (2). (Done.)**

The owner's reading is that the hives "are way too small", with the caveat that
they may prove fine once there are trees behind them to judge them against.
That caveat is the right one: a hive alone on an empty green band has nothing
to set its scale, so the background is what makes the size legible. Do not tune
this before the background exists, or it will be tuned against nothing.

The mechanism, measured from the owner's screenshot (panel 1,530 x 1,085,
horizon at y 748, ground band 402 px):

* `px_per_metre(y) = (y - horizon) / EYE_M`, `EYE_M = 1.6`.
* Hives stand between `FAR_BAND = 0.30` and `NEAR_BAND = 0.55` of the ground
  band, so the nearest stands 221 px below the horizon: 138 px/m, making a
  `BOX_W_M = 0.414` box **57 px wide in a 1,530 px panel**.
* The sky takes 63% of the panel and the nearest 45% of the ground band is
  deliberately left empty, so the hives are confined to a thin strip.

Two independent knobs, multiplicative on apparent size:

| change | effect |
|---|---|
| `NEAR_BAND` 0.55 -> 0.75 | 1.36x |
| horizon down, ground 37% -> 55% of the panel | 1.49x |
| both | ~2.0x |

**Do not reach for `EYE_M`.** It is shared with the forage scene on purpose, so
that "a hive and a hedgerow agree about how big a metre is"; changing it here
silently desyncs the two scenes. It was not touched, and
`the_nearest_hive_is_big_enough_to_read` asserts it still reads 1.6.

Both knobs were taken. On a 1600x1000 panel the near row moved from 130.6 px/m
to 257.8 px/m and the hive body from 54.1 px (3.4% of the panel's width) to
106.7 px (6.7%) — 1.97x on each axis, 3.9x in area. That exposed an older
defect: a hive's size is read off the panel's *height* while the eight columns
have to fit across its *width*, so on a 420x900 panel the outermost of eight
hives reached 477 px from the centre of a panel whose edge is 210 px away. It
was already 93 px over before the size change. `fits_the_width` backs the
whole yard away from the viewer instead of clamping anything in screen space,
by scaling both band fractions by one factor — which leaves `FAR_BAND /
NEAR_BAND` alone, so a narrow panel cannot bring the occlusion defect back.

**Follow-up, owner-reported after the above landed: "everything in the
backgrounds are pentagons and very small".** Both halves were real and both
had the same root cause — the backdrop sized things behind the horizon as
fractions of the panel, and the scene had never named a camera. A tree crown
was one five-point `convex_polygon`, which at 14 px is a visible pentagon.

`yard::focal_px` now states the focal length (it follows from `NEAR_ROW_M`,
4 m to the near hive row, and the existing projection law: 1,031 px on a
1600x1000 panel, a 76 degree horizontal field of view). Everything behind the
horizon is sized `height_m * focal_px / distance_m`. Measured on that panel,
where the sky is 450 px: a windbreak of gums went from 14.5 px to 67.1, a dry
eucalypt treeline from 30.1 to 107.1, wet eucalypt from 47.8 to 309.9, and the
two ridge ranks at 20 m of ring relief from 13.5 and 9.6 px to 49.5 and 43.0.
Tree heights are now real stand heights in metres (55 m wet eucalypt, 38 m
rainforest, 19 m dry eucalypt); only the distance to the timber is a framing
choice, because a tile is ~170 m across so the 5x5 ring cannot see that far.

Crowns are three or four overlapping convex lobes of 9-12 points instead of
one pentagon. They have to be convex — `egui`'s `convex_polygon` fills a
re-entrant outline wrongly — so the irregularity is in the stacking, not in
one ring's radii.

Cost, re-measured: 9,228 to 13,268 vertices against 7,764 to 11,444 before,
and the fill peak is 2.82 of the 3.0 ceiling, which is now the binding
constraint on this scene rather than the vertex count. Most of what kept it
there is culling: a dense line's lower canopy is one flat band rather than a
pile of hidden lobes, and ridges behind that band are not drawn at all.

**Still open after this work:**

* Whether 2x is the right size, and whether the hives want more foreground in
  front of them, are taste calls that need eyes.
* A wet eucalypt yard draws a treeline 69% of the height of the sky, held off
  80% by a clamp. That is what standing in a clearing in 55 m regnans really
  looks like and it is the one number in the backdrop most likely to be too
  much. Eyes only.
* Columns are now 116 px apart at the near row while an ambient bee's sideways
  swing reaches 213 px, so a hive's bees cross a neighbour's column. That is
  what a real yard looks like; it is still an eyes call.

**G17 Phase B landed in `1ee6a73`.** The shared light model is in
`src/gui/air.rs`, used by both forage and yard scenes; extraction is no longer
pending. The owner's visual verdict remains separate. The hive-base fix
(`FLOOR_M`) also landed and should be mentioned when the scenes are reviewed.

### Town forage scene — landed

**Built on `work/town-scene`.** The design intent that used to open this section
is kept below the line, because the anchors in it are still the reasons the
numbers are what they are.

What landed, in two commits:

* **The scene.** `gui::forage::draw_scene` branches on `Terrain::Town` ahead of
  the growth-form dispatch and calls `draw_garden`: a weatherboard cottage with
  a gabled roof, chimney, door and two windows, a picket fence behind it, a
  path, and sixteen clumps of mixed beds. Five flower kinds — rose, salvia,
  calendula, daisy, cornflower — plus the tile's own in-season plant as a sixth,
  so a tulip town and a wattle town differ. Measured: the cottage is 6.32 m
  wide and 5.12 m tall on the canvas against the 6.30 m and 5.10 m its constants
  claim; a town hex puts 15,242 px² of building above the horizon and a grass
  hex puts 0; the five flowers' tightest pair is ΔE2000 26.5 normal and 13.6
  under deuteranopia, against house bars of 10 and 6.
* **The forage character.** New `Species::CottageGarden`, `GrowthForm::Garden`,
  and a `town_menu` that `Terrain::Town` tiles take instead of the menu for the
  vegetation underneath them. `yield_shares` **(0.45, 0.42)** — half canola's
  nectar and 60% of its pollen. `Window::new(7.0, 9.0, 14.0, 17.5)` — August to
  late May. Measured: open **42 of 48** sim days against canola's **10**, the
  longest window of any species in the table; year-mean nectar 0.2906, third in
  the table behind white gum (0.3375) and white clover (0.3167), so the span is
  bought and not free. 52.5% of the island's 25,148 flowering town hexes grow a
  garden; no hex outside a town grows one.

**Save safety.** No migration. World-gen pass 2 draws its rolls *before* it asks
the menu anything, so a menu change moves no RNG: both Tasmania site lists,
their lengths, their first and last indices and both `flora_site_fingerprint`
values were measured byte-identical across the change. Only the two Tasmania
`flora_fingerprint` values moved — species and capacities are mixed into it —
and were re-recorded, the fifth such re-record, with the reasoning written into
the test. The procedural seed-12 golden index is untouched, because the town
menu is gated on `on_tasmania`. A save stores forage as a *fraction* of each
patch's own seasonal target, so a patch that changes species comes back at the
proportion it was saved at.

**Still open:**

* A town tile whose plant is a tree — wrongly thought impossible here — is now
  drawn; see "A town orchard draws a garden" below.
* Whether five kinds read as "various" or as clutter, and whether the cottage
  sits right in the frame, are eye questions and are the owner's.

---

#### Original design intent (kept for its anchors)

That is the worst terrain to leave generic. Town is the **richest forage on the
island as measured**: 56.3% of its 44,639 hexes carry a patch, ahead of
pasture's 55.5% and more than double forest's 25.6%.

**What the owner wants:** a cottage with a flowering garden, several different
kinds of flower in it; forage available across a **wider part of the year** than
a single species gives, to represent a mixed garden; and a **lower peak than a
monocrop**, because variety is bought at the cost of mass.

That shape — long and low against short and tall — is a genuinely different
forage character from anything in the table, and worth having for its own sake:
it gives a yard near a town a shoulder-season income that nowhere else offers.

**Anchors for whoever builds it:**

* Monocrop reference is `Species::Canola` at `yield_shares` **(0.9, 0.7)**, the
  heaviest pair in the table. A garden should sit clearly below it; the nearest
  existing analogues are `Flatweed` (0.45, 0.5) and `Wildflower` (0.6, 0.3).
* `Window::new(open, full_from, full_to, close)` is in months from January.
  Leatherwood's `(0.0, 0.5, 2.5, 4.0)` is four months; a garden wants something
  closer to spring-through-autumn. Note the **peak is set by `yield_shares`, not
  by the window** — widening the window alone raises total yield rather than
  trading it.
* Town terrain is painted over `Grass | Meadow | Hill` where `plan.urban` is
  set, but the tile keeps its underlying `veg`, so today a town's flora comes
  from the underlying vegetation rule and its species from that class's menu.
  **There is no garden species set.** Giving towns their own menu is the hook.
* `GrowthForm` has only `Tree | Bush | Rows | Meadow`, dispatched at
  `forage.rs:1555`. A cottage with mixed beds fits none of them and probably
  wants a new variant.

**Load-bearing hazard, read before touching flora.** `yield_shares` carries a
standing warning that several species' numbers are **frozen**: they feed patch
capacities that are pinned by the flora-index golden test standing in for the
player's saves, and changing them needs a save migration. Adding a species also
shifts the `pick_species_form` draws and therefore that same golden index. So
this cannot be done by quietly re-tuning existing species, and even the clean
route — a new garden species with its own menu — must be measured against the
golden index rather than assumed safe.

### A town orchard draws a garden, not an orchard — fixed

Owner report: *"'Town · Apple blossom' still just has garden flowers."*
Screenshot of tile (1480, 1124) confirms it — the header names Apple blossom and
the scene is the cottage garden, with no apple tree in it.

**This was previously thought impossible.** The comment at `forage.rs:1551`
argues that `Terrain::Town` is only ever painted over open ground in
`World::from_seed` pass 2, so taking the scene from the terrain "never swallows a
wooded tile". That is true of the *vegetation layer* and false of the finished
map, because a landmark crop never passes through the vegetation layer at all.

**Cause, read off the two call sites.** In `World::site_plants`
(`world.rs:1152`) a landmark's crop returns early:

```rust
if let Some(crop) = landmark_plot(...).and_then(|plot| plot.crop) {
    return TilePlants { primary: crop, secondary: None };
}
```

The town check that would have chosen `town_menu` sits *below* it, at
`world.rs:1170`. So a town hex inside an orchard landmark's footprint keeps
`Terrain::Town` and gets `Species::AppleBlossom`. Then `draw_scene`
(`forage.rs:1555`) branches on terrain **before** it dispatches on growth form,
so the tree species never reaches `draw_forest`.

**Measured, not argued.** A throwaway probe over the whole real island
(`World::tasmania(42)`, `site_plants` for every tile) found **44,639 town hexes,
of which 2,653 — 5.9% — carry a tree-form crop**, all `AppleBlossom`, clustered
where the orchard landmarks meet the towns around Spreyton and the Tamar. The
owner's tile is one of them. This is not a rare edge case.

**The design question, settled by the owner.** Two defensible readings, and they
want different fixes:

- *The crop is right and the scene is wrong.* A house on the edge of an orchard
  really does have apple trees over the back fence. Then the fix is in the
  drawing: keep the garden as the setting and let the tile's own species put its
  trees in it, which means the town branch stops being an early return and
  becomes a backdrop that the growth-form dispatch draws into.
- *The scene is right and the crop is wrong.* If a hex is a town it is houses,
  and an orchard that has swallowed a town hex is a footprint error. Then the fix
  is in world-gen: move the town check above the landmark early return.

**Owner's decision: fix the picture.** In his words, *"houses can have trees in
the garden. I have apple trees in my garden."* So the landmark footprints and
`site_plants` are left alone, and `draw_scene` is what changes. The second
reading is closed, not merely unchosen — do not revisit it.

That the simulation side is already correct supports this: those tiles yield
apple nectar on apple phenology, and a forager working them is being modelled
right. It is only the picture that lies.

**Shape of the fix.** `draw_scene`'s `Terrain::Town` early return
(`forage.rs:1555`) becomes a *setting*, not a terminus: the cottage, fence, path
and garden are drawn, and then the tile's own growth form is dispatched **into**
that setting rather than instead of it. Points to settle while doing it:

- A garden is not a forest clearing. `draw_forest` draws a receding back row, a
  mid row and one main tree, sized for a whole wooded hex; dropping that
  wholesale behind a cottage will not read as a garden. It likely wants one or
  two trees behind the fence line, which is close to what the back row already
  does.
- The bee anchors must stay honest. Whatever is drawn, the `Perch`es the bees
  work have to be the blossoms actually on screen — the yard backdrop's
  discarded perches are the precedent for what *not* to do here.
- The flower scatter should probably thin where the trees go, the same way
  `draw_garden` already rejects clumps that fall on the path.
- Only tree-form crops reach this path today (all 2,653 are `AppleBlossom`), but
  the dispatch should be written for growth form in general, not special-cased
  to apples.

**Sequencing resolved.** The shared `Air` extraction has landed; it no longer
blocks changes to `draw_scene` and `draw_garden`.

**Landed.** `draw_garden` is now the setting and dispatches the tile's own plant
by growth form: a tree stands as two garden trees (`GARDEN_TREES` — one over the
back fence, one inside it, both clear of the cottage), sized in metres through
`px_per_metre` (measured 4.2 m against a 4–5 m garden apple); any other form
joins the beds as before. A tree tile's perches now include the blossoms on
those trees. The beds needed no thinning: both trees stand behind the first bed.
Pinned by `a_town_orchard_stands_its_trees_in_the_garden`. Whether it *reads*
as an orchard garden is the owner's eye question.

### Pyramid cold-build spike — fixed with rayon, then spread over frames

Diagnosed from an owner report of a lag spike on the first zoom-out past the
merge threshold, absent on later zooms. `MapSummary::refresh` is called only when
`lod > 1`, and any full re-derive happens inside one frame: the cold build, every
month turn, and every ground-style switch. The `BAND_ROWS = 16` cap applies only
to the incremental dirty-row path, and all three of those bypass it.

**Fix:** `resummarise` fans the finest level's rows across rayon
(`par_chunks_mut`, filtered to the wanted rows). The finest level dominates the
cost. The coarser levels still fold serially.

**Measured** on a quiet machine (22 cores) with the ignored test
`pyramid_full_rebuild_timings`: Tasmania, seed 42, release build, 2670×2720
tiles, 815k flower sites.

| | cold build | month turn | style switch |
|---|---|---|---|
| Serial (before) | ~490 ms | ~485 ms | ~452 ms |
| Rayon | ~65 ms | ~63 ms | ~60 ms |

A quiet refresh stays at about 7 µs.

**Hasher A/B:** `World::flora_at` is read for every tile. Switching it from
SipHash to ahash (done for the forage work, see ROADMAP §3) saved about 3%
serially (~500 → ~485 ms) and nothing measurable under rayon. Hashing was not
the bottleneck, so a dense per-tile index isn't worth its memory.

**Spread over frames (2 November 2026).** About 63 ms was still a hitch of
about 4 frames. A month turn or style switch now builds a second pyramid
`SWEEP_ROWS = 32` finest rows a frame and swaps it in whole, so the old one
stays on screen meanwhile and no seam shows. While the map is drawn tile by
tile (`lod == 1`), `MapSummary::prewarm` builds ahead the same way, so the
first zoom-out finds the pyramid ready. Only a zoom-out before that finishes,
or a new map, still builds in one frame.

Re-measured, quiet machine, same island:

| | frames | mean per frame | worst frame |
|---|---|---|---|
| cold build (nothing to show yet) | 1 | ~64 ms | — |
| building ahead / month turn / style switch | 43 | ~2.3 ms | ~7 ms |

The worst frame is a sweep's first, which allocates the second pyramid. 64-row
bands took 22 frames at ~4 ms; 128 took 11 at ~7 ms. A quiet refresh is still
about 8 µs. `a_month_turn_is_swept_a_band_a_frame_behind_the_old_pyramid` and
`a_pyramid_built_ahead_is_ready_for_the_first_zoom_out` pin the behaviour,
including a row changed mid-sweep being caught afterwards.

The far-out overview raster (`gui/overview.rs`) still rebuilds in one frame on
a month or style change. Only a viewport far larger than any real screen
reaches it, so it was left alone.

`only_the_rows_that_changed_are_re_derived` and
`a_change_sweeping_the_whole_map_is_caught_up_over_several_frames` cover the
row filter (both fail with the filter removed).

### A few bees in the yard's backdrop trees — done, owner eye-check pending

The owner asked for this (*"If you have an apiary on a tile do the bees not
forage from that tile? … just a few though I suppose"*). He chose the shape:
bees hover in the trees, up to 3 per hive, only while the hive has foragers out.

- **Spots.** `backdrop::draw` now returns `Roost`s: crown centres of the
  treeline's **near rank only**. They are spread along the line and hard-capped
  at `MAX_ROOSTS = 6`. The back rank offers none. The treeline still hands out
  no blossom perches, so the old `no_bee_is_invited_into_the_treeline` guard
  stands for that. `only_a_few_near_crowns_take_bees` pins the cap, and checks
  against the painted shapes that every roost and both ends of its wander sit
  over leaves. Three mutants were caught: no cap, roost at the base, and a 5×
  wander.
- **Bees.** `yard::tree_bees(foraging)` is `bee_count(foraging) / 4`, rounded
  up, capped at 3. So a weak colony shows one and none show with no foragers.
  The bees fly a slow figure of eight over a hashed roost, facing their
  horizontal velocity. They are drawn behind the hive traffic and the stacks.
- **Size is a floor, not a projection.** The yard's over-life bee (about
  33 mm) projects to 0.14 px at a pasture windbreak's 4.2 px/m. So tree bees
  use a fixed `TREE_BEE_R = 1.5` px, a 3 px speck, against the hive bees'
  2.6 px minimum.
- **Known compromise.** They are not lane traffic, so they appear and disappear
  in place when the foraging count crosses a step, rather than flying in. The
  owner should check whether that, or the speck size, reads wrong.

### Deep water in the forage scene — fixed, owner eye-check pending

Owner report: open ocean far from the coast drew lilypads and hills behind it, and
foragers seemed to fly there.

- **Scene.** `gui/forage.rs` now classifies a water tile as a `Shore`:
  - `Near`: some land in the 5×5, so the `ground_at` wet share is below 1.
  - `InSight`: land within geometric sight. That means eye 1.6 m (`EYE_M`) plus
    the land's elevation and a 20 m canopy, using a horizon of 3.57·√h km, capped
    at 40 km.
  - `OutOfSight`: anything else.

  Only `Near` draws reeds, the near bank and rock/pad perches. `OutOfSight` drops
  the backdrop hills. The result is memoised per tile, because the scene rebuilds
  every tick.
- **Foragers.** These were already right structurally: scouts skip water, and the
  water crew drinks at `World::nearest_water`. A measurement over 642 real
  destinations on seed 7 found every one in the shallows. The test
  `the_water_crew_only_drinks_in_the_shallows` pins this, and needs no sim change.
- **Still open.** The owner needs to look at a mid-Bass-Strait tile and a bay
  tile and confirm the picture.

### Moving hives between apiaries — done

Built as overnight migration with vehicles: see ROADMAP §8 "Migration" and
`src/sim/migration.rs`. Still open: owner eye-check of the "🚚 Move hives…"
window and the map route, and the balance pass on vehicle prices and running
costs.

### Wild colonies — done, owner eye-check pending

Built as ROADMAP §12 "Built" describes (`src/sim/wild.rs`,
`src/app/wild_jobs.rs`). Still open:
- The owner should check the "🐝 Wild colonies…" window (greyed buttons and
  their hints), the map markers (brown colonies, bait squares, 🐝 swarms,
  dotted job lines) and the swarm alert.
- Robbing is deferred by the owner's choice (§10).
- Every number in §12 "Built" is a first guess and needs the balance pass.

### The test map — what to look at where

New game → "Test map" (or `BEE_MAP=test`). It is 56×36 hexes, one screen,
starts 8 days into spring, and holds every pending eye-check that a map can:
- **Showcase** (top left, 7×6): one patch of every species and one bare tile
  of every terrain; the home yard at (3,5) for the yard's backdrop tree bees.
  The bare water tile at (3,4) is the shallows (reeds, rocks, lily pads).
- **Mountains** (x 9–37, rows 0–17): a 1.7 km cone and a plateau ending in a
  kilometre-high cliff one row deep, for the relief shading at every zoom.
- **Sea** (x ≥ 40): open water with a coast in sight at (48,18), no bank and
  no perches. Open sea *out* of sight of land needs ~40 km of water, so that
  one is still checked in mid Bass Strait on Tasmania.
- **Wild country** (rows 18–35, forest): the second yard at (14,28) with a
  pond, and a ute, for the "🚚 Move hives…" window and its route. Around it:
  a wild colony labelled "today", three labelled 1, 3 and 6 days old at the
  start (grey from 3), a dead ghost, a swarm that never moves on (the swarm
  alert fires on the first look; book a catch at leisure), a full bait hive
  by the yard (collect within 4 days) and an empty one, and a drone
  congregation at (24,30) that flies every afternoon, all year. The wild colonies are
  fed (`Wild::fed`), so they live and swarm without forage, and they sit out
  of the showcase's reach.
- **Tile actions and hovers:** hover (24,30) for the congregation's
  explanation. Click the full bait at (11,30) for its menu (Collect, Explore,
  Set a bait). Right-click any tile for one. Use "🔍 Look here" on the swarm
  at (12,26) to see it hanging in the forage scene.
- **Wild things in the forage scene:** "🔍 Look here" at (24,30) for the drone
  cloud, (16,30) for the hollow tree, (6,34) for the dead colony's empty
  hollow, and the baits at (11,30) (taken) and (24,25) (empty).
- **Map bees:** zoom through hex 9 and 24 px for the dot, dart and sprite
  styles. Near-black wild foragers fly round (16,30) and the other colonies in
  flying weather.
- Also: the "🐝 Wild colonies…" window, the "Local drones" line in either
  yard's hive panel, and the greyed split button.

### Drone pool and congregation areas — done, owner eye-check pending

Built as ROADMAP §11 "Drone pool — built" describes. Still open:
- Eye-check: DCA swirls over explored ground on spring/summer afternoons
  (thickening before a swarm), the "Nd ago" labels under wild markers when
  zoomed in, and the "Local drones" line in the hive panel.
- Eye-check (added since): the DCA hover text, the map tile menu, and the
  swarm in the forage scene. The swarm was checked once in an offscreen
  render at 13:00. Still to check: dusk, night, and how much it sways and
  shimmers in motion.
- Eye-check (added since): the forage scene's drone cloud, hollow tree and
  bait box, each checked once in an offscreen render at 14:00. Also the map
  bees' dot/dart/sprite tiers, checked in an offscreen sheet. The map's
  later work is listed under "Overworld map and wild-nest polish" below.
  Darts are hand-built, with no anti-aliasing. Re-measured with
  `map_bee_cost_report` (release, 5,000 bees, CPU: build plus egui
  tessellation): dots ~0.57 ms, darts ~0.43 ms, sprites ~0.40 ms. The ~5 ms
  for darts recorded earlier does not reproduce, so they need no speed-up.
- Balance pass on `MATING_RANGE`, `BACKGROUND`, `FERAL`, `DCA_*`.
- Genetics phase 2 is implemented; player balance of rearing costs/delays,
  mating losses and surplus sales remains.

### Overworld map and wild-nest polish — done, owner eye-check pending

Built 2 November 2026 (`94c717e`, `fe9f5d8`, `ae0d532`) after owner
screenshots. Each was checked only in still offscreen renders, or not at all.
None has been seen in motion. Still open:

- **Bee style switches** (`gui/map_bees.rs`): `DART_FROM` 6 and
  `SPRITE_FROM` 16, cross-fading over `DART_BLEND` 1.5 and `SPRITE_BLEND` 4.
  The owner found the old 9/24 hard switches jarring. Tune by eye while
  zooming.
- **Foragers on their flowers**: `map_bees::Patch` reuses the forage scene's
  `forage::work_route`. Flights are bowed (`map_bees::bowed`) and run from
  each box's entrance to the bee's perch on the flower.
- **Drawn density**:
  - The map draws one agent in `MAP_BEE_EVERY` (4) of the player's bees that
    are out of the hive, i.e. one dot per 40 real bees, chosen per bee for
    life by `on_map`.
  - Wild nests draw one per ~300 bees (`wild_forager_count`, capped at
    `WILD_FORAGERS_MAX` 12), so a wild colony looks thinner than a hive of
    the same size. Decide whether to put both on one scale.
  - In a 12-hive render the fliers all but buried the yard. Check a big
    operation in April.
- **Wild and bait-hive map foragers** (`world::wild_trips`):
  - They fly only to explored tiles in bloom, the tiles the map draws
    blossoms on. With none in reach, none are drawn.
  - Each sets out from the nest only on a trip begun in flying weather
    (`WildTrip::launched`), looked up on the game clock no more than
    `WILD_LOOKBACK_TICKS` (60) back. Check the dawn ramp and dusk return at
    1× and 256×.
- **Apiary glyph** (`world::Yard`): painted Langstroth boxes, one per hive up
  to `YARD_ROW` (4), then more rows up to `YARD_MAX` (12). It is painted after
  the bees.
- **Swarm glyph** (`world::draw_swarm`): it replaces the 🐝 emoji. It was
  rendered by a rasterizer that ignored textures, so its small discs showed
  as squares. Check it at real zooms.
- **Forage scene, wild nests** (`forage::wild::flight`): fliers at a hollow or
  bait hive leave the frame and come back from another direction. Bees at a
  hollow leave on the clearing side.
- **Drone hours**: the test map's pinned congregation area now flies only
  11:00–18:00 like any other (the `always` flag is gone), though it keeps its
  drones in every season.
- **Status panel**: now in a `ScrollArea`. Check that it scrolls to the foot
  of a long hive panel.
- **Offscreen renders**: the scratch renderers used for these checks were
  deleted, not committed. To recreate one, run an `egui::Context` with
  `run_ui`, then `tessellate`, then rasterize the triangles to PPM. Call
  `bee::set_sprites(&ctx, true)` and sample the font texture, or sprites and
  small discs come out wrong.

### A lod-dependent relief strength — done, owner eye-check pending

`src/gui/world.rs` used a flat `Relief::new(1.45)` for every `lod > 1`. The
original 1.20/1.45/1.00 table showed no single constant fits. So the matching
strength was then solved for directly: bisect until the mean |shade−1| of the
coarse cells equals the mean over the tiles beneath them. That was done on
Tasmania (seed 42), for lods 2–40, at exaggerations 6, 12, 18 and 24, over a
Central Highlands window and over the whole island.

- **It steps with the pyramid level read, not with lod.** Lods sharing a level
  share a value to within 0.01. At ex 18, Highlands/island: level 0 (lods 2–6)
  1.20/1.29; level 1 (8–12) 1.50/1.70; level 2 (16–24) 2.16/2.38; level 3
  (32–40) 3.4–3.7. The flat 1.45 bit at only 0.44× the close view at lod 32.
- **The exaggeration slider barely matters.** Across 6–24 the best value moves
  by about ±5%, less than the spread between the two windows.

`summary::relief_strength(lod)` now returns `[1.25, 1.6, 2.25, 3.6]` by level.
`coarse_relief_holds_its_bite_at_every_zoom` pins the result: coarse/fine
between 0.90 and 1.08 at lods 2/8/16/32 × ex 6/18/24, within a 0.85–1.15
window. The flat 1.45 fails it (1.18 at lod 2). Still open: the owner should
look at the far zooms, which are now visibly stronger.
