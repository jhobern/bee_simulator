use serde::{Deserialize, Serialize};

use crate::sim::Hive;

/// The most hives a single apiary can hold (design §2 / §6.4).
pub const MAX_HIVES_PER_APIARY: usize = 8;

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
}

impl Apiary {
    /// A new apiary seeded with a single starter hive.
    pub fn with_hive(hive: Hive) -> Self {
        Apiary { hives: vec![hive] }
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
