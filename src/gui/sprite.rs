//! A small software rasteriser, and the sprite sheets it bakes.
//!
//! The game draws its small things — bees today, comb cells later — as vector
//! geometry, which is honest at any size and ruinously dear in quantity: a
//! crowd of five hundred is five hundred fans of triangles to build,
//! tessellate and (in the browser, every frame) upload. A textured quad is
//! four vertices however complicated the picture on it is, so once a thing is
//! only a few pixels across the cheapest accurate drawing of it is a
//! photograph of the expensive one.
//!
//! So this module bakes the expensive drawing once — lazily, on the first
//! frame that asks for it, and then kept for the life of the context — into a
//! single texture page. It does not know what it is drawing: it takes
//! triangles and a
//! colour and gives back an image. That is deliberate — the bee is its first
//! customer and the comb's cell tiers are meant to be its second — and it is
//! also what makes it testable, since a triangle covering a known rectangle
//! has an answer that can be written down.
//!
//! There is no image or rasterising dependency in the crate and this does not
//! add one. The shapes involved are convex fans and quads a few dozen texels
//! across, which is the easy case: a scanline fill over a bounding box with
//! the coverage supersampled is a page of code and runs in microseconds.

use egui::{Color32, ColorImage, Context, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};

/// How many subsamples across a texel the coverage is taken at, so `SUB * SUB`
/// in all.
///
/// Sixteen samples give coverage in seventeenths, which is finer than the eye
/// can tell apart in a single edge texel and leaves the sheet's own edges as
/// smooth as the tessellator's feathering makes the vector drawing's. Binary
/// coverage — the obvious first version — puts a staircase on every curve, and
/// a bee that goes jagged at small size looks worse than the vector one she
/// replaced, which would take the whole point of baking her away.
const SUB: usize = 4;

/// One group of triangles that share a colour, composited as a unit.
///
/// A unit and not one triangle at a time, because a fan's triangles meet along
/// shared edges: composited separately, each edge texel is blended twice and
/// the seam shows as a bright or dark line through the middle of what should
/// be a flat fill. Taking the coverage of the whole group first and
/// compositing once gives the union, which is what the fan meant.
pub struct Layer {
    /// Triangles in texel coordinates, with the texel's *centre* at
    /// `(x + 0.5, y + 0.5)`.
    pub tris: Vec<[Pos2; 3]>,
    /// The colour to lay down, premultiplied the way every `Color32` in egui
    /// is. Ignored when `erase` is set.
    pub color: Color32,
    /// Whether this group *removes* what is already there instead of adding to
    /// it, in proportion to its coverage.
    ///
    /// This is what lets a layered sprite be cut out of a layered drawing. A
    /// bee's wings are drawn under her abdomen; if the wings and the abdomen
    /// go on different quads — and they must, because the abdomen is tinted
    /// per bee and the wings are not — then the wing quad has to carry the
    /// hole the abdomen makes in it, or drawing the abdomen first and the
    /// wings second puts the wings back on top of her.
    pub erase: bool,
}

impl Layer {
    /// A group that lays `color` down.
    pub fn fill(color: Color32, tris: Vec<[Pos2; 3]>) -> Self {
        Self {
            tris,
            color,
            erase: false,
        }
    }

    /// A group that cuts the hole an opaque shape drawn later would make.
    pub fn hole(tris: Vec<[Pos2; 3]>) -> Self {
        Self {
            tris,
            color: Color32::TRANSPARENT,
            erase: true,
        }
    }
}

/// Fill `layers`, in order, into an image `size` texels across.
///
/// Anything falling outside the image is clipped rather than drawn, so a
/// caller that misjudges a cell gets a cropped sprite rather than a panic or a
/// neighbour with a bee's wing through it.
pub fn rasterise(size: [usize; 2], layers: &[Layer]) -> ColorImage {
    let [w, h] = size;
    // Premultiplied RGBA in 0..1, which is what the compositing below is in
    // terms of and what egui wants back at the end of it.
    let mut acc = vec![[0.0f32; 4]; w * h];
    // One bit per subsample, so a texel's coverage is a popcount. Reused
    // between layers rather than reallocated: sixty-odd cells each with a
    // handful of layers is otherwise a few hundred allocations for nothing.
    let mut mask = vec![0u16; w * h];
    const { assert!(SUB * SUB <= 16, "the coverage mask holds SUB*SUB bits") };

    for layer in layers {
        let mut touched: Option<(usize, usize, usize, usize)> = None;
        for tri in &layer.tris {
            let Some(bbox) = cover(tri, size, &mut mask) else {
                continue;
            };
            touched = Some(match touched {
                None => bbox,
                Some(t) => (
                    t.0.min(bbox.0),
                    t.1.min(bbox.1),
                    t.2.max(bbox.2),
                    t.3.max(bbox.3),
                ),
            });
        }
        let Some((x0, y0, x1, y1)) = touched else {
            continue;
        };
        let [sr, sg, sb, sa] = layer.color.to_array().map(|c| c as f32 / 255.0);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y * w + x;
                let bits = std::mem::take(&mut mask[i]);
                if bits == 0 {
                    continue;
                }
                let cov = bits.count_ones() as f32 / (SUB * SUB) as f32;
                let keep = 1.0 - cov * if layer.erase { 1.0 } else { sa };
                let d = &mut acc[i];
                for c in d.iter_mut() {
                    *c *= keep;
                }
                if !layer.erase {
                    d[0] += sr * cov;
                    d[1] += sg * cov;
                    d[2] += sb * cov;
                    d[3] += sa * cov;
                }
            }
        }
    }

    let pixels = acc
        .into_iter()
        .map(|[r, g, b, a]| {
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            Color32::from_rgba_premultiplied(q(r), q(g), q(b), q(a))
        })
        .collect();
    ColorImage::new(size, pixels)
}

/// Set the coverage bits one triangle contributes, and hand back the half-open
/// texel box it touched. `None` when it falls wholly outside the image.
fn cover(
    tri: &[Pos2; 3],
    size: [usize; 2],
    mask: &mut [u16],
) -> Option<(usize, usize, usize, usize)> {
    let [w, h] = size;
    let xs = [tri[0].x, tri[1].x, tri[2].x];
    let ys = [tri[0].y, tri[1].y, tri[2].y];
    let lo = |v: [f32; 3]| v.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = |v: [f32; 3]| v.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let (minx, maxx, miny, maxy) = (lo(xs), hi(xs), lo(ys), hi(ys));
    if !(minx.is_finite() && maxx.is_finite() && miny.is_finite() && maxy.is_finite()) {
        return None;
    }
    let x0 = (minx.floor().max(0.0) as usize).min(w);
    let y0 = (miny.floor().max(0.0) as usize).min(h);
    let x1 = ((maxx.ceil().max(0.0) as usize) + 1).min(w);
    let y1 = ((maxy.ceil().max(0.0) as usize) + 1).min(h);
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    // Edge functions, taken against the triangle's own winding so that either
    // winding fills. A degenerate triangle has zero area and fills nothing,
    // which is right: the drawing emits them for zero-length bars.
    let e = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let area = e(tri[0], tri[1], tri[2]);
    if area.abs() < 1e-9 {
        return None;
    }
    let sign = area.signum();
    let step = 1.0 / SUB as f32;
    for y in y0..y1 {
        for x in x0..x1 {
            let mut bits = 0u16;
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let p = pos2(
                        x as f32 + (sx as f32 + 0.5) * step,
                        y as f32 + (sy as f32 + 0.5) * step,
                    );
                    let inside = e(tri[0], tri[1], p) * sign >= 0.0
                        && e(tri[1], tri[2], p) * sign >= 0.0
                        && e(tri[2], tri[0], p) * sign >= 0.0;
                    if inside {
                        bits |= 1 << (sy * SUB + sx);
                    }
                }
            }
            mask[y * w + x] |= bits;
        }
    }
    Some((x0, y0, x1, y1))
}

/// Where each cell of a sheet sits on its page.
///
/// Worked out from the cell sizes alone, so a caller can know a cell's texture
/// coordinates without holding the texture — which is what lets the drawing
/// code emit a quad without being handed the sheet it will be drawn from.
#[derive(Clone, Debug)]
pub struct Packing {
    /// Top-left texel of each cell, in the order the sizes were given.
    pub cells: Vec<([usize; 2], usize)>,
    pub page: [usize; 2],
}

impl Packing {
    /// Shelf-pack square cells of the given sizes into a page `width` across.
    ///
    /// Shelves rather than anything cleverer because the input is a handful of
    /// sizes in descending runs; the packing is computed once and the waste is
    /// a few thousand texels.
    ///
    /// Unlike [`rasterise`], which clips a misjudged cell rather than panic,
    /// this refuses one: a cell wider than the page cannot be placed at all,
    /// and placing it anyway would hand [`bake`] a destination row that runs
    /// off the end of its own line and into the next — a sprite wrapped round
    /// the page, which no test of the drawing would read as anything but
    /// strange art. Latent today, with cells of 40 and 20 on a page of 256.
    pub fn new(sizes: &[usize], width: usize) -> Self {
        assert!(width > 0, "a page needs a width to pack across");
        assert!(
            !sizes.is_empty(),
            "an empty page has no texture coordinates"
        );
        let mut cells = Vec::with_capacity(sizes.len());
        let (mut x, mut y, mut shelf) = (0, 0, 0);
        for &s in sizes {
            assert!(
                s > 0 && s <= width,
                "a cell of {s} does not fit a page {width} across"
            );
            if x + s > width {
                x = 0;
                y += shelf;
                shelf = 0;
            }
            cells.push(([x, y], s));
            x += s;
            shelf = shelf.max(s);
        }
        let page = [width, y + shelf];
        Self { cells, page }
    }

    /// The texture coordinates of cell `i`, as a fraction of the page.
    pub fn uv(&self, i: usize) -> Rect {
        let ([x, y], s) = self.cells[i];
        let (pw, ph) = (self.page[0] as f32, self.page[1] as f32);
        Rect::from_min_size(
            pos2(x as f32 / pw, y as f32 / ph),
            vec2(s as f32 / pw, s as f32 / ph),
        )
    }
}

/// How many times `name` has been baked onto this context.
///
/// A sheet is baked once and kept for the life of the context; rebaking one
/// per frame would cost far more than the drawing it replaces, so the tests
/// watch this rather than take it on trust. Counted on the context and not in
/// a global, because the test suite runs several contexts at once.
#[cfg(test)]
pub(super) fn bakes(ctx: &Context, name: &str) -> usize {
    ctx.data(|d| d.get_temp::<usize>(egui::Id::new(("bakes", name))))
        .unwrap_or(0)
}

/// Bake one page and upload it.
///
/// `cells` are the layers of each cell, in the order the [`Packing`] was built
/// from, already expressed in that cell's own texel coordinates.
pub fn bake(ctx: &Context, name: &str, packing: &Packing, cells: &[Vec<Layer>]) -> TextureHandle {
    debug_assert_eq!(cells.len(), packing.cells.len());
    let [w, h] = packing.page;
    let mut page = ColorImage::new([w, h], vec![Color32::TRANSPARENT; w * h]);
    for (layers, &([x, y], s)) in cells.iter().zip(&packing.cells) {
        assert!(
            x + s <= w && y + s <= h,
            "cell {s} at ({x}, {y}) runs off a page {w} x {h}"
        );
        let cell = rasterise([s, s], layers);
        for row in 0..s {
            let dst = (y + row) * w + x;
            page.pixels[dst..dst + s].copy_from_slice(&cell.pixels[row * s..(row + 1) * s]);
        }
    }
    #[cfg(test)]
    ctx.data_mut(|d| {
        let id = egui::Id::new(("bakes", name));
        let n = d.get_temp::<usize>(id).unwrap_or(0);
        d.insert_temp(id, n + 1);
    });
    // Linear both ways. A cell is baked at about twice the size it is drawn
    // at, so what the sampler does on the way *down* is what decides whether
    // the sprite reads as the drawing it was taken from or as a smear of it.
    ctx.load_texture(name, page, TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<[Pos2; 3]> {
        vec![
            [pos2(x0, y0), pos2(x1, y0), pos2(x1, y1)],
            [pos2(x0, y0), pos2(x1, y1), pos2(x0, y1)],
        ]
    }

    /// A shape laid exactly on texel boundaries fills exactly those texels and
    /// no others — the one case where the answer can be written down.
    #[test]
    fn a_shape_on_the_grid_fills_exactly_the_texels_it_covers() {
        let img = rasterise(
            [8, 8],
            &[Layer::fill(
                Color32::from_rgb(255, 0, 0),
                quad(2.0, 3.0, 5.0, 6.0),
            )],
        );
        for y in 0..8 {
            for x in 0..8 {
                let p = img.pixels[y * 8 + x];
                let want = (2..5).contains(&x) && (3..6).contains(&y);
                assert_eq!(
                    p.a() == 255,
                    want,
                    "texel ({x}, {y}) came out {p:?}, wanted covered={want}"
                );
            }
        }
    }

    /// A single triangle, which is what the bee's fans are actually made of.
    #[test]
    fn a_triangle_fills_its_own_half_of_a_square() {
        let img = rasterise(
            [16, 16],
            &[Layer::fill(
                Color32::WHITE,
                vec![[pos2(0.0, 0.0), pos2(16.0, 0.0), pos2(0.0, 16.0)]],
            )],
        );
        let ink: u32 = img.pixels.iter().map(|p| p.a() as u32).sum();
        let half = 255 * 16 * 16 / 2;
        // Within a texel's worth of the exact half, which is as near as a
        // supersampled edge gets.
        assert!(
            (ink as i64 - half as i64).abs() < 255 * 16,
            "a half-covered 16x16 came to {ink} against {half}"
        );
    }

    /// An edge that falls across a texel covers part of it, and the stored
    /// alpha says so. Binary coverage is what makes a small sprite jagged.
    #[test]
    fn an_edge_texel_is_partly_covered_not_all_or_nothing() {
        let img = rasterise(
            [8, 8],
            &[Layer::fill(Color32::WHITE, quad(2.0, 2.4, 6.0, 5.0))],
        );
        let a = img.pixels[2 * 8 + 3].a();
        assert!(
            a > 0 && a < 255,
            "a texel 60% covered came out at alpha {a}, not a fraction"
        );
    }

    /// A shape outside the image clips rather than panicking or wrapping onto
    /// the far side of the page.
    #[test]
    fn a_shape_off_the_edge_is_clipped() {
        let img = rasterise(
            [8, 8],
            &[Layer::fill(Color32::WHITE, quad(-40.0, -40.0, 4.0, 4.0))],
        );
        assert_eq!(img.pixels[0].a(), 255, "the part that is on the page draws");
        assert_eq!(img.pixels[7 * 8 + 7].a(), 0, "and the rest does not");
        // Wholly outside, both ways.
        let away = rasterise(
            [8, 8],
            &[Layer::fill(
                Color32::WHITE,
                quad(100.0, 100.0, 140.0, 140.0),
            )],
        );
        assert!(away.pixels.iter().all(|p| p.a() == 0));
    }

    /// A fan's shared edges must not blend twice: two triangles meeting on a
    /// diagonal are one flat fill, not a fill with a bright seam in it.
    #[test]
    fn a_fan_has_no_seam_down_its_shared_edge() {
        let img = rasterise(
            [8, 8],
            &[Layer::fill(
                Color32::from_rgba_unmultiplied(255, 255, 255, 128),
                quad(0.0, 0.0, 8.0, 8.0),
            )],
        );
        let first = img.pixels[0];
        assert!(
            img.pixels.iter().all(|&p| p == first),
            "a translucent square came out uneven: {:?}",
            img.pixels
                .iter()
                .filter(|&&p| p != first)
                .take(3)
                .collect::<Vec<_>>()
        );
    }

    /// An erasing layer takes away what is under it, which is how a layered
    /// sprite carries the hole the layer above it will fill.
    #[test]
    fn an_erasing_layer_cuts_a_hole() {
        let img = rasterise(
            [8, 8],
            &[
                Layer::fill(Color32::WHITE, quad(0.0, 0.0, 8.0, 8.0)),
                Layer::hole(quad(2.0, 2.0, 6.0, 6.0)),
            ],
        );
        assert_eq!(img.pixels[0].a(), 255, "outside the hole still covered");
        assert_eq!(img.pixels[4 * 8 + 4].a(), 0, "inside it, nothing left");
    }

    /// The packing is a pure function of the sizes, so a cell's texture
    /// coordinates can be known without the texture.
    #[test]
    fn cells_are_packed_inside_the_page_without_overlapping() {
        let sizes: Vec<usize> = (0..40).map(|i| if i < 24 { 40 } else { 20 }).collect();
        let p = Packing::new(&sizes, 256);
        assert!(p.page[0] <= 512 && p.page[1] <= 512, "page {:?}", p.page);
        for (i, &([x, y], s)) in p.cells.iter().enumerate() {
            assert!(
                x + s <= p.page[0] && y + s <= p.page[1],
                "cell {i} runs off"
            );
            let uv = p.uv(i);
            assert!(
                uv.min.x >= 0.0 && uv.min.y >= 0.0 && uv.max.x <= 1.0 && uv.max.y <= 1.0,
                "cell {i} has uv {uv:?}"
            );
            for (j, &([ox, oy], os)) in p.cells.iter().enumerate() {
                if i == j {
                    continue;
                }
                let apart = x + s <= ox || ox + os <= x || y + s <= oy || oy + os <= y;
                assert!(apart, "cells {i} and {j} overlap");
            }
        }
    }

    /// A cell too wide for its page has nowhere to go: the shelf break fires,
    /// `x` resets, and the cell is placed anyway at `x + s > width`. `uv` then
    /// hands back coordinates past the right-hand edge and `bake` copies each
    /// of the cell's rows off the end of its line and into the next one, which
    /// on the last row runs off the page entirely. The packer promises a
    /// placement or nothing, so it says so here rather than at the memcpy.
    #[test]
    #[should_panic(expected = "does not fit a page")]
    fn a_cell_wider_than_the_page_is_refused() {
        Packing::new(&[40, 300], 256);
    }

    /// An empty page has zero height, so `uv` would divide by it. Unreachable
    /// from the bee sheet, which always has cells, and a cent to reject.
    #[test]
    #[should_panic(expected = "no texture coordinates")]
    fn an_empty_page_is_refused() {
        Packing::new(&[], 256);
    }
}
