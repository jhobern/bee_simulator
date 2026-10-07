use serde::{Deserialize, Serialize};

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

// Brood development durations, in ticks (1000 ticks = 1 day).
pub const EGG_TICKS: u32 = 1800;
pub const LARVA_TICKS: u32 = 3200;
pub const CAPPED_TICKS: u32 = 5000;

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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Frame {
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
    /// once there is something to put in it. Note that this is *not* optional
    /// in a save: bincode is positional, so adding this field changed the
    /// format for every frame and required a `SAVE_VERSION` bump.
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
    /// once there is something to put in it. Like `cocoons`, this is *not*
    /// optional in a save — bincode is positional, so adding it changed the
    /// format for every frame and required a `SAVE_VERSION` bump.
    pub pollen: Vec<u8>,
}

fn default_frame_rows() -> usize {
    FRAME_ROWS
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
        Frame {
            cells: vec![Cell::Bare; rows * FRAME_COLS],
            rows,
            cocoons: Vec::new(),
            pollen: Vec::new(),
        }
    }

    pub fn idx(x: usize, y: usize) -> usize {
        y * FRAME_COLS + x
    }

    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[Self::idx(x, y)]
    }

    pub fn set(&mut self, x: usize, y: usize, c: Cell) {
        self.cells[Self::idx(x, y)] = c;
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
    }

    /// Put `n` cocoons into cell `ci` outright, for comb that arrives already
    /// used rather than being drawn and worked in play.
    pub fn seed_cocoons(&mut self, ci: usize, n: u8) {
        if self.cocoons.len() != self.cells.len() {
            self.cocoons.resize(self.cells.len(), 0);
        }
        self.cocoons[ci] = n;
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
