//! Shared hexagon geometry for the graphical front-end.
//!
//! One polygon primitive ([`draw_hex`]) is reused by both the honeycomb view
//! and the overworld. The two views place their hexes differently:
//!
//! * The **comb** uses an *offset* layout ([`offset_center`]) so the frame reads
//!   as a tidy rectangle of cells.
//! * The **overworld** uses an *axial* layout ([`axial_center`] / [`axial_pick`])
//!   which is a straight linear map from tile coordinates to pixels — so bees
//!   flying in straight lines through tile-space still look straight on screen,
//!   and every tile sits exactly on a hex centre.
//!
//! All hexes are pointy-top.

use egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2, pos2, vec2};

/// √3, precomputed for the pointy-top hex maths.
pub const SQRT3: f32 = 1.732_050_8;

/// The six corners of a pointy-top hexagon of the given `size` (centre-to-corner
/// radius), starting at the top point and going clockwise.
pub fn hex_corners(center: Pos2, size: f32) -> Vec<Pos2> {
    (0..6)
        .map(|i| {
            let a = std::f32::consts::PI / 180.0 * (60.0 * i as f32 - 90.0);
            pos2(center.x + size * a.cos(), center.y + size * a.sin())
        })
        .collect()
}

/// Draw a filled, outlined hexagon. This is the one primitive both hex views
/// share.
pub fn draw_hex(painter: &Painter, center: Pos2, size: f32, fill: Color32, stroke: Stroke) {
    painter.add(Shape::convex_polygon(hex_corners(center, size), fill, stroke));
}

/// Offset ("odd rows shifted right by half a cell") centre for a comb cell at
/// grid position `(col, row)`. Produces a rectangular honeycomb.
pub fn offset_center(origin: Pos2, size: f32, col: usize, row: usize) -> Pos2 {
    let w = SQRT3 * size;
    let x = origin.x + col as f32 * w + (row % 2) as f32 * (w * 0.5) + w * 0.5;
    let y = origin.y + row as f32 * 1.5 * size + size;
    pos2(x, y)
}

/// Linear (origin-free) part of the axial transform: a tile-space vector `(q, r)`
/// expressed in pixels. Being linear, straight lines in tile-space stay straight.
pub fn axial_vec(size: f32, q: f32, r: f32) -> Vec2 {
    vec2(size * SQRT3 * (q + r * 0.5), size * 1.5 * r)
}

/// Screen position of axial tile-space coordinate `(q, r)`.
pub fn axial_center(origin: Pos2, size: f32, q: f32, r: f32) -> Pos2 {
    origin + axial_vec(size, q, r)
}

/// Inverse of [`axial_vec`]: a pixel vector back to a tile-space vector.
pub fn inv_axial(size: f32, v: Vec2) -> Vec2 {
    let r = v.y / (1.5 * size);
    let q = v.x / (size * SQRT3) - r * 0.5;
    vec2(q, r)
}

/// The tile whose cell contains screen point `p`, using *floor* semantics to
/// match the simulation's `pos as i32` reveal (tile `(x, y)` owns `[x, x+1)`).
pub fn axial_pick(origin: Pos2, size: f32, p: Pos2) -> (i32, i32) {
    let c = inv_axial(size, p - origin);
    (c.x.floor() as i32, c.y.floor() as i32)
}
