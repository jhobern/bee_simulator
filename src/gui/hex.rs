//! Shared hexagon geometry for the graphical front-end.
//!
//! Both hex views share one polygon primitive but lay their hexes out
//! differently, and with different orientations:
//!
//! * The **comb** uses *pointy-top* hexes in an *offset* layout
//!   ([`offset_center`] + [`draw_hex`]) so the frame reads as a tidy rectangle
//!   of cells. The comb is still stored as a rectangular grid of cells, so this
//!   layout remains a cosmetic remap.
//! * The **overworld** uses *flat-top* hexes ([`HexView`] + [`draw_hex_flat`])
//!   laid out straight from the simulation's own hex grid ([`crate::sim::hex`]),
//!   which is odd-q offset: columns run straight down and odd columns sit half a
//!   hex lower.
//!
//! Because the simulation is itself hexagonal, the overworld transform is a
//! plain linear pan/zoom of its world space. Straight flights are straight on
//! screen, a bee sits on exactly the hex the simulation has it over, and the
//! fog it lifts is exactly the hexes it crossed.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

use crate::geometry::Vec2 as SimVec2;
use crate::sim::hex;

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

/// Append a filled flat-top hexagon to `mesh` — the cheap bulk path for the
/// overworld, which can put tens of thousands of hexes on screen at once.
///
/// Six vertices and four triangles, straight into one shared mesh: no outline,
/// no per-shape allocation and no anti-aliased path building, which is what the
/// tessellator would otherwise redo for every hex, every frame.
pub fn hex_mesh(mesh: &mut Mesh, center: Pos2, size: f32, fill: Color32) {
    let base = mesh.vertices.len() as u32;
    for p in corners(center, size, 0.0) {
        mesh.vertices.push(Vertex { pos: p, uv: WHITE_UV, color: fill });
    }
    for i in 1..5 {
        mesh.add_triangle(base, base + i, base + i + 1);
    }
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

/// A view transform for the overworld: maps the simulation's continuous world
/// space onto screen pixels, panned so world point `cam` sits at screen point
/// `center` and scaled so each hex has centre-to-corner radius `size` pixels.
///
/// The simulation *is* hexagonal (see [`crate::sim::hex`]): it stores tiles in
/// an odd-q offset grid and does all its geometry in a world space where
/// neighbouring hexes sit exactly `1.0` apart. So this view is a plain,
/// uniform pan/zoom — no stagger, no per-column fudge, no separate paths for
/// tiles and bees. A hex is drawn where the simulation says it is, a bee is
/// drawn where the simulation says it is, and a click resolves to the hex the
/// simulation would put that point in.
pub struct HexView {
    center: Pos2,
    cam: Vec2,
    size: f32,
}

impl HexView {
    pub fn new(center: Pos2, cam: Vec2, size: f32) -> Self {
        Self { center, cam, size }
    }

    /// Pixels per world unit. Neighbouring hex centres are `1.0` apart in world
    /// space and `√3 · size` apart on screen.
    fn ppu(size: f32) -> f32 {
        SQRT3 * size
    }

    /// Screen pixel for a continuous world-space point — a bee, a flight, or a
    /// tile centre.
    pub fn to_screen(&self, p: Vec2) -> Pos2 {
        self.center + (p - self.cam) * Self::ppu(self.size)
    }

    /// Screen centre of hex `(x, y)`.
    pub fn tile_center(&self, x: i32, y: i32) -> Pos2 {
        let c = hex::center(x, y);
        self.to_screen(vec2(c.x, c.y))
    }

    /// World-space point under screen pixel `s`.
    pub fn to_world(&self, s: Pos2) -> Vec2 {
        (s - self.center) / Self::ppu(self.size) + self.cam
    }

    /// The hex whose hexagon contains screen point `s` — the same cell the
    /// simulation would credit a bee at that point to.
    pub fn pick(&self, s: Pos2) -> (i32, i32) {
        let w = self.to_world(s);
        hex::hex_at(SimVec2::new(w.x, w.y))
    }

    /// New camera after dragging the map by `drag_px` pixels.
    pub fn panned(&self, drag_px: Vec2) -> Vec2 {
        self.cam - drag_px / Self::ppu(self.size)
    }

    /// New `(cam, size)` after zooming to `new_size` about screen point
    /// `pointer`, keeping the point under the pointer fixed.
    pub fn zoomed(&self, pointer: Pos2, new_size: f32) -> (Vec2, f32) {
        let p0 = self.to_world(pointer);
        (p0 - (pointer - self.center) / Self::ppu(new_size), new_size)
    }

    /// Inclusive hex bounds `(min_x, min_y, max_x, max_y)` whose cells could
    /// touch `rect`, so the overworld draw loop can scan only the visible
    /// window instead of the entire grid (which is millions of hexes for the
    /// Tasmania map). Padded by a cell to cover hexes poking in from just
    /// outside; the caller still clamps to the real grid extent.
    pub fn visible_bounds(&self, rect: Rect) -> (i32, i32, i32, i32) {
        let a = self.to_world(rect.left_top());
        let b = self.to_world(rect.right_bottom());
        (
            (a.x / hex::COL_STEP).floor() as i32 - 1,
            a.y.floor() as i32 - 1,
            (b.x / hex::COL_STEP).ceil() as i32 + 1,
            b.y.ceil() as i32 + 1,
        )
    }
}
