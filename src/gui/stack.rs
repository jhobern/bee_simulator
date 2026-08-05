//! The side-on Langstroth hive stack, ported from the terminal hive view
//! (`crate::ui::hive`): a stand at the bottom, boxes in the middle (the brood
//! box lowest, higher box indices stacked above) and a lid on top, with every
//! frame drawn as a thin vertical composition bar. Shared by the comb view and
//! the split view so the player can always see which frame they're looking at
//! and, in a split, which frames are staged for the new nucleus.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, pos2};

use crate::sim::Hive;
use crate::sim::interior::{BoxKind, FRAMES_PER_BOX};

use super::yard::{box_units, wood_colors};

// Frame-composition colours, matching the terminal theme (src/ui/theme.rs) so
// the two front-ends read the same.
const HONEY: Color32 = Color32::from_rgb(236, 190, 70);
const NECTAR: Color32 = Color32::from_rgb(206, 152, 44);
const POLLEN: Color32 = Color32::from_rgb(226, 142, 40);
const BROOD: Color32 = Color32::from_rgb(150, 120, 80);
const DRAWN: Color32 = Color32::from_rgb(92, 76, 44);
const BARE: Color32 = Color32::from_rgb(34, 29, 22);
const QUEEN: Color32 = Color32::from_rgb(240, 140, 200);
const SEL_CAP: Color32 = Color32::from_rgb(240, 220, 130);
const STAGED_CAP: Color32 = Color32::from_rgb(120, 220, 235);
const ENTRANCE: Color32 = Color32::from_rgb(24, 17, 10);
const PANEL: Color32 = Color32::from_rgb(30, 26, 20);
const LABEL: Color32 = Color32::from_rgb(185, 155, 115);

/// Fixed stand and lid heights, in pixels — the woodenware base and roof stay
/// the same size regardless of how many boxes the hive has.
const BASE_H: f32 = 16.0;
const LID_H: f32 = 12.0;

/// The stack is scaled so at least this many deep boxes would fit above the
/// stand; a shorter hive is drawn bottom-anchored with that head-room left
/// empty (room to grow) so the frames read like short hive frames rather than
/// stretching to fill the whole panel.
const MIN_DEEP_BOXES: f32 = 4.0;

/// Draw `hive` as a side-on Langstroth stack filling `rect`, and return the
/// frame index the player clicked, if any. `staged` marks frames picked for a
/// split (a cyan cap); the hive's own `selected_frame` gets a yellow cap and
/// the queen's frame a pink dot.
pub fn draw_stack(ui: &mut egui::Ui, rect: Rect, hive: &Hive, staged: Option<&[usize]>) -> Option<usize> {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, PANEL);

    let boxes = hive.boxes();
    if boxes == 0 || hive.frames.is_empty() {
        return None;
    }

    let margin = 8.0;
    let label_w = if rect.width() > 120.0 { 26.0 } else { 0.0 };
    let box_left = rect.left() + margin + label_w;
    let box_right = rect.right() - margin;
    let box_w = (box_right - box_left).max(8.0);
    let strip_w = box_w / FRAMES_PER_BOX as f32;

    // Vertical layout: a fixed-height stand and lid, with the boxes scaled so
    // at least MIN_DEEP_BOXES deep boxes would fit above the stand. The actual
    // stack is drawn bottom-anchored, so a short hive leaves that head-room
    // empty rather than stretching its frames to fill the panel. The per-unit
    // height is also capped against the box width so a deep box stays wider
    // than it is tall (a hive shape) on very tall panels.
    let deep_u = box_units(BoxKind::Deep);
    let units: Vec<f32> = (0..boxes).map(|bi| box_units(hive.box_kind(bi))).collect();
    let box_units_sum: f32 = units.iter().sum();
    let base_h = BASE_H.min(rect.height() * 0.2);
    let lid_h = LID_H.min(rect.height() * 0.15);
    let box_area_h = (rect.height() - 2.0 * margin - base_h - lid_h).max(16.0);
    let capacity_units = box_units_sum.max(MIN_DEEP_BOXES * deep_u);
    let uh_cap = (box_w * 0.6 / deep_u).max(6.0);
    let uh = (box_area_h / capacity_units).clamp(3.0, uh_cap);
    let bottom = rect.bottom() - margin;

    // Stand / floor at the very bottom, in the floor's woodenware colour.
    let (floor_fill, floor_edge) = wood_colors(hive.floor);
    fill_block(
        &painter,
        Rect::from_min_max(pos2(box_left - 2.0, bottom - base_h), pos2(box_right + 2.0, bottom)),
        floor_fill,
        floor_edge,
    );

    // Boxes stacked upward from the stand; remember each frame's strip rect for
    // click hit-testing.
    let mut frame_rects: Vec<(usize, Rect)> = Vec::new();
    let mut box_bottom = bottom - base_h;
    for (bi, &u) in units.iter().enumerate() {
        let bh = u * uh;
        let box_top = box_bottom - bh;
        let (fill_c, edge_c) = wood_colors(hive.box_material(bi));
        let brect = Rect::from_min_max(pos2(box_left, box_top), pos2(box_right, box_bottom));
        // Timber box: the fill shows through the 1px gaps between strips as the
        // wooden cage the frames hang in.
        painter.rect_filled(brect, 0.0, fill_c);

        let base_fi = bi * FRAMES_PER_BOX;
        for fpos in 0..FRAMES_PER_BOX {
            let fi = base_fi + fpos;
            if fi >= hive.frames.len() {
                break;
            }
            let sx = box_left + fpos as f32 * strip_w;
            let strip = Rect::from_min_max(
                pos2(sx + 1.0, box_top + 2.0),
                pos2(sx + strip_w - 1.0, box_bottom - 2.0),
            );
            draw_frame_strip(&painter, strip, hive, fi, staged);
            frame_rects.push((fi, Rect::from_min_max(pos2(sx, box_top), pos2(sx + strip_w, box_bottom))));
        }

        // Box role label to the left (brood box, super or shallow half-super).
        if label_w > 0.0 {
            let role = if bi == 0 {
                "Brd"
            } else if hive.box_kind(bi) == BoxKind::Shallow {
                "Hlf"
            } else {
                "Sup"
            };
            painter.text(
                pos2(rect.left() + margin, (box_top + box_bottom) * 0.5),
                Align2::LEFT_CENTER,
                format!("{role}\n{}", bi + 1),
                FontId::proportional(11.0),
                LABEL,
            );
        }

        // Entrance slot on the bottom lip of the brood box.
        if bi == 0 {
            let ew = (box_w / 3.0).clamp(6.0, 30.0);
            let ex = (box_left + box_right) * 0.5;
            painter.rect_filled(
                Rect::from_min_max(pos2(ex - ew * 0.5, box_bottom - 3.0), pos2(ex + ew * 0.5, box_bottom)),
                0.0,
                ENTRANCE,
            );
        }

        // Seam between this box and the one above — a steel grate if a queen
        // excluder sits there, otherwise a dark timber rim.
        if bi + 1 < boxes {
            let (col, w) = if hive.queen_excluder == Some(bi) {
                (Color32::from_rgb(160, 170, 185), 2.0)
            } else {
                (edge_c, 1.0)
            };
            painter.line_segment([pos2(box_left, box_top), pos2(box_right, box_top)], Stroke::new(w, col));
        }
        box_bottom = box_top;
    }

    // Lid / roof on top of the highest box.
    let (lid_fill, lid_edge) = wood_colors(hive.lid);
    fill_block(
        &painter,
        Rect::from_min_max(pos2(box_left - 3.0, box_bottom - lid_h), pos2(box_right + 3.0, box_bottom)),
        lid_fill,
        lid_edge,
    );

    // Click hit-test: report which frame's strip was clicked.
    let resp = ui.allocate_rect(rect, Sense::click());
    if resp.clicked() && let Some(p) = resp.interact_pointer_pos() {
        return frame_rects.iter().find(|(_, r)| r.contains(p)).map(|(fi, _)| *fi);
    }
    None
}

/// One hanging frame as a thin vertical composition bar: stores and brood
/// stacked from the bottom (honey → nectar → pollen → brood → drawn comb) over
/// bare foundation, with a selection/staged cap and a queen marker.
fn draw_frame_strip(painter: &egui::Painter, r: Rect, hive: &Hive, fi: usize, staged: Option<&[usize]>) {
    let f = &hive.frames[fi];
    let cap = f.capacity().max(1) as f32;
    let h = r.height();
    let seg = |count: usize| count as f32 / cap * h;
    let segments = [
        (seg(f.count(|c| c.is_honey())), HONEY),
        (seg(f.count(|c| c.is_nectar())), NECTAR),
        (seg(f.count(|c| c.is_pollen())), POLLEN),
        (seg(f.count(|c| c.is_brood())), BROOD),
        (seg(f.count(|c| c.is_comb())), DRAWN),
    ];

    painter.rect_filled(r, 0.0, BARE);
    let mut y = r.bottom();
    for (sh, col) in segments {
        if sh <= 0.0 {
            continue;
        }
        let top = (y - sh).max(r.top());
        painter.rect_filled(Rect::from_min_max(pos2(r.left(), top), pos2(r.right(), y)), 0.0, col);
        y = top;
        if y <= r.top() {
            break;
        }
    }

    // Queen marker on her current frame.
    if hive.queen_frame == fi {
        painter.circle_filled(r.center(), (r.width() * 0.34).clamp(2.0, 5.0), QUEEN);
    }

    // Selection / staged cap along the top of the strip.
    let is_staged = staged.is_some_and(|s| s.contains(&fi));
    let is_sel = hive.selected_frame == fi;
    let cap_col = if is_staged {
        Some(STAGED_CAP)
    } else if is_sel {
        Some(SEL_CAP)
    } else {
        None
    };
    if let Some(col) = cap_col {
        painter.rect_filled(Rect::from_min_max(r.left_top(), pos2(r.right(), r.top() + 3.0)), 0.0, col);
    }

    // Frame number within its box, if the strip is wide enough to read.
    if r.width() >= 9.0 {
        painter.text(
            pos2(r.center().x, r.bottom() - 1.0),
            Align2::CENTER_BOTTOM,
            format!("{}", fi % FRAMES_PER_BOX + 1),
            FontId::monospace(9.0),
            if cap_col.is_some() { Color32::BLACK } else { Color32::from_rgb(150, 150, 160) },
        );
    }
}

/// A solid woodenware block (stand or lid) with a darker top edge for depth.
fn fill_block(painter: &egui::Painter, r: Rect, body: Color32, edge: Color32) {
    painter.rect_filled(r, 0.0, body);
    let cap_h = (r.height() * 0.3).min(4.0);
    painter.rect_filled(Rect::from_min_max(r.left_top(), Pos2::new(r.right(), r.top() + cap_h)), 0.0, edge);
}
