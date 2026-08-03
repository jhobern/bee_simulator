use serde::{Deserialize, Serialize};

use crate::sim::Hive;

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

/// Cost of a mated, laying queen. Buying one for a freshly split nucleus ends
/// its queenless period at once instead of waiting ~half a season for the
/// colony to rear its own (design §6.4).
pub const QUEEN_COST: u64 = 120;

/// Spare, unused beekeeping components held at an apiary, counted by material
/// tier. The player buys these into an apiary's stores, then spends them adding
/// boxes to hives or upgrading a hive's woodenware.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stores {
    #[serde(default)]
    pub boxes: [u16; N_TIERS],
    #[serde(default)]
    pub half_boxes: [u16; N_TIERS],
    #[serde(default)]
    pub lids: [u16; N_TIERS],
    #[serde(default)]
    pub floors: [u16; N_TIERS],
}

/// Yard-slot offsets (in tiles) from the apiary's base position. Hives are laid
/// out in a **readable cluster** a few tiles apart — legible on screen, not to
/// real scale — while their foragers fan out across the surrounding landscape.
pub const YARD_SLOTS: [(i32, i32); MAX_HIVES_PER_APIARY] = [
    (0, 0),
    (4, 0),
    (-4, 0),
    (0, 4),
    (0, -4),
    (4, 4),
    (-4, -4),
    (4, -4),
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
    /// Spare boxes/lids/floors bought into this apiary, ready to build with.
    #[serde(default)]
    pub stores: Stores,
}

impl Apiary {
    /// A new apiary seeded with a single starter hive.
    pub fn with_hive(hive: Hive) -> Self {
        Apiary {
            hives: vec![hive],
            stores: Stores::default(),
        }
    }

    /// Whether the apiary has reached its hive capacity.
    pub fn is_full(&self) -> bool {
        self.hives.len() >= MAX_HIVES_PER_APIARY
    }

    /// The yard-slot offset the next added hive should occupy, or `None` when
    /// the apiary is full.
    pub fn next_slot_offset(&self) -> Option<(i32, i32)> {
        YARD_SLOTS.get(self.hives.len()).copied()
    }
}
