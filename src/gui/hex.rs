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

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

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

/// Continuous counterpart of [`offset_center`]: the screen point for a
/// *fractional* comb position `(col, row)`, used to place crawling hall bees,
/// loafing drones and the queen smoothly over the honeycomb. The odd-row
/// half-cell shift is blended smoothly across rows — it matches
/// [`offset_center`] exactly at integer rows — so a bee walking between rows
/// glides instead of hopping half a cell sideways as it crosses each one.
pub fn comb_point(origin: Pos2, size: f32, col: f32, row: f32) -> Pos2 {
    let w = SQRT3 * size;
    let stagger = 0.25 * (1.0 - (std::f32::consts::PI * row).cos());
    pos2(
        origin.x + col * w + stagger * w + w * 0.5,
        origin.y + row * 1.5 * size + size,
    )
}

/// A view transform for the overworld: maps the simulation's continuous
/// tile-space onto screen pixels using a flat-top, offset ("brick-wall") hex
/// layout, panned so tile-space point `cam` sits at screen point `center` and
/// scaled so each hex has centre-to-corner radius `size` pixels.
///
/// The camera is a *pure linear* pan/zoom, so straight lines stay straight and
/// nothing wobbles as you pan. The brick-wall stagger that un-skews the map is
/// applied to fixed grid features (tiles, cursor, markers) via
/// [`HexView::tile_center`], and to bees via [`HexView::bee_point`] — which
/// nudges a bee onto the same staggered cell so it sits on its apiary or flower,
/// while a flight still traces a single straight line between its endpoints (the
/// stagger is blended once across the trip, so there is no per-column weave).
///
/// The simulation centres tile `(x, y)` at `(x + 0.5, y + 0.5)` (see
/// `Vec2::from`), so feeding a tile's centre — or a bee's raw position — through
/// these maps places it correctly.
pub struct HexView {
    center: Pos2,
    cam: Vec2,
    size: f32,
}

impl HexView {
    pub fn new(center: Pos2, cam: Vec2, size: f32) -> Self {
        Self { center, cam, size }
    }

    /// Linear (un-staggered) map of a tile-space vector to a pixel vector.
    fn lin(size: f32, p: Vec2) -> Vec2 {
        vec2(p.x * 1.5 * size, p.y * SQRT3 * size)
    }

    /// Inverse of [`HexView::lin`].
    fn inv_lin(size: f32, v: Vec2) -> Vec2 {
        vec2(v.x / (1.5 * size), v.y / (SQRT3 * size))
    }

    /// Vertical "brick-wall" nudge in pixels for integer column `col`: odd
    /// columns sit half a hex lower. Applied to fixed grid features so the map
    /// reads as a rectangular hex grid — never to bees, so their flight is
    /// perfectly straight.
    fn col_shift(&self, col: i32) -> f32 {
        col.rem_euclid(2) as f32 * SQRT3 * self.size * 0.5
    }

    /// Screen pixel for a continuous tile-space point on the *un-staggered*
    /// grid. Used for bees, so they fly a straight, smooth line.
    pub fn to_screen(&self, p: Vec2) -> Pos2 {
        self.center + (Self::lin(self.size, p) - Self::lin(self.size, self.cam))
    }

    /// Screen centre of integer tile `(x, y)` in the staggered brick-wall
    /// layout. Used for tiles, the cursor and apiary markers.
    pub fn tile_center(&self, x: i32, y: i32) -> Pos2 {
        self.to_screen(vec2(x as f32 + 0.5, y as f32 + 0.5)) + vec2(0.0, self.col_shift(x))
    }

    /// Screen point for a bee standing on the tile that contains continuous
    /// tile-space point `p`: the plain linear position nudged by that tile's
    /// column stagger, so the bee sits on the very same staggered cell the
    /// terrain is drawn on — exactly on its apiary marker or the flower it is
    /// working, rather than the half-a-hex offset a purely linear map leaves.
    ///
    /// For a bee in flight, apply this to each endpoint and lerp the two screen
    /// points: the result is still a single straight line (the stagger is
    /// blended once across the whole trip, not per column, so there is no
    /// column-by-column weave) that lands precisely on both tiles' centres.
    pub fn bee_point(&self, p: Vec2) -> Pos2 {
        self.to_screen(p) + vec2(0.0, self.col_shift(p.x.floor() as i32))
    }

    /// The integer tile whose cell contains screen point `s`, using *floor*
    /// semantics to match the simulation's `pos as i32` reveal (tile `(x, y)`
    /// owns `[x, x+1) × [y, y+1)`). The column stagger only shifts `y`, so the
    /// column is resolved first and then undone before resolving the row.
    pub fn pick(&self, s: Pos2) -> (i32, i32) {
        let tx = (s.x - self.center.x) / (1.5 * self.size) + self.cam.x;
        let col = tx.floor() as i32;
        let ty = (s.y - self.center.y - self.col_shift(col)) / (SQRT3 * self.size) + self.cam.y;
        (col, ty.floor() as i32)
    }

    /// New camera after dragging the map by `drag_px` pixels.
    pub fn panned(&self, drag_px: Vec2) -> Vec2 {
        self.cam - Self::inv_lin(self.size, drag_px)
    }

    /// New `(cam, size)` after zooming to `new_size` about screen point
    /// `pointer`, keeping the point under the pointer fixed.
    pub fn zoomed(&self, pointer: Pos2, new_size: f32) -> (Vec2, f32) {
        let p0 = Self::inv_lin(self.size, pointer - self.center) + self.cam;
        let cam = Self::inv_lin(new_size, Self::lin(new_size, p0) - (pointer - self.center));
        (cam, new_size)
    }

    /// Inclusive integer tile bounds `(min_x, min_y, max_x, max_y)` whose cells
    /// could touch `rect`, so the overworld draw loop can scan only the visible
    /// window instead of the entire grid (which is millions of tiles for the
    /// Tasmania map). Derived by inverting the linear map at the rect corners and
    /// padding by one tile to cover the half-hex column stagger; the caller still
    /// clamps to the real grid extent.
    pub fn visible_bounds(&self, rect: Rect) -> (i32, i32, i32, i32) {
        let inv = |s: Pos2| Self::inv_lin(self.size, s - self.center) + self.cam;
        let a = inv(rect.left_top());
        let b = inv(rect.right_bottom());
        (
            a.x.floor() as i32 - 1,
            a.y.floor() as i32 - 1,
            b.x.ceil() as i32 + 1,
            b.y.ceil() as i32 + 1,
        )
    }
}
