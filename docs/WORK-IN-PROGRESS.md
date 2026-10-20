# Work in progress

`docs/ROADMAP.md` says where the game is going. This file says where it **is** —
what is half-built right now, what was decided and why, and what the next person
(or the next machine) needs in order to pick the work up without re-deriving it.

Everything here is current as of **20 October 2026**, on the branch
`integration/review-fixes`, which is **not pushed**.

A rule that governs this file as much as the code: **nobody working on this
project can see the screen.** "It looks better" is never evidence. Where a number
appears below it was measured, and where something is a guess it says so.

---

## 1. How to resume on another machine

1. Check out `integration/review-fixes`. Its base is `96f0918`.
2. `cargo test --features gui` — see §6 for what the counts should be.
3. Read §3 to find the first unfinished stage, then §4 for the decisions that
   constrain it.

> **Material that is not in this repository.** Some of the reasoning behind S12
> lives outside the tree and will **not** travel with a clone:
>
> | what | where | matters because |
> |---|---|---|
> | S12 Phase A design note, 1,667 lines | `~/Development/scratch/s12-spike/S12-phase-A-design-note.md` | §2.4 holds the per-region vegetation table the composition test asserts against; §2.5 holds the three independent derivations of the 2.26% inland-water figure; §9 holds 21 numbered recommendations (#7 struck) |
> | S12 work-package plan | session state, `files/plans/S12-real-landscape-layers.md` | the amendment at its foot supersedes its body |
> | TASVEG 5.0 shapefile and spike `venv` | `~/Development/scratch/s12-spike/` | 1.78 GB. **Do not re-download it** if the machine already has it |
> | Player save fixtures | session state, `files/save-archive/` | `bee_save.dat` (502 bees, day 52), `bee_save_auto.dat` (2,297 bees, day 73) |
>
> The numbers those documents justify have been copied into the tests and their
> comments, so the suite still binds without them. What would be lost is the
> *provenance* — why a bound is 3.5% and not 4%. If this work is to be resumed
> somewhere else, copy the design note across first.
>
> The `bee_save.json` in the repository root is a stale untracked decoy. Ignore it.

---

## 2. Branch state

Thirteen commits on `96f0918`:

| commit | what |
|---|---|
| `05fd27a` | S13 urban seam — `Terrain::Town`, `UrbanClass`, `urban_at` |
| `ef1eeb2` | elevation changed from a 0..1 fraction to **metres** |
| `fd384dd` | `tools/bake_landscape.py` and the first bake |
| `9360da1` | water split by class; the stage 3 loaders |
| `1b34ba2` | relief shading fix — see §5 |
| `6bcf5c3` | ground ramps widened to sea level; exaggeration 9 → 18 |
| `ac30d71` | trunk rivers out of the water mask — see §5 |
| `fa29548` | **terrain cut from TASVEG instead of Perlin noise** |
| `4d8027c` | apiary placement inverted to a denylist — see §4 |
| `01f5f5b` | lapse rate, referenced to each station's own elevation |
| `307bd78` | flora menus keyed off `VegClass` |
| `7680ca2` | lapse rate switched to Tasmania's measured −6.19 °C/km |
| `f62adf7` | **towns cut from TASVEG**, so cities stop being grey discs |

One untracked directory, `.scratch/` (190 MB), is neither committed nor ignored.
It should be removed or added to `.gitignore`.

---

## 3. S12 — real landscape layers

The work package that replaces invented geography with the real island.
Vegetation from TASVEG 5.0, elevation from Copernicus GLO-90.

**Done:** elevation in metres · the bake pipeline · loaders and the `veg` /
`drinkable` / `elevation` fields on `Tile` · terrain from vegetation ·
`Terrain::Moor` · water split by class · station-referenced lapse rate ·
`flora_menu(VegClass, Region)` · urban land from TASVEG.

**Remaining:**

- **Attributions, and `SAVE_VERSION`.** See §4.3 — this is a licence-compliance
  gap, not a nicety.
- **The test map.** `TEST_TERRAINS` covers neither `Town` nor `Moor`; they go at
  free indices 5–6, with Water staying at index 3 because other tests depend on
  it. The guard test near `src/sim/world.rs:2363` is vacuous and must be made to
  bind over an exhaustive `Terrain::ALL`.
- **Bruny Island's isthmus.** See §5.
- **The golden flora hashes** at `src/sim/world.rs:2214` and `:3156` are restated
  once, at the end, with a comment recording why they moved.
- **The final measurements:** `worldgen_timing` (budget ≤ ~365 ms; the Phase A
  projection was ~279 ms, *below* the 303.8 ms baseline, because the water fix
  pays for both new layers), memory (≤ ~62.7 MiB), `size_of::<Tile>() == 8`, and
  that the player's saves still load and play.

### 3.1 Constraints that still bind

- **Elevation must never drive a terrain class.** 65.7% of land above 600 m is
  forest, while Highland treeless vegetation is already 99.9% above 600 m.
  Vegetation encodes "alpine"; elevation does not encode "treeless".
- **S13's invariant:** pass 2 matches on the *base* terrain and never on
  `Terrain::Town`, and the urban overlay applies only to `Grass | Meadow | Hill`.
  `World::site_plants` and pass 2 derive `want_tree` from different sources which
  must agree. Breaking this produces no compile error.
- **The pass-2 RNG draw-order rule is lifted for S12 only.** Terrain moves on
  nearly every tile, so no draw-order discipline could have preserved
  `flora_sites`. `MAP-1`, `MAP-2` and `G15` are still bound by it.
- **Balance is deferred.** Much of modified land becoming clover is fine. Keep
  per-class forage defensible, assert the flowering-tile band, and move on.

---

## 4. Decisions already made

These are settled. Re-opening one costs more than honouring it.

### 4.1 Rulings from the owner

| ruling | consequence |
|---|---|
| Old saves are nice-to-have, not a requirement | `SAVE_VERSION` is bumped and **no migration machinery is built**. Forage levels in old saves are dropped |
| Save-scumming to refill flowers is not a concern | No guard against it |
| Full hex-native elevation at 16 m steps | Bundle 2.52 → 3.68 MB (+46.3%), accepted |
| **Render settings must never be load-bearing for interaction** | Killed the "vertical offset + side walls" relief option, because it would have made some tiles unclickable unless a render setting was changed |
| An apiary may stand anywhere that is not open water | See 4.2 |
| Hives will become movable between apiaries | Not yet scoped. Load-bearing for 4.2 |
| Bruny's isthmus gets a **named special case**, not a general rule | See §5 |
| The finer coastline **is** worth pursuing | See §7 |
| The hypsometric tint comes **after** S12 | Avoids rework against a terrain set and palette that S12 moves |

### 4.2 Apiary placement

`apiary_can_stand_on(terrain)` is a **denylist** — everything except
`Terrain::Water`. It used to be an allowlist of `Grass | Meadow | Forest | Town`,
written in August when `Hill` was 0.5% of the map and excluding it cost nothing.
Nobody recorded a reason.

Two things made that untenable: S12 takes `Hill` to roughly **21%** of land, and
`Terrain::Moor` would have been excluded **by omission from a `matches!` arm**
rather than by any decision.

The rationale for opening it up, in the owner's framing: a hive forages a 12-hex
disc, so the centre tile's terrain is a crude proxy for forage quality that the
simulation judges far better. Buttongrass moor really is a forage desert — sedges
are wind-pollinated — but a moor tile with scrub in reach is a sound yard. And
because hives will become movable (4.1), a poor site costs the $250 site fee but
does not strand the bees: **the mistake is cheap and reversible by design, so
there is nothing to protect the player from.**

The predicate is deliberately written as an exclusion so that a future terrain
defaults to *buildable* and the exclusion is what has to be justified. Three
tests sweep `Terrain::ALL` to stop the omission recurring.

### 4.3 Data attribution — verified against the licence text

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

**Placement is settled: an About dialog the player can open is sufficient, in
both front-ends. Do not build a splash screen.** Article 6(a) requires informing
the *General Public*, so a Rust doc comment does not discharge it — but the
GLO-90 section contains **no** prominence language, whereas the GLO-30 licence in
the same document demands its credit be "conspicuously displayed". The drafters
used that wording where they meant it. ODbL §4.3's "manner customary for the
medium" and CC BY's "reasonable manner" agree.

---

## 5. Defects found and fixed, with the measurement that found them

Recorded because each was invisible to inspection and only a measurement caught
it.

- **Relief shading was 1600× too weak when zoomed out** (`1b34ba2`).
  `MapSummary::slope` returned the pyramid's elevation byte as a bare 0..1
  fraction while `Relief` expects **metres**. Stage 1's units change had updated
  the pyramid's writer and missed its reader. The owner's report — "all of the
  height map information goes away at a fairly low level of zoom" — was exactly
  this. A regression test now ramps a known 4 m/tile gradient and checks lod
  2/4/8/16; it was confirmed to fail without the fix.
- **Trunk rivers were flooding the island** (`ac30d71`). An earlier fix put the
  river centrelines in the water mask; stroked one cell wide and dilated two
  either side so centre-sampling could see them, that drew every river in the
  state 435 m across and put **7.35%** of land under open water against a real
  2.26%. The lines bought exactly one estuary — the Tamar — which TASVEG's `OAQ`
  already carries alone. Inland water is now **3.172%** of 2,633,438 land hexes.
- **The ground ramps started above sea level** (`6bcf5c3`) — 480 m for pasture
  and town, 560 m for forest, 1,120 m for hill. Below those the colour did not
  move at all, and below those is where the island is lived in. Relief shading
  could not have compensated even in principle, because shading shows *slope*: a
  high plateau and a low plain shade alike.

### 5.1 Bruny Island's isthmus — in progress

North and South Bruny render as **two separate islands**. Confirmed by
flood-filling `tasmania_mask.bin.zlib`: South Bruny is 18,523 cells, North Bruny
7,042, and they do not touch.

The mask's cells are **87 m east–west by 173 m north–south**. The Neck is a
roughly 5 km sand spit only 100–300 m wide along its *entire* length — narrower
than one cell nearly everywhere — so the rasteriser drops the whole spit, leaving
about 4 km of open water. The game grid is coarser still, at 170 m hexes sampled
at their centres, so **no finer source alone can fix this**: at this scale the
feature is genuinely sub-cell.

The fix is a one-hex-wide land bridge, added in the bake, as a **named special
case for this landmark only**. The owner explicitly declined a general
thin-feature rule. The acceptance test flood-fills the generated grid from Dennes
Point and asserts Adventure Bay is reachable over land, so it tests "one island"
rather than "this tile is land".

---

## 6. Verification notes

- Baseline before S12 finished: **350 passed / 2 failed / 23 ignored** on the lib
  target, the two failures being the golden flora hashes awaiting restatement.
- Clippy baseline is **19 warnings** (17 `manual_slice_fill`, 1 `collapsible_if`,
  1 `needless_range_loop`), all in `(lib test)`. **A second `cargo clippy` run
  reuses its cache and under-reports — `touch src/lib.rs` first.**
- Ground-palette contrast bars are **ΔE₀₀ ≥ 10 normal, ≥ 6 protan/deutan**,
  asserted at equal elevation with each tile's jitter swept independently. The
  binding pair is Grass/Hill at **7.2** under deuteranopia; the tightest normal
  pair is Hill/Town at **11.9**. Cross-elevation comparison is deliberately
  excluded — it is a picture the map cannot draw.
- **Never relax a bound to make a test pass.** The inland-water ceiling exists
  because an aggregate percentage test once passed while three major estuaries
  had vanished from the map; a percentage cannot tell you *which* water it
  counted. That is why
  `the_rivers_and_lakes_a_tasmanian_could_name_are_all_on_the_map` asserts on
  named bodies.

---

## 7. Backlog

Ordered by what is most worth doing next.

| item | state |
|---|---|
| **Finer coastline** | **Approved by the owner.** The Derwent estuary at Bridgewater and Hobart, Macquarie Harbour and Port Davey are dry land. Verified that no available source carries them as areal water: TASVEG's `OAQ` stops short, and OSM calls them sea, bounded by coastline ways rather than polygons. The cause is Natural Earth's 1:10m coastline, so the fix is the **land** mask, not the water mask — likely OSM land polygons. A new download, and it changes which tiles are land island-wide. **Must not run concurrently with S12.** Expect the inland-water figure to move; the ceiling could then be tightened from 3.5% toward the real 2.26% |
| **Hypsometric tint** | Approved; sequenced after S12. An atlas-style height tint as an alternative to relief shading, selectable from `Settings` (`src/gui/mod.rs:386`). Must cover every `Terrain`, `Moor` included |
| **Relief exaggeration slider** | Approved. `EXAGGERATION` is a compile-time constant. `Relief::shade` clamps at 0.72–1.30, so values much past 20 crush ordinary hillsides against the clamp and *lose* shape — the slider should not range far beyond it |
| **Re-measure `Relief::new(1.45)`** | `src/gui/world.rs:671`. That strength was compensating for the units bug fixed in `1b34ba2`, which masked it. It may now want dropping toward 1.0. Unmeasured |
| **Pyramid cold-build spike** | Diagnosed from an owner report of a lag spike on the first zoom-out, absent on later zooms. `MapSummary::refresh` is called only when `lod > 1`, so the whole pyramid builds in that one frame; the `BAND_ROWS = 16` cap applies only to the incremental dirty-row path and the cold build bypasses it. It should also fire at the turn of each month while zoomed out. Unmeasured |
| **Deep water in the forage scene** | Owner report, not urgent. Open ocean away from the coast still draws lilypads and hills behind it, and foragers will fly there. `ground_at` already computes a usable depth signal — the share of the surrounding 5×5 that is wet — so no new data is needed |
| **Moving hives between apiaries** | Owner design intent, not scoped. See 4.2 for why it matters to a decision already taken |
| **A contrast test for `ui/theme.rs::terrain_rgb`** | The TUI palette has no equivalent of the GUI's contrast test |
| **`.scratch/`** | 190 MB, untracked and un-ignored |
