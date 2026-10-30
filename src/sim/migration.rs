//! Moving hives between apiaries to chase flows (ROADMAP §8).
//!
//! A move is booked during the day and happens overnight: at dusk the booked
//! hives are closed up (any forager still out is lost), loaded and driven to
//! the destination, and their entrances are opened there at dawn. The bees
//! spend their first day relearning where they live and forage less for it.
//!
//! There are no keepers yet, so the move needs nobody's time, only a vehicle
//! big enough for the hives and the fuel for the round trip.

use serde::{Deserialize, Serialize};

use crate::sim::Hive;
use crate::sim::hex;
use crate::sim::tasmania::KM_PER_HEX;
use crate::sim::time::{Clock, TICKS_PER_DAY};

/// Roads wind: the drive is this much longer than the straight line.
pub const ROAD_FACTOR: f32 = 1.3;
/// Average speed on the road, loaded, at night, km/h.
pub const DRIVE_KMH: f32 = 60.0;
/// How strongly a hive forages on its first day at a new site, while its
/// foragers learn where home is.
pub const REORIENT_FACTOR: f32 = 0.5;

/// A vehicle the operation can own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Vehicle {
    Ute,
    Truck,
    /// A truck with a forklift on the back: palletised hives go on and off a
    /// pallet at a time.
    Forklift,
}

impl Vehicle {
    pub const ALL: [Vehicle; 3] = [Vehicle::Ute, Vehicle::Truck, Vehicle::Forklift];

    pub fn name(self) -> &'static str {
        match self {
            Vehicle::Ute => "Ute",
            Vehicle::Truck => "Truck",
            Vehicle::Forklift => "Truck + forklift",
        }
    }

    /// Hives it carries in one trip.
    pub fn capacity(self) -> usize {
        match self {
            Vehicle::Ute => 2,
            Vehicle::Truck => 8,
            Vehicle::Forklift => 24,
        }
    }

    /// Purchase price. Placeholders for the balance pass, scaled against an
    /// apiary site ($250) and a nucleus colony ($260).
    pub fn cost(self) -> u64 {
        match self {
            Vehicle::Ute => 900,
            Vehicle::Truck => 2_400,
            Vehicle::Forklift => 5_500,
        }
    }

    /// Running cost per km driven, fuel and wear.
    pub fn per_km(self) -> f32 {
        match self {
            Vehicle::Ute => 0.25,
            Vehicle::Truck => 0.6,
            Vehicle::Forklift => 0.8,
        }
    }

    /// Minutes to load (or unload) one hive. By hand, two people lift a
    /// strapped hive; the forklift takes a pallet of four at once.
    pub fn minutes_per_hive(self) -> f32 {
        match self {
            Vehicle::Ute | Vehicle::Truck => 10.0,
            Vehicle::Forklift => 2.0,
        }
    }
}

/// Road distance between two map tiles, km.
pub fn road_km(a: (i32, i32), b: (i32, i32)) -> f32 {
    hex::distance(a, b) as f32 * KM_PER_HEX * ROAD_FACTOR
}

/// What a trip of `km` costs in `vehicle`: there and back again.
pub fn trip_cost(vehicle: Vehicle, km: f32) -> u64 {
    (2.0 * km * vehicle.per_km()).round() as u64
}

fn minutes_to_ticks(m: f32) -> u64 {
    (m * TICKS_PER_DAY as f32 / 1440.0).round() as u64
}

/// When a move of `hives` hives over `km` that sets off at `dusk` reaches its
/// new yard: loaded, driven and unloaded, and opened at the next dawn, or as
/// soon after as the hives are off the truck.
pub fn arrival(clock: &Clock, dusk: u64, vehicle: Vehicle, hives: usize, km: f32) -> u64 {
    let handling = 2.0 * vehicle.minutes_per_hive() * hives as f32;
    let drive = km / DRIVE_KMH * 60.0;
    let unloaded = dusk + minutes_to_ticks(handling + drive);
    let mut at_dusk = *clock;
    at_dusk.tick = dusk;
    unloaded.max(at_dusk.next_sunrise())
}

/// Where a move is up to.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Stage {
    /// Waiting for dusk; the hives are still at work in their old yard,
    /// tagged with the move's id ([`Hive::bound_for`]).
    Booked,
    /// On the road, the hives aboard: left at `left`, opens up at `arrive`.
    OnRoad {
        left: u64,
        arrive: u64,
        cargo: Vec<Hive>,
    },
}

/// A move of hives from one apiary to another.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Move {
    pub id: u32,
    /// Index into `App::vehicles`.
    pub vehicle: usize,
    /// Apiary indices.
    pub from: usize,
    pub to: usize,
    /// Hives booked; the cargo can be fewer if some die before dusk.
    pub hives: usize,
    pub km: f32,
    pub stage: Stage,
}

impl Move {
    /// The hives aboard, if it is on the road.
    pub fn cargo(&self) -> &[Hive] {
        match &self.stage {
            Stage::Booked => &[],
            Stage::OnRoad { cargo, .. } => cargo,
        }
    }

    pub fn cargo_mut(&mut self) -> &mut [Hive] {
        match &mut self.stage {
            Stage::Booked => &mut [],
            Stage::OnRoad { cargo, .. } => cargo,
        }
    }

    pub fn on_road(&self) -> bool {
        matches!(self.stage, Stage::OnRoad { .. })
    }

    /// How far along the road it is, 0 (not yet left) to 1 (arrived).
    pub fn progress(&self, now: u64) -> f32 {
        match self.stage {
            Stage::Booked => 0.0,
            Stage::OnRoad { left, arrive, .. } => (now.saturating_sub(left) as f32
                / arrive.saturating_sub(left).max(1) as f32)
                .min(1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overnight_move_opens_at_dawn_unless_the_trip_runs_past_it() {
        let mut c = Clock::default();
        c.tick = c.next_dusk();
        let dusk = c.tick;
        let dawn = c.next_sunrise();
        assert!(dawn > dusk && dawn - dusk < TICKS_PER_DAY);

        // A short hop is unloaded long before dawn, so it opens at dawn.
        assert_eq!(arrival(&c, dusk, Vehicle::Truck, 4, 50.0), dawn);
        // A full ute-load across the island, by hand, still makes dawn; a
        // truck with 24 hives' worth of handling by hand would not, which is
        // what the forklift is for.
        let far = 400.0;
        assert_eq!(arrival(&c, dusk, Vehicle::Ute, 2, far), dawn);
        let slow = dusk + minutes_to_ticks(2.0 * 10.0 * 24.0 + far / DRIVE_KMH * 60.0);
        let fast = arrival(&c, dusk, Vehicle::Forklift, 24, far);
        assert!(slow > dawn, "the test needs a trip that runs past dawn");
        assert!(fast < slow);
    }

    #[test]
    fn a_trip_costs_the_round_trip() {
        assert_eq!(trip_cost(Vehicle::Truck, 100.0), 120);
        assert!(road_km((0, 0), (10, 0)) > 10.0 * KM_PER_HEX);
    }
}
