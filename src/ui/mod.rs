mod apiary;
mod hive;
mod overworld;
mod panel;
mod resource;
mod theme;
mod weather;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::{App, ViewMode};

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let rows = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).split(area);
    let body = rows[0];
    let status = rows[1];

    let cols = Layout::horizontal([Constraint::Min(20), Constraint::Length(38)]).split(body);
    let world_area = cols[0];
    let panel_area = cols[1];

    match app.view {
        ViewMode::Overworld => {
            let block = Block::bordered().title(" Overworld ");
            let inner = block.inner(world_area);
            frame.render_widget(block, world_area);
            overworld::draw(frame.buffer_mut(), inner, app);
            weather::draw(frame.buffer_mut(), inner, app.weather.sky, app.clock.light());
            overworld::draw_apiary_marker(frame.buffer_mut(), inner, app);
        }
        ViewMode::Apiary => {
            let block = Block::bordered().title(" Apiary ");
            let inner = block.inner(world_area);
            frame.render_widget(block, world_area);
            apiary::draw(frame.buffer_mut(), inner, app);
            weather::draw(frame.buffer_mut(), inner, app.weather.sky, app.clock.light());
        }
        ViewMode::Hive => {
            hive::draw(frame, world_area, app);
        }
        ViewMode::Resource => {
            resource::draw(frame, world_area, app);
        }
    }

    panel::draw(frame, panel_area, app);
    frame.render_widget(status_line(app), status);

    if app.quit_prompt {
        draw_quit_prompt(frame);
    }
    if app.shop_mode {
        draw_shop(frame, app);
    }
    if app.split_mode {
        draw_split(frame, app);
    }
    if app.show_help {
        draw_help(frame);
    }
    if app.show_log {
        draw_log(frame, app);
    }
}

/// A modal overlay listing the colony's recent event log, newest first, with an
/// in-game timestamp for each entry. Only `Notice`/`Alert` messages are logged,
/// so this is the running history of shortages, swarms and hive edits.
fn draw_log(frame: &mut Frame, app: &App) {
    use crate::sim::{Clock, MsgLevel};
    let area = frame.area();
    let w = 64.min(area.width);
    let h = 24.min(area.height);
    if w < 24 || h < 8 {
        return;
    }
    let rect = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    frame.render_widget(Clear, rect);

    let dim = Style::default().fg(Color::Rgb(150, 150, 160));
    let mut lines: Vec<Line> = Vec::new();
    if app.current_hive().log.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No events yet \u{2014} the colony's history will appear here.",
            dim,
        )));
    } else {
        // Newest first, capped to what fits in the overlay.
        let rows = (h.saturating_sub(2)) as usize;
        for entry in app.current_hive().log.iter().rev().take(rows) {
            let c = Clock { tick: entry.tick };
            let (hh, mm) = c.hhmm();
            let stamp = format!(
                "{} D{} {:02}:{:02}",
                c.season().name(),
                c.day_of_season() + 1,
                hh,
                mm
            );
            let color = match entry.level {
                MsgLevel::Alert => Color::Rgb(240, 90, 70),
                MsgLevel::Notice => Color::Rgb(235, 190, 90),
                MsgLevel::Info => Color::Rgb(150, 200, 235),
            };
            lines.push(Line::from(vec![
                Span::styled(format!(" {stamp:<16} "), dim),
                Span::styled(entry.text.clone(), Style::default().fg(color)),
            ]));
        }
    }
    let block = Block::bordered()
        .title(" Colony log \u{2014} press any key to close ")
        .border_style(Style::default().fg(Color::Rgb(235, 190, 90)))
        .style(Style::default().bg(Color::Rgb(20, 20, 28)));
    let para = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    frame.render_widget(para, rect);
}

/// A modal supplies-shop overlay: buy boxes, lids and floors (by material tier)
/// into the current apiary's stores, spending the wallet. Prices and current
/// stock are listed; the highlighted row is bought with Enter.
fn draw_shop(frame: &mut Frame, app: &App) {
    use crate::sim::{Material, BOX_COST, FLOOR_COST, HALF_BOX_COST, LID_COST, N_TIERS};
    let area = frame.area();
    let w = 52.min(area.width);
    let h = 21.min(area.height);
    if w < 30 || h < 12 {
        return;
    }
    let rect = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    frame.render_widget(Clear, rect);

    let dim = Style::default().fg(Color::Rgb(150, 150, 160));
    let stores = &app.current_apiary().stores;
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled("  Wallet ", dim),
        Span::styled(
            format!("${}", app.wallet),
            Style::default()
                .fg(Color::Rgb(120, 210, 120))
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::from(""));

    let comps: [(&str, [u64; N_TIERS], [u16; N_TIERS]); 4] = [
        ("Box", BOX_COST, stores.boxes),
        ("Half box", HALF_BOX_COST, stores.half_boxes),
        ("Lid", LID_COST, stores.lids),
        ("Floor", FLOOR_COST, stores.floors),
    ];
    for (ci, (name, cost, stock)) in comps.iter().enumerate() {
        for (ti, mat) in Material::ALL.iter().enumerate() {
            let row = ci * N_TIERS + ti;
            let selected = row == app.shop_sel;
            let marker = if selected { "\u{25b8} " } else { "  " };
            let afford = app.wallet >= cost[ti];
            let price_style = if afford {
                Style::default().fg(Color::Rgb(120, 210, 120))
            } else {
                Style::default().fg(Color::Rgb(200, 90, 80))
            };
            let name_style = if selected {
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Rgb(210, 210, 215))
            };
            lines.push(Line::from(vec![
                Span::styled(marker, Style::default().fg(Color::Rgb(235, 190, 90))),
                Span::styled(format!("{:<5} {:<9}", mat.name(), name), name_style),
                Span::styled(format!("${:<4}", cost[ti]), price_style),
                Span::styled(format!("  have {}", stock[ti]), dim),
            ]));
        }
    }

    let block = Block::bordered()
        .title(" Supplies \u{2014} \u{2191}\u{2193} pick, Enter buy, $ close ")
        .border_style(Style::default().fg(Color::Rgb(235, 190, 90)))
        .style(Style::default().bg(Color::Rgb(20, 20, 28)));
    let para = Paragraph::new(lines).block(block);
    frame.render_widget(para, rect);
}

/// A modal split-a-hive overlay, laid out like the hive-inspection view so the
/// player can examine frames at full size while choosing which to carry into a
/// new nucleus (drawn filling up beside the parent), plus whether to buy that
/// nucleus a queen. See [`hive::draw_split`].
fn draw_split(frame: &mut Frame, app: &App) {
    let area = frame.area();
    // A near-full-screen modal, leaving a one-cell margin so the underlying
    // view still frames it.
    let margin_x = if area.width > 8 { 2 } else { 0 };
    let margin_y = if area.height > 6 { 1 } else { 0 };
    let rect = Rect {
        x: area.x + margin_x,
        y: area.y + margin_y,
        width: area.width.saturating_sub(margin_x * 2),
        height: area.height.saturating_sub(margin_y * 2),
    };
    frame.render_widget(Clear, rect);
    hive::draw_split(frame, rect, app);
}

/// A modal help overlay listing keys and the comb legend, centred on screen.
fn draw_help(frame: &mut Frame) {
    let area = frame.area();
    let w = 60.min(area.width);
    let h = 31.min(area.height);
    if w < 20 || h < 10 {
        return;
    }
    let rect = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    frame.render_widget(Clear, rect);

    let key = Style::default()
        .fg(Color::Rgb(240, 210, 120))
        .add_modifier(Modifier::BOLD);
    let dim = Style::default().fg(Color::Rgb(205, 205, 215));
    let head = Style::default()
        .fg(Color::Rgb(150, 210, 250))
        .add_modifier(Modifier::BOLD);
    let kv = |k: &str, v: &str| {
        Line::from(vec![
            Span::styled(format!("  {k:<10}"), key),
            Span::styled(v.to_string(), dim),
        ])
    };
    let lines = vec![
        Line::from(Span::styled("Global", head)),
        kv("space", "pause / resume"),
        kv("1 / 2 / 3", "speed 1x / 2x / 4x"),
        kv("4 / 5", "speed 8x / 16x"),
        kv("F5 / F9", "save / load game"),
        kv("$", "supplies shop (buy woodenware)"),
        kv("s", "toggle hive settings sliders"),
        kv("? ", "toggle this help"),
        kv("L", "colony event log"),
        kv("q / Esc", "quit (with confirm) or leave a view"),
        Line::from(""),
        Line::from(Span::styled("Overworld", head)),
        kv("arrows/hjkl", "move cursor    +/-  zoom"),
        kv("Enter", "open apiary or flower resource"),
        Line::from(""),
        Line::from(Span::styled("Apiary", head)),
        kv("arrows/Tab", "select a hive"),
        kv("Enter", "look inside the selected hive"),
        kv("n", "add a new hive to the apiary"),
        kv("x", "split the selected hive into a nucleus"),
        Line::from(""),
        Line::from(Span::styled("Hive", head)),
        kv("arrows", "select frame    b/H add box/half"),
        kv("B / e", "remove box / toggle excluder"),
        kv("t / u", "build material / fit better boxes+lid+floor"),
        kv("m", "pick up / drop frame to swap"),
        Line::from(""),
        Line::from(Span::styled("Comb legend", head)),
        Line::from(vec![
            Span::styled("  bare ", dim),
            Span::styled("░", Style::default().fg(Color::Rgb(90, 80, 70))),
            Span::styled("  comb ", dim),
            Span::styled("⬡", Style::default().fg(Color::Rgb(210, 180, 90))),
            Span::styled("  honey ", dim),
            Span::styled("▓", Style::default().fg(Color::Rgb(240, 190, 60))),
            Span::styled("  nectar ", dim),
            Span::styled("▒", Style::default().fg(Color::Rgb(150, 200, 90))),
        ]),
        Line::from(vec![
            Span::styled("  pollen ", dim),
            Span::styled("▒", Style::default().fg(Color::Rgb(230, 160, 40))),
            Span::styled("  egg ", dim),
            Span::styled("·", Style::default().fg(Color::White)),
            Span::styled("  larva ", dim),
            Span::styled("◦", Style::default().fg(Color::Rgb(245, 235, 200))),
            Span::styled("  capped ", dim),
            Span::styled("∩", Style::default().fg(Color::Rgb(200, 170, 120))),
        ]),
    ];
    let block = Block::bordered()
        .title(" Help \u{2014} press any key to close ")
        .border_style(Style::default().fg(Color::Rgb(150, 210, 250)))
        .style(Style::default().bg(Color::Rgb(20, 20, 28)));
    let para = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    frame.render_widget(para, rect);
}

/// A modal "save before quitting?" confirmation, centred over the whole screen.
fn draw_quit_prompt(frame: &mut Frame) {
    let area = frame.area();
    let w = 48.min(area.width);
    let h = 7.min(area.height);
    if w < 10 || h < 5 {
        return;
    }
    let rect = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    frame.render_widget(Clear, rect);

    let key = Style::default()
        .fg(Color::Rgb(240, 210, 120))
        .add_modifier(Modifier::BOLD);
    let dim = Style::default().fg(Color::Rgb(205, 205, 215));
    let lines = vec![
        Line::from(Span::styled(
            "Save your hive before you go?",
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("[S]", key),
            Span::styled(" save & quit    ", dim),
            Span::styled("[D]", key),
            Span::styled(" quit, no save", dim),
        ]),
        Line::from(vec![
            Span::styled("[C]", key),
            Span::styled(" or Esc \u{2014} keep playing", dim),
        ]),
    ];
    let block = Block::bordered()
        .title(" Quit \u{2014} are you sure? ")
        .border_style(Style::default().fg(Color::Rgb(240, 180, 90)))
        .style(Style::default().bg(Color::Rgb(24, 22, 30)));
    let para = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    frame.render_widget(para, rect);
}

fn status_line(app: &App) -> Paragraph<'static> {
    let dim = Style::default().fg(Color::Rgb(140, 140, 150));
    let key = Style::default().fg(Color::Rgb(220, 200, 120));

    // A transient status message (save/load feedback) takes over the line.
    if let Some(msg) = app.toast() {
        let style = Style::default()
            .fg(Color::Rgb(120, 230, 140))
            .add_modifier(ratatui::style::Modifier::BOLD);
        return Paragraph::new(Line::from(Span::styled(format!(" {msg}"), style)))
            .style(Style::default().bg(Color::Rgb(20, 20, 28)));
    }

    let speed = app.speed.label();
    let mut spans = Vec::new();
    if app.settings_mode {
        spans.extend([
            Span::styled(" ↑↓ ", key),
            Span::styled("pick  ", dim),
            Span::styled("←→ ", key),
            Span::styled("adjust  ", dim),
            Span::styled("s/Esc ", key),
            Span::styled("done  ", dim),
        ]);
    } else {
        match app.view {
            ViewMode::Overworld => {
                spans.extend([
                    Span::styled(" ↑↓←→/hjkl ", key),
                    Span::styled("move  ", dim),
                    Span::styled("+/- ", key),
                    Span::styled(format!("zoom {}x  ", app.zoom), dim),
                    Span::styled("Enter ", key),
                    Span::styled("open apiary/flowers  ", dim),
                    Span::styled("s ", key),
                    Span::styled("settings  ", dim),
                ]);
            }
            ViewMode::Apiary => {
                spans.extend([
                    Span::styled(" ↑↓←→/Tab ", key),
                    Span::styled("select hive  ", dim),
                    Span::styled("Enter ", key),
                    Span::styled("look inside  ", dim),
                    Span::styled("n ", key),
                    Span::styled("add hive  ", dim),
                    Span::styled("x ", key),
                    Span::styled("split  ", dim),
                    Span::styled("$ ", key),
                    Span::styled("shop  ", dim),
                    Span::styled("q ", key),
                    Span::styled("back to map  ", dim),
                ]);
            }
            ViewMode::Hive => {
                spans.extend([
                    Span::styled(" ↑↓←→ ", key),
                    Span::styled("frames  ", dim),
                    Span::styled("b/H ", key),
                    Span::styled("add box/half  ", dim),
                    Span::styled("B ", key),
                    Span::styled("remove box  ", dim),
                    Span::styled("t/u ", key),
                    Span::styled("material/upgrade  ", dim),
                    Span::styled("$ ", key),
                    Span::styled("shop  ", dim),
                    Span::styled("q ", key),
                    Span::styled("back  ", dim),
                ]);
            }
            ViewMode::Resource => {
                spans.extend([
                    Span::styled(" q ", key),
                    Span::styled("back to world  ", dim),
                ]);
            }
        }
    }
    spans.extend([
        Span::styled("space ", key),
        Span::styled("pause  ", dim),
        Span::styled("1/2/3/4/5 ", key),
        Span::styled(format!("speed [{}]  ", speed), dim),
        Span::styled("F5/F9 ", key),
        Span::styled("save/load  ", dim),
        Span::styled("? ", key),
        Span::styled("help  ", dim),
        Span::styled("q ", key),
        Span::styled("quit", dim),
    ]);
    Paragraph::new(Line::from(spans)).style(Style::default().bg(Color::Rgb(20, 20, 28)))
}
