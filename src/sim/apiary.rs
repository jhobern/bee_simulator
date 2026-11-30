use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

use crate::sim::scale::{comb_cells, per_store_unit, store_units};
use crate::sim::{Hive, Honey, Region, Varieties, Weather, region_of};

/// The most hives a single apiary can hold (design §2 / §6.4).
pub const MAX_HIVES_PER_APIARY: usize = 8;

/// Number of woodenware material tiers (Pine / Cedar / Poly).
pub const N_TIERS: usize = 3;

/// Purchase price of a spare full-depth box, by material tier (Pine / Cedar /
/// Poly). Better-insulating tiers cost more but save winter honey (design §6.4).
pub const BOX_COST: [u64; N_TIERS] = [40, 90, 150];
/// Purchase price of a spare half-depth (shallow) box, by material tier. A
/// shallow super uses less timber, so it's cheaper than a full box.
pub const HALF_BOX_COST: [u64; N_TIERS] = [25, 55, 90];
/// Purchase price of a spare lid, by material tier (about half a box).
pub const LID_COST: [u64; N_TIERS] = [20, 45, 75];
/// Purchase price of a spare floor, by material tier (about half a box).
pub const FLOOR_COST: [u64; N_TIERS] = [20, 45, 75];

/// The bundle discount on a hive kit, in percent off the parts bought singly.
const KIT_DISCOUNT_PCT: u64 = 10;

/// Price of a complete hive kit — one full-depth box, a lid and a floor — of one
/// material tier: everything a split (or a new hive) needs in a single purchase,
/// at a small discount over buying the three pieces separately.
const fn kit_cost(tier: usize) -> u64 {
    let parts = BOX_COST[tier] + LID_COST[tier] + FLOOR_COST[tier];
    parts * (100 - KIT_DISCOUNT_PCT) / 100
}

/// Hive-kit price by material tier, derived from the component prices so the two
/// can never drift apart.
pub const KIT_COST: [u64; N_TIERS] = [kit_cost(0), kit_cost(1), kit_cost(2)];

/// Cost of a mated, laying queen. Buying one for a freshly split nucleus ends
/// its queenless period at once instead of waiting ~half a season for the
/// colony to rear its own (design §6.4).
pub const QUEEN_COST: u64 = 120;

/// Cost of a Select-grade queen, from a breeder's selected lines: better traits
/// on average and less variable than a Standard queen at [`QUEEN_COST`] (see
/// [`crate::sim::queen`]).
pub const SELECT_QUEEN_COST: u64 = 250;

/// Cost of a nucleus colony: four frames of comb, brood and nursery syrup/pollen
/// stores, covered in bees, with a mated laying queen. It arrives in a travelling box, so the
/// apiary must supply the woodenware it is hived into — a box, lid and floor,
/// as for a split. Dearer than a queen alone, since it brings its own
/// workforce and a running start on brood, but it takes nothing from the
/// colonies already in the yard.
pub const NUC_COST: u64 = 260;

/// Establishing a site, excluding its colony and woodenware.
pub const APIARY_SITE_COST: u64 = 250;
/// A stocked new yard: site establishment, the same nursery-fed nucleus sold
/// separately, and a pine hive kit. No free crop or surplus equipment.
pub const APIARY_COST: u64 = APIARY_SITE_COST + NUC_COST + KIT_COST[0];

/// Registration and biosecurity levy on every hive, charged each season.
///
/// Every colony you own costs something to keep whether or not it produces, so
/// an operation has to earn its keep — which is what makes taking the crop a
/// decision rather than an optional extra. Charged per season rather than once
/// a year so the pressure is a steady drumbeat instead of an annual ambush.
pub const HIVE_LEVY: u64 = 6;

/// Seasonal site fee for an apiary: access, the landholder's agreement, and
/// getting a truck up the track.
///
/// Charged per yard rather than per hive, so a well-stocked site carries its
/// overhead better than a half-empty one — the first nudge toward working your
/// sites properly instead of sprinkling colonies across the island.
pub const SITE_FEE: u64 = 30;

/// Apiaries must sit at least this many hexes apart (grid distance, so the
/// spacing is the same in every direction), keeping their yards and the forage
/// fields around them from overlapping into one another.
pub const MIN_APIARY_DIST: i32 = 10;

/// Cost of a honey extractor (bought once per apiary). Owning one lets the
/// player spin the honey out of a frame and keep the drawn comb, instead of
/// selling the whole comb; extracted honey then pools in the apiary's bulk
/// store to be sold in bulk or packed into jars (design §4).
pub const EXTRACTOR_COST: u64 = 200;

/// How much syrup one purchase delivers into a colony, in honey units.
///
/// Sized against the colony's own target buffer (`FOOD_TARGET_DAYS` of burn),
/// so a feed is a meaningful top-up for a hive going into a dearth rather than
/// a rounding error on its stores. 500 units of the baseline grid is ≈415 g of
/// sugar as syrup — a small bag, which is about what a single feed of a nuc
/// is — and it is the *mass* that has to stay put, so the count is converted
/// through [`store_units`] (L1).
pub const FEED_PACK: u32 = store_units(500.0) as u32;

/// What that syrup costs.
///
/// Sugar is cheaper than honey, as it is in life: a pack costs more than the
/// same weight fetches in bulk but less than it fetches jarred, so taking the
/// honey and feeding sugar in its place pays when the jars are selling, at
/// the price of the beekeeper's time. That only stays honest because fed
/// syrup is stored as syrup ([`crate::sim::interior::Cell::Syrup`]) — the
/// bees live on it, but it never ripens into honey and the extractor leaves
/// it behind, so feeding can't be laundered back out as crop.
pub const FEED_COST: u64 = 30;
/// How much pollen substitute one patty puts into a colony, in pollen units.
///
/// Pollen, not honey, is what a crowded yard runs out of first: brood can't be
/// raised without it, and syrup is only sugar. A patty is the beekeeper's
/// answer — a few days' protein for a modest brood nest, well under a day's
/// for a colony at full stretch, so carrying a dearth costs a run of them.
/// 600 pollen units of the baseline grid is ≈78 g of substitute, which is the
/// small end of a real patty; scaled through [`store_units`] (L1) so it goes
/// on being 78 g.
pub const PATTY_PACK: u32 = store_units(600.0) as u32;
/// What one pollen patty costs.
pub const PATTY_COST: u64 = 20;

/// Empty jars are bought a pack at a time; this many per purchase.
pub const JAR_PACK: u32 = 10;
/// Cost of one pack of empty jars.
pub const JAR_PACK_COST: u64 = 15;
/// How much bulk honey (in honey units, i.e. `CELL_UNITS` per comb cell) fills a
/// single jar. Sized so a jar still holds roughly one deep frame-row's worth of
/// honey now that each cell carries several units rather than one.
///
/// Forty cells of the baseline grid, which works out at ≈199 g — a 200 g jar,
/// the small retail size. (The L1 work package expected ~500 g here; it is
/// ~200 g in the code and correcting the jar size is a pricing decision, not a
/// scale one, so the figure is left alone and reported.) Converted through
/// [`comb_cells`] so it stays 199 g at any comb scale.
pub const HONEY_PER_JAR: u32 = (comb_cells(40.0) * crate::sim::interior::CELL_UNITS + 0.5) as u32;
/// Jars a day the operation can sell before it has any reputation: gate sales
/// and the odd box to a neighbour.
///
/// Retail demand belongs to the *business*, not to a bee yard — nobody buys
/// honey at a remote site on someone's farm — and it is something the player
/// builds rather than a fixed drip they endure. See [`RETAIL_GAIN`].
pub const RETAIL_BASE: f32 = 3.0;

/// The most jars a day a local round can ever absorb. Past this the only outlet
/// is the bulk market, which is exactly the real choice: a boutique brand can
/// only grow so far before volume has to go to a packer.
pub const RETAIL_CAP: f32 = 40.0;

/// How much each jar sold builds the round, before the diminishing-returns term.
///
/// Supplying customers steadily is what grows a retail trade, so the cap that
/// used to be an arbitrary tax is now a progression axis: a couple of seasons of
/// consistent supply takes an operation from gate sales to a real local brand.
pub const RETAIL_GAIN: f32 = 0.05;

/// What the round slips to each day when nothing is supplied. Customers find
/// another beekeeper; roughly 40% of a round is lost over an unsupplied year.
pub const RETAIL_DECAY: f32 = 0.99;

/// Base market prices, in dollars. Cut comb is the premium immediate sale but
/// destroys the drawn comb; bulk (extracted) honey pays less per unit yet keeps
/// the comb; jars pay the best per-unit rate of all but dribble in over days.
/// Comb/bulk are priced per honey *unit*; since a comb cell now holds
/// `CELL_UNITS` units, the per-cell rates are divided down so a full frame is
/// worth the same as before the cell-payload change. (Placeholder values.)
///
/// Per-unit prices are the one family of constants that scales *down* with the
/// comb (L1): a finer grid means more, lighter units in the same crop, so the
/// dollars each unit fetches have to shrink with it or the harvest would gain
/// value for nothing. [`per_store_unit`] is that conversion.
pub const COMB_BASE: f32 = per_store_unit(0.60 / crate::sim::interior::CELL_UNITS); // $ per honey unit as cut comb
pub const BULK_BASE: f32 = per_store_unit(0.25 / crate::sim::interior::CELL_UNITS); // $ per honey unit as liquid bulk
pub const JAR_BASE: f32 = 20.0; // terminal $/jar; GUI applies its business retail factor

/// How far each price may drift from its base, and the size of one day's step.
pub(crate) const MARKET_SPREAD: f32 = 0.25;
const MARKET_STEP: f32 = 0.06;

/// One winter's colony losses: the operation's winter mortality, the KPI a
/// beekeeper is judged on (ROADMAP §8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Winter {
    /// The game year the winter closes (the year starts in September, so
    /// each year ends with its winter; 1 is the first).
    pub year: u64,
    /// Colonies alive as the winter began.
    pub colonies: u32,
    /// Colonies that died out during it.
    pub lost: u32,
}

impl Winter {
    /// The share of the colonies going into the winter that were lost,
    /// `0..=1`. Colonies made during the winter are not in the count, so the
    /// losses are capped at it.
    pub fn loss_rate(&self) -> f32 {
        if self.colonies == 0 {
            0.0
        } else {
            self.lost.min(self.colonies) as f32 / self.colonies as f32
        }
    }
}

/// The single, global honey market. Prices wander gently by a bounded random
/// walk each day so the player can time their sales, but never swing wildly.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Market {
    pub comb: f32,
    pub bulk: f32,
    pub jar: f32,
}

impl Default for Market {
    fn default() -> Self {
        Market {
            comb: COMB_BASE,
            bulk: BULK_BASE,
            jar: JAR_BASE,
        }
    }
}

impl Market {
    /// Nudge every price one day's step along a bounded random walk around its
    /// base, keeping each within ±`MARKET_SPREAD` of that base.
    pub fn drift(&mut self, rng: &mut impl Rng) {
        for (p, base) in [
            (&mut self.comb, COMB_BASE),
            (&mut self.bulk, BULK_BASE),
            (&mut self.jar, JAR_BASE),
        ] {
            let step = (rng.random::<f32>() * 2.0 - 1.0) * MARKET_STEP * base;
            let lo = base * (1.0 - MARKET_SPREAD);
            let hi = base * (1.0 + MARKET_SPREAD);
            *p = (*p + step).clamp(lo, hi);
        }
    }
}

/// Spare, unused beekeeping components held at an apiary, counted by material
/// tier. The player buys these into an apiary's stores, then spends them adding
/// boxes to hives or upgrading a hive's woodenware.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stores {
    /// Unlimited, free protected storage. These frames have no living colony.
    #[serde(default)]
    pub frames: Vec<StoredFrame>,
    #[serde(default)]
    pub gateway: bool,
    #[serde(default)]
    pub boxes: [u16; N_TIERS],
    #[serde(default)]
    pub half_boxes: [u16; N_TIERS],
    #[serde(default)]
    pub lids: [u16; N_TIERS],
    #[serde(default)]
    pub floors: [u16; N_TIERS],
    /// Whether this apiary owns a honey extractor: lets the player spin honey
    /// out of a frame and keep the drawn comb, instead of selling the comb.
    #[serde(default)]
    pub extractor: bool,
    /// Empty jars in stock, ready to be packed with extracted honey.
    #[serde(default)]
    pub jars: u32,
    /// Extracted liquid honey held in bulk, counted in comb-cells' worth.
    #[serde(default)]
    pub honey: u32,
    /// Jars filled with honey, waiting to sell slowly on the market.
    #[serde(default)]
    pub packed_jars: u32,
    /// Which varieties of `honey` are in the bulk store; see [`Varieties`].
    #[serde(default)]
    pub honey_kinds: Varieties,
    /// Which varieties the `packed_jars` hold.
    #[serde(default)]
    pub jar_kinds: Varieties,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredFrame {
    pub id: u64,
    pub frame: crate::sim::interior::Frame,
    pub stored_at: u64,
    /// A malformed foreign grid can accidentally match the current dimensions.
    /// Keep it quarantined across subsequent saves without altering its contents.
    #[serde(default)]
    pub(crate) unsupported_grid: bool,
}

impl Stores {
    /// Bulk honey of `kind`.
    pub fn honey_of(&self, kind: Honey) -> u32 {
        self.honey_kinds.of(kind, self.honey)
    }

    /// Packed jars of `kind`.
    pub fn jars_of(&self, kind: Honey) -> u32 {
        self.jar_kinds.of(kind, self.packed_jars)
    }

    pub fn add_honey(&mut self, kind: Honey, n: u32) {
        self.honey = self.honey.saturating_add(n);
        self.honey_kinds.add(kind, n);
    }

    /// Take up to `n` bulk honey of `kind`, returning how much came out.
    pub fn take_honey(&mut self, kind: Honey, n: u32) -> u32 {
        let n = n.min(self.honey_of(kind));
        self.honey -= n;
        self.honey_kinds.take(kind, n);
        n
    }

    pub fn add_jars(&mut self, kind: Honey, n: u32) {
        self.packed_jars = self.packed_jars.saturating_add(n);
        self.jar_kinds.add(kind, n);
    }

    /// Take up to `n` packed jars of `kind`, returning how many came out.
    pub fn take_jars(&mut self, kind: Honey, n: u32) -> u32 {
        let n = n.min(self.jars_of(kind));
        self.packed_jars -= n;
        self.jar_kinds.take(kind, n);
        n
    }
}

/// Where each hive stands in the yard, as `(column, depth)`. Hives are laid
/// out in a **readable cluster** — legible on screen, not to real scale —
/// while their foragers fan out across the surrounding landscape.
///
/// `column` is a lateral column index, `-4..=4`, counted from the middle of
/// the yard. `depth` runs south, which is *toward* the viewer, so `4` is the
/// near row and `-4` the far one. [`crate::gui::yard`] projects both onto the
/// ground plane; the terminal view ignores them.
///
/// **Every slot has its own column, and that is the point of the table.** The
/// old layout put slots 1, 4 and 5 on column `0` at three depths, so a yard of
/// four or more hives drew hives on top of one another: the nearest covered
/// the ones behind it, and a short stack behind a tall one disappeared
/// outright. Columns are filled from the middle outward and alternate near and
/// far rows, so the first hive stands centre-front and each hive added after
/// it takes the nearest free column on the other side.
///
/// Nothing is persisted from this table. The apiary stores only how many hives
/// it holds; a hive's slot is its index in [`Apiary::hives`], so the layout can
/// be changed freely without touching a save.
pub const YARD_SLOTS: [(i32, i32); MAX_HIVES_PER_APIARY] = [
    (0, 4),
    (-1, -4),
    (1, -4),
    (-2, 4),
    (2, 4),
    (-3, -4),
    (3, -4),
    (-4, 4),
];

/// A bounded yard that holds zero or more hives.
///
/// For now an apiary is the container that replaced the game's former single
/// hive: its hives all forage the same landscape, so overcrowding one apiary
/// depletes its own flowers. Its own local landscape, shared beekeeping stores,
/// honey/jar economy and level-of-detail forager pool are layered on in later
/// phases (see the design doc, §3 and §5).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Apiary {
    pub hives: Vec<Hive>,
    /// The map tile this apiary occupies. Every hive in the yard forages the
    /// world around this base, so two apiaries placed far apart draw on
    /// separate blossom fields.
    #[serde(default)]
    pub pos: (i32, i32),
    /// Spare boxes/lids/floors bought into this apiary, ready to build with.
    #[serde(default)]
    pub stores: Stores,
    /// This apiary's local weather. Each yard sits in a climate region (from its
    /// map tile) and rolls its own sky, so a west-coast apiary can be rained on
    /// while a Midlands one basks (design §11.4).
    #[serde(default = "Weather::new")]
    pub weather: Weather,
    /// Hives booked to move in overnight. Their yard slots are held for them,
    /// so the yard can't be filled from under a move.
    #[serde(default)]
    pub inbound: usize,
}

impl Apiary {
    /// A new apiary seeded with a single starter hive. The yard base is taken
    /// from that hive's own map position.
    pub fn with_hive(hive: Hive) -> Self {
        Apiary {
            pos: hive.pos,
            hives: vec![hive],
            stores: Stores::default(),
            weather: Weather::new(),
            inbound: 0,
        }
    }

    /// The climate region this apiary's tile falls in.
    pub fn region(&self) -> Region {
        region_of(self.pos.0, self.pos.1)
    }

    /// Whether the apiary has reached its hive capacity.
    pub fn is_full(&self) -> bool {
        self.hives.len() + self.inbound >= MAX_HIVES_PER_APIARY
    }

    /// Yard slots still free, counting those held for inbound hives.
    pub fn room(&self) -> usize {
        MAX_HIVES_PER_APIARY.saturating_sub(self.hives.len() + self.inbound)
    }

    /// The yard-slot offset the next added hive should occupy, or `None` when
    /// the apiary is full.
    pub fn next_slot_offset(&self) -> Option<(i32, i32)> {
        YARD_SLOTS.get(self.hives.len() + self.inbound).copied()
    }
}
