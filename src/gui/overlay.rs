//! Screen-space overlays drawn on top of a view: hover info boxes, the
//! day/night dimming and animated precipitation. These are purely cosmetic and
//! read the simulation without changing it.

use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};

use crate::sim::time::{RainKind, Sky};

/// A cheap, deterministic hash of `n` into `0.0..1.0`, for laying out raindrops
/// and snowflakes without carrying an RNG around.
fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(2_654_435_761);
    x ^= x >> 15;
    x = x.wrapping_mul(2_246_822_519);
    x ^= x >> 13;
    (x as f32) / (u32::MAX as f32)
}

/// Draw a small floating information panel near `pointer`, clamped to stay
/// inside `bounds`. The first line is styled as a heading. The text is laid out
/// for real and the backing box sized to the measured galleys, so it always
/// fits (a fixed per-character width estimate used to come up a little short).
pub fn info_box(painter: &Painter, pointer: Pos2, bounds: Rect, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let font = FontId::monospace(13.0);
    let pad = 6.0;
    // Lay each line out so we know its true pixel size rather than guessing.
    let galleys: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let color = if i == 0 {
                Color32::from_rgb(240, 210, 120)
            } else {
                Color32::from_rgb(220, 224, 235)
            };
            painter.layout_no_wrap(l.clone(), font.clone(), color)
        })
        .collect();
    let text_w = galleys.iter().map(|g| g.size().x).fold(0.0_f32, f32::max);
    let line_h = galleys
        .iter()
        .map(|g| g.size().y)
        .fold(0.0_f32, f32::max)
        .max(1.0);
    let w = text_w + pad * 2.0;
    let h = galleys.len() as f32 * line_h + pad * 2.0;

    // Prefer down-right of the pointer, but flip/clamp to stay on screen.
    let mut tl = pointer + vec2(16.0, 16.0);
    if tl.x + w > bounds.right() {
        tl.x = pointer.x - w - 16.0;
    }
    if tl.y + h > bounds.bottom() {
        tl.y = bounds.bottom() - h - 4.0;
    }
    tl.x = tl.x.max(bounds.left() + 4.0);
    tl.y = tl.y.max(bounds.top() + 4.0);

    let rect = Rect::from_min_size(tl, vec2(w, h));
    painter.rect_filled(rect, 4.0, Color32::from_rgba_unmultiplied(18, 20, 28, 236));
    for (i, galley) in galleys.into_iter().enumerate() {
        painter.galley(
            tl + vec2(pad, pad + i as f32 * line_h),
            galley,
            Color32::WHITE,
        );
    }
}

/// Dim `rect` toward night as `light` (0 = midnight, 1 = noon) falls. Drawn over
/// the terrain but under the bees and markers, so foragers stay legible after
/// dark while the land itself reads as dusk/night.
pub fn day_night(painter: &Painter, rect: Rect, light: f32) {
    let a = ((1.0 - light.clamp(0.0, 1.0)) * 150.0) as u8;
    if a > 4 {
        painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(8, 12, 34, a));
    }
}

/// Draw animated precipitation / atmosphere for `sky` over `rect`. `time` is a
/// free-running clock in seconds (egui's input time) so drops fall and flakes
/// drift smoothly. Drawn in front of everything.
pub fn precip(painter: &Painter, rect: Rect, sky: Sky, time: f64) {
    match sky {
        Sky::Snow => snow(painter, rect, time),
        Sky::Fog => fog(painter, rect),
        _ => match sky.rain_kind() {
            RainKind::Heavy => rain(painter, rect, time, 150, 240.0, 14.0, 150),
            RainKind::Light => rain(painter, rect, time, 55, 130.0, 9.0, 110),
            RainKind::None => {}
        },
    }
}

fn rain(painter: &Painter, rect: Rect, time: f64, n: u32, speed: f32, len: f32, alpha: u8) {
    let color = Color32::from_rgba_unmultiplied(150, 180, 220, alpha);
    let stroke = Stroke::new(1.0, color);
    let cycle = rect.height() + 40.0;
    for i in 0..n {
        let x = rect.left() + hash01(i) * rect.width();
        let phase = hash01(i.wrapping_mul(7).wrapping_add(1)) * cycle;
        let y = rect.top() - 20.0 + (((time as f32) * speed + phase) % cycle);
        painter.line_segment([pos2(x, y), pos2(x - 3.0, y + len)], stroke);
    }
}

fn snow(painter: &Painter, rect: Rect, time: f64) {
    let color = Color32::from_rgba_unmultiplied(238, 242, 250, 210);
    let cycle = rect.height() + 30.0;
    for i in 0..90 {
        let base = hash01(i) * rect.width();
        let phase = hash01(i.wrapping_mul(13).wrapping_add(3)) * cycle;
        let t = (time as f32) * 40.0 + phase;
        let y = rect.top() - 15.0 + (t % cycle);
        let sway = (t * 0.05).sin() * 8.0;
        let x = rect.left() + base + sway;
        painter.circle_filled(pos2(x, y), 1.6, color);
    }
}

fn fog(painter: &Painter, rect: Rect) {
    painter.rect_filled(
        rect,
        0.0,
        Color32::from_rgba_unmultiplied(200, 206, 214, 46),
    );
}
