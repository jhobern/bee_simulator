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

Current as of **20 October 2026**.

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
| Balance is deferred | Keep per-class forage defensible, assert the flowering-tile band, and move on. A balancing round happens later as its own exercise |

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

### Finer coastline — approved, not yet started

The Derwent estuary at Bridgewater and Hobart, Macquarie Harbour and Port Davey
are **dry land**. Verified that no available source carries them as areal water:
TASVEG's `OAQ` stops short of all three, and OpenStreetMap calls them sea,
bounded by coastline ways rather than polygons. The cause is Natural Earth's
1:10m coastline, so the fix is the **land** mask, not the water mask — likely OSM
land polygons.

It is a new download and it changes which tiles are land across the whole island,
so it needs its own pass over the regional composition and water bounds. Expect
the inland-water figure to move from its current 3.17%; once the coastline is
right, the 3.5% ceiling can be tightened toward the real 2.26%.

**Check that any replacement source actually carries the features you want.**
Bruny Island's isthmus was assumed to be missing because the bake's cells are
coarser than the spit. That assumption was wrong: rasterising the Natural Earth
land polygons at 14 m — twenty times finer than the bake — still broke Bruny into
two islands, while TASVEG's polygons over the same box at the same resolution
carried the spit whole. Natural Earth's 1:10m generalisation had simply dropped
the feature, long before any cell grid was involved. Expect the same class of
surprise here: resolution is not the only thing a coastline can be missing.

### Hypsometric tint — approved, sequenced after the landscape work

An atlas-style height tint as an alternative to relief shading, selectable from
`Settings` (`src/gui/mod.rs:386`, per-machine render preferences, deliberately
unsaved). Must cover every `Terrain`.

The reason it is worth having: relief shading shows only *slope*, so a high flat
plateau and a low flat plain shade identically — and Tasmania's Central Plateau
is exactly that case.

### Relief exaggeration slider — approved

`EXAGGERATION` in `src/gui/terrain.rs` is a compile-time constant. The owner
wants it dialable without a rebuild. Note that `Relief::shade` clamps at
0.72–1.30, so values much past 20 crush ordinary hillsides against the clamp and
*lose* shape rather than showing more — the slider should not range far beyond
it.

### Re-measure `Relief::new(1.45)`

`src/gui/world.rs:671` passes a shading strength of 1.45 for `lod > 1`. That
constant was compensating for a units bug that has since been fixed, which was
masking it. It may now want dropping toward 1.0. **Unmeasured.**

### Pyramid cold-build spike

Diagnosed from an owner report of a lag spike on the first zoom-out past the
merge threshold, absent on later zooms. `MapSummary::refresh` is called only when
`lod > 1`, so the whole pyramid builds in that one frame; the `BAND_ROWS = 16`
cap applies only to the incremental dirty-row path and the cold build bypasses
it. It should also fire at the turn of each month while zoomed out.
**Unmeasured.**

### Deep water in the forage scene

Owner report, not urgent. Open ocean well away from the coast still draws
lilypads and hills behind it, and foragers will fly there. Both halves want
fixing: the scene should read as open ocean, and deep ocean should not be a valid
forage target. `ground_at` already computes a usable depth signal — the share of
the surrounding 5×5 that is wet, 0 for a creek thread and 1 for mid-bay — so no
new data is needed.

### Moving hives between apiaries

Owner design intent, not scoped. See §2.1 for the decision that already leans on
it.

### A contrast test for `ui/theme.rs::terrain_rgb`

The TUI palette has no equivalent of the GUI's ground-contrast test, so nothing
stops two terrains becoming indistinguishable in the terminal front-end.
