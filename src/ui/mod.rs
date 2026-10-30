mod apiary;
mod hive;
pub(crate) mod operation;
pub(crate) mod overworld;
mod panel;
mod resource;
pub(crate) mod theme;
mod weather;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use crate::app::{App, ViewMode};
use crate::units;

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
            weather::draw(
                frame.buffer_mut(),
                inner,
                app.weather().sky,
                app.clock.light(),
            );
            overworld::draw_apiary_marker(frame.buffer_mut(), inner, app);
        }
        ViewMode::Apiary => {
            let block = Block::bordered().title(" Apiary ");
            let inner = block.inner(world_area);
            frame.render_widget(block, world_area);
            apiary::draw(frame.buffer_mut(), inner, app);
            weather::draw(
                frame.buffer_mut(),
                inner,
                app.weather().sky,
                app.clock.light(),
            );
        }
        ViewMode::Hive => {
            hive::draw(frame, world_area, app);
        }
        ViewMode::Resource => {
            resource::draw(frame, world_area, app);
        }
        ViewMode::Operation => {
            // The dashboard gets the full width: it is a table, and the hive
            // side-panel would be showing the very truth this view withholds.
            let rows = Layout::vertical([Constraint::Min(3), Constraint::Length(1)]).split(body);
            operation::draw(frame, rows[0], app);
            frame.render_widget(
                Paragraph::new(operation::cost_line(app))
                    .style(Style::default().bg(Color::Rgb(20, 20, 28))),
                rows[1],
            );
        }
    }

    if app.view != ViewMode::Operation {
        panel::draw(frame, panel_area, app);
    }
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
    if app.show_about {
        draw_about(frame);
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
                "{} {} {:02}:{:02}",
                c.month().short(),
                c.day_of_month() + 1,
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

/// A modal market & supplies overlay. The top shows the wallet and the current
/// honey market; below, market actions (sell bulk honey, pack jars) then buyable
/// gear (extractor, jars, boxes/lids/floors by tier). The highlighted row is
/// activated with Enter. Rows come from [`App::shop_rows`] so indices match the
/// input handler.
fn draw_shop(frame: &mut Frame, app: &App) {
    use crate::app::ShopRow;
    use crate::sim::{
        BOX_COST, EXTRACTOR_COST, FLOOR_COST, HALF_BOX_COST, HONEY_PER_JAR, JAR_PACK,
        JAR_PACK_COST, KIT_COST, LID_COST, Material, NUC_COST, NUC_FRAMES,
    };
    let area = frame.area();
    let rows = app.shop_rows();
    let w = 56.min(area.width);
    let h = (rows.len() as u16 + 9).min(area.height);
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
    let money = Style::default()
        .fg(Color::Rgb(120, 210, 120))
        .add_modifier(Modifier::BOLD);
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled("  Wallet ", dim),
        Span::styled(format!("${}", app.wallet), money),
    ]));
    lines.push(Line::from(vec![
        Span::styled("  Market ", dim),
        Span::styled(
            format!(
                "comb ${:.2}   bulk ${:.2}   jar ${:.2}",
                app.market.comb, app.market.bulk, app.market.jar
            ),
            Style::default().fg(Color::Rgb(220, 200, 120)),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled("  Bulk honey ", dim),
        Span::styled(
            units::honey_mass(stores.honey as f32),
            Style::default().fg(Color::Rgb(233, 190, 70)),
        ),
        Span::styled("   Jars ", dim),
        Span::styled(
            format!("{}", stores.jars),
            Style::default().fg(Color::Rgb(210, 210, 215)),
        ),
        Span::styled("   Packed ", dim),
        Span::styled(
            format!("{}", stores.packed_jars),
            Style::default().fg(Color::Rgb(210, 210, 215)),
        ),
        Span::styled(
            if stores.extractor {
                "   \u{2713} extractor"
            } else {
                ""
            },
            Style::default().fg(Color::Rgb(120, 210, 120)),
        ),
    ]));
    lines.push(Line::from(""));

    for (i, row) in rows.iter().enumerate() {
        // Per row: display name, right-hand detail, an optional price, whether
        // it's a (green) sell action, and whether it can be done right now.
        let (name, detail, price, sell, enabled): (String, String, Option<u64>, bool, bool) =
            match *row {
                ShopRow::SellBulk => {
                    let n = stores.honey;
                    let value = (n as f32 * app.market.bulk).round() as u64;
                    (
                        "Sell bulk honey".into(),
                        format!("{} \u{2192} ${value}", units::honey_mass(n as f32)),
                        None,
                        true,
                        n > 0,
                    )
                }
                ShopRow::PackJars => {
                    let can = (stores.honey / HONEY_PER_JAR).min(stores.jars);
                    (
                        "Pack jars".into(),
                        format!(
                            "fill {can}  ({} each)",
                            units::honey_mass(HONEY_PER_JAR as f32)
                        ),
                        None,
                        true,
                        can > 0,
                    )
                }
                ShopRow::BuyExtractor => (
                    "Honey extractor".into(),
                    "keeps comb on extract".into(),
                    Some(EXTRACTOR_COST),
                    false,
                    app.wallet >= EXTRACTOR_COST,
                ),
                ShopRow::BuyJars => (
                    format!("Empty jars \u{00d7}{JAR_PACK}"),
                    format!("have {}", stores.jars),
                    Some(JAR_PACK_COST),
                    false,
                    app.wallet >= JAR_PACK_COST,
                ),
                ShopRow::Nuc => {
                    let ready = app.nuc_precheck();
                    (
                        "Nucleus colony".into(),
                        match ready {
                            Ok(()) => format!("{NUC_FRAMES} frames + laying queen"),
                            Err(why) => why.to_string(),
                        },
                        Some(NUC_COST),
                        false,
                        ready.is_ok(),
                    )
                }
                ShopRow::Kit(t) => (
                    format!("{:<5} hive kit", Material::from_tier(t).name()),
                    format!(
                        "box+lid+floor, save ${}",
                        BOX_COST[t] + LID_COST[t] + FLOOR_COST[t] - KIT_COST[t]
                    ),
                    Some(KIT_COST[t]),
                    false,
                    app.wallet >= KIT_COST[t],
                ),
                ShopRow::Box(t) => (
                    format!("{:<5} box", Material::from_tier(t).name()),
                    format!("have {}", stores.boxes[t]),
                    Some(BOX_COST[t]),
                    false,
                    app.wallet >= BOX_COST[t],
                ),
                ShopRow::HalfBox(t) => (
                    format!("{:<5} half box", Material::from_tier(t).name()),
                    format!("have {}", stores.half_boxes[t]),
                    Some(HALF_BOX_COST[t]),
                    false,
                    app.wallet >= HALF_BOX_COST[t],
                ),
                ShopRow::Lid(t) => (
                    format!("{:<5} lid", Material::from_tier(t).name()),
                    format!("have {}", stores.lids[t]),
                    Some(LID_COST[t]),
                    false,
                    app.wallet >= LID_COST[t],
                ),
                ShopRow::Floor(t) => (
                    format!("{:<5} floor", Material::from_tier(t).name()),
                    format!("have {}", stores.floors[t]),
                    Some(FLOOR_COST[t]),
                    false,
                    app.wallet >= FLOOR_COST[t],
                ),
                ShopRow::Vehicle(v) => (
                    v.name().into(),
                    format!("{} hives a trip", v.capacity()),
                    Some(v.cost()),
                    false,
                    app.wallet >= v.cost(),
                ),
            };
        let selected = i == app.shop_sel;
        let marker = if selected { "\u{25b8} " } else { "  " };
        let name_style = if selected {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else if sell {
            Style::default().fg(Color::Rgb(150, 210, 150))
        } else {
            Style::default().fg(Color::Rgb(210, 210, 215))
        };
        let right = match price {
            Some(c) => format!("${c}"),
            None => String::new(),
        };
        let right_style = if !enabled {
            Style::default().fg(Color::Rgb(120, 120, 130))
        } else if sell {
            money
        } else {
            Style::default().fg(Color::Rgb(120, 210, 120))
        };
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(Color::Rgb(235, 190, 90))),
            Span::styled(format!("{name:<16}"), name_style),
            Span::styled(format!("{right:<6}"), right_style),
            Span::styled(detail, dim),
        ]));
    }

    let block = Block::bordered()
        .title(" Market \u{2014} \u{2191}\u{2193} pick, Enter do, $ close ")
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
    let h = 43.min(area.height);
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
        kv("4 / 5 / 6", "speed 8x / 16x / 32x"),
        kv("F5 / F9", "save / load game"),
        kv("$", "market: sell honey, jars & buy gear"),
        kv("s", "toggle hive settings sliders"),
        // Doubled up on one line rather than given its own row: the overlay
        // is 40 lines of content and a 40-row terminal leaves 38 inside the
        // border, so the comb legend is already within two lines of the
        // bottom and one more key pushes its heading off the panel.
        kv("? / A", "toggle this help / about & data sources"),
        kv("L", "colony event log"),
        kv("o", "operation dashboard \u{2014} all colonies"),
        kv("q / Esc", "quit (with confirm) or leave a view"),
        Line::from(""),
        Line::from(Span::styled("Overworld", head)),
        kv("arrows/hjkl", "move cursor    +/-  zoom"),
        kv("Enter", "open apiary or flower resource"),
        kv("a", "buy & place a new apiary on this tile"),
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
        kv("c / X", "sell frame as comb / extract its honey"),
        kv("m", "pick up / drop frame to swap"),
        Line::from(""),
        Line::from(Span::styled("Operation", head)),
        kv("arrows/jk", "pick a colony"),
        kv("i", "drive out and go through it (costs hours)"),
        kv("f", "feed the colony syrup"),
        kv("p", "give it a pollen patty (brood protein)"),
        kv("Enter", "open the selected hive"),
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
            Span::styled("  syrup ", dim),
            Span::styled("▒", Style::default().fg(Color::Rgb(196, 210, 214))),
        ]),
    ];
    let block = Block::bordered()
        .title(" Help \u{2014} press any key to close ")
        .border_style(Style::default().fg(Color::Rgb(150, 210, 250)))
        .style(Style::default().bg(Color::Rgb(20, 20, 28)));
    let para = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    frame.render_widget(para, rect);
}

/// A modal About overlay: what the island is made of and who surveyed it.
///
/// The terminal front end's half of the landscape data's attribution (see
/// [`crate::credits`] for why a dialog the player can open is sufficient for
/// all four sources and a splash screen is not required). Raised with `A`
/// from the help overlay, which is where a player looking for "what is this"
/// goes first.
fn draw_about(frame: &mut Frame) {
    let area = frame.area();
    let w = 72.min(area.width);
    let h = 30.min(area.height);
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
    let head = Style::default()
        .fg(Color::Rgb(240, 210, 120))
        .add_modifier(Modifier::BOLD);
    let dim = Style::default().fg(Color::Rgb(205, 205, 215));
    let mut lines = vec![
        Line::from(Span::styled(
            "The island is Tasmania, and it is surveyed rather than invented.",
            dim,
        )),
        Line::from(""),
    ];
    for source in crate::credits::SOURCES {
        lines.push(Line::from(Span::styled(source.what, head)));
        lines.push(Line::from(Span::styled(source.credit, dim)));
        if let Some(url) = source.licence {
            lines.push(Line::from(Span::styled(url, dim)));
        }
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        crate::credits::COPERNICUS_DISCLAIMER,
        dim,
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        crate::credits::NO_ENDORSEMENT,
        dim,
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "The full text is in the NOTICE file shipped with the game.",
        dim,
    )));
    let block = Block::bordered()
        .title(" About \u{2014} press any key to close ")
        .border_style(Style::default().fg(Color::Rgb(240, 210, 120)))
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
                    Span::styled(format!("zoom {}x  ", overworld::zoom_label(app.zoom)), dim),
                    Span::styled("Enter ", key),
                    Span::styled("open apiary/flowers  ", dim),
                    Span::styled("a ", key),
                    Span::styled("buy apiary  ", dim),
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
                    Span::styled("market  ", dim),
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
                    Span::styled("c/X ", key),
                    Span::styled("sell/extract  ", dim),
                    Span::styled("$ ", key),
                    Span::styled("market  ", dim),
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
            ViewMode::Operation => {
                spans.extend([
                    Span::styled(" ↑↓/jk ", key),
                    Span::styled("pick colony  ", dim),
                    Span::styled("i ", key),
                    Span::styled("go and inspect  ", dim),
                    Span::styled("f ", key),
                    Span::styled("feed  ", dim),
                    Span::styled("p ", key),
                    Span::styled("patty  ", dim),
                    Span::styled("Enter ", key),
                    Span::styled("open hive  ", dim),
                    Span::styled("q ", key),
                    Span::styled("back to map  ", dim),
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
