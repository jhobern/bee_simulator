//! Animated weather overlays drawn on top of the overworld and resource
//! scenes. Particles are positioned from a real-time clock so rain, snow and
//! wind keep drifting smoothly even while the simulation is paused.

use std::sync::OnceLock;
use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::sim::Sky;

use super::theme::night_shade;

/// Seconds since the program started — a smooth animation clock independent of
/// the simulation tick, so weather keeps moving even when the game is paused.
fn phase() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

/// A cheap, well-mixed hash in 0..1 from an index and a salt.
fn hashf(i: u32, salt: u32) -> f32 {
    let mut x = i
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(salt.wrapping_mul(0x85EB_CA77));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    (x & 0x00FF_FFFF) as f32 / 0x00FF_FFFF as f32
}

/// Draw the weather overlay for `sky` over `area`. `light` (0..1) dims the
/// effect toward night.
pub fn draw(buf: &mut Buffer, area: Rect, sky: Sky, light: f32) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let t = phase();
    let vis = (light + 0.55).min(1.0);
    match sky {
        Sky::Clear => {}
        Sky::Cloudy => cloud_shadows(buf, area, t),
        Sky::Drizzle => rain(buf, area, t, vis, 0.3),
        Sky::Rain => rain(buf, area, t, vis, 1.0),
        Sky::Snow => snow(buf, area, t, vis),
        Sky::Fog => fog(buf, area, t),
        Sky::Windy => wind(buf, area, t, vis),
        Sky::Heatwave => heatwave(buf, area, t),
        Sky::Thunderstorm => {
            wash(buf, area, (4, 6, 16), 0.28);
            rain(buf, area, t, vis, 1.9);
            let fl = lightning(t);
            if fl > 0.0 {
                wash(buf, area, (205, 212, 240), fl);
            }
        }
    }
}

/// Overlay a glyph at a fractional cell position, keeping the existing
/// background so the terrain shows through.
fn glyph(buf: &mut Buffer, area: Rect, lx: f32, ly: f32, ch: char, color: Color) {
    if lx < 0.0 || ly < 0.0 {
        return;
    }
    let cx = lx as u16;
    let cy = ly as u16;
    if cx >= area.width || cy >= area.height {
        return;
    }
    if let Some(cell) = buf.cell_mut((area.x + cx, area.y + cy)) {
        cell.set_char(ch);
        cell.set_fg(color);
    }
}

/// Blend one cell's background toward `toward` by `amt` (0..1).
fn blend_bg(buf: &mut Buffer, x: u16, y: u16, toward: (u8, u8, u8), amt: f32) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        let base = match cell.bg {
            Color::Rgb(r, g, b) => (r, g, b),
            _ => (0, 0, 0),
        };
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amt) as u8;
        cell.set_bg(Color::Rgb(
            mix(base.0, toward.0),
            mix(base.1, toward.1),
            mix(base.2, toward.2),
        ));
    }
}

/// Blend every cell in the area toward a colour by a flat amount.
fn wash(buf: &mut Buffer, area: Rect, toward: (u8, u8, u8), amt: f32) {
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            blend_bg(buf, x, y, toward, amt);
        }
    }
}

fn rain(buf: &mut Buffer, area: Rect, t: f32, vis: f32, intensity: f32) {
    let w = area.width as f32;
    let h = area.height as f32;
    let count = ((w * h / 20.0) * intensity) as u32;
    let color = night_shade(Color::Rgb(135, 165, 215), vis);
    for i in 0..count {
        let speed = 16.0 + hashf(i, 7) * 12.0;
        let x0 = hashf(i, 1) * w;
        let y = (hashf(i, 2) * h + t * speed).rem_euclid(h);
        // A slanting streak: horizontal offset grows with the drop's height.
        let x = (x0 + y * 0.5).rem_euclid(w);
        glyph(buf, area, x, y, '\u{2572}', color); // ╲
    }
}

fn snow(buf: &mut Buffer, area: Rect, t: f32, vis: f32) {
    let w = area.width as f32;
    let h = area.height as f32;
    let count = (w * h / 26.0) as u32;
    let color = night_shade(Color::Rgb(232, 238, 248), vis);
    const FLAKES: [char; 3] = ['\u{2744}', '*', '\u{00b7}']; // ❄ * ·
    for i in 0..count {
        let speed = 2.5 + hashf(i, 7) * 3.0;
        let x0 = hashf(i, 1) * w;
        let y = (hashf(i, 2) * h + t * speed).rem_euclid(h);
        // Gentle sideways sway as they fall.
        let sway = (t * 0.8 + i as f32).sin() * 1.6;
        let x = (x0 + sway).rem_euclid(w);
        let ch = FLAKES[(i as usize) % FLAKES.len()];
        glyph(buf, area, x, y, ch, color);
    }
}

fn wind(buf: &mut Buffer, area: Rect, t: f32, vis: f32) {
    let w = area.width as f32;
    let h = area.height as f32;
    let count = (w * h / 45.0) as u32;
    // A soft, ghostly light grey rather than stark white, so the gusts drift
    // across the map like faint wisps.
    let color = night_shade(Color::Rgb(148, 152, 158), vis);
    for i in 0..count {
        let speed = 24.0 + hashf(i, 7) * 16.0;
        let y = hashf(i, 1) * h;
        let x0 = hashf(i, 2) * w;
        let x = (x0 + t * speed).rem_euclid(w);
        let ch = if hashf(i, 5) < 0.5 { '\u{2500}' } else { '~' }; // ─ or ~
        glyph(buf, area, x, y, ch, color);
    }
}

fn fog(buf: &mut Buffer, area: Rect, t: f32) {
    for cy in 0..area.height {
        for cx in 0..area.width {
            let fx = cx as f32;
            let fy = cy as f32;
            // Two drifting sine layers make soft, rolling banks of mist.
            let band =
                0.5 + 0.5 * ((fx * 0.12 - t * 0.6).sin() * 0.6 + (fy * 0.22 + t * 0.3).sin() * 0.4);
            let amt = (0.12 + band * 0.30).clamp(0.0, 0.42);
            blend_bg(buf, area.x + cx, area.y + cy, (128, 134, 148), amt);
        }
    }
}

fn cloud_shadows(buf: &mut Buffer, area: Rect, t: f32) {
    for cy in 0..area.height {
        for cx in 0..area.width {
            let fx = cx as f32;
            let fy = cy as f32;
            // Slow diagonal stripes of shade drifting across the ground.
            let band = (fx * 0.10 + fy * 0.04 - t * 0.5).sin();
            if band > 0.35 {
                let amt = ((band - 0.35) / 0.65) * 0.22;
                blend_bg(buf, area.x + cx, area.y + cy, (3, 5, 14), amt);
            }
        }
    }
}

fn heatwave(buf: &mut Buffer, area: Rect, t: f32) {
    for cy in 0..area.height {
        for cx in 0..area.width {
            let fx = cx as f32;
            let fy = cy as f32;
            // A faint warm haze everywhere, with a rising shimmer.
            let shimmer = ((fy * 0.5 + fx * 0.3 + t * 3.0).sin()).max(0.0);
            let amt = 0.05 + shimmer * 0.06;
            blend_bg(buf, area.x + cx, area.y + cy, (255, 186, 96), amt);
        }
    }
}

/// Brief, bright lightning flashes: a strike roughly every few seconds, in a
/// quick double pulse.
fn lightning(t: f32) -> f32 {
    let ph = t.rem_euclid(5.0);
    if ph < 0.06 {
        0.6
    } else if (0.10..0.15).contains(&ph) {
        0.4
    } else {
        0.0
    }
}
