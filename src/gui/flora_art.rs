//! The plants the painted scenes share.
//!
//! A tree is a tree whether it is the subject of the forage view or a smudge
//! on the skyline behind an apiary, and it should be the same drawing in both.
//! This module holds the drawings that more than one scene needs:
//! [`draw_one_tree`] and the blossom it carries.
//!
//! It is separate from [`super::air`] on purpose. `air` is the light and the
//! primitives — it knows nothing about what it is lighting, and a module that
//! answers "what colour is this surface" should not also be where the project
//! keeps its eucalypts. This module is the other half: things with botany in
//! them, drawn through that light.
//!
//! Everything here was lifted out of [`super::forage`] unchanged.

use std::f32::consts::TAU;

use egui::{Color32, Painter, Pos2, Shape, Stroke, pos2, vec2};

use crate::sim::world::FlowerPatch;

use super::air::{Air, blob, desat, fill_ellipse_rot, gain, rnd, vary};
use super::flower::Bloom;

/// A blossom of `bloom`'s shape: the species' own flower, lit so the parts
/// catching the sun are brighter than those turned away. Below a couple of
/// pixels there is no room for petals and it falls back to a single dot, which
/// is all a distant flower is anyway.
///
/// The shape comes from [`Bloom`], the same table the map symbols use, so a
/// wattle tile is puffballs in both and a gum is a brush of stamens in both.
/// Everything here was a five-petalled star before, which made a eucalypt flow
/// — the island's main honey crop — look like a field of buttercups.
pub(super) fn draw_blossom(
    painter: &Painter,
    air: &Air,
    p: Pos2,
    r: f32,
    base: Color32,
    bloom: Bloom,
    seed: u32,
) {
    let col = vary(base, rnd(seed, 70) * 2.0 - 1.0);
    if r < 2.2 {
        painter.circle_filled(p, r.max(1.0), air.lit(col, 0.6));
        return;
    }
    let spin = rnd(seed, 71) * TAU;
    let slant = air.slant();
    // How lit a part pointing at angle `a` is: into the sun bright, away shaded.
    let face = |a: f32| {
        let (sa, ca) = a.sin_cos();
        0.5 + 0.5 * (ca * slant - sa * 0.6)
    };
    let eye = |painter: &Painter, c: Pos2, rr: f32| {
        painter.circle_filled(c, rr, air.lit(gain(desat(col, 0.35), 0.72), 0.3));
    };
    match bloom {
        // A flat open flower, seen face on: a ring of petals about a darker eye.
        Bloom::Star(petals) => {
            for i in 0..petals {
                let a = spin + i as f32 / petals as f32 * TAU;
                let (sa, ca) = a.sin_cos();
                let d = r * 0.56;
                fill_ellipse_rot(
                    painter,
                    p + vec2(ca * d, sa * d * 0.85),
                    r * 0.58,
                    r * 0.4,
                    a,
                    air.lit(col, face(a)),
                );
            }
            eye(painter, p, r * 0.3);
        }
        // A poppy or tulip: a deep bowl of broad petals held up on its stem,
        // which side on is a cup with its mouth toward the viewer.
        Bloom::Cup => {
            fill_ellipse_rot(
                painter,
                p + vec2(0.0, r * 0.26),
                r * 0.62,
                r * 0.72,
                0.0,
                air.lit(col, 0.45),
            );
            for lean in [-0.72_f32, 0.0, 0.72] {
                let a = -std::f32::consts::FRAC_PI_2 + lean;
                fill_ellipse_rot(
                    painter,
                    p + vec2(a.cos() * r * 0.42, a.sin() * r * 0.42),
                    r * 0.46,
                    r * 0.66,
                    a,
                    air.lit(col, face(a)),
                );
            }
            eye(painter, p + vec2(0.0, r * 0.05), r * 0.2);
        }
        // Lavender: little buds stacked up the stem, densest at the top. The
        // column is the flower — there is no face to it.
        Bloom::Spike => {
            for i in 0..5 {
                let up = r * (1.05 - i as f32 * 0.42);
                let side = if i % 2 == 0 { -1.0 } else { 1.0 } * r * 0.12;
                let bud = r * (0.36 - i as f32 * 0.035);
                fill_ellipse_rot(
                    painter,
                    p + vec2(side, -up + r * 0.3),
                    bud,
                    bud * 1.25,
                    0.0,
                    air.lit(col, 0.45 + 0.1 * i as f32),
                );
            }
        }
        // Ivy: a globular umbel — a ball of many tiny flowers, each on its
        // own stalk out of one point. Drawn as a crowd of florets over a
        // darker core, on a short peduncle, because at this size the head is
        // the flower and a single dot says nothing about the plant.
        Bloom::Umbel => {
            let stalk = air.lit(Color32::from_rgb(120, 126, 86), 0.5);
            painter.line_segment(
                [p + vec2(0.0, r * 0.55), p + vec2(0.0, r * 1.5)],
                Stroke::new((r * 0.16).max(1.0), stalk),
            );
            painter.circle_filled(p, r * 0.62, air.lit(gain(desat(col, 0.3), 0.7), 0.3));
            for i in 0..9 {
                let a = spin + i as f32 / 9.0 * TAU;
                let (sa, ca) = a.sin_cos();
                let d = r * 0.5;
                painter.circle_filled(
                    p + vec2(ca * d, sa * d),
                    r * 0.28,
                    air.lit(col, face(a) * 0.6 + 0.35),
                );
            }
            painter.circle_filled(p, r * 0.3, air.lit(col, 0.85));
        }
        // Wattle: a cluster of fluffy balls of stamens, no petals at all.
        Bloom::Puff => {
            for (k, (dx, dy, f)) in [(-0.5, 0.2, 0.46), (0.5, 0.28, 0.42), (0.0, -0.42, 0.5)]
                .into_iter()
                .enumerate()
            {
                painter.circle_filled(
                    p + vec2(dx * r, dy * r),
                    r * f,
                    air.lit(col, 0.45 + 0.2 * k as f32),
                );
            }
        }
        // Eucalypt: the flower is a ring of fine stamens standing out of a
        // woody cup, which is why a gum in blossom reads as a brush.
        Bloom::Filament => {
            for i in 0..8 {
                let a = spin + i as f32 / 8.0 * TAU;
                let (sa, ca) = a.sin_cos();
                fill_ellipse_rot(
                    painter,
                    p + vec2(ca * r * 0.52, sa * r * 0.52),
                    r * 0.52,
                    r * 0.12,
                    a,
                    air.lit(col, face(a)),
                );
            }
            eye(painter, p, r * 0.26);
        }
    }
}

/// A spot a visitor can settle on — a blossom, a rock crown, a lily pad — and
/// how big a bee there is drawn, so bees on far trees and back rows read as
/// smaller (and a touch dimmer) than those on the nearest flowers.
#[derive(Clone, Copy)]
pub(super) struct Perch {
    pub(super) pos: Pos2,
    pub(super) scale: f32,
}

/// A species' blossom colour, left raw: [`draw_blossom`] lights each flower
/// itself, so that petals turned toward the sun come out brighter than those
/// turned away.
pub(super) fn bloom_color(patch: &FlowerPatch) -> Color32 {
    let (r, g, b) = patch.color;
    Color32::from_rgb(r, g, b)
}

/// The shape this patch's blossoms are drawn with: the species' own, from the
/// one table both the map and this scene read ([`Bloom`]).
pub(super) fn bloom_shape(patch: &FlowerPatch) -> Bloom {
    super::flower::bloom_of(patch.species)
}

/// Draw a single tree: a cast shadow, a tapering trunk with a lit and a shaded
/// side, a canopy massed from clumps of foliage — dark underneath, catching the
/// sun on the side facing it — and, when `patch` is blooming, a scatter of its
/// blossoms, appending anchors when `perch_scale` is set. `depth` (0 near, 1
/// far) washes the whole tree back into the haze, which is what makes the back
/// row read as distant rather than merely small.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_one_tree(
    painter: &Painter,
    cx: f32,
    ground: f32,
    height: f32,
    canopy_r: f32,
    tint: Color32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    air: &Air,
    depth: f32,
    perch_scale: Option<f32>,
    anchors: &mut Vec<Perch>,
) {
    let slant = air.slant();
    let back = |c: Color32| air.far(c, depth);
    let trunk_top = ground - height;
    if depth < 0.6 {
        air.cast_shadow(painter, pos2(cx, ground), canopy_r * 1.1, height);
    }

    // A trunk that tapers and leans a little, with the sunlit edge picked out
    // down one side — a plain rectangle is what makes a tree look stuck on.
    let bw = (canopy_r * 0.19).max(2.0);
    let tw = bw * 0.55;
    let lean = (rnd(seed, 500) - 0.5) * canopy_r * 0.25;
    let bark = Color32::from_rgb(92, 72, 56);
    painter.add(Shape::convex_polygon(
        vec![
            pos2(cx - bw, ground),
            pos2(cx - tw + lean, trunk_top),
            pos2(cx + tw + lean, trunk_top),
            pos2(cx + bw, ground),
        ],
        back(air.lit(bark, 0.15)),
        Stroke::NONE,
    ));
    if bw > 2.5 {
        // The highlight slides across the trunk with the sun and fades as it
        // reaches the middle, rather than jumping from one side to the other
        // the moment the sun crosses the frame's centre. `slant` is the
        // horizontal part of the light, so at zero the sun is behind the
        // viewer, the trunk is lit face-on and there is no edge to pick out —
        // which is why the highlight fades to the bark's own tone exactly as it
        // arrives at the trunk's centre and its position stops mattering. At
        // full slant both the offset and the tone are what they always were.
        let edge = cx + slant * (bw - tw * 0.4);
        painter.line_segment(
            [pos2(edge, ground), pos2(edge + lean, trunk_top)],
            Stroke::new(
                (bw * 0.4).max(1.0),
                back(air.lit(bark, 0.15 + 0.7 * slant.abs())),
            ),
        );
    }
    // A couple of limbs reaching up into the canopy.
    if canopy_r > 16.0 {
        for b in 0..3u32 {
            let f = 0.45 + 0.2 * b as f32;
            let from = pos2(cx + lean * f, ground - height * f);
            let dir = if b % 2 == 0 { -1.0 } else { 1.0 };
            let to = from
                + vec2(
                    dir * canopy_r * (0.35 + 0.3 * rnd(seed, b + 510)),
                    -height * 0.25,
                );
            painter.line_segment(
                [from, to],
                Stroke::new((bw * 0.45).max(1.0), back(air.lit(bark, 0.3))),
            );
        }
    }

    let canopy = pos2(cx + lean, trunk_top - canopy_r * 0.35);
    // The canopy is a volume of leaf clumps, not three flat tones stacked up.
    // Each clump is lit by where it sits in that volume — high and sunward is
    // bright, low and away is in the mass's own shade — so the light falls
    // across the tree continuously, and the clumps are drawn darkest-first so
    // the sunlit ones sit on top.
    let mass = back(air.lit(tint, 0.06));
    for i in 0..10u32 {
        let ang = rnd(seed, i + 600) * TAU;
        let d = rnd(seed, i + 640).sqrt() * canopy_r * 0.52;
        let c = canopy + vec2(ang.cos() * d, ang.sin() * d * 0.66);
        let r = canopy_r * (0.40 + 0.22 * rnd(seed, i + 680));
        blob(
            painter,
            c,
            r * 1.15,
            r * 0.9,
            0.26,
            seed.wrapping_add(i * 31),
            mass,
        );
    }
    let mut clumps: Vec<(f32, Pos2, f32, u32)> = (0..34u32)
        .map(|i| {
            let ang = rnd(seed, i + 700) * TAU;
            let d = rnd(seed, i + 740).sqrt() * canopy_r * 0.78;
            let off = vec2(ang.cos() * d, ang.sin() * d * 0.68);
            let c = canopy + off;
            // How far this clump is turned toward the light: mostly upward,
            // partly toward whichever side the sun is on.
            let up = (-off.y / (canopy_r * 0.7)).clamp(-1.0, 1.0);
            let side = (off.x / (canopy_r * 0.8)).clamp(-1.0, 1.0) * slant;
            let n = ((up * 0.62 + side * 0.30 + 0.34) * (0.75 + 0.5 * rnd(seed, i + 780)))
                .clamp(0.0, 1.0);
            (n, c, canopy_r * (0.16 + 0.17 * rnd(seed, i + 820)), i)
        })
        .collect();
    clumps.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Where the foliage actually ended up, kept so the blossom can be hung on
    // it rather than scattered over the canopy's nominal circle. The clumps
    // reach only about three-quarters of `canopy_r` and are placed at random,
    // so blossom scattered over the full radius could — and did — come down on
    // bare sky past the edge of the leaves, reading as a flower attached to
    // nothing.
    //
    // This is indexed by each clump's own number, *not* by its position in
    // `clumps`, because `clumps` has just been sorted by how sunlit each one
    // is and that order changes as the sun crosses the sky. Indexing the
    // sorted order made every blossom jump to a different clump as the light
    // moved, and dragged the bees perched on them along with it.
    let mut foliage: Vec<(Pos2, f32)> = vec![(canopy, canopy_r * 0.16); clumps.len()];
    for &(_, c, r, i) in &clumps {
        foliage[i as usize] = (c, r);
    }
    for (n, c, r, i) in clumps {
        let leaf = vary(tint, (rnd(seed, i + 860) - 0.5) * 0.3);
        blob(
            painter,
            c,
            r * 1.25,
            r * 0.85,
            0.34,
            seed.wrapping_add(i * 71),
            back(air.lit(leaf, n)),
        );
        // A few picked-out leaves on the clumps the sun really reaches.
        if n > 0.72 && r > 5.0 {
            let hi = back(air.lit(leaf, 1.0));
            for k in 0..3u32 {
                let p = c + vec2(
                    (rnd(seed, i * 8 + k + 880) - 0.5) * r * 1.4 + slant * r * 0.3,
                    (rnd(seed, i * 8 + k + 920) - 0.5) * r * 0.9 - r * 0.3,
                );
                blob(
                    painter,
                    p,
                    r * 0.3,
                    r * 0.2,
                    0.4,
                    seed.wrapping_add(i * 8 + k),
                    hi,
                );
            }
        }
    }

    if let Some(patch) = patch.filter(|_| blooming) {
        let bloss = back(bloom_color(patch));
        let shape = bloom_shape(patch);
        let count = (10.0 + patch.density * 44.0) as u32;
        let r = (canopy_r * 0.075).max(1.2);
        for i in 0..count {
            // Hung on a leaf clump rather than scattered over the canopy. A
            // blossom sits on wood the leaves are already growing from, so
            // picking a clump and staying inside it is both the truer placement
            // and the one that cannot leave a flower floating in the sky.
            let pick = (rnd(seed, i + 160) * foliage.len() as f32) as usize;
            let (lc, lr) = foliage[pick.min(foliage.len() - 1)];
            let ang = rnd(seed, i + 200) * TAU;
            let d = rnd(seed, i + 300).sqrt() * lr * 0.85;
            let p = lc + vec2(ang.cos() * d, ang.sin() * d * 0.7);
            draw_blossom(painter, air, p, r, bloss, shape, seed.wrapping_add(i * 17));
            if let Some(scale) = perch_scale.filter(|_| i % 3 == 0) {
                anchors.push(Perch { pos: p, scale });
            }
        }
    }
}
