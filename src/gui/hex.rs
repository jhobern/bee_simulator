//! Shared hexagon geometry for the graphical front-end.
//!
//! Both hex views share one polygon primitive but lay their hexes out
//! differently, and with different orientations:
//!
//! * The **comb** uses *pointy-top* hexes in an *offset* layout
//!   ([`offset_center`] + [`draw_hex`]) so the frame reads as a tidy rectangle
//!   of cells.
//! * The **overworld** uses *flat-top* hexes in an *offset* ("brick-wall")
//!   layout ([`HexView`] + [`draw_hex_flat`]): columns run straight down and
//!   odd columns are nudged half a hex lower, so the map reads as a rectangular
//!   hex grid rather than a sheared rhombus.
//!
//! The overworld layout is deliberately *not* a linear map, which is what keeps
//! it from looking skewed. The price is that a bee flying a straight line in the
//! simulation's tile-space weaves very gently on screen (by at most half a hex)
//! as it crosses columns.

use egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2, pos2, vec2};

/// √3, precomputed for the hex maths.
pub const SQRT3: f32 = 1.732_050_8;

/// The six corners of a hexagon of the given `size` (centre-to-corner radius),
/// starting `start_deg` degrees off the +x axis and stepping 60° clockwise.
fn corners(center: Pos2, size: f32, start_deg: f32) -> Vec<Pos2> {
    (0..6)
        .map(|i| {
            let a = std::f32::consts::PI / 180.0 * (60.0 * i as f32 + start_deg);
            pos2(center.x + size * a.cos(), center.y + size * a.sin())
        })
        .collect()
}

/// Draw a filled, outlined *pointy-top* hexagon (a corner at the top). Used by
/// the comb.
pub fn draw_hex(painter: &Painter, center: Pos2, size: f32, fill: Color32, stroke: Stroke) {
    painter.add(Shape::convex_polygon(corners(center, size, -90.0), fill, stroke));
}

/// Draw a filled, outlined *flat-top* hexagon (a flat edge at the top). Used by
/// the overworld.
pub fn draw_hex_flat(painter: &Painter, center: Pos2, size: f32, fill: Color32, stroke: Stroke) {
    painter.add(Shape::convex_polygon(corners(center, size, 0.0), fill, stroke));
}

/// Offset ("odd rows shifted right by half a cell") centre for a comb cell at
/// grid position `(col, row)`. Produces a rectangular honeycomb of pointy-top
/// hexes.
pub fn offset_center(origin: Pos2, size: f32, col: usize, row: usize) -> Pos2 {
    let w = SQRT3 * size;
    let x = origin.x + col as f32 * w + (row % 2) as f32 * (w * 0.5) + w * 0.5;
    let y = origin.y + row as f32 * 1.5 * size + size;
    pos2(x, y)
}

/// A view transform for the overworld: maps the simulation's continuous
/// tile-space onto screen pixels using a flat-top, offset ("brick-wall") hex
/// layout, panned so tile-space point `cam` sits at screen point `center` and
/// scaled so each hex has centre-to-corner radius `size` pixels.
///
/// The simulation centres tile `(x, y)` at `(x + 0.5, y + 0.5)` (see
/// `Vec2::from`), so feeding a tile's centre — or a bee's raw position — through
/// [`HexView::to_screen`] places it correctly. Odd columns are nudged half a hex
/// downward, which makes the map non-linear; hence a straight tile-space flight
/// weaves gently on screen.
pub struct HexView {
    center: Pos2,
    cam: Vec2,
    size: f32,
}

/// Smooth, period-2 column offset: `0` at even tile-centre columns and `1` at
/// odd ones, ramping continuously between so bees don't jump as they cross a
/// column boundary. At a tile centre (`px = x + 0.5`) it equals `x`'s parity.
fn col_offset(px: f32) -> f32 {
    (1.0 - (std::f32::consts::PI * (px - 0.5)).cos()) * 0.5
}

impl HexView {
    pub fn new(center: Pos2, cam: Vec2, size: f32) -> Self {
        Self { center, cam, size }
    }

    /// Raw (origin-free) map of a tile-space point to a pixel vector: a linear
    /// scaling plus the per-column vertical "brick-wall" nudge.
    fn raw(size: f32, p: Vec2) -> Vec2 {
        vec2(
            p.x * 1.5 * size,
            p.y * SQRT3 * size + col_offset(p.x) * SQRT3 * size * 0.5,
        )
    }

    /// Inverse of [`HexView::raw`]. The vertical nudge depends only on the
    /// horizontal coordinate, so the inverse is exact.
    fn inv_raw(size: f32, v: Vec2) -> Vec2 {
        let px = v.x / (1.5 * size);
        let py = (v.y - col_offset(px) * SQRT3 * size * 0.5) / (SQRT3 * size);
        vec2(px, py)
    }

    /// Tile-space point → screen pixel.
    pub fn to_screen(&self, p: Vec2) -> Pos2 {
        self.center + (Self::raw(self.size, p) - Self::raw(self.size, self.cam))
    }

    /// Screen pixel → continuous tile-space point.
    pub fn to_tile(&self, s: Pos2) -> Vec2 {
        Self::inv_raw(self.size, Self::raw(self.size, self.cam) + (s - self.center))
    }

    /// The integer tile whose square cell contains screen point `s`, using
    /// *floor* semantics to match the simulation's `pos as i32` reveal
    /// (tile `(x, y)` owns `[x, x+1) × [y, y+1)`).
    pub fn pick(&self, s: Pos2) -> (i32, i32) {
        let t = self.to_tile(s);
        (t.x.floor() as i32, t.y.floor() as i32)
    }

    /// New camera after dragging the map by `drag_px` pixels, so the grabbed
    /// point tracks the pointer. Horizontal panning is exact; the vertical
    /// nudge's sub-pixel curvature is ignored (imperceptible per frame).
    pub fn panned(&self, drag_px: Vec2) -> Vec2 {
        self.cam - vec2(drag_px.x / (1.5 * self.size), drag_px.y / (SQRT3 * self.size))
    }

    /// New `(cam, size)` after zooming to `new_size` about screen point
    /// `pointer`, keeping the tile under the pointer fixed.
    pub fn zoomed(&self, pointer: Pos2, new_size: f32) -> (Vec2, f32) {
        let p0 = self.to_tile(pointer);
        let target = Self::raw(new_size, p0) - (pointer - self.center);
        (Self::inv_raw(new_size, target), new_size)
    }
}
