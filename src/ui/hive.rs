use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::Block;

use crate::app::App;
use crate::sim::interior::{
    BoxKind, CELL_UNITS, Cell, ENTRANCE_DEPTH, FRAME_COLS, FRAMES_PER_BOX, Frame as CombFrame,
    MAX_BOXES, Material, POLLEN_CELL_UNITS, frame_box,
};
use crate::sim::{DAYS_PER_SEASON, Hive, Season};
use crate::sim::{HallJob, Resource};

use super::theme::{
    BARE, BEE, DRONE, NECTAR, QUEEN, WAGGLE, bee_bread_color, cell_style, pollen, pollen_color,
    pollen_legend_hues,
};

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let sel = app.current_hive().selected_frame;
    let n = app.current_hive().frames.len();
    let boxes = app.current_hive().boxes();
    let excl = match app.current_hive().queen_excluder {
        Some(p) => format!("excluder \u{2500} above box {}", p + 1),
        None => "no excluder".to_string(),
    };
    let title = format!(
        " Hive \u{2500} frame {}/{} \u{2500} boxes {}/{} \u{2500} {}  [m] move  [b] box  [H] half-box  [B] remove  [e] excluder ",
        sel + 1,
        n,
        boxes,
        MAX_BOXES,
        excl,
    );
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width < 8 || inner.height < 6 {
        return;
    }

    // Landing board along the bottom; above it the hive splits into a narrow
    // stacked side-view (left) and a large detail view of the selected frame
    // (right) so the player can inspect its comb closely.
    let rows = Layout::vertical([Constraint::Min(6), Constraint::Length(6)]).split(inner);
    let main = rows[0];
    let landing = rows[1];

    // Frames are drawn thin (a couple of columns each) so the stack keeps its
    // proportions as boxes are added; the detail panel takes the rest.
    let stack_w = STACK_LABEL_W + FRAMES_PER_BOX as u16 * STACK_STRIP_W;
    let stack_w = stack_w.min(main.width.saturating_sub(20));

    // When the terminal is wide enough to keep the comb grid at full size, give
    // the cell-contents key its own column on the right so it never crowds the
    // frame rendering. Otherwise fall back to tucking it under the grid.
    let want_detail = FRAME_COLS as u16 * 2 + 2;
    let legend_w: u16 = 16;
    let buf = frame.buffer_mut();
    if main.width > stack_w + want_detail + legend_w {
        let cols = Layout::horizontal([
            Constraint::Length(stack_w),
            Constraint::Min(want_detail),
            Constraint::Length(legend_w),
        ])
        .split(main);
        draw_stack(buf, cols[0], app);
        draw_frame_detail(buf, cols[1], app, false);
        draw_legend_panel(buf, cols[2]);
    } else {
        let cols =
            Layout::horizontal([Constraint::Length(stack_w), Constraint::Min(20)]).split(main);
        draw_stack(buf, cols[0], app);
        draw_frame_detail(buf, cols[1], app, true);
    }
    draw_landing(buf, landing, app);
}

/// The split-a-hive overlay, laid out like the hive-inspection view: the parent
/// colony's stacked side-view on the left, a large detail of the frame under the
/// cursor in the middle, and the new nucleus box filling up on the right as
/// frames are chosen. A footer summarises the bees and frames leaving and the
/// buy-a-queen option. Reuses the same renderers as the interactive hive view,
/// so frames can be examined at full size while picking what to move across.
pub(super) fn draw_split(frame: &mut Frame, area: Rect, app: &App) {
    use crate::sim::QUEEN_COST;

    let hive = app.current_hive();
    let take = &app.split_take;
    let eligible = hive.splittable_frames();
    let bees = hive.bees.len();
    let moving = bees.div_ceil(2);

    // Preview stacks: `parent_prev` has the chosen frames emptied and `nuc`
    // holds their comb, so the two side-views show the frames moving across.
    // (Coordinates/time are irrelevant here — nothing but the comb is drawn.)
    let mut parent_prev = hive.clone();
    let nuc = parent_prev.split_into((0, 0), 0, take);

    let title = " Split hive \u{2500} \u{2190}\u{2191}\u{2193}\u{2192} move  m pick/drop  Q queen  Enter split  Esc cancel ";
    let block = Block::bordered()
        .title(title)
        .border_style(Style::default().fg(Color::Rgb(235, 190, 90)))
        .style(Style::default().bg(Color::Rgb(18, 18, 24)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 30 || inner.height < 10 {
        return;
    }

    let rows = Layout::vertical([
        Constraint::Length(1), // column headers
        Constraint::Min(6),    // parent | frame detail | nucleus
        Constraint::Length(3), // summary footer
    ])
    .split(inner);
    let head = rows[0];
    let main = rows[1];
    let foot = rows[2];

    let stack_w = STACK_LABEL_W + FRAMES_PER_BOX as u16 * STACK_STRIP_W;
    let cols = Layout::horizontal([
        Constraint::Length(stack_w),
        Constraint::Min(20),
        Constraint::Length(stack_w),
    ])
    .split(main);
    let parent_area = cols[0];
    let detail_area = cols[1];
    let nuc_area = cols[2];

    let buf = frame.buffer_mut();

    // Column headers, centred over each region.
    let hstyle = Style::default()
        .fg(Color::Rgb(215, 215, 225))
        .add_modifier(Modifier::BOLD);
    let centered = |buf: &mut Buffer, col: Rect, s: &str| {
        let len = s.chars().count() as u16;
        let x = col.x + col.width.saturating_sub(len) / 2;
        print(buf, x, head.y, s, hstyle);
    };
    centered(buf, parent_area, "Parent hive");
    centered(buf, detail_area, "Selected frame");
    centered(buf, nuc_area, "New nucleus");

    // Parent stack: the interactive look, chosen frames now bare. The cursor
    // frame is capped yellow only while the cursor is on this side; a frame
    // picked up to carry across gets the cyan "held" cap regardless of side.
    let held_parent = match app.split_held {
        Some(crate::app::SplitHeld::Parent(fi)) => Some(fi),
        _ => None,
    };
    let mut popts = StackOpts::full(app);
    popts.sel_frame = if app.split_on_nuc {
        usize::MAX
    } else {
        parent_prev.selected_frame
    };
    popts.held_frame = held_parent;
    draw_hive_stack(buf, parent_area, &parent_prev, &popts);

    // Big detail of the frame under the cursor (the real, not-yet-moved comb).
    draw_frame_detail(buf, detail_area, app, true);

    // The nucleus, filling up with the chosen frames. Its cursor caps only while
    // the cursor is on this side; a nucleus frame lifted for reordering/return
    // shows the cyan "held" cap.
    let held_nuc = match app.split_held {
        Some(crate::app::SplitHeld::Nuc(slot)) => Some(slot),
        _ => None,
    };
    let mut nopts = StackOpts::full(app);
    nopts.show_selection = true;
    nopts.show_queen = false;
    nopts.scroll_to_sel = false;
    nopts.sel_frame = if app.split_on_nuc {
        app.split_nuc_cursor
    } else {
        usize::MAX
    };
    nopts.held_frame = held_nuc;
    draw_hive_stack(buf, nuc_area, &nuc, &nopts);

    // --- footer summary ---
    let dim = Style::default().fg(Color::Rgb(160, 160, 170));
    let val = Style::default()
        .fg(Color::Rgb(240, 210, 120))
        .add_modifier(Modifier::BOLD);
    let fx = foot.x + 1;
    print(buf, fx, foot.y, "Bees leaving ", dim);
    print(
        buf,
        fx + 13,
        foot.y,
        &format!(
            "{} of {} (half)",
            crate::units::bees(moving as f32),
            crate::units::bees(bees as f32)
        ),
        val,
    );
    print(buf, fx, foot.y + 1, "Frames to nuc ", dim);
    print(
        buf,
        fx + 14,
        foot.y + 1,
        &format!("{}/{}", take.len(), FRAMES_PER_BOX),
        val,
    );

    if eligible.is_empty() {
        print(
            buf,
            fx,
            foot.y + 2,
            "No spare honey/pollen frames \u{2014} the nuc leaves bare.",
            Style::default().fg(Color::Rgb(210, 150, 90)),
        );
    }

    // Buy-queen toggle on the right of the footer.
    let queen_ok = app.wallet >= QUEEN_COST;
    let check = if app.split_buy_queen { "[x]" } else { "[ ]" };
    let qtext = format!(
        "{check} Buy laying queen (${QUEEN_COST}) \u{2014} {}",
        if app.split_buy_queen {
            "lays at once"
        } else {
            "else queenless ~half a season"
        }
    );
    let qstyle = if queen_ok {
        Style::default().fg(Color::Rgb(210, 210, 215))
    } else {
        Style::default().fg(Color::Rgb(200, 90, 80))
    };
    let qx = foot
        .x
        .saturating_add(foot.width)
        .saturating_sub(qtext.chars().count() as u16 + 1);
    print(buf, qx.max(fx), foot.y + 2, &qtext, qstyle);
}

/// Width (in cells) of one frame strip in the stacked side-view: a thin bar of
/// contents plus a wooden separator column.
const STACK_STRIP_W: u16 = 2;
/// Left margin reserved for box labels in the stacked side-view.
const STACK_LABEL_W: u16 = 4;

const WOOD: Color = Color::Rgb(120, 85, 50);
const WOOD_DK: Color = Color::Rgb(74, 52, 30);

/// Box-fill colour for a woodenware material, so the apiary yard shows at a
/// glance what a hive is made of: plain pine brown, a redder oiled cedar, or a
/// pale cream poly (HiveIQ-style) box.
fn mat_fill(m: Material) -> Color {
    match m {
        Material::Pine => WOOD,
        Material::Cedar => Color::Rgb(150, 74, 44),
        Material::Poly => Color::Rgb(214, 216, 208),
    }
}

/// A darker shade of a material, for stands, edges and roofs.
fn mat_dark(m: Material) -> Color {
    match m {
        Material::Pine => WOOD_DK,
        Material::Cedar => Color::Rgb(96, 46, 28),
        Material::Poly => Color::Rgb(176, 178, 170),
    }
}

/// The colour of a box's thin woodenware lines (side walls and dividers) in the
/// detailed in-hive view, so a box reads as the material it's built from. Pine
/// keeps the classic timber tone; cedar is redder and poly a pale cream.
fn mat_wall(m: Material) -> Color {
    match m {
        Material::Pine => WOOD,
        Material::Cedar => Color::Rgb(150, 74, 44),
        Material::Poly => Color::Rgb(206, 208, 200),
    }
}

/// The colour of the wooden separators between frames inside a box, tinted a
/// touch darker than the walls so the frames still read as hanging in a cage.
fn mat_seam(m: Material) -> Color {
    match m {
        Material::Pine => Color::Rgb(90, 65, 40),
        Material::Cedar => Color::Rgb(110, 54, 34),
        Material::Poly => Color::Rgb(150, 152, 145),
    }
}
/// The dark opening of a hive's entrance, and the seam between stacked boxes in
/// the compact apiary rendering.
const WOOD_SEAM: Color = Color::Rgb(50, 35, 20);
const ENTRANCE: Color = Color::Rgb(24, 17, 10);
/// Column width of a box in the compact (apiary yard) hive drawing. Odd so the
/// entrance has a centre column.
pub(super) const MINI_BOX_COLS: u16 = 7;

/// Most drones ever loafing on a single frame (at high-summer peak).
const DRONE_MAX: u32 = 5;

/// Most bees ever hanging in a beard beneath the entrance (at peak heat).
const BEARD_MAX: u32 = 26;
/// Air temperature (°C) at which bearding just begins / reaches full spill-out.
const BEARD_TEMP_LO: f32 = 28.0;
const BEARD_TEMP_HI: f32 = 36.0;
/// The resting beard cluster is drawn a touch duller than a bright forager so
/// it reads as a settled mass rather than active traffic.
const BEARD_BEE: Color = Color::Rgb(208, 178, 64);

/// Most young bees ever performing orientation loops in front of the door.
const ORIENT_MAX: u32 = 4;

/// Seasonal share of the drone population that is on the comb, 0..=1: they
/// build up through spring, peak in summer, are steadily thrown out across
/// autumn, and are gone through winter. Purely a cosmetic weighting.
fn drone_factor(season: Season, day_of_season: u64, days_per_season: u64) -> f32 {
    let p = (day_of_season as f32 + 0.5) / days_per_season as f32; // 0..1 through the season
    match season {
        Season::Spring => 0.25 + 0.65 * p,    // building up
        Season::Summer => 1.0,                // full drone congregation
        Season::Autumn => (1.0 - p).max(0.0), // the drone eviction
        Season::Winter => 0.0,                // no drones overwinter
    }
}

/// Write a cell only if its row falls inside the clip rectangle (protects the
/// surrounding block border when the hive is taller than the view).
fn vset(buf: &mut Buffer, area: Rect, x: u16, y: i32, ch: char, fg: Color, bg: Color) {
    if y < area.y as i32 || y >= (area.y + area.height) as i32 {
        return;
    }
    set(buf, x, y as u16, ch, fg, bg);
}

fn vprint(buf: &mut Buffer, area: Rect, x: u16, y: i32, s: &str, style: Style) {
    if y < area.y as i32 || y >= (area.y + area.height) as i32 {
        return;
    }
    print(buf, x, y as u16, s, style);
}

#[allow(clippy::too_many_arguments)]
fn hfill(buf: &mut Buffer, area: Rect, x0: u16, x1: u16, y: i32, ch: char, fg: Color, bg: Color) {
    for x in x0..x1 {
        vset(buf, area, x, y, ch, fg, bg);
    }
}

fn set(buf: &mut Buffer, x: u16, y: u16, ch: char, fg: Color, bg: Color) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_char(ch);
        cell.set_fg(fg);
        cell.set_bg(bg);
    }
}

/// Stamp a bee/queen glyph over the comb cell at column `cx`, row `cy`. When
/// comb cells are two terminal columns wide, the cell's second column is blanked
/// (keeping its background) so the cell's own glyph — e.g. a capped-honey wax
/// cap `▀` — can't peek out beside the body and look like it's on top of it.
fn place_overlay(
    buf: &mut Buffer,
    origin: (u16, u16),
    cx: usize,
    cy: usize,
    cell_w: u16,
    ch: char,
    fg: Color,
) {
    let sx = origin.0 + cx as u16 * cell_w;
    let sy = origin.1 + cy as u16;
    if let Some(cell) = buf.cell_mut((sx, sy)) {
        cell.set_char(ch);
        cell.set_fg(fg);
    }
    if cell_w != 2 {
        return;
    }
    if let Some(cell) = buf.cell_mut((sx + 1, sy)) {
        cell.set_char(' ');
    }
}

/// Draw a simple wooden frame border (used around the comb grid).
fn draw_box(buf: &mut Buffer, x: u16, y: u16, w: u16, h: u16, color: Color) {
    if w < 2 || h < 2 {
        return;
    }
    let style = Style::default().fg(color);
    let x1 = x + w - 1;
    let y1 = y + h - 1;
    for cx in x..=x1 {
        if let Some(c) = buf.cell_mut((cx, y)) {
            c.set_char('\u{2500}');
            c.set_style(style);
        }
        if let Some(c) = buf.cell_mut((cx, y1)) {
            c.set_char('\u{2500}');
            c.set_style(style);
        }
    }
    for cy in y..=y1 {
        if let Some(c) = buf.cell_mut((x, cy)) {
            c.set_char('\u{2502}');
            c.set_style(style);
        }
        if let Some(c) = buf.cell_mut((x1, cy)) {
            c.set_char('\u{2502}');
            c.set_style(style);
        }
    }
    for (cx, cy, ch) in [
        (x, y, '\u{250c}'),
        (x1, y, '\u{2510}'),
        (x, y1, '\u{2514}'),
        (x1, y1, '\u{2518}'),
    ] {
        if let Some(c) = buf.cell_mut((cx, cy)) {
            c.set_char(ch);
            c.set_style(style);
        }
    }
}

fn print(buf: &mut Buffer, x: u16, y: u16, s: &str, style: Style) {
    for (cx, ch) in (x..).zip(s.chars()) {
        if let Some(cell) = buf.cell_mut((cx, y)) {
            cell.set_char(ch);
            cell.set_style(style);
        }
    }
}

/// The hive drawn as a vertical Langstroth stack: a lid on top, boxes in the
/// middle (the highest box index at the top of the screen, the brood box at the
/// bottom) and a stand/base underneath. Every box is a fixed height so the hive
/// looks the same however many boxes it has; if the whole stack is taller than
/// the view it scrolls to keep the selected frame visible while the base stays
/// pinned to the bottom. Each box is a row of thin colour-coded frame strips; a
/// queen-excluder grate is drawn between boxes when present.
/// Options controlling how [`draw_hive_stack`] renders a hive: the vertical
/// scale of each part and which interactive decorations (box labels, frame
/// selection, queen marker) to overlay. The interactive hive view uses the
/// full size with every decoration; the apiary yard reuses the very same
/// drawing shrunk down — a deep box just two rows tall, a shallow box one — so
/// the half-height supers still read as half height, with the decorations off.
pub(super) struct StackOpts {
    pub base_h: i32,
    pub lid_h: i32,
    pub div_h: i32,
    pub deep_h: i32,
    pub shallow_h: i32,
    pub strip_w: u16,
    pub label_w: u16,
    /// When set, boxes are drawn as plain solid wooden blocks (the apiary yard
    /// view): no interior comb, both edges, a merged dark seam between boxes and
    /// a rendered entrance on the bottom box. When unset, boxes show their comb
    /// frames (the interactive hive view).
    pub solid: bool,
    pub show_labels: bool,
    pub show_selection: bool,
    pub show_queen: bool,
    /// Which frame the queen marker goes on when `show_queen` is set: the
    /// frame she is actually drawn on, not her logical `queen_frame`. She is
    /// moved to a new frame logically the moment a hop is *planned*, while the
    /// animation still has to walk her off the frame she is on, so a marker
    /// read from the logical frame sits on one frame while the comb view draws
    /// her on another.
    pub queen_frame: usize,
    pub scroll_to_sel: bool,
    pub sel_frame: usize,
    pub held_frame: Option<usize>,
}

/// Which frame the queen marker belongs on: the one she is being drawn on at
/// `tick`, falling back to her logical frame.
///
/// The fallback is needed, not decorative: `queen_anim` is interior-view only
/// and is never saved, so a freshly loaded game — or a hive nobody has opened
/// — has no animation at all and the logical frame is the only answer.
fn queen_marker_frame(hive: &Hive, tick: u64) -> usize {
    hive.queen_anim
        .at(tick as f64)
        .map_or(hive.queen_frame, |(f, _)| f)
}

impl StackOpts {
    /// Full-size settings for the interactive hive view.
    fn full(app: &App) -> Self {
        StackOpts {
            base_h: 2,
            lid_h: 2,
            div_h: 1,
            deep_h: BoxKind::Deep.render_h() as i32,
            shallow_h: BoxKind::Shallow.render_h() as i32,
            strip_w: STACK_STRIP_W,
            label_w: STACK_LABEL_W,
            solid: false,
            show_labels: true,
            show_selection: true,
            show_queen: true,
            queen_frame: queen_marker_frame(app.current_hive(), app.clock.tick),
            scroll_to_sel: true,
            sel_frame: app.current_hive().selected_frame,
            held_frame: app.frame_swap,
        }
    }

    /// Compact settings for a hive drawn in the apiary yard: a little solid
    /// wooden box stack, deep boxes two rows tall and shallow supers one.
    pub(super) fn mini() -> Self {
        StackOpts {
            base_h: 1,
            lid_h: 1,
            div_h: 1,
            deep_h: 2,
            shallow_h: 1,
            strip_w: 1,
            label_w: 0,
            solid: true,
            show_labels: false,
            show_selection: false,
            show_queen: false,
            queen_frame: 0,
            scroll_to_sel: false,
            sel_frame: 0,
            held_frame: None,
        }
    }

    fn box_h(&self, kind: BoxKind) -> i32 {
        match kind {
            BoxKind::Deep => self.deep_h,
            BoxKind::Shallow => self.shallow_h,
        }
    }

    /// Total on-screen height (terminal rows) `hive` occupies at this scale.
    pub(super) fn stack_height(&self, hive: &Hive) -> u16 {
        let boxes = hive.boxes();
        let sum_h: i32 = (0..boxes).map(|bi| self.box_h(hive.box_kind(bi))).sum();
        (self.base_h + sum_h + (boxes as i32 - 1).max(0) * self.div_h + self.lid_h).max(0) as u16
    }

    /// Total drawn width (terminal cols) at this scale, including lid overhang.
    pub(super) fn stack_width(&self) -> u16 {
        if self.solid {
            MINI_BOX_COLS + 2
        } else {
            self.label_w + FRAMES_PER_BOX as u16 * self.strip_w.max(1) + 2
        }
    }
}

fn draw_stack(buf: &mut Buffer, area: Rect, app: &App) {
    draw_hive_stack(buf, area, app.current_hive(), &StackOpts::full(app));
}

/// The hive drawn as a vertical Langstroth stack — a lid on top, boxes in the
/// middle (the highest box index at the top of the screen, the brood box at the
/// bottom) and a stand underneath — pinned to the bottom of `area`. Each box's
/// height follows its depth so a shallow super is visibly half a full box; if
/// the whole stack is taller than the view it can scroll to keep the selected
/// frame visible while the base stays pinned. Shared by the interactive hive
/// view and the apiary yard (see [`StackOpts`]).
pub(super) fn draw_hive_stack(buf: &mut Buffer, area: Rect, hive: &Hive, o: &StackOpts) {
    let boxes = hive.boxes();
    if boxes == 0 || hive.frames.is_empty() {
        return;
    }

    // Horizontal layout differs by mode. In the solid (apiary) mode a box is a
    // plain wooden block `MINI_BOX_COLS` wide with no label column; in the
    // detailed mode there's a left label margin, a left wall and per-frame
    // strips whose separators form the right edge.
    let (wall_l, wall_r, bars_x, strip_w) = if o.solid {
        let w = MINI_BOX_COLS.min(area.width.max(1));
        let bl = area.x + area.width.saturating_sub(w) / 2;
        (bl, bl + w.saturating_sub(1), bl, 1u16)
    } else {
        let label_w = o.label_w;
        if area.width <= label_w + FRAMES_PER_BOX as u16 {
            return;
        }
        let bars_x = area.x + label_w;
        let bars_w = area.width - label_w;
        let strip_w = (bars_w / FRAMES_PER_BOX as u16).clamp(1, o.strip_w.max(1));
        let box_w = FRAMES_PER_BOX as u16 * strip_w;
        (bars_x.saturating_sub(1), bars_x + box_w, bars_x, strip_w)
    };

    let base_h = o.base_h;
    let lid_h = o.lid_h;
    let div_h = o.div_h;

    // Each box keeps a fixed on-screen height for its depth (a full box is
    // taller than a shallow half-box) so the hive looks like a real Langstroth
    // stack. Measure a virtual layout upward from the bottom of the area.
    let heights: Vec<i32> = (0..boxes).map(|bi| o.box_h(hive.box_kind(bi))).collect();
    let mut box_vb = vec![0i32; boxes];
    let mut v = base_h;
    for bi in 0..boxes {
        box_vb[bi] = v;
        v += heights[bi] + div_h;
    }
    let sum_h: i32 = heights.iter().sum();
    let total_h = base_h + sum_h + (boxes as i32 - 1) * div_h + lid_h;
    let view_h = area.height as i32;
    let sb = area.y as i32 + view_h; // exclusive bottom screen row

    // Keep the base pinned to the bottom until the selected box climbs high
    // enough that it must scroll up to stay visible (interactive view only).
    let off = if !o.scroll_to_sel || total_h <= view_h {
        0
    } else {
        let sel_box = (o.sel_frame / FRAMES_PER_BOX).min(boxes - 1);
        let sel_top_v = box_vb[sel_box] + heights[sel_box];
        let max_off = (total_h - view_h).max(0);
        (sel_top_v - view_h).clamp(0, max_off)
    };
    // Top screen row of a virtual segment whose bottom row is `vb`, height `h`.
    let top_row = |vb: i32, h: i32| sb - (vb + h) + off;

    // Base / stand at the very bottom, in the floor's woodenware colour.
    let base_top = top_row(0, base_h);
    let (base_fill, base_edge) = (mat_fill(hive.floor), mat_dark(hive.floor));
    hfill(
        buf,
        area,
        wall_l,
        wall_r + 1,
        base_top,
        ' ',
        base_edge,
        base_fill,
    );
    if base_h >= 2 {
        vset(
            buf,
            area,
            wall_l + 1,
            base_top + 1,
            '\u{2588}',
            mat_dark(hive.floor),
            Color::Reset,
        );
        vset(
            buf,
            area,
            wall_r.saturating_sub(1),
            base_top + 1,
            '\u{2588}',
            mat_dark(hive.floor),
            Color::Reset,
        );
    }

    for box_i in 0..boxes {
        let bh = heights[box_i];
        let band_top = top_row(box_vb[box_i], bh);

        if o.solid {
            // A plain block of the box's own woodenware colour, edges included.
            let fill = mat_fill(hive.box_material(box_i));
            for r in 0..bh {
                hfill(
                    buf,
                    area,
                    wall_l,
                    wall_r + 1,
                    band_top + r,
                    ' ',
                    Color::Reset,
                    fill,
                );
            }
            // Entrance: a small dark slot centred along the very bottom lip of
            // the brood box, at ground level. An odd width keeps it centred on
            // the box's middle column, and a lower-half block makes it read as a
            // short doorway rather than a big hole.
            if box_i == 0 {
                let box_w = wall_r - wall_l + 1;
                let ew = (box_w / 3).clamp(1, 3) | 1; // odd, so it centres
                let ex0 = wall_l + (box_w - ew) / 2;
                let ey = band_top + bh; // the stand row directly under the box
                hfill(buf, area, ex0, ex0 + ew, ey, '\u{2584}', ENTRANCE, fill);
            }
        } else {
            // Side wall of the box, in its own woodenware colour (the right edge
            // is the last frame's separator).
            let wall = mat_wall(hive.box_material(box_i));
            for r in 0..bh {
                vset(
                    buf,
                    area,
                    wall_l,
                    band_top + r,
                    '\u{2502}',
                    wall,
                    Color::Reset,
                );
            }

            // Box label to the left.
            if o.show_labels {
                let kind = hive.box_kind(box_i);
                let role = if box_i == 0 {
                    "Brd"
                } else if kind == BoxKind::Shallow {
                    "Hlf"
                } else {
                    "Sup"
                };
                let lstyle = Style::default().fg(Color::Rgb(185, 155, 115));
                vprint(buf, area, area.x, band_top + bh / 2, role, lstyle);
                vprint(
                    buf,
                    area,
                    area.x,
                    band_top + bh / 2 + 1,
                    &format!("{}", box_i + 1),
                    lstyle,
                );
            }

            // Frame strips.
            let base = box_i * FRAMES_PER_BOX;
            for fpos in 0..FRAMES_PER_BOX {
                let fi = base + fpos;
                if fi >= hive.frames.len() {
                    break;
                }
                let sx = bars_x + fpos as u16 * strip_w;
                draw_frame_strip(
                    buf, area, sx, band_top, strip_w, bh as u16, fi, fpos, hive, o,
                );
            }
        }

        // Divider between this box and the one above it.
        if box_i + 1 < boxes {
            let div_y = band_top - div_h;
            let is_excluder = hive.queen_excluder == Some(box_i);
            if o.solid {
                // A dark seam on a wooden background, so the boxes read as
                // stacked timber rather than being split apart by a gap.
                let (ch, fg) = if is_excluder {
                    ('\u{2550}', Color::Rgb(150, 158, 170))
                } else {
                    ('\u{2500}', WOOD_SEAM)
                };
                hfill(
                    buf,
                    area,
                    wall_l,
                    wall_r + 1,
                    div_y,
                    ch,
                    fg,
                    mat_fill(hive.box_material(box_i)),
                );
            } else {
                let (ch, fg) = if is_excluder {
                    ('\u{2550}', Color::Rgb(160, 170, 185)) // steel grate
                } else {
                    ('\u{2500}', mat_wall(hive.box_material(box_i))) // wooden rim
                };
                hfill(buf, area, wall_l, wall_r + 1, div_y, ch, fg, Color::Reset);
            }
        }
    }

    // Lid / roof on top of the highest box, in the lid's woodenware colour.
    let lid_vb = box_vb[boxes - 1] + heights[boxes - 1];
    let lid_top = top_row(lid_vb, lid_h);
    let (roof_c, lid_fill) = (mat_dark(hive.lid), mat_fill(hive.lid));
    hfill(
        buf,
        area,
        wall_l.saturating_sub(1),
        wall_r + 2,
        lid_top,
        ' ',
        Color::Reset,
        roof_c,
    );
    if lid_h >= 2 {
        hfill(
            buf,
            area,
            wall_l,
            wall_r + 1,
            lid_top + 1,
            ' ',
            Color::Reset,
            lid_fill,
        );
    }
}

/// One hanging frame drawn as a thin vertical composition bar, clipped to the
/// stack area. `band_top` is the (possibly off-screen) top screen row of the
/// box the frame belongs to.
#[allow(clippy::too_many_arguments)]
fn draw_frame_strip(
    buf: &mut Buffer,
    area: Rect,
    sx: u16,
    band_top: i32,
    strip_w: u16,
    box_h: u16,
    fi: usize,
    fpos: usize,
    hive: &Hive,
    o: &StackOpts,
) {
    let f = &hive.frames[fi];

    // Leave the rightmost column as a wooden frame separator when possible.
    let bar_w = if strip_w > 1 { strip_w - 1 } else { 1 };

    let seg = |count: usize| -> i32 {
        ((count as f32 / f.capacity() as f32) * box_h as f32).round() as i32
    };
    // Counted and ordered by the shared palette, so the terminal's strips and
    // the graphical view's are the same picture of the same frame: sealed
    // honey at the top, then the open stores, then the brood nest, then bare
    // drawn comb at the bottom. This used to stack upward from honey, which
    // drew every frame upside down, and it used to ignore both capped honey
    // and bee bread.
    let segments = crate::comb_palette::strip_bands(f)
        .map(|(n, k)| (seg(n), Color::Rgb(k.swatch().0, k.swatch().1, k.swatch().2)));

    let bottom = band_top + box_h as i32; // exclusive
    let mut row = band_top;
    for (h, color) in segments {
        for _ in 0..h {
            if row >= bottom {
                break;
            }
            for dx in 0..bar_w {
                vset(buf, area, sx + dx, row, ' ', Color::Reset, color);
            }
            row += 1;
        }
    }
    // Whatever is left at the bottom of the strip is undrawn foundation.
    while row < bottom {
        for dx in 0..bar_w {
            vset(buf, area, sx + dx, row, ' ', Color::Reset, BARE);
        }
        row += 1;
    }

    // Wooden separator column on the right edge of the strip, in the box's own
    // woodenware colour so the whole cage reads as the material it's built from.
    if strip_w > 1 {
        let seam = mat_seam(hive.box_material(fi / FRAMES_PER_BOX));
        for ry in band_top..bottom {
            vset(buf, area, sx + bar_w, ry, '\u{2502}', seam, Color::Reset);
        }
    }

    // Queen marker on her current frame.
    if o.show_queen && o.queen_frame == fi {
        let qx = sx + bar_w / 2;
        let qy = band_top + box_h as i32 / 2;
        vset(buf, area, qx, qy, '\u{265B}', QUEEN, Color::Reset);
    }

    // Selection highlight: bright cap + position label. A frame that has been
    // picked up for relocation gets a distinct cyan cap so the player can see
    // what they're carrying.
    let selected = o.show_selection && fi == o.sel_frame;
    let held = o.show_selection && o.held_frame == Some(fi);
    if held {
        for dx in 0..bar_w {
            vset(
                buf,
                area,
                sx + dx,
                band_top,
                '\u{2580}',
                Color::Rgb(120, 220, 235),
                Color::Reset,
            );
        }
    } else if selected {
        for dx in 0..bar_w {
            vset(
                buf,
                area,
                sx + dx,
                band_top,
                '\u{2580}',
                Color::Rgb(240, 220, 130),
                Color::Reset,
            );
        }
    }
    if o.show_labels {
        let lstyle = if held {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Rgb(120, 220, 235))
                .add_modifier(Modifier::BOLD)
        } else if selected {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Rgb(240, 220, 130))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Rgb(160, 160, 170))
        };
        vprint(buf, area, sx, bottom - 1, &format!("{}", fpos + 1), lstyle);
    }
}

/// The selected frame's comb grid, with hall bees and the queen overlaid. When
/// `inline_legend` is set the cell-contents key is drawn under the grid;
/// otherwise it lives in its own column (see `draw_legend_panel`).
pub(super) fn draw_frame_detail(buf: &mut Buffer, area: Rect, app: &App, inline_legend: bool) {
    let sel = app.current_hive().selected_frame;
    let f: &CombFrame = &app.current_hive().frames[sel];
    let frame_rows = f.rows;

    let cell_w: u16 = if area.width >= (FRAME_COLS as u16) * 2 + 2 {
        2
    } else {
        1
    };
    let grid_w = FRAME_COLS as u16 * cell_w;
    let grid_h = frame_rows as u16;
    if area.width < grid_w || area.height < grid_h {
        return;
    }
    let gx0 = area.x + (area.width - grid_w) / 2;
    let gy0 = area.y + (area.height - grid_h) / 2;

    draw_box(
        buf,
        gx0.saturating_sub(1),
        gy0.saturating_sub(1),
        grid_w + 2,
        grid_h + 2,
        Color::Rgb(120, 90, 50),
    );

    // A cell being built/filled keeps its old look until the worker on it has
    // finished loitering (see WorkSpot) — read once for the frame rather than
    // searched for per cell.
    let held = app.current_hive().shown_frame(sel, app.clock.tick);
    for y in 0..frame_rows {
        for x in 0..FRAME_COLS {
            let shown = held.get(x, y);
            let (ch, fg, bg) = cell_style(shown);
            // Stored pollen ("bee bread") is drawn in the colour of the flower
            // it was packed from, so a pollen frame reads as the most colourful
            // comb in the hive and as a record of what the colony has been
            // working. Raw pollen keeps the flower's own hue; cured bee bread
            // is the same hue darkened by the ferment and its honey glaze.
            let bg = if shown.is_pollen_store() {
                let from = app.current_hive().frames[sel]
                    .pollen_at(crate::sim::interior::Frame::idx(x, y));
                let hue = if shown.is_bee_bread() {
                    bee_bread_color(from, sel, x, y)
                } else {
                    pollen_color(from, sel, x, y)
                };
                crate::ui::theme::fill_shade(crate::ui::theme::COMB, hue, shown.fill_frac())
            } else {
                bg
            };
            for w in 0..cell_w {
                set(buf, gx0 + x as u16 * cell_w + w, gy0 + y as u16, ch, fg, bg);
            }
        }
    }

    // Drones: the fat, dark males loaf on the comb through the warm months,
    // most numerous in high summer and steadily evicted as autumn closes in
    // (none survive into winter). Purely cosmetic — each sits on a drawn cell
    // for a spell, then lumbers a few cells to the next (see
    // `Hive::drone_pos`, shared with the GUI).
    let tick = app.clock.tick;
    let df = drone_factor(
        app.clock.season(),
        app.clock.day_of_season(),
        DAYS_PER_SEASON,
    );
    let n_drones = (DRONE_MAX as f32 * df).round() as usize;
    for i in 0..n_drones {
        if let Some((dx, dy)) = app.current_hive().drone_pos(sel, i, tick as f64) {
            let (cx, cy) = (dx.round() as usize, dy.round() as usize);
            place_overlay(buf, (gx0, gy0), cx, cy, cell_w, '\u{25cf}', DRONE); // ●
        }
    }

    // Bees currently crawling over this frame (residents milling about plus any
    // forager climbing in from the entrance to stash a load on it).
    for b in &app.current_hive().hall_bees {
        if b.frame != sel {
            continue;
        }
        let (mut bx, mut by) = b.pos(tick as f64);
        // A waggle dancer runs her figure-eight over the dance floor instead of
        // holding still, so recruitment is visible in the hive. The angle and
        // length of the run are read off the patch she is advertising.
        if let Some(d) = app.current_hive().dance(b, &app.clock) {
            let (dx, dy) = d.offset(tick.saturating_sub(b.depart) as f32);
            bx += dx;
            // `offset` is isotropic in comb columns, and a column is two
            // characters wide against a row's one.
            by += dy * cell_w as f32 * 0.5;
        }
        if bx < 0.0 || by < 0.0 || bx >= FRAME_COLS as f32 || by >= frame_rows as f32 {
            continue;
        }
        let sx = gx0 + (bx * cell_w as f32) as u16;
        let sy = gy0 + by as u16;
        // Read off the load she is carrying, not off her errand, so the
        // couriers who actually fill a cell are coloured like foragers too.
        let fg = match (b.job, b.load) {
            (HallJob::Dancing { .. }, _) => WAGGLE,
            (_, Some(Resource::Pollen)) => pollen(),
            (_, Some(_)) => NECTAR,
            _ => BEE,
        };
        if let Some(cell) = buf.cell_mut((sx, sy)) {
            cell.set_char('\u{2022}');
            cell.set_fg(fg);
        }
    }

    // The queen, at her animated position so she walks cell to cell (and
    // leaves round the frame's edge) rather than jumping. Before the interior
    // animation has placed her, fall back to her logical cell.
    let hive = app.current_hive();
    let queen = if hive.queen_anim.ready {
        hive.queen_anim
            .at(tick as f64)
            .filter(|&(qf, (qx, qy))| {
                qf == sel
                    && (-0.5..FRAME_COLS as f32 - 0.5).contains(&qx)
                    && (-0.5..frame_rows as f32 - 0.5).contains(&qy)
            })
            .map(|(_, (qx, qy))| (qx.round() as usize, qy.round() as usize))
    } else {
        (hive.queen_frame == sel).then_some(hive.queen_cell)
    };
    if let Some((qx, qy)) = queen {
        place_overlay(buf, (gx0, gy0), qx, qy, cell_w, '\u{265b}', QUEEN);
    }

    // Nest-temperature banner: warn the player when the internal temperature
    // has drifted out of the brood's safe band, drawn in the spare row above
    // the comb box so it never overwrites the grid.
    let box_top = gy0.saturating_sub(1);
    if box_top > area.y {
        let (msg, style) = if app.current_hive().nest_overheating() {
            (
                format!(
                    "\u{25b2} Nest overheating {:.0}\u{b0}C \u{2014} fetch water",
                    app.current_hive().hive_temp
                ),
                Style::default()
                    .fg(Color::Rgb(255, 120, 90))
                    .add_modifier(Modifier::BOLD),
            )
        } else if app.current_hive().nest_chilled() {
            (
                format!(
                    "\u{25bc} Brood core chilled {:.0}\u{b0}C \u{2014} cluster losing hold",
                    app.current_hive().brood_temp
                ),
                Style::default()
                    .fg(Color::Rgb(120, 180, 255))
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            (String::new(), Style::default())
        };
        if !msg.is_empty() {
            let w = msg.chars().count() as u16;
            let bx = area.x + area.width.saturating_sub(w) / 2;
            print(buf, bx, area.y, &msg, style);
        }
    }

    // Key to the comb colours, in the spare space below the frame grid — only
    // when there isn't a dedicated legend column to the right.
    if inline_legend {
        let legend_y = gy0 + grid_h + 2;
        if legend_y + 1 < area.y + area.height {
            draw_legend(buf, area, legend_y);
        }
    }
}

/// The cell-contents key in its own right-hand column, with a heading, kept
/// clear of the comb rendering.
fn draw_legend_panel(buf: &mut Buffer, area: Rect) {
    if area.width < 6 || area.height < 3 {
        return;
    }
    let heading = Style::default()
        .fg(Color::Rgb(210, 210, 220))
        .add_modifier(Modifier::BOLD);
    let y0 = area.y + 1;
    print(buf, area.x, y0, "Cell key", heading);
    draw_legend(buf, area, y0 + 2);
}

/// A compact key mapping each comb glyph/colour to its meaning, laid out top to
/// bottom in a single column (wrapping into further columns only if there isn't
/// the vertical room below the frame grid).
fn draw_legend(buf: &mut Buffer, area: Rect, start_y: u16) {
    let items = [
        Cell::Bare,
        Cell::Comb,
        Cell::Honey(CELL_UNITS),
        Cell::CappedHoney(CELL_UNITS),
        Cell::Nectar(CELL_UNITS),
        Cell::Pollen(POLLEN_CELL_UNITS),
        Cell::BeeBread(POLLEN_CELL_UNITS),
        Cell::Egg { age: 0 },
        Cell::Larva { age: 0 },
        Cell::Capped { age: 0 },
        Cell::Syrup(CELL_UNITS),
    ];
    let label_style = Style::default().fg(Color::Rgb(180, 180, 190));
    let max_x = area.x + area.width;
    let max_y = area.y + area.height;
    let rows_avail = max_y.saturating_sub(start_y).max(1);
    // Column width: the widest label plus swatch (2) + gap (1) + trailing pad.
    let max_label = items.iter().map(|it| it.label().len()).max().unwrap_or(0) as u16;
    let col_w = 3 + max_label + 2;
    for (i, item) in items.iter().enumerate() {
        let col = i as u16 / rows_avail;
        let row = i as u16 % rows_avail;
        let x = area.x + col * col_w;
        let y = start_y + row;
        if x + 3 >= max_x || y >= max_y {
            continue;
        }
        // Pollen is stored in a patchwork of hues, so its key entry is a little
        // multi-coloured swatch instead of a single block — matching how a
        // pollen frame actually renders. Falls back to the plain swatch if the
        // wider sample would overrun the column.
        if item.is_pollen_store() {
            // Bee bread is the same patchwork seen through its cure, so its
            // key entry is the cured form of the same hues.
            let hues = pollen_legend_hues(item.is_bee_bread());
            let n = hues.len() as u16;
            if x + n + 2 + item.label().len() as u16 <= max_x {
                for (k, c) in hues.iter().enumerate() {
                    set(buf, x + k as u16, y, ' ', Color::Reset, *c);
                }
                print(buf, x + n + 1, y, item.label(), label_style);
                continue;
            }
        }
        let (ch, fg, bg) = cell_style(*item);
        set(buf, x, y, ch, fg, bg);
        set(buf, x + 1, y, ' ', fg, bg);
        print(buf, x + 3, y, item.label(), label_style);
    }
}

/// The landing board / entrance strip with any bees passing through it. The
/// approach zone below the plank is several rows tall so arriving and departing
/// bees are visible flying the whole way in and out of the entrance.
fn draw_landing(buf: &mut Buffer, area: Rect, app: &App) {
    if area.height == 0 {
        return;
    }
    let plank_y = area.y;
    let board_fg = Color::Rgb(120, 90, 50);
    let board_bg = Color::Rgb(40, 30, 18);

    // Wooden plank across the top.
    for dx in 0..area.width {
        set(buf, area.x + dx, plank_y, '\u{2594}', board_fg, board_bg);
    }
    // Entrance gap in the middle of the plank.
    let ex = area.x + area.width / 2;
    let board = Style::default().fg(board_fg).bg(board_bg);
    print(buf, ex.saturating_sub(2), plank_y, "     ", board);

    // Rows available for the approach (between plank and the caption).
    let label_y = area.y + area.height - 1;
    let top_row = plank_y + 1;
    let bottom_row = label_y.saturating_sub(1).max(top_row);
    let row_span = bottom_row.saturating_sub(top_row);

    // Bees passing through the approach below this frame. A frame-space y beyond
    // the comb maps onto the depth of the approach zone; only foragers coming or
    // going travel here (residents stay up on the comb). The comb depth depends
    // on the selected frame (a shallow box's frames are shorter).
    let sel = app.current_hive().selected_frame;
    let frame_rows = app.current_hive().frames[sel].rows as f32;
    let tick = app.clock.tick;

    // Bearding: on hot afternoons workers spill out of the crowded entrance and
    // hang in a loose cluster beneath the landing board, fanning to cool the
    // hive. Only the base box has a real front door, so only it beards, and it
    // thickens with the day's heat. Purely cosmetic.
    if frame_box(sel) == 0 {
        let temp = app.weather().temperature(&app.clock);
        let day = app.clock.sun_elevation().max(0.0); // 0 at night .. 1 at noon
        let mut heat = ((temp - BEARD_TEMP_LO) / (BEARD_TEMP_HI - BEARD_TEMP_LO)).clamp(0.0, 1.0);
        if app.current_hive().nest_overheating() {
            heat = heat.max(0.6); // an overheating nest always sends some out
        }
        let n = (BEARD_MAX as f32 * heat * day).round() as u32;
        let cluster_rows = row_span.clamp(1, 4);
        for i in 0..n {
            let h = (i as u64).wrapping_mul(0x9E37_79B1).wrapping_add(0xABCD);
            let r = (h % cluster_rows as u64) as u16; // which hanging row
            let ry = (top_row + r).min(bottom_row);
            let spread = 2 + r as i64; // the beard fans wider toward the bottom
            let base_col = ((h >> 8) % (2 * spread as u64 + 1)) as i64 - spread;
            let shimmer = ((tick as f32 * 0.02 + i as f32 * 1.3).sin() * 0.6).round() as i64;
            let sx = ex as i64 + base_col + shimmer;
            if sx < area.x as i64 || sx >= (area.x + area.width) as i64 {
                continue;
            }
            if let Some(cell) = buf.cell_mut((sx as u16, ry)) {
                cell.set_char('\u{2022}');
                cell.set_fg(BEARD_BEE);
            }
        }
    }

    for b in &app.current_hive().hall_bees {
        if b.frame != sel || matches!(b.job, HallJob::Resident | HallJob::Working { .. }) {
            continue;
        }
        let (bx, by) = b.pos(tick as f64);
        if by < frame_rows {
            continue;
        }
        let depth = ((by - frame_rows) / ENTRANCE_DEPTH).clamp(0.0, 1.0);
        let ry = (top_row + (depth * row_span as f32).round() as u16).min(bottom_row);
        let frac = (bx / FRAME_COLS as f32).clamp(0.0, 1.0);
        let sx = area.x + (frac * area.width.saturating_sub(1) as f32) as u16;
        let fg = match b.load {
            Some(Resource::Pollen) => pollen(),
            Some(_) => NECTAR,
            None => BEE,
        };
        if let Some(cell) = buf.cell_mut((sx, ry)) {
            cell.set_char('\u{2022}');
            cell.set_fg(fg);
        }
    }

    // Orientation flights: on warm days newly-emerged bees take their first
    // trips out, hovering in slow figure-eight loops facing the entrance to
    // memorise its location before they ever forage. A few loop in front of the
    // base-box door during daylight in the brood-rearing seasons. Cosmetic.
    if frame_box(sel) == 0 && row_span >= 2 {
        let day = app.clock.sun_elevation(); // >0 in daylight, peaks at noon
        let season_w = match app.clock.season() {
            Season::Spring | Season::Summer => 1.0,
            Season::Autumn => 0.4,
            Season::Winter => 0.0,
        };
        let activity = (day.max(0.0)) * season_w;
        let n = (ORIENT_MAX as f32 * activity).round() as u32;
        if n > 0 {
            let cxf = ex as f32;
            let cy_mid = (top_row + bottom_row) as f32 * 0.5;
            let ax = (area.width as f32 * 0.16).clamp(2.0, 6.0);
            let ay = (row_span as f32 * 0.45).max(1.0);
            let tau = std::f32::consts::TAU;
            for i in 0..n {
                // Each bee runs the same slow figure-eight, phase-shifted so
                // they weave around one another rather than overlapping.
                let t = tick as f32 * 0.05 + i as f32 * (tau / n as f32);
                let x = cxf + ax * t.sin();
                let y = cy_mid + ay * (t.sin() * t.cos()); // horizontal figure-8
                if x < area.x as f32 || x >= (area.x + area.width) as f32 {
                    continue;
                }
                let ry = (y.round() as i64).clamp(top_row as i64, bottom_row as i64) as u16;
                if let Some(cell) = buf.cell_mut((x as u16, ry)) {
                    cell.set_char('\u{2022}');
                    cell.set_fg(BEE);
                }
            }
        }
    }

    if area.height >= 2 {
        // The real entrance is at the bottom of the hive: for an upper box this
        // strip is the passage down to the box below rather than the front door.
        let caption = if frame_box(sel) == 0 {
            "landing board \u{2014} bees come & go"
        } else {
            "passage below \u{2014} entrance is at the base"
        };
        print(
            buf,
            area.x + 1,
            label_y,
            caption,
            Style::default().fg(Color::Rgb(120, 120, 130)),
        );
    }
}

#[cfg(test)]
mod strip_tests {
    use super::*;
    use crate::comb_palette::CellClass;
    use crate::sim::MapKind;
    use crate::sim::interior::CELL_UNITS;

    fn rgb(k: CellClass) -> Color {
        let (r, g, b) = k.swatch();
        Color::Rgb(r, g, b)
    }

    /// A frame hangs in a box the same way up in the terminal as it does in
    /// the graphical view and in the real world: sealed honey arched over the
    /// top, bare foundation at the bottom. This strip used to stack upward
    /// from honey, which drew every frame upside down, so a beekeeper reading
    /// the stack saw a brood nest sitting on top of its own stores.
    #[test]
    fn the_strip_stacks_top_down() {
        let mut app = App::with_seed_map(9, MapKind::Procedural { w: 60, h: 40 });
        let hive = app.current_hive_mut();
        let f = &mut hive.frames[0];
        let n = f.cells.len();
        for (i, c) in f.cells.iter_mut().enumerate() {
            // Top third sealed honey, middle third drawn comb, rest bare.
            *c = if i < n / 3 {
                Cell::CappedHoney(CELL_UNITS)
            } else if i < 2 * n / 3 {
                Cell::Comb
            } else {
                Cell::Bare
            };
        }

        let area = Rect::new(0, 0, 4, 12);
        let mut buf = Buffer::empty(area);
        let o = StackOpts::mini();
        let hive = app.current_hive();
        draw_frame_strip(&mut buf, area, 0, 0, 2, 12, 0, 0, hive, &o);

        let col: Vec<Color> = (0..12).map(|y| buf[(0, y)].bg).collect();
        assert_eq!(
            col[0],
            rgb(CellClass::CappedHoney),
            "sealed honey belongs at the top of the frame, got {col:?}"
        );
        assert_eq!(
            col[11], BARE,
            "undrawn foundation belongs at the bottom, got {col:?}"
        );
        assert!(
            col.contains(&rgb(CellClass::Comb)),
            "drawn comb should show between them: {col:?}"
        );
        let honey_rows = col
            .iter()
            .filter(|c| **c == rgb(CellClass::CappedHoney))
            .count();
        let comb_rows = col.iter().filter(|c| **c == rgb(CellClass::Comb)).count();
        assert!(
            (honey_rows as i32 - comb_rows as i32).abs() <= 1,
            "equal thirds of comb should take equal bands: {honey_rows} vs {comb_rows}"
        );
    }

    /// Capped honey and bee bread used to be left out of the strip entirely,
    /// so a frame full of sealed stores drew as an empty one.
    #[test]
    fn every_stored_cell_reaches_the_strip() {
        let mut app = App::with_seed_map(9, MapKind::Procedural { w: 60, h: 40 });
        let hive = app.current_hive_mut();
        let f = &mut hive.frames[0];
        for c in f.cells.iter_mut() {
            *c = Cell::CappedHoney(CELL_UNITS);
        }
        let area = Rect::new(0, 0, 4, 12);
        let mut buf = Buffer::empty(area);
        let o = StackOpts::mini();
        let hive = app.current_hive();
        draw_frame_strip(&mut buf, area, 0, 0, 2, 12, 0, 0, hive, &o);
        for y in 0..12 {
            assert_eq!(
                buf[(0, y)].bg,
                rgb(CellClass::CappedHoney),
                "a frame of sealed honey must read as full at row {y}"
            );
        }
    }
}
