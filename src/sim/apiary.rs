use serde::{Deserialize, Serialize};

use crate::sim::Hive;

/// A bounded yard that holds zero or more hives.
///
/// For now an apiary is simply the container that replaces the game's former
/// single hive, so play is unchanged. Its own local forage landscape, shared
/// beekeeping stores, honey/jar economy and level-of-detail forager pool are
/// layered on in later phases (see the design doc, §3 and §5).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Apiary {
    pub hives: Vec<Hive>,
}

impl Apiary {
    /// A new apiary seeded with a single starter hive.
    pub fn with_hive(hive: Hive) -> Self {
        Apiary { hives: vec![hive] }
    }
}
