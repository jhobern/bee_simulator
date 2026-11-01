//! Wild things the map already shows, drawn into the forage scene (ROADMAP
//! §11–12): the drones of a congregation area milling high overhead, a wild
//! colony's hollow in an old trunk, and a bait hive standing on its post with,
//! if it took a swarm, bees at its door.
//!
//! Purely pictures of what the map says is there.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use super::super::bee;
use super::{Air, h};

/// Drones in the cloud per colony's worth of drones at full flight.
const DRONES_PER: f32 = 22.0;
/// The most drones drawn, however thick the area.
pub(super) const MAX_DRONES: usize = 110;
/// Bees at a full bait hive's door.
pub(super) const BAIT_BEES: usize = 14;
/// The most bees at a wild colony's hollow.
pub(super) const HOLLOW_BEES: usize = 24;

/// How many drones to draw for a congregation of `drones` flying at `flight`.
pub(super) fn drone_count(drones: f32, flight: f32) -> usize {
    ((drones * DRONES_PER * flight.clamp(0.0, 1.0)).round() as usize).min(MAX_DRONES)
}

/// A congregation's drones, high in the sky: a loose, flattened cloud of them
/// racing round in loops, the way a congregation looks from beneath — never
/// still, thickest in the middle.
pub(super) fn draw_congregation(
    painter: &Painter,
    rect: Rect,
    air: &Air,
    time: f32,
    seed: u32,
    n: usize,
) {
    if n == 0 {
        return;
    }
    let left = h(seed as u64, 11) < 0.5;
    let centre = pos2(
        rect.left() + rect.width() * if left { 0.24 } else { 0.76 },
        rect.top() + rect.height() * 0.2,
    );
    let (rx, ry) = (rect.width() * 0.16, rect.height() * 0.075);
    // Far off: small and a little hazed into the sky.
    let lit = |c: Color32, k: f32| air.far(air.lit(c, k), 0.35);
    let mut crowd = bee::crowd(painter.ctx());
    for i in 0..n {
        let id = seed as u64 ^ 0xD20E ^ (i as u64).wrapping_mul(0x9E37_79B9);
        // Each drone loops its own ellipse about the centre, some clockwise.
        let r = h(id, 1).sqrt();
        let spin = if h(id, 2) < 0.5 { 1.0 } else { -1.0 };
        let speed = (1.4 + 1.6 * h(id, 3)) * spin;
        let a = time * speed + h(id, 4) * std::f32::consts::TAU;
        let wobble = (time * (3.0 + 2.0 * h(id, 5)) + h(id, 6) * 9.0).sin();
        let p = centre
            + vec2(
                a.cos() * rx * r + wobble * rx * 0.05,
                a.sin() * ry * r + (a * 2.0).sin() * ry * 0.3 * h(id, 7),
            );
        // Heading: the sign of the loop's horizontal velocity.
        let dir = if -a.sin() * speed >= 0.0 { 1.0 } else { -1.0 };
        let s = 0.4 + 0.3 * h(id, 8);
        bee::add(
            &mut crowd,
            p,
            s,
            &bee::Bee {
                lit: &lit,
                light: air.light,
                key_side: air.slant(),
                pose: bee::Pose::Side { dir },
                beat: time + (id & 0xff) as f32,
                pollen: 0.0,
                pollen_color: bee::POLLEN_UNKNOWN,
                wing: 1.0,
                walk: 0.0,
                gait: 0.0,
                tongue: 0.0,
                coat: bee::Coat::WORKER,
                caste: bee::Caste::Drone,
            },
        );
    }
    painter.add(Shape::mesh(crowd));
}

/// Where the bait hive stands in `rect`: the foot of its post, and the box's
/// width. On the far side from the swarm's bough.
pub(super) fn bait_spot(rect: Rect, horizon: f32, seed: u32) -> (Pos2, f32) {
    let right = h(seed as u64, 7) < 0.5;
    let x = rect.left() + rect.width() * if right { 0.74 } else { 0.26 };
    let foot = pos2(x, horizon + (rect.bottom() - horizon) * 0.42);
    (foot, rect.height() * 0.1)
}

/// A bait hive: a single box with a lid on a short post, and, if a swarm has
/// moved in, bees coming and going at its entrance.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_bait(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    air: &Air,
    time: f32,
    seed: u32,
    full: bool,
    flying: f32,
) {
    let (foot, w) = bait_spot(rect, horizon, seed);
    let post_h = w * 0.7;
    let box_h = w * 0.72;
    air.cast_shadow(painter, foot, w * 1.1, w * 0.18);

    let wood = Color32::from_rgb(120, 92, 62);
    let paint = Color32::from_rgb(208, 200, 172);
    let post = Rect::from_min_max(
        pos2(foot.x - w * 0.07, foot.y - post_h),
        pos2(foot.x + w * 0.07, foot.y),
    );
    painter.rect_filled(post, 0.0, air.lit(wood, 0.4));

    // The box: a lit face and a shaded side, so it reads as a box.
    let bottom = foot.y - post_h;
    let body = Rect::from_min_max(
        pos2(foot.x - w * 0.5, bottom - box_h),
        pos2(foot.x + w * 0.5, bottom),
    );
    let side = w * 0.16 * air.slant().signum();
    let shade_x = if side >= 0.0 {
        body.right()
    } else {
        body.left()
    };
    painter.add(Shape::convex_polygon(
        vec![
            pos2(shade_x, body.top()),
            pos2(shade_x + side, body.top() - w * 0.06),
            pos2(shade_x + side, body.bottom() - w * 0.06),
            pos2(shade_x, body.bottom()),
        ],
        air.lit(paint, 0.15),
        Stroke::NONE,
    ));
    painter.rect_filled(body, 0.0, air.lit(paint, 0.75));
    // A board seam, and the lid overhanging it.
    painter.line_segment(
        [
            pos2(body.left(), body.center().y),
            pos2(body.right(), body.center().y),
        ],
        (1.0, air.lit(paint, 0.35)),
    );
    let lid = Rect::from_min_max(
        pos2(body.left() - w * 0.06, body.top() - w * 0.12),
        pos2(body.right() + w * 0.06, body.top()),
    );
    painter.rect_filled(lid, 1.0, air.lit(Color32::from_rgb(96, 100, 104), 0.7));
    // The entrance: a dark slot at the foot of the box.
    let door = Rect::from_center_size(
        pos2(body.center().x, body.bottom() - w * 0.08),
        vec2(w * 0.4, w * 0.06),
    );
    painter.rect_filled(door, 0.0, Color32::from_rgb(24, 18, 12));

    if full && flying > 0.0 {
        door_traffic(
            painter,
            door.center(),
            w,
            air,
            time,
            seed ^ 0xBA17,
            BAIT_BEES,
            flying,
        );
    }
}

/// Where a wild colony's trunk stands: its centre line's x, its width, and the
/// hollow's centre. Hard against one edge of the frame, close to the viewer,
/// on the bait hive's side, clear of any swarm's bough.
pub(super) fn hollow_spot(rect: Rect, seed: u32) -> (f32, f32, Pos2) {
    let right = h(seed as u64, 7) < 0.5;
    let w = rect.width() * 0.11;
    let x = if right {
        rect.right() - w * 0.35
    } else {
        rect.left() + w * 0.35
    };
    let hole = pos2(
        x + if right { -w * 0.12 } else { w * 0.12 },
        rect.top() + rect.height() * 0.46,
    );
    (x, w, hole)
}

/// An old gum's trunk at the edge of the frame with a hollow in it, and, if
/// the colony is alive and its bees are flying, `bees`' worth of them out and
/// back through the hole.
pub(super) fn draw_hollow(
    painter: &Painter,
    rect: Rect,
    air: &Air,
    time: f32,
    seed: u32,
    bees: f32,
    flying: f32,
) {
    let (x, w, hole) = hollow_spot(rect, seed);
    let bark = Color32::from_rgb(104, 88, 72);
    // The trunk, in vertical strips shaded across its round.
    let strips = 10;
    let key = air.slant();
    for i in 0..strips {
        let u0 = i as f32 / strips as f32;
        let u1 = (i + 1) as f32 / strips as f32;
        let across = (u0 + u1) - 1.0;
        let n = (0.55 + 0.45 * across * key - 0.35 * across * across).clamp(0.0, 1.0);
        let r = Rect::from_min_max(
            pos2(x - w * 0.5 + w * u0, rect.top()),
            pos2(x - w * 0.5 + w * u1 + 0.5, rect.bottom()),
        );
        painter.rect_filled(r, 0.0, air.lit(bark, n));
    }
    // Long cracks in the bark.
    for i in 0..7 {
        let id = seed as u64 ^ 0xBA2C ^ i as u64;
        let cx = x + (h(id, 1) - 0.5) * w * 0.8;
        let y0 = rect.top() + rect.height() * h(id, 2);
        let len = rect.height() * (0.1 + 0.25 * h(id, 3));
        painter.line_segment(
            [
                pos2(cx, y0),
                pos2(cx + (h(id, 4) - 0.5) * w * 0.1, y0 + len),
            ],
            (1.5, air.lit(bark, 0.1)),
        );
    }
    // The hollow: a lip of healed wood round a dark hole.
    let (hw, hh) = (w * 0.22, w * 0.34);
    painter.add(Shape::ellipse_filled(
        hole,
        vec2(hw * 1.35, hh * 1.25),
        air.lit(bark, 0.85),
    ));
    painter.add(Shape::ellipse_filled(
        hole,
        vec2(hw, hh),
        Color32::from_rgb(16, 12, 8),
    ));

    if bees <= 0.0 || flying <= 0.0 {
        return;
    }
    let n = ((bees / 150.0).round() as usize).clamp(6, HOLLOW_BEES);
    door_traffic(
        painter,
        hole + vec2(0.0, hh * 0.8),
        w * 0.7,
        air,
        time,
        seed ^ 0x401E,
        n,
        flying,
    );
}

/// Bees at a nest's door at `door`: a few walking the lip and the rest out
/// along arcs and back, on their own beats. `w` sets the scale; `flying` thins
/// the traffic in poor weather.
#[allow(clippy::too_many_arguments)]
fn door_traffic(
    painter: &Painter,
    door: Pos2,
    w: f32,
    air: &Air,
    time: f32,
    seed: u32,
    n: usize,
    flying: f32,
) {
    let lit = |c: Color32, k: f32| air.lit(c, k);
    let mut crowd = bee::crowd(painter.ctx());
    let s = (w / 60.0).clamp(0.45, 1.0);
    let n = ((n as f32 * flying.clamp(0.0, 1.0)).ceil() as usize).max(1);
    for i in 0..n {
        let id = seed as u64 ^ (i as u64).wrapping_mul(0x9E37_79B9);
        let walking = i * 4 < n;
        let (p, dir) = if walking {
            let x = (h(id, 1) - 0.5) * w * 0.5 + (time * (0.6 + h(id, 2))).sin() * w * 0.05;
            (
                door + vec2(x, w * 0.02),
                if h(id, 3) < 0.5 { 1.0 } else { -1.0 },
            )
        } else {
            let t = (time * (0.25 + 0.2 * h(id, 1)) + h(id, 2)).fract();
            let out = if t < 0.5 { t * 2.0 } else { (1.0 - t) * 2.0 };
            let side = if h(id, 3) < 0.5 { -1.0 } else { 1.0 };
            let reach = w * (1.2 + 1.6 * h(id, 4));
            let p = door
                + vec2(
                    side * out * reach,
                    -out * w * (0.4 + 0.8 * h(id, 5)) + (out * 6.0).sin() * w * 0.05,
                );
            let going = t < 0.5;
            (p, if going == (side > 0.0) { 1.0 } else { -1.0 })
        };
        bee::add(
            &mut crowd,
            p,
            s,
            &bee::Bee {
                lit: &lit,
                light: air.light,
                key_side: air.slant(),
                pose: bee::Pose::Side { dir },
                beat: time + (id & 0xff) as f32,
                pollen: 0.0,
                pollen_color: bee::POLLEN_UNKNOWN,
                wing: if walking { 0.0 } else { 1.0 },
                walk: if walking { time * 3.0 } else { 0.0 },
                gait: 0.0,
                tongue: 0.0,
                coat: bee::Coat::WORKER,
                caste: bee::Caste::Worker,
            },
        );
    }
    painter.add(Shape::mesh(crowd));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_congregation_thickens_with_its_drones_and_empties_off_hours() {
        assert_eq!(drone_count(4.0, 0.0), 0);
        assert!(drone_count(1.0, 1.0) < drone_count(3.0, 1.0));
        assert_eq!(drone_count(100.0, 1.0), MAX_DRONES);
    }

    #[test]
    fn the_bait_hive_stands_on_the_ground_in_frame() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0));
        let horizon = 700.0 * 0.56;
        for seed in 0..8 {
            let (foot, w) = bait_spot(rect, horizon, seed);
            assert!(foot.y > horizon && foot.y < rect.bottom());
            assert!(rect.contains(foot - vec2(w, w * 2.0)));
            let (x, tw, hole) = hollow_spot(rect, seed);
            assert!(rect.contains(hole) && (hole.x - x).abs() < tw * 0.5);
        }
    }
}
