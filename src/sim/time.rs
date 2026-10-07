use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI};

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
/// Calendar granularity: a 12-month year at 4 days per month (a 48-day year).
/// Bloom windows are month-scoped, so regional flora can key off the real
/// month. One in-game day is roughly a real week, so a month ≈ four weeks.
pub const DAYS_PER_MONTH: u64 = 4;
pub const MONTHS_PER_YEAR: u64 = 12;
pub const DAYS_PER_YEAR: u64 = DAYS_PER_MONTH * MONTHS_PER_YEAR; // 48
/// A season is three months. Kept so existing per-season callers (role
/// settings, the drone-rearing curve, day-of-season display) keep working.
pub const DAYS_PER_SEASON: u64 = DAYS_PER_MONTH * 3; // 12
/// Calendar month the year (tick 0) begins on — September, the start of spring
/// in the southern hemisphere, so a new game opens on the spring build-up.
/// Chosen so seasons align to whole `DAYS_PER_SEASON` blocks from day 0.
pub const YEAR_START_MONTH: u64 = 8; // 0 = January … 8 = September

/// A new game opens with this many game-days of guaranteed fair weather so a
/// fresh colony can establish itself and the player can find their feet before
/// the first foul spell. While within this window only benign, forageable skies
/// (clear or cloudy) are rolled — never rain, snow, fog or storms.
pub const FAIR_WEATHER_DAYS: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    pub fn name(self) -> &'static str {
        match self {
            Season::Spring => "Spring",
            Season::Summer => "Summer",
            Season::Autumn => "Autumn",
            Season::Winter => "Winter",
        }
    }
}

/// A calendar month (January–December). Layered on top of the four seasons so
/// bloom windows and the annual temperature/day-length curves can be
/// month-scoped. `Season` is derived from the month.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Month {
    January,
    February,
    March,
    April,
    May,
    June,
    July,
    August,
    September,
    October,
    November,
    December,
}

impl Month {
    pub fn from_index(i: u64) -> Month {
        match i % 12 {
            0 => Month::January,
            1 => Month::February,
            2 => Month::March,
            3 => Month::April,
            4 => Month::May,
            5 => Month::June,
            6 => Month::July,
            7 => Month::August,
            8 => Month::September,
            9 => Month::October,
            10 => Month::November,
            _ => Month::December,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Month::January => "January",
            Month::February => "February",
            Month::March => "March",
            Month::April => "April",
            Month::May => "May",
            Month::June => "June",
            Month::July => "July",
            Month::August => "August",
            Month::September => "September",
            Month::October => "October",
            Month::November => "November",
            Month::December => "December",
        }
    }

    /// Three-letter abbreviation for compact displays (log stamps, HUD).
    pub fn short(self) -> &'static str {
        &self.name()[..3]
    }

    /// The season this month falls in (southern hemisphere).
    pub fn season(self) -> Season {
        match self {
            Month::December | Month::January | Month::February => Season::Summer,
            Month::March | Month::April | Month::May => Season::Autumn,
            Month::June | Month::July | Month::August => Season::Winter,
            Month::September | Month::October | Month::November => Season::Spring,
        }
    }

    /// Baseline mid-point temperature for the month (°C), reached at the middle
    /// of the month and interpolated smoothly between months across the year.
    /// A Tasmanian-lowland annual curve: warm Dec–Feb, cold Jun–Aug.
    pub fn base_temp(self) -> f32 {
        match self {
            Month::January => 27.0,
            Month::February => 26.0,
            Month::March => 22.0,
            Month::April => 16.0,
            Month::May => 11.0,
            Month::June => 5.0,
            Month::July => 2.0,
            Month::August => 4.0,
            Month::September => 9.0,
            Month::October => 14.0,
            Month::November => 19.0,
            Month::December => 24.0,
        }
    }

    /// Photoperiod: the fraction of the day that is daylight this month. Short
    /// winter days give foragers much less time (and range) than long summer
    /// days; peaks around the December/January solstice. Generous through the
    /// warm months so foragers can fit several round trips into a day.
    pub fn day_length(self) -> f32 {
        match self {
            Month::January => 0.80,
            Month::February => 0.74,
            Month::March => 0.62,
            Month::April => 0.52,
            Month::May => 0.42,
            Month::June => 0.35,
            Month::July => 0.34,
            Month::August => 0.40,
            Month::September => 0.50,
            Month::October => 0.62,
            Month::November => 0.72,
            Month::December => 0.80,
        }
    }
}

/// The simulation clock. A single monotonically increasing tick counter drives
/// day/night, seasons and everything derived from time.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Clock {
    pub tick: u64,
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock {
    pub fn new() -> Self {
        // Start a little after dawn so the first thing the player sees is daytime.
        Clock {
            tick: (TICKS_PER_DAY as f32 * 0.30) as u64,
        }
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
        self.month().season()
    }

    /// Day within the current year, 0..`DAYS_PER_YEAR`-1 (0 = the first day of
    /// the year-start month).
    pub fn day_of_year(&self) -> u64 {
        self.total_days() % DAYS_PER_YEAR
    }

    /// The calendar month. The year starts on `YEAR_START_MONTH`, so the
    /// month-of-year offset is added onto that start.
    pub fn month(&self) -> Month {
        let moy = self.day_of_year() / DAYS_PER_MONTH; // 0..11 from the year start
        Month::from_index((YEAR_START_MONTH + moy) % MONTHS_PER_YEAR)
    }

    /// Day within the current month, 0..`DAYS_PER_MONTH`-1.
    pub fn day_of_month(&self) -> u64 {
        self.day_of_year() % DAYS_PER_MONTH
    }

    /// Interpolate a per-month value smoothly across the year. Each month's
    /// value is anchored at the *middle* of that month and lerped to its
    /// neighbours, wrapping continuously across the December→January boundary,
    /// so temperature and day length glide rather than snapping each month.
    fn year_interp(&self, f: impl Fn(Month) -> f32) -> f32 {
        let doy = (self.tick as f32 / TICKS_PER_DAY as f32) % DAYS_PER_YEAR as f32;
        // Continuous calendar-month coordinate; subtract half a month so a
        // month's value is reached at its midpoint.
        let cmc = YEAR_START_MONTH as f32 + doy / DAYS_PER_MONTH as f32 - 0.5;
        let m0 = cmc.floor();
        let frac = cmc - m0;
        let a = f(Month::from_index((m0 as i64).rem_euclid(12) as u64));
        let b = f(Month::from_index((m0 as i64 + 1).rem_euclid(12) as u64));
        a + (b - a) * frac
    }

    /// The baseline outside temperature, interpolated smoothly through the
    /// year's monthly midpoints (see `year_interp`). Continuous across every
    /// month and the year wrap, so there's no overnight snap between months or
    /// seasons.
    pub fn blended_base_temp(&self) -> f32 {
        self.year_interp(Month::base_temp)
    }

    /// Fraction through the current day, 0.0 = midnight .. 1.0 = next midnight.
    pub fn time_of_day(&self) -> f32 {
        (self.tick % TICKS_PER_DAY) as f32 / TICKS_PER_DAY as f32
    }

    /// The daylight fraction (photoperiod) of the current day, interpolated
    /// smoothly through the year so days lengthen and shorten gradually.
    fn photoperiod(&self) -> f32 {
        self.year_interp(Month::day_length)
    }

    /// Fraction of the day-of-day at which the sun rises / sets right now.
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

    /// Where the sun stands on the compass, in radians clockwise from north.
    ///
    /// Tasmania is in the southern hemisphere, so the sun rises in the east
    /// (`+π/2`), crosses *north* at solar noon (`0`) and sets in the west
    /// (`-π/2`). A forager reads this angle off the sky and a dancer repeats it
    /// on the comb, measured from straight up (see [`Hive::dance`]), which is
    /// why the same dance means different things at nine in the morning and
    /// four in the afternoon.
    ///
    /// Through the night the sweep simply continues round the back of the
    /// compass; nothing dances in the dark, so the value is only ever a
    /// continuation rather than a claim about where the sun really is.
    pub fn sun_azimuth(&self) -> f32 {
        let t = self.time_of_day();
        let (sr, ss) = self.sun_times();
        let p = self.photoperiod();
        let phase = if t > sr && t < ss {
            (t - sr) / p
        } else {
            // Carry on round at the same rate through the dark hours.
            let night_len = (1.0 - p).max(1e-3);
            let into = if t >= ss { t - ss } else { t + (1.0 - ss) };
            1.0 + into / night_len
        };
        FRAC_PI_2 - phase * PI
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

/// A region's climate character, applied on top of the seasonal baseline. The
/// multipliers scale a season's weather-menu weights (so the wet west coast
/// rains more, the highlands see more snow, the east is sunnier), and
/// `temp_delta` shifts the local temperature. A [`Climate::default`] is the
/// neutral, temperate baseline. Kept as plain numbers so `time` need not know
/// about the island's regions (those live in `sim::tasmania`).
#[derive(Clone, Copy, Debug)]
pub struct Climate {
    /// °C added to the seasonal baseline temperature here.
    pub temp_delta: f32,
    /// Multiplier on rain/drizzle likelihood.
    pub wet: f32,
    /// Multiplier on windy likelihood.
    pub wind: f32,
    /// Multiplier on snow likelihood (cold uplands).
    pub snow: f32,
    /// Multiplier on clear-sky likelihood (sunny, dry regions).
    pub sun: f32,
}

impl Default for Climate {
    fn default() -> Self {
        Climate {
            temp_delta: 0.0,
            wet: 1.0,
            wind: 1.0,
            snow: 1.0,
            sun: 1.0,
        }
    }
}

/// Slowly-changing weather layered on top of the seasonal baseline.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Weather {
    pub sky: Sky,
    pub temp_offset: f32,
    /// The local region's steady temperature shift (from its [`Climate`]),
    /// folded into every temperature reading here.
    #[serde(default)]
    pub temp_delta: f32,
    next_change: u64,
}

impl Default for Weather {
    fn default() -> Self {
        Self::new()
    }
}

impl Weather {
    pub fn new() -> Self {
        Weather {
            sky: Sky::Clear,
            temp_offset: 0.0,
            temp_delta: 0.0,
            next_change: 0,
        }
    }

    pub fn update(&mut self, clock: &Clock, climate: &Climate, rng: &mut impl rand::Rng) {
        self.temp_delta = climate.temp_delta;
        if clock.tick < self.next_change {
            return;
        }
        let season = clock.season();
        // Each season draws from its own weighted menu of skies — except during
        // the opening fair-weather window, when only benign skies appear.
        let fair_start = clock.tick < FAIR_WEATHER_DAYS * TICKS_PER_DAY;
        let menu: &[(Sky, f32)] = if fair_start {
            &[(Sky::Clear, 0.7), (Sky::Cloudy, 0.3)]
        } else {
            match season {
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
            }
        };
        // Bend the season's menu toward the local region's character.
        let biased: Vec<(Sky, f32)> = menu
            .iter()
            .map(|&(sky, w)| {
                let f = match sky {
                    Sky::Rain | Sky::Drizzle | Sky::Thunderstorm => climate.wet,
                    Sky::Snow => climate.snow,
                    Sky::Windy => climate.wind,
                    Sky::Clear | Sky::Heatwave => climate.sun,
                    _ => 1.0,
                };
                (sky, w * f)
            })
            .collect();
        self.sky = weighted_pick(&biased, rng.random());
        self.temp_offset = rng.random_range(-3.0..3.0);
        self.next_change = clock.tick + rng.random_range(600..1800);
    }

    pub fn temperature(&self, clock: &Clock) -> f32 {
        let base = clock.blended_base_temp();
        let daily = clock.sun_elevation() * 6.0;
        base + daily + self.temp_delta + self.sky.temp_offset() + self.temp_offset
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
    fn opening_days_are_always_fair_then_can_turn_foul() {
        use rand::SeedableRng;
        use rand::rngs::StdRng;

        let climate = Climate::default();
        // Across the whole opening grace window and many seeds the sky must stay
        // benign (clear or cloudy) so a fresh colony can forage from day one.
        for seed in 0..64u64 {
            let mut rng: StdRng = StdRng::seed_from_u64(seed);
            let mut w = Weather::new();
            for tick in 0..FAIR_WEATHER_DAYS * TICKS_PER_DAY {
                w.update(&Clock { tick }, &climate, &mut rng);
                assert!(
                    matches!(w.sky, Sky::Clear | Sky::Cloudy),
                    "grace-period sky must be benign, got {:?} at tick {tick} (seed {seed})",
                    w.sky
                );
            }
        }

        // Once the grace window has passed, foul weather is possible again.
        // Sample an autumn day (rain-prone, well past the grace window) many
        // times; a fresh `Weather` re-rolls immediately (`next_change` == 0).
        let autumn = Clock {
            tick: 26 * TICKS_PER_DAY,
        };
        assert_eq!(autumn.season(), Season::Autumn);
        let mut rng: StdRng = StdRng::seed_from_u64(0);
        let foul_seen = (0..1000).any(|_| {
            let mut w = Weather::new();
            w.update(&autumn, &climate, &mut rng);
            !matches!(w.sky, Sky::Clear | Sky::Cloudy)
        });
        assert!(
            foul_seen,
            "foul weather should be possible after the grace window"
        );
    }

    #[test]
    fn monthly_base_temperature_is_smooth_and_anchored() {
        // A month's base temperature is reached at its midpoint; September (the
        // year-start month) sits at day-of-year 2.0.
        let sep_mid = Clock {
            tick: 2 * TICKS_PER_DAY,
        };
        assert_eq!(sep_mid.month(), Month::September);
        assert!(
            (sep_mid.blended_base_temp() - Month::September.base_temp()).abs() < 0.01,
            "mid-month should read the month's own baseline"
        );

        // No overnight snap at a month boundary (September→October, day 4)...
        let before = Clock {
            tick: 4 * TICKS_PER_DAY - 1,
        }
        .blended_base_temp();
        let after = Clock {
            tick: 4 * TICKS_PER_DAY + 1,
        }
        .blended_base_temp();
        assert!(
            (before - after).abs() < 0.1,
            "temperature must not jump at a month boundary ({before} vs {after})"
        );

        // ...nor across the year wrap (August→September, day 47→0).
        let wrap = DAYS_PER_YEAR * TICKS_PER_DAY;
        let pre = Clock { tick: wrap - 1 }.blended_base_temp();
        let post = Clock { tick: wrap + 1 }.blended_base_temp();
        assert!(
            (pre - post).abs() < 0.1,
            "temperature must not jump at the year wrap ({pre} vs {post})"
        );

        // The curve tracks the seasons: deep summer (January) is far warmer
        // than deep winter (July).
        let jan = Clock {
            tick: 18 * TICKS_PER_DAY,
        };
        let jul = Clock {
            tick: 42 * TICKS_PER_DAY,
        };
        assert_eq!(jan.month(), Month::January);
        assert_eq!(jul.month(), Month::July);
        assert!(
            jan.blended_base_temp() > jul.blended_base_temp() + 15.0,
            "January should be far warmer than July"
        );
    }

    #[test]
    fn calendar_maps_days_to_months_and_seasons() {
        // A fresh game opens on the spring build-up: September, day 1.
        let start = Clock::new();
        assert_eq!(start.month(), Month::September);
        assert_eq!(start.season(), Season::Spring);
        assert_eq!(start.day_of_month(), 0);

        // Each month is DAYS_PER_MONTH days; the year rolls Sep→…→Aug and the
        // derived season always agrees with the month's own season.
        for d in 0..DAYS_PER_YEAR {
            let c = Clock {
                tick: d * TICKS_PER_DAY + TICKS_PER_DAY / 2,
            };
            assert_eq!(
                c.season(),
                c.month().season(),
                "season() must agree with month().season() on day {d}"
            );
        }
        // Three months in (Sep+3) we reach December / summer.
        let dec = Clock {
            tick: 12 * TICKS_PER_DAY,
        };
        assert_eq!(dec.month(), Month::December);
        assert_eq!(dec.season(), Season::Summer);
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
    fn the_sun_crosses_north_at_noon_and_swings_east_to_west() {
        // Tasmania is in the southern hemisphere, so the midday sun stands in
        // the north. A dancing bee takes her bearings off this, so getting it
        // backwards would send every recruit the wrong way.
        let season = 1; // summer
        let noon = clock_at(season, 0.5);
        assert!(
            noon.sun_azimuth().abs() < 0.01,
            "the midday sun should stand due north: {}",
            noon.sun_azimuth()
        );

        let (sr, ss) = noon.sun_times();
        // The sweep carries on unwrapped through the night, so compare these as
        // compass directions rather than as raw angles.
        let wrap = |a: f32| (a + PI).rem_euclid(2.0 * PI) - PI;
        let dawn = wrap(clock_at(season, sr + 0.002).sun_azimuth());
        let dusk = wrap(clock_at(season, ss - 0.002).sun_azimuth());
        assert!(
            (dawn - FRAC_PI_2).abs() < 0.05,
            "it should rise in the east: {dawn}"
        );
        assert!(
            (dusk + FRAC_PI_2).abs() < 0.05,
            "and set in the west: {dusk}"
        );

        // It only ever moves one way round through the day. Ticks are coarse, so
        // judge by the clock's own notion of daylight rather than by the
        // fractional times, which can quantise back over the boundary.
        let mut last = f32::INFINITY;
        let mut seen = 0;
        for i in 0..=40 {
            let c = clock_at(season, sr + (ss - sr) * (i as f32 / 40.0));
            if c.light() <= 0.0 {
                continue;
            }
            let a = c.sun_azimuth();
            assert!(a <= last, "the sun went backwards: {a} after {last}");
            last = a;
            seen += 1;
        }
        assert!(seen > 30, "too little of the day was sampled: {seen}");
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
