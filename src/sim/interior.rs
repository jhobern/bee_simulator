use crate::sim::scale::real_days_const;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Cell grid dimensions for a single frame.
pub const FRAME_COLS: usize = 40;
/// Cell rows in a full-depth (brood / standard) box's frames.
pub const FRAME_ROWS: usize = 14;
/// Cell rows in a shallow (half-height) box's frames.
pub const FRAME_ROWS_SHALLOW: usize = 7;
/// Frames in one Langstroth box.
pub const FRAMES_PER_BOX: usize = 8;
/// The colony starts with a single brood box.
pub const NUM_FRAMES: usize = FRAMES_PER_BOX;
/// The player can stack up to this many boxes on the hive.
pub const MAX_BOXES: usize = 4;

/// A box is either full-depth (brood or standard super) or shallow (a
/// half-height super): the shallow box holds half the comb and, having less
/// airspace, costs the colony less honey to keep warm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoxKind {
    Deep,
    Shallow,
}

impl BoxKind {
    /// Cell rows in each of this box's frames.
    pub fn rows(self) -> usize {
        match self {
            BoxKind::Deep => FRAME_ROWS,
            BoxKind::Shallow => FRAME_ROWS_SHALLOW,
        }
    }
    /// On-screen height (terminal rows) of this box in the stacked side-view.
    pub fn render_h(self) -> u16 {
        match self {
            BoxKind::Deep => 8,
            BoxKind::Shallow => 4,
        }
    }
    /// Relative amount of airspace to heat compared to a full-depth box.
    pub fn heat(self) -> f32 {
        match self {
            BoxKind::Deep => 1.0,
            BoxKind::Shallow => 0.5,
        }
    }
}

/// The material a box, floor or lid is made from. Woodenware is sold in a few
/// price tiers; a better-insulating material loses less heat, so the colony
/// burns less honey holding the brood nest warm. The `insulation` factor scales
/// the heat the component leaks or the airspace it costs to warm — **lower is
/// warmer** (Poly holds heat best), so a Poly hive needs less winter stores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Material {
    #[default]
    Pine,
    Cedar,
    Poly,
}

impl Material {
    /// Every tier, cheapest (and least insulating) first.
    pub const ALL: [Material; 3] = [Material::Pine, Material::Cedar, Material::Poly];

    /// Relative heat-loss factor: 1.0 = plain pine, lower = better insulated.
    /// Poly hives (e.g. HiveIQ) really do insulate roughly 6–7× better than a
    /// bare pine box, so Poly leaks only about a seventh of the heat.
    pub fn insulation(self) -> f32 {
        match self {
            Material::Pine => 1.00,
            Material::Cedar => 0.80,
            Material::Poly => 0.15,
        }
    }

    /// Position in the price/insulation ladder (0 = cheapest).
    pub fn tier(self) -> usize {
        match self {
            Material::Pine => 0,
            Material::Cedar => 1,
            Material::Poly => 2,
        }
    }

    /// The material for a ladder position, clamped to the top tier.
    pub fn from_tier(t: usize) -> Material {
        Material::ALL[t.min(Material::ALL.len() - 1)]
    }

    /// Human-readable material name for panels and menus.
    pub fn name(self) -> &'static str {
        match self {
            Material::Pine => "Pine",
            Material::Cedar => "Cedar",
            Material::Poly => "Poly",
        }
    }
}

/// How far below the frame (in cell rows) the entrance/landing approach sits.
/// Bees fly this whole distance in/out, so a taller approach shows the traffic.
pub const ENTRANCE_DEPTH: f32 = 4.0;

// Frames are specialised by the colony the way real bees organise a box:
// brood in the warm centre, a band of pollen either side, honey/nectar at the
// flanks.
pub const BROOD_FRAMES: [usize; 2] = [3, 4];
pub const POLLEN_FRAMES: [usize; 2] = [2, 5];
pub const HONEY_FRAMES: [usize; 4] = [0, 1, 6, 7];

/// What the colony prefers to keep on a given frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameRole {
    Brood,
    Pollen,
    Honey,
}

/// The role of frame index `fi`. The bottom box (frames 0..FRAMES_PER_BOX) is
/// the brood nest laid out brood/pollen/honey; every box stacked above it is a
/// honey super used purely for stores.
pub fn frame_role(fi: usize) -> FrameRole {
    if fi >= FRAMES_PER_BOX {
        return FrameRole::Honey;
    }
    if BROOD_FRAMES.contains(&fi) {
        FrameRole::Brood
    } else if POLLEN_FRAMES.contains(&fi) {
        FrameRole::Pollen
    } else {
        FrameRole::Honey
    }
}

pub fn is_brood_frame(fi: usize) -> bool {
    frame_role(fi) == FrameRole::Brood
}
pub fn is_pollen_frame(fi: usize) -> bool {
    frame_role(fi) == FrameRole::Pollen
}
pub fn is_honey_frame(fi: usize) -> bool {
    frame_role(fi) == FrameRole::Honey
}

/// Which box (0-based) a frame index belongs to.
pub fn frame_box(fi: usize) -> usize {
    fi / FRAMES_PER_BOX
}

// --- brood development -----------------------------------------------------
//
// Every stage is stated in **real days** and converted to ticks through
// `scale::real_days_const`, so the brood and the calendar keep the same time.
// Before S2 these were hand-picked round numbers (1800 / 3200 / 5000) under a
// comment claiming "1000 ticks = 1 day" — it was 2000, and the three together
// made a worker 5 game-days, i.e. 38 real days from egg to emergence.
//
// Source for all three castes: Winston, M. L. (1987), *The Biology of the
// Honey Bee*, ch. 4, which gives the standard developmental timetable
// (worker 3 + 6 + 12 = 21 days; drone 3 + 6.5 + 14.5 = 24; queen
// 3 + 5.5 + 7.5 = 16). Cited from the work package; I have not held the book
// myself, but the figures are the ones every apiculture text repeats.

/// Days a worker egg stands before it hatches.
pub const WORKER_EGG_DAYS: f32 = 3.0;
/// Days a worker spends as an open, feeding larva.
pub const WORKER_LARVA_DAYS: f32 = 6.0;
/// Days a worker spends sealed under a capping as a prepupa and pupa.
pub const WORKER_CAPPED_DAYS: f32 = 12.0;
/// Egg to emergence for a worker — 21 days.
pub const WORKER_BROOD_DAYS: f32 = WORKER_EGG_DAYS + WORKER_LARVA_DAYS + WORKER_CAPPED_DAYS;

pub const EGG_TICKS: u32 = real_days_const(WORKER_EGG_DAYS) as u32;
pub const LARVA_TICKS: u32 = real_days_const(WORKER_LARVA_DAYS) as u32;
pub const CAPPED_TICKS: u32 = real_days_const(WORKER_CAPPED_DAYS) as u32;

/// Drone development — 24 days, three longer than a worker.
///
/// Defined now so S4 (drones) inherits the same time scale rather than picking
/// fresh numbers; **nothing uses these yet**.
pub const DRONE_EGG_TICKS: u32 = real_days_const(3.0) as u32;
pub const DRONE_LARVA_TICKS: u32 = real_days_const(6.5) as u32;
pub const DRONE_CAPPED_TICKS: u32 = real_days_const(14.5) as u32;

/// Queen development — 16 days, the shortest of the three, which is why a
/// colony can replace a lost queen faster than it can replace a worker.
///
/// Defined now for S3 (queen events); **nothing uses these yet**.
pub const QUEEN_EGG_TICKS: u32 = real_days_const(3.0) as u32;
pub const QUEEN_LARVA_TICKS: u32 = real_days_const(5.5) as u32;
pub const QUEEN_CAPPED_TICKS: u32 = real_days_const(7.5) as u32;

/// The contents of a single comb cell. `Copy` so frames are cheap to mutate.
/// How many units of stores a single comb cell holds when full. Cells fill
/// toward this cap one unit at a time and empty the same way, so a mature
/// colony packs the same box far denser than one unit per cell — which lets the
/// hive carry a much larger population's worth of honey without needing an
/// impractical tower of boxes. A partly-worked cell also carries a fractional
/// load the renderer can shade.
pub const CELL_UNITS: f32 = 6.0;

/// Units of pollen a single cell holds when packed full.
///
/// Pollen is not poured in like nectar: a forager parks over the cell, kicks
/// her two loads off her legs and a house bee rams them down with her head,
/// then the next load is rammed on top of that. A cell takes many loads before
/// it is full, which is why a pollen band builds slowly and solidly rather than
/// one cell appearing finished per returning forager. Held as a multiple of
/// [`CELL_UNITS`] so a pollen cell is worth several cells of open stores, and
/// the economy's unit book-keeping (a load is still a load) is untouched.
pub const POLLEN_CELL_UNITS: f32 = 24.0;

// `f32` payloads mean `Cell` can't be `Eq`/`Hash`; nothing keys a map on it, so
// `PartialEq` (for the odd direct comparison and tests) is all we need.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Cell {
    /// No comb drawn here yet.
    Bare,
    /// Empty drawn comb, ready to receive stores or an egg.
    Comb,
    /// Ripened honey, still open — the `f32` is how many units the cell holds.
    /// Bees seal these under wax a little after ripening them, so a fresh cell
    /// glistens for a while before it is capped.
    Honey(f32),
    /// Ripened honey sealed under a wax capping.
    CappedHoney(f32),
    /// Fresh, uncapped nectar — the `f32` is how many units the cell holds.
    Nectar(f32),
    /// Stored pollen, loose as the foragers left it — the `f32` is how many
    /// units the cell holds. Rammed down but not yet cured, so it is still
    /// perishable and the bees have to work it before it keeps.
    Pollen(f32),
    Egg {
        age: u32,
    },
    Larva {
        age: u32,
    },
    Capped {
        age: u32,
    },
    /// Sugar syrup the beekeeper fed, stored as the colony's own food. Bees eat
    /// it like any open store, but it never ripens into honey and the
    /// extractor leaves it behind, so feeding can't come back out as crop.
    /// Kept last so saves written before it existed still decode.
    Syrup(f32),
    /// Bee bread: a packed pollen cell the house bees have glazed with honey
    /// and left to ferment. The lactic cure is what makes pollen keep through
    /// a winter and what makes it digestible to a nurse bee, so this — not the
    /// raw pollen beside it — is the colony's real brood food. Added after
    /// `Syrup` for the same reason: new variants go on the end so older saves
    /// still decode.
    BeeBread(f32),
}

impl Cell {
    pub fn is_comb(self) -> bool {
        matches!(self, Cell::Comb)
    }
    pub fn is_bare(self) -> bool {
        matches!(self, Cell::Bare)
    }
    pub fn is_brood(self) -> bool {
        matches!(
            self,
            Cell::Egg { .. } | Cell::Larva { .. } | Cell::Capped { .. }
        )
    }
    pub fn is_honey(self) -> bool {
        matches!(self, Cell::Honey(_) | Cell::CappedHoney(_))
    }
    /// Honey that has been sealed under a wax capping.
    pub fn is_capped_honey(self) -> bool {
        matches!(self, Cell::CappedHoney(_))
    }
    pub fn is_nectar(self) -> bool {
        matches!(self, Cell::Nectar(_))
    }
    pub fn is_pollen(self) -> bool {
        matches!(self, Cell::Pollen(_))
    }
    /// Cured, fermented pollen — brood food proper.
    pub fn is_bee_bread(self) -> bool {
        matches!(self, Cell::BeeBread(_))
    }
    /// Either form of stored pollen, raw or cured. What the nest's pollen band
    /// is made of, and what the panels tally as "pollen".
    pub fn is_pollen_store(self) -> bool {
        matches!(self, Cell::Pollen(_) | Cell::BeeBread(_))
    }
    pub fn is_syrup(self) -> bool {
        matches!(self, Cell::Syrup(_))
    }
    /// A store cell (honey / nectar / pollen), whatever its fill level.
    pub fn is_store(self) -> bool {
        matches!(
            self,
            Cell::Honey(_)
                | Cell::CappedHoney(_)
                | Cell::Nectar(_)
                | Cell::Pollen(_)
                | Cell::BeeBread(_)
                | Cell::Syrup(_)
        )
    }
    /// Units of stores this cell holds (0 for non-store cells).
    pub fn amount(self) -> f32 {
        match self {
            Cell::Honey(a)
            | Cell::CappedHoney(a)
            | Cell::Nectar(a)
            | Cell::Pollen(a)
            | Cell::BeeBread(a)
            | Cell::Syrup(a) => a,
            _ => 0.0,
        }
    }
    /// Units this cell holds when full. Pollen packs far denser than an open
    /// store does, so a pollen cell takes several loads to fill where a nectar
    /// cell takes one.
    pub fn capacity(self) -> f32 {
        match self {
            Cell::Pollen(_) | Cell::BeeBread(_) => POLLEN_CELL_UNITS,
            _ => CELL_UNITS,
        }
    }
    /// How full a store cell is, 0..=1 (0 for non-store cells). Drives the
    /// renderer's fill shading.
    pub fn fill_frac(self) -> f32 {
        (self.amount() / self.capacity()).clamp(0.0, 1.0)
    }
    /// A stable discriminant that ignores brood `age` and store fill level, so
    /// cells can be compared for a *category* change (e.g. Bare→Comb,
    /// Larva→Capped, Comb→Nectar) without a mere ageing tick or a cell topping
    /// up by a unit counting as a change.
    pub fn category(self) -> u8 {
        match self {
            Cell::Bare => 0,
            Cell::Comb => 1,
            Cell::Honey(_) => 2,
            Cell::Nectar(_) => 3,
            Cell::Pollen(_) => 4,
            Cell::Egg { .. } => 5,
            Cell::Larva { .. } => 6,
            Cell::Capped { .. } => 7,
            Cell::CappedHoney(_) => 8,
            Cell::Syrup(_) => 9,
            Cell::BeeBread(_) => 10,
        }
    }
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Cell::Bare => "bare",
            Cell::Comb => "empty comb",
            Cell::Honey(_) => "ripe honey",
            Cell::CappedHoney(_) => "capped honey",
            Cell::Nectar(_) => "open nectar",
            Cell::Pollen(_) => "pollen",
            Cell::BeeBread(_) => "bee bread",
            Cell::Egg { .. } => "egg",
            Cell::Larva { .. } => "larva",
            Cell::Capped { .. } => "capped brood",
            Cell::Syrup(_) => "syrup",
        }
    }
}

// --- derived comb index -------------------------------------------------
//
// Everything from here to the end of [`FrameBits`] is **derived state**: a
// mirror of `Frame::cells` that lets the colony find the cell it wants without
// reading every cell of every frame. None of it is saved; it is rebuilt from
// the cells by [`Frame::rebuild_bits`] (which `Hive::recount` calls for every
// frame, including straight after a save is loaded).
//
// **If you add a cell kind or a new "find me a cell like this" search, read
// this first.** The rules are:
//
// 1. Every predicate a search needs gets a *bit plane* here, a constant
//    `P_…` below, and a line in [`plane_mask`]. `plane_mask` is the single
//    place that decides which planes a cell belongs to, so a new variant that
//    is forgotten there simply never turns up in any search — silently.
// 2. Bits only ever change in [`Frame::set_at`]. Writing `frame.cells[i]`
//    directly leaves the planes stale; if you must (tests and save fix-ups
//    do), call [`Frame::rebuild_bits`] or `Hive::recount` afterwards.
// 3. A plane whose membership depends on a *fill level* (the `PARTIAL_`,
//    `RIPE_`, `CAP_READY`, `CURE_READY` planes) must enter and leave at
//    exactly the threshold the consuming pass uses. The thresholds live in
//    `plane_mask` and nowhere else.

/// Bare foundation: no comb drawn yet.
pub const P_BARE: usize = 0;
/// Drawn but empty comb — what a store or an egg can be put into.
pub const P_COMB: usize = 1;
pub const P_EGG: usize = 2;
pub const P_LARVA: usize = 3;
pub const P_CAPPED: usize = 4;
/// Ripe honey, open or capped.
pub const P_HONEY: usize = 5;
pub const P_NECTAR: usize = 6;
pub const P_SYRUP: usize = 7;
/// Raw (uncured) stored pollen.
pub const P_POLLEN_RAW: usize = 8;
pub const P_BREAD: usize = 9;
/// Raw pollen with room for another load (`amount < POLLEN_CELL_UNITS`).
pub const P_PARTIAL_POLLEN: usize = 10;
/// Nectar with room for another unit (`amount < CELL_UNITS`).
pub const P_PARTIAL_NECTAR: usize = 11;
/// Syrup with room for another unit (`amount < CELL_UNITS`).
pub const P_PARTIAL_SYRUP: usize = 12;
/// Nectar filled to within half a unit of full — `Hive::ripen`'s candidates.
pub const P_RIPE_NECTAR: usize = 13;
/// Open honey filled to within half a unit of full — `Hive::cap_honey`'s.
pub const P_CAP_READY: usize = 14;
/// Raw pollen rammed to within half a unit of full — `Hive::cure_bee_bread`'s.
pub const P_CURE_READY: usize = 15;
/// How many planes [`FrameBits`] carries.
pub const PLANES: usize = 16;

/// The three brood planes, for searches that want developing brood of any age.
/// **A new brood kind (drone brood, queen cells) belongs in this list.**
pub const BROOD_PLANES: [usize; 3] = [P_EGG, P_LARVA, P_CAPPED];

/// Which bit planes `c` belongs to, as a bitmask over the `P_…` constants.
///
/// The one place cell contents are translated into search predicates. A cell
/// kind that is missing here is invisible to every search in `hive.rs`.
pub fn plane_mask(c: Cell) -> u32 {
    match c {
        Cell::Bare => 1 << P_BARE,
        Cell::Comb => 1 << P_COMB,
        Cell::Egg { .. } => 1 << P_EGG,
        Cell::Larva { .. } => 1 << P_LARVA,
        Cell::Capped { .. } => 1 << P_CAPPED,
        Cell::Honey(a) => {
            let mut m = 1 << P_HONEY;
            if a >= CELL_UNITS - 0.5 {
                m |= 1 << P_CAP_READY;
            }
            m
        }
        // Already sealed, so never a capping candidate.
        Cell::CappedHoney(_) => 1 << P_HONEY,
        Cell::Nectar(a) => {
            let mut m = 1 << P_NECTAR;
            if a < CELL_UNITS {
                m |= 1 << P_PARTIAL_NECTAR;
            }
            if a >= CELL_UNITS - 0.5 {
                m |= 1 << P_RIPE_NECTAR;
            }
            m
        }
        Cell::Syrup(a) => {
            let mut m = 1 << P_SYRUP;
            if a < CELL_UNITS {
                m |= 1 << P_PARTIAL_SYRUP;
            }
            m
        }
        Cell::Pollen(a) => {
            let mut m = 1 << P_POLLEN_RAW;
            if a < POLLEN_CELL_UNITS {
                m |= 1 << P_PARTIAL_POLLEN;
            }
            if a >= POLLEN_CELL_UNITS - 0.5 {
                m |= 1 << P_CURE_READY;
            }
            m
        }
        // Cured: nothing tops it up and nothing cures it again.
        Cell::BeeBread(_) => 1 << P_BREAD,
    }
}

/// A frame's cells listed centre-outward, precomputed once per frame shape.
///
/// Several of the colony's searches want "the cell nearest (or furthest from)
/// the middle of the frame that is X". The distance they measure is a pure
/// function of the frame's geometry, so the ranking can be computed once and
/// shared by every frame of that shape rather than recomputed per cell per
/// unit stored.
///
/// `dist2` is `dx² + dy²` with `dx = x - cols/2` and `dy = (y - rows/2) * 2`,
/// matching `Hive::frame_center` and the vertical doubling used everywhere
/// else (comb cells are about twice as tall as they are wide). All of those
/// terms are exact in `f32` at this scale — `dx`, `dy` and the cross-frame
/// offset are all multiples of ½ and the sums stay well under 2²⁴ — so a
/// ranking by `dist2` orders cells identically to a ranking by the full
/// `Hive::nest_dist`, with no rounding to disagree about.
///
/// Ties are broken by cell index, i.e. row-major `(y, x)` order, because that
/// is the order the scans this replaces visited cells in and they kept the
/// *first* cell of an equal-distance group.
#[derive(Debug)]
pub struct CellOrder {
    /// Position in the ranking → cell index.
    pub cells: Vec<u16>,
    /// Cell index → position in the ranking.
    pub rank: Vec<u16>,
    /// Position → that cell's `dx² + dy²`, non-decreasing.
    pub dist2: Vec<f32>,
    /// Position → the first position of its run of equal `dist2`. Lets a
    /// furthest-first search find the *first* cell (in `(y, x)` order) of the
    /// outermost occupied ring, which is what a reverse scan would have found.
    pub group_start: Vec<u16>,
    /// The smallest `dy²` any row of this shape can have — a floor used to
    /// skip whole frames in `Hive::take_food_centre`.
    pub min_row_term: f32,
}

fn build_order(n: usize) -> CellOrder {
    let rows = n / FRAME_COLS;
    let cx = FRAME_COLS as f32 / 2.0;
    let cy = rows as f32 / 2.0;
    let d2 = |ci: usize| {
        let dx = (ci % FRAME_COLS) as f32 - cx;
        let dy = ((ci / FRAME_COLS) as f32 - cy) * 2.0;
        dx * dx + dy * dy
    };
    let mut cells: Vec<u16> = (0..n as u16).collect();
    cells.sort_by(|&a, &b| d2(a as usize).total_cmp(&d2(b as usize)).then(a.cmp(&b)));
    let dist2: Vec<f32> = cells.iter().map(|&ci| d2(ci as usize)).collect();
    let mut rank = vec![0u16; n];
    for (pos, &ci) in cells.iter().enumerate() {
        rank[ci as usize] = pos as u16;
    }
    let mut group_start = vec![0u16; n];
    let mut start = 0usize;
    for pos in 0..n {
        if dist2[pos] != dist2[start] {
            start = pos;
        }
        group_start[pos] = start as u16;
    }
    let min_row_term = (0..rows)
        .map(|y| {
            let dy = (y as f32 - cy) * 2.0;
            dy * dy
        })
        .fold(f32::INFINITY, f32::min);
    CellOrder {
        cells,
        rank,
        dist2,
        group_start,
        min_row_term: if min_row_term.is_finite() {
            min_row_term
        } else {
            0.0
        },
    }
}

static DEEP_ORDER: OnceLock<CellOrder> = OnceLock::new();
static SHALLOW_ORDER: OnceLock<CellOrder> = OnceLock::new();
#[allow(clippy::type_complexity)]
static ODD_ORDERS: OnceLock<Mutex<HashMap<usize, &'static CellOrder>>> = OnceLock::new();

/// The centre-outward ranking for a frame of `n` cells, built once and shared.
///
/// The two shapes the game actually stacks (deep and shallow) get a lock-free
/// `OnceLock` each; anything else — only reachable from tests and from a save
/// whose frames have yet to be normalised — falls back to a small map.
pub fn cell_order(n: usize) -> &'static CellOrder {
    if n == FRAME_ROWS * FRAME_COLS {
        return DEEP_ORDER.get_or_init(|| build_order(n));
    }
    if n == FRAME_ROWS_SHALLOW * FRAME_COLS {
        return SHALLOW_ORDER.get_or_init(|| build_order(n));
    }
    let map = ODD_ORDERS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().expect("cell order cache poisoned");
    guard
        .entry(n)
        .or_insert_with(|| Box::leak(Box::new(build_order(n))))
}

/// Bit planes mirroring one frame's cells, in two orderings.
///
/// Each plane appears twice: once indexed by cell index (row-major `(y, x)`,
/// the order the old whole-frame scans walked in) and once indexed by position
/// in the frame's [`CellOrder`] (centre-outward). A search walks whichever
/// space matches the order it has to preserve, and skips 64 cells at a time
/// wherever the plane's word is zero.
///
/// **Derived state — never saved.** See the invariants at the top of this
/// section before adding a plane.
#[derive(Clone, Debug, Default)]
pub struct FrameBits {
    len: usize,
    words: usize,
    /// `PLANES` cell-indexed planes followed by `PLANES` rank-indexed ones,
    /// each `words` long.
    bits: Vec<u64>,
    order: Option<&'static CellOrder>,
}

/// Offset of the rank-indexed half of `bits`, in planes.
const RANK_BASE: usize = PLANES;

impl FrameBits {
    /// Has nothing been built yet? True of a frame that has just come off the
    /// wire, since the planes are `#[serde(skip)]`.
    pub fn is_empty(&self) -> bool {
        self.bits.is_empty()
    }

    /// Do two frames' planes hold exactly the same bits? Used by the tests to
    /// check the incrementally maintained planes against a fresh rebuild.
    pub fn same_bits(&self, other: &FrameBits) -> bool {
        self.len == other.len && self.bits == other.bits
    }

    fn build(cells: &[Cell]) -> FrameBits {
        let len = cells.len();
        let words = len.div_ceil(64);
        let order = cell_order(len);
        let mut b = FrameBits {
            len,
            words,
            bits: vec![0; 2 * PLANES * words],
            order: Some(order),
        };
        for (ci, &c) in cells.iter().enumerate() {
            b.add(ci, order.rank[ci] as usize, plane_mask(c));
        }
        b
    }

    #[inline]
    fn add(&mut self, ci: usize, rank: usize, mask: u32) {
        let mut m = mask;
        while m != 0 {
            let p = m.trailing_zeros() as usize;
            m &= m - 1;
            self.bits[p * self.words + ci / 64] |= 1 << (ci % 64);
            self.bits[(RANK_BASE + p) * self.words + rank / 64] |= 1 << (rank % 64);
        }
    }

    #[inline]
    fn remove(&mut self, ci: usize, rank: usize, mask: u32) {
        let mut m = mask;
        while m != 0 {
            let p = m.trailing_zeros() as usize;
            m &= m - 1;
            self.bits[p * self.words + ci / 64] &= !(1 << (ci % 64));
            self.bits[(RANK_BASE + p) * self.words + rank / 64] &= !(1 << (rank % 64));
        }
    }

    /// Move cell `ci` from `old` to `new`, touching only the planes that differ.
    #[inline]
    fn update(&mut self, ci: usize, old: Cell, new: Cell) {
        let Some(order) = self.order else { return };
        let rank = order.rank[ci] as usize;
        let (a, b) = (plane_mask(old), plane_mask(new));
        self.remove(ci, rank, a & !b);
        self.add(ci, rank, b & !a);
    }

    /// The ranking this frame's planes are indexed by, if it has been built.
    pub fn order(&self) -> Option<&'static CellOrder> {
        self.order
    }

    #[inline]
    fn word(&self, planes: &[usize], base: usize, w: usize) -> u64 {
        let mut v = 0u64;
        for &p in planes {
            v |= self.bits[(base + p) * self.words + w];
        }
        v
    }

    /// Is any cell of this frame in any of `planes`?
    pub fn any(&self, planes: &[usize]) -> bool {
        (0..self.words).any(|w| self.word(planes, 0, w) != 0)
    }

    /// The lowest cell index in any of `planes` — i.e. what a row-major scan
    /// would have found first.
    pub fn first_cell(&self, planes: &[usize]) -> Option<usize> {
        for w in 0..self.words {
            let v = self.word(planes, 0, w);
            if v != 0 {
                return Some(w * 64 + v.trailing_zeros() as usize);
            }
        }
        None
    }

    /// Every cell index in any of `planes`, in row-major order.
    pub fn for_each_cell(&self, planes: &[usize], mut f: impl FnMut(usize)) {
        for w in 0..self.words {
            let mut v = self.word(planes, 0, w);
            while v != 0 {
                f(w * 64 + v.trailing_zeros() as usize);
                v &= v - 1;
            }
        }
    }

    /// How many cells are in any of `planes`.
    pub fn count(&self, planes: &[usize]) -> usize {
        (0..self.words)
            .map(|w| self.word(planes, 0, w).count_ones() as usize)
            .sum()
    }

    /// The first position at or after `from`, in centre-outward order, whose
    /// cell is in any of `planes`.
    pub fn first_rank_from(&self, planes: &[usize], from: usize) -> Option<usize> {
        if from >= self.len {
            return None;
        }
        let mut w = from / 64;
        let mut v = self.word(planes, RANK_BASE, w) & (!0u64 << (from % 64));
        loop {
            if v != 0 {
                return Some(w * 64 + v.trailing_zeros() as usize);
            }
            w += 1;
            if w >= self.words {
                return None;
            }
            v = self.word(planes, RANK_BASE, w);
        }
    }

    /// The last position, in centre-outward order, whose cell is in any of
    /// `planes` — the cell *furthest* from the frame's middle.
    pub fn last_rank(&self, planes: &[usize]) -> Option<usize> {
        for w in (0..self.words).rev() {
            let v = self.word(planes, RANK_BASE, w);
            if v != 0 {
                return Some(w * 64 + 63 - v.leading_zeros() as usize);
            }
        }
        None
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(from = "FrameSave", into = "FrameSave")]
pub struct Frame {
    /// Persistent physical identity, assigned lazily by the keeper workforce.
    #[serde(default)]
    pub id: u64,
    pub cells: Vec<Cell>,
    /// Cell rows in this frame (full-depth frames have `FRAME_ROWS`, shallow
    /// ones `FRAME_ROWS_SHALLOW`). Defaulted for older saves that predate
    /// shallow boxes, where every frame was full-depth.
    #[serde(default = "default_frame_rows")]
    pub rows: usize,
    /// How many bees have pupated and emerged from each cell, parallel to
    /// `cells`.
    ///
    /// This is what makes comb go dark. A grub spins a cocoon before it
    /// pupates and the cocoon stays behind when the bee walks out, so every
    /// brood cycle leaves another skin of silk and droppings lining the cell.
    /// Comb that has only ever held honey stays the pale gold it was drawn in
    /// no matter how long the bees tramp over it; comb in the brood nest goes
    /// gold, then tobacco, then nearly black over several seasons. Recording
    /// it per cell is the only way to get that right — the darkness is a
    /// record of what the cell has *done*, which is why it persists through
    /// winters when there is no brood in it at all.
    ///
    /// Left empty by frames that have never raised brood, and only allocated
    /// once there is something to put in it — which is also what a frame from
    /// a save written before cells counted cocoons comes back as.
    #[serde(default)]
    pub cocoons: Vec<u8>,
    /// Which flower the pollen in each cell was packed from, parallel to
    /// `cells` and coded by [`crate::pollen::Source::code`]; `0` where the
    /// cell holds no pollen or its history is not known.
    ///
    /// Bee bread keeps the colour it went in with, so this cannot be derived
    /// from what is in bloom now: a frame is a calendar, and the lemon-yellow
    /// wattle a colony packed in late winter is still sitting there under the
    /// brown clover of the spring that followed. Recording it per cell is the
    /// only way to show that.
    ///
    /// Left empty by frames that have never held pollen, and only allocated
    /// once there is something to put in it. Like `cocoons`, an older save
    /// that has no such field for a frame simply restores it empty, and the
    /// comb loses only the memory of which flower its stores came from.
    #[serde(default)]
    pub pollen: Vec<u8>,
    /// What the nectar and honey on this frame was gathered from.
    ///
    /// Kept per frame because a frame is what is harvested and what moves
    /// between hives. [`Frame::set_at`] keeps it in step with the cells.
    #[serde(default)]
    pub honey_mix: HoneyMix,
    /// Derived search index over `cells`, never saved and rebuilt on load.
    ///
    /// Maintained by [`Frame::set_at`]. Writing `cells` directly leaves it
    /// stale until [`Frame::rebuild_bits`] (or `Hive::recount`) is called.
    #[serde(skip)]
    pub bits: FrameBits,
    /// A stamp that changes whenever anything a drawn frame is made of
    /// changes: its cells, its cocoons, its pollen record or its size.
    ///
    /// **Render-only state, and never saved.** It exists so a front-end can
    /// tell at a glance whether the comb mesh it built last frame is still the
    /// right picture, which is the difference between rebuilding a few hundred
    /// shaded hexagons sixty times a second and rebuilding them when a bee
    /// actually does something. Nothing in the simulation may read it: it is
    /// not a tick, not an age and not a count of anything.
    ///
    /// Values are drawn from one process-wide counter rather than being per
    /// frame, so a stamp identifies *which* frame's *which* state, not merely
    /// how many times something changed. That is what makes it safe as a cache
    /// key when frames are moved between boxes, cloned into a nucleus or
    /// restored from a save: a clone takes a stamp of its own (see the manual
    /// `Clone`), and a frame off the wire is stamped fresh by serde's
    /// `default`, so no two live frames can ever share one.
    #[serde(skip, default = "next_generation")]
    generation: u64,
}

/// Hand out the next render-state stamp. See [`Frame::generation`].
///
/// Wrapping is not a concern: at one bump per cell change and a hundred
/// million a second, a `u64` lasts some thousands of years.
fn next_generation() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    /// Starts at 1 so that zero is never a live stamp.
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Cloned frames get a stamp of their own.
///
/// A derived `Clone` would copy the stamp, and then a frame cloned into a
/// nucleus — or a box's frames cloned for a preview — would claim to be the
/// same picture as the frame it came from. Everything else is copied as
/// normal; this is the one field that may not be.
impl Clone for Frame {
    fn clone(&self) -> Self {
        Frame {
            id: self.id,
            cells: self.cells.clone(),
            rows: self.rows,
            cocoons: self.cocoons.clone(),
            pollen: self.pollen.clone(),
            honey_mix: self.honey_mix.clone(),
            bits: self.bits.clone(),
            generation: next_generation(),
        }
    }
}

/// Nectar and honey a cell holds, in units: what a frame's [`HoneyMix`]
/// accounts for. Syrup is not honey and never becomes it.
pub fn honey_units(c: Cell) -> f32 {
    match c {
        Cell::Nectar(a) | Cell::Honey(a) | Cell::CappedHoney(a) => a,
        _ => 0.0,
    }
}

/// Where the nectar or honey a cell write adds came from.
#[derive(Clone, Copy, Debug)]
pub enum Gain<'a> {
    /// Not known: stores a hive starts with, or a test put in.
    Unknown,
    /// Gathered from one flower.
    From(crate::pollen::Source),
    /// Moved from another frame, so made up as that frame's honey is.
    Like(&'a HoneyMix),
}

/// How much of a frame's nectar and honey came from each source, in units.
///
/// It totals what the frame's cells hold. A source code is
/// [`crate::pollen::Source::code`]; `0` is honey of unknown origin, such as the
/// stores a colony arrives with or a save written before honey was traced.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HoneyMix(Vec<(u8, f32)>);

impl HoneyMix {
    /// Below this a share is rounding left over from a drained frame.
    const CRUMB: f32 = 1e-3;

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Units of nectar and honey accounted for.
    pub fn total(&self) -> f32 {
        self.0.iter().map(|&(_, n)| n).sum()
    }

    /// Units from `code`.
    pub fn units_of(&self, code: u8) -> f32 {
        self.0
            .iter()
            .find(|&&(c, _)| c == code)
            .map_or(0.0, |&(_, n)| n)
    }

    /// Each source with its units, largest first. Unknown honey is `None`.
    pub fn parts(&self) -> Vec<(Option<crate::pollen::Source>, f32)> {
        let mut v: Vec<_> = self
            .0
            .iter()
            .map(|&(c, n)| (crate::pollen::Source::from_code(c), n))
            .collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }

    fn add(&mut self, code: u8, n: f32) {
        match self.0.iter_mut().find(|(c, _)| *c == code) {
            Some((_, m)) => *m += n,
            None => self.0.push((code, n)),
        }
    }

    /// Add `n` units, from where `gain` says.
    pub fn gain(&mut self, n: f32, gain: Gain<'_>) {
        match gain {
            Gain::Unknown => self.add(0, n),
            Gain::From(src) => self.add(src.code(), n),
            Gain::Like(other) => {
                let t = other.total();
                if t <= 0.0 {
                    self.add(0, n);
                } else {
                    for &(c, m) in &other.0 {
                        self.add(c, n * m / t);
                    }
                }
            }
        }
    }

    /// Take `n` units out of every source in proportion.
    pub fn lose(&mut self, n: f32) {
        let t = self.total();
        self.scale(if t > 0.0 { (t - n).max(0.0) / t } else { 0.0 });
    }

    fn scale(&mut self, k: f32) {
        for (_, m) in &mut self.0 {
            *m *= k;
        }
        self.0.retain(|&(_, m)| m > Self::CRUMB);
    }

    /// Make the mix total `honey` again after cells were written round it:
    /// keep the proportions if there are any, else call it all unknown.
    pub fn reconcile(&mut self, honey: f32) {
        let t = self.total();
        if t > 0.0 {
            self.scale(honey / t);
        } else if honey > Self::CRUMB {
            self.0 = vec![(0, honey)];
        } else {
            self.0.clear();
        }
    }
}

fn default_frame_rows() -> usize {
    FRAME_ROWS
}

// --- the compact cell encoding ---------------------------------------------
//
// A frame used to go into a save as `cells: Vec<Cell>`, one MessagePack enum
// value per cell: `"Bare"` costs five bytes, `{"Honey": 3.0}` costs twelve.
// That was affordable while a deep frame was 560 cells; it is not at the
// scales L2 and L3 are aiming for, where a hive is tens of thousands of cells
// and the comb alone would be a megabyte or two.
//
// The replacement is a byte string: one byte of kind, then the payload the
// kind needs. Bare and drawn comb — the great majority of a hive's cells —
// cost one byte each, a store cell three, a brood cell three. That is inside
// the work package's two-bytes-a-cell budget on any realistic frame while
// being, for brood, exactly lossless.
//
// **The numbers below are a storage format.** They are written into the
// player's save files, so they may be added to but never reordered or reused,
// and they are deliberately not [`Cell::category`] — that one exists for
// change detection and is free to be renumbered.

/// Steps a store amount is quantised to, **per unit**, for a cell of the given
/// capacity: the largest power of two that still fits the full cell into a
/// `u16`. That is 8,192 steps a unit for a honey cell (6 units) and 2,048 for a
/// pollen cell (24), so the round-trip error is at most 0.00006 of a unit —
/// four orders of magnitude finer than any threshold the simulation tests a
/// cell against.
///
/// A power of two per *unit* rather than 65,535 steps across the cell, which
/// is what this started as, because the economy moves stores a whole unit at a
/// time: every cell on a real frame holds an integer number of units, and a
/// dyadic step makes those — and halves, and quarters — survive a save
/// exactly. The coarser-looking scheme is the one that is lossless in practice,
/// and `a_save_with_no_comb_grid_marker_loads_untouched` holds a 3,000-tick
/// colony to coming back cell for cell.
const fn packed_steps_per_unit(capacity: f32) -> f32 {
    let mut steps = 1.0;
    while capacity * steps * 2.0 <= u16::MAX as f32 {
        steps *= 2.0;
    }
    steps
}

/// `Cell` kinds as they appear in a save. Never renumber these.
mod cell_code {
    pub const BARE: u8 = 0;
    pub const COMB: u8 = 1;
    pub const HONEY: u8 = 2;
    pub const CAPPED_HONEY: u8 = 3;
    pub const NECTAR: u8 = 4;
    pub const POLLEN: u8 = 5;
    pub const SYRUP: u8 = 6;
    pub const BEE_BREAD: u8 = 7;
    pub const EGG: u8 = 8;
    pub const LARVA: u8 = 9;
    pub const CAPPED: u8 = 10;
}

/// A frame's cells as a byte string — see the module comment above.
///
/// A newtype with hand-written `serde` impls rather than a `Vec<u8>`, because
/// MessagePack writes a plain `Vec<u8>` as an *array of integers* (one to two
/// bytes an element plus the array overhead) and only writes a compact binary
/// blob when the serializer is asked for one. The hand-written
/// `Deserialize` accepts a sequence as well as a blob so that nothing depends
/// on which of the two a future format chooses.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PackedCells(Vec<u8>);

impl PackedCells {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Pack `cells` into the byte string.
    fn pack(cells: &[Cell]) -> Self {
        let mut out = Vec::with_capacity(cells.len() * 2);
        for c in cells {
            let amount = |out: &mut Vec<u8>, kind: u8, a: f32, cap: f32| {
                out.push(kind);
                let steps = packed_steps_per_unit(cap);
                let q = (a * steps).round().clamp(0.0, cap * steps) as u16;
                out.extend_from_slice(&q.to_le_bytes());
            };
            // Brood ages go in whole ticks: they are already small (the
            // longest stage is a fortnight, ~3 150 ticks) and quantising a
            // development clock would shift an emergence date, which is the
            // one thing a save must not do.
            let age = |out: &mut Vec<u8>, kind: u8, a: u32| {
                out.push(kind);
                out.extend_from_slice(&(a.min(u16::MAX as u32) as u16).to_le_bytes());
            };
            match *c {
                Cell::Bare => out.push(cell_code::BARE),
                Cell::Comb => out.push(cell_code::COMB),
                Cell::Honey(a) => amount(&mut out, cell_code::HONEY, a, CELL_UNITS),
                Cell::CappedHoney(a) => amount(&mut out, cell_code::CAPPED_HONEY, a, CELL_UNITS),
                Cell::Nectar(a) => amount(&mut out, cell_code::NECTAR, a, CELL_UNITS),
                Cell::Syrup(a) => amount(&mut out, cell_code::SYRUP, a, CELL_UNITS),
                Cell::Pollen(a) => amount(&mut out, cell_code::POLLEN, a, POLLEN_CELL_UNITS),
                Cell::BeeBread(a) => amount(&mut out, cell_code::BEE_BREAD, a, POLLEN_CELL_UNITS),
                Cell::Egg { age: a } => age(&mut out, cell_code::EGG, a),
                Cell::Larva { age: a } => age(&mut out, cell_code::LARVA, a),
                Cell::Capped { age: a } => age(&mut out, cell_code::CAPPED, a),
            }
        }
        PackedCells(out)
    }

    /// Unpack the byte string. A truncated or unrecognised stream stops the
    /// decode where it goes wrong and returns what was read so far; the caller
    /// (`From<FrameSave> for Frame`) pads the frame back to size with bare
    /// comb, which is what a corrupt save could do before this existed too.
    fn unpack(&self) -> Vec<Cell> {
        let bytes = &self.0;
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let kind = bytes[i];
            i += 1;
            let mut payload = || {
                let v = bytes
                    .get(i..i + 2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]));
                i += 2;
                v
            };
            let cell = match kind {
                cell_code::BARE => Cell::Bare,
                cell_code::COMB => Cell::Comb,
                cell_code::EGG | cell_code::LARVA | cell_code::CAPPED => {
                    let Some(age) = payload() else { break };
                    let age = age as u32;
                    match kind {
                        cell_code::EGG => Cell::Egg { age },
                        cell_code::LARVA => Cell::Larva { age },
                        _ => Cell::Capped { age },
                    }
                }
                cell_code::HONEY
                | cell_code::CAPPED_HONEY
                | cell_code::NECTAR
                | cell_code::SYRUP
                | cell_code::POLLEN
                | cell_code::BEE_BREAD => {
                    let Some(q) = payload() else { break };
                    let cap = if kind == cell_code::POLLEN || kind == cell_code::BEE_BREAD {
                        POLLEN_CELL_UNITS
                    } else {
                        CELL_UNITS
                    };
                    // A whole number of units — which on a real frame is every
                    // cell — is a whole number of steps, so it comes back
                    // exactly, full cells included.
                    let a = q as f32 / packed_steps_per_unit(cap);
                    match kind {
                        cell_code::HONEY => Cell::Honey(a),
                        cell_code::CAPPED_HONEY => Cell::CappedHoney(a),
                        cell_code::NECTAR => Cell::Nectar(a),
                        cell_code::SYRUP => Cell::Syrup(a),
                        cell_code::POLLEN => Cell::Pollen(a),
                        _ => Cell::BeeBread(a),
                    }
                }
                _ => break,
            };
            out.push(cell);
        }
        out
    }
}

impl Serialize for PackedCells {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for PackedCells {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = PackedCells;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a frame's packed cells")
            }
            fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<Self::Value, E> {
                Ok(PackedCells(v.to_vec()))
            }
            fn visit_byte_buf<E: serde::de::Error>(self, v: Vec<u8>) -> Result<Self::Value, E> {
                Ok(PackedCells(v))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(b) = seq.next_element::<u8>()? {
                    out.push(b);
                }
                Ok(PackedCells(out))
            }
        }
        de.deserialize_byte_buf(V)
    }
}

/// A frame as it is written to, and read from, a save file.
///
/// Both cell encodings are fields here: this build writes `cells_packed` and
/// leaves `cells` out, while a save written before the compact encoding has
/// only `cells`. Whichever is present is the one used, so the player's
/// existing games load without [`SAVE_VERSION`](crate::app) moving.
#[derive(Serialize, Deserialize)]
struct FrameSave {
    #[serde(default)]
    id: u64,
    /// The pre-L1 encoding: one MessagePack enum value per cell. Read, never
    /// written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cells: Vec<Cell>,
    /// The compact encoding. Written by this build; absent from older saves.
    #[serde(default, skip_serializing_if = "PackedCells::is_empty")]
    cells_packed: PackedCells,
    #[serde(default = "default_frame_rows")]
    rows: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cocoons: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pollen: Vec<u8>,
    #[serde(default, skip_serializing_if = "HoneyMix::is_empty")]
    honey_mix: HoneyMix,
}

impl From<Frame> for FrameSave {
    fn from(f: Frame) -> Self {
        FrameSave {
            id: f.id,
            cells: Vec::new(),
            cells_packed: PackedCells::pack(&f.cells),
            rows: f.rows,
            cocoons: f.cocoons,
            pollen: f.pollen,
            honey_mix: f.honey_mix,
        }
    }
}

impl From<FrameSave> for Frame {
    fn from(s: FrameSave) -> Self {
        let cells = if s.cells_packed.is_empty() {
            s.cells
        } else {
            s.cells_packed.unpack()
        };
        // Deliberately *not* reshaped here.
        //
        // Sizing a frame to this build's grid on the way off the wire looks
        // like a kindness and is a trap: a save written on another comb grid
        // has a cell count this build's [`FRAME_COLS`] knows nothing about,
        // and [`Hive::migrate_comb_scale`](crate::sim::Hive::migrate_comb_scale)
        // has to see those cells to resample them. Padding or truncating here
        // would destroy the comb before the converter ran, and would leave a
        // frame that *looks* well-formed, so nothing downstream would notice.
        // A frame that is genuinely the wrong shape — a truncated file, a
        // stream this build can't read — is still caught by
        // [`Hive::normalize_frames`](crate::sim::Hive::normalize_frames).
        Frame {
            id: s.id,
            cells,
            rows: s.rows,
            cocoons: s.cocoons,
            pollen: s.pollen,
            honey_mix: s.honey_mix,
            // Left empty, exactly as `#[serde(skip)]` left it before this
            // conversion existed: the planes are derived state and every load
            // path rebuilds them through `Hive::recount`. Building them here
            // would be harmless but would quietly make a frame off the wire
            // indistinguishable from a live one, and the test that holds the
            // load path to calling `recount` would stop testing anything.
            bits: FrameBits::default(),
            generation: next_generation(),
        }
    }
}

impl Default for Frame {
    fn default() -> Self {
        Self::new()
    }
}

impl Frame {
    pub fn new() -> Self {
        Self::with_rows(FRAME_ROWS)
    }

    /// A frame with `rows` cell rows (all bare comb to start).
    pub fn with_rows(rows: usize) -> Self {
        let cells = vec![Cell::Bare; rows * FRAME_COLS];
        let bits = FrameBits::build(&cells);
        Frame {
            id: 0,
            cells,
            rows,
            cocoons: Vec::new(),
            pollen: Vec::new(),
            honey_mix: HoneyMix::default(),
            bits,
            generation: next_generation(),
        }
    }

    /// This frame's render-state stamp. See [`Frame::generation`].
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Convert harvestable honey, discarding nectar only when there is a crop.
    /// Syrup and pollen are never extracted or counted as honey.
    pub fn convert_honey(&mut self, to: Cell) -> u32 {
        let units: f32 = self
            .cells
            .iter()
            .map(|c| if c.is_honey() { c.amount() } else { 0.0 })
            .sum();
        if units < 0.5 {
            return 0;
        }
        for cell in &mut self.cells {
            if cell.is_honey() || cell.is_nectar() {
                *cell = to;
            }
        }
        self.rebuild_bits();
        units.round() as u32
    }

    /// Resample this frame from an `old_cols` × `old_rows` grid onto this
    /// build's [`FRAME_COLS`] × `new_rows` one.
    ///
    /// Nearest-neighbour, in both directions: each new cell takes whatever the
    /// old cell covering the same place on the comb held. Subdividing a cell
    /// into `k` finer ones that each hold what it held is what keeps the
    /// *mass* of stores constant while the unit count rises with the scale
    /// (see [`Hive::migrate_comb_scale`](crate::sim::Hive::migrate_comb_scale)),
    /// and copying rather than redistributing is what keeps a brood nest a
    /// nest. The cocoon and pollen-source records travel with their cells.
    pub fn resample(&mut self, old_cols: usize, old_rows: usize, new_rows: usize) {
        if old_cols == 0 || old_rows == 0 {
            return;
        }
        // A frame whose stored length doesn't match the grid it claims to be
        // on is unreadable; leave it for `normalize_frames` to make safe.
        if self.cells.len() != old_cols * old_rows {
            return;
        }
        let had_cocoons = !self.cocoons.is_empty();
        let had_pollen = !self.pollen.is_empty();
        let mut cells = Vec::with_capacity(FRAME_COLS * new_rows);
        let mut cocoons = Vec::with_capacity(if had_cocoons {
            FRAME_COLS * new_rows
        } else {
            0
        });
        let mut pollen = Vec::with_capacity(if had_pollen { FRAME_COLS * new_rows } else { 0 });
        for y in 0..new_rows {
            let sy = (y * old_rows / new_rows).min(old_rows - 1);
            for x in 0..FRAME_COLS {
                let sx = (x * old_cols / FRAME_COLS).min(old_cols - 1);
                let src = sy * old_cols + sx;
                cells.push(self.cells[src]);
                if had_cocoons {
                    cocoons.push(self.cocoons.get(src).copied().unwrap_or(0));
                }
                if had_pollen {
                    pollen.push(self.pollen.get(src).copied().unwrap_or(0));
                }
            }
        }
        self.cells = cells;
        self.cocoons = cocoons;
        self.pollen = pollen;
        self.rows = new_rows;
        self.rebuild_bits();
    }

    /// Record that this frame no longer looks the way it did.
    ///
    /// Private, and called from every method here that writes `cells`,
    /// `cocoons` or `pollen` — which is the whole of what a drawn frame is
    /// made of. Keeping it private is the point: a caller cannot bump the
    /// stamp without changing the frame, and (because the writes are all
    /// behind accessors on this type) cannot change the frame without bumping
    /// the stamp.
    #[inline]
    fn touch(&mut self) {
        self.generation = next_generation();
    }

    /// Rebuild the derived search index from `cells`.
    ///
    /// Call this after any write that went round [`Frame::set_at`] — a save
    /// being loaded, a frame being resized, a test poking `cells` directly.
    pub fn rebuild_bits(&mut self) {
        self.bits = FrameBits::build(&self.cells);
        // A write that went round `set_at` went round the mix as well.
        let honey: f32 = self.cells.iter().map(|&c| honey_units(c)).sum();
        self.honey_mix.reconcile(honey);
        // This is the recovery point after a write that went round `set_at`,
        // so it is also where such a write's effect on the picture is
        // declared. `Hive::recount` calls it for every frame, which is what
        // makes the bulk paths — a loaded save, a resized frame, a harvested
        // box — safe without each of them remembering to say so.
        self.touch();
    }

    pub fn idx(x: usize, y: usize) -> usize {
        y * FRAME_COLS + x
    }

    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[Self::idx(x, y)]
    }

    pub fn set(&mut self, x: usize, y: usize, c: Cell) {
        self.set_at(Self::idx(x, y), c);
    }

    /// Put `c` in cell `ci`, keeping the derived search index in step.
    ///
    /// **The only place a cell's contents change.** Everything in `hive.rs`
    /// that moves stores or brood around goes through here (via
    /// `Hive::set_cell`, which also keeps `CombCounts` in step).
    pub fn set_at(&mut self, ci: usize, c: Cell) {
        self.set_at_from(ci, c, Gain::Unknown);
    }

    /// [`Frame::set_at`], saying where any nectar or honey the write adds came
    /// from. Any it takes away comes out of every source in proportion.
    pub fn set_at_from(&mut self, ci: usize, c: Cell, gain: Gain<'_>) {
        let old = self.cells[ci];
        let delta = honey_units(c) - honey_units(old);
        if delta > 0.0 {
            self.honey_mix.gain(delta, gain);
        } else if delta < 0.0 {
            self.honey_mix.lose(-delta);
        }
        self.cells[ci] = c;
        self.bits.update(ci, old, c);
        // Unconditional, including for a set that puts back what was already
        // there. A cell is a `Cell`, not a picture of one: `Honey(3.0)` and
        // `Honey(3.0)` are the same cell and the same drawing, so skipping the
        // bump would be correct — but it would also mean the stamp's guarantee
        // depended on `Cell`'s `PartialEq` agreeing with the renderer about
        // what is visible, for every variant anyone ever adds. A redundant
        // rebuild is a dropped cache entry; a missed one is a comb that
        // silently stops updating.
        self.touch();
    }

    /// Total comb cells this frame can hold.
    pub fn capacity(&self) -> usize {
        self.cells.len()
    }

    pub fn count(&self, pred: impl Fn(Cell) -> bool) -> usize {
        self.cells.iter().copied().filter(|c| pred(*c)).count()
    }

    /// Cocoons left in cell `ci`, counting an unallocated or short list — an
    /// old save, or a frame that has never raised brood — as a clean cell.
    pub fn cocoons_at(&self, ci: usize) -> u8 {
        self.cocoons.get(ci).copied().unwrap_or(0)
    }

    /// Record a bee emerging from cell `ci`, leaving its cocoon behind.
    ///
    /// Saturates: a cell that has raised 255 bees is as dark as comb gets, and
    /// beyond that the beekeeper has long since cut it out and replaced it.
    pub fn add_cocoon(&mut self, ci: usize) {
        if self.cocoons.len() != self.cells.len() {
            self.cocoons.resize(self.cells.len(), 0);
        }
        self.cocoons[ci] = self.cocoons[ci].saturating_add(1);
        // Cocoons are what darken the wax, so they are part of the picture.
        self.touch();
    }

    /// What the pollen in cell `ci` was packed from, if it is known.
    pub fn pollen_at(&self, ci: usize) -> Option<crate::pollen::Source> {
        crate::pollen::Source::from_code(self.pollen.get(ci).copied().unwrap_or(0))
    }

    /// Record what the pollen going into cell `ci` came from, or clear it when
    /// the cell is emptied back to comb.
    ///
    /// A cell being topped up keeps the source it already had: a forager adds
    /// her load to a cell that is already part full of something, and the
    /// packed-down result reads as whatever is most of it. Clearing is the
    /// only way the record changes, and that only happens when the last unit
    /// leaves and there is nothing left to have a colour.
    pub fn set_pollen(&mut self, ci: usize, from: Option<crate::pollen::Source>) {
        let code = from.map(|f| f.code()).unwrap_or(0);
        if code == 0 && self.pollen.is_empty() {
            return;
        }
        if self.pollen.len() != self.cells.len() {
            self.pollen.resize(self.cells.len(), 0);
        }
        self.pollen[ci] = code;
        // The pollen record is the colour of the bee bread in the cell.
        self.touch();
    }

    /// Put `n` cocoons into cell `ci` outright, for comb that arrives already
    /// used rather than being drawn and worked in play.
    pub fn seed_cocoons(&mut self, ci: usize, n: u8) {
        if self.cocoons.len() != self.cells.len() {
            self.cocoons.resize(self.cells.len(), 0);
        }
        self.cocoons[ci] = n;
        self.touch();
    }
}

/// Aggregate tallies of the whole hive's comb, recomputed cheaply from the
/// frames each economy step for display and gameplay maths.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct CombCounts {
    pub bare: u32,
    pub comb: u32,
    /// Honey / nectar / pollen are counted in **units** (a full cell holds
    /// `CELL_UNITS`), so the economy can reason about stores directly.
    pub honey: u32,
    pub nectar: u32,
    pub pollen: u32,
    /// Of that pollen, the units the house bees have cured into bee bread.
    /// Skipped by serde (rebuilt by `recount` on load) like `syrup`.
    #[serde(skip)]
    pub bread: u32,
    /// Fed syrup, in units. Skipped by serde so the save format is unchanged;
    /// counts are rebuilt from the frames on load.
    #[serde(skip)]
    pub syrup: u32,
    /// Cells currently holding any store — the cell-count companion to the unit
    /// totals above, used by the drawn/used geometry helpers.
    pub store_cells: u32,
    pub eggs: u32,
    pub larvae: u32,
    pub capped: u32,
}

impl CombCounts {
    /// Total cells that have comb drawn (empty or filled).
    pub fn drawn(&self) -> u32 {
        self.comb + self.store_cells + self.eggs + self.larvae + self.capped
    }
    /// Cells currently holding something.
    pub fn used(&self) -> u32 {
        self.store_cells + self.eggs + self.larvae + self.capped
    }
    /// Food stores on hand, in units (nectar and fed syrup count toward
    /// survival too).
    pub fn food(&self) -> u32 {
        self.honey + self.nectar + self.syrup
    }
    /// The colony's own crop on the comb — honey and the nectar ripening into
    /// it, but not fed syrup.
    pub fn crop(&self) -> u32 {
        self.honey + self.nectar
    }
}

#[cfg(test)]
mod generation_tests {
    use super::*;

    /// Every accessor that changes what a frame looks like moves its stamp, and
    /// every accessor that only reads leaves it alone.
    ///
    /// This is the test that stands between the comb cache and a comb that
    /// silently stops updating, so it walks the whole mutating surface of
    /// `Frame` rather than sampling it.
    #[test]
    fn the_render_stamp_moves_for_every_change_to_the_picture() {
        let mut f = Frame::new();

        let g = f.generation();
        assert_eq!(f.get(0, 0), Cell::Bare, "reading must not change anything");
        assert_eq!(f.capacity(), f.cells.len());
        assert_eq!(f.count(|c| c.is_bare()), f.cells.len());
        let _ = f.cocoons_at(0);
        let _ = f.pollen_at(0);
        assert_eq!(f.generation(), g, "reads moved the stamp");

        let g = f.generation();
        f.set(3, 2, Cell::Comb);
        assert_ne!(f.generation(), g, "`set` did not move the stamp");

        let g = f.generation();
        f.set_at(Frame::idx(4, 2), Cell::Honey(3.0));
        assert_ne!(f.generation(), g, "`set_at` did not move the stamp");

        // A set that writes back what was already there still moves it: see the
        // note on `Frame::set_at` for why that is deliberate.
        let g = f.generation();
        f.set_at(Frame::idx(4, 2), Cell::Honey(3.0));
        assert_ne!(f.generation(), g, "a redundant `set_at` must still bump");

        let g = f.generation();
        f.add_cocoon(7);
        assert_ne!(f.generation(), g, "a cocoon darkens the wax");

        let g = f.generation();
        f.seed_cocoons(8, 4);
        assert_ne!(f.generation(), g, "seeded cocoons darken the wax");

        let g = f.generation();
        f.set_pollen(9, crate::pollen::Source::from_code(1));
        assert_ne!(f.generation(), g, "pollen colours the cell");

        let g = f.generation();
        f.rebuild_bits();
        assert_ne!(
            f.generation(),
            g,
            "rebuilding is the recovery point for bulk writes and must bump"
        );
    }

    /// Stamps are unique across *frames*, not merely across one frame's
    /// history. A frame cloned into a nucleus, or swapped between two boxes,
    /// must never be able to pass for the frame a cache last drew.
    #[test]
    fn no_two_frames_ever_share_a_stamp() {
        let a = Frame::new();
        let b = Frame::new();
        assert_ne!(a.generation(), b.generation(), "two fresh frames collided");

        let c = a.clone();
        assert_ne!(
            a.generation(),
            c.generation(),
            "a clone kept the original's stamp"
        );
        assert_eq!(a.cells, c.cells, "the clone must still be the same comb");

        // A frame that has come off the wire is stamped fresh too, so a save
        // full of frames cannot restore them all as the same picture.
        let bytes = encode(&a);
        let x: Frame = rmp_serde::from_slice(&bytes).unwrap();
        let y: Frame = rmp_serde::from_slice(&bytes).unwrap();
        assert_ne!(x.generation(), y.generation());
        assert_ne!(x.generation(), a.generation());
        assert_ne!(x.generation(), 0, "zero is reserved for 'no such frame'");
    }

    /// A frame as the save writer encodes one: an rmp-serde struct *map*, the
    /// same `with_struct_map` setting `App::save` uses, so field names are in
    /// the bytes and can be looked for.
    fn encode(f: &Frame) -> Vec<u8> {
        let mut out = Vec::new();
        let mut ser = rmp_serde::Serializer::new(&mut out).with_struct_map();
        serde::Serialize::serialize(f, &mut ser).unwrap();
        out
    }

    /// The stamp is render-only state and must not reach a save file.
    ///
    /// Checked on the bytes rather than on the struct, because what matters is
    /// the file the player's game is in: a frame encodes as a map of named
    /// fields, and the names in it are exactly the four that were there before
    /// this existed.
    #[test]
    fn the_render_stamp_is_not_in_the_save() {
        let mut f = Frame::new();
        f.set(1, 1, Cell::Honey(2.0));
        f.add_cocoon(3);
        f.set_pollen(3, crate::pollen::Source::from_code(1));

        let bytes = encode(&f);
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("generation"), "the stamp reached the save");
        for field in ["cells", "rows", "cocoons", "pollen"] {
            assert!(text.contains(field), "{field} went missing from the save");
        }
        // The derived bit planes are skipped too, and were before this change;
        // the pair of them is the whole of a frame's render-only state.
        assert!(!text.contains("bits"));

        // And the same bytes an untouched frame of the same comb produces, so
        // the encoding is not merely missing the name but identical to what a
        // save held before.
        let mut g = Frame::new();
        g.set(1, 1, Cell::Honey(2.0));
        g.add_cocoon(3);
        g.set_pollen(3, crate::pollen::Source::from_code(1));
        for _ in 0..50 {
            g.set(2, 2, Cell::Comb);
            g.set(2, 2, Cell::Bare);
        }
        assert_eq!(encode(&g), bytes, "the stamp changed the encoded frame");
    }

    /// Every kind of cell, across its whole range of payloads, has to come
    /// back off the wire as the same cell.
    ///
    /// Brood ages are exact — a development clock is a date, and a save may
    /// not move one. Store amounts are quantised, so what is asserted of them
    /// is that the error is far below anything the simulation can notice.
    #[test]
    fn the_compact_encoding_round_trips_every_cell() {
        let mut cells = vec![Cell::Bare, Cell::Comb];
        for step in 0..=40u32 {
            let honey = step as f32 / 40.0 * CELL_UNITS;
            let pollen = step as f32 / 40.0 * POLLEN_CELL_UNITS;
            cells.extend_from_slice(&[
                Cell::Honey(honey),
                Cell::CappedHoney(honey),
                Cell::Nectar(honey),
                Cell::Syrup(honey),
                Cell::Pollen(pollen),
                Cell::BeeBread(pollen),
            ]);
        }
        for age in [0u32, 1, 7, EGG_TICKS, LARVA_TICKS, CAPPED_TICKS, 60_000] {
            cells.extend_from_slice(&[
                Cell::Egg { age },
                Cell::Larva { age },
                Cell::Capped { age },
            ]);
        }

        let back = PackedCells::pack(&cells).unpack();
        assert_eq!(back.len(), cells.len(), "a cell went missing");
        for (before, after) in cells.iter().zip(&back) {
            assert_eq!(
                before.category(),
                after.category(),
                "{before:?} came back as {after:?}"
            );
            match (*before, *after) {
                (Cell::Egg { age: a }, Cell::Egg { age: b })
                | (Cell::Larva { age: a }, Cell::Larva { age: b })
                | (Cell::Capped { age: a }, Cell::Capped { age: b }) => {
                    assert_eq!(a.min(u16::MAX as u32), b, "a brood age moved");
                }
                _ => {
                    let step = 1.0 / packed_steps_per_unit(after.capacity());
                    assert!(
                        (before.amount() - after.amount()).abs() <= step,
                        "{before:?} came back as {after:?}"
                    );
                }
            }
        }
    }

    /// The quantisation must not put a cell on the other side of a decision
    /// from the one it went in on.
    ///
    /// The thresholds the simulation tests a store cell against are whole
    /// units (it fills and empties a unit at a time) and the cell's own
    /// capacity. Rounding to the nearest step can of course flip an amount
    /// that sits *within half a step* of a threshold — a tenth of a milligram
    /// of honey — and no caller can tell those two apart, so the sweep stays a
    /// step clear of each one. The whole-unit amounts, which is every cell on
    /// a real frame, must be exact: a cell that came back a hair under full
    /// would be topped up again for ever.
    #[test]
    fn a_round_trip_never_moves_a_cell_across_a_threshold() {
        let step = 1.0 / packed_steps_per_unit(CELL_UNITS);
        let thresholds: Vec<f32> = (0..=CELL_UNITS as u32).map(|u| u as f32).collect();
        let mut amounts = vec![0.0f32, CELL_UNITS];
        for t in &thresholds {
            for d in [-0.25f32, -0.01, -2.0 * step, 2.0 * step, 0.01, 0.25] {
                amounts.push((t + d).clamp(0.0, CELL_UNITS));
            }
        }
        for a in amounts {
            let cell = Cell::Honey(a);
            let back = PackedCells::pack(&[cell]).unpack()[0];
            for t in &thresholds {
                assert_eq!(
                    cell.amount() >= *t,
                    back.amount() >= *t,
                    "{a} crossed the {t}-unit threshold on the way through"
                );
            }
            assert_eq!(
                cell.fill_frac() >= 1.0,
                back.fill_frac() >= 1.0,
                "{a} changed whether the cell reads as full"
            );
        }
        for u in 0..=CELL_UNITS as u32 {
            assert_eq!(
                PackedCells::pack(&[Cell::Honey(u as f32)]).unpack()[0].amount(),
                u as f32,
                "a whole-unit cell must survive a save exactly"
            );
        }
        assert_eq!(
            PackedCells::pack(&[Cell::Honey(0.0)]).unpack()[0].amount(),
            0.0
        );
        assert_eq!(
            PackedCells::pack(&[Cell::BeeBread(POLLEN_CELL_UNITS)]).unpack()[0].amount(),
            POLLEN_CELL_UNITS
        );
    }

    /// A save written before the compact encoding holds `cells` as one
    /// MessagePack enum value apiece. Those files are the player's games, and
    /// they still have to open.
    #[test]
    fn a_frame_from_before_the_compact_encoding_still_loads() {
        #[derive(Serialize)]
        struct OldFrame {
            cells: Vec<Cell>,
            rows: usize,
            cocoons: Vec<u8>,
            pollen: Vec<u8>,
        }

        let mut cells = vec![Cell::Bare; FRAME_ROWS * FRAME_COLS];
        cells[0] = Cell::CappedHoney(CELL_UNITS);
        cells[1] = Cell::Larva { age: 123 };
        cells[2] = Cell::BeeBread(7.5);
        let mut cocoons = vec![0u8; cells.len()];
        cocoons[1] = 3;
        let old = OldFrame {
            cells: cells.clone(),
            rows: FRAME_ROWS,
            cocoons,
            pollen: Vec::new(),
        };

        let mut bytes = Vec::new();
        let mut ser = rmp_serde::Serializer::new(&mut bytes).with_struct_map();
        old.serialize(&mut ser).unwrap();
        let f: Frame = rmp_serde::from_slice(&bytes).expect("an old frame should still decode");

        assert_eq!(f.rows, FRAME_ROWS);
        assert_eq!(f.cells, cells, "the old encoding came back changed");
        assert_eq!(f.cocoons_at(1), 3, "the cocoon record came back with it");
    }

    /// Resampling onto a finer grid is a picture operation: every cell keeps
    /// what it held and each one becomes `k` of them, so the *count* of units
    /// rises by `k` while the honey it stands for does not, and a brood nest
    /// stays a nest rather than becoming a checkerboard.
    #[test]
    fn a_frame_resampled_finer_keeps_its_picture_and_its_mass() {
        // A quarter-scale frame: 20 x 7, the grid a half-sized build would
        // have used.
        let (old_cols, old_rows) = (FRAME_COLS / 2, FRAME_ROWS / 2);
        let mut f = Frame::with_rows(FRAME_ROWS);
        f.cells = vec![Cell::Comb; old_cols * old_rows];
        f.rows = old_rows;
        // A brood ball in the middle, a honey arch along the top.
        for y in 0..old_rows {
            for x in 0..old_cols {
                let i = y * old_cols + x;
                let dx = x as f32 - old_cols as f32 / 2.0;
                let dy = (y as f32 - old_rows as f32 / 2.0) * 1.8;
                if dx * dx + dy * dy < 16.0 {
                    f.cells[i] = Cell::Capped { age: 500 };
                } else if y == 0 {
                    f.cells[i] = Cell::CappedHoney(CELL_UNITS);
                }
            }
        }
        f.rebuild_bits();
        let bbox = |cells: &[Cell], cols: usize, rows: usize| {
            let (mut x0, mut y0, mut x1, mut y1) = (1.0f32, 1.0f32, 0.0f32, 0.0f32);
            for (i, c) in cells.iter().enumerate() {
                if !c.is_brood() {
                    continue;
                }
                let (fx, fy) = (
                    (i % cols) as f32 / cols as f32,
                    (i / cols) as f32 / rows as f32,
                );
                x0 = x0.min(fx);
                y0 = y0.min(fy);
                x1 = x1.max(fx);
                y1 = y1.max(fy);
            }
            [x0, y0, x1, y1]
        };
        let brood_before = f.cells.iter().filter(|c| c.is_brood()).count();
        let units_before: f32 = f.cells.iter().map(|c| c.amount()).sum();
        let before_box = bbox(&f.cells, old_cols, old_rows);

        f.resample(old_cols, old_rows, FRAME_ROWS);

        assert_eq!(f.cells.len(), FRAME_COLS * FRAME_ROWS, "wrong size after");
        assert_eq!(f.rows, FRAME_ROWS);
        let k = (FRAME_COLS * FRAME_ROWS) as f32 / (old_cols * old_rows) as f32;
        let brood_after = f.cells.iter().filter(|c| c.is_brood()).count();
        assert_eq!(
            brood_after,
            (brood_before as f32 * k) as usize,
            "the brood nest changed size"
        );
        let units_after: f32 = f.cells.iter().map(|c| c.amount()).sum();
        assert!(
            (units_after - units_before * k).abs() < 0.01,
            "{units_before} units became {units_after}, wanted {}",
            units_before * k
        );
        // Ages are durations and must not have been touched.
        assert!(
            f.cells
                .iter()
                .all(|c| !c.is_brood() || matches!(c, Cell::Capped { age: 500 })),
            "a brood age moved"
        );
        // The nest is still in the same place and the same shape: its
        // bounding box, measured as a fraction of the frame, has to survive
        // the resample to within a cell. A picture that got tiled, mirrored
        // or smeared across the frame fails here.
        let after_box = bbox(&f.cells, FRAME_COLS, FRAME_ROWS);
        // One source cell of slack per axis: nearest-neighbour turns each old
        // cell into a block of new ones, so an edge can move out by that much
        // and no further.
        let slack = [
            1.0 / old_cols as f32,
            1.0 / old_rows as f32,
            1.0 / old_cols as f32,
            1.0 / old_rows as f32,
        ];
        for ((b, a), s) in before_box.iter().zip(&after_box).zip(&slack) {
            assert!(
                (b - a).abs() <= *s,
                "the brood nest moved: {before_box:?} -> {after_box:?}"
            );
        }
        // The honey arch was one row along the top and must still be at the
        // top, not spread down the frame.
        assert!(
            f.cells
                .iter()
                .enumerate()
                .all(|(i, c)| c.amount() == 0.0 || i / FRAME_COLS < FRAME_ROWS / old_rows),
            "the honey arch slid down the frame"
        );
        // And the nest is still one blob: every brood cell has a brood
        // neighbour, which a checkerboard would not manage.
        for y in 0..FRAME_ROWS {
            for x in 0..FRAME_COLS {
                if !f.get(x, y).is_brood() {
                    continue;
                }
                let neighbours = [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ]
                .into_iter()
                .filter(|&(nx, ny)| nx < FRAME_COLS && ny < FRAME_ROWS)
                .filter(|&(nx, ny)| f.get(nx, ny).is_brood())
                .count();
                assert!(neighbours > 0, "brood at {x},{y} is on its own");
            }
        }
    }
}
