use serde::{Deserialize, Serialize};

/// A continuous 2D position/vector in the world space of the hex grid, where
/// neighbouring tiles sit exactly `1.0` apart (see [`crate::sim::hex`]).
/// Conversion from a tile — `Vec2::from((col, row))`, the tile's centre — lives
/// with that geometry in [`crate::sim::hex`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Linear interpolation from `self` to `other` by factor `t` (0..=1).
    pub fn lerp(self, other: Vec2, t: f32) -> Vec2 {
        let t = t.clamp(0.0, 1.0);
        Vec2::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }

    pub fn dist(self, other: Vec2) -> f32 {
        let dx = other.x - self.x;
        let dy = other.y - self.y;
        (dx * dx + dy * dy).sqrt()
    }
}

/// Stable, deterministic hash producing a value in [0, 1). Used for
/// reproducible per-tile dot placement (foliage / flowers) so the world
/// looks the same every frame without storing per-dot data.
pub fn hash01(x: i32, y: i32, k: u32) -> f32 {
    let mut h: u32 = 0x9E3779B9;
    h ^= (x as u32).wrapping_mul(0x85EB_CA6B);
    h = h.rotate_left(13);
    h ^= (y as u32).wrapping_mul(0xC2B2_AE35);
    h = h.rotate_left(13);
    h ^= k.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h as f32) / (u32::MAX as f32)
}
