//! A swarm hanging on the tile (ROADMAP §12): a bough reaching into the frame
//! from one side, a beard of bees hanging from it, and a few bees circling.
//!
//! Purely a picture of what the map already says is there. The cluster's size
//! follows the swarm's, the whole beard sways a little, its skin of bees
//! shimmers, and the scouts and stragglers loop around it.

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, pos2, vec2};

use super::super::bee;
use super::{Air, h};

/// Bees in the cluster's skin: enough to cover it at the sizes drawn.
pub(super) const SKIN: usize = 420;
/// Bees in the air around it.
const FLYING: usize = 16;
/// A swarm of this many agents fills [`CLUSTER_H`] of the frame.
const TYPICAL: f32 = 2000.0;
/// How tall a typical cluster is, as a share of the frame's height.
const CLUSTER_H: f32 = 0.22;

/// Where a swarm of `bees` hangs in `rect`, and its size: the point it hangs
/// from, and its half-width and height in pixels. `flip` mirrors it to the
/// right-hand side.
pub(super) fn cluster(rect: Rect, bees: f32, flip: bool) -> (Pos2, f32, f32) {
    let k = (bees / TYPICAL).max(0.1).cbrt();
    let height = rect.height() * CLUSTER_H * k;
    let half = height * 0.34;
    let x = rect.left() + rect.width() * if flip { 0.58 } else { 0.42 };
    (pos2(x, rect.top() + rect.height() * 0.17), half, height)
}

/// The cluster's half-width `v` of the way down it (0 at the bough, 1 at the
/// tip): narrow where it grips, fullest a little below the middle, rounded at
/// the bottom.
fn beard(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    (0.25 + 0.75 * (v * 1.6).min(1.0).sqrt()) * (1.0 - v.powi(3)).max(0.0).sqrt()
}

/// Draw a swarm of `bees` hanging in the scene.
pub(super) fn draw(painter: &Painter, rect: Rect, air: &Air, time: f32, seed: u32, bees: f32) {
    let flip = h(seed as u64, 7) < 0.5;
    let (top, half, height) = cluster(rect, bees, flip);
    let side = if flip { -1.0 } else { 1.0 };
    let lit = |c: Color32, n: f32| air.lit(c, n);

    draw_bough(painter, rect, top, side, air, seed);

    // The beard sways from its grip, more at the tip.
    let sway = |v: f32| (time * 0.6).sin() * half * 0.08 * v;
    let at = |v: f32, u: f32| pos2(top.x + sway(v) + u * half * beard(v), top.y + v * height);

    // A dark core, so the gaps between the bees read as more bees.
    let steps = 18;
    let mut outline: Vec<Pos2> = (0..=steps)
        .map(|i| at(i as f32 / steps as f32, 0.86))
        .collect();
    outline.extend(
        (0..=steps)
            .rev()
            .map(|i| at(i as f32 / steps as f32, -0.86)),
    );
    let core = lit(Color32::from_rgb(74, 50, 22), 0.3);
    let mut mesh = Mesh::default();
    let c = top + vec2(sway(0.5), height * 0.5);
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, core);
    for p in &outline {
        mesh.colored_vertex(*p, core);
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));

    // The skin: bees clinging head-up, each shuffling a little on the spot,
    // and a slow ripple running down the beard the way a real one shimmers.
    let mut crowd = bee::crowd(painter.ctx());
    let s = (height / 70.0).clamp(0.45, 1.3);
    for i in 0..SKIN {
        let id = seed as u64 ^ (i as u64).wrapping_mul(0x9E37_79B9);
        let v = h(id, 1).sqrt() * 0.97;
        let u = (h(id, 2) * 2.0 - 1.0) * 1.04;
        let ripple = ((time * 2.2 - v * 6.0).sin() * 0.5 + 0.5).powi(4);
        let jitter = vec2(
            (time * (1.0 + h(id, 3)) + h(id, 4) * 9.0).sin(),
            (time * (0.8 + h(id, 5)) + h(id, 6) * 9.0).cos(),
        ) * s
            * (0.6 + 1.6 * ripple);
        let heading = -std::f32::consts::FRAC_PI_2 + (h(id, 7) - 0.5) * 2.2;
        bee::add(
            &mut crowd,
            at(v, u) + jitter,
            s,
            &clinging(&lit, air, time, id, heading),
        );
    }

    // Stragglers and scouts, looping round it.
    for i in 0..FLYING {
        let id = seed as u64 ^ 0xF1_F1 ^ (i as u64).wrapping_mul(0x517C_C1B7);
        let speed = 0.5 + h(id, 1);
        let a = time * speed + h(id, 2) * std::f32::consts::TAU;
        let rx = half * (1.6 + 1.8 * h(id, 3));
        let ry = height * (0.35 + 0.35 * h(id, 4));
        let centre = top + vec2(sway(0.5), height * (0.45 + 0.2 * h(id, 5)));
        let p = centre + vec2(a.cos() * rx, (a * 1.3).sin() * ry);
        let dir = if -a.sin() * speed >= 0.0 { 1.0 } else { -1.0 };
        bee::add(&mut crowd, p, s * 1.1, &flying(&lit, air, time, id, dir));
    }
    if !crowd.is_empty() {
        painter.add(Shape::mesh(crowd));
    }
}

fn clinging<'a>(
    lit: &'a dyn Fn(Color32, f32) -> Color32,
    air: &Air,
    time: f32,
    id: u64,
    heading: f32,
) -> bee::Bee<'a> {
    bee::Bee {
        lit,
        light: air.light,
        key_side: air.slant(),
        pose: bee::Pose::Top { heading },
        beat: time + (id & 0xff) as f32,
        pollen: 0.0,
        pollen_color: bee::POLLEN_UNKNOWN,
        // A few on the skin fan their wings.
        wing: if h(id, 8) < 0.08 { 1.0 } else { 0.0 },
        walk: 0.0,
        gait: 0.0,
        tongue: 0.0,
        coat: bee::Coat::WORKER,
        caste: bee::Caste::Worker,
    }
}

fn flying<'a>(
    lit: &'a dyn Fn(Color32, f32) -> Color32,
    air: &Air,
    time: f32,
    id: u64,
    dir: f32,
) -> bee::Bee<'a> {
    bee::Bee {
        pose: bee::Pose::Side { dir },
        wing: 1.0,
        ..clinging(lit, air, time, id, 0.0)
    }
}

/// The bough the swarm hangs from: in from the frame's edge on `side`'s far
/// side, out past the grip, with narrow gum leaves hanging off it.
fn draw_bough(painter: &Painter, rect: Rect, grip: Pos2, side: f32, air: &Air, seed: u32) {
    let w = rect.width();
    let start = pos2(
        if side > 0.0 {
            rect.left() - 0.04 * w
        } else {
            rect.right() + 0.04 * w
        },
        rect.top() + rect.height() * 0.05,
    );
    let tip = grip + vec2(side * 0.22 * w, -0.02 * rect.height());
    let mid = pos2((start.x + tip.x) * 0.5, grip.y + rect.height() * 0.015);
    let point = |t: f32| {
        let a = start.lerp(mid, t);
        let b = mid.lerp(tip, t);
        a.lerp(b, t)
    };
    let thick = rect.height() * 0.045;
    let bark = air.lit(Color32::from_rgb(92, 70, 52), 0.45);
    let steps = 32;
    for i in 0..steps {
        let (t0, t1) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
        let width = thick * (1.0 - 0.8 * t0);
        painter.line_segment([point(t0), point(t1)], (width, bark));
    }
    // The twig the cluster grips, dropping from the nearest point of the bough.
    let near = (0..=64)
        .map(|i| point(i as f32 / 64.0))
        .min_by(|a, b| (a.x - grip.x).abs().total_cmp(&(b.x - grip.x).abs()))
        .unwrap_or(grip);
    painter.line_segment([near, grip], (thick * 0.25, bark));

    // Sprays of narrow leaves: a few twigs off the bough, each hung with a
    // bunch, darker ones behind and lighter in front.
    let dark = air.lit(Color32::from_rgb(52, 88, 60), 0.5);
    let light = air.lit(Color32::from_rgb(86, 128, 84), 0.5);
    for spray in 0..7 {
        let sid = seed as u64 ^ 0x5B4A ^ (spray as u64).wrapping_mul(0x9E37);
        let t = 0.2 + 0.8 * (spray as f32 + h(sid, 1)) / 7.0;
        let base = point(t);
        let up = if h(sid, 2) < 0.5 { -1.0 } else { 1.0 };
        let twig = base
            + vec2(
                side * rect.height() * (0.02 + 0.04 * h(sid, 3)),
                up * rect.height() * 0.04,
            );
        painter.line_segment([base, twig], (thick * 0.18, bark));
        for i in 0..14 {
            let id = sid ^ (i as u64).wrapping_mul(0x1EAF);
            let at = base.lerp(twig, 0.3 + 0.7 * h(id, 1));
            let len = rect.height() * (0.05 + 0.04 * h(id, 2));
            let a = std::f32::consts::FRAC_PI_2 + (h(id, 3) - 0.5) * 1.8;
            let tipp = at + vec2(a.cos(), a.sin()) * len;
            let n = vec2(-a.sin(), a.cos()) * len * 0.13;
            let m = at.lerp(tipp, 0.4);
            painter.add(Shape::convex_polygon(
                vec![at, m + n, tipp, m - n],
                if i % 3 == 0 { light } else { dark },
                egui::Stroke::NONE,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bigger swarm hangs a bigger cluster, and either way it hangs from
    /// inside the frame with its tip still above the horizon's band.
    #[test]
    fn the_cluster_grows_with_the_swarm_and_stays_in_frame() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 700.0));
        let (_, _, small) = cluster(rect, 800.0, false);
        let (top, half, big) = cluster(rect, 3000.0, true);
        assert!(big > small * 1.3, "a 3000-bee swarm hangs no bigger");
        assert!(rect.contains(top) && top.x - half > 0.0 && top.x + half < 1200.0);
        assert!(
            top.y + big < 700.0 * 0.56,
            "the cluster drags on the ground"
        );
    }

    /// The beard grips narrow, swells, and closes at the tip.
    #[test]
    fn the_beard_is_narrow_at_the_grip_and_closed_at_the_tip() {
        assert!(beard(0.0) < beard(0.5));
        assert!(beard(1.0) < 0.01);
    }
}
