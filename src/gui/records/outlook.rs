use super::*;
use crate::app::records::{RegionalForecast, SEASONAL_FORECAST_COST, SeasonalForecast};
use crate::sim::{
    Clock, Month,
    calendar::{FlowCalendar, RegionFlow},
    time::DAYS_PER_YEAR,
};

fn forage_number(value: f32) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if value.abs() < 0.001 {
        return format!("{value:.2e}");
    }
    let decimals = (2.0 - value.abs().log10().floor()).clamp(0.0, 5.0) as usize;
    if decimals == 0 {
        units::grouped(value.round() as i64)
    } else {
        format!("{value:.decimals$}")
    }
}

fn forage_range(low: f32, high: f32) -> String {
    if !low.is_finite() || !high.is_finite() || low < 0.0 || high < low {
        return "unknown".into();
    }
    let (a, b) = (forage_number(low), forage_number(high));
    // Rounded endpoints must not turn a nonzero range into a single value.
    if low != high && a == b {
        format!("{low}–{high}")
    } else {
        format!("{a}–{b}")
    }
}

fn bulletin_date(tick: u64) -> String {
    let clock = Clock { tick };
    let (hour, minute) = clock.hhmm();
    format!(
        "Year {} · {} {} {hour:02}:{minute:02}",
        clock.total_days() / DAYS_PER_YEAR + 1,
        clock.month().short(),
        clock.day_of_month() + 1
    )
}

fn bulletin_status(forecast: &SeasonalForecast, now: u64) -> &'static str {
    if now >= forecast.ends {
        "EXPIRED — historical bulletin"
    } else if now >= forecast.starts {
        "CURRENT bulletin"
    } else {
        "UPCOMING bulletin"
    }
}

fn seasonal_context(flow: &RegionFlow, month: Month) -> String {
    let previous = Month::from_index((month as u64 + 11) % 12);
    let peak = (0..12).map(|m| flow.total(m)).fold(0.0_f32, f32::max);
    let peaks = if peak > 0.0 {
        (0..12)
            .filter(|&m| flow.total(m) == peak)
            .map(|m| Month::from_index(m as u64).short())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        "none mapped".into()
    };
    format!(
        "Free calendar nectar potential: {} {} → {} {} units/site; annual peak: {peaks}.",
        previous.short(),
        forage_number(flow.total(previous as usize)),
        month.short(),
        forage_number(flow.total(month as usize)),
    )
}

fn region_ui(
    ui: &mut egui::Ui,
    region: &RegionalForecast,
    flow: &RegionFlow,
    month: Month,
) -> bool {
    if region.sites == 0 {
        ui.label("No mapped flowering sites — regional potential unavailable, not a zero-yield prediction.");
        return false;
    }
    ui.label(format!(
        "Nectar {} · pollen {} simulation forage units/site",
        forage_range(region.nectar_low, region.nectar_high),
        forage_range(region.pollen_low, region.pollen_high),
    ));
    ui.label(format!(
        "{} mapped sites · climate normals: mean {}, {:.0}% rainy days",
        units::grouped(region.sites as i64),
        units::fmt_temp_c(region.temperature),
        region.rain_fraction * 100.0,
    ));
    ui.label(seasonal_context(flow, month));
    let mut open = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("Leading flowers:");
        if region.flowers.is_empty() {
            ui.label("none listed for this month");
        }
        for flower in &region.flowers {
            open |= ui
                .link(flower.name())
                .on_hover_text(
                    "Open this region in the free flow calendar; find this flower's row.",
                )
                .clicked();
        }
    });
    open
}

impl GuiApp {
    pub(super) fn forecast_ui(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("Seasonal forecast", |ui| {
            let here = self.app.current_apiary().region();
            let mut open_region = None;
            if ui.button("Free flow calendar — selected yard").clicked() {
                open_region = Some(here);
            }
            let buy = ui.button(format!(
                "Buy next month's regional outlook (${SEASONAL_FORECAST_COST})"
            )).clicked();
            ui.label("One bulletin per purchase month, all regions. Public flora + climate normals only; not a prediction of actual weather, standing nectar or honey yield.");
            if buy || self.app.workforce.forecast.is_some() {
                let key = (self.app.world.seed, self.app.worldgen_count);
                if self.calendar.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.calendar = Some((key, FlowCalendar::build(&self.app.world)));
                }
            }
            if buy {
                self.app.buy_seasonal_forecast(
                    &self.calendar.as_ref().expect("built calendar").1,
                );
            }
            if let Some(forecast) = &self.app.workforce.forecast {
                let calendar = &self.calendar.as_ref().expect("built calendar").1;
                let month = Clock { tick: forecast.starts }.month();
                ui.strong(format!(
                    "{} outlook · {}",
                    month.name(),
                    bulletin_status(forecast, self.app.clock.tick)
                ));
                ui.label(format!("Purchased: {} · cost ${SEASONAL_FORECAST_COST}", bulletin_date(forecast.purchased)));
                ui.label(format!("Current date: {}", bulletin_date(self.app.clock.tick)));
                ui.label(format!("Valid from: {} · expires: {} (exclusive)", bulletin_date(forecast.starts), bulletin_date(forecast.ends)));
                ui.label("Dates use game days (four per month). Ranges describe broad regional forage potential per mapped flowering site, not monthly production, kilograms or harvestable stores. Calendar values below are public bloom ceilings before the bulletin's climate adjustment.");
                ui.separator();
                ui.strong(format!("Selected yard: {} · {}", self.app.apiary_name(self.app.sel_apiary), here.name()));
                if let Some(region) = forecast.regions.iter().find(|r| r.region == here) {
                    if region_ui(ui, region, calendar.region(here), month) {
                        open_region = Some(here);
                    }
                } else {
                    ui.label("This bulletin has no entry for the selected region.");
                }
                ui.collapsing("Compare other regions — public potential", |ui| {
                    ui.label("Per-site values allow comparison across differently sized regions. They do not describe your yard's reach, colony strength, travel costs or relocation profit.");
                    for region in forecast.regions.iter().filter(|r| r.region != here) {
                        ui.separator();
                        ui.strong(region.region.name());
                        if region_ui(ui, region, calendar.region(region.region), month) {
                            open_region = Some(region.region);
                        }
                    }
                });
            } else {
                ui.label("No purchased bulletin. The free flow calendar is available without buying.");
            }
            ui.separator();
            ui.label("Colony records are separate from this public outlook. No yard observations are included here; missing or stale records do not mean poor regional forage. Consult dated colony records below.");
            if let Some(region) = open_region {
                self.calendar_region = Some(region);
                self.calendar_open = true;
            }
        });
    }
}

#[cfg(test)]
mod tests;
