//! The side-on Langstroth hive stack, ported from the terminal hive view
//! (`crate::ui::hive`): a stand at the bottom, boxes in the middle (the brood
//! box lowest, higher box indices stacked above) and a lid on top, with every
//! frame drawn as a thin vertical composition bar. Shared by the comb view and
//! the split view so the player can always see which frame they're looking at
//! and, in a split, which frames have been lifted out into the new nucleus.

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, pos2};

use crate::app::{BoxRef, FrameRef};
use crate::sim::Hive;
use crate::sim::interior::{BoxKind, FRAMES_PER_BOX, MAX_BOXES};

use super::yard::{box_units, wood_colors};

// Frame-composition colours. Every one of them is a [`CellClass`] swatch out
// of [`crate::comb_palette`] — the same table the comb itself is painted from
// and the same table the legend shows — so a band on a strip, a cell on the
// open frame and a line in the key are all the one colour, and all of them are
// held to the same measured ΔE spacing. The strips used to carry a private
// copy of the terminal theme's colours, which is how nectar and pollen ended
// up 1.6 ΔE apart for a protanope.
const fn c32(c: crate::comb_palette::Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

const QUEEN: Color32 = Color32::from_rgb(240, 140, 200);
const SEL_CAP: Color32 = Color32::from_rgb(240, 220, 130);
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

/// A frame in flight between the mouse button going down and coming up again.
///
/// Carries more than the frame's address because a drop lands on a stack that
/// may know nothing about where the frame came from — on the frame bench the
/// two hives are different colonies — and the slot under the cursor has to
/// colour itself as accepting or refusing *before* the player lets go.
#[derive(Clone, Copy, Debug)]
pub struct FrameDrag {
    /// Where the frame was picked up from.
    pub from: FrameRef,
    /// Its depth in cell rows, since only same-depth frames swap slots.
    pub rows: usize,
    /// Whether the queen herself is on it, which pins it to its own hive.
    pub queen: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct StoredFrameDrag {
    pub apiary: usize,
    pub id: u64,
    pub rows: usize,
}

/// A whole box in flight — the eight-frames-at-once version of [`FrameDrag`],
/// picked up by its label on the left of the stack.
#[derive(Clone, Copy, Debug)]
pub struct BoxDrag {
    /// Where the box was lifted off.
    pub from: BoxRef,
    /// Whether the queen is in it, which pins it to its own hive.
    pub queen: bool,
}

/// What the player did to a stack this frame.
#[derive(Clone, Copy, Debug)]
pub enum StackEvent {
    /// A frame was clicked: bring it into the comb view.
    Select(FrameRef),
    /// A frame was dropped onto a slot: swap the two over.
    Swap {
        src: FrameRef,
        dst: FrameRef,
    },
    /// A box was set down at a height on a stack: restack it there.
    MoveBox {
        src: BoxRef,
        dst: BoxRef,
    },
    StoreFrame {
        src: FrameRef,
    },
    RestoreFrame {
        apiary: usize,
        stored: u64,
        dst: FrameRef,
    },
}

/// A view's own ruling on whether a held frame may land on a slot, consulted
/// before the stack's default rules: `Some((accept, why))` decides, `None`
/// falls through to the default (same depth, the queen stays home).
pub type DropRule<'a> = &'a dyn Fn(&FrameDrag, FrameRef) -> Option<(bool, &'static str)>;

/// How one stack is drawn and what it will let the player do.
pub struct StackOpts<'a> {
    /// Which hive of the selected apiary this stack shows, so a frame dragged
    /// out of it (or dropped into it) knows which colony it belongs to.
    pub hive: usize,
    /// Slots whose frame has been lifted out (into a split's nucleus), drawn as
    /// an empty gap that can't be picked up but can still take a drop.
    pub vacant: Option<&'a [usize]>,
    /// Overrides the default drop rules, for views with rules of their own.
    pub verdict: Option<DropRule<'a>>,
    /// A caption drawn along the top (the frame bench names every hive).
    pub caption: Option<String>,
    /// Whether frames here can be picked up and dropped. Off for a read-only
    /// stack, so a view that isn't about rearranging can't be rearranged by a
    /// stray drag.
    pub draggable: bool,
    /// Fractional time (whole tick plus the renderer's sub-tick) the queen
    /// marker is read at, the same value the comb view animates her by. The
    /// marker and the comb are two views of one queen drawn side by side, so
    /// they have to come from one source: her logical `queen_frame` is set the
    /// moment a hop is *planned*, while she is still walking the frame she is
    /// on, so a marker drawn from it sits on a frame she is not on yet.
    /// `None` where no time is available, which falls back to the logical
    /// frame (see [`marker_frame`]).
    pub time: Option<f64>,
}

impl StackOpts<'_> {
    /// A plain interactive stack of hive `hive`, with nothing staged.
    pub fn hive(hive: usize) -> Self {
        Self {
            hive,
            vacant: None,
            verdict: None,
            caption: None,
            draggable: true,
            time: None,
        }
    }

    /// The same stack with the queen marker read at fractional time `time`
    /// (whole tick plus the renderer's sub-tick).
    pub fn at(mut self, time: f64) -> Self {
        self.time = Some(time);
        self
    }
}

/// Which frame the queen marker is painted on: where she is actually being
/// drawn at `time`, falling back to her logical frame.
///
/// The fallback is load-bearing, not a formality. `queen_anim` is
/// interior-view only and never persisted, and `QueenAnim::ready` is false
/// until she has been placed, so a freshly loaded game — or any hive that has
/// not been opened — has no animation at all and the logical frame is the only
/// answer there is.
fn marker_frame(hive: &Hive, time: Option<f64>) -> usize {
    time.and_then(|t| hive.queen_anim.at(t))
        .map_or(hive.queen_frame, |(f, _)| f)
}

/// Colour of the outline drawn round a slot a frame is hovering over: green
/// where it would land, red where the swap would be refused.
const DROP_OK: Color32 = Color32::from_rgb(120, 220, 140);
const DROP_NO: Color32 = Color32::from_rgb(225, 110, 95);

/// Draw `hive` as a side-on Langstroth stack filling `rect`, and return what the
/// player did to it, if anything.
///
/// Frames can be picked up and dropped on one another to swap them over — the
/// mouse gesture a beekeeper would make at the hive — including across two
/// stacks drawn side by side, which is how a frame moves between colonies. The
/// hive's own `selected_frame` gets a yellow cap, the queen's frame a pink dot,
/// and a vacant slot (its frame lifted out into a split) shows as a gap.
pub fn draw_stack(
    ui: &mut egui::Ui,
    rect: Rect,
    hive: &Hive,
    opts: &StackOpts<'_>,
) -> Option<StackEvent> {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, PANEL);

    let boxes = hive.boxes();
    if boxes == 0 || hive.frames.is_empty() {
        return None;
    }

    let queen_frame = marker_frame(hive, opts.time);

    let margin = 8.0;
    let cap_h = if opts.caption.is_some() { 16.0 } else { 0.0 };
    if let Some(text) = &opts.caption {
        painter.text(
            pos2(rect.center().x, rect.top() + 3.0),
            Align2::CENTER_TOP,
            text,
            FontId::proportional(12.0),
            LABEL,
        );
    }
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
    let box_area_h = (rect.height() - 2.0 * margin - cap_h - base_h - lid_h).max(16.0);
    let capacity_units = box_units_sum.max(MIN_DEEP_BOXES * deep_u);
    let uh_cap = (box_w * 0.6 / deep_u).max(6.0);
    let uh = (box_area_h / capacity_units).clamp(3.0, uh_cap);
    let bottom = rect.bottom() - margin;

    // Stand / floor at the very bottom, in the floor's woodenware colour.
    let (floor_fill, floor_edge) = wood_colors(hive.floor);
    fill_block(
        &painter,
        Rect::from_min_max(
            pos2(box_left - 2.0, bottom - base_h),
            pos2(box_right + 2.0, bottom),
        ),
        floor_fill,
        floor_edge,
    );

    // Boxes stacked upward from the stand; remember each frame's strip rect for
    // click hit-testing.
    let mut frame_rects: Vec<(usize, Rect)> = Vec::new();
    // Each box's grab handle (its label gutter) and the box body it belongs to,
    // for picking the whole box up.
    let mut box_rects: Vec<(usize, Rect, Rect)> = Vec::new();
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
            if is_vacant(opts, fi) {
                draw_gap(&painter, strip);
            } else {
                draw_frame_strip(&painter, strip, hive, fi, queen_frame);
            }
            frame_rects.push((
                fi,
                Rect::from_min_max(pos2(sx, box_top), pos2(sx + strip_w, box_bottom)),
            ));
        }

        // Box role label to the left (brood box, super or shallow half-super).
        // The gutter it sits in doubles as the handle the whole box is carried
        // by, so a box is lifted from its side the way a real one is.
        if label_w > 0.0 {
            box_rects.push((
                bi,
                Rect::from_min_max(
                    pos2(rect.left() + 2.0, box_top),
                    pos2(box_left - 1.0, box_bottom),
                ),
                brect,
            ));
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
            // Two rows of dots under the label: the universal "this can be
            // dragged" mark, so the handle is findable without a tooltip.
            if opts.draggable && bi > 0 && box_can_move(opts) {
                let gx = rect.left() + margin + 6.0;
                let gy = (box_top + box_bottom) * 0.5 + 14.0;
                for row in 0..2 {
                    for col in 0..2 {
                        painter.circle_filled(
                            pos2(gx + col as f32 * 4.0, gy + row as f32 * 4.0),
                            1.0,
                            LABEL,
                        );
                    }
                }
            }
        }

        // Entrance slot on the bottom lip of the brood box.
        if bi == 0 {
            let ew = (box_w / 3.0).clamp(6.0, 30.0);
            let ex = (box_left + box_right) * 0.5;
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(ex - ew * 0.5, box_bottom - 3.0),
                    pos2(ex + ew * 0.5, box_bottom),
                ),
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
            painter.line_segment(
                [pos2(box_left, box_top), pos2(box_right, box_top)],
                Stroke::new(w, col),
            );
        }
        box_bottom = box_top;
    }

    // Lid / roof on top of the highest box.
    let (lid_fill, lid_edge) = wood_colors(hive.lid);
    let lid_rect = Rect::from_min_max(
        pos2(box_left - 3.0, box_bottom - lid_h),
        pos2(box_right + 3.0, box_bottom),
    );
    fill_block(&painter, lid_rect, lid_fill, lid_edge);

    // Interaction: every frame is its own little widget, so one can be picked up
    // and dropped onto another. The slot under a held frame outlines itself
    // green or red so the player knows whether letting go will do anything
    // before they do it.
    let mut event = None;
    let mut refusal: Option<&'static str> = None;

    // Whole-box handles first: the gutter beside each box picks it up, and a
    // box dropped on a gutter slides in at that height (the lid takes it on
    // top). Boxes above the landing place ride up, as they do on the hive
    // stand.
    if box_can_move(opts) {
        let mut targets: Vec<(usize, Rect, f32)> = box_rects
            .iter()
            .map(|&(bi, gutter, body)| (bi, gutter, body.bottom()))
            .collect();
        // The roof is the "set it on top" target.
        targets.push((boxes, lid_rect, lid_rect.bottom()));
        for (bi, gutter, seam_y) in targets {
            let me = BoxRef {
                hive: opts.hive,
                box_i: bi,
            };
            let liftable = opts.draggable && bi > 0 && bi < boxes;
            let sense = if liftable {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            };
            let resp = ui.interact(gutter, Id::new(("hive-box", opts.hive, bi)), sense);
            if liftable {
                let start = bi * FRAMES_PER_BOX;
                resp.dnd_set_drag_payload(BoxDrag {
                    from: me,
                    queen: (start..start + FRAMES_PER_BOX).contains(&hive.queen_frame),
                });
                if ui.ctx().is_being_dragged(resp.id)
                    && let Some(&(_, _, body)) = box_rects.iter().find(|&&(i, _, _)| i == bi)
                {
                    // The box is in the air: show the gap it left behind.
                    painter.rect_filled(body, 0.0, Color32::from_black_alpha(170));
                }
            }
            if let Some(drag) = resp.dnd_hover_payload::<BoxDrag>() {
                let (accept, why) = box_drop_verdict(&drag, hive, me);
                let col = if accept { DROP_OK } else { DROP_NO };
                painter.rect_stroke(gutter, 0.0, Stroke::new(2.0, col), egui::StrokeKind::Inside);
                // A line along the seam the box would slot into, so the drop
                // reads as a height on the stack and not as a swap.
                painter.line_segment(
                    [pos2(box_left, seam_y), pos2(box_right, seam_y)],
                    Stroke::new(3.0, col),
                );
                if !accept && !why.is_empty() {
                    refusal = Some(why);
                }
            }
            if let Some(drag) = resp.dnd_release_payload::<BoxDrag>() {
                event = Some(StackEvent::MoveBox {
                    src: drag.from,
                    dst: me,
                });
            }
        }
    }

    for (fi, hit) in frame_rects {
        let me = FrameRef {
            hive: opts.hive,
            frame: fi,
        };
        let vacant = is_vacant(opts, fi);
        let sense = if opts.draggable && !vacant {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let resp = ui.interact(hit, Id::new(("hive-frame", opts.hive, fi)), sense);
        if resp.clicked() {
            event = Some(StackEvent::Select(me));
        }
        if !opts.draggable {
            continue;
        }
        if !vacant {
            resp.dnd_set_drag_payload(FrameDrag {
                from: me,
                rows: hive.frames[fi].rows,
                queen: hive.queen_frame == fi,
            });
        }
        if ui.ctx().is_being_dragged(resp.id) {
            // The frame is in the air: show the slot it came out of as empty.
            draw_gap(&painter, hit.shrink(1.0));
        }
        if let Some(drag) = resp.dnd_hover_payload::<FrameDrag>() {
            let (accept, why) = opts
                .verdict
                .and_then(|rule| rule(&drag, me))
                .unwrap_or_else(|| drop_verdict(&drag, hive, me));
            painter.rect_stroke(
                hit,
                0.0,
                Stroke::new(2.0, if accept { DROP_OK } else { DROP_NO }),
                egui::StrokeKind::Inside,
            );
            if !accept && !why.is_empty() {
                refusal = Some(why);
            }
        }
        if resp.dnd_hover_payload::<FrameDrag>().is_some()
            && let Some(drag) = resp.dnd_release_payload::<FrameDrag>()
            && drag.from != me
        {
            event = Some(StackEvent::Swap {
                src: drag.from,
                dst: me,
            });
        }
        if opts.vacant.is_none() {
            if let Some(drag) = resp.dnd_hover_payload::<StoredFrameDrag>() {
                let (accept, why) = stored_drop_verdict(&drag, hive, fi);
                painter.rect_stroke(
                    hit,
                    0.0,
                    Stroke::new(2.0, if accept { DROP_OK } else { DROP_NO }),
                    egui::StrokeKind::Inside,
                );
                if !accept {
                    refusal = Some(why);
                }
            }
            if let Some(drag) = resp.dnd_release_payload::<StoredFrameDrag>() {
                event = Some(StackEvent::RestoreFrame {
                    apiary: drag.apiary,
                    stored: drag.id,
                    dst: me,
                });
            }
        }
    }
    // Say *why* a slot is refusing the frame, rather than leaving the player to
    // guess at a red outline.
    if let Some(why) = refusal
        && let Some(p) = ui.ctx().pointer_interact_pos()
    {
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::new(("frame-refusal", opts.hive)),
        ));
        let at = p + egui::vec2(16.0, 20.0);
        let galley = painter.layout_no_wrap(why.to_string(), FontId::proportional(12.0), DROP_NO);
        painter.rect_filled(
            Rect::from_min_size(at, galley.size()).expand(4.0),
            3.0,
            Color32::from_black_alpha(210),
        );
        painter.galley(at, galley, DROP_NO);
    }
    event
}

/// Whether a held frame may land on `slot`, and why not if it may not. The sim
/// has the final say (see [`crate::App::move_frame`]); this is the same rule
/// read ahead of the drop so the cursor can promise what will happen.
fn drop_verdict(drag: &FrameDrag, hive: &Hive, slot: FrameRef) -> (bool, &'static str) {
    if drag.from == slot {
        return (false, "");
    }
    let Some(frame) = hive.frames.get(slot.frame) else {
        return (false, "no such frame");
    };
    if frame.rows != drag.rows {
        return (false, "frames of different depth can't swap slots");
    }
    let across = drag.from.hive != slot.hive;
    if across && (drag.queen || hive.queen_frame == slot.frame) {
        return (false, "the queen stays with her hive");
    }
    (true, "")
}

fn stored_drop_verdict(drag: &StoredFrameDrag, hive: &Hive, slot: usize) -> (bool, &'static str) {
    let frame = &hive.frames[slot];
    if frame.rows != drag.rows {
        return (false, "frames of different depth can't swap slots");
    }
    if !hive.is_queenless() && hive.queen_frame == slot {
        return (false, "the queen stays with her hive");
    }
    if frame.cells.iter().any(|c| c.is_brood()) {
        return (false, "brood must remain in a colony");
    }
    (true, "")
}

/// Whether this stack lets whole boxes be picked up and put down. A view with
/// frames staged out of the hive (a split's nucleus) is mid-operation, so its
/// boxes stay where they are until that is settled.
fn box_can_move(opts: &StackOpts<'_>) -> bool {
    opts.vacant.is_none()
}

/// Whether a held box may be set down at `dst`, and why not if it may not —
/// the same rules [`crate::App::move_box`] enforces, read ahead of the drop.
fn box_drop_verdict(drag: &BoxDrag, hive: &Hive, dst: BoxRef) -> (bool, &'static str) {
    if dst.box_i == 0 {
        return (false, "nothing goes under the brood box");
    }
    let across = drag.from.hive != dst.hive;
    if !across && (dst.box_i == drag.from.box_i || dst.box_i == drag.from.box_i + 1) {
        return (false, "");
    }
    if across {
        if drag.queen {
            return (false, "the queen is in that box — split the hive instead");
        }
        if hive.boxes() >= MAX_BOXES {
            return (false, "this hive is already at its full height");
        }
    }
    (true, "")
}

/// Draw the frame currently being carried by the pointer, so a drag across the
/// bench reads as picking a frame up out of the hive rather than as the slot
/// merely blinking. Call once per frame, after every stack has been drawn.
pub fn draw_dragged_frame(ui: &egui::Ui, hives: &[Hive]) {
    let ctx = ui.ctx();
    if let Some(drag) = egui::DragAndDrop::payload::<BoxDrag>(ctx)
        && let Some(p) = ctx.pointer_interact_pos()
        && let Some(hive) = hives.get(drag.from.hive)
    {
        draw_box_ghost(ui, hive, drag.from.box_i, p);
        return;
    }
    let Some(drag) = egui::DragAndDrop::payload::<FrameDrag>(ctx) else {
        return;
    };
    let Some(p) = ctx.pointer_interact_pos() else {
        return;
    };
    let Some(hive) = hives.get(drag.from.hive) else {
        return;
    };
    draw_frame_ghost(ui, hive, drag.from.frame, p);
}

/// Draw frame `fi` of `hive` as a frame lifted out of its box, held at `p`.
/// Used for the pointer's ghost while dragging, including by views whose
/// stacks aren't hives of the apiary (a split's nucleus box).
///
/// A frame in the air is not being drawn in the comb view beside it, and the
/// drag rules ("the queen stays with her hive") are about the real queen, so
/// the ghost marks her logical frame.
pub fn draw_frame_ghost(ui: &egui::Ui, hive: &Hive, fi: usize, p: Pos2) {
    if fi >= hive.frames.len() {
        return;
    }
    let ctx = ui.ctx();
    let ghost = Rect::from_center_size(p, egui::vec2(18.0, 62.0));
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::new("dragged-frame"),
    ));
    painter.rect_filled(ghost.expand(2.0), 2.0, Color32::from_black_alpha(120));
    draw_frame_strip(&painter, ghost, hive, fi, hive.queen_frame);
    painter.rect_stroke(
        ghost,
        0.0,
        Stroke::new(1.0, SEL_CAP),
        egui::StrokeKind::Outside,
    );
}

/// Draw box `bi` of `hive` as a box of frames held at `p` — the whole-box
/// answer to [`draw_frame_ghost`], with each frame it carries drawn in it so
/// the player can see what they are about to put down.
fn draw_box_ghost(ui: &egui::Ui, hive: &Hive, bi: usize, p: Pos2) {
    let base_fi = bi * FRAMES_PER_BOX;
    if base_fi >= hive.frames.len() {
        return;
    }
    let n = (hive.frames.len() - base_fi).min(FRAMES_PER_BOX);
    let ghost = Rect::from_center_size(p, egui::vec2(8.0 * n as f32 + 4.0, 56.0));
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::new("dragged-box"),
    ));
    let (fill, edge) = wood_colors(hive.box_material(bi));
    painter.rect_filled(ghost.expand(3.0), 2.0, Color32::from_black_alpha(140));
    painter.rect_filled(ghost, 0.0, fill);
    let strip_w = ghost.width() / n as f32;
    for fpos in 0..n {
        let sx = ghost.left() + fpos as f32 * strip_w;
        draw_frame_strip(
            &painter,
            Rect::from_min_max(
                pos2(sx + 1.0, ghost.top() + 2.0),
                pos2(sx + strip_w - 1.0, ghost.bottom() - 2.0),
            ),
            hive,
            base_fi + fpos,
            hive.queen_frame,
        );
    }
    painter.rect_stroke(
        ghost,
        0.0,
        Stroke::new(1.0, edge),
        egui::StrokeKind::Outside,
    );
}

/// One hanging frame as a thin vertical composition bar, read top to bottom:
/// capped honey, open honey, syrup, nectar, bee bread, pollen, brood, empty
/// drawn comb, and then bare foundation filling whatever is left at the bottom.
/// A selection cap and a queen marker go over the top.
///
/// That order is the frame itself. Bees store their honey in an arch over the
/// brood and work it up into the corners, keep the pollen in a band between
/// the two, and raise brood in the middle and bottom of the comb — so a strip
/// built downward from honey is a sketch of the frame the player would lift
/// out. Stacking it upward from honey, as this used to, drew every frame
/// upside down.
///
/// Syrup is counted. A colony fed through a dearth can hold most of a frame in
/// it, and leaving it out made a frame you had just fed look as bare as one
/// that was starving.
fn draw_frame_strip(painter: &egui::Painter, r: Rect, hive: &Hive, fi: usize, queen_frame: usize) {
    let f = &hive.frames[fi];
    draw_stored_frame_strip(painter, r, f);

    // Queen marker on the frame she is drawn on (see [`marker_frame`]). During
    // a crossing she is deliberately out of sight round the frame's edge; the
    // marker stays on the frame she left until that leg ends, because that is
    // the frame the comb view is still drawing her off.
    if queen_frame == fi {
        painter.circle_filled(r.center(), (r.width() * 0.34).clamp(2.0, 5.0), QUEEN);
    }

    // Selection cap along the top of the strip.
    let cap_col = (hive.selected_frame == fi).then_some(SEL_CAP);
    if let Some(col) = cap_col {
        painter.rect_filled(
            Rect::from_min_max(r.left_top(), pos2(r.right(), r.top() + 3.0)),
            0.0,
            col,
        );
    }

    // Frame number within its box, if the strip is wide enough to read.
    if r.width() >= 9.0 {
        painter.text(
            pos2(r.center().x, r.bottom() - 1.0),
            Align2::CENTER_BOTTOM,
            format!("{}", fi % FRAMES_PER_BOX + 1),
            FontId::monospace(9.0),
            if cap_col.is_some() {
                Color32::BLACK
            } else {
                Color32::from_rgb(150, 150, 160)
            },
        );
    }
}

pub(super) fn draw_stored_frame_strip(
    painter: &egui::Painter,
    r: Rect,
    f: &crate::sim::interior::Frame,
) {
    let cap = f.capacity().max(1) as f32;
    let h = r.height();
    let segments = strip_bands(f).map(|(n, col)| (n as f32 / cap * h, col));

    painter.rect_filled(r, 0.0, c32(crate::comb_palette::CellClass::Bare.swatch()));
    let mut y = r.top();
    for (sh, col) in segments {
        if sh <= 0.0 {
            continue;
        }
        let bottom = (y + sh).min(r.bottom());
        painter.rect_filled(
            Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), bottom)),
            0.0,
            col,
        );
        y = bottom;
        if y >= r.bottom() {
            break;
        }
    }
}

/// The bands of a frame strip, as a cell count and a colour each, in the order
/// they are drawn from the top of the frame downward. Both the counting and the
/// order are [`crate::comb_palette::strip_bands`], shared with the terminal; all
/// this adds is egui's colour type.
fn strip_bands(f: &crate::sim::interior::Frame) -> [(usize, Color32); 8] {
    crate::comb_palette::strip_bands(f).map(|(n, k)| (n, c32(k.swatch())))
}

/// Whether slot `fi` has had its frame lifted out (see [`StackOpts::vacant`]).
fn is_vacant(opts: &StackOpts<'_>, fi: usize) -> bool {
    opts.vacant.is_some_and(|v| v.contains(&fi))
}

/// An empty slot where a frame has been lifted out of the box.
fn draw_gap(painter: &egui::Painter, r: Rect) {
    painter.rect_filled(r, 0.0, c32(crate::comb_palette::CellClass::Bare.swatch()));
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, LABEL), egui::StrokeKind::Inside);
}

/// A solid woodenware block (stand or lid) with a darker top edge for depth.
fn fill_block(painter: &egui::Painter, r: Rect, body: Color32, edge: Color32) {
    painter.rect_filled(r, 0.0, body);
    let cap_h = (r.height() * 0.3).min(4.0);
    painter.rect_filled(
        Rect::from_min_max(r.left_top(), Pos2::new(r.right(), r.top() + cap_h)),
        0.0,
        edge,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::interior::{CELL_UNITS, Cell, Frame};

    fn frame_of(cells: &[(Cell, usize)]) -> Frame {
        let mut f = Frame::new();
        let mut i = 0;
        for &(c, n) in cells {
            for _ in 0..n {
                f.cells[i] = c;
                i += 1;
            }
        }
        f
    }

    /// Syrup shows in a frame strip.
    ///
    /// A fed colony's frames are full of it over autumn, and the strip used to
    /// count only honey, nectar, pollen, bee bread and brood — so a box the
    /// bees had just taken two litres of sugar into read as empty drawn comb,
    /// which is exactly the opposite of what the feeding decision needs.
    #[test]
    fn a_syruped_frame_does_not_read_as_empty() {
        let f = frame_of(&[(Cell::Syrup(CELL_UNITS), 300), (Cell::Comb, 100)]);
        let bands = strip_bands(&f);
        let syrup = bands
            .iter()
            .find(|&&(_, c)| c == c32(crate::comb_palette::CellClass::Syrup.swatch()))
            .unwrap()
            .0;
        assert_eq!(syrup, 300, "the syrup in the frame must be counted");
    }

    /// The bands are stacked the way a frame fills: honey over the top, the
    /// brood nest below it, bare comb at the bottom.
    #[test]
    fn the_bands_run_honey_down_to_brood() {
        let f = frame_of(&[
            (Cell::CappedHoney(CELL_UNITS), 1),
            (Cell::Honey(CELL_UNITS), 2),
            (Cell::Syrup(CELL_UNITS), 3),
            (Cell::Nectar(CELL_UNITS), 4),
            (Cell::BeeBread(crate::sim::interior::POLLEN_CELL_UNITS), 5),
            (Cell::Pollen(crate::sim::interior::POLLEN_CELL_UNITS), 6),
            (Cell::Egg { age: 0 }, 7),
            (Cell::Comb, 8),
        ]);
        let bands = strip_bands(&f);
        let counts: Vec<usize> = bands.iter().map(|&(n, _)| n).collect();
        assert_eq!(counts, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        // Each band is painted in that class's own swatch out of the shared
        // palette, in the order the frame fills.
        use crate::comb_palette::CellClass as K;
        let colours: Vec<Color32> = bands.iter().map(|&(_, c)| c).collect();
        assert_eq!(
            colours,
            [
                K::CappedHoney,
                K::Honey,
                K::Syrup,
                K::Nectar,
                K::BeeBread,
                K::Pollen,
                K::CappedBrood,
                K::Comb,
            ]
            .map(|k| c32(k.swatch()))
            .to_vec()
        );
    }

    /// Capped honey is counted once, as capped — not again as open honey.
    #[test]
    fn capped_honey_is_not_counted_twice() {
        let f = frame_of(&[(Cell::CappedHoney(CELL_UNITS), 40)]);
        let bands = strip_bands(&f);
        assert_eq!(bands[0].0, 40);
        assert_eq!(bands[1].0, 0);
    }

    /// Every shape a headless paint of `hive`'s stack laid down, flattened:
    /// a painter hands back nested groups, and the queen's dot is one circle
    /// somewhere inside them.
    fn stack_shapes(hive: &Hive, opts: &StackOpts<'_>) -> Vec<egui::Shape> {
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 520.0));
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            draw_stack(ui, rect, hive, opts);
        });
        let mut flat = Vec::new();
        fn push(flat: &mut Vec<egui::Shape>, s: egui::Shape) {
            match s {
                egui::Shape::Vec(v) => v.into_iter().for_each(|s| push(flat, s)),
                s => flat.push(s),
            }
        }
        for c in out.shapes {
            push(&mut flat, c.shape);
        }
        flat
    }

    /// Where the queen's pink dot was painted.
    fn queen_dot(shapes: &[egui::Shape]) -> Pos2 {
        let dots: Vec<Pos2> = shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Circle(c) if c.fill == QUEEN => Some(c.center),
                _ => None,
            })
            .collect();
        assert_eq!(dots.len(), 1, "exactly one queen marker is painted");
        dots[0]
    }

    /// The horizontal span of the selection cap, which marks the strip of
    /// `hive.selected_frame`. Setting the selection is how a test asks "which
    /// frame is this column?" without rebuilding the stack's own layout.
    fn selected_span(shapes: &[egui::Shape]) -> egui::Rangef {
        let caps: Vec<egui::Rangef> = shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Rect(r) if r.fill == SEL_CAP => Some(r.rect.x_range()),
                _ => None,
            })
            .collect();
        assert_eq!(caps.len(), 1, "exactly one frame is capped as selected");
        caps[0]
    }

    /// A colony far enough along to have the queen mid-round, with the hive
    /// open so her walk is being animated, wound on until her logical frame
    /// and the frame she is drawn on are two different frames.
    ///
    /// That state is not a corner case: she is moved logically the instant a
    /// hop is planned, and the plan she is working through can be seconds
    /// long, so it is most of the time.
    fn hive_mid_hop() -> (Hive, f64) {
        let mut app =
            crate::App::with_seed_map(7, crate::sim::MapKind::Procedural { w: 24, h: 16 });
        app.view = crate::app::ViewMode::Hive;
        for _ in 0..600 {
            app.tick();
        }
        for _ in 0..4000 {
            app.tick();
            let time = app.clock.tick as f64;
            let hive = app.current_hive();
            if hive
                .queen_anim
                .at(time)
                .is_some_and(|(f, _)| f != hive.queen_frame)
            {
                return (hive.clone(), time);
            }
        }
        panic!("the queen never got mid-hop, so there is nothing to test");
    }

    /// The marker is painted on the frame the comb view draws her on.
    ///
    /// The pink dot and the comb are read side by side, and they used to come
    /// from different places: the dot from `queen_frame`, which `amble_queen`
    /// sets the moment a hop is *planned*, and the comb from
    /// `queen_anim.at`, the leg she is actually walking. Since legs are queued
    /// after the end of the existing plan, the dot ran a whole plan ahead of
    /// the queen — on a frame she had not reached while she was still drawn on
    /// the one she was leaving.
    #[test]
    fn the_marker_sits_on_the_frame_the_comb_draws_her_on() {
        let (mut hive, time) = hive_mid_hop();
        let drawn = hive.queen_anim.at(time).unwrap().0;
        assert_ne!(
            drawn, hive.queen_frame,
            "the setup must actually catch her mid-plan, or this proves nothing"
        );

        // Cap the frame she is drawn on: the dot must land in that column.
        hive.selected_frame = drawn;
        let shapes = stack_shapes(&hive, &StackOpts::hive(0).at(time));
        let dot = queen_dot(&shapes);
        assert!(
            selected_span(&shapes).contains(dot.x),
            "the queen marker is painted on frame {drawn}, where she is drawn"
        );

        // And not on her logical frame, which is where she is only going.
        hive.selected_frame = hive.queen_frame;
        let shapes = stack_shapes(&hive, &StackOpts::hive(0).at(time));
        let dot = queen_dot(&shapes);
        assert!(
            !selected_span(&shapes).contains(dot.x),
            "the marker must not run ahead to frame {}, which she has not reached",
            hive.queen_frame
        );
    }

    /// With no animation to read, the marker falls back to her logical frame.
    ///
    /// `queen_anim` is interior-view only and is never saved, so a freshly
    /// loaded game — or any hive the player has not opened — has nothing else
    /// to go on, and a stack with no queen on it at all would be worse than
    /// one drawn a frame ahead.
    #[test]
    fn an_unanimated_queen_falls_back_to_her_logical_frame() {
        let (mut hive, time) = hive_mid_hop();
        hive.queen_anim = crate::sim::hive::QueenAnim::default();
        assert!(!hive.queen_anim.ready);
        hive.selected_frame = hive.queen_frame;
        let shapes = stack_shapes(&hive, &StackOpts::hive(0).at(time));
        let dot = queen_dot(&shapes);
        assert!(
            selected_span(&shapes).contains(dot.x),
            "with no animation the marker belongs on frame {}",
            hive.queen_frame
        );
    }
}
