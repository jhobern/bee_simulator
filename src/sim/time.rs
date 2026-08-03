use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

use rand::RngExt;

/// Ticks per game-day. A day spans this many simulation ticks; day/night,
/// seasons and every tick-denominated rate below are derived from it.
///
/// Deliberately generous so that, at a given tick rate, the day/night and
/// seasonal clock passes at a relaxed pace while foragers — which move a fixed
/// distance *per tick* — still cover ground quickly enough to follow by eye.
/// All the tick-based biology (lifespans, brood stages) is sized against this,
/// so colony life per game-day is independent of the exact value.
pub const TICKS_PER_DAY: u64 = 2000;
pub const DAYS_PER_SEASON: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    pub fn from_index(i: u64) -> Season {
        match i % 4 {
            0 => Season::Spring,
            1 => Season::Summer,
            2 => Season::Autumn,
            _ => Season::Winter,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Season::Spring => "Spring",
            Season::Summer => "Summer",
            Season::Autumn => "Autumn",
            Season::Winter => "Winter",
        }
    }

    /// Baseline mid-point temperature for the season (°C).
    pub fn base_temp(self) -> f32 {
        match self {
            Season::Spring => 15.0,
            Season::Summer => 27.0,
            Season::Autumn => 13.0,
            Season::Winter => 2.0,
        }
    }

    /// How abundant flowers are this season (0..=1), used for resource regen.
    pub fn flower_factor(self) -> f32 {
        match self {
            Season::Spring => 1.0,
            Season::Summer => 0.85,
            Season::Autumn => 0.4,
            Season::Winter => 0.05,
        }
    }

    /// Photoperiod: the fraction of the day that is daylight this season. Short
    /// winter days give foragers much less time (and therefore range) than the
    /// long days of summer. Spring and summer run generously long so foragers
    /// can fit ~5 round trips into a day (fitting Tasmania's long summer light).
    pub fn day_length(self) -> f32 {
        match self {
            Season::Spring => 0.66,
            Season::Summer => 0.80,
            Season::Autumn => 0.46,
            Season::Winter => 0.34,
        }
    }
}

/// The simulation clock. A single monotonically increasing tick counter drives
/// day/night, seasons and everything derived from time.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Clock {
    pub tick: u64,
}

impl Clock {
    pub fn new() -> Self {
        // Start a little after dawn so the first thing the player sees is daytime.
        Clock { tick: (TICKS_PER_DAY as f32 * 0.30) as u64 }
    }

    pub fn advance(&mut self) {
        self.tick = self.tick.wrapping_add(1);
    }

    pub fn total_days(&self) -> u64 {
        self.tick / TICKS_PER_DAY
    }

    pub fn day_of_season(&self) -> u64 {
        self.total_days() % DAYS_PER_SEASON
    }

    pub fn season(&self) -> Season {
        Season::from_index(self.total_days() / DAYS_PER_SEASON)
    }

    /// The season's baseline temperature, but eased smoothly across season
    /// boundaries instead of snapping. Over the final day of a season the base
    /// slides a quarter of the way toward the next season's baseline; over the
    /// first day of the new season it keeps easing in from that same midpoint.
    /// The two halves meet exactly at the boundary (each at the midpoint), so
    /// the curve is continuous and there's a gentle two-day handover — e.g. a
    /// 27 °C summer into a 13 °C autumn reads ~23 °C on summer's last day and
    /// ~17 °C on autumn's first, rather than jumping 27 → 13 overnight.
    pub fn blended_base_temp(&self) -> f32 {
        let season_f = self.tick as f32 / (DAYS_PER_SEASON * TICKS_PER_DAY) as f32;
        let s = season_f.floor();
        let frac = season_f - s; // 0..1 through the current season
        let s_idx = s as i64;
        let cur = Season::from_index(s_idx.max(0) as u64).base_temp();
        let edge = 1.0 / DAYS_PER_SEASON as f32; // one day, as a fraction of a season
        if frac >= 1.0 - edge {
            // Final day: ease out toward the season that's about to begin.
            let local = (frac - (1.0 - edge)) / edge; // 0..1 across the last day
            let next = Season::from_index((s_idx + 1) as u64).base_temp();
            cur + (next - cur) * (local * 0.5)
        } else if frac < edge {
            // First day: keep easing in from the season that just ended.
            let local = frac / edge; // 0..1 across the first day
            let prev = Season::from_index((s_idx + 3) as u64).base_temp(); // (s - 1) mod 4
            cur + (prev - cur) * ((1.0 - local) * 0.5)
        } else {
            cur
        }
    }

    /// Fraction through the current day, 0.0 = midnight .. 1.0 = next midnight.
    pub fn time_of_day(&self) -> f32 {
        (self.tick % TICKS_PER_DAY) as f32 / TICKS_PER_DAY as f32
    }

    /// The daylight fraction (photoperiod) of the current day, from the season.
    fn photoperiod(&self) -> f32 {
        self.season().day_length()
    }

    /// Fraction of the day-of-day at which the sun rises / sets for this season.
    fn sun_times(&self) -> (f32, f32) {
        let half = self.photoperiod() * 0.5;
        (0.5 - half, 0.5 + half)
    }

    /// A smooth solar height in [-1, 1]: rises from 0 at sunrise to +1 at noon,
    /// back to 0 at sunset, then dips to -1 in the dead of night. The daylight
    /// portion is as long as the season's photoperiod, so nights are longer in
    /// winter.
    pub fn sun_elevation(&self) -> f32 {
        let t = self.time_of_day();
        let (sr, ss) = self.sun_times();
        let p = self.photoperiod();
        if t > sr && t < ss {
            let phase = (t - sr) / p; // 0..1 across daylight
            (PI * phase).sin()
        } else {
            // Position within the night (0 at dusk .. 1 at next dawn).
            let night_len = (1.0 - p).max(1e-3);
            let into = if t >= ss { t - ss } else { t + (1.0 - ss) };
            -(PI * (into / night_len)).sin()
        }
    }

    /// 0.0 at night .. 1.0 at noon. Ambient light level.
    pub fn light(&self) -> f32 {
        let t = self.time_of_day();
        let (sr, ss) = self.sun_times();
        if t > sr && t < ss {
            let phase = (t - sr) / self.photoperiod();
            (PI * phase).sin()
        } else {
            0.0
        }
    }

    /// Ticks of daylight remaining before dusk (0 once it is dark). Foragers use
    /// this to avoid setting out on trips they can't finish before nightfall.
    pub fn ticks_until_dusk(&self) -> f32 {
        let t = self.time_of_day();
        let (sr, ss) = self.sun_times();
        let usable = if t < sr {
            self.photoperiod() // a full day's light is still ahead
        } else {
            (ss - t).max(0.0)
        };
        usable * TICKS_PER_DAY as f32
    }

    pub fn is_day(&self) -> bool {
        self.light() > 0.0
    }

    /// Clock time as (hours, minutes).
    pub fn hhmm(&self) -> (u32, u32) {
        let mins = (self.time_of_day() * 24.0 * 60.0) as u32 % (24 * 60);
        (mins / 60, mins % 60)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sky {
    Clear,
    Cloudy,
    Drizzle,
    Rain,
    Snow,
    Fog,
    Windy,
    Thunderstorm,
    Heatwave,
}

/// How hard it is raining, from the foragers' point of view. Light rain (a
/// drizzle) lets bees already in the field shelter in place on their blossom
/// until it passes; heavy rain drives them home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RainKind {
    None,
    Light,
    Heavy,
}

impl Sky {
    pub fn name(self) -> &'static str {
        match self {
            Sky::Clear => "Clear",
            Sky::Cloudy => "Cloudy",
            Sky::Drizzle => "Drizzle",
            Sky::Rain => "Rain",
            Sky::Snow => "Snow",
            Sky::Fog => "Fog",
            Sky::Windy => "Windy",
            Sky::Thunderstorm => "Storm",
            Sky::Heatwave => "Heatwave",
        }
    }

    /// How the current sky rates as rain for the foragers. A drizzle is light
    /// (shelter in the field); steady rain, snow and storms are heavy (go home).
    pub fn rain_kind(self) -> RainKind {
        match self {
            Sky::Drizzle => RainKind::Light,
            Sky::Rain | Sky::Snow | Sky::Thunderstorm => RainKind::Heavy,
            _ => RainKind::None,
        }
    }

    /// Multiplier on how willing bees are to forage in this weather.
    pub fn forage_factor(self) -> f32 {
        match self {
            Sky::Clear => 1.0,
            Sky::Cloudy => 0.8,
            Sky::Heatwave => 0.9,
            Sky::Windy => 0.6,
            Sky::Drizzle => 0.55,
            Sky::Fog => 0.5,
            Sky::Rain => 0.2,
            Sky::Snow => 0.05,
            Sky::Thunderstorm => 0.0,
        }
    }

    /// Multiplier on flight speed — a stiff wind slows foragers down (and so
    /// shortens how far they can range in a day).
    pub fn flight_speed_factor(self) -> f32 {
        match self {
            Sky::Windy | Sky::Thunderstorm => 0.65,
            _ => 1.0,
        }
    }

    /// Multiplier on how far scouts will range — fog closes in visibility so
    /// bees don't wander as far looking for new forage.
    pub fn scout_range_factor(self) -> f32 {
        match self {
            Sky::Fog => 0.55,
            _ => 1.0,
        }
    }

    /// This weather's contribution to the outside temperature, in °C.
    fn temp_offset(self) -> f32 {
        match self {
            Sky::Clear => 0.0,
            Sky::Cloudy => -1.0,
            Sky::Drizzle => -1.0,
            Sky::Rain => -2.0,
            Sky::Snow => -4.0,
            Sky::Fog => -1.5,
            Sky::Windy => -1.5,
            Sky::Thunderstorm => -5.0,
            Sky::Heatwave => 9.0,
        }
    }
}

/// Slowly-changing weather layered on top of the seasonal baseline.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Weather {
    pub sky: Sky,
    pub temp_offset: f32,
    next_change: u64,
}

impl Weather {
    pub fn new() -> Self {
        Weather { sky: Sky::Clear, temp_offset: 0.0, next_change: 0 }
    }

    pub fn update(&mut self, clock: &Clock, rng: &mut impl rand::Rng) {
        if clock.tick < self.next_change {
            return;
        }
        let season = clock.season();
        // Each season draws from its own weighted menu of skies.
        let menu: &[(Sky, f32)] = match season {
            Season::Winter => &[
                (Sky::Clear, 0.35),
                (Sky::Cloudy, 0.20),
                (Sky::Snow, 0.20),
                (Sky::Fog, 0.15),
                (Sky::Windy, 0.10),
            ],
            Season::Summer => &[
                (Sky::Clear, 0.40),
                (Sky::Cloudy, 0.15),
                (Sky::Heatwave, 0.12),
                (Sky::Drizzle, 0.12),
                (Sky::Rain, 0.07),
                (Sky::Thunderstorm, 0.09),
                (Sky::Windy, 0.10),
            ],
            // Spring and autumn: mild and changeable, prone to fog.
            _ => &[
                (Sky::Clear, 0.36),
                (Sky::Cloudy, 0.20),
                (Sky::Drizzle, 0.16),
                (Sky::Rain, 0.09),
                (Sky::Fog, 0.14),
                (Sky::Windy, 0.12),
            ],
        };
        self.sky = weighted_pick(menu, rng.random());
        self.temp_offset = rng.random_range(-3.0..3.0);
        self.next_change = clock.tick + rng.random_range(600..1800);
    }

    pub fn temperature(&self, clock: &Clock) -> f32 {
        let base = clock.blended_base_temp();
        let daily = clock.sun_elevation() * 6.0;
        base + daily + self.sky.temp_offset() + self.temp_offset
    }
}

/// Pick a sky from a weighted menu given a roll in 0..1. Weights need not sum
/// to exactly 1; the final entry catches any remainder.
fn weighted_pick(menu: &[(Sky, f32)], roll: f32) -> Sky {
    let total: f32 = menu.iter().map(|(_, w)| w).sum();
    let mut acc = 0.0;
    let target = roll * total;
    for (sky, w) in menu {
        acc += w;
        if target < acc {
            return *sky;
        }
    }
    menu.last().map(|(s, _)| *s).unwrap_or(Sky::Clear)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Put the clock at a given season and fraction-through-the-day.
    fn clock_at(season_index: u64, frac: f32) -> Clock {
        let day = season_index * DAYS_PER_SEASON;
        let tick = day * TICKS_PER_DAY + (frac * TICKS_PER_DAY as f32) as u64;
        Clock { tick }
    }

    #[test]
    fn weather_effects_are_ordered_and_signed() {
        // Foraging willingness: calm skies beat foul ones; storms ground bees.
        assert!(Sky::Clear.forage_factor() > Sky::Cloudy.forage_factor());
        assert!(Sky::Cloudy.forage_factor() > Sky::Fog.forage_factor());
        assert!(Sky::Fog.forage_factor() > Sky::Rain.forage_factor());
        assert!(Sky::Rain.forage_factor() > Sky::Snow.forage_factor());
        assert_eq!(Sky::Thunderstorm.forage_factor(), 0.0);

        // Wind slows flight; other skies don't.
        assert!(Sky::Windy.flight_speed_factor() < 1.0);
        assert_eq!(Sky::Clear.flight_speed_factor(), 1.0);

        // Fog closes in scouting range; other skies don't.
        assert!(Sky::Fog.scout_range_factor() < 1.0);
        assert_eq!(Sky::Clear.scout_range_factor(), 1.0);

        // A heatwave is hotter than clear weather; snow is colder.
        let clock = clock_at(1, 0.5); // summer noon
        let mut w = Weather::new();
        let clear = w.temperature(&clock);
        w.sky = Sky::Heatwave;
        assert!(w.temperature(&clock) > clear, "heatwave should be hotter");
        w.sky = Sky::Snow;
        assert!(w.temperature(&clock) < clear, "snow should be colder");
    }

    #[test]
    fn season_base_temperature_eases_across_the_boundary() {
        let summer = Season::Summer.base_temp();
        let autumn = Season::Autumn.base_temp();
        let boundary = 2 * DAYS_PER_SEASON * TICKS_PER_DAY; // start of autumn

        // Deep inside a season we sit on its plain baseline.
        let deep_summer = Clock { tick: 15 * TICKS_PER_DAY };
        assert!(
            (deep_summer.blended_base_temp() - summer).abs() < 0.01,
            "mid-season should read the plain baseline"
        );

        // The last day of summer has already cooled toward autumn, but isn't
        // there yet.
        let last_summer_day = Clock { tick: boundary - TICKS_PER_DAY / 2 };
        let lb = last_summer_day.blended_base_temp();
        assert!(
            lb < summer && lb > autumn,
            "the last summer day should ease toward autumn: {lb}"
        );

        // No snap at the boundary: a tick either side is almost identical...
        let before = Clock { tick: boundary - 1 }.blended_base_temp();
        let after = Clock { tick: boundary + 1 }.blended_base_temp();
        assert!(
            (before - after).abs() < 0.1,
            "temperature must not jump at the boundary ({before} vs {after})"
        );

        // ...and the handover sits near the midpoint of the two seasons.
        let mid = (summer + autumn) / 2.0;
        assert!(
            (after - mid).abs() < 1.0,
            "the boundary should read near the season midpoint ({after})"
        );
    }

    #[test]
    fn weighted_pick_selects_within_the_menu() {
        let menu = [(Sky::Clear, 0.5), (Sky::Rain, 0.3), (Sky::Fog, 0.2)];
        assert_eq!(weighted_pick(&menu, 0.0), Sky::Clear);
        assert_eq!(weighted_pick(&menu, 0.6), Sky::Rain);
        assert_eq!(weighted_pick(&menu, 0.95), Sky::Fog);
        // A roll that rounds past the summed weight falls back to the last entry.
        assert_eq!(weighted_pick(&menu, 1.0), Sky::Fog);
    }

    #[test]
    fn nights_are_darker_and_days_longer_in_summer() {
        // Summer (index 1) has a longer photoperiod than winter (index 3).
        let summer = clock_at(1, 0.5); // noon
        let winter = clock_at(3, 0.5); // noon
        assert!(summer.season() == Season::Summer);
        assert!(winter.season() == Season::Winter);
        // Full daylight budget at dawn is larger in summer than winter.
        let summer_dawn = clock_at(1, 0.0);
        let winter_dawn = clock_at(3, 0.0);
        assert!(
            summer_dawn.ticks_until_dusk() > winter_dawn.ticks_until_dusk(),
            "summer should offer more foraging daylight than winter"
        );
    }

    #[test]
    fn light_is_zero_at_midnight_and_peaks_near_noon() {
        let midnight = clock_at(0, 0.0);
        assert_eq!(midnight.light(), 0.0);
        assert!(!midnight.is_day());
        let noon = clock_at(0, 0.5);
        assert!(noon.light() > 0.9);
        assert!(noon.is_day());
    }

    #[test]
    fn daylight_budget_shrinks_toward_dusk() {
        let season = 0; // Spring
        let morning = clock_at(season, 0.35);
        let afternoon = clock_at(season, 0.60);
        assert!(
            afternoon.ticks_until_dusk() < morning.ticks_until_dusk(),
            "daylight remaining must fall as the day progresses"
        );
        // After dusk there is no daylight left.
        let night = clock_at(season, 0.95);
        assert_eq!(night.ticks_until_dusk(), 0.0);
    }

    #[test]
    fn sun_elevation_is_continuous_across_dusk() {
        // Around sunset the elevation should pass smoothly through ~0 rather
        // than jump, so temperature and light don't snap.
        let season = 1;
        let ss = 0.5 + clock_at(season, 0.0).photoperiod() * 0.5;
        let just_before = clock_at(season, ss - 0.002).sun_elevation();
        let just_after = clock_at(season, ss + 0.002).sun_elevation();
        assert!(just_before.abs() < 0.1);
        assert!(just_after.abs() < 0.1);
    }
}
