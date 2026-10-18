//! Shared hexagon geometry for the graphical front-end.
//!
//! Both hex views share one polygon primitive but lay their hexes out
//! differently, and with different orientations:
//!
//! * The **comb** uses *pointy-top* hexes in an *offset* layout
//!   ([`offset_center`]) so the frame reads as a tidy rectangle of cells. The
//!   comb is still stored as a rectangular grid of cells, so this layout
//!   remains a cosmetic remap. Drawing the cells themselves — the lit wax
//!   socket and what is in it — belongs to [`super::wax`].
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

/// The unit hexagon: `(cos, sin)` of 0°, 60°, … 300°, which is every corner
/// direction a hexagon ever has, written out once.
///
/// A hexagon's corners are the same six directions however big it is and
/// wherever it sits, so there is nothing per-hexagon for a `cos` and a `sin` to
/// discover. The overworld puts tens of thousands of hexes on screen at once
/// and was paying twelve transcendental calls for each of them to re-derive
/// these same twelve numbers.
///
/// `cos 60° = 1/2` and `sin 60° = √3/2` exactly, so the table is written from
/// those closed forms rather than from a `f32` evaluation of the trig.
const UNIT_HEX: [(f32, f32); 6] = [
    (1.0, 0.0),
    (0.5, SQRT3_2),
    (-0.5, SQRT3_2),
    (-1.0, 0.0),
    (-0.5, -SQRT3_2),
    (0.5, -SQRT3_2),
];

/// √3/2 = sin 60°, the half-height of a unit hexagon.
const SQRT3_2: f32 = SQRT3 / 2.0;

/// The six corners of a hexagon of the given `size` (centre-to-corner radius),
/// starting `start_deg` degrees off the +x axis and stepping 60° clockwise.
///
/// Returned as an array rather than a `Vec`: the bulk callers run this per
/// hexagon and the allocation was the other half of the per-hex cost.
fn corners(center: Pos2, size: f32, start_deg: f32) -> [Pos2; 6] {
    // Rotating the table costs one `cos` and one `sin` for the whole hexagon
    // instead of two per corner, and nothing at all at the one orientation the
    // views actually ask for.
    let (sn, cs) = if start_deg == 0.0 {
        (0.0, 1.0)
    } else {
        (std::f32::consts::PI / 180.0 * start_deg).sin_cos()
    };
    UNIT_HEX.map(|(ux, uy)| {
        pos2(
            center.x + size * (ux * cs - uy * sn),
            center.y + size * (ux * sn + uy * cs),
        )
    })
}

/// Draw a filled, outlined *flat-top* hexagon (a flat edge at the top). Used by
/// the overworld.
pub fn draw_hex_flat(painter: &Painter, center: Pos2, size: f32, fill: Color32, stroke: Stroke) {
    painter.add(Shape::convex_polygon(
        corners(center, size, 0.0).to_vec(),
        fill,
        stroke,
    ));
}

/// The outline of a flat-top hexagon on its own, with no fill, so the
/// overworld can lay its tile grid over the single batched mesh its fills go
/// into rather than drawing each cell as a separate filled polygon.
pub fn hex_outline_flat(center: Pos2, size: f32, stroke: Stroke) -> Shape {
    Shape::convex_polygon(
        corners(center, size, 0.0).to_vec(),
        Color32::TRANSPARENT,
        stroke,
    )
}

/// Append a filled flat-top hexagon to `mesh` — the cheap bulk path for the
/// overworld, which can put tens of thousands of hexes on screen at once. Six
/// vertices and four triangles straight into one shared mesh: no per-shape
/// allocation and no anti-aliased path building for the tessellator to redo
/// every frame.
///
/// The fill is shaded *across* the hexagon rather than
/// *across* the hexagon rather than laid down flat — each corner is brightened or darkened by how far it lies
/// along `tilt`, a screen-space direction whose length says how hard.
///
/// This is what turns the map from a mosaic of coloured cells into ground with
/// a surface to it. A tile on a slope is lighter on the uphill side and darker
/// on the downhill one, so neighbouring hexes join into a continuous hillside
/// instead of a staircase of flat chips — and it costs nothing, because the six
/// vertices a hexagon already needs simply carry six colours instead of one.
pub fn hex_mesh_tilted(mesh: &mut Mesh, center: Pos2, size: f32, fill: Color32, tilt: Vec2) {
    let base = mesh.vertices.len() as u32;
    for p in corners(center, size, 0.0) {
        // The corner's own direction from the centre, dotted with the tilt.
        let d = (p - center) / size;
        let f = 1.0 + (d.x * tilt.x + d.y * tilt.y);
        let g = |x: u8| (x as f32 * f).clamp(0.0, 255.0) as u8;
        let color = Color32::from_rgb(g(fill.r()), g(fill.g()), g(fill.b()));
        mesh.vertices.push(Vertex {
            pos: p,
            uv: WHITE_UV,
            color,
        });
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

/// Where to draw something that is *moving over* the comb, rather than a cell
/// of it.
///
/// The honeycomb's odd rows are staggered half a column across, and
/// [`offset_center`] applies it with `row % 2`. For a cell that
/// is exact, because its row is a whole number. A creature's row is continuous,
/// though, and the version of this that creatures used took the stagger from a
/// cosine of the row so as to blend the half-cell step smoothly between rows.
/// A cosine of a continuous row is a *sine wave*: every bee walking
/// up or down the comb was swept half a column from side to side, one full
/// cycle every two rows, with the amplitude at its worst for the couriers who
/// walk straight up from the entrance and straight back down.
///
/// That was the weave. It could never have been fixed in the simulation, or in
/// the gait, or in the heading, because the path the bee was drawn along really
/// was a wave and everything downstream was faithfully following it.
///
/// Creatures therefore sit on the stagger's average instead. A bee stands up to
/// a quarter of a column off the exact centre of the cell she is on, which at
/// the size these are drawn is not something you can see; the weave very much
/// was.
pub fn comb_creature_point(origin: Pos2, size: f32, col: f32, row: f32) -> Pos2 {
    let w = SQRT3 * size;
    pos2(
        origin.x + col * w + 0.25 * w + w * 0.5,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The corner table against the trigonometry it replaced.
    ///
    /// The table is the whole of the hexagon's geometry now, so it is checked
    /// against the closed form it was derived from — at several sizes, several
    /// centres and every orientation, not only the one the views ask for, since
    /// the rotation path is what a new caller would reach for.
    #[test]
    fn table_corners_match_the_trigonometry_they_replaced() {
        fn by_trig(center: Pos2, size: f32, start_deg: f32) -> Vec<Pos2> {
            (0..6)
                .map(|i| {
                    let a = std::f32::consts::PI / 180.0 * (60.0 * i as f32 + start_deg);
                    pos2(center.x + size * a.cos(), center.y + size * a.sin())
                })
                .collect()
        }
        for center in [pos2(0.0, 0.0), pos2(-120.5, 73.25), pos2(1600.0, 1000.0)] {
            for size in [0.5_f32, 2.0, 13.75, 400.0] {
                for start in [0.0_f32, 30.0, 45.0, 90.0, 180.0, -60.0, 337.5] {
                    let want = by_trig(center, size, start);
                    let got = corners(center, size, start);
                    for (w, g) in want.iter().zip(got.iter()) {
                        // Scaled by the radius: the corner is a `size`-long
                        // vector, so its absolute error grows with it.
                        let tol = 1e-4 * size.max(1.0);
                        assert!(
                            (w.x - g.x).abs() <= tol && (w.y - g.y).abs() <= tol,
                            "size={size} start={start} centre={center:?}: {w:?} vs {g:?}"
                        );
                    }
                }
            }
        }
    }

    /// A hexagon's corners are a hexagon: six points, all one radius out, 60°
    /// apart. Pins the table itself rather than its agreement with a formula.
    #[test]
    fn the_unit_hexagon_is_regular() {
        for (ux, uy) in UNIT_HEX {
            assert!(
                (ux * ux + uy * uy - 1.0).abs() < 1e-6,
                "{ux},{uy} off-circle"
            );
        }
        for i in 0..6 {
            let (ax, ay) = UNIT_HEX[i];
            let (bx, by) = UNIT_HEX[(i + 1) % 6];
            // cos 60° = 1/2 between neighbouring corner directions.
            assert!((ax * bx + ay * by - 0.5).abs() < 1e-6);
        }
    }
}
