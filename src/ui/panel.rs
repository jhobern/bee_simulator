use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use crate::app::{App, SettingField, ViewMode};
use crate::sim::interior::{
    Cell, MAX_BOXES, frame_box, is_brood_frame, is_honey_frame, is_pollen_frame,
};
use crate::sim::{MAX_HIVES_PER_APIARY, Season, TICKS_PER_DAY, season_flower_desc};
use crate::units;

use super::theme::terrain_color;

fn label(s: &str) -> Span<'_> {
    Span::styled(s, Style::default().fg(Color::Rgb(150, 150, 160)))
}

fn value(s: String) -> Span<'static> {
    Span::styled(
        s,
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    )
}

fn heading(s: &str) -> Line<'_> {
    Line::from(Span::styled(
        s,
        Style::default().fg(Color::Rgb(120, 120, 130)),
    ))
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::bordered().title(" Colony ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let clock = &app.clock;
    let (hh, mm) = clock.hhmm();
    let season = clock.season();
    let daynight = if clock.is_day() {
        "\u{2600} day"
    } else {
        "\u{263e} night"
    };
    let temp = app.weather().temperature(clock);

    let mut lines: Vec<Line> = Vec::new();

    lines.push(Line::from(vec![
        label("Season "),
        value(season.name().to_string()),
        Span::raw("  "),
        value(format!(
            "{} {}",
            clock.month().name(),
            clock.day_of_month() + 1
        )),
    ]));
    lines.push(Line::from(vec![
        label("Time "),
        value(format!("{:02}:{:02}", hh, mm)),
        Span::raw("  "),
        Span::styled(daynight, Style::default().fg(Color::Rgb(220, 200, 120))),
    ]));
    lines.push(Line::from(vec![
        label("Weather "),
        value(app.weather().sky.name().to_string()),
        Span::raw("  "),
        label("Temp "),
        value(units::fmt_temp_c(temp)),
    ]));
    lines.push(Line::from(vec![
        label("Region "),
        value(app.apiaries[app.sel_apiary].region().name().to_string()),
    ]));
    lines.push(Line::from(label(season_flower_desc(season))));
    lines.push(Line::from(""));

    apiary_section(&mut lines, app);

    match app.view {
        ViewMode::Hive => selected_frame_section(&mut lines, app),
        ViewMode::Apiary => {}
        _ => selected_tile_section(&mut lines, app),
    }
    lines.push(Line::from(""));

    stores_section(&mut lines, app);
    lines.push(Line::from(""));
    settings_section(&mut lines, app);

    if let Some((level, w)) = app.banner() {
        use crate::sim::MsgLevel;
        let color = match level {
            MsgLevel::Alert => Color::Rgb(240, 90, 70),
            MsgLevel::Notice => Color::Rgb(235, 190, 90),
            MsgLevel::Info => Color::Rgb(150, 200, 235),
        };
        let icon = match level {
            MsgLevel::Alert => '\u{26a0}',  // warning sign
            MsgLevel::Notice => '\u{2691}', // flag
            MsgLevel::Info => '\u{2139}',   // info
        };
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("{icon} {w}"),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )));
    }

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn selected_tile_section(lines: &mut Vec<Line>, app: &App) {
    lines.push(heading("\u{2500}\u{2500} Selected tile \u{2500}\u{2500}"));
    lines.push(Line::from(vec![
        label("Pos "),
        value(format!("({}, {})", app.cursor.0, app.cursor.1)),
    ]));
    match app.world.get(app.cursor.0, app.cursor.1) {
        Some(t) => {
            // Terrain is always shown — the whole island is visible on the map.
            lines.push(Line::from(vec![
                label("Terrain "),
                Span::styled(
                    t.terrain.name().to_string(),
                    Style::default()
                        .fg(terrain_color(t.terrain))
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            if !app.world.explored(app.cursor.0, app.cursor.1) {
                lines.push(Line::from(Span::styled(
                    "Forage unknown \u{2014} send bees to scout",
                    Style::default().fg(Color::Rgb(120, 120, 130)),
                )));
            } else if let Some(f) = app.world.flowers(app.cursor.0, app.cursor.1) {
                lines.push(Line::from(vec![
                    label("Flora "),
                    Span::styled(
                        f.species.name().to_string(),
                        Style::default()
                            .fg(Color::Rgb(f.color.0, f.color.1, f.color.2))
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
                lines.push(Line::from(vec![
                    label("Flowers "),
                    value(format!("{:.0}% cover", f.density * 100.0)),
                ]));
                lines.push(Line::from(vec![
                    label("Mix "),
                    value(format!(
                        "{:.0}% pollen / {:.0}% nectar",
                        f.pollen_ratio * 100.0,
                        (1.0 - f.pollen_ratio) * 100.0
                    )),
                ]));
                lines.push(Line::from(vec![
                    label("Available "),
                    value(format!(
                        "N {}  P {}",
                        units::honey_mass(f.nectar),
                        units::pollen_mass(f.pollen)
                    )),
                ]));
            } else {
                lines.push(Line::from(label("no flowers here")));
            }
        }
        None => {
            lines.push(Line::from(Span::styled(
                "Open sea",
                Style::default().fg(Color::Rgb(120, 120, 130)),
            )));
        }
    }
    if app.apiary_at(app.cursor).is_some() {
        lines.push(Line::from(Span::styled(
            "\u{2b22} Apiary \u{2014} press Enter to open the yard",
            Style::default().fg(Color::Rgb(233, 170, 40)),
        )));
    } else if app.can_place_apiary_here() {
        lines.push(Line::from(Span::styled(
            format!(
                "press a to buy an apiary here (${})",
                crate::sim::APIARY_COST
            ),
            Style::default().fg(Color::Rgb(120, 180, 120)),
        )));
    }
}

/// A short summary of the selected apiary: how many hives it holds (of its
/// capacity), which one is selected, and the combined bee population.
fn apiary_section(lines: &mut Vec<Line>, app: &App) {
    let apiary = &app.apiaries[app.sel_apiary];
    let n = apiary.hives.len();
    let total_pop: usize = apiary.hives.iter().map(|h| h.population()).sum();
    lines.push(heading("\u{2500}\u{2500} Apiary \u{2500}\u{2500}"));
    lines.push(Line::from(vec![
        label("Wallet "),
        Span::styled(
            format!("${}", app.wallet),
            Style::default()
                .fg(Color::Rgb(120, 210, 120))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled("$ shop", Style::default().fg(Color::Rgb(120, 120, 130))),
    ]));
    let mut hives_line = vec![
        label("Hives "),
        value(format!("{n}/{MAX_HIVES_PER_APIARY}")),
    ];
    if apiary.is_full() {
        hives_line.push(Span::styled(
            "  full",
            Style::default().fg(Color::Rgb(233, 150, 34)),
        ));
    }
    lines.push(Line::from(hives_line));
    let mut sel_line = vec![
        label("Selected "),
        value(format!("hive {}", app.sel_hive + 1)),
        Span::raw("  "),
        label("Strength "),
        value(units::bees(total_pop as f32)),
    ];
    if apiary
        .hives
        .get(app.sel_hive)
        .is_some_and(|h| h.is_queenless())
    {
        sel_line.push(Span::styled(
            "  \u{2717} queenless",
            Style::default().fg(Color::Rgb(230, 150, 90)),
        ));
    }
    lines.push(Line::from(sel_line));
    let s = &apiary.stores;
    lines.push(Line::from(vec![
        label("Spare "),
        value(format!("{} box", s.boxes.iter().sum::<u16>())),
        Span::raw("  "),
        value(format!("{} half", s.half_boxes.iter().sum::<u16>())),
        Span::raw("  "),
        value(format!("{} lid", s.lids.iter().sum::<u16>())),
        Span::raw("  "),
        value(format!("{} floor", s.floors.iter().sum::<u16>())),
    ]));
    let mut honey_line = vec![
        label("Honey "),
        value(units::honey_mass(s.honey as f32)),
        Span::raw("  "),
        label("Jars "),
        value(format!("{} ({} packed)", s.jars, s.packed_jars)),
    ];
    if s.extractor {
        honey_line.push(Span::styled(
            "  \u{2713} extractor",
            Style::default().fg(Color::Rgb(120, 210, 120)),
        ));
    }
    lines.push(Line::from(honey_line));
    lines.push(Line::from(vec![
        label("Market "),
        value(format!(
            "comb ${:.2}  bulk ${:.2}  jar ${:.2}",
            app.market.comb, app.market.bulk, app.market.jar
        )),
    ]));
    lines.push(Line::from(""));
}

fn selected_frame_section(lines: &mut Vec<Line>, app: &App) {
    let fi = app.current_hive().selected_frame;
    let role = if is_brood_frame(fi) {
        "brood frame"
    } else if is_pollen_frame(fi) {
        "pollen frame"
    } else if is_honey_frame(fi) {
        "honey frame"
    } else {
        "frame"
    };
    lines.push(heading("\u{2500}\u{2500} Selected frame \u{2500}\u{2500}"));
    lines.push(Line::from(vec![
        label("Frame "),
        value(format!("#{} \u{2014} {}", fi + 1, role)),
        Span::raw("  "),
        label("Box "),
        value(format!(
            "{}/{}",
            frame_box(fi) + 1,
            app.current_hive().boxes()
        )),
    ]));

    let frame = &app.current_hive().frames[fi];
    let c = |p: fn(Cell) -> bool| frame.count(p);
    // Store units held on this frame by cells matching `p`; the readouts turn
    // them into a mass (see [`crate::units`]).
    let stored = |p: fn(Cell) -> bool| {
        frame
            .cells
            .iter()
            .filter(|x| p(**x))
            .map(|x| x.amount())
            .sum::<f32>()
    };
    lines.push(Line::from(vec![
        label("Comb "),
        value(format!(
            "{} cells",
            units::real_cells(c(|x| x.is_comb()) as f32)
        )),
        Span::raw("  "),
        label("Bare "),
        value(format!(
            "{} cells",
            units::real_cells(c(|x| x.is_bare()) as f32)
        )),
    ]));
    lines.push(Line::from(vec![
        label("Honey "),
        value(units::honey_mass(stored(|x| x.is_honey()))),
        Span::raw("  "),
        label("Nectar "),
        value(units::honey_mass(stored(|x| x.is_nectar()))),
        Span::raw("  "),
        label("Pollen "),
        value(units::pollen_mass(stored(|x| x.is_pollen_store()))),
    ]));
    lines.push(Line::from(vec![
        label("Brood "),
        value(format!(
            "{}e {}l {}c cells",
            units::brood_cells(c(|x| matches!(x, Cell::Egg { .. })) as f32),
            units::brood_cells(c(|x| matches!(x, Cell::Larva { .. })) as f32),
            units::brood_cells(c(|x| matches!(x, Cell::Capped { .. })) as f32)
        )),
    ]));
    if app.current_hive().queen_frame == fi {
        lines.push(Line::from(Span::styled(
            "\u{265b} the queen is on this frame",
            Style::default().fg(Color::Rgb(240, 140, 200)),
        )));
    }
    // If this frame holds sellable capped honey, show what it's worth as cut
    // comb (c) versus extracted into bulk (X, needs an extractor).
    let honey = app.current_hive().frame_honey(fi);
    if honey > 0 {
        let comb_val = (honey as f32 * app.market.comb).round() as u64;
        let has_ext = app.current_apiary().stores.extractor;
        lines.push(Line::from(vec![
            Span::styled(
                format!(
                    "\u{1f36f} {} honey \u{2014} ",
                    units::honey_mass(honey as f32)
                ),
                Style::default().fg(Color::Rgb(233, 190, 70)),
            ),
            Span::styled(
                format!("comb ${comb_val} (c)"),
                Style::default().fg(Color::Rgb(150, 210, 150)),
            ),
            Span::styled(
                if has_ext {
                    "  extract (X)"
                } else {
                    "  extract needs \u{24e7}"
                },
                Style::default().fg(Color::Rgb(120, 120, 130)),
            ),
        ]));
        let nectar = app.current_hive().frame_nectar(fi);
        if nectar > 0 {
            lines.push(Line::from(Span::styled(
                format!(
                    "  \u{26a0} {} uncapped nectar lost if harvested now",
                    units::honey_mass(nectar as f32)
                ),
                Style::default().fg(Color::Rgb(210, 150, 90)),
            )));
        }
    }
    if let Some(rem) = app.current_hive().queenless_remaining(app.clock.tick) {
        let days = (rem as f32 / TICKS_PER_DAY as f32).ceil() as u64;
        lines.push(Line::from(Span::styled(
            format!("\u{2717} queenless \u{2014} new queen in ~{days}d"),
            Style::default().fg(Color::Rgb(230, 150, 90)),
        )));
    }

    woodenware_section(lines, app);
}

/// Show the selected hive's insulation: floor, lid and per-box materials, plus
/// the material the next box will be built from.
fn woodenware_section(lines: &mut Vec<Line>, app: &App) {
    let hive = app.current_hive();
    lines.push(Line::from(""));
    lines.push(heading("\u{2500}\u{2500} Woodenware \u{2500}\u{2500}"));
    lines.push(Line::from(vec![
        label("Floor "),
        value(hive.floor.name().to_string()),
        Span::raw("  "),
        label("Lid "),
        value(hive.lid.name().to_string()),
    ]));
    let mats: Vec<String> = (0..hive.boxes())
        .map(|bi| hive.box_material(bi).name().to_string())
        .collect();
    lines.push(Line::from(vec![label("Boxes "), value(mats.join(", "))]));
    lines.push(Line::from(vec![
        label("Build "),
        value(app.build_material().name().to_string()),
        Span::styled(
            "  (t)  buy $",
            Style::default().fg(Color::Rgb(120, 120, 130)),
        ),
    ]));
}

fn stores_section(lines: &mut Vec<Line>, app: &App) {
    let hive = app.current_hive();
    let c = &hive.counts;
    lines.push(heading("\u{2500}\u{2500} Hive stores \u{2500}\u{2500}"));
    lines.push(Line::from(vec![
        label("Nectar "),
        value(units::honey_mass(c.nectar as f32)),
        Span::raw("  "),
        label("Honey "),
        value(units::honey_mass(c.honey as f32)),
        Span::raw("  "),
        label("Pollen "),
        value(format!(
            "{} ({} cured)",
            units::pollen_mass(c.pollen as f32),
            units::pollen_mass(c.bread as f32)
        )),
    ]));
    lines.push(Line::from(vec![
        label("Comb "),
        value(format!(
            "{}/{} cells used",
            units::real_cells(c.used() as f32),
            units::real_cells(c.drawn() as f32)
        )),
        Span::raw("  "),
        label("Boxes "),
        value(format!("{}/{}", hive.boxes(), MAX_BOXES)),
    ]));
    lines.push(Line::from(vec![
        label("Brood "),
        value(format!(
            "{} \u{2014} {} eggs  {} larvae  {} capped cells",
            units::frames_of_brood((c.eggs + c.larvae + c.capped) as f32),
            units::brood_cells(c.eggs as f32),
            units::brood_cells(c.larvae as f32),
            units::brood_cells(c.capped as f32)
        )),
    ]));
    lines.push(Line::from(vec![
        label("Colony "),
        value(format!(
            "{} ({})",
            units::bees(hive.population() as f32),
            units::frames_of_bees(hive.population() as f32)
        )),
        Span::raw("  "),
        label("Foraging "),
        value(units::bees(hive.bees_foraging() as f32)),
        Span::raw("  "),
        label("On water "),
        value(units::bees(hive.water as f32)),
    ]));
    // Effective forage split: the season's aim slider is the resting bias, but
    // a store running short of need pulls the actual split toward it. Showing
    // both makes the colony's self-steering visible.
    let season = app.clock.season();
    let aim = hive.settings.get(season).pollen_ratio;
    let eff = hive.effective_pollen_ratio(season);
    let reason = if eff > aim + 0.02 {
        " (pollen low)"
    } else if eff < aim - 0.02 {
        " (food low)"
    } else {
        ""
    };
    lines.push(Line::from(vec![
        label("Forage "),
        value(format!(
            "aim {:.0}% \u{2192} {:.0}% pollen{}",
            aim * 100.0,
            eff * 100.0,
            reason
        )),
    ]));
    let nest = hive.hive_temp;
    let brood = hive.brood_temp;
    // The player's real concern is the brood core, which the cluster can hold
    // warm even when the box air around it is cold — so the health note tracks
    // the brood temperature, and both figures are shown.
    let (note_col, nest_note) = if nest > 38.0 {
        (Color::Rgb(240, 120, 90), " too hot")
    } else if brood < 32.0 {
        (Color::Rgb(120, 170, 240), " brood chilling")
    } else if nest < 32.0 {
        (Color::Rgb(150, 200, 150), " cluster holding")
    } else {
        (Color::Rgb(150, 220, 150), " ok")
    };
    let nest_col = if nest > 38.0 {
        Color::Rgb(240, 120, 90)
    } else if nest < 32.0 {
        Color::Rgb(120, 170, 240)
    } else {
        Color::Rgb(150, 220, 150)
    };
    let brood_col = if brood < 32.0 {
        Color::Rgb(120, 170, 240)
    } else if brood > 38.0 {
        Color::Rgb(240, 120, 90)
    } else {
        Color::Rgb(150, 220, 150)
    };
    lines.push(Line::from(vec![
        label("Nest "),
        Span::styled(
            format!("{:.1}\u{00b0}C", nest),
            Style::default().fg(nest_col).add_modifier(Modifier::BOLD),
        ),
        label("  brood "),
        Span::styled(
            format!("{:.1}\u{00b0}C", brood),
            Style::default().fg(brood_col).add_modifier(Modifier::BOLD),
        ),
        Span::styled(nest_note, Style::default().fg(note_col)),
    ]));
    lines.push(Line::from(vec![
        label("Known flowers "),
        value(format!("{}", hive.known_flowers.len())),
    ]));
    if hive.swarms_issued > 0 {
        lines.push(Line::from(vec![
            label("Swarms cast "),
            value(format!("{}", hive.swarms_issued)),
        ]));
    }
}

fn slider_bar(frac: f32, width: usize) -> String {
    let filled = (frac.clamp(0.0, 1.0) * width as f32).round() as usize;
    let mut s = String::with_capacity(width);
    for i in 0..width {
        s.push(if i < filled { '\u{2588}' } else { '\u{2591}' });
    }
    s
}

/// The season-plan selector row: shows all four seasons, highlighting the one
/// being edited (orange) and marking the season the colony is actually living
/// through right now (green).
fn settings_season_row(lines: &mut Vec<Line>, selected: bool, edit: Season, live: Season) {
    let marker = if selected { "\u{25b8} " } else { "  " };
    let name_style = if selected {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Rgb(230, 200, 120))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Rgb(150, 150, 160))
    };
    let mut spans = vec![
        Span::styled(marker, Style::default().fg(Color::Rgb(233, 150, 34))),
        Span::styled(format!("{:<9}", "Plan for"), name_style),
        Span::raw(" "),
    ];
    for season in [
        Season::Spring,
        Season::Summer,
        Season::Autumn,
        Season::Winter,
    ] {
        let tag = &season.name()[..3];
        let style = if season == edit {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Rgb(233, 150, 34))
                .add_modifier(Modifier::BOLD)
        } else if season == live {
            Style::default().fg(Color::Rgb(120, 220, 140))
        } else {
            Style::default().fg(Color::Rgb(110, 110, 120))
        };
        spans.push(Span::styled(format!(" {tag}"), style));
    }
    lines.push(Line::from(spans));
}

fn settings_section(lines: &mut Vec<Line>, app: &App) {
    let live_season = app.clock.season();
    let edit_season = app.edit_season;
    let s = app.current_hive().settings.get(edit_season);
    let editing = app.settings_mode;
    lines.push(heading("\u{2500}\u{2500} Settings \u{2500}\u{2500}"));

    for (i, field) in SettingField::ALL.iter().enumerate() {
        let selected = editing && i == app.selected_setting;

        // The season row is special: it picks which season's plan you're
        // editing, rather than being a slider.
        if *field == SettingField::Season {
            settings_season_row(lines, selected, edit_season, live_season);
            continue;
        }

        let marker = if selected { "\u{25b8} " } else { "  " };
        let name_style = if selected {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Rgb(230, 200, 120))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Rgb(150, 150, 160))
        };
        let bar_color = if selected {
            Color::Rgb(233, 150, 34)
        } else {
            Color::Rgb(120, 140, 90)
        };
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(Color::Rgb(233, 150, 34))),
            Span::styled(format!("{:<11}", field.label()), name_style),
            Span::raw(" "),
            Span::styled(slider_bar(field.frac(s), 8), Style::default().fg(bar_color)),
            Span::raw(" "),
            value(field.display(s)),
        ]));
    }

    // House bees are the derived remainder of the four forager roles: whatever
    // fraction of the colony isn't assigned outside stays in to receive forage.
    let house = s.house_frac();
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(
            format!("{:<11}", "House bees"),
            Style::default().fg(Color::Rgb(150, 150, 160)),
        ),
        Span::raw(" "),
        Span::styled(
            slider_bar(house, 8),
            Style::default().fg(Color::Rgb(90, 120, 140)),
        ),
        Span::raw(" "),
        value(format!("{:.0}%", house * 100.0)),
    ]));

    let hint = if editing {
        "\u{2191}\u{2193} pick  \u{2190}\u{2192} adjust  s/Esc done"
    } else {
        "press s to adjust settings"
    };
    lines.push(Line::from(Span::styled(
        hint,
        Style::default().fg(Color::Rgb(120, 120, 130)),
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The brood line reports the cells the comb actually draws, so a player
    /// who sits and counts hexagons across the frames arrives at the panel's
    /// number.
    ///
    /// This pins the *wiring* rather than the formatter: routing the line back
    /// through [`units::real_cells`] multiplies it by 12.5 and both assertions
    /// below fail. See [`units::brood_cells`] for the owner's ruling and for
    /// why the comb build-out figures on this same panel keep the multiplier.
    #[test]
    fn the_brood_line_counts_the_cells_the_comb_draws() {
        const EGGS: usize = 100;
        let mut app = App::new();
        {
            let hive = app.current_hive_mut();
            hive.clear_brood_for_test();
            assert!(
                hive.frames[0].cells.len() >= EGGS,
                "frame too small to seed"
            );
            for ci in 0..EGGS {
                hive.frames[0].cells[ci] = Cell::Egg { age: 0 };
            }
            hive.recount();
            assert_eq!(hive.counts.eggs, EGGS as u32, "seeding did not take");
        }

        let mut lines = Vec::new();
        stores_section(&mut lines, &app);
        let brood = lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .find(|l| l.contains("Brood"))
            .expect("the stores section draws a brood line");

        assert!(brood.contains("100 eggs"), "brood line read {brood:?}");
        assert!(
            !brood.contains("1,250"),
            "the 12.5x multiplier is back: {brood:?}"
        );
    }
}
