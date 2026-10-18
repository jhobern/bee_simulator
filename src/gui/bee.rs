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

use egui::epaint::{Vertex, WHITE_UV};
use egui::{Color32, Mesh, Painter, Pos2, Shape, pos2, vec2};

/// A bee's own colours, before any light is put on them. The hive views colour
/// their bees by what the bee is *doing* — carrying pollen, carrying nectar,
/// dancing — so the body colour has to be the caller's to choose.
#[derive(Clone, Copy)]
pub struct Coat {
    /// Bands, and the overall read of the animal at a distance.
    pub band: Color32,
    /// The dark between the bands, and the sting end.
    ///
    /// Private, and so is `fuzz`, because the sprite sheet bakes both — but
    /// the sheet bakes them *per caste*, not once for the whole game.
    /// [`SpriteKey`] already carries the caste and [`keys`] already enumerates
    /// all three, so a worker, a drone and a queen have had their own cells
    /// since the sheet was built; [`cell_layers`] simply painted every one of
    /// them in a worker's dark and fur. It now paints each in `key.caste`'s
    /// own, which costs no extra cell and leaves nothing to change at a zoom
    /// threshold.
    ///
    /// What is left of the old rule is the per-caste form of it, which
    /// [`add`] asserts: a bee's `dark` and `fuzz` must be *her caste's*, or
    /// she wears one pair below `FULL_FROM` and another above it.
    /// [`Coat::banded`] is still the only way to vary a coat, and it varies
    /// the one thing the sheet leaves to the vertex.
    dark: Color32,
    /// The thorax's fur. Private for the reason [`Coat::dark`] gives.
    fuzz: Color32,
    /// How bare and glossy the abdomen is, 0 (furred, matt — a worker or a
    /// drone) to 1 (naked cuticle with a specular sheen on it — a queen).
    ///
    /// A colour, not a proportion, which is why it is here and not in
    /// [`Build`]: it says what the abdomen's surface is made of rather than
    /// how big it is. See the sheen in [`body`] for what is drawn with it.
    gloss: f32,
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
        gloss: 0.0,
    };

    /// A laying queen of the same race: a bare chestnut abdomen under a pale,
    /// densely furred thorax.
    ///
    /// **The race is Italian, *Apis mellifera ligustica*.** Both Italian and
    /// Carniolan lines are kept in Tasmania and the owner left the choice
    /// open; Italian is the one this game's worker is already drawn as. Her
    /// bands are a warm amber rather than the grey-brown a *carnica* worker
    /// shows, and a Carniolan queen is correspondingly dark — nearly black,
    /// with at most a little leather on the first tergites — which would make
    /// the queen the *darkest* bee on the frame again. That has been tried
    /// here and was removed for sinking her into the wax. An Italian queen is
    /// the opposite, and the owner's own reference photograph is of one.
    ///
    /// Three things carry her, and only one of them is hue:
    ///
    /// 1. **Her abdomen is bare.** A worker's is furred and matt; a queen's is
    ///    naked cuticle, which is why it has a sheen on it (`gloss`) and why
    ///    it is this much more saturated — fur scatters, cuticle does not.
    /// 2. **Her thorax is pale.** (232, 215, 160) against a worker's
    ///    (212, 172, 108) is ΔE₀₀ 12.1 — 11.7 as the drawing paints it, which
    ///    is `mix(fuzz, dark, 0.18)` — and it sits against that bare abdomen
    ///    rather than against more fur of the same colour. A worker is furry
    ///    and hard-banded end to end; the queen is furry only at the front.
    ///    Her thorax is within ΔE₀₀ 5.8 of fresh wax, which sounds alarming
    ///    and is not new: a worker's is 6.0 from the same wax. A thorax is a
    ///    small, round, shaded part of a bee whose abdomen is doing the
    ///    reading, and this one has that abdomen right behind it.
    /// 3. **Her banding is faint.** `dark` is (104, 56, 28) — a mid chestnut,
    ///    not the worker's near-black (44, 30, 16) — so the chevrons at her
    ///    plate edges are a tonal step on her own colour rather than stripes
    ///    cut across it, which is what the reference shows. The step is
    ///    ΔE₀₀ 21.2 from her band where a worker's is 63.5 from hers: a third
    ///    of the contrast, which is the difference between a chevron and a
    ///    stripe. `dark` was lightened from (92, 44, 18) when the band was
    ///    desaturated below, because the same `dark` under a paler band is a
    ///    *harder* edge — it would have gone to 24.5 — and faintness is the
    ///    mechanism this whole design rests on.
    ///
    /// (219, 138, 88) against the worker's (238, 180, 72) is ΔE₀₀ 18.0 — 13.3
    /// protan, 10.3 deutan — where G14 asks 10 and 6, and the old queen gold
    /// (246, 180, 82) managed 3.05 and 1.05, which is to say she was a long
    /// bee.
    ///
    /// **The saturation is the photograph's, not a chosen one.** The first
    /// version of this coat was (201, 104, 30): hue 26.0, saturation 0.851.
    /// The owner read it as red, and sampling his reference directly said why
    /// — over 32,500 pixels of her abdomen the photographed queen averages
    /// (172, 110, 71), hue 23.2, saturation **0.587**. Her hue was nearly
    /// right and her saturation was half again what a real *ligustica* queen
    /// wears: a muted leather-tan, not a traffic cone. This band is hue 22.9,
    /// saturation 0.598 — the photograph's chroma at the palette's
    /// brightness, value 0.859 against the photograph's 0.675, lifted for the
    /// same reason [`Coat::WORKER`]'s was and no further.
    ///
    /// Desaturating cost nothing against a worker (23.9 → 18.0, still most of
    /// the way past the bar) but nearly everything against the comb, because
    /// a less saturated orange *is* browner and she stands on brown wax. The
    /// binding constraints are two-season comb and a brood capping, and the
    /// pair (band, dark) was chosen by sweeping 65 combinations for the one
    /// closest to the photograph's saturation that still clears ΔE₀₀ 10 on
    /// every ground she is drawn over. She clears it by: 10.6 on new wax,
    /// 10.7 on two-season comb, 29.5 on black brood comb, 39.9 on bare
    /// foundation, 10.5 on a brood capping, 19.7 on bee bread and 15.7 on
    /// honey — all measured in
    /// `a_queen_still_stands_out_from_the_comb_she_walks_on`, and the margin
    /// on a capping is where any further desaturation would go.
    pub const QUEEN: Coat = Coat {
        band: Color32::from_rgb(219, 138, 88),
        dark: Color32::from_rgb(104, 56, 28),
        fuzz: Color32::from_rgb(232, 215, 160),
        gloss: 1.0,
    };

    /// The same animal in a different jersey: keeps `caste`'s own dark and fur
    /// but takes `band` for its body, so a view can colour-code by job without
    /// the bee stopping looking like a bee.
    ///
    /// The caste is an argument because the sheet bakes a caste's dark and fur
    /// into that caste's own cells — see [`Coat::dark`] — so a coat built for
    /// one caste and worn by another would come apart at the tier boundary.
    pub fn banded(caste: Caste, band: Color32) -> Coat {
        Coat {
            band,
            ..caste.coat()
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
    /// This caste's own colours. See [`Coat::QUEEN`] for the one that is not
    /// a worker's, and why.
    ///
    /// A drone wears his sisters' coat. He is the same colour as they are —
    /// furry thorax, hard-banded amber abdomen — and what tells him apart is
    /// his build: broad, blunt, and with eyes that meet over his head.
    pub const fn coat(self) -> Coat {
        match self {
            Caste::Worker | Caste::Drone => Coat::WORKER,
            Caste::Queen => Coat::QUEEN,
        }
    }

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
/// the head's centre plus its own half-length. The drawing places the head
/// directly; this is for the things that need to know how far forward she
/// goes — the tests, and the cell the sprite sheet has to fit her into.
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

/// How much of a bee is worth drawing at the size she is on screen.
///
/// Thresholds are the bee's on-screen *radius* in screen points — `s * REACH`,
/// which is exactly the room a caller asked for through [`scale_for`].
///
/// They are set where the drawing's own detail already runs out rather than at
/// round numbers, so that no tier boundary takes away something the player
/// could see:
/// - a leg or an antenna is stroked at `0.26 * s`, which falls under a pixel
///   below `r ≈ 3.7` and is already clamped to a 0.6 pt hairline below
///   `r ≈ 11`: a grey haze under the body rather than legs;
/// - the ring of thoracic pile is already switched off below `r = 9.6`;
/// - an abdominal band is `~0.34` of its plate's pitch, so below `r ≈ 5` the
///   five of them are each a third of a pixel and read as a single smear.
///
/// So `Full` starts at the pile's own cutoff and `Blob` at the point the
/// banding stops being banding. Note what this is *not*: the comb derives its
/// cell size from the window rather than from a zoom the player sets, and at
/// 1600×1000 with the status panel open a comb bee is about 15 pt of radius.
/// A `Full` threshold at the 20 pt the plan suggested would have put every bee
/// on every ordinary comb into `Simple` — a downgrade in the common case, not
/// in the far one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lod {
    /// Everything: legs, fur, antennae, tongue, bands, eyes.
    Full,
    /// Body, bands, head, eyes, wings and baskets. No legs, pile, antennae or
    /// tongue — all of them sub-pixel here.
    Simple,
    /// Three ellipses and a pollen dot, plus one blurred wing while flying.
    Blob,
}

/// Where `r` screen points of bee falls on the ladder. See [`Lod`].
pub fn lod_for(r: f32) -> Lod {
    if r < BLOB_UNDER {
        Lod::Blob
    } else if r < FULL_FROM {
        Lod::Simple
    } else {
        Lod::Full
    }
}

/// Below this on-screen radius the banding stops reading as banding.
const BLOB_UNDER: f32 = 5.0;
/// At and above this the ring of thoracic pile is worth drawing, which is the
/// last thing `Full` adds over `Simple`.
const FULL_FROM: f32 = 9.6;

/// How many bees the drawing has been asked for since [`drawn_reset`].
///
/// Only the geometry diagnostic needs this, and it is the one honest way to
/// count the crowd in a view: the views work out for themselves which bees are
/// worth drawing, so counting them anywhere else is counting something else.
#[cfg(test)]
static DRAWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
pub(super) fn drawn_reset() {
    DRAWN.store(0, std::sync::atomic::Ordering::Relaxed);
    VERTS.store(0, std::sync::atomic::Ordering::Relaxed);
    for t in &TIERS {
        t.store(0, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(super) fn drawn_count() -> usize {
    DRAWN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Vertices the crowd itself has cost since [`drawn_reset`] — the bees and the
/// shadows they cast, and nothing else on the frame.
///
/// The geometry diagnostic needs this to say what share of a view is bees and
/// what share is the scene they stand on, which is the difference between a
/// budget this work package can move and one it cannot.
#[cfg(test)]
static VERTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
pub(super) fn charge(n: usize) {
    VERTS.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
pub(super) fn drawn_vertices() -> usize {
    VERTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The same tally split by tier, as `[(bees, vertices); 3]` indexed
/// `Full`, `Simple`, `Blob`.
///
/// A view's total says what the crowd cost; this says which tier it cost it
/// at, which is the only way to tell a view the sheet cannot help — because
/// every bee in it is `Full` — from one it has already helped.
#[cfg(test)]
static TIERS: [std::sync::atomic::AtomicUsize; 6] = [
    std::sync::atomic::AtomicUsize::new(0),
    std::sync::atomic::AtomicUsize::new(0),
    std::sync::atomic::AtomicUsize::new(0),
    std::sync::atomic::AtomicUsize::new(0),
    std::sync::atomic::AtomicUsize::new(0),
    std::sync::atomic::AtomicUsize::new(0),
];

#[cfg(test)]
pub(super) fn drawn_tiers() -> [(usize, usize); 3] {
    let at = |i: usize| TIERS[i].load(std::sync::atomic::Ordering::Relaxed);
    [(at(0), at(1)), (at(2), at(3)), (at(4), at(5))]
}

/// Draw one bee centred on `p` at scale `s` (an ordinary worker is about
/// `8.8 * s` long).
///
/// A thin wrapper over [`add`]: it builds a mesh holding just this bee and
/// hands it to the painter. A view drawing a crowd should call [`add`] into one
/// shared mesh instead — that is the whole point of the mesh — but a view
/// drawing one bee at a time loses nothing here.
pub fn draw(painter: &Painter, p: Pos2, s: f32, bee: &Bee) {
    let mut mesh = crowd(painter.ctx());
    add(&mut mesh, p, s, bee);
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
}

/// Add one bee centred on `p` at scale `s` to `mesh`.
///
/// Every view that shows more than one bee accumulates them all into a single
/// mesh and emits that once, because the browser build re-uploads every mesh to
/// the GPU every frame: a crowd of five hundred separate shapes is five hundred
/// buffers to build, tessellate and upload, where one mesh is one of each.
///
/// How much of the animal is actually drawn follows her size on screen — see
/// [`Lod`]. Nothing about *where* she is, which way she faces or how she is
/// animated depends on it; only how much detail is worth spending on her.
///
/// Below `Full` the drawing is a handful of textured quads cut from the sprite
/// sheet rather than the vector animal — but only if `mesh` is already carrying
/// the sheet's texture. An untextured mesh always gets the vector path, which
/// is what the `bee_sprites` setting switches by simply not putting the texture
/// on. A mesh can hold one texture and no more, so a textured mesh's *vector*
/// vertices are pointed at the sheet's one opaque white texel instead of at
/// egui's font atlas: that is what lets a single mesh carry a crowd of mixed
/// tiers, which the forage scene needs and the comb will need as it zooms.
pub fn add(mesh: &mut Mesh, p: Pos2, s: f32, bee: &Bee) {
    // The sheet bakes a caste's dark, her fur and her sheen into that caste's
    // own cells, so a bee wearing somebody else's would be drawn in hers below
    // `FULL_FROM` and in her own above it — a colour that changes at a zoom
    // threshold. Checked here rather than in `sprites` so that it fails for
    // the bee who is drawn, whichever path she takes: the vector bee above the
    // boundary is the other half of the same mismatch.
    debug_assert!(
        bee.coat.dark == bee.caste.coat().dark
            && bee.coat.fuzz == bee.caste.coat().fuzz
            && bee.coat.gloss == bee.caste.coat().gloss,
        "a {:?} is wearing another caste's dark and fur, which the sheet bakes \
         per caste: build her coat with Coat::banded({:?}, ..)",
        bee.caste,
        bee.caste
    );
    #[cfg(test)]
    let before = mesh.vertices.len();
    let s = s.max(0.35);
    let lod = lod_for(s * REACH);
    let sheet = mesh.texture_id != egui::TextureId::default();
    match (sheet, Tier::of(lod)) {
        (true, Some(tier)) => sprites(mesh, p, s, bee, tier),
        _ => {
            let first = mesh.vertices.len();
            body(mesh, p, s, bee, lod, s);
            if sheet {
                for v in &mut mesh.vertices[first..] {
                    v.uv = LAYOUT.white;
                }
            }
        }
    }
    #[cfg(test)]
    {
        DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        charge(mesh.vertices.len() - before);
        let rung = match lod {
            Lod::Full => 0,
            Lod::Simple => 1,
            Lod::Blob => 2,
        };
        TIERS[rung * 2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        TIERS[rung * 2 + 1].fetch_add(
            mesh.vertices.len() - before,
            std::sync::atomic::Ordering::Relaxed,
        );
    }
}

/// The drawing itself. Split from [`add`] so that the test-build tally can
/// measure what one call put in the mesh without threading a return value
/// through every early exit in it — and so that the sprite sheet can bake one
/// tier's worth of geometry at a size of its own choosing.
///
/// `lod` is how much of the animal to draw and `look` the scale the *detail*
/// decisions are made at, which is normally `s` and is not when baking: a cell
/// is rasterised at about twice the size it will be drawn, and a bee baked with
/// the banding, the eyes and the wing-wash of a bee twice as big does not match
/// the vector bee she takes over from at the tier boundary. Sizes that are
/// geometry — a leg's width, how finely a curve is cut — stay on `s`.
fn body(mesh: &mut Mesh, p: Pos2, s: f32, bee: &Bee, lod: Lod, look: f32) {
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
    // How many straight steps an ellipse is cut into at this tier. Twelve is
    // past the point a curve on screen stops looking cut; six is enough for
    // something a few pixels across.
    let segs = match lod {
        Lod::Full => 12,
        Lod::Simple => 8,
        Lod::Blob => 6,
    };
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
    let half_long = ABDOMEN_HALF * long;
    let half_wide = 1.88 * wide;
    let wing = wing.clamp(0.0, 1.0);
    let sides: &[f32] = if top { &[1.0, -1.0] } else { &[1.0] };
    // The pollen basket's radius, and the colour of the load in it. Both are
    // wanted at every tier: a bee's load is the one thing about her a beekeeper
    // reads off the comb at any size, and it is read as *colour*.
    let load = (0.45 + 0.75 * pollen) * s;
    let basket = *pollen_color;

    // Blob. Three ellipses, a dot of pollen and — only if she is actually
    // using them — one smear of wing. At this size (under five points of
    // radius, so a bee about ten points nose to tip) a leg is a sixth of a
    // pixel wide and the five abdominal bands are a third of one each: they do
    // not read as legs or as bands, they read as a grubby edge.
    //
    // What survives is what can still be *seen*: the silhouette, which is what
    // tells a queen from a worker because her abdomen ellipse carries her
    // caste's length; the body colour, which is what the comb uses to say what
    // a bee is doing; and the basket colour, which says what she is carrying.
    if lod == Lod::Blob {
        if wing > 0.01 {
            // One ellipse through the middle of the arc the pair beat over,
            // faint, rather than three overlapping ones. A folded-winged bee
            // gets none, exactly as at the tiers above.
            let a = (54.0 * light.max(0.45) * wing) as u8;
            oval(
                mesh,
                at(-1.0, -1.4),
                3.2 * s,
                1.0 * s,
                lean,
                segs,
                Color32::from_rgba_unmultiplied(234, 242, 255, a),
            );
        }
        oval(
            mesh,
            at(ax, 0.5),
            half_long * s,
            half_wide * s,
            lean,
            segs,
            col(coat.band, 1.0),
        );
        oval(
            mesh,
            thorax,
            1.78 * bulk * s,
            1.78 * bulk * s,
            lean,
            segs,
            col(mix(coat.fuzz, coat.dark, 0.18), 1.0),
        );
        oval(
            mesh,
            head,
            1.0 * bulk * s,
            1.18 * bulk * s,
            lean,
            segs,
            col(mix(coat.dark, coat.fuzz, 0.3), 0.85),
        );
        if *pollen > 0.05 {
            let (bx, by) = if top { (0.3, 2.4) } else { (-0.2, 2.3) };
            oval(
                mesh,
                at(bx, by),
                load * 1.3,
                load,
                lean,
                segs,
                col(basket, 1.0),
            );
        }
        return;
    }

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
    //
    // Below `Full` they are not drawn at all. The stroke is `0.26 * s` wide and
    // floored at 0.6 pt, so under about eleven points of radius a leg is
    // already a hairline the renderer cannot thin any further: what the player
    // sees there is a faint smudge under the body, not six legs.
    if lod == Lod::Full && look > 1.0 {
        // Thin, and well short of the body's dark. Seen from above, a real bee
        // keeps nearly all of her legs tucked underneath her: in a photograph
        // of a working frame most of the crowd show no legs at all, and the
        // ones that do show a few fine dark hairs past the edge of the thorax.
        // Drawn thick and near-black they instead radiate like a crab's.
        let lw = (0.26 * s).max(0.6);
        let lc = col(mix(coat.dark, coat.band, 0.38), 0.85);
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
                path(
                    mesh,
                    &[
                        at(rx, 1.0 * side),
                        at(kx + swing * 0.45, (ky - lift * 0.5) * side),
                        at(fx + swing, (fy - lift) * side),
                    ],
                    lw,
                    lc,
                );
            }
        }
    }

    // The proboscis, run out ahead of her head. A bee feeding a larva, taking
    // syrup from a cell or passing a drop to a nestmate does it with her
    // tongue, and at the size these are drawn it is the one part of her that
    // can show the work. Folded away it is simply not drawn — and below `Full`
    // it is a sub-pixel thread that only fogs her face.
    //
    // Drawn before the body, so its root disappears under her head rather than
    // being painted across her face.
    let tongue = tongue.clamp(0.0, 1.0);
    if lod == Lod::Full && tongue > 0.01 {
        // A worker's tongue is about half her body long when fully run out.
        bar(
            mesh,
            at(-3.0, -0.1),
            at(-3.1 - 2.4 * tongue, -0.2),
            (0.2 * s).max(0.5),
            col(mix(coat.dark, coat.band, 0.5), 0.8),
        );
    }

    // Wings: a few faint, overlapping ellipses sweeping through the arc they
    // beat over, so they blur rather than strobe. From above they beat out to
    // either side of the thorax; from the side the pair overlap into one.
    //
    // Only a bee that is *using* them beats them. A bee crawling over the comb
    // folds hers flat back along her abdomen, and those are drawn later, over
    // the body rather than under it, because that is where they lie.
    if wing > 0.01 {
        let flap = (beat * 26.0).sin();
        for &side in sides {
            for k in 0..3 {
                let sweep = -0.55 + 0.3 * k as f32 + flap * 0.28 * wing;
                let a = (70.0 - 16.0 * k as f32) * light.max(0.45) * wing;
                let bx = -1.2 + 0.2 + 2.1 * sweep.cos();
                let by = (-1.4 - 1.4 * sweep.sin().abs()) * side;
                oval(
                    mesh,
                    at(bx, by),
                    3.2 * s,
                    1.0 * s,
                    (sweep - 0.35) * side * dir + turn,
                    segs,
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
    let (ts, tc) = 0.18f32.sin_cos();
    let on = |u: f32, v: f32| at(ax + u * tc - v * ts, 0.5 + u * ts + v * tc);
    // Half the abdomen's width at a fraction `t` of the way along it.
    let across = |t: f32| half_wide * profile(t, blunt);

    // The abdomen itself, traced from that same outline rather than drawn as an
    // ellipse, so the banding and the dark tip sit on the body they are meant
    // to divide however blunt it is.
    {
        let steps = if lod == Lod::Full {
            ABDOMEN_STEPS
        } else {
            ABDOMEN_STEPS / 2
        };
        let mut path = Vec::with_capacity(2 * steps);
        for k in 0..=steps {
            let t = -1.0 + 2.0 * k as f32 / steps as f32;
            path.push(on(t * half_long, -across(t)));
        }
        for k in (1..steps).rev() {
            let t = -1.0 + 2.0 * k as f32 / steps as f32;
            path.push(on(t * half_long, across(t)));
        }
        fan(mesh, &path, col(coat.band, 1.0));
    }
    // The bands sit clear of the thorax, which would otherwise bury the first.
    // A small bee gets two rather than three: below a few pixels across, a
    // third dark stripe stops reading as a stripe and just drains the colour
    // out of the abdomen — and on the comb that colour is carrying the bee's
    // job, so it is the last thing that can be allowed to go muddy.
    //
    // The count does not grow with the animal, because the animal's segments
    // do not: every caste has the same abdominal terga, and a queen's are
    // *longer*, not more numerous. She used to get her worker's five scaled by
    // her length, which came to seven — a queen with seven plate edges is a
    // creature that does not exist, and drawing them crowded her long back
    // with exactly the ruled-barcode look the telescoping below exists to
    // avoid. Five edges spread down an abdomen 1.73 times as long is what the
    // reference photograph shows: broad overlapping plates with a faint
    // chevron at each join. It also gives back 32 vertices at `Full`, which is
    // what pays for her sheen.
    let bands = if look > 1.9 {
        5
    } else if look > 1.1 {
        4
    } else {
        2
    };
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
    // How many points the bow is traced through. The arc spans the abdomen's
    // width, so one point every few points of screen is as fine as it can be
    // seen; below that the bow is a straight chord and nobody can tell.
    let bow_steps = ((2.0 * half_wide * s / 3.5) as usize).clamp(1, 4);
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
        let arc: Vec<Pos2> = (0..=bow_steps)
            .map(|i| {
                let t = -1.0 + 2.0 * i as f32 / bow_steps as f32;
                on(u + BOW * 2.2 * long / bands as f32 * (1.0 - t * t), hw * t)
            })
            .collect();
        path(mesh, &arc, width, paint);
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
        let steps = if lod == Lod::Full { 8 } else { 4 };
        // The dark tip is a *fixed length of bee*, not a fixed fraction of the
        // abdomen. As a fraction it grows with the queen, and 42% of an abdomen
        // half again as long is a black cap covering most of her — she comes
        // out looking dipped in tar rather than long. Holding it to the worker's
        // 1.3 units keeps it the neat dark point it is meant to be, and on the
        // queen it becomes the small tapered tip the reference photographs show.
        let start = 1.0 - (0.42 * ABDOMEN_HALF / half_long).min(0.42);
        let mut wedge = Vec::with_capacity(2 * steps + 2);
        for k in 0..=steps {
            let t = start + (1.0 - start) * k as f32 / steps as f32;
            wedge.push(on(t * half_long, -across(t)));
        }
        for k in (0..=steps).rev() {
            let t = start + (1.0 - start) * k as f32 / steps as f32;
            wedge.push(on(t * half_long, across(t)));
        }
        fan(mesh, &wedge, tip);
    }

    // The sheen on a bare abdomen.
    //
    // A worker's abdomen is furred, and fur scatters: it has no highlight on
    // it at all. A queen's is naked cuticle, and in the reference photograph
    // the length of her back carries a specular streak — that gloss, against
    // her daughters' matt, is half of what makes her read as a different
    // animal rather than as a long one.
    //
    // Drawn *on* her, shaped to her own outline, and never as a backing shape.
    // A disc behind the bee has been tried twice here and removed twice, the
    // second time this week, and a highlight is the opposite thing anyway: it
    // belongs to the surface it is on.
    //
    // Fixed warm white rather than a mix of her band, because a specular
    // reflection is the colour of the light and not of the thing reflecting
    // it. That it does not depend on her coat is also what lets the sheet bake
    // it into the fixed trim layer, where it costs nothing per frame and
    // cannot fight the per-vertex tint underneath it.
    //
    // Not at `Blob`. There the whole abdomen is one six-sided ellipse a couple
    // of points across, and a streak down it would be a third of a pixel: the
    // smaller tiers say "queen" with her colour and her silhouette, which is
    // all that survives at that size anyway.
    if coat.gloss > 0.0 && lod != Lod::Blob {
        let g = coat.gloss.clamp(0.0, 1.0);
        // From just behind the waist to short of the dark tip, which is the
        // stretch of her the folded wings leave bare.
        const SHEEN_FROM: f32 = -0.60;
        const SHEEN_TO: f32 = 0.56;
        // Seen from above it runs down the midline, which is the strip of her
        // own colour the two folded wings leave between them; seen from the
        // side it sits high on the flank, where the top of a rounded body
        // turns towards the light.
        let vmid = if top { 0.0 } else { -0.40 * half_wide };
        let steps = if lod == Lod::Full { 6 } else { 4 };
        let alpha = (if lod == Lod::Full { 104.0 } else { 74.0 } * g) as u8;
        let glint = col(Color32::from_rgb(255, 238, 202), 1.0);
        let paint = Color32::from_rgba_unmultiplied(glint.r(), glint.g(), glint.b(), alpha);
        // A lens: widest in the middle and closed at both ends, so it reads as
        // a streak of light lying along her rather than as a painted stripe.
        let edge = |k: usize| {
            let t = -1.0 + 2.0 * k as f32 / steps as f32;
            let u = (SHEEN_FROM + (SHEEN_TO - SHEEN_FROM) * (0.5 + 0.5 * t)) * half_long;
            (u, 0.30 * half_wide * (1.0 - t * t).powf(0.6))
        };
        let mut lens = Vec::with_capacity(2 * steps);
        for k in 0..=steps {
            let (u, w) = edge(k);
            lens.push(on(u, vmid - w));
        }
        for k in (1..steps).rev() {
            let (u, w) = edge(k);
            lens.push(on(u, vmid + w));
        }
        fan(mesh, &lens, paint);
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
        let show = 0.5 + 0.5 * ((look - 1.0) / 2.0).clamp(0.0, 1.0);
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
            oval(mesh, c, half, 0.66 * s, lean + skew, segs, pane);
            if look > 0.9 {
                let ang = lean + skew;
                let along = vec2(ang.cos(), ang.sin()) * half * 0.94;
                let out = vec2(-ang.sin(), ang.cos()) * 0.34 * s * side * dir;
                bar(
                    mesh,
                    c - along + out,
                    c + along * 0.85 + out,
                    (0.26 * s).max(0.5),
                    rib,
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
    oval(
        mesh,
        thorax,
        2.15 * bulk * s,
        2.15 * bulk * s,
        0.0,
        segs,
        Color32::from_rgba_unmultiplied(fuzz.r(), fuzz.g(), fuzz.b(), 120),
    );
    oval(
        mesh,
        thorax,
        1.78 * bulk * s,
        1.78 * bulk * s,
        0.0,
        segs,
        col(mix(coat.fuzz, coat.dark, 0.18), 1.0),
    );
    // At any size worth looking at, a ring of short pile around the rim. A
    // worker's thorax is the furriest part of her and the one place the
    // silhouette should *not* have a clean edge; a hard-edged disc reads as a
    // bead threaded onto her, however well its colour is judged.
    if lod == Lod::Full && look > 2.0 {
        let fur = col(coat.fuzz, 1.0);
        let pw = (0.1 * s).max(0.5);
        let pc = Color32::from_rgba_unmultiplied(fur.r(), fur.g(), fur.b(), 120);
        // One bristle every couple of points around the rim, up to the thirty
        // the ring is laid out on. A thorax ten points across has room for
        // fifteen and no more: drawn at thirty they are half a point apart,
        // which is not a ragged rim but a solid one, and costs twice the mesh
        // to say the same thing.
        let rim = 1.68 * bulk * s;
        let want = (TAU * rim / 2.0) as usize;
        let spokes = PILE_COUNTS
            .iter()
            .copied()
            .find(|&c| c <= want)
            .unwrap_or(6);
        for k in (0..PILE_STEPS).step_by(PILE_STEPS / spokes) {
            // Even spokes of even length read as a cogwheel, which is worse
            // than the clean disc they were meant to break up. Rattling the
            // length makes the rim ragged, which is what fur is.
            let ragged = 0.42 + 0.58 * ((k * 7 % 5) as f32 / 4.0);
            let (pcos, psin) = PILE[k];
            // Skip the arc the head covers, where pile would only fringe the face.
            if pcos * dir < -0.72 {
                continue;
            }
            let d = vec2(pcos, psin);
            bar(
                mesh,
                thorax + d * rim,
                thorax + d * (1.68 * bulk + 0.5 * ragged) * s,
                pw,
                pc,
            );
        }
    }

    // Head, with its compound eyes and a pair of antennae. The head is lifted a
    // little toward the fur so that the eyes — darker than anything else on the
    // animal — have something to be dark against; a dark eye on a dark head is
    // just one black ball. From above both eyes show, one either side.
    // The head is a touch wider than it is long, like a real one seen from
    // overhead, rather than a ball.
    oval(
        mesh,
        head,
        1.0 * bulk * s,
        1.18 * bulk * s,
        lean,
        segs,
        col(mix(coat.dark, coat.fuzz, 0.3), 0.85),
    );
    if look > 0.8 {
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
            // An eye is a fraction of the head and never more than a few points
            // across, so it is cut at the coarsest the ladder has whatever tier
            // the rest of her is drawn at.
            oval(
                mesh,
                at(-3.2, y),
                w * eye * bulk * s,
                h * eye * bulk * s,
                lean,
                segs.min(8),
                eye_col,
            );
        }
    }
    if lod == Lod::Full && look > 2.5 && !top {
        oval(
            mesh,
            at(-3.6, -0.9),
            0.22 * s,
            0.22 * s,
            0.0,
            segs.min(8),
            Color32::from_rgba_unmultiplied(255, 255, 255, 90),
        );
    }
    // Antennae, like the legs, are a hairline below `Full` and only fog her
    // head there.
    if lod == Lod::Full && look > 1.0 {
        let aw = (0.3 * s).max(0.7);
        let ac = col(coat.dark, 0.9);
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
            path(mesh, &[root, bend, tip], aw, ac);
        }
    }

    // Pollen rides in the baskets on the hind legs, so it shows as a pair of
    // lumps slung under the back of the thorax rather than as a load carried
    // anywhere else on the animal.
    if *pollen > 0.05 {
        // Side on the two baskets overlap, one behind the other; from above
        // they sit out on either side.
        let (a, b) = if top {
            ((0.3, 2.4), (0.3, -2.4))
        } else {
            ((-0.2, 2.3), (0.9, 2.6))
        };
        let shade = if top { 0.8 } else { 0.65 };
        oval(
            mesh,
            at(a.0, a.1),
            load * 1.3,
            load,
            lean,
            segs.min(8),
            col(basket, 1.0),
        );
        oval(
            mesh,
            at(b.0, b.1),
            load * 1.3,
            load,
            lean,
            segs.min(8),
            col(basket, shade),
        );
    }
}

/// Blend two colours, `t` of the way from `a` to `b`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Unit-circle points at 24 even steps, so that taking every second, third or
/// fourth of them gives the 12-, 8- or 6-sided ring the three tiers ask for
/// without a trig call per vertex. (P2 builds shared trig tables for the hex
/// grid; fold this into them when it lands.)
const RING_STEPS: usize = 24;
static RING: std::sync::LazyLock<[(f32, f32); RING_STEPS]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|i| {
        let (sin, cos) = (i as f32 / RING_STEPS as f32 * TAU).sin_cos();
        (cos, sin)
    })
});

/// The ring the thoracic pile is laid out on: 30 points, offset by the 0.2 rad
/// the drawing has always started it at so the bristles do not line up with the
/// body's axis.
const PILE_STEPS: usize = 30;
/// How many bristles are actually drawn, coarsest last. Each has to divide
/// [`PILE_STEPS`] so it can be taken as a stride through the one table.
const PILE_COUNTS: [usize; 4] = [30, 15, 10, 6];
static PILE: std::sync::LazyLock<[(f32, f32); PILE_STEPS]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|i| {
        let (sin, cos) = (i as f32 * TAU / PILE_STEPS as f32 + 0.2).sin_cos();
        (cos, sin)
    })
});

/// Add one vertex, and hand back its index.
fn vert(mesh: &mut Mesh, p: Pos2, color: Color32) -> u32 {
    let i = mesh.vertices.len() as u32;
    mesh.vertices.push(Vertex {
        pos: p,
        uv: WHITE_UV,
        color,
    });
    i
}

/// A convex outline, filled as a triangle fan off its first point.
fn fan(mesh: &mut Mesh, pts: &[Pos2], fill: Color32) {
    if pts.len() < 3 || fill.a() == 0 {
        return;
    }
    let base = mesh.vertices.len() as u32;
    for &p in pts {
        vert(mesh, p, fill);
    }
    for k in 1..pts.len() as u32 - 1 {
        mesh.add_triangle(base, base + k, base + k + 1);
    }
}

/// An ellipse of radii `rx` by `ry` turned by `angle`, cut into `segs`
/// segments: a fan of `segs + 1` vertices.
fn oval(mesh: &mut Mesh, c: Pos2, rx: f32, ry: f32, angle: f32, segs: usize, fill: Color32) {
    debug_assert!(
        segs > 0 && RING_STEPS.is_multiple_of(segs),
        "{segs} is not a ring"
    );
    if fill.a() == 0 {
        return;
    }
    let stride = RING_STEPS / segs;
    let (sin, cos) = angle.sin_cos();
    let centre = vert(mesh, c, fill);
    for i in 0..segs {
        let (ct, st) = RING[i * stride];
        let (x, y) = (rx * ct, ry * st);
        vert(
            mesh,
            pos2(c.x + x * cos - y * sin, c.y + x * sin + y * cos),
            fill,
        );
    }
    let n = segs as u32;
    for i in 0..n {
        mesh.add_triangle(centre, centre + 1 + i, centre + 1 + (i + 1) % n);
    }
}

/// The narrowest line worth drawing solid, in points.
///
/// A quad narrower than a pixel has no antialiasing to save it: the rasteriser
/// either covers a pixel centre or does not, so a sub-pixel line shimmers as it
/// moves and drops out of the frame altogether wherever it happens to fall
/// between centres. A bee's legs are drawn around half a point wide and she
/// walks, so this is exactly the case that goes wrong.
///
/// egui's own tessellator refuses to draw one: `stroke_path` takes a separate
/// branch for strokes under the feather width (`tessellator.rs:1006`), widens
/// them to it, and scales the opacity by `width / feathering` instead —
/// trading a line too thin to survive for a wider, fainter one of the same
/// visual weight. Hand-built meshes never reach that code, so [`bar`] does the
/// same trade itself. It costs nothing: the quad has four corners either way.
///
/// The figure mirrors `TessellationOptions::feathering_size_in_pixels`, which
/// is pinned by a test. It is one *physical pixel* there, so a display drawing
/// two pixels to the point needs only half a point — but the machines this
/// matters on are the ones drawing one, and widening a little too far costs a
/// touch of sharpness where drawing too thin costs the line.
const HAIRLINE: f32 = 1.0;

/// A straight line from `a` to `b`, `w` wide, as a quad.
///
/// Asked for a line thinner than [`HAIRLINE`] it draws a hairline faded in
/// proportion instead, which is what the renderer can actually put on screen.
fn bar(mesh: &mut Mesh, a: Pos2, b: Pos2, w: f32, color: Color32) {
    let (w, color) = if w < HAIRLINE {
        (
            HAIRLINE,
            Color32::from_rgba_unmultiplied(
                color.r(),
                color.g(),
                color.b(),
                (color.a() as f32 * (w / HAIRLINE).clamp(0.0, 1.0)).round() as u8,
            ),
        )
    } else {
        (w, color)
    };
    if color.a() == 0 {
        return;
    }
    let d = b - a;
    let len = d.length();
    if len < 1e-6 {
        return;
    }
    let off = vec2(-d.y, d.x) / len * (w * 0.5);
    let base = mesh.vertices.len() as u32;
    vert(mesh, a + off, color);
    vert(mesh, a - off, color);
    vert(mesh, b - off, color);
    vert(mesh, b + off, color);
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

/// A polyline `w` wide, one quad a segment. The corners are left unmitred: at
/// the widths anything here is drawn — legs, antennae and the abdominal bands,
/// a hairline or a little over — the notch a mitre would fill is a fraction of
/// a pixel across.
fn path(mesh: &mut Mesh, pts: &[Pos2], w: f32, color: Color32) {
    for pair in pts.windows(2) {
        bar(mesh, pair[0], pair[1], w, color);
    }
}

// ---------------------------------------------------------------------------
// The sprite sheet: the small tiers, baked once from the drawing above.
// ---------------------------------------------------------------------------

/// Which rung of the ladder a sheet cell stands in for.
///
/// `Full` has no sprite and is not meant to get one. The comb zooms, and a
/// fixed-resolution cell blurs the moment the bee's on-screen radius passes the
/// texel density it was baked at; at `Full` there are also far fewer bees on
/// screen, so the vertices the sheet would save are vertices nobody is short
/// of. Keeping the vector path is not a compromise — it is where the detail
/// G3 made parametric still lives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tier {
    Simple,
    Blob,
}

/// How far past her own radius a bee reaches, which is what a quad has to
/// cover if a beating wing is not to be clipped off at the cell edge. P1's own
/// fits-the-room test allows a fifth; a twentieth over that is the margin.
const SPREAD: f32 = 1.25;

/// The same, for a caste whose body alone already reaches further than that.
///
/// `scale_for` fits a *worker* in the room it is given, and the extra length
/// of a drone or a queen is all added behind the waist rather than scaled out
/// of the drawing — so a queen's sting ends about twice her radius from her
/// centre. The vector drawing is content to let her overhang the circle she
/// was given; a cell is not, because what hangs over its edge is either cut
/// off or is the neighbour's. So her cell is cut to her own reach, and the
/// quad that carries it is cut to match: a queen among her daughters comes out
/// the size the vector drawing made her, which is the point of her.
fn reach_of(caste: Caste) -> f32 {
    let tip = ABDOMEN_FRONT + 2.0 * ABDOMEN_HALF * caste.build().long;
    SPREAD.max(tip.max(-HEAD_FRONT) / REACH)
}

/// Transparent texels left inside every cell, so that the sampler blending
/// across a cell boundary finds nothing rather than finding the neighbour.
///
/// A twentieth of the cell rather than a fixed count, so that the two tiers
/// draw their quads at the same multiple of the bee inside them: a fixed
/// gutter is twice the proportion of a `Blob`'s cell that it is of a
/// `Simple`'s, which would make the blob's quad the larger of the two
/// relative to its bee. One texel on the smaller cell is still enough for a
/// bilinear tap, which only ever reaches half a texel past the edge.
fn gutter(cell: usize) -> f32 {
    cell as f32 / 20.0
}

impl Tier {
    /// Which tier, if any, draws `lod` from the sheet.
    fn of(lod: Lod) -> Option<Tier> {
        match lod {
            Lod::Full => None,
            Lod::Simple => Some(Tier::Simple),
            Lod::Blob => Some(Tier::Blob),
        }
    }

    /// The side of this tier's cell, in texels.
    ///
    /// Twice the largest bee the tier ever draws, which is what keeps the band
    /// just under the boundary sharp: the GPU minifying a cell by half is doing
    /// what a mip level would have done, where magnifying one is simply blur.
    /// The two tiers get their own size because a `Blob` baked in a `Simple`
    /// cell would be minified six-fold, and egui has no mip chain to do that
    /// without sparkling.
    const fn cell(self) -> usize {
        match self {
            // 2 x 2 x FULL_FROM (9.6), rounded up to a round number of texels.
            Tier::Simple => 40,
            // 2 x 2 x BLOB_UNDER (5.0).
            Tier::Blob => 20,
        }
    }

    /// The on-screen radius this caste's bee is drawn at while baking: as
    /// large as her own reach lets her be inside the cell, because every texel
    /// of the cell she does not fill is resolution thrown away.
    fn baked(self, caste: Caste) -> f32 {
        (self.cell() as f32 / 2.0 - gutter(self.cell())) / reach_of(caste)
    }

    /// The scale the cell's *detail* decisions are taken at: the middle of the
    /// band of sizes this tier covers, rather than the size it is baked at.
    /// See [`body`] — a cell baked with the banding of a bee twice as big does
    /// not match the vector bee it takes over from.
    fn look(self) -> f32 {
        scale_for(match self {
            Tier::Simple => 0.5 * (BLOB_UNDER + FULL_FROM),
            Tier::Blob => 0.5 * BLOB_UNDER,
        })
    }

    /// How many phases of the wing-beat this tier keeps.
    ///
    /// Four at `Simple`, where the pair sweep through a visible arc. One at
    /// `Blob`, where the whole beat is a single faint smear that does not move
    /// with the phase anyway, so a second frame of it would be the same
    /// picture twice.
    const fn beats(self) -> usize {
        match self {
            Tier::Simple => 4,
            Tier::Blob => 1,
        }
    }

    /// How many cells one caste in one view costs at this tier.
    const fn parts(self) -> usize {
        // Coat, pollen, folded wings, and one per beat phase.
        3 + self.beats()
    }

    const fn each() -> [Tier; 2] {
        [Tier::Simple, Tier::Blob]
    }
}

/// What the wings are doing, as far as the sheet can tell them apart.
///
/// The drawing takes `wing` as a continuous 0..1 — how hard she is working
/// them — and the sheet cannot: a cell is a picture, so the strength has to
/// become a choice between pictures. Folded or beating is the choice that
/// survives, because the two are different *shapes* rather than the same shape
/// at different strengths. The comb's dancer, who beats hers at 0.55, is drawn
/// at a full beat from under ten points of radius, where the difference is a
/// shade of a translucent wash.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wings {
    Folded,
    Beat(usize),
}

/// One layer of a sprite bee.
///
/// Three and not one because egui multiplies a *single* vertex colour through
/// the texture, and G3 made two of a bee's colours independent of each other:
/// her coat says what job she is doing and her baskets say what flower she has
/// been on. Baking either into the cell would throw that away, so each gets its
/// own quad and its own vertex colour, and what is left — the fur, the dark
/// bands, the eyes and the wings, which are the same on every bee — is baked
/// with its real colours on one shared quad.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// The abdomen, as a mask, tinted with the coat's band colour.
    Coat,
    /// The pollen baskets, as a mask, tinted with the load's own colour.
    ///
    /// One cell, baked at a full load, so a sprite bee's baskets are the right
    /// *colour* for what she is carrying but always the size of a full load.
    /// The vector drawing runs their radius from `0.45 s` to `1.2 s` — a 2.7x
    /// span, which in a `Simple` cell is 1.5 to 3.6 texels of radius and on
    /// screen, at the top of the band that tier covers, is a blob between
    /// about 2 and 5 px across.
    ///
    /// Not quantised the way [`Wings`] is, because of who actually varies it.
    /// The comb — the view the sheet exists for, and the only one that draws
    /// hundreds of bees at these sizes — passes 0.0 or 1.0 and nothing
    /// between: a bee is carrying a load of pollen or she is not. Only the
    /// forage scene passes a fraction, and only its distant bees are small
    /// enough to reach a tier the sheet serves. Four steps of load would take
    /// the sheet from 66 cells to 102 and the page from 256 x 320 to 256 x
    /// 480, which is 160 KB more texture on exactly the weak machines this
    /// series is spending texture to help. So the load is quantised to one
    /// step, and this is the note that says so.
    Pollen,
    /// Everything that does not vary from bee to bee, in its own colours.
    Trim(Wings),
}

/// One cell of the sheet.
///
/// The enumeration is deliberately small: it is built from what is actually
/// *visible* below ten points of radius, not from everything a [`Bee`] can
/// express. Walking gait, the tongue, the thoracic pile and the antennae are
/// all sub-pixel there and the drawing already refuses to draw them, so none of
/// them is a cell. What is left is the caste (three builds), the view (from
/// above on the comb, from the side in the air) and the wings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SpriteKey {
    pub tier: Tier,
    /// Seen from above, as the comb sees her, rather than from the side.
    pub top: bool,
    pub caste: Caste,
    pub part: Part,
}

/// How many castes the sheet carries one of each for.
const CASTES: usize = 3;
/// How many points of view: from above and from the side.
const VIEWS: usize = 2;

impl SpriteKey {
    /// Which cell of the sheet this key is in.
    ///
    /// The caste arm is written out rather than derived, so that a fourth caste
    /// is a compile error here — a sheet silently one cell short would show the
    /// new bee as whichever of her sisters happened to land in her slot.
    fn slot(self) -> usize {
        let caste = match self.caste {
            Caste::Worker => 0,
            Caste::Drone => 1,
            Caste::Queen => 2,
        };
        let part = match self.part {
            Part::Coat => 0,
            Part::Pollen => 1,
            Part::Trim(Wings::Folded) => 2,
            Part::Trim(Wings::Beat(k)) => 3 + k.min(self.tier.beats() - 1),
        };
        let before = match self.tier {
            Tier::Simple => 0,
            Tier::Blob => VIEWS * CASTES * Tier::Simple.parts(),
        };
        before + (usize::from(self.top) * CASTES + caste) * self.tier.parts() + part
    }
}

/// Every cell of the sheet, in slot order.
fn keys() -> Vec<SpriteKey> {
    let mut out = Vec::new();
    for tier in Tier::each() {
        for top in [false, true] {
            for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
                for part in [Part::Coat, Part::Pollen, Part::Trim(Wings::Folded)] {
                    out.push(SpriteKey {
                        tier,
                        top,
                        caste,
                        part,
                    });
                }
                for k in 0..tier.beats() {
                    out.push(SpriteKey {
                        tier,
                        top,
                        caste,
                        part: Part::Trim(Wings::Beat(k)),
                    });
                }
            }
        }
    }
    out
}

/// How many cells the bee sheet holds, not counting the white texel.
const CELLS: usize = VIEWS * CASTES * (Tier::Simple.parts() + Tier::Blob.parts());

/// The side of the white cell, in texels. Four so that there is a texel of
/// margin on every side of the one the drawing samples.
const WHITE_CELL: usize = 4;

/// The page width the cells are packed across. 256 holds six `Simple` cells to
/// a row and brings the whole sheet in at well under the 512 x 512 the plan
/// budgeted, which matters because a weak machine's texture memory is the thing
/// this series is spending to save vertices.
const PAGE: usize = 256;

/// Where everything lives on the page.
///
/// Worked out from the cell sizes alone — a pure function of the enumeration
/// above — so [`add`] can emit a quad's texture coordinates without being
/// handed the texture. That is what lets the drawing keep P1's signature.
struct Layout {
    packing: super::sprite::Packing,
    /// The one opaque white texel, which is what the *vector* path's vertices
    /// point at when they are going into a textured mesh. A mesh carries one
    /// texture, so without this a view could not hold a crowd of mixed tiers.
    white: Pos2,
}

static LAYOUT: std::sync::LazyLock<Layout> = std::sync::LazyLock::new(|| {
    let mut sizes: Vec<usize> = keys().iter().map(|k| k.tier.cell()).collect();
    debug_assert_eq!(sizes.len(), CELLS);
    sizes.push(WHITE_CELL);
    let packing = super::sprite::Packing::new(&sizes, PAGE);
    let white = packing.uv(CELLS).center();
    Layout { packing, white }
});

/// Where the `bee_sprites` setting is kept while the frame is drawn.
///
/// On the context rather than threaded through every view's arguments: it is
/// one bit that only the innermost drawing cares about, and the three views it
/// would have to be carried through are the three files the rest of the
/// performance series is also editing.
fn switch() -> egui::Id {
    egui::Id::new("bee_sprites")
}

/// Turn the sheet on or off for the frames that follow. See
/// [`crate::gui::Settings::bee_sprites`] for why the switch exists.
pub fn set_sprites(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(switch(), on));
}

/// The sheet to draw the small tiers from, or `None` when the setting is off —
/// in which case nothing is ever baked, which is the point of having the
/// switch at all.
pub fn sheet(ctx: &egui::Context) -> Option<egui::TextureId> {
    ctx.data(|d| d.get_temp::<bool>(switch()))
        .unwrap_or(true)
        .then(|| atlas(ctx))
}

/// A mesh for a crowd of bees, carrying the sheet if the setting allows it.
///
/// Views build one of these instead of a bare [`Mesh`]. One mesh still holds
/// the whole crowd, whatever mixture of tiers it is: the vector path points its
/// vertices at the sheet's white texel when the mesh is textured, so the two
/// paths share a buffer and keep their drawing order.
pub fn crowd(ctx: &egui::Context) -> Mesh {
    Mesh {
        texture_id: sheet(ctx).unwrap_or_default(),
        ..Default::default()
    }
}

/// The sheet's texture, baked and uploaded the first time it is asked for and
/// held on the context thereafter.
fn atlas(ctx: &egui::Context) -> egui::TextureId {
    let id = egui::Id::new("bee_sprite_sheet");
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return tex.id();
    }
    let tex = super::sprite::bake(ctx, "bee_sprites", &LAYOUT.packing, &bake_cells());
    let out = tex.id();
    ctx.data_mut(|d| d.insert_temp(id, tex));
    out
}

/// Rasterise every cell of the sheet.
fn bake_cells() -> Vec<Vec<super::sprite::Layer>> {
    let mut out: Vec<Vec<super::sprite::Layer>> = Vec::with_capacity(CELLS + 1);
    out.extend(keys().into_iter().map(cell_layers));
    // The white texel, inset so that the sampler cannot reach the transparent
    // page around it however the quad lands on the grid.
    let m = 1.0;
    let n = WHITE_CELL as f32 - 1.0;
    out.push(vec![super::sprite::Layer::fill(
        Color32::WHITE,
        vec![
            [pos2(m, m), pos2(n, m), pos2(n, n)],
            [pos2(m, m), pos2(n, n), pos2(m, n)],
        ],
    )]);
    out
}

/// Which wings a cell is baked with. The abdomen and the baskets are the same
/// shape whatever the wings are doing, so their cells are baked folded.
fn cell_wings(key: SpriteKey) -> Wings {
    match key.part {
        Part::Trim(w) => w,
        Part::Coat | Part::Pollen => Wings::Folded,
    }
}

/// How loaded the baskets are in the bee a cell is baked from.
///
/// Only the cell that *draws* the baskets is baked with any: a laden bee's
/// Pollen quad is drawn last and over everything, but an unladen one has no
/// Pollen quad at all, so a basket baked into the Coat and Trim cells would
/// punch a hole in them that nothing ever fills back in. Most bees on a comb
/// carry nothing, so that is the common case and not the far one. See
/// [`Part::Pollen`] for the load the baskets are baked at, which is one load
/// and not a range.
fn cell_pollen(key: SpriteKey) -> f32 {
    match key.part {
        Part::Pollen => 1.0,
        Part::Coat | Part::Trim(_) => 0.0,
    }
}

/// The cell's bee, drawn once, in whatever two colours the caller wants to
/// find out about. See [`Mixture`] for why she is drawn more than once.
///
/// Split out so that the tests can get at the vector drawing a cell is cut
/// from — the only honest reference for what the sprite is supposed to look
/// like — without keeping their own copy of how the bee is posed.
fn cell_mesh(key: SpriteKey, pollen: f32, band: Color32, load: Color32) -> Mesh {
    cell_mesh_in(key, pollen, Coat::banded(key.caste, band), load)
}

/// The same, in a whole coat rather than in a band colour. Only the tests want
/// this: it is how they draw a queen in somebody else's dark and fur to show
/// that the sheet is carrying hers.
fn cell_mesh_in(key: SpriteKey, pollen: f32, coat: Coat, load: Color32) -> Mesh {
    let cell = key.tier.cell() as f32;
    let centre = pos2(cell / 2.0, cell / 2.0);
    let s = scale_for(key.tier.baked(key.caste));
    let lod = match key.tier {
        Tier::Simple => Lod::Simple,
        Tier::Blob => Lod::Blob,
    };
    let wings = cell_wings(key);
    let lit = |c: Color32, _: f32| c;
    let mut mesh = Mesh::default();
    let bee = Bee {
        lit: &lit,
        light: 1.0,
        key_side: 0.0,
        pose: if key.top {
            Pose::Top { heading: 0.0 }
        } else {
            Pose::Side { dir: 1.0 }
        },
        beat: match wings {
            // `flap` is `sin(beat * 26)`, so one beat is `TAU / 26` of it.
            Wings::Beat(k) => k as f32 * TAU / 26.0 / key.tier.beats() as f32,
            Wings::Folded => 0.0,
        },
        pollen,
        pollen_color: load,
        wing: match wings {
            Wings::Folded => 0.0,
            Wings::Beat(_) => 1.0,
        },
        walk: 0.0,
        gait: 0.0,
        tongue: 0.0,
        coat,
        caste: key.caste,
    };
    body(&mut mesh, centre, s, &bee, lod, key.tier.look());
    mesh
}

/// The two colours the cell is probed with, which bracket the channel range so
/// that a run's dependence on a bee's own colours falls straight out of the
/// difference. Black and white and not a pair of unlikely sentinels: the
/// question is no longer "is this colour the one I planted?" but "how much did
/// this colour move when I moved the bee's?", and the widest possible move is
/// the one that answers it with the least rounding.
const PROBE_LO: Color32 = Color32::from_rgb(0, 0, 0);
const PROBE_HI: Color32 = Color32::from_rgb(255, 255, 255);

/// What one run of triangles is made of: how much of it is the coat's band,
/// how much is the load's colour, and what is left over that no bee can change.
///
/// This is the whole of the sheet's correctness. A cell has to know which of
/// its texels must stay tintable, and the obvious way to find out — plant a
/// sentinel colour in place of the coat and see which triangles come out
/// wearing it — only finds the ones painted in the band *exactly*. The
/// band-edge arcs are `mix(band_col, coat.band, 1 - hump)` over a `band_col`
/// that is itself part of the way to the band, so they are not equal to it,
/// fell through to the fixed layer, and were baked in a worker's amber on
/// every bee in the game. That was 22% of the sheet's ink.
///
/// Every colour the drawing builds out of the two is an affine function of
/// them — `mix` is a lerp and nothing else touches them — so drawing the cell
/// at two known values of a colour solves for the dependence exactly, per
/// channel, with no guessing about which mixes exist. That the relationship
/// really is affine is not assumed: a fourth drawing in the bee's real colours
/// is predicted from the solution and checked against what the drawing
/// actually emitted, which is the assertion that would catch a colour built
/// some other way.
///
/// Working in egui's *premultiplied* colours is what makes the answer directly
/// usable. A run of alpha `a` whose colour is `(1 - w)·fixed + w·band` has
/// premultiplied components `a(1-w)·fixed + a·w·band`, so probing the band
/// from 0 to 255 moves each component by exactly `a·w` — which is the alpha
/// the band's own mask wants, and what is left, `a - a·w`, is the alpha the
/// fixed layer wants over colour components that are already `a(1-w)·fixed`.
/// Nothing has to be divided out, and a split run costs no extra quad: it goes
/// into the coat's mask and the trim in the proportions it is made of, and the
/// two composite back to the vector colour because the coat's quad is drawn
/// first and is opaque under the arcs.
#[derive(Clone, Copy, Debug)]
struct Mixture {
    /// The run's alpha, as the drawing emitted it.
    alpha: u8,
    /// How much of `alpha` the coat's band accounts for: `alpha` for a run
    /// painted in the band itself, 0 for one that does not involve it.
    band: u8,
    /// The same for the load's colour.
    load: u8,
    /// What is left, premultiplied: the run's fixed colour at the alpha the
    /// two tints do not account for.
    fixed: Color32,
}

/// Solve one run, given the same triangle drawn at the low probe, at the high
/// band probe, at the high load probe, and in the bee's real colours — which
/// are her *caste's*, passed in as `real_band` because the queen's are not a
/// worker's.
fn mixture(
    lo: Color32,
    band: Color32,
    load: Color32,
    real: Color32,
    // Only the debug-only prediction below reads this, and `debug_assert!`
    // still mentions `real` in release where a `cfg` block does not.
    #[cfg_attr(not(debug_assertions), allow(unused_variables))] real_band: Color32,
) -> Mixture {
    debug_assert!(
        band.a() == lo.a() && load.a() == lo.a() && real.a() == lo.a(),
        "a run's alpha moved with the bee's colours: {lo:?} {band:?} {load:?} {real:?}"
    );
    // The probes are 0 and 255, so the rise *is* the slope, in the same units
    // as the alpha. Taken as the mean of the three channels because `mix`
    // truncates rather than rounds and so each channel can land a step short.
    let slope = |hi: Color32| {
        let d = [
            hi.r() as i32 - lo.r() as i32,
            hi.g() as i32 - lo.g() as i32,
            hi.b() as i32 - lo.b() as i32,
        ];
        debug_assert!(
            d.iter().all(|v| (v - d[0]).abs() <= 2),
            "a run's channels do not move together, so its colour is not a \
             blend of the bee's: {lo:?} -> {hi:?}"
        );
        ((d[0] + d[1] + d[2] + 1) / 3).clamp(0, 255) as u8
    };
    let m = Mixture {
        alpha: lo.a(),
        band: slope(band),
        load: slope(load),
        fixed: lo,
    };
    debug_assert!(
        m.band == 0 || m.load == 0,
        "a run blends the coat into the load, which no quad can carry: {m:?}"
    );
    debug_assert!(
        m.band as u16 + m.load as u16 <= m.alpha as u16 + 2,
        "a run claims more tint than it has alpha: {m:?}"
    );
    debug_assert!(
        m.load == 0 || m.load as u16 + 2 >= m.alpha as u16,
        "a run is part load and part something else. The load's quad is drawn \
         last, so there is nothing underneath it for the rest to come from: {m:?}"
    );
    // The check that the drawing's colours really are affine in the bee's: a
    // fourth evaluation, at the colours the bake actually uses, predicted from
    // the three above. Three steps of slack, because every `mix` on the way
    // truncates and the arcs are two deep.
    #[cfg(debug_assertions)]
    {
        let want = |fixed: u8, b: u8, l: u8| {
            fixed as u16 + (m.band as u16 * b as u16 + m.load as u16 * l as u16) / 255
        };
        let (wb, wl) = (real_band, POLLEN_UNKNOWN);
        for (f, b, l, got) in [
            (lo.r(), wb.r(), wl.r(), real.r()),
            (lo.g(), wb.g(), wl.g(), real.g()),
            (lo.b(), wb.b(), wl.b(), real.b()),
        ] {
            let pred = want(f, b, l);
            debug_assert!(
                pred.abs_diff(got as u16) <= 3,
                "a run's colour is not a blend of the bee's: predicted {pred} \
                 from {m:?}, the drawing emitted {got}"
            );
        }
    }
    m
}

/// The triangles of one cell, split into the groups the rasteriser composites.
///
/// The cell is taken from the *vector drawing itself* rather than from anything
/// authored here, which is the whole point: there is one bee, and the sheet is
/// a photograph of her. She is drawn four times over the same geometry — the
/// geometry does not depend on the colours, so every drawing emits the same
/// triangles in the same order — and [`Mixture`] reads off each run what share
/// of it belongs to which layer.
fn cell_layers(key: SpriteKey) -> Vec<super::sprite::Layer> {
    let pollen = cell_pollen(key);
    let at = |band, load| cell_mesh(key, pollen, band, load);
    // The fourth drawing is in this caste's own colours — the queen's chestnut
    // and not a worker's amber — because that is what the affine check below
    // is predicting, and because the dark and the fur it is drawn with are now
    // hers too. See [`Coat::dark`].
    let real_band = key.caste.coat().band;
    let meshes = [
        at(PROBE_LO, PROBE_LO),
        at(PROBE_HI, PROBE_LO),
        at(PROBE_LO, PROBE_HI),
        at(real_band, POLLEN_UNKNOWN),
    ];
    debug_assert!(
        meshes
            .iter()
            .all(|m| m.indices.len() == meshes[0].indices.len()),
        "the bakes should differ only in colour"
    );
    let shades = |t: usize| {
        let c = |m: &Mesh| m.vertices[m.indices[t * 3] as usize].color;
        [c(&meshes[0]), c(&meshes[1]), c(&meshes[2]), c(&meshes[3])]
    };
    let corner = |t: usize| {
        let m = &meshes[0];
        [
            m.vertices[m.indices[t * 3] as usize].pos,
            m.vertices[m.indices[t * 3 + 1] as usize].pos,
            m.vertices[m.indices[t * 3 + 2] as usize].pos,
        ]
    };
    let mut layers = Vec::new();
    let n = meshes[0].indices.len() / 3;
    let mut i = 0;
    while i < n {
        let hue = shades(i);
        let mut j = i + 1;
        while j < n && shades(j) == hue {
            j += 1;
        }
        let tris: Vec<[Pos2; 3]> = (i..j).map(corner).collect();
        let m = mixture(hue[0], hue[1], hue[2], hue[3], real_band);
        // How much of this run belongs in the cell being baked. A run can be
        // in two of them at once: an arc part band and part fixed is drawn by
        // the coat's mask and the trim together, in those proportions.
        let share = match key.part {
            Part::Coat => m.band,
            Part::Pollen => m.load,
            Part::Trim(_) => m.alpha.saturating_sub(m.band).saturating_sub(m.load),
        };
        if share > 0 {
            layers.push(super::sprite::Layer::fill(
                match key.part {
                    // A mask: the colour arrives at draw time, per bee, and
                    // the alpha is how much of this run it is owed.
                    Part::Coat | Part::Pollen => {
                        Color32::from_rgba_premultiplied(share, share, share, share)
                    }
                    // The premultiplied remainder, which is already the fixed
                    // colour scaled by the alpha it is being given.
                    Part::Trim(_) => Color32::from_rgba_premultiplied(
                        m.fixed.r(),
                        m.fixed.g(),
                        m.fixed.b(),
                        share,
                    ),
                },
                tris,
            ));
        } else if m.alpha == 255 {
            // An opaque part drawn later hides this cell's content wherever it
            // falls, and the cell has to carry that hole or the layers come
            // back in the wrong order. A *translucent* one must not: the
            // drawing blends it over what is underneath, and erasing first
            // would let the background through twice.
            layers.push(super::sprite::Layer::hole(tris));
        }
        i = j;
    }
    layers
}

/// Which phase of the beat `beat` has reached, at a tier that keeps `n` of
/// them.
fn beat_phase(beat: f32, tier: Tier) -> usize {
    let n = tier.beats();
    let t = (beat * 26.0 / TAU).rem_euclid(1.0);
    ((t * n as f32) as usize).min(n - 1)
}

/// Draw one bee as two or three textured quads.
///
/// Eight vertices, or twelve with a load on her, against the forty-odd the
/// `Blob` fans cost and the hundred and fifty `Simple` does. Rotation is the
/// quad's four corners rather than every vertex of every fan, and the
/// tessellator has nothing left to do but copy them.
///
/// What a quad cannot carry is per-part shading. The vector drawing passes
/// `lit` a second factor per part — the head at 0.85, the dark tip at 0.7, the
/// eye at 0.4, the far basket at 0.65 — and a quad has one vertex colour, so
/// at bake time `lit` is the identity and every part of the cell is lit alike.
/// The flank factor survives because it is per *bee*; the part factor does
/// not. `Bee::light`, which the vector path uses only to hold the wing wash
/// above `0.45`, goes the same way: the wash is baked at full light.
fn sprites(mesh: &mut Mesh, p: Pos2, s: f32, bee: &Bee, tier: Tier) {
    let Bee {
        lit,
        key_side,
        pose,
        beat,
        pollen,
        pollen_color,
        wing,
        coat,
        caste,
        ..
    } = bee;
    // The cell was baked facing the way a bee built with `dir = -1` faces, which
    // is what both `Pose::Top` and a right-facing `Pose::Side` give. A bee
    // facing the other way is that picture mirrored; a bee on the comb is that
    // picture turned.
    let (angle, flip, top, dir) = match pose {
        Pose::Top { heading } => (*heading, false, true, -1.0),
        Pose::Side { dir } => (0.0, *dir < 0.0, false, -dir),
    };
    // The flank shading the vector path applies, which is the one factor of its
    // lighting a quad can carry: it is the same for the whole bee, so a view
    // with a key light does not see her flip brightness at the tier boundary.
    // The per-part factor is gone — see this function's doc.
    let n = (0.5 + 0.5 * key_side * dir).clamp(0.0, 1.0);
    let col = |c: Color32| lit(c, n);
    // A cell covers `cell` texels and the bee inside it is `baked` points of
    // radius, so a bee of radius `s * REACH` wants a quad this much across.
    let half = s * REACH * tier.cell() as f32 / (2.0 * tier.baked(*caste));
    let mut lay = |part: Part, color: Color32| {
        let key = SpriteKey {
            tier,
            top,
            caste: *caste,
            part,
        };
        quad(
            mesh,
            p,
            half,
            angle,
            flip,
            LAYOUT.packing.uv(key.slot()),
            color,
        );
    };
    lay(Part::Coat, col(coat.band));
    let wings = if *wing > 0.01 {
        Wings::Beat(beat_phase(*beat, tier))
    } else {
        Wings::Folded
    };
    // The fixed layer is baked in its own colours, so the vertex colour is only
    // the view's light and whatever fade it is applying — white, put through
    // the same lamp as everything else.
    lay(Part::Trim(wings), col(Color32::WHITE));
    if *pollen > 0.05 {
        lay(Part::Pollen, col(*pollen_color));
    }
}

/// One textured quad of half-extent `half`, turned by `angle` about `p` and
/// optionally mirrored left to right.
fn quad(
    mesh: &mut Mesh,
    p: Pos2,
    half: f32,
    angle: f32,
    flip: bool,
    uv: egui::Rect,
    color: Color32,
) {
    if color.a() == 0 {
        return;
    }
    let (sin, cos) = angle.sin_cos();
    let (left, right) = if flip {
        (uv.max.x, uv.min.x)
    } else {
        (uv.min.x, uv.max.x)
    };
    let base = mesh.vertices.len() as u32;
    for (cx, cy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let (x, y) = (cx * half, cy * half);
        mesh.vertices.push(Vertex {
            pos: pos2(p.x + x * cos - y * sin, p.y + x * sin + y * cos),
            uv: pos2(
                if cx < 0.0 { left } else { right },
                if cy < 0.0 { uv.min.y } else { uv.max.y },
            ),
            color,
        });
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::sprite;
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

    /// A context with the sheet on it, and one bee's sprite geometry out of a
    /// mesh that carries it.
    fn sheeted() -> egui::Context {
        let ctx = egui::Context::default();
        // Baking wants a frame's worth of context around it.
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        ctx
    }

    /// One bee drawn into a textured mesh, which is what the views now hand to
    /// `add`.
    fn sprite_mesh(ctx: &egui::Context, r: f32, caste: Caste, wing: f32, pollen: Color32) -> Mesh {
        let mut mesh = crowd(ctx);
        add(
            &mut mesh,
            pos2(200.0, 150.0),
            scale_for(r),
            &sample(caste, wing, pollen),
        );
        mesh
    }

    /// Every cell the drawing can ask for has to exist, be inside the page, and
    /// be nobody else's. A key that collided with another would not fail: it
    /// would quietly draw a drone's thorax on a queen, which is the kind of
    /// thing nobody looking at a crowd of eight-pixel bees would ever catch.
    #[test]
    fn the_sheet_gives_every_bee_a_cell_of_her_own() {
        let keys = keys();
        let mut seen = std::collections::HashMap::new();
        for key in &keys {
            let slot = key.slot();
            assert!(
                slot < CELLS,
                "{key:?} wants cell {slot} of a sheet holding {CELLS}"
            );
            if let Some(other) = seen.insert(slot, *key) {
                panic!("{key:?} and {other:?} both want cell {slot}");
            }
            let uv = LAYOUT.packing.uv(slot);
            assert!(
                uv.min.x >= 0.0 && uv.min.y >= 0.0 && uv.max.x <= 1.0 && uv.max.y <= 1.0,
                "{key:?} is packed at {uv:?}, off the page"
            );
            assert!(uv.width() > 0.0 && uv.height() > 0.0, "{key:?} is empty");
        }
        assert_eq!(seen.len(), keys.len());
        // And the white texel the vector path points at is not one of them.
        assert!(
            !seen.contains_key(&CELLS),
            "the white texel is sharing a cell with a bee"
        );
    }

    /// Composite a stack of cell images the way the drawing stacks their
    /// quads: source-over, in layer order, on premultiplied colour.
    fn stack(cell: usize, imgs: &[egui::ColorImage]) -> Vec<Color32> {
        let mut out = vec![Color32::TRANSPARENT; cell * cell];
        for img in imgs {
            for (dst, src) in out.iter_mut().zip(&img.pixels) {
                let keep = 1.0 - src.a() as f32 / 255.0;
                let f = |a: u8, b: u8| (a as f32 + b as f32 * keep).round().min(255.0) as u8;
                *dst = Color32::from_rgba_premultiplied(
                    f(src.r(), dst.r()),
                    f(src.g(), dst.g()),
                    f(src.b(), dst.b()),
                    f(src.a(), dst.a()),
                );
            }
        }
        out
    }

    /// The cell a bee's sprite is actually assembled from, given the layers she
    /// is drawn in — Coat and Trim for an unladen bee, and the baskets on top
    /// of those for a laden one.
    fn assembled(key: SpriteKey, parts: &[Part]) -> Vec<Color32> {
        let cell = key.tier.cell();
        let imgs: Vec<egui::ColorImage> = parts
            .iter()
            .map(|&part| sprite::rasterise([cell, cell], &cell_layers(SpriteKey { part, ..key })))
            .collect();
        stack(cell, &imgs)
    }

    /// The vector drawing the cell is cut from, as a silhouette: every triangle
    /// `body` emitted, filled opaque. What the sprite has to cover.
    fn silhouette(key: SpriteKey, pollen: f32) -> Vec<Color32> {
        let cell = key.tier.cell();
        let plain = cell_mesh(key, pollen, key.caste.coat().band, POLLEN_UNKNOWN);
        let tris: Vec<[Pos2; 3]> = plain
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                [
                    plain.vertices[t[0] as usize].pos,
                    plain.vertices[t[1] as usize].pos,
                    plain.vertices[t[2] as usize].pos,
                ]
            })
            .collect();
        sprite::rasterise([cell, cell], &[sprite::Layer::fill(Color32::WHITE, tris)]).pixels
    }

    /// Every bee the sheet draws, in both of the states `sprites` puts her in.
    fn every_cell_bee() -> impl Iterator<Item = SpriteKey> {
        Tier::each().into_iter().flat_map(|tier| {
            [false, true].into_iter().flat_map(move |top| {
                [Caste::Worker, Caste::Drone, Caste::Queen]
                    .into_iter()
                    .map(move |caste| SpriteKey {
                        tier,
                        top,
                        caste,
                        part: Part::Coat,
                    })
            })
        })
    }

    /// Most bees on a comb are carrying nothing, so the unladen bee is the
    /// common case — and she is the one the sheet can get wrong without anyone
    /// noticing, because she is assembled from two of the three layers.
    ///
    /// The baskets used to be baked into every cell. In the Coat and the Trim
    /// cells they were an opaque run belonging to somebody else, so they
    /// punched a hole; a laden bee's Pollen quad filled it back in and an
    /// unladen bee's — which is never drawn at all — did not. Every bee on the
    /// comb without a load had a basket-shaped bite out of her abdomen.
    ///
    /// Neither of the other two cell tests could see it: one looks only at the
    /// ink's bounding box and its total, and the other unions all three layers
    /// back together, which fills the hole in. This one compares the stack of
    /// layers an unladen bee is actually drawn from against the vector bee it
    /// is cut from, texel by texel.
    #[test]
    fn an_unladen_sprite_bee_has_no_bite_taken_out_of_her() {
        for base in every_cell_bee() {
            for wings in [Wings::Folded, Wings::Beat(0)] {
                let key = SpriteKey {
                    part: Part::Trim(wings),
                    ..base
                };
                let cell = key.tier.cell();
                let drawn = assembled(key, &[Part::Coat, Part::Trim(wings)]);
                let want = silhouette(key, 0.0);
                // Only where the vector drawing is *solid*: an edge texel is a
                // question of rounding, and the two paths round it in their own
                // ways.
                let holes: Vec<(usize, usize)> = drawn
                    .iter()
                    .zip(&want)
                    .enumerate()
                    .filter(|(_, (got, should))| should.a() == 255 && got.a() == 0)
                    .map(|(i, _)| (i % cell, i / cell))
                    .collect();
                assert!(
                    holes.is_empty(),
                    "an unladen {key:?} is missing {} texels the vector bee \
                     fills, starting at {:?}",
                    holes.len(),
                    holes[0]
                );
            }
        }
    }

    /// And the laden one is the same drawing with her load on top, which is
    /// only true because nothing in `body` is drawn over the baskets. If
    /// anything ever is, the Pollen cell will need a hole in it and this is
    /// what will say so.
    #[test]
    fn a_laden_sprite_bee_wears_her_baskets_on_the_outside() {
        for base in every_cell_bee() {
            let key = SpriteKey {
                part: Part::Pollen,
                ..base
            };
            let layers = cell_layers(key);
            let fills: Vec<usize> = layers
                .iter()
                .enumerate()
                .filter(|(_, l)| !l.erase)
                .map(|(i, _)| i)
                .collect();
            assert_eq!(
                fills.len(),
                1,
                "{key:?} bakes its baskets in {} runs",
                fills.len()
            );
            assert_eq!(
                fills[0],
                layers.len() - 1,
                "{key:?} has {} layers after its baskets, so something is drawn \
                 over them and the cell needs a hole it has not got",
                layers.len() - 1 - fills[0]
            );
            // And the whole bee comes out as the vector bee with her load on.
            let drawn = assembled(key, &[Part::Coat, Part::Trim(Wings::Folded), Part::Pollen]);
            let want = silhouette(key, 1.0);
            let cell = key.tier.cell();
            for (i, (got, should)) in drawn.iter().zip(&want).enumerate() {
                assert!(
                    should.a() != 255 || got.a() > 0,
                    "a laden {key:?} is missing the texel at ({}, {})",
                    i % cell,
                    i / cell
                );
            }
        }
    }

    /// Every coat the game puts on a bee, and one no bee wears, so that a
    /// colour far from the worker's amber cannot hide a dependence on it.
    const COATS: [(&str, Color32); 5] = [
        ("worker amber", Coat::WORKER.band),
        // comb.rs's QUEEN, WAGGLE and DRONE: the three colours the comb uses
        // to say which bee this is and what she is doing. The queen's is her
        // own coat's band rather than a number written out again here, so
        // that she is tested in the colour she is actually drawn in.
        ("queen chestnut", Coat::QUEEN.band),
        ("dancer orange", Color32::from_rgb(250, 88, 26)),
        ("drone dark", Color32::from_rgb(70, 58, 44)),
        ("nobody's blue", Color32::from_rgb(40, 90, 230)),
    ];

    /// The bee the cell is cut from, in her real colours: every run `body`
    /// emitted, rasterised in the colour it was emitted in. This is the
    /// drawing the sprite has to reproduce.
    fn vector_cell(key: SpriteKey, pollen: f32, band: Color32, load: Color32) -> Vec<Color32> {
        let mesh = cell_mesh(key, pollen, band, load);
        let n = mesh.indices.len() / 3;
        let shade = |t: usize| mesh.vertices[mesh.indices[t * 3] as usize].color;
        let corner = |t: usize| {
            [
                mesh.vertices[mesh.indices[t * 3] as usize].pos,
                mesh.vertices[mesh.indices[t * 3 + 1] as usize].pos,
                mesh.vertices[mesh.indices[t * 3 + 2] as usize].pos,
            ]
        };
        let mut layers = Vec::new();
        let mut i = 0;
        while i < n {
            let hue = shade(i);
            let mut j = i + 1;
            while j < n && shade(j) == hue {
                j += 1;
            }
            layers.push(sprite::Layer::fill(hue, (i..j).map(corner).collect()));
            i = j;
        }
        let c = key.tier.cell();
        sprite::rasterise([c, c], &layers).pixels
    }

    /// The same bee out of the sheet: her quads, in the order `sprites` lays
    /// them, each tinted the way its vertex colour tints it.
    fn sprite_cell(key: SpriteKey, pollen: f32, band: Color32, load: Color32) -> Vec<Color32> {
        let cell = key.tier.cell();
        let Part::Trim(wings) = key.part else {
            panic!("ask for a bee by her wings")
        };
        let mut quads = vec![(Part::Coat, band), (Part::Trim(wings), Color32::WHITE)];
        if pollen > 0.05 {
            quads.push((Part::Pollen, load));
        }
        let mut out = vec![Color32::TRANSPARENT; cell * cell];
        for (part, tint) in quads {
            let img = sprite::rasterise([cell, cell], &cell_layers(SpriteKey { part, ..key }));
            let t = tint.to_array().map(|v| v as f32 / 255.0);
            for (dst, src) in out.iter_mut().zip(&img.pixels) {
                let keep = 1.0 - src.a() as f32 / 255.0 * t[3];
                let (s, d) = (src.to_array(), dst.to_array());
                let f = |i: usize| {
                    (s[i] as f32 * t[i] + d[i] as f32 * keep)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                *dst = Color32::from_rgba_premultiplied(f(0), f(1), f(2), f(3));
            }
        }
        out
    }

    /// The property the sheet exists to have, and the one that subsumes every
    /// question about which triangle belongs to which layer: **a sprite bee is
    /// the vector bee's colours**, whatever colours she was given.
    ///
    /// This is checked in ΔE₀₀ rather than in raw channels because that is
    /// what [`crate::cielab`] exists for and what the comb's palette is held
    /// to elsewhere: a difference under 1 is below the threshold of vision
    /// under ideal conditions. The sheet is held to 1.0 on the mean over the
    /// bee and 3.0 on any one texel, the single-texel allowance being for the
    /// run boundaries, where the two paths antialias in different orders — the
    /// sprite composites each layer into its own cell and then composites the
    /// cells, where the vector draws every run into one image.
    ///
    /// The colours include one no bee wears. An error proportional to how far
    /// the coat is from the worker's amber is exactly what baking a derived
    /// colour produces, and a test that only ever asked about ambers would not
    /// see it.
    ///
    /// It is also the test that holds the *per-caste* coats together. Since
    /// the sheet began baking each caste's cells in that caste's own dark,
    /// fur and sheen (see [`Coat::dark`]), the reference this is measured
    /// against — `cell_mesh`, which builds her coat with
    /// `Coat::banded(key.caste, band)` — is a queen in a queen's colours and
    /// a worker in a worker's, so every one of the five bands below is now
    /// drawn over three different sets of fixed colours.
    /// [`a_queen_s_cells_are_baked_in_her_own_dark_and_fur`] is the other
    /// half of that: it says the sheet took *hers* and not a worker's.
    #[test]
    fn a_sprite_bee_is_the_vector_bee_s_colours() {
        use crate::cielab::delta_e;
        let load = Color32::from_rgb(214, 196, 60);
        let mut worst = (0.0f64, String::new());
        let mut worst_mean = (0.0f64, String::new());
        for tier in Tier::each() {
            for top in [false, true] {
                for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
                    for wings in [Wings::Folded, Wings::Beat(0)] {
                        for pollen in [0.0f32, 1.0] {
                            for (name, band) in COATS {
                                let key = SpriteKey {
                                    tier,
                                    top,
                                    caste,
                                    part: Part::Trim(wings),
                                };
                                let got = sprite_cell(key, pollen, band, load);
                                let want = vector_cell(key, pollen, band, load);
                                let (mut sum, mut n) = (0.0f64, 0.0f64);
                                for (g, w) in got.iter().zip(&want) {
                                    // Only where the drawing is solid: an edge
                                    // texel is a question of rounding, and a
                                    // ΔE against a half-transparent colour is
                                    // a ΔE against the page behind it.
                                    if w.a() != 255 || g.a() != 255 {
                                        continue;
                                    }
                                    let d = delta_e((g.r(), g.g(), g.b()), (w.r(), w.g(), w.b()));
                                    sum += d;
                                    n += 1.0;
                                    if d > worst.0 {
                                        worst = (d, format!("{key:?} {name} pollen {pollen}"));
                                    }
                                }
                                assert!(n > 0.0, "{key:?} drew nothing");
                                let mean = sum / n;
                                if mean > worst_mean.0 {
                                    worst_mean = (mean, format!("{key:?} {name} pollen {pollen}"));
                                }
                            }
                        }
                    }
                }
            }
        }
        println!("worst texel dE00 {:.3} at {}", worst.0, worst.1);
        println!("worst mean dE00 {:.3} at {}", worst_mean.0, worst_mean.1);
        assert!(
            worst_mean.0 <= 1.0,
            "a sprite bee averages dE00 {:.2} from the vector bee at {}",
            worst_mean.0,
            worst_mean.1
        );
        assert!(
            worst.0 <= 3.0,
            "a sprite bee is dE00 {:.2} from the vector bee at one texel of {}",
            worst.0,
            worst.1
        );
    }

    /// Nobody on this project can see the screen, so the only evidence that a
    /// cell holds a bee rather than a blank, a smear or something pressed up
    /// against its own edge is a look at the texels.
    ///
    /// Three things are checked of every cell: the gutter is clear, so that
    /// the sampler blending across a boundary cannot find the neighbour; there
    /// is real ink in it, with enough opaque texels to be a drawing; and the
    /// ink is centred, because the quad is drawn about the bee's own centre
    /// and a cell whose bee sat off to one side would read as a crowd that had
    /// slipped sideways.
    #[test]
    fn every_baked_cell_holds_a_centred_bee_clear_of_its_edges() {
        // Where a whole bee's ink ends up, gathered across the layers she is
        // drawn in: a single layer is a part of her and is off-centre by
        // design, but the stack of them is the animal, and the quad is drawn
        // about her centre.
        let mut whole: std::collections::HashMap<(usize, bool, usize), egui::Rect> =
            std::collections::HashMap::new();
        for (key, layers) in keys().into_iter().zip(bake_cells()) {
            let cell = key.tier.cell();
            let img = sprite::rasterise([cell, cell], &layers);
            let gut = gutter(cell).floor() as usize;
            let mut ink = egui::Rect::NOTHING;
            let mut solid = 0;
            let mut lit = 0;
            for y in 0..cell {
                for x in 0..cell {
                    let a = img.pixels[y * cell + x].a();
                    if a == 0 {
                        continue;
                    }
                    lit += 1;
                    if a >= 200 {
                        solid += 1;
                    }
                    ink.extend_with(pos2(x as f32, y as f32));
                    assert!(
                        x >= gut && y >= gut && x < cell - gut && y < cell - gut,
                        "{key:?} has ink at ({x}, {y}) in a {cell}-texel cell's {gut}-texel gutter"
                    );
                }
            }
            assert!(lit >= 4, "{key:?} came out all but empty: {lit} texels");
            assert!(
                solid >= 1,
                "{key:?} is a smear: not one of its {lit} texels is opaque"
            );
            // The baskets hang off her hind legs and the wings reach behind
            // her; what has to sit in the middle of the cell is the bee.
            if !matches!(key.part, Part::Pollen) {
                let slot = (key.tier.cell(), key.top, key.caste as usize);
                let box_ = whole.entry(slot).or_insert(egui::Rect::NOTHING);
                *box_ = box_.union(ink);
            }
        }
        assert_eq!(whole.len(), Tier::each().len() * VIEWS * CASTES);
        for ((cell, top, caste), ink) in whole {
            let cell = cell as f32;
            let mid = cell / 2.0 - 0.5;
            let off = (ink.center() - pos2(mid, mid)).length();
            assert!(
                off <= cell / 6.0,
                "a {cell}-texel top={top} caste {caste} is baked {off} texels \
                 off the centre of her cell"
            );
            // And she fills it: a bee rattling around in a cell is resolution
            // thrown away, which is the only thing the sheet has to spend.
            let fill = ink.width().max(ink.height()) / cell;
            assert!(
                (0.55..=1.0).contains(&fill),
                "a {cell}-texel top={top} caste {caste} fills {fill} of her cell"
            );
        }
    }

    /// The sheet is baked once and kept. Rebaking it would be worse than the
    /// drawing it replaced: it rasterises sixty-six cells by hand.
    #[test]
    fn the_sheet_is_baked_once_however_many_frames_are_drawn() {
        let ctx = sheeted();
        for _ in 0..10 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                for i in 0..20 {
                    let mut mesh = crowd(ui.ctx());
                    add(
                        &mut mesh,
                        pos2(10.0 + i as f32, 20.0),
                        scale_for(7.0),
                        &sample(Caste::Worker, 1.0, POLLEN_UNKNOWN),
                    );
                    ui.painter().add(Shape::mesh(mesh));
                }
            });
        }
        assert_eq!(
            sprite::bakes(&ctx, "bee_sprites"),
            1,
            "ten frames of bees baked the sheet more than once"
        );
    }

    /// The whole justification for the sheet, in one number. A blob was forty
    /// vertices and a simple bee a hundred and fifty; both are now a stack of
    /// quads, and the stack is three high only because the coat and the pollen
    /// are tinted rather than baked.
    #[test]
    fn a_sprite_bee_is_a_dozen_vertices_at_most() {
        let ctx = sheeted();
        for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
            for wing in [0.0, 1.0] {
                for r in [3.0, 7.0] {
                    let loaded = sprite_mesh(&ctx, r, caste, wing, Color32::from_rgb(230, 200, 90));
                    assert!(
                        loaded.vertices.len() <= 12,
                        "a {caste:?} at radius {r} with pollen cost {} vertices",
                        loaded.vertices.len()
                    );
                    let mut empty = sample(caste, wing, POLLEN_UNKNOWN);
                    empty.pollen = 0.0;
                    let mut bare = crowd(&ctx);
                    add(&mut bare, pos2(200.0, 150.0), scale_for(r), &empty);
                    assert!(
                        bare.vertices.len() <= 8,
                        "an unladen {caste:?} at radius {r} cost {} vertices",
                        bare.vertices.len()
                    );
                }
            }
        }
        // And at the scale the sheet was built for.
        let mut crowd_mesh = crowd(&ctx);
        for i in 0..500 {
            add(
                &mut crowd_mesh,
                pos2((i % 25) as f32 * 8.0, (i / 25) as f32 * 8.0),
                scale_for(3.0),
                &sample(Caste::Worker, 1.0, POLLEN_UNKNOWN),
            );
        }
        let n = crowd_mesh.vertices.len();
        assert!(n < 8_000, "five hundred blobs cost {n} vertices");
    }

    /// The ladder's promise survives the change of medium: a bee given less
    /// room still never costs more. The sprite tiers are flat against each
    /// other rather than stepped, which is the point of them, so this is the
    /// weaker "never more" and not the vector path's strict "always less".
    #[test]
    fn a_smaller_sprite_bee_never_costs_more_than_a_larger_one() {
        let ctx = sheeted();
        for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
            for wing in [0.0, 1.0] {
                let cost = |r: f32| {
                    sprite_mesh(&ctx, r, caste, wing, POLLEN_UNKNOWN)
                        .vertices
                        .len()
                };
                let (blob, simple, full) = (cost(3.0), cost(7.0), cost(15.0));
                assert!(
                    blob <= simple && simple < full,
                    "{caste:?} wing {wing} cost {blob}/{simple}/{full} vertices \
                     at blob/simple/full"
                );
            }
        }
    }

    /// G3 made the basket's colour say what she is carrying. Baking it into the
    /// cell would have thrown that away for four vertices, so it is a white
    /// mask with the colour on the vertices — and this is the test that says
    /// so, because nothing else would notice a basket going permanently amber.
    #[test]
    fn a_sprite_bee_still_carries_the_colour_of_her_load() {
        let ctx = sheeted();
        let hues = [
            Color32::from_rgb(240, 200, 60),
            Color32::from_rgb(60, 90, 220),
            Color32::from_rgb(40, 180, 70),
        ];
        let mut seen: Vec<Vec<Color32>> = Vec::new();
        for hue in hues {
            let mesh = sprite_mesh(&ctx, 3.0, Caste::Worker, 0.0, hue);
            let cols: Vec<Color32> = mesh.vertices.iter().map(|v| v.color).collect();
            assert!(
                cols.contains(&hue),
                "a basket of {hue:?} was drawn in {cols:?}"
            );
            seen.push(cols);
        }
        assert!(
            seen[0] != seen[1] && seen[1] != seen[2],
            "three different loads came out the same colour"
        );
        // And the coat is hers too, not the cell's.
        let mut gold = sample(Caste::Worker, 0.0, POLLEN_UNKNOWN);
        let band = Color32::from_rgb(30, 160, 210);
        gold.coat = Coat::banded(Caste::Worker, band);
        let mut mesh = crowd(&ctx);
        add(&mut mesh, pos2(50.0, 50.0), scale_for(3.0), &gold);
        assert!(
            mesh.vertices.iter().any(|v| v.color == band),
            "a job-coloured bee lost her coat to the sheet"
        );
    }

    /// A queen among her daughters is the one thing a player is looking for on
    /// a frame, and at blob size she is a different shape rather than a
    /// different colour — so she has to be a different cell.
    #[test]
    fn a_queen_is_still_her_own_bee_at_sprite_size() {
        let ctx = sheeted();
        let uvs = |caste| -> Vec<egui::Pos2> {
            sprite_mesh(&ctx, 3.0, caste, 0.0, POLLEN_UNKNOWN)
                .vertices
                .iter()
                .map(|v| v.uv)
                .collect()
        };
        let worker = uvs(Caste::Worker);
        for other in [Caste::Queen, Caste::Drone] {
            assert_ne!(
                uvs(other),
                worker,
                "a {other:?} is being drawn out of a worker's cell"
            );
        }
    }

    /// And the switch really switches: off, the mesh has no texture on it and
    /// the geometry is the vector bee's, to the vertex.
    #[test]
    fn turning_the_sheet_off_gives_the_vector_bee_back() {
        let ctx = sheeted();
        set_sprites(&ctx, false);
        assert!(sheet(&ctx).is_none(), "the sheet is still on offer");
        for r in [3.0, 7.0, 15.0] {
            let off = sprite_mesh(&ctx, r, Caste::Worker, 1.0, POLLEN_UNKNOWN);
            let plain = bee_mesh(r, Caste::Worker, 1.0, POLLEN_UNKNOWN);
            assert_eq!(
                off.vertices.len(),
                plain.vertices.len(),
                "at radius {r} the switch did not give the vector bee back"
            );
        }
        set_sprites(&ctx, true);
        let on = sprite_mesh(&ctx, 3.0, Caste::Worker, 1.0, POLLEN_UNKNOWN);
        assert!(on.vertices.len() <= 12, "the switch did not come back on");
    }

    /// A mesh carries one texture, so a crowd of mixed tiers would be two
    /// meshes and two draw calls — except that the sheet keeps an opaque white
    /// texel for the vector path to point at. One buffer, both drawings, and
    /// the near bees still drawn after the far ones.
    #[test]
    fn a_crowd_of_mixed_sizes_is_still_one_mesh() {
        let ctx = sheeted();
        let shapes = frame(|_| {});
        drop(shapes);
        let mut mesh = crowd(&ctx);
        for (i, r) in [3.0_f32, 7.0, 15.0, 40.0].into_iter().enumerate() {
            add(
                &mut mesh,
                pos2(40.0 + i as f32 * 80.0, 100.0),
                scale_for(r),
                &sample(Caste::Worker, 1.0, POLLEN_UNKNOWN),
            );
        }
        let white = LAYOUT.white;
        let big = mesh.vertices.iter().filter(|v| v.uv == white).count();
        let full = verts(15.0, Caste::Worker, 1.0) + verts(40.0, Caste::Worker, 1.0);
        assert_eq!(
            big, full,
            "the vector bees in a textured mesh are not all on the white texel"
        );
        assert!(
            mesh.vertices.len() > big,
            "nothing in the crowd was drawn from the sheet"
        );
    }

    /// The sprite has to fill the room it is given like the drawing it
    /// replaced. It reaches a little further, because a cell is square and a
    /// beating wing reaches into its corner, but it cannot swell or shrink
    /// against the hole the caller left for it.
    #[test]
    fn a_sprite_bee_fits_the_room_she_is_given() {
        let ctx = sheeted();
        let mut last = 0.0;
        for r in [3.0_f32, 4.9, 5.0, 9.0] {
            let mesh = sprite_mesh(&ctx, r, Caste::Worker, 1.0, POLLEN_UNKNOWN);
            let b = Shape::mesh(mesh).visual_bounding_rect();
            let half = b.width().max(b.height()) / 2.0;
            assert!(
                half <= r * 1.45,
                "{:?} at radius {r} reached {half} points",
                lod_for(r)
            );
            assert!(
                half >= r * 0.9,
                "{:?} at radius {r} only reached {half} points",
                lod_for(r)
            );
            assert!(half > last, "a bee of radius {r} should outgrow the last");
            last = half;
            assert!(
                (b.center() - pos2(200.0, 150.0)).length() < r * 0.25,
                "{:?} at radius {r} is drawn off its own centre",
                lod_for(r)
            );
        }
    }

    /// The quad is a square with transparent margin in it, so its size says
    /// nothing about the bee's. This is the one that does: the ink in the cell
    /// is found, put through the same arithmetic the drawing puts the cell
    /// through, and measured against the vector bee it stands in for.
    ///
    /// It matters most for the queen. Her extra length is added behind the
    /// waist rather than scaled out of the drawing, so she overhangs the
    /// circle `scale_for` gave her by about half again — and she is the one
    /// bee a player is scanning a frame for. A queen quietly baked at her
    /// daughters' size would be the sheet's worst failure and the hardest to
    /// see.
    #[test]
    fn a_sprite_bee_is_the_size_of_the_bee_she_replaces() {
        let r = 7.0;
        for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
            let tier = Tier::Simple;
            let cell = tier.cell();
            let key = SpriteKey {
                tier,
                top: false,
                caste,
                part: Part::Trim(Wings::Folded),
            };
            let mut ink = egui::Rect::NOTHING;
            // Every layer she is drawn in, baskets included: the vector bee
            // measured against her is carrying a load too, and it is what
            // sticks out furthest sideways.
            for part in [Part::Coat, Part::Pollen, Part::Trim(Wings::Folded)] {
                let k = SpriteKey { part, ..key };
                let img = sprite::rasterise([cell, cell], &cell_layers(k));
                for y in 0..cell {
                    for x in 0..cell {
                        if img.pixels[y * cell + x].a() > 0 {
                            ink.extend_with(pos2(x as f32, y as f32));
                        }
                    }
                }
            }
            // A texel's centre, through the quad the drawing lays the cell on.
            let half = r * reach_of(caste) * cell as f32 / (cell as f32 - 2.0 * gutter(cell));
            let to_points = |t: f32| (t + 0.5) / cell as f32 * 2.0 * half - half;
            let w = to_points(ink.max.x) - to_points(ink.min.x);
            let h = to_points(ink.max.y) - to_points(ink.min.y);

            let b = Shape::mesh(bee_mesh(r, caste, 0.0, POLLEN_UNKNOWN)).visual_bounding_rect();
            for (what, drawn, want) in [("long", w, b.width()), ("wide", h, b.height())] {
                let ratio = drawn / want;
                assert!(
                    (0.85..=1.15).contains(&ratio),
                    "a {caste:?} sprite is drawn {drawn} {what} against the \
                     vector bee's {want} — {ratio} times"
                );
            }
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
            // Her own caste's, which `add` insists on: the sheet bakes a
            // queen's dark, fur and sheen into a queen's cells.
            coat: caste.coat(),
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

    /// One bee's geometry, at the scale that puts her radius at `r` points.
    fn bee_mesh(r: f32, caste: Caste, wing: f32, pollen_color: Color32) -> Mesh {
        let mut mesh = Mesh::default();
        add(
            &mut mesh,
            pos2(200.0, 150.0),
            scale_for(r),
            &sample(caste, wing, pollen_color),
        );
        mesh
    }

    /// The same, in a coat of the caller's choosing — which only a test
    /// wants, and only to draw the same bee twice and difference the two.
    ///
    /// Straight to [`body`] rather than through [`add`], because [`add`] is
    /// where the rule that a bee wears her own caste's dark and fur is
    /// enforced, and the whole point here is to break it on purpose.
    fn bee_mesh_in(r: f32, caste: Caste, coat: Coat, wing: f32) -> Mesh {
        let lit = |c: Color32, _: f32| c;
        let bee = Bee {
            lit: &lit,
            coat,
            ..sample(caste, wing, POLLEN_UNKNOWN)
        };
        let mut mesh = Mesh::default();
        let s = scale_for(r);
        body(&mut mesh, pos2(200.0, 150.0), s, &bee, lod_for(r), s);
        mesh
    }

    /// What a bee costs, in the unit a frame is actually billed in.
    fn verts(r: f32, caste: Caste, wing: f32) -> usize {
        bee_mesh(r, caste, wing, POLLEN_UNKNOWN).vertices.len()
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
        for r in [3.0, 7.0, 28.8] {
            let folded = verts(r, Caste::Worker, 0.0);
            let beating = verts(r, Caste::Worker, 1.0);
            assert!(
                folded < beating,
                "at radius {r} folded wings drew {folded} vertices against a beat's {beating}"
            );
        }
    }

    /// The baskets are painted in whatever colour the drawing is handed, so a
    /// view that knows the flower can show the flow.
    #[test]
    fn the_baskets_take_the_colour_they_are_given() {
        let odd = Color32::from_rgb(3, 251, 7);
        // At every tier, including the blob, where the load is the only thing
        // left of her job and so has the most work to do.
        for r in [3.0, 7.0, 28.8] {
            let shown = bee_mesh(r, Caste::Worker, 0.0, odd);
            let plain = bee_mesh(r, Caste::Worker, 0.0, POLLEN_UNKNOWN);
            assert!(
                has_colour(&shown, odd),
                "at radius {r} the load should be drawn in its own colour"
            );
            assert!(
                !has_colour(&plain, odd),
                "at radius {r} it shouldn't be, when it wasn't asked for"
            );
        }
    }

    /// Whether any vertex of the mesh is painted (near enough) this colour.
    fn has_colour(mesh: &Mesh, want: Color32) -> bool {
        mesh.vertices.iter().any(|v| near(v.color, want))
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

    /// Every bee in a view goes into one mesh, so the per-bee vertex count is a
    /// budget a few hundred bees will multiply. Reshaping the castes must not
    /// spend more of it.
    #[test]
    fn a_caste_costs_no_more_to_draw_than_a_worker() {
        let worker = verts(28.8, Caste::Worker, 1.0);
        for caste in [Caste::Drone, Caste::Queen] {
            let n = verts(28.8, caste, 1.0);
            assert!(
                n as f32 <= worker as f32 * 1.1,
                "a {caste:?} cost {n} vertices against a worker's {worker}"
            );
        }
    }

    /// Prints the per-bee vertex count at each tier, which is what a frame is
    /// billed. Run with `--ignored --nocapture` to read it off.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn vertex_counts() {
        for r in [3.0_f32, 7.0, 14.6, 15.0, 28.8, 40.0] {
            for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
                for wing in [0.0, 1.0] {
                    println!(
                        "r {r:>5} {:?} {caste:?} wing {wing}: {} vertices",
                        lod_for(r),
                        verts(r, caste, wing)
                    );
                }
            }
        }
    }

    /// A line too thin for the rasteriser to hold on to is drawn at the width
    /// it can hold, faded to keep its weight — and still as one quad, because
    /// the whole point of doing it this way is that it is free.
    ///
    /// A bee's legs are about half a point wide and she walks. Drawn as a
    /// sub-pixel opaque quad they shimmer and drop out between pixel centres,
    /// which is why egui's tessellator will not draw one either.
    #[test]
    fn a_line_too_thin_to_draw_is_widened_and_faded_instead() {
        let ink = Color32::from_rgba_unmultiplied(20, 30, 40, 200);
        for w in [0.4_f32, 0.5, 0.6, 0.7, HAIRLINE, 1.6, 3.0] {
            let mut mesh = Mesh::default();
            bar(&mut mesh, pos2(10.0, 10.0), pos2(30.0, 10.0), w, ink);
            assert_eq!(mesh.vertices.len(), 4, "a bar of {w} is still one quad");
            let ys: Vec<f32> = mesh.vertices.iter().map(|v| v.pos.y).collect();
            let drawn = ys.iter().cloned().fold(f32::MIN, f32::max)
                - ys.iter().cloned().fold(f32::MAX, f32::min);
            assert!(
                (drawn - w.max(HAIRLINE)).abs() < 1e-4,
                "a bar asked for {w} was drawn {drawn} wide"
            );
            let want = (200.0 * (w / HAIRLINE).min(1.0)).round() as u8;
            let got = mesh.vertices[0].color.a();
            assert_eq!(got, want, "a bar of {w} came out at alpha {got}");
        }
    }

    /// And the bee herself never asks for one that would vanish entirely: the
    /// thinnest thing she draws is an abdominal band at 0.4 pt, so the fade
    /// bottoms out at two fifths rather than at nothing, and needs no floor
    /// under it. Legs and antennae are drawn at `Full` only, where she is wide
    /// enough that they are faint rather than absent.
    #[test]
    fn a_small_bee_still_draws_her_legs_in_something_visible() {
        // The smallest bee that still has legs at all, and the band-only tiers
        // below her.
        for r in [FULL_FROM, 12.0, 14.6, 7.0] {
            let mesh = bee_mesh(r, Caste::Worker, 1.0, POLLEN_UNKNOWN);
            let faintest = mesh
                .vertices
                .iter()
                .map(|v| v.color.a())
                .filter(|&a| a > 0)
                .min()
                .unwrap_or(0);
            assert!(
                faintest >= 20,
                "at radius {r} the faintest thing drawn is alpha {faintest}"
            );
        }
    }

    /// The hairline is egui's own feather width, not a number picked here. If
    /// egui ever changes it, this is where it shows up.
    #[test]
    fn the_hairline_is_egui_s_own_feather_width() {
        let opts = egui::epaint::TessellationOptions::default();
        assert!(opts.feathering, "egui antialiases by default");
        assert_eq!(HAIRLINE, opts.feathering_size_in_pixels);
    }

    /// Every tier draws the *same animal*, smaller — so each one has to fit the
    /// room `scale_for` promised the caller — give or take the fifth of it that
    /// a beating wing has always reached past the body — and shrink with it.
    ///
    /// This is not a theoretical worry: the blob's abdomen was first written
    /// with its radii in body units rather than screen points, which left it
    /// the same size whatever room it was given and swelling out past the rest
    /// of her at the small end. Nothing else noticed.
    #[test]
    fn a_bee_of_every_tier_fits_the_room_she_is_given() {
        let extent = |r: f32| {
            let mesh = bee_mesh(r, Caste::Worker, 1.0, POLLEN_UNKNOWN);
            let b = Shape::mesh(mesh).visual_bounding_rect();
            (b.width().max(b.height()) / 2.0, b.center())
        };
        let mut last = 0.0;
        for r in [3.0_f32, 7.0, 15.0, 28.8] {
            let (half, centre) = extent(r);
            assert!(
                half <= r * 1.2,
                "{:?} at radius {r} reached {half} points",
                lod_for(r)
            );
            assert!(
                half >= r * 0.5,
                "{:?} at radius {r} only reached {half} points",
                lod_for(r)
            );
            assert!(half > last, "a bee of radius {r} should outgrow the last");
            last = half;
            assert!(
                (centre - pos2(200.0, 150.0)).length() < r,
                "{:?} at radius {r} is drawn off its own centre",
                lod_for(r)
            );
        }
    }

    /// The ladder is a promise to the call sites, so its boundaries are pinned
    /// rather than left to drift with whatever the drawing happens to need.
    #[test]
    fn the_ladder_steps_where_it_says_it_does() {
        assert_eq!(lod_for(0.0), Lod::Blob);
        assert_eq!(lod_for(BLOB_UNDER - 0.01), Lod::Blob);
        assert_eq!(lod_for(BLOB_UNDER), Lod::Simple);
        assert_eq!(lod_for(FULL_FROM - 0.01), Lod::Simple);
        assert_eq!(lod_for(FULL_FROM), Lod::Full);
        assert_eq!(lod_for(1000.0), Lod::Full);
        // And the comb's own bees, which is the case the thresholds were set
        // for: a frame on an ordinary window gives each bee about 15 points of
        // room, and must not be quietly demoted.
        assert_eq!(lod_for(15.0), Lod::Full);
        assert_eq!(lod_for(10.6), Lod::Full, "nor on a 1280-wide window");
    }

    /// The point of the ladder: less room buys less drawing, every step of the
    /// way and for every caste.
    #[test]
    fn a_smaller_bee_never_costs_more_than_a_larger_one() {
        for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
            for wing in [0.0, 1.0] {
                let blob = verts(3.0, caste, wing);
                let simple = verts(7.0, caste, wing);
                let full = verts(15.0, caste, wing);
                assert!(
                    blob < simple && simple < full,
                    "{caste:?} wing {wing} cost {blob}/{simple}/{full}                      vertices at blob/simple/full"
                );
            }
        }
    }

    /// The budget each tier was built to. A busy comb draws a few hundred bees
    /// and a browser frame has about 150k vertices in it to spend on the lot.
    #[test]
    fn each_tier_stays_inside_its_budget() {
        let full = verts(15.0, Caste::Worker, 1.0);
        assert!(full <= 330, "a full bee cost {full} vertices");
        let simple = verts(7.0, Caste::Worker, 1.0);
        assert!(
            (simple as f32) < full as f32 * 0.5,
            "a simple bee cost {simple} against a full one's {full}"
        );
        let blob = verts(3.0, Caste::Worker, 1.0);
        assert!(blob <= 48, "a blob cost {blob} vertices");
    }

    /// The whole reason `add` exists: a crowd is one buffer, and it costs what
    /// its bees cost and not a vertex more.
    #[test]
    fn a_crowd_goes_into_one_mesh() {
        let shapes = frame(|pt| {
            let mut mesh = Mesh::default();
            for i in 0..100 {
                add(
                    &mut mesh,
                    pos2(10.0 + (i % 10) as f32 * 30.0, 10.0 + (i / 10) as f32 * 28.0),
                    scale_for(12.0),
                    &sample(Caste::Worker, 1.0, POLLEN_UNKNOWN),
                );
            }
            pt.add(Shape::mesh(mesh));
        });
        assert_eq!(shapes.len(), 1, "a hundred bees should be one shape");
        let Shape::Mesh(mesh) = &shapes[0] else {
            panic!("a crowd should be a mesh")
        };
        let one = verts(12.0, Caste::Worker, 1.0);
        assert_eq!(
            mesh.vertices.len(),
            one * 100,
            "a hundred bees should cost a hundred bees"
        );
    }

    /// The queen as she was before this work: the comb's old `QUEEN` amber on
    /// a worker's dark and fur, with nothing glossy about her. Kept so that
    /// the measurements below have a *before* as well as an after, which is
    /// the only way to say that a change is an improvement rather than just a
    /// change.
    const QUEEN_BEFORE: Coat = Coat {
        band: Color32::from_rgb(246, 180, 82),
        dark: Coat::WORKER.dark,
        fuzz: Coat::WORKER.fuzz,
        gloss: 0.0,
    };

    fn rgb(c: Color32) -> (u8, u8, u8) {
        (c.r(), c.g(), c.b())
    }

    /// One bee as a view actually draws her at `Full`, rasterised: every run
    /// of the vector drawing, in the colour it was emitted in, composited in
    /// order, on a square big enough to hold a queen's overhang.
    ///
    /// The coat is an argument rather than taken from the caste so that the
    /// queen can be drawn in somebody else's colours — which is what the
    /// before-and-after below and the sheet's own test both need.
    fn painted(caste: Caste, coat: Coat) -> Vec<Color32> {
        const CELL: usize = 160;
        let lit = |c: Color32, _: f32| c;
        let bee = Bee {
            lit: &lit,
            light: 1.0,
            key_side: 0.0,
            pose: Pose::Top { heading: 0.0 },
            beat: 0.0,
            pollen: 0.0,
            pollen_color: POLLEN_UNKNOWN,
            wing: 0.0,
            walk: 0.0,
            gait: 0.0,
            tongue: 0.0,
            coat,
            caste,
        };
        let s = scale_for(32.0);
        let mut mesh = Mesh::default();
        body(
            &mut mesh,
            pos2(CELL as f32 / 2.0, CELL as f32 / 2.0),
            s,
            &bee,
            Lod::Full,
            s,
        );
        sprite::rasterise([CELL, CELL], &runs(&mesh)).pixels
    }

    /// A mesh cut into runs of one colour, which is how both the sheet and
    /// these measurements turn a drawing into layers.
    fn runs(mesh: &Mesh) -> Vec<sprite::Layer> {
        let n = mesh.indices.len() / 3;
        let shade = |t: usize| mesh.vertices[mesh.indices[t * 3] as usize].color;
        let corner = |t: usize| {
            [
                mesh.vertices[mesh.indices[t * 3] as usize].pos,
                mesh.vertices[mesh.indices[t * 3 + 1] as usize].pos,
                mesh.vertices[mesh.indices[t * 3 + 2] as usize].pos,
            ]
        };
        let mut layers = Vec::new();
        let mut i = 0;
        while i < n {
            let hue = shade(i);
            let mut j = i + 1;
            while j < n && shade(j) == hue {
                j += 1;
            }
            layers.push(sprite::Layer::fill(hue, (i..j).map(corner).collect()));
            i = j;
        }
        layers
    }

    /// What the whole animal averages to, over the texels she covers solidly.
    ///
    /// Averaged in sRGB rather than in light, which is the cruder of the two
    /// and the more conservative here: it pulls both bees towards the middle
    /// of their range. Useful against a *ground*, where one flat colour is
    /// being compared with another flat colour; useless between two bees,
    /// which is what [`mean_apart`] is for — a worker is pale amber cut by
    /// near-black stripes and averages to much the same muddy brown a queen
    /// of a quite different colour does.
    fn mean_ink(px: &[Color32]) -> (u8, u8, u8) {
        let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
        for c in px.iter().filter(|c| c.a() == 255) {
            r += c.r() as u64;
            g += c.g() as u64;
            b += c.b() as u64;
            n += 1;
        }
        assert!(n > 100, "only {n} texels of bee were drawn");
        ((r / n) as u8, (g / n) as u8, (b / n) as u8)
    }

    /// How far apart two drawn bees are, averaged over the texels where both
    /// of them are solid.
    ///
    /// The two are drawn at the same scale about the same centre, and a bee
    /// is built forwards from her waist — the queen's extra length goes out
    /// behind her — so a texel that is thorax on one is thorax on the other,
    /// head is head, and the overlap is abdomen against abdomen. The part of
    /// her that hangs out past a worker's sting is not compared with
    /// anything, which is the conservative choice: it is the part of her that
    /// is most obviously not a worker.
    fn mean_apart(a: &[Color32], b: &[Color32], cvd: Option<crate::cielab::Cvd>) -> f64 {
        use crate::cielab::{delta_e, delta_e_cvd};
        let (mut sum, mut n) = (0.0f64, 0.0f64);
        for (x, y) in a.iter().zip(b) {
            if x.a() != 255 || y.a() != 255 {
                continue;
            }
            sum += match cvd {
                None => delta_e(rgb(*x), rgb(*y)),
                Some(c) => delta_e_cvd(rgb(*x), rgb(*y), c),
            };
            n += 1.0;
        }
        assert!(n > 100.0, "only {n} texels of the two bees overlap");
        sum / n
    }

    /// The thorax's core, which is the colour the fur actually comes out:
    /// [`body`] paints it `mix(fuzz, dark, 0.18)` under a halo of plain fuzz.
    fn thorax_of(coat: Coat) -> (u8, u8, u8) {
        rgb(mix(coat.fuzz, coat.dark, 0.18))
    }

    /// **The measurement this work exists for.** A queen has to read as a
    /// queen rather than as a long worker, and nobody on this project can see
    /// the screen, so the claim is made in ΔE₀₀ against the bar G14 set for
    /// the comb's palette: 10 for normal vision and 6 for a protanope or a
    /// deuteranope, who are the players an amber-on-tan game is hardest on.
    ///
    /// Three surfaces, because that is how many a bee has at this size: the
    /// abdomen (her bands, which is most of her), the thorax (her fur, which
    /// is the next largest piece of her and the one the reference photograph
    /// says is the strongest cue — pale fur against a bare abdomen), and the
    /// whole animal averaged over every texel she covers, which is what an
    /// eye skimming a frame has to work with.
    #[test]
    fn a_queen_reads_as_a_queen_and_not_as_a_long_worker() {
        use crate::cielab::{Cvd, delta_e, delta_e_cvd};
        // Through `coat()` rather than the constants directly, so that this
        // also says the queen is *wearing* the queen's coat.
        let worker = Caste::Worker.coat();
        let queen = Caste::Queen.coat();
        let surfaces = [
            (
                "abdomen",
                rgb(queen.band),
                rgb(QUEEN_BEFORE.band),
                rgb(worker.band),
            ),
            (
                "thorax",
                thorax_of(queen),
                thorax_of(QUEEN_BEFORE),
                thorax_of(worker),
            ),
        ];
        for (what, now, before, worker) in surfaces {
            let d = |x: (u8, u8, u8)| {
                (
                    delta_e(x, worker),
                    delta_e_cvd(x, worker, Cvd::Protanopia),
                    delta_e_cvd(x, worker, Cvd::Deuteranopia),
                )
            };
            let (n0, n1, n2) = d(now);
            let (b0, b1, b2) = d(before);
            println!(
                "{what:>12}: queen {now:?} vs worker {worker:?} — dE00 {n0:.2} \
                 (protan {n1:.2}, deutan {n2:.2}); was {before:?}, dE00 {b0:.2} \
                 (protan {b1:.2}, deutan {b2:.2})"
            );
            assert!(
                n0 >= 10.0,
                "a queen's {what} is dE00 {n0:.2} from a worker's, under G14's 10"
            );
            assert!(
                n1 >= 6.0 && n2 >= 6.0,
                "a queen's {what} is dE00 {n1:.2} protan and {n2:.2} deutan \
                 from a worker's, under G14's 6"
            );
            assert!(
                n0 > b0,
                "the new queen's {what} is no further from a worker than the \
                 old one's: {n0:.2} against {b0:.2}"
            );
        }
        // And the whole animal, texel by texel against a worker drawn the
        // same size in the same pose.
        let sister = painted(Caste::Worker, worker);
        let now = painted(Caste::Queen, queen);
        let before = painted(Caste::Queen, QUEEN_BEFORE);
        for (cvd, bar) in [
            (None, 10.0),
            (Some(Cvd::Protanopia), 6.0),
            (Some(Cvd::Deuteranopia), 6.0),
        ] {
            let (n, b) = (
                mean_apart(&now, &sister, cvd),
                mean_apart(&before, &sister, cvd),
            );
            println!("whole animal {cvd:?}: mean dE00 {n:.2} from a worker, was {b:.2}");
            assert!(
                n >= bar,
                "a queen averages dE00 {n:.2} from a worker ({cvd:?}), under {bar}"
            );
            assert!(
                n > b,
                "the new queen is no further from a worker than the old one \
                 ({cvd:?}): {n:.2} against {b:.2}"
            );
        }
    }

    /// And she has to stay legible against the comb she is standing on, which
    /// is the trap a queen's colour has fallen into here twice: a deep tawny
    /// queen was the darkest thing on a dark frame, and a bright amber one is
    /// the colour of fresh honey.
    ///
    /// Every ground she is ever drawn over, at the stains the comb actually
    /// paints: new wax, a two-season frame, black old brood comb, bare
    /// foundation, a brood capping, and the bee bread she walks across.
    #[test]
    fn a_queen_still_stands_out_from_the_comb_she_walks_on() {
        use crate::cielab::delta_e;
        use crate::comb_palette as cp;
        let grounds: [(&str, (u8, u8, u8)); 7] = [
            ("new wax", cp::wax(0.0)),
            ("two-season comb", cp::wax(cp::LEGEND_STAIN)),
            ("old brood comb", cp::wax(1.0)),
            ("foundation", cp::FOUNDATION),
            ("brood capping", cp::brood_capping(cp::LEGEND_STAIN)),
            ("bee bread", cp::CellClass::BeeBread.swatch()),
            ("honey", cp::HONEY),
        ];
        let now = mean_ink(&painted(Caste::Queen, Caste::Queen.coat()));
        let before = mean_ink(&painted(Caste::Queen, QUEEN_BEFORE));
        for (what, ground) in grounds {
            let (d, was) = (delta_e(now, ground), delta_e(before, ground));
            println!("{what:>16}: queen dE00 {d:.2}, was {was:.2}");
            assert!(
                d >= 10.0,
                "a queen on {what} is dE00 {d:.2}, under the 10 the palette is held to"
            );
        }
    }

    /// The sheen, which is the other half of "glossy": a queen's abdomen is
    /// bare cuticle and carries a highlight, a worker's is furred and does
    /// not. It is drawn *on* her, so it has to be there at the tiers that can
    /// show it and gone at the one that cannot — at `Blob` her whole abdomen
    /// is one six-sided ellipse and a streak down it would be a third of a
    /// pixel.
    #[test]
    fn only_a_bare_abdomen_catches_the_light() {
        let matt = Coat {
            gloss: 0.0,
            ..Coat::QUEEN
        };
        // What the sheen costs, which is the question the budget asks, and
        // where it is spent. A lens of 2n points at `Full` and at `Simple`;
        // nothing at `Blob`, where it would be a third of a pixel wide.
        for (r, tier, want) in [(15.0, "full", 12), (7.0, "simple", 8), (3.0, "blob", 0)] {
            let glossy = bee_mesh_in(r, Caste::Queen, Coat::QUEEN, 0.0);
            let dull = bee_mesh_in(r, Caste::Queen, matt, 0.0);
            let cost = glossy.vertices.len() - dull.vertices.len();
            println!("{tier}: a queen's sheen costs {cost} vertices");
            assert_eq!(
                cost, want,
                "a queen's sheen cost {cost} vertices at {tier}, not {want}"
            );
            if want == 0 {
                continue;
            }
            // And it is a *highlight*: one translucent run, inserted where
            // the two drawings first part company, that leaves what is under
            // it lighter than her band.
            let start = (0..dull.vertices.len())
                .find(|&i| glossy.vertices[i].color != dull.vertices[i].color)
                .unwrap_or(dull.vertices.len());
            let extra: Vec<Color32> = glossy.vertices[start..start + cost]
                .iter()
                .map(|v| v.color)
                .collect();
            let ink = extra[0];
            assert!(
                extra.iter().all(|&c| c == ink),
                "the sheen should be one run, not {extra:?}"
            );
            assert!(
                glossy.vertices[start + cost..]
                    .iter()
                    .zip(&dull.vertices[start..])
                    .all(|(a, b)| a.color == b.color && a.pos == b.pos),
                "the sheen changed the rest of the drawing as well as adding to it"
            );
            assert!(
                ink.a() > 0 && ink.a() < 255,
                "a sheen at alpha {} is paint, not light",
                ink.a()
            );
            // egui holds colours premultiplied, so the run is already the
            // light's own contribution and what shows through is the rest.
            let keep = 1.0 - ink.a() as f32 / 255.0;
            let band = Coat::QUEEN.band;
            let over = |i: usize| {
                (ink.to_array()[i] as f32 + band.to_array()[i] as f32 * keep).min(255.0) as u8
            };
            let lit = crate::comb_palette::luma((over(0), over(1), over(2)));
            let plain = crate::comb_palette::luma((band.r(), band.g(), band.b()));
            assert!(
                lit > plain + 0.08,
                "a sheen that takes her band from {plain:.3} to {lit:.3} is not a highlight"
            );
        }
        // Nobody else gets one: a worker's abdomen and a drone's are furred,
        // and fur has no specular in it.
        for dull in [Caste::Worker, Caste::Drone] {
            for r in [15.0, 7.0, 3.0] {
                assert_eq!(
                    verts(r, dull, 0.0),
                    bee_mesh_in(
                        r,
                        dull,
                        Coat {
                            gloss: 0.0,
                            ..dull.coat()
                        },
                        0.0
                    )
                    .vertices
                    .len(),
                    "a {dull:?} at radius {r} is drawn with a bare abdomen's highlight"
                );
            }
        }
        for caste in [Caste::Worker, Caste::Drone, Caste::Queen] {
            println!(
                "{caste:?}: blob {} simple {} full {} vertices",
                verts(3.0, caste, 0.0),
                verts(7.0, caste, 0.0),
                verts(15.0, caste, 0.0),
            );
        }
    }

    /// The sheet bakes a caste's dark, fur and sheen into that caste's own
    /// cells, which is what makes [`Coat::QUEEN`] possible at all: the trim
    /// cell is shared per *caste*, not across the game, so a queen can have
    /// her own colours without anything changing at `FULL_FROM`.
    ///
    /// [`a_sprite_bee_is_the_vector_bee_s_colours`] already holds the sheet to
    /// the vector bee, and now that `cell_mesh` draws each caste in her own
    /// coat it holds it to the right one. What it cannot see is the failure
    /// this test is for: a sheet that went on baking every caste in a
    /// worker's dark and fur would still match a vector queen drawn the same
    /// way, and the two tests would agree with each other all the way to the
    /// screen. So this one draws the queen *both* ways and insists the sheet
    /// has taken hers.
    #[test]
    fn a_queen_s_cells_are_baked_in_her_own_dark_and_fur() {
        use crate::cielab::delta_e;
        let load = POLLEN_UNKNOWN;
        let wrong = Coat {
            band: Coat::QUEEN.band,
            dark: Coat::WORKER.dark,
            fuzz: Coat::WORKER.fuzz,
            gloss: 0.0,
        };
        for tier in Tier::each() {
            for top in [false, true] {
                let key = SpriteKey {
                    tier,
                    top,
                    caste: Caste::Queen,
                    part: Part::Trim(Wings::Folded),
                };
                let got = sprite_cell(key, 0.0, Coat::QUEEN.band, load);
                let hers = {
                    let cell = tier.cell();
                    let mesh = cell_mesh_in(key, 0.0, Coat::QUEEN, load);
                    sprite::rasterise([cell, cell], &runs(&mesh)).pixels
                };
                let theirs = {
                    let cell = tier.cell();
                    let mesh = cell_mesh_in(key, 0.0, wrong, load);
                    sprite::rasterise([cell, cell], &runs(&mesh)).pixels
                };
                let mean = |want: &[Color32]| {
                    let (mut sum, mut n) = (0.0f64, 0.0f64);
                    for (g, w) in got.iter().zip(want) {
                        if g.a() != 255 || w.a() != 255 {
                            continue;
                        }
                        sum += delta_e(rgb(*g), rgb(*w));
                        n += 1.0;
                    }
                    assert!(n > 0.0, "{key:?} drew nothing");
                    sum / n
                };
                let (own, worker) = (mean(&hers), mean(&theirs));
                println!("{key:?}: dE00 {own:.3} from her own coat, {worker:.3} from a worker's");
                assert!(
                    own <= 1.0,
                    "a sheet queen is dE00 {own:.2} from the queen she is cut from"
                );
                assert!(
                    worker > own + 2.0,
                    "a sheet queen baked in her own dark and fur is only dE00 \
                     {worker:.2} from one baked in a worker's, so the sheet is \
                     not carrying hers"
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
