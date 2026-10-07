use std::f32::consts::{FRAC_PI_2, TAU};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::app::App;
use crate::geometry::hash01;

use super::hive::{StackOpts, draw_hive_stack};
use super::theme::{BEE, braille_bit, braille_char, night_shade};

/// Base sky/ground colours; [`night_shade`] dims them for the time of day.
const SKY: Color = Color::Rgb(122, 170, 214);
const GROUND: Color = Color::Rgb(72, 106, 52);
const GROUND_DK: Color = Color::Rgb(58, 88, 44);

/// The zoomed-in apiary yard: a little illustrated scene of the selected
/// apiary's hives standing in a row on the grass, each drawn as a scaled-down
/// version of the interactive hive stack. Ambient foragers stream out of each
/// hive and drift back in — the busier a hive is really foraging, the more bees
/// you see buzzing around it. The motion is purely decorative (it doesn't map
/// real bee positions), so bees fan generally upward in varied, wandering arcs
/// and loop a couple of times before settling back onto the hive.
pub fn draw(buf: &mut Buffer, area: Rect, app: &App) {
    let cols = area.width as usize;
    let rows = area.height as usize;
    if cols == 0 || rows == 0 {
        return;
    }
    let light = app.clock.light();

    // Ground occupies the bottom third; the hives stand on the horizon line.
    let ground_rows = (rows / 3).max(2);
    let horizon = rows.saturating_sub(ground_rows).max(1);
    let baseline = area.y + horizon as u16; // absolute row the hive bases rest on

    // --- sky + ground fill ---
    for ry in 0..rows {
        for rx in 0..cols {
            let bg = if ry < horizon {
                SKY
            } else if hash01(rx as i32, ry as i32, 7) < 0.10 {
                GROUND_DK
            } else {
                GROUND
            };
            if let Some(cell) = buf.cell_mut((area.x + rx as u16, area.y + ry as u16)) {
                cell.set_char(' ');
                cell.set_fg(Color::Reset);
                cell.set_bg(night_shade(bg, light));
            }
        }
    }

    let apiary = &app.apiaries[app.sel_apiary];
    let n = apiary.hives.len();
    if n == 0 {
        put_str(
            buf,
            area,
            area.x + 2,
            area.y + rows as u16 / 2,
            "Empty yard \u{2014} press n to add a hive",
            Style::default().fg(Color::Rgb(220, 220, 210)),
        );
        return;
    }

    let opts = StackOpts::mini();
    let slot_w = (area.width / n as u16).max(1);
    let t = app.anim_secs();
    let rmax = (horizon as f32) * 1.15; // bees reach up to / past the sky's top

    // --- ambient bees (accumulated as braille dots, drawn under the hives) ---
    let mut bee_bits = vec![0u8; cols * rows];
    for (hi, hive) in apiary.hives.iter().enumerate() {
        let sw = opts.stack_width().min(slot_w);
        let slot_x = area.x + hi as u16 * slot_w;
        let hx = slot_x + slot_w.saturating_sub(sw) / 2;
        let ex = hx as f32 + sw as f32 / 2.0; // hive entrance, in buffer coords
        let ey = baseline as f32 - 0.5;
        // How far to the side a bee must clear before it may climb, so it reads
        // as leaving/entering through the entrance rather than the hive's top.
        let clear = sw as f32 / 2.0 + 1.5;

        let shown = bee_count(hive.bees_foraging());
        for j in 0..shown {
            let ha = |k: u32| hash01(hi as i32, j as i32, k);
            let speed = 0.015 + ha(4) * 0.025; // ~25..67s round trips
            let u = (t * speed + ha(3)).fract();
            let Some((dx, dy)) = bee_offset(u, ha(1), ha(2), ha(5), rmax, clear) else {
                continue; // off-screen leg of the loop
            };
            let px = ex + dx;
            let py = ey + dy;
            let lx = px - area.x as f32;
            let ly = py - area.y as f32;
            if lx < 0.0 || ly < 0.0 {
                continue;
            }
            let (cx, cy) = (lx.floor() as usize, ly.floor() as usize);
            if cx >= cols || cy >= rows {
                continue;
            }
            let subcol = ((lx - lx.floor()) * 2.0).floor().clamp(0.0, 1.0) as i32;
            let subrow = ((ly - ly.floor()) * 4.0).floor().clamp(0.0, 3.0) as i32;
            bee_bits[cy * cols + cx] |= braille_bit(subcol, subrow);
        }
    }
    let bee_fg = night_shade(BEE, light);
    for cy in 0..rows {
        for cx in 0..cols {
            let bits = bee_bits[cy * cols + cx];
            if bits == 0 {
                continue;
            }
            if let Some(cell) = buf.cell_mut((area.x + cx as u16, area.y + cy as u16)) {
                cell.set_char(braille_char(bits));
                cell.set_fg(bee_fg);
            }
        }
    }

    // --- hives (drawn over the bees) + labels ---
    for (hi, hive) in apiary.hives.iter().enumerate() {
        let sw = opts.stack_width().min(slot_w);
        let sh = opts.stack_height(hive);
        let slot_x = area.x + hi as u16 * slot_w;
        let hx = slot_x + slot_w.saturating_sub(sw) / 2;

        let want_top = baseline as i32 + 1 - sh as i32;
        let top = want_top.max(area.y as i32);
        let height = (baseline as i32 + 1 - top).max(0) as u16;
        let sub = Rect {
            x: hx,
            y: top as u16,
            width: sw,
            height,
        };
        draw_hive_stack(buf, sub, hive, &opts);

        // Number label on the grass, highlighting the selected hive.
        let selected = hi == app.sel_hive;
        let text = if selected {
            format!("\u{25b8}{}\u{25c2}", hi + 1)
        } else {
            format!("{}", hi + 1)
        };
        let style = if selected {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Rgb(240, 210, 120))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Rgb(235, 225, 205))
        };
        let lx = slot_x + slot_w.saturating_sub(text.chars().count() as u16) / 2;
        let ly = (baseline + 1).min(area.y + area.height.saturating_sub(1));
        put_str(buf, area, lx, ly, &text, style);
    }
}

/// How many ambient bees to buzz around a hive foraging `foraging` real bees.
/// A gentle square-root curve keeps the scene from getting cluttered while
/// still showing a busy hive as busier than a quiet one.
fn bee_count(foraging: usize) -> usize {
    if foraging == 0 {
        return 0;
    }
    ((foraging as f32).sqrt() * 1.2).round().clamp(1.0, 28.0) as usize
}

/// The screen-space offset (in cells) of an ambient bee from its hive entrance,
/// at loop phase `u` in `0..1`. Returns `None` while the bee is off past the
/// top edge (the pause between leaving and coming back). Bees skim sideways out
/// of the entrance and only then climb — so they read as leaving through the
/// doorway at the bottom, not the hive's roof — fanning in varied directions
/// with a wandering wiggle, and on the way home they drop back to the entrance
/// from the side and loop a couple of times before settling in. `clear` is how
/// far to the side (past the hive's edge) a bee reaches before climbing.
fn bee_offset(
    u: f32,
    r_ang: f32,
    r_ang2: f32,
    r_wob: f32,
    rmax: f32,
    clear: f32,
) -> Option<(f32, f32)> {
    let ss = |x: f32| x * x * (3.0 - 2.0 * x); // smoothstep
    let side_out = if r_ang < 0.5 { -1.0 } else { 1.0 };
    let side_in = if r_ang2 < 0.5 { -1.0 } else { 1.0 };
    let reach_x = rmax * 0.45; // extra sideways drift on top of `clear`
    let wob = 1.2 + r_wob * 2.4; // wiggle amplitude (cells)
    let wobn = 2.0 + (r_wob * 3.0).floor(); // wiggle frequency
    let phase = r_ang * TAU;

    if u < 0.42 {
        // Outbound: slide sideways out of the entrance first (dy ~ 0), briefly
        // dipping onto the grass, then climb up and away.
        let d = u / 0.42;
        let skim = ss((d / 0.30).min(1.0));
        let climb = ss(((d - 0.20) / 0.80).max(0.0));
        let wiggle = climb * ((d * wobn * TAU + phase).sin()) * wob;
        let dx = side_out * (clear * skim + reach_x * climb) + wiggle;
        let dy = -rmax * climb + skim * (1.0 - skim) * 1.2; // grass dip while low
        Some((dx, dy))
    } else if u < 0.50 {
        // Briefly out of sight beyond the top of the yard.
        None
    } else if u < 0.80 {
        // Inbound: descend from a fresh side back toward the entrance, ending
        // just outside it at doorway height.
        let d = (u - 0.50) / 0.30;
        let fall = ss(d);
        let wiggle = (1.0 - fall) * ((d * wobn * TAU + phase).sin()) * wob;
        let dx = side_in * (clear + reach_x * (1.0 - fall)) + wiggle;
        let dy = -rmax * (1.0 - fall);
        Some((dx, dy))
    } else {
        // Landing: loop a couple of times around the entrance, spiralling in.
        let d = (u - 0.80) / 0.20;
        let loops = 2.0;
        let a = side_in * FRAC_PI_2 + TAU * loops * d;
        let r = clear * (1.0 - ss(d));
        Some((a.cos() * r, a.sin() * r * 0.6 - 0.4))
    }
}

/// Write `s` into the buffer at `(x, y)`, clipped to `area`.
fn put_str(buf: &mut Buffer, area: Rect, x: u16, y: u16, s: &str, style: Style) {
    if y < area.y || y >= area.y + area.height {
        return;
    }
    for (cx, ch) in (x..).zip(s.chars()) {
        if cx >= area.x + area.width {
            break;
        }
        if cx < area.x {
            continue;
        }
        if let Some(cell) = buf.cell_mut((cx, y)) {
            cell.set_char(ch);
            cell.set_style(style);
        }
    }
}
