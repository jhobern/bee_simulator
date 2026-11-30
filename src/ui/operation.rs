//! The operation dashboard: every colony the player owns, shown as what they
//! *believe* is in it rather than what is true.
//!
//! This is the heart of the fog-of-information design. The simulation knows the
//! real population, stores and brood of every hive; this screen deliberately
//! refuses to read them. It shows projections from the last time somebody
//! actually opened the lid ([`crate::sim::observation`]), dimmed as they go
//! stale, and flags concerns derived from those projections — so the flags can
//! be wrong, and a colony nobody has visited raises nothing at all.
//!
//! The one exception is the food column for a hive with a scale fitted, which
//! reads the truth directly. That contrast — one bright, exact figure in a row
//! of fading guesses — is what makes the sensor upgrades legible.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::app::App;
use crate::sim::observation::Concern;
use crate::sim::{TICKS_PER_DAY, scale};
use crate::units;

/// Colour for a reading, fading as confidence drops. A firm reading is white; a
/// worthless one is barely there.
fn confidence_style(confidence: f32) -> Style {
    let c = confidence.clamp(0.0, 1.0);
    let v = (90.0 + 140.0 * c) as u8;
    Style::default().fg(Color::Rgb(v, v, (v as f32 * 1.05).min(255.0) as u8))
}

fn concern_style(c: Concern) -> Style {
    let color = match c {
        Concern::Queenless | Concern::SuspectedQueenless => Color::Rgb(240, 90, 70),
        Concern::LowStores | Concern::BroodCold | Concern::BroodHot => Color::Rgb(240, 150, 60),
        Concern::PollenShort => Color::Rgb(232, 146, 40),
        Concern::Crowded | Concern::StorageFull | Concern::SwarmRisk => Color::Rgb(235, 190, 90),
        Concern::Unseen => Color::Rgb(130, 160, 220),
        Concern::Stale => Color::Rgb(140, 140, 150),
    };
    Style::default().fg(color)
}

/// Format a span of game-days as the beekeeper would say it.
fn ago(days: f32) -> String {
    if days < 1.0 {
        "today".to_string()
    } else if days < 2.0 {
        "yesterday".to_string()
    } else {
        format!("{}d ago", days.round() as i64)
    }
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::bordered().title(" Operation ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 3 || inner.width < 40 {
        return;
    }

    let now = app.clock.tick;
    let dim = Style::default().fg(Color::Rgb(130, 130, 140));
    let head = Style::default()
        .fg(Color::Rgb(180, 180, 195))
        .add_modifier(Modifier::BOLD);

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            " {:<18} {:>12} {:>15} {:>12} {:>9}  {}",
            "YARD / HIVE", "BEES (fr)", "STORES", "BROOD (fr)", "SEEN", "NOTES"
        ),
        head,
    )));

    let colonies = app.colonies();
    // Keep the cursor row on screen when the list is longer than the panel.
    let rows = inner.height.saturating_sub(2) as usize;
    let start = app.op_sel.saturating_sub(rows.saturating_sub(1));

    for (i, &(ai, hi)) in colonies.iter().enumerate().skip(start).take(rows) {
        let hive = &app.apiaries[ai].hives[hi];
        let obs = &hive.obs;
        let conf = obs.confidence(now);

        // The only truth on this screen, and only where an instrument reports
        // it: a scale weighs the stores, a counter watches the front door.
        let true_food = hive.counts.food() as f32;
        let food = obs.food_measured(now, true_food);
        let pop = obs.population_measured(now, hive.population() as f32);
        let brood = obs.brood(now);

        let name = format!("{} #{}", app.apiary_name(ai), hi + 1);
        let seen = obs
            .days_since(now)
            .map(ago)
            .unwrap_or_else(|| "never".to_string());

        let style = confidence_style(conf);
        // An instrument keeps reporting whatever the age of the last visit, so
        // its column stays bright while the rest of the row fades.
        let instrument = Style::default().fg(Color::Rgb(150, 220, 170));
        let food_style = if obs.scale { instrument } else { style };
        let pop_style = if obs.counter { instrument } else { style };

        // How long it could feed itself on what the beekeeper thinks it holds.
        // The single most actionable figure on the screen: it is what says
        // whether to drive out with syrup, and it is in days rather than units
        // so a nucleus and a production hive read on the same scale.
        let left = obs.days_of_food(now, true_food, hive.population() as f32);
        let days = match left {
            Some(d) => format!("{:.0}d", d),
            None => "?".to_string(),
        };
        let days_style = match left {
            Some(d) if d < 6.0 => Style::default().fg(Color::Rgb(240, 90, 70)),
            Some(d) if d < 12.0 => Style::default().fg(Color::Rgb(240, 150, 60)),
            Some(_) => style,
            None => dim,
        };

        let cursor = if i == app.op_sel { ">" } else { " " };
        let name_style = if i == app.op_sel {
            Style::default()
                .fg(Color::Rgb(250, 220, 130))
                .add_modifier(Modifier::BOLD)
        } else {
            style
        };

        let mut spans = vec![
            Span::styled(format!("{cursor}{name:<18}"), name_style),
            Span::styled(
                format!(
                    " {:>12}",
                    pop.label_with_unit(units::frames_of_bees_short, "fr")
                ),
                pop_style,
            ),
            Span::styled(
                format!(" {:>15}", food.label_with_unit(units::honey_kg_short, "kg")),
                food_style,
            ),
            Span::styled(format!(" {days:>6}"), days_style),
            Span::styled(
                format!(
                    " {:>12}",
                    brood.label_with_unit(units::frames_of_brood_short, "fr")
                ),
                style,
            ),
            Span::styled(format!(" {seen:>9}  "), dim),
        ];

        let concerns = obs.concerns(now, true_food, hive.population() as f32);
        for (n, c) in concerns.iter().take(2).enumerate() {
            if n > 0 {
                spans.push(Span::styled(", ", dim));
            }
            spans.push(Span::styled(c.label(), concern_style(*c)));
        }
        lines.push(Line::from(spans));
    }

    if colonies.len() > rows {
        lines.push(Line::from(Span::styled(
            format!(
                "  \u{2026} {} of {} colonies",
                rows.min(colonies.len()),
                colonies.len()
            ),
            dim,
        )));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

/// The cost line under the dashboard: what the colony under the cursor would
/// cost to go and look at, in working hours, and how much of the player's time
/// has gone into knowing things so far.
pub fn cost_line(app: &App) -> Line<'static> {
    let dim = Style::default().fg(Color::Rgb(130, 130, 140));
    let warn = Style::default().fg(Color::Rgb(240, 180, 90));
    let good = Style::default().fg(Color::Rgb(150, 220, 170));
    let bad = Style::default().fg(Color::Rgb(240, 90, 70));

    let mut spans = vec![
        Span::styled(" $", dim),
        Span::styled(format!("{}", app.wallet), warn),
    ];
    if app.arrears > 0 {
        spans.push(Span::styled(format!("  owing ${}", app.arrears), bad));
    }
    // The rates are the point of this line: levels say what you have, rates say
    // whether the operation is paying for itself.
    match app.rates() {
        Some((cash, honey, days)) => {
            spans.push(Span::styled("   ", dim));
            spans.push(Span::styled(
                format!("{cash:+.0}/day"),
                if cash >= 0.0 { good } else { bad },
            ));
            spans.push(Span::styled(
                format!(
                    "  stock {:+.1} kg/day  (over {days}d)",
                    scale::honey_kg(honey)
                ),
                dim,
            ));
        }
        None => spans.push(Span::styled("   \u{2014} rates pending", dim)),
    }
    spans.push(Span::styled(
        format!("   fees ${}/season", app.season_fees()),
        dim,
    ));
    spans.push(Span::styled(
        format!("   round {:.0} jars/day", app.retail_demand()),
        dim,
    ));

    let Some(&(ai, hi)) = app.colonies().get(app.op_sel) else {
        return Line::from(spans);
    };
    let travel = app.travel_ticks(ai);
    let total = app.inspect_cost(ai);
    let hours = |t: u64| t as f32 / TICKS_PER_DAY as f32 * 24.0;
    spans.push(Span::styled("   inspect ", dim));
    spans.push(Span::styled(
        format!("{} #{}", app.apiary_name(ai), hi + 1),
        warn,
    ));
    spans.push(Span::styled(format!(" {:.1}h", hours(total)), dim));
    if travel > 0 {
        spans.push(Span::styled(
            format!(" (+{:.1}h drive)", hours(travel)),
            dim,
        ));
    }
    Line::from(spans)
}
