//! The bee itself, drawn once and shared by every view that shows one.
//!
//! The forage scene, the apiary yard and the comb inside the hive all draw
//! bees, and for a long time each drew its own: a painted insect in the forage
//! scene, a two-tone dot in the yard, a coloured disc on the comb. The same
//! animal looking like three different things is the kind of seam that makes a
//! game feel assembled rather than made, so the art lives here and each view
//! supplies only what it alone knows — how its light falls, how big a bee is on
//! its stage, which way this one faces, and what it is carrying.
//!
//! The drawing is scale-aware rather than scale-free: legs, antennae and the
//! eye appear only once there are pixels to carry them. That is what lets the
//! same routine serve a bee eight pixels across on the comb and one the size of
//! a thumbnail in a zoomed forage scene.

use std::f32::consts::{PI, TAU};

use egui::{Color32, Painter, Pos2, Shape, Stroke, pos2, vec2};

/// A bee's own colours, before any light is put on them. The hive views colour
/// their bees by what the bee is *doing* — carrying pollen, carrying nectar,
/// dancing — so the body colour has to be the caller's to choose.
#[derive(Clone, Copy)]
pub struct Coat {
    /// Bands, and the overall read of the animal at a distance.
    pub band: Color32,
    /// The dark between the bands, and the sting end.
    pub dark: Color32,
    /// The thorax's fur.
    pub fuzz: Color32,
}

impl Coat {
    /// An ordinary worker: amber banded over near-black, with a fawn thorax.
    ///
    /// Started from a photograph of bees on comb, whose pale bands average a
    /// barely-saturated (198, 177, 157) — a honeybee is nothing like the yellow
    /// she is usually drawn in. Taken literally that was too far the other way:
    /// against dark wax she came out a grey-brown smudge. The thorax mattered
    /// more than the body here. It is a large share of the animal at the size
    /// the comb draws her, and a drab grey one greys out the whole bee however
    /// warm her abdomen is, so the fur was warmed along with the bands.
    pub const WORKER: Coat = Coat {
        band: Color32::from_rgb(238, 180, 72),
        dark: Color32::from_rgb(44, 30, 16),
        fuzz: Color32::from_rgb(212, 172, 108),
    };

    /// The same animal in a different jersey: keeps the worker's dark and fur
    /// but takes `band` for its body, so a view can colour-code by job without
    /// the bee stopping looking like a bee.
    pub fn banded(band: Color32) -> Coat {
        Coat {
            band,
            ..Coat::WORKER
        }
    }
}

/// Which of the three kinds of bee in a colony this is.
///
/// A hive holds one animal in three builds, and the differences are large
/// enough to see across a frame: Winston 1987 (*The Biology of the Honey Bee*,
/// ch. 2) gives a worker at roughly 12–15 mm, a drone at 15–17 mm and a queen
/// at 18–20 mm. The drone is the *stout* one — barely longer than his sisters
/// but much broader, with a blunt rounded abdomen and eyes so large they meet
/// over the top of his head — while the queen is the *long* one, her thorax a
/// worker's but her abdomen drawn out well past her wing tips. Colour tells
/// none of this apart in life, so the drawing uses shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Caste {
    #[default]
    Worker,
    Drone,
    Queen,
}

/// One caste's proportions, as plain multipliers of a worker's.
///
/// Kept as data hanging off [`Caste`] rather than as branches inside the
/// drawing: every step below reads the number it needs, so a caste is a row of
/// figures to check against an anatomy plate rather than a trail of special
/// cases to follow — and a later level-of-detail pass can pick a build without
/// touching the drawing at all.
#[derive(Clone, Copy, Debug)]
pub struct Build {
    /// Abdomen length, against a worker's.
    pub long: f32,
    /// Abdomen width, against a worker's.
    pub wide: f32,
    /// Thorax and head, against a worker's. The queen's are barely bigger than
    /// her daughters' — all of her extra size is abdomen — while a drone is a
    /// genuinely bulkier animal from the front end back.
    pub bulk: f32,
    /// How bluntly the abdomen ends: the exponent of the outline's profile. 2
    /// is a plain ellipse, which tapers to a point the way a worker's sting
    /// end does; higher is squarer, which is the drone's rounded, stingless
    /// tip.
    pub blunt: f32,
    /// Eye size, against a worker's.
    pub eye: f32,
    /// How far apart the eyes sit on top of the head, against a worker's. A
    /// drone's touch in the midline (Winston 1987 ch. 2), so his is small.
    pub eye_gap: f32,
}

impl Caste {
    /// This caste's proportions. See [`Build`] for what each means.
    pub const fn build(self) -> Build {
        match self {
            Caste::Worker => Build {
                long: 1.0,
                wide: 1.0,
                bulk: 1.0,
                blunt: 2.0,
                eye: 1.0,
                eye_gap: 1.0,
            },
            // ~16 mm against a worker's ~13.5, but much the stouter animal:
            // broad, parallel-sided, and ending in a blunt rounded tip because
            // he has no sting to taper to.
            Caste::Drone => Build {
                long: 1.15,
                wide: 1.3,
                bulk: 1.15,
                blunt: 3.2,
                // The one feature nobody mistakes: his eyes are vast and meet
                // across the top of his head.
                eye: 1.7,
                eye_gap: 0.45,
            },
            // ~19 mm against ~13.5, so about half again a worker overall.
            // Hers is all abdomen: the thorax is a worker's, and so are the
            // wings, which is why they cover her only two thirds of the way
            // down (see the folded wings below). Because the head and thorax
            // do not grow with her, the abdomen has to carry the whole of the
            // difference, and 1.73 of a worker's abdomen is what makes her
            // 1.5 of a worker nose to tip.
            Caste::Queen => Build {
                long: 1.73,
                wide: 1.02,
                bulk: 1.05,
                blunt: 2.0,
                eye: 1.0,
                eye_gap: 1.0,
            },
        }
    }
}

/// Where the viewer is standing relative to the bee, which decides what turning
/// it even means.
///
/// A bee seen from the side can only face left or right — turning it any other
/// way would stand it on its head. A bee seen from above can face anywhere, and
/// its legs and wings go out to both sides rather than hanging underneath. The
/// two views need different drawings, not a shared one with an angle on it, so
/// the choice is made explicit here.
#[derive(Clone, Copy)]
pub enum Pose {
    /// The forage scene and the apiary yard, where the bee is in the air and
    /// seen edge on. `dir` is -1 facing left, 1 facing right.
    Side { dir: f32 },
    /// The comb, looked down onto. `heading` is in radians, 0 facing right and
    /// increasing clockwise (screen axes, so down is positive).
    Top { heading: f32 },
}

/// Everything about one bee that the shared drawing cannot work out for itself.
///
/// Note there is deliberately nothing here for a backing disc or a shadow. Both
/// were tried: on pale wax a dark circle behind the bee reads as a grey plate,
/// and an offset shadow reads as a second blob following it around. A bee drawn
/// large enough to see is legible on its own.
pub struct Bee<'a> {
    /// The view's own light: given a surface colour and how square it is to the
    /// light (0 fully shaded, 1 face on), return what colour it should be. The
    /// forage scene passes its sun and haze through here; the flatter views
    /// pass something much simpler.
    pub lit: &'a dyn Fn(Color32, f32) -> Color32,
    /// Ambient brightness, 0..1. Only the wings use it directly — they are lit
    /// by the whole sky rather than by any one surface.
    pub light: f32,
    /// Which side the light comes from, -1..1, so the bee's near flank is
    /// brighter when it faces into it. Zero for views with no directional light.
    pub key_side: f32,
    /// How the bee is turned, and from where it is being seen.
    pub pose: Pose,
    /// The wing-beat clock, in whatever time base the view animates on. Views
    /// that freeze when the game is paused should pass a paused clock.
    pub beat: f32,
    /// How loaded the pollen baskets are, 0..1. Nothing is drawn below a trace.
    pub pollen: f32,
    /// What colour that load is. A forager is flower-constant for a trip, and
    /// her baskets come home the colour of whatever she worked — wattle's hot
    /// lemon, clover's frank brown, poppy's near-black slate. A beekeeper can
    /// stand at the entrance and name the flow from the loads going past, so
    /// the one thing the baskets must not be is a fixed orange.
    /// [`POLLEN_UNKNOWN`] is the fallback where the source isn't recorded.
    pub pollen_color: Color32,
    /// How hard the wings are working, 0..1. At zero they are folded flat back
    /// over the abdomen, which is how a bee walking on comb actually carries
    /// them; at one they blur through a full beat. Every bee in the hive used
    /// to fly on the spot, and a comb covered in beating wings shimmers.
    pub wing: f32,
    /// How fast she is walking, 0 (standing) to 1 (a brisk crawl). Drives the
    /// legs' gait. A bee whose legs never move does not read as a bee with legs
    /// — she reads as a bee with spikes, which is most of what made these look
    /// like a spider's. A loafing drone should pass 0 rather than march on the
    /// spot.
    pub walk: f32,
    /// Where she is in her step cycle, in radians. A walking animal's feet must
    /// keep up with the ground she covers, so this wants to come from *distance
    /// travelled* — one full cycle per stride — rather than from the clock.
    /// Driven off the clock instead, her legs paddle at a fixed rate while her
    /// body slides over the comb at whatever speed it happens to be going, and
    /// the whole animal reads as skating rather than walking.
    pub gait: f32,
    /// How far her proboscis is run out, 0 (folded away under her head) to 1
    /// (fully extended). This is what a bee working a cell is actually doing —
    /// feeding a larva, or taking a drop from another bee — and it reads as
    /// that at a glance while leaving the rest of her exactly like every other
    /// bee on the comb. Foreshortening or tilting her body to suggest the same
    /// thing looks like a deformed bee rather than a working one.
    pub tongue: f32,
    /// The bee's own colours.
    pub coat: Coat,
    /// Which caste she is, which is what sets her proportions. This is the one
    /// thing that actually tells a queen from her daughters, or a drone from
    /// his sisters, so it is what the comb uses to show them rather than a
    /// colour they do not have.
    pub caste: Caste,
}

/// The pollen colour to draw when nothing is known about where a load came
/// from: the everyday gold of mixed forage, which is what most of a frame of
/// bee bread actually is (see [`crate::pollen`]).
pub const POLLEN_UNKNOWN: Color32 = Color32::from_rgb(232, 168, 48);

/// Half the width of the drawn bee, in units of `s`. A bee drawn at scale `s`
/// occupies roughly a circle of this radius, which is how callers working in
/// "fit it in this much room" terms convert to a scale.
pub const REACH: f32 = 4.8;

/// How hard the abdomen's plate edges pack towards the tip. 1 would space them
/// evenly; a real abdomen telescopes, its plates broad at the waist and
/// progressively shorter towards the tip, where the last few bunch up.
const SQUEEZE: f32 = 1.7;

/// Where the `k`th of `bands` plate edges falls along the abdomen, 0 at the
/// waist and 1 at the tip. The gaps it leaves shrink all the way down, which is
/// what stops the banding reading as a drawn barcode.
fn band_at(k: i32, bands: i32) -> f32 {
    let q = k as f32 / bands as f32;
    1.0 - (1.0 - q).powf(SQUEEZE)
}

/// The abdomen's outline, as a fraction of its half-width, at a fraction `t`
/// of the way from its centre to either end.
///
/// `blunt` is the caste's profile exponent: at 2 this is an ellipse, tapering
/// to the point a worker's sting end makes, and higher values square the ends
/// off into the drone's blunt, stingless tip.
fn profile(t: f32, blunt: f32) -> f32 {
    (1.0 - t.abs().powf(blunt)).max(0.0).sqrt()
}

/// Half a worker's abdomen length, in body units.
const ABDOMEN_HALF: f32 = 3.15;
/// Where the abdomen's front sits — tucked just under the back of the thorax.
/// Every bit of a queen's extra length goes out behind this, never in front.
const ABDOMEN_FRONT: f32 = -1.25;
/// Where a folded wing is rooted, and how far back it reaches from there.
/// Neither grows with the bee's length: see the wing drawing below.
const WING_ROOT: f32 = 1.7;
const WING_HALF: f32 = 3.7;
/// Half the points in the abdomen's outline. Twenty points in all, which is
/// what the ellipse it replaced used, so tracing the profile instead of
/// stamping an oval costs the drawing nothing.
const ABDOMEN_STEPS: usize = 10;
/// How far the front of the head reaches ahead of the thorax, in body units:
/// the head's centre plus its own half-length. Only the tests need it spelled
/// out; the drawing places the head directly.
#[cfg(test)]
const HEAD_FRONT: f32 = -3.1 - 1.0;

/// How long a bee of this caste is drawn, nose to abdomen tip, in body units.
/// The figure the castes are judged on — a queen is about half again a
/// worker's length, a drone a little over a tenth longer and a good deal
/// broader (Winston 1987 ch. 2).
#[cfg(test)]
pub fn body_length(caste: Caste) -> f32 {
    let long = caste.build().long;
    ABDOMEN_FRONT + 2.0 * ABDOMEN_HALF * long - HEAD_FRONT
}

/// How far behind the thorax the sting ends, for a bee `long` times a worker's
/// length.
///
/// Only the tests need this spelled out — the drawing works in the abdomen's
/// own frame. It is built from the same constants the drawing uses rather than
/// repeating its arithmetic, so it cannot quietly agree with a stale copy.
#[cfg(test)]
fn abdomen_tip(long: f32) -> f32 {
    ABDOMEN_FRONT + 2.0 * ABDOMEN_HALF * long
}

/// How far behind the thorax the folded wings end. The same for every bee.
#[cfg(test)]
fn wing_tip() -> f32 {
    WING_ROOT + WING_HALF
}

/// The scale that fits a bee inside a circle of radius `r`.
pub fn scale_for(r: f32) -> f32 {
    r / REACH
}

/// Draw one bee centred on `p` at scale `s` (an ordinary worker is about
/// `8.8 * s` long).
pub fn draw(painter: &Painter, p: Pos2, s: f32, bee: &Bee) {
    let Bee {
        lit,
        light,
        key_side,
        pose,
        beat,
        pollen,
        pollen_color,
        wing,
        walk,
        gait,
        tongue,
        coat,
        caste,
    } = bee;
    let Build {
        long,
        wide,
        bulk,
        blunt,
        eye,
        eye_gap,
    } = caste.build();
    let s = s.max(0.35);
    // The animal below is built facing left, so one asked to face right is
    // built mirrored; a bee seen from above is never mirrored, only turned.
    let (dir, turn, top) = match pose {
        Pose::Side { dir } => (-dir, 0.0, false),
        Pose::Top { heading } => (-1.0, *heading, true),
    };
    let (sn, cs) = turn.sin_cos();
    // Body space to screen: x runs from sting to head, y hangs below. Mirror
    // first, then turn, then scale and place.
    // The queen's extra length is all in her abdomen, and all of it goes out
    // the *back*: her waist stays where a worker's is, tucked under the thorax.
    // Growing her from the centre instead pushes the front of the abdomen
    // forward into her own thorax and head, and she comes out hunched rather
    // than long. `ax` is the abdomen's centre, so holding the front still means
    // moving the centre back by the whole of the extra half-length.
    let ax = ABDOMEN_FRONT + ABDOMEN_HALF * long;
    let at = |x: f32, y: f32| {
        let x = x * dir;
        p + vec2(x * cs - y * sn, x * sn + y * cs) * s
    };
    // The near flank is the one turned toward the light.
    let n = (0.5 + 0.5 * key_side * dir).clamp(0.0, 1.0);
    let col = |c: Color32, k: f32| lit(c, (n * k).clamp(0.0, 1.0));

    let tilt = 0.18 * dir;
    let lean = tilt + turn;
    let head = at(-3.1, -0.3);
    let thorax = at(-1.2, -0.2);

    // Fore, mid and hind legs. Each pair points its own way, which is what
    // stops them reading as a spider's: a bee's forelegs reach *forward* (she
    // grooms her antennae with them), the midlegs brace out to the side, and
    // the hindlegs — the ones carrying pollen — sweep back past the abdomen.
    // An earlier version fanned all three the same way and ran them out to the
    // full body length, which made a symmetric radial star of long thin spikes:
    // unmistakably arachnid, and the reason these looked creepy. They are also
    // shorter now, and drawn in a softer brown than the body's dark, so they
    // read as legs tucked under a bee rather than as black wires.
    //
    // Drawn first, so the body covers all but the parts that hang clear of it.
    //
    // Seen from above a bee's legs go out to both sides, so the top view gets
    // both ranks; from the side the far rank is hidden behind the near one and
    // drawing it would only put feet in the air.
    if s > 1.0 {
        // Thin, and well short of the body's dark. Seen from above, a real bee
        // keeps nearly all of her legs tucked underneath her: in a photograph
        // of a working frame most of the crowd show no legs at all, and the
        // ones that do show a few fine dark hairs past the edge of the thorax.
        // Drawn thick and near-black they instead radiate like a crab's.
        let leg = Stroke::new(
            (0.26 * s).max(0.6),
            col(mix(coat.dark, coat.band, 0.38), 0.85),
        );
        let sides: &[f32] = if top { &[1.0, -1.0] } else { &[1.0] };
        // (root x, knee x, knee y, foot x, foot y) in body units.
        // The feet have to clear the body to be seen at all: the abdomen is two
        // units across and the thorax a shade more, so a foot at 2.5 is hidden
        // under her. These reach ~3.4 — a third less than the 4.8 they once
        // did, which is the full half-length of the animal and read as a
        // spider's span, but far enough out to show a leg.
        let pairs = [
            (-2.2, -2.8, 2.1, -3.2, 2.9),
            (-1.2, -1.4, 2.3, -1.1, 3.0),
            (-0.3, 0.8, 2.2, 1.8, 2.8),
        ];
        // The alternating tripod every insect walks on: fore and hind of one
        // side swing with the mid of the other, so three feet are always down.
        // Half a cycle apart is the whole trick — step them all together and
        // she rows rather than walks.
        let walk = walk.clamp(0.0, 1.0);
        let gait = *gait;
        for &side in sides {
            for (k, (rx, kx, ky, fx, fy)) in pairs.into_iter().enumerate() {
                let group = (k + usize::from(side < 0.0)) % 2;
                let ph = gait + group as f32 * PI;
                // Fore-and-aft swing, and a tuck inward while the foot is up.
                let swing = ph.sin() * 0.85 * walk;
                let lift = ph.cos().max(0.0) * 0.45 * walk;
                painter.add(Shape::line(
                    vec![
                        at(rx, 1.0 * side),
                        at(kx + swing * 0.45, (ky - lift * 0.5) * side),
                        at(fx + swing, (fy - lift) * side),
                    ],
                    leg,
                ));
            }
        }
    }

    // The proboscis, run out ahead of her head. A bee feeding a larva, taking
    // syrup from a cell or passing a drop to a nestmate does it with her
    // tongue, and at the size these are drawn it is the one part of her that
    // can show the work. Folded away it is simply not drawn.
    //
    // Drawn before the body, so its root disappears under her head rather than
    // being painted across her face.
    let tongue = tongue.clamp(0.0, 1.0);
    if tongue > 0.01 {
        // A worker's tongue is about half her body long when fully run out.
        painter.add(Shape::line(
            vec![at(-3.0, -0.1), at(-3.1 - 2.4 * tongue, -0.2)],
            Stroke::new((0.2 * s).max(0.5), col(mix(coat.dark, coat.band, 0.5), 0.8)),
        ));
    }

    // Wings: a few faint, overlapping ellipses sweeping through the arc they
    // beat over, so they blur rather than strobe. From above they beat out to
    // either side of the thorax; from the side the pair overlap into one.
    //
    // Only a bee that is *using* them beats them. A bee crawling over the comb
    // folds hers flat back along her abdomen, and those are drawn later, over
    // the body rather than under it, because that is where they lie.
    let wing = wing.clamp(0.0, 1.0);
    let sides: &[f32] = if top { &[1.0, -1.0] } else { &[1.0] };
    if wing > 0.01 {
        let flap = (beat * 26.0).sin();
        for &side in sides {
            for k in 0..3 {
                let sweep = -0.55 + 0.3 * k as f32 + flap * 0.28 * wing;
                let a = (70.0 - 16.0 * k as f32) * light.max(0.45) * wing;
                let bx = -1.2 + 0.2 + 2.1 * sweep.cos();
                let by = (-1.4 - 1.4 * sweep.sin().abs()) * side;
                ellipse(
                    painter,
                    at(bx, by),
                    3.2 * s,
                    1.0 * s,
                    (sweep - 0.35) * side * dir + turn,
                    Color32::from_rgba_unmultiplied(234, 242, 255, a as u8),
                );
            }
        }
    }

    // Abdomen: a tapering oval with its dark bands, lit down the near side.
    //
    // The oval is drawn rotated by `lean`, which carries the body's 0.18 rad
    // tilt, while `at` only mirrors and turns. So anything that has to line up
    // with the oval — the bands, the dark tip — must be placed in the oval's
    // own frame rather than in plain body coordinates, or it sits on an axis
    // 0.18 rad off the one it is drawn against. Over a 3.15-unit half-length
    // that is more than half a unit of drift at the tip, which is exactly how
    // far the last bands used to hang out past her side.
    //
    // `on` maps a point given as (along the abdomen axis, across it), both in
    // body units measured from the abdomen's centre.
    let half_long = ABDOMEN_HALF * long;
    let half_wide = 1.88 * wide;
    let (ts, tc) = 0.18f32.sin_cos();
    let on = |u: f32, v: f32| at(ax + u * tc - v * ts, 0.5 + u * ts + v * tc);
    // Half the abdomen's width at a fraction `t` of the way along it.
    let across = |t: f32| half_wide * profile(t, blunt);

    // The abdomen itself, traced from that same outline rather than drawn as an
    // ellipse, so the banding and the dark tip sit on the body they are meant
    // to divide however blunt it is.
    {
        let mut path = Vec::with_capacity(2 * ABDOMEN_STEPS);
        for k in 0..=ABDOMEN_STEPS {
            let t = -1.0 + 2.0 * k as f32 / ABDOMEN_STEPS as f32;
            path.push(on(t * half_long, -across(t)));
        }
        for k in (1..ABDOMEN_STEPS).rev() {
            let t = -1.0 + 2.0 * k as f32 / ABDOMEN_STEPS as f32;
            path.push(on(t * half_long, across(t)));
        }
        painter.add(Shape::convex_polygon(
            path,
            col(coat.band, 1.0),
            Stroke::NONE,
        ));
    }
    // The bands sit clear of the thorax, which would otherwise bury the first.
    // A small bee gets two rather than three: below a few pixels across, a
    // third dark stripe stops reading as a stripe and just drains the colour
    // out of the abdomen — and on the comb that colour is carrying the bee's
    // job, so it is the last thing that can be allowed to go muddy.
    // A worker gets five; a queen's longer abdomen gets a few more so the rings
    // stay fine and close rather than stretching into broad stripes. They are
    // not multiplied by her full length — a real queen is not a longer wasp,
    // and spacing them out is as wrong as spreading five across her.
    let bands = if s > 1.9 {
        5
    } else if s > 1.1 {
        4
    } else {
        2
    };
    let bands = (bands as f32 * (0.55 + 0.45 * long)).round() as i32;
    // The dark has to stay a *minority* of the abdomen. Bands as thick as the
    // gaps between them make a zebra, and a zebra on wax reads as a wasp; on a
    // real worker each dark band is perhaps a third of its segment. They are
    // also graded darker towards the tip, which is what gives a bee's abdomen
    // its gradient rather than a flat field of stripes.
    //
    // A queen's are softer again. Hers is the smooth amber back the eye is
    // meant to pick out of a frame of hard-striped daughters, so the same dark
    // at the same strength over a body half again as long turns her into the
    // boldest zebra on the comb — the opposite of what she should look like.
    // The softening has to be a *mix toward her own colour*, not a dimmer
    // light: `col` darkens toward the unlit ring, so turning it down makes a
    // band blacker rather than fainter.
    let band_col = mix(coat.dark, coat.band, 0.52 * (long - 1.0).clamp(0.0, 1.0));
    // A real abdomen's segments *telescope*: the plates are broad at the waist
    // and get progressively shorter towards the tip, where the last few bunch
    // up. Spaced evenly instead they read as a drawn barcode — a row of
    // identical parallel rules down a cone — and that is exactly the mechanical
    // look that gave the queen away as drawn rather than grown, since her extra
    // length multiplies the error.
    //
    // Each band also bows back towards the tip rather than cutting straight
    // across. A segment edge on a rounded body is an arc, and straight chords
    // are the other half of the barcode look.
    const BOW: f32 = 0.30;
    for k in 0..bands {
        let q = k as f32 / bands as f32;
        let f = -0.42 + 1.62 * band_at(k, bands);
        let u = f * 2.2 * long;
        // Follow the abdomen's own outline rather than a straight taper, which
        // overshoots towards the ends and gives her whiskers.
        let hw = across((u / half_long).clamp(-1.0, 1.0));
        // The local gap to the next band, which now varies down the body — so
        // the line has to thin towards the tip with the plates it divides,
        // rather than keeping one width and crowding into a dark smudge there.
        let pitch = 1.62 * SQUEEZE * (1.0 - q).powf(SQUEEZE - 1.0) / bands as f32 * 2.2 * long;
        let grade = 0.55 + 0.45 * (f + 0.42) / 1.62;
        // A real abdomen's plate edges are not all marked alike. The first, up
        // under the thorax, is barely drawn; the middle ones carry most of the
        // banding; the last few fade as they run into the dark tip. Giving them
        // all one width and one strength is the other half of what makes drawn
        // bands look stamped on — telescoping them but keeping every line
        // identical still reads as a machined comb rather than an animal.
        let hump = {
            let m = (q - 0.55) / 0.78;
            (1.0 - 0.75 * m * m).clamp(0.3, 1.0)
        };
        let width = (pitch * 0.34 * hump * s).max(0.4);
        let paint = col(mix(band_col, coat.band, 1.0 - hump), 0.5 + 0.3 * grade);
        // Drawn as a short arc: a handful of points bowed towards the tip.
        let arc: Vec<Pos2> = (0..=4)
            .map(|i| {
                let t = -1.0 + i as f32 * 0.5;
                on(u + BOW * 2.2 * long / bands as f32 * (1.0 - t * t), hw * t)
            })
            .collect();
        painter.add(Shape::line(arc, Stroke::new(width, paint)));
    }
    // The dark end of the abdomen. It is built as a wedge cut from the
    // abdomen's own outline rather than as an ellipse laid on top of it,
    // because an ellipse small enough not to overhang the taper is also too
    // small to reach the edges — it floats in the middle of the tip as a
    // separate black bean, and from above that bean was the first thing the eye
    // found on every bee. Because it follows that outline it ends in the
    // worker's point or the drone's blunt stingless curve without being told.
    {
        let tip = col(coat.dark, 0.7);
        let steps = 8;
        // The dark tip is a *fixed length of bee*, not a fixed fraction of the
        // abdomen. As a fraction it grows with the queen, and 42% of an abdomen
        // half again as long is a black cap covering most of her — she comes
        // out looking dipped in tar rather than long. Holding it to the worker's
        // 1.3 units keeps it the neat dark point it is meant to be, and on the
        // queen it becomes the small tapered tip the reference photographs show.
        let start = 1.0 - (0.42 * ABDOMEN_HALF / half_long).min(0.42);
        let mut path = Vec::with_capacity(2 * steps + 2);
        for k in 0..=steps {
            let t = start + (1.0 - start) * k as f32 / steps as f32;
            path.push(on(t * half_long, -across(t)));
        }
        for k in (0..=steps).rev() {
            let t = start + (1.0 - start) * k as f32 / steps as f32;
            path.push(on(t * half_long, across(t)));
        }
        painter.add(Shape::convex_polygon(path, tip, Stroke::NONE));
    }

    // Folded wings lie *on* the abdomen, not under it, so they are drawn after
    // it: a pair of long translucent slivers angled slightly apart, reaching
    // back past the sting the way a resting bee's do.
    //
    // They have to be *faint*, and they have to keep off the midline. An
    // earlier pair were a third opaque and wide enough that, seen from above,
    // the two of them overlapped down the centre of the abdomen — so the
    // banding underneath was washed with near-white twice over and every bee on
    // the comb came out a flat grey. At comb size a bee is a few pixels long
    // and her amber is the only thing identifying her as a bee at all, so the
    // wash is also eased in with scale: barely there on the comb, properly
    // visible once she is drawn big enough for a wing to be worth seeing.
    let rest = 1.0 - wing;
    if rest > 0.01 {
        let show = 0.5 + 0.5 * ((s - 1.0) / 2.0).clamp(0.0, 1.0);
        let a = (78.0 * rest * show * light.max(0.5)) as u8;
        // Warm rather than blue-white, and not even neutral: a real wing over a
        // gold abdomen tints it, it does not bleach it. A cold or a plain white
        // pane at this opacity drains the amber out of the body underneath and
        // leaves a cream insect with grey petals on its back.
        let pane = Color32::from_rgba_unmultiplied(238, 230, 206, a);
        // A wing reads by its *edge*, not by its wash. Giving the costal margin
        // its own darker line lets the pane stay thin enough to see the banding
        // through, which is how a real resting bee looks: the stripes show
        // straight through the wing lying over them.
        let rib = Color32::from_rgba_unmultiplied(118, 112, 104, (a as f32 * 1.5) as u8);
        // Seen from the side the pair overlap into one; from above they splay.
        let splay: &[f32] = if top { &[1.0, -1.0] } else { &[1.0] };
        for &side in splay {
            // Seen from above the pair have to leave a strip of her own colour
            // showing down the middle. A real resting bee does the same — the
            // gold of the abdomen runs between the two folded wings — and
            // without it the wash covers everything but a hairline and she
            // comes out cream, with the banding only readable at the tip.
            let off = if top { 1.18 * side } else { -0.5 };
            let skew = if top { 0.11 * side * dir } else { 0.0 };
            // Rooted at the back of the thorax and reaching past the sting,
            // the way a folded wing actually lies.
            //
            // A queen's wings are an ordinary worker's wings — they are not
            // scaled up with her, and that is precisely what gives her away.
            // On a worker they just cover the abdomen; on the queen the same
            // pair reach barely two thirds of the way down hers and the rest of
            // her trails out behind them, bare. It is the single clearest mark
            // of a queen on a frame of brood, so the wing must stay the one
            // part of her that a longer body does not lengthen.
            let c = at(WING_ROOT, off);
            let half = WING_HALF * s;
            ellipse(painter, c, half, 0.66 * s, lean + skew, pane);
            if s > 0.9 {
                let ang = lean + skew;
                let along = vec2(ang.cos(), ang.sin()) * half * 0.94;
                let out = vec2(-ang.sin(), ang.cos()) * 0.34 * s * side * dir;
                painter.line_segment(
                    [c - along + out, c + along * 0.85 + out],
                    Stroke::new((0.26 * s).max(0.5), rib),
                );
            }
        }
    }

    // Thorax: furry, so a soft halo around a paler core. On a real worker this
    // is the one part that is not amber at all — it is a dome of grey-fawn pile,
    // noticeably lighter than the abdomen and with no hard edge to it.
    //
    // It used to be a dark core with a small bright disc set high on it, which
    // at any size above a few pixels caught the eye as a ring with a stud in
    // the middle: the bee looked bolted to the comb. A single soft core with
    // the halo doing the shading reads as fur.
    // A drone is the bulkier animal from the front end back, not merely a
    // worker with a fat abdomen, so the thorax carries his `bulk` too.
    let fuzz = col(coat.fuzz, 1.0);
    painter.circle_filled(
        thorax,
        2.15 * bulk * s,
        Color32::from_rgba_unmultiplied(fuzz.r(), fuzz.g(), fuzz.b(), 120),
    );
    painter.circle_filled(
        thorax,
        1.78 * bulk * s,
        col(mix(coat.fuzz, coat.dark, 0.18), 1.0),
    );
    // At any size worth looking at, a ring of short pile around the rim. A
    // worker's thorax is the furriest part of her and the one place the
    // silhouette should *not* have a clean edge; a hard-edged disc reads as a
    // bead threaded onto her, however well its colour is judged.
    if s > 2.0 {
        let fur = col(coat.fuzz, 1.0);
        let pile = Stroke::new(
            (0.1 * s).max(0.5),
            Color32::from_rgba_unmultiplied(fur.r(), fur.g(), fur.b(), 120),
        );
        for k in 0..30 {
            let a = k as f32 * TAU / 30.0 + 0.2;
            // Even spokes of even length read as a cogwheel, which is worse
            // than the clean disc they were meant to break up. Rattling the
            // length makes the rim ragged, which is what fur is.
            let ragged = 0.42 + 0.58 * ((k * 7 % 5) as f32 / 4.0);
            let (ps, pc) = a.sin_cos();
            // Skip the arc the head covers, where pile would only fringe the face.
            if pc * dir < -0.72 {
                continue;
            }
            let d = vec2(pc, ps);
            painter.line_segment(
                [
                    thorax + d * 1.68 * bulk * s,
                    thorax + d * (1.68 * bulk + 0.5 * ragged) * s,
                ],
                pile,
            );
        }
    }

    // Head, with its compound eyes and a pair of antennae. The head is lifted a
    // little toward the fur so that the eyes — darker than anything else on the
    // animal — have something to be dark against; a dark eye on a dark head is
    // just one black ball. From above both eyes show, one either side.
    // The head is a touch wider than it is long, like a real one seen from
    // overhead, rather than a ball.
    ellipse(
        painter,
        head,
        1.0 * bulk * s,
        1.18 * bulk * s,
        lean,
        col(mix(coat.dark, coat.fuzz, 0.3), 0.85),
    );
    if s > 0.8 {
        // Dark brown rather than black: a compound eye is the largest
        // feature on her face, and at full black it is a hole in the drawing.
        let eye_col = col(Color32::from_rgb(38, 28, 22), 0.4);
        for &side in sides {
            // Side on, one eye fills most of the visible head; from above the
            // pair sit either side of it.
            //
            // Seen from above they have to stay *small*. A bee's eyes wrap the
            // sides of her head, so from directly overhead you see two dark
            // rims and a band of face between them — drawn at the size the
            // side view needs, the two of them merged into one black oval
            // broader than the head itself, and every bee on the comb led with
            // a blob bigger than her own thorax.
            // A drone's are the largest feature on him by a wide margin, and
            // they *meet* over the top of his head (Winston 1987 ch. 2): his
            // sit bigger and far closer to the midline, so from above the pair
            // read as one dark helmet rather than two rims with a band of face
            // between them.
            let y = if top {
                -0.3 + 0.62 * eye_gap * side
            } else {
                -0.45
            };
            let (w, h) = if top { (0.46, 0.78) } else { (0.85, 1.0) };
            ellipse(
                painter,
                at(-3.2, y),
                w * eye * bulk * s,
                h * eye * bulk * s,
                lean,
                eye_col,
            );
        }
    }
    if s > 2.5 && !top {
        painter.circle_filled(
            at(-3.6, -0.9),
            0.22 * s,
            Color32::from_rgba_unmultiplied(255, 255, 255, 90),
        );
    }
    if s > 1.0 {
        let ant = Stroke::new((0.3 * s).max(0.7), col(coat.dark, 0.9));
        for k in 0..2 {
            let (root, bend, tip) = if top {
                // From above the pair splay out either side of the head.
                let side = 1.0 - 2.0 * k as f32;
                (
                    at(-3.6, 0.3 * side),
                    at(-4.7, 1.1 * side),
                    at(-5.6, 2.1 * side),
                )
            } else {
                // Side on, both sweep forward and up, one just above the other.
                let o = k as f32;
                (
                    at(-3.6, -1.2),
                    at(-4.6, -2.1 + 0.5 * o),
                    at(-5.7, -2.0 + 1.1 * o),
                )
            };
            painter.add(Shape::line(vec![root, bend, tip], ant));
        }
    }

    // Pollen rides in the baskets on the hind legs, so it shows as a pair of
    // lumps slung under the back of the thorax rather than as a load carried
    // anywhere else on the animal.
    if *pollen > 0.05 {
        let r = (0.45 + 0.75 * pollen) * s;
        // The load's own colour, which is the flower's: see `pollen_color`.
        let basket = *pollen_color;
        // Side on the two baskets overlap, one behind the other; from above
        // they sit out on either side.
        if top {
            ellipse(painter, at(0.3, 2.4), r * 1.3, r, lean, col(basket, 1.0));
            ellipse(painter, at(0.3, -2.4), r * 1.3, r, lean, col(basket, 0.8));
        } else {
            ellipse(painter, at(-0.2, 2.3), r * 1.3, r, lean, col(basket, 1.0));
            ellipse(painter, at(0.9, 2.6), r * 1.3, r, lean, col(basket, 0.65));
        }
    }
}

/// Blend two colours, `t` of the way from `a` to `b`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// An axis-aligned ellipse turned by `angle`, as a filled polygon.
fn ellipse(painter: &Painter, c: Pos2, rx: f32, ry: f32, angle: f32, fill: Color32) {
    let (sin, cos) = angle.sin_cos();
    let pts: Vec<Pos2> = (0..20)
        .map(|i| {
            let t = i as f32 / 20.0 * std::f32::consts::TAU;
            let (x, y) = (rx * t.cos(), ry * t.sin());
            pos2(c.x + x * cos - y * sin, c.y + x * sin + y * cos)
        })
        .collect();
    painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;

    /// A real abdomen's plates telescope: broad at the waist, progressively
    /// shorter towards the tip. Spaced evenly they read as a drawn barcode, and
    /// the queen's extra length multiplies the error.
    #[test]
    fn abdomen_plates_get_shorter_towards_the_tip() {
        for bands in [4, 5, 7, 9] {
            let edges: Vec<f32> = (0..=bands).map(|k| band_at(k, bands)).collect();
            assert!((edges[0]).abs() < 1e-6, "banding should start at the waist");
            assert!(
                (edges[bands as usize] - 1.0).abs() < 1e-6,
                "and finish at the tip"
            );
            let gaps: Vec<f32> = edges.windows(2).map(|w| w[1] - w[0]).collect();
            for pair in gaps.windows(2) {
                assert!(
                    pair[1] < pair[0],
                    "with {bands} bands a plate of {} is followed by a longer {}",
                    pair[0],
                    pair[1]
                );
            }
            // And the compression has to be worth seeing, not a rounding error.
            assert!(
                gaps[0] > gaps[gaps.len() - 1] * 2.0,
                "with {bands} bands the first plate {} is barely longer than the last {}",
                gaps[0],
                gaps[gaps.len() - 1]
            );
        }
    }

    /// The one thing that tells a queen from her daughters on a frame of brood:
    /// her wings are an ordinary worker's, so they cover a worker's abdomen but
    /// leave most of the back half of hers bare behind them.
    #[test]
    fn a_queens_abdomen_trails_well_past_her_wings() {
        assert!(
            abdomen_tip(1.0) < wing_tip(),
            "a worker's folded wings should cover her abdomen"
        );
        let queen = abdomen_tip(Caste::Queen.build().long);
        assert!(
            queen > wing_tip() + 2.0,
            "a queen's abdomen should trail well past her wing tips, \
             but ends at {queen} against wings reaching {}",
            wing_tip()
        );
    }

    /// Her extra length is all behind her: growing her from the abdomen's centre
    /// drives its front forward through her own thorax and head.
    #[test]
    fn length_is_added_behind_the_waist_not_in_front_of_it() {
        for long in [1.0f32, 1.5, 1.9, 2.4] {
            let centre = ABDOMEN_FRONT + ABDOMEN_HALF * long;
            let front = centre - ABDOMEN_HALF * long;
            assert!(
                (front - ABDOMEN_FRONT).abs() < 1e-5,
                "at long {long} the waist moved to {front}"
            );
        }
    }

    /// Winston 1987 ch. 2: a queen is about 18-20 mm against a worker's 12-15,
    /// so roughly half again her daughters' length. The drawing adds all of it
    /// behind the waist, so the drawn nose-to-tip figure carries the ratio.
    #[test]
    fn a_queen_is_about_half_again_a_workers_length() {
        let ratio = body_length(Caste::Queen) / body_length(Caste::Worker);
        assert!(
            (ratio - 1.5).abs() <= 0.1,
            "a queen drawn {ratio} times a worker's length"
        );
    }

    /// A drone is the stout one, not the small one: a touch longer than a
    /// worker and markedly broader (Winston 1987 ch. 2). The old drawing made
    /// him *shorter* than his sisters, which is simply wrong.
    #[test]
    fn a_drone_is_longer_and_broader_than_a_worker() {
        let worker = Caste::Worker.build();
        let drone = Caste::Drone.build();
        assert!(
            body_length(Caste::Drone) > body_length(Caste::Worker),
            "a drone should out-measure a worker"
        );
        assert!(
            drone.wide > worker.wide * 1.2,
            "and be the broader animal, at {} against {}",
            drone.wide,
            worker.wide
        );
        // His abdomen ends bluntly because there is no sting to taper to.
        assert!(
            drone.blunt > worker.blunt,
            "a drone's tip should be blunter than a worker's"
        );
        // And his eyes meet over the top of his head.
        assert!(drone.eye > worker.eye && drone.eye_gap < worker.eye_gap * 0.6);
    }

    /// The queen is long, not large: her thorax, head and wings are an ordinary
    /// worker's, which is exactly why her abdomen shows behind them.
    #[test]
    fn a_queens_bulk_is_a_workers() {
        let queen = Caste::Queen.build();
        assert!(
            (queen.bulk - 1.0).abs() < 0.1 && (queen.wide - 1.0).abs() < 0.1,
            "a queen's front end should be a worker's, not a scaled-up one"
        );
    }

    /// The abdomen outline is traced from the same profile the build describes,
    /// so a blunter exponent really does leave more body on at the tip.
    #[test]
    fn a_blunter_profile_carries_its_width_further_back() {
        let worker = profile(0.8, Caste::Worker.build().blunt);
        let drone = profile(0.8, Caste::Drone.build().blunt);
        assert!(
            drone > worker,
            "a drone should still be broad four fifths of the way down, \
             but is {drone} against a worker's {worker}"
        );
        // Both still close at the very tip, or the body would be cut off square.
        for blunt in [Caste::Worker, Caste::Drone, Caste::Queen] {
            assert!(profile(1.0, blunt.build().blunt).abs() < 1e-6);
        }
    }

    /// Paint one frame headlessly and hand back the shapes it produced.
    fn frame(draw: impl FnMut(&Painter)) -> Vec<Shape> {
        let mut draw = draw;
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| draw(ui.painter()));
        out.shapes.into_iter().map(|c| c.shape).collect()
    }

    fn sample(caste: Caste, wing: f32, pollen_color: Color32) -> Bee<'static> {
        Bee {
            lit: &|c, _| c,
            light: 1.0,
            key_side: 0.0,
            pose: Pose::Side { dir: 1.0 },
            beat: 0.0,
            pollen: 1.0,
            pollen_color,
            wing,
            walk: 0.0,
            gait: 0.0,
            tongue: 0.0,
            coat: Coat::WORKER,
            caste,
        }
    }

    fn drawn(caste: Caste, wing: f32, pollen_color: Color32) -> Vec<Shape> {
        frame(|pt| {
            draw(
                pt,
                pos2(200.0, 150.0),
                6.0,
                &sample(caste, wing, pollen_color),
            )
        })
    }

    fn spread(shapes: &[Shape]) -> Rect {
        let mut r = Rect::NOTHING;
        for s in shapes {
            let b = s.visual_bounding_rect();
            if b.is_finite() {
                r = r.union(b);
            }
        }
        r
    }

    /// A bee on a flower or on comb holds her wings folded back over her
    /// abdomen; only a bee in the air beats them. Drawing the beat costs
    /// shapes, so a settled bee is also the cheaper one.
    #[test]
    fn a_settled_bee_folds_her_wings() {
        let folded = drawn(Caste::Worker, 0.0, POLLEN_UNKNOWN);
        let beating = drawn(Caste::Worker, 1.0, POLLEN_UNKNOWN);
        assert!(
            folded.len() < beating.len(),
            "folded wings drew {} shapes against a beat's {}",
            folded.len(),
            beating.len()
        );
    }

    /// The baskets are painted in whatever colour the drawing is handed, so a
    /// view that knows the flower can show the flow.
    #[test]
    fn the_baskets_take_the_colour_they_are_given() {
        let odd = Color32::from_rgb(3, 251, 7);
        let shown = drawn(Caste::Worker, 0.0, odd);
        let plain = drawn(Caste::Worker, 0.0, POLLEN_UNKNOWN);
        let has = |shapes: &[Shape], want: Color32| {
            shapes.iter().any(|s| match s {
                Shape::Circle(c) => near(c.fill, want),
                Shape::Path(path) => near(path.fill, want),
                _ => false,
            })
        };
        assert!(
            has(&shown, odd),
            "the load should be drawn in its own colour"
        );
        assert!(!has(&plain, odd), "and not in it when it wasn't asked for");
    }

    /// Two colours the same bar the shading the drawing puts on them.
    fn near(a: Color32, b: Color32) -> bool {
        let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
        d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b()) < 30 && a.a() > 0
    }

    /// The castes have to read apart at a glance on a frame: the drone is the
    /// broad one and the queen the long one.
    #[test]
    fn the_castes_are_drawn_to_their_own_proportions() {
        let worker = spread(&drawn(Caste::Worker, 0.0, POLLEN_UNKNOWN));
        let drone = spread(&drawn(Caste::Drone, 0.0, POLLEN_UNKNOWN));
        let queen = spread(&drawn(Caste::Queen, 0.0, POLLEN_UNKNOWN));
        assert!(
            drone.height() > worker.height(),
            "a drone should be the broader animal: {} against {}",
            drone.height(),
            worker.height()
        );
        assert!(
            drone.width() > worker.width(),
            "and the longer one too: {} against {}",
            drone.width(),
            worker.width()
        );
        assert!(
            queen.width() > drone.width(),
            "and the queen longer than either: {} against {}",
            queen.width(),
            drone.width()
        );
        // Her length is not bulk: she is no broader than her daughters.
        assert!(
            queen.height() < drone.height(),
            "a queen should not be as broad as a drone"
        );
    }

    /// A later pass batches every bee into one mesh, so the per-bee shape count
    /// is a budget. Reshaping the castes must not spend more of it.
    #[test]
    fn a_caste_costs_no_more_shapes_to_draw_than_a_worker() {
        let worker = drawn(Caste::Worker, 1.0, POLLEN_UNKNOWN).len();
        for caste in [Caste::Drone, Caste::Queen] {
            let n = drawn(caste, 1.0, POLLEN_UNKNOWN).len();
            assert!(
                n as f32 <= worker as f32 * 1.1,
                "a {caste:?} cost {n} shapes against a worker's {worker}"
            );
        }
    }

    /// Prints the per-bee shape count, which is the budget a later batching
    /// pass has to work to. Run with `--ignored --nocapture` to read it off.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn shape_counts() {
        for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
            for wing in [0.0, 1.0] {
                println!(
                    "{caste:?} wing {wing}: {}",
                    drawn(caste, wing, POLLEN_UNKNOWN).len()
                );
            }
        }
    }

    #[test]
    fn a_bee_fits_the_room_it_is_given() {
        // `scale_for` is the inverse of the bee's own reach, so a caller that
        // has a circle of room to fill gets a bee that fills it and no more.
        for r in [3.0_f32, 8.0, 40.0] {
            let s = scale_for(r);
            assert!(
                (s * REACH - r).abs() < 1e-4,
                "a bee for radius {r} reached {}",
                s * REACH
            );
        }
    }
}
