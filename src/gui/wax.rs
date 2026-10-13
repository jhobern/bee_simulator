//! Drawing the comb itself: the wax, the brood in it and the stores in it.
//!
//! The comb used to be a mosaic of flat coloured hexagons with a uniform
//! outline around each — which is exactly what a chip of coloured card looks
//! like, and nothing at all like wax. A comb cell is a *tube*, seen end-on: it
//! has a lip that catches the light, a wall that is lit on one side and in
//! shadow on the other, and a floor sunk below both. Everything here follows
//! from that.
//!
//! There is no sun inside a hive, but a drawn surface still needs a light to
//! be read as a surface, so the whole view is lit from the upper left by
//! [`LIGHT`]. The consequences are worth stating because they are easy to get
//! backwards: the **outer lip** of a cell is a ridge, so it is bright on the
//! side facing the light (upper left) and dark on the far one; the **inner
//! wall** is a hole, so it is the opposite — the wall you can see on the lower
//! right is the one turned toward the light.
//!
//! Everything that can go into one vertex-coloured mesh does, because a frame
//! is 40×14 cells and each of them would otherwise be several separate
//! anti-aliased polygons for the tessellator to rebuild every frame.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Pos2, Shape, Vec2, vec2};

use crate::sim::interior::{Cell, EGG_TICKS, LARVA_TICKS};

use super::palette::lerp;

/// The direction the hive's one imagined light travels in, on screen: down and
/// to the right, so surfaces facing up-left are lit. Unit length, so a dot
/// product with a unit direction is straight Lambert shading.
const LIGHT: Vec2 = vec2(0.514_5, 0.857_5);

/// Wall thickness, as a fraction of the cell's centre-to-corner radius. Real
/// comb walls are thinner still — a tenth of a millimetre of wax — but a lip
/// a fraction of a pixel wide carries no light at all, so they are drawn a
/// little fat. Not much: the wall is a *line* between cells, and widened into
/// a band it stops being comb and becomes a plastic egg tray.
const WALL: f32 = 0.13;

/// How hard the outer lip brightens toward the light and darkens away from it.
const LIP: f32 = 0.20;
/// How deeply the floor of a cell sits in its own shadow. Only ever seen in an
/// empty cell, so it can afford to be properly dark.
const SUNK: f32 = 0.40;
/// How far the inner edge of the wall band falls on average.
///
/// This is kept well above the floor's shadow on purpose. A real wall is a
/// tenth of a millimetre of wax and reads as a bright line; drawn as a band
/// and then shaded all the way down to floor darkness it becomes a black
/// gutter around every cell, and a frame of them becomes a black lattice.
const MOUTH_SHADE: f32 = 0.18;
/// How hard the inner wall splits between its lit and its shadowed side.
const TUBE: f32 = 0.18;

/// The comb palette, lifted straight out of [`crate::comb_palette`].
///
/// Not a second table: every colour a cell can be is defined once, above both
/// front-ends, and measured there in ΔE against every other. All this layer
/// does is put them into egui's colour type. A GUI-only copy of these values
/// is exactly how the terminal and the graphical views came to disagree about
/// what a frame looks like, and how the palette drifted into pairs the player
/// could not tell apart.
const fn c32(c: crate::comb_palette::Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// Undrawn foundation: dark, waxed sheet with the hex pattern merely embossed.
const FOUNDATION: Color32 = c32(crate::comb_palette::FOUNDATION);

/// Ripe honey, lit. Open cells are drawn as liquid — darker down the tube,
/// with a meniscus and a highlight — rather than as a flat colour.
const HONEY: Color32 = c32(crate::comb_palette::HONEY);
/// Fresh nectar: a dark wet russet, drawn far wetter than ripe honey and a
/// clear step darker than it. See [`crate::comb_palette::NECTAR`].
const NECTAR: Color32 = c32(crate::comb_palette::NECTAR);
/// Fed syrup is water-clear and colourless, so it never reads as the colony's
/// own crop.
const SYRUP: Color32 = c32(crate::comb_palette::SYRUP);
/// The wax capping over sealed honey, at its driest and whitest.
///
/// Kept clearly paler and less yellow than new comb, because the one
/// judgement this view exists to support is "is this frame worth taking", and
/// that is answered by how much of it is sealed. A capping that sits at the
/// same brightness as the empty comb around it makes that uncountable.
const CAPPING: Color32 = c32(crate::comb_palette::CAPPING);
/// An egg, and the glistening pearl-white of a young larva.
const BROOD_WHITE: Color32 = c32(crate::comb_palette::BROOD_WHITE);

/// The six corner directions of a pointy-top hexagon, starting straight up and
/// going clockwise.
const CORNERS: [Vec2; 6] = [
    vec2(0.0, -1.0),
    vec2(0.866_025_4, -0.5),
    vec2(0.866_025_4, 0.5),
    vec2(0.0, 1.0),
    vec2(-0.866_025_4, 0.5),
    vec2(-0.866_025_4, -0.5),
];

/// Everything about one cell that is not in the [`Cell`] itself: how stained
/// its wax is, which of its edges face undrawn comb, and a seed to vary it by.
pub struct Style {
    /// 0 for comb drawn this week, 1 for black old brood comb.
    pub stain: f32,
    /// Per-cell hash, used for every "no two alike" wobble in here.
    pub seed: u32,
    /// This cell's bee-bread colour, if it holds pollen. Supplied by the caller
    /// so the two front-ends share one pollen patchwork.
    pub pollen: Color32,
    /// Hash shared by every cell in a coarse block of comb.
    ///
    /// Some of what varies across a frame is not a property of the individual
    /// cell at all. The bees seal a patch of honey over a day or two, working
    /// outward from where they started, so a whole region of cappings comes
    /// out the same and the next region over comes out slightly different.
    /// Rolling that per cell instead scatters it as noise.
    pub patch: u32,
}

/// Multiply a colour's brightness, keeping its alpha.
fn shade(c: Color32, f: f32) -> Color32 {
    let g = |x: u8| (x as f32 * f).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(g(c.r()), g(c.g()), g(c.b()), c.a())
}

/// A cheap, stable 0..1 number from a seed and a channel, so each cell can
/// wobble independently in several ways at once without any of them lining up.
fn rnd(seed: u32, channel: u32) -> f32 {
    let h = (seed ^ channel.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B);
    let h = h ^ (h >> 13);
    (h.wrapping_mul(0xC2B2_AE35) >> 8) as f32 / (1u32 << 24) as f32
}

/// `rnd` remapped to `±amount` about zero.
fn jitter(seed: u32, channel: u32, amount: f32) -> f32 {
    (rnd(seed, channel) - 0.5) * 2.0 * amount
}

/// The wax colour of comb at a given stain, with this cell's own slight
/// variation. Even new comb is never one flat colour: it is built cell by cell
/// by different bees out of scales of wax of slightly different ages, and the
/// uniformity of a single fill is most of what read as "drawn by a computer".
pub fn wax(stain: f32, seed: u32) -> Color32 {
    shade(
        c32(crate::comb_palette::wax(stain)),
        1.0 + jitter(seed, 1, 0.045),
    )
}

/// How round a surface filling a cell is made to look: `centre` brightness in
/// the middle falling to `rim` at the edge, tipped by `tilt` toward [`LIGHT`].
///
/// These want to stay small numbers. A cell's contents are held flat by its
/// walls and are very nearly flush with them; just enough shading to say the
/// surface is not a sheet of paper is right, and any more inflates it into a
/// bubble — which is how a frame of honey and pollen ends up looking like a
/// tray of boiled sweets.
#[derive(Clone, Copy)]
struct Curve {
    centre: f32,
    rim: f32,
    tilt: f32,
}

impl Curve {
    const FLAT: Curve = Curve::new(1.0, 1.0, 0.0);

    const fn new(centre: f32, rim: f32, tilt: f32) -> Self {
        Self { centre, rim, tilt }
    }
}

/// The `i`th of twelve points round a pointy-top hexagon — alternating corners
/// and edge midpoints — as a direction and the fraction of the circumradius it
/// sits at.
fn hex_point(i: u32) -> (Vec2, f32) {
    let a = std::f32::consts::FRAC_PI_6 * i as f32 - std::f32::consts::FRAC_PI_2;
    (
        vec2(a.cos(), a.sin()),
        if i.is_multiple_of(2) {
            1.0
        } else {
            0.866_025_4
        },
    )
}

/// Fill a cell's mouth with whatever is in it, as a triangle fan.
///
/// The shape matters more than it sounds. Whatever a cell holds is held by its
/// six walls, so a full cell is a *hexagon* of honey or pollen or capping, with
/// only the thin wax wall showing between it and its neighbour. Drawn as a
/// circle instead — which is what a cell's contents started out as here — every
/// one of them reads as a marble dropped into a hole, and a frame of them reads
/// as a tray of sweets. `hex` is how far round the shape is: 1 for a cell
/// packed to its walls, 0 for a shallow pool lying in the bottom of a deep one.
///
/// How it is shaded is [`Curve`].
fn fan(mesh: &mut Mesh, c: Pos2, r: f32, hex: f32, col: Color32, curve: Curve) {
    const N: u32 = 12;
    let base = mesh.vertices.len() as u32;
    mesh.vertices.push(Vertex {
        pos: c,
        uv: WHITE_UV,
        color: shade(col, curve.centre),
    });
    for i in 0..N {
        let (d, hr) = hex_point(i);
        let f = curve.rim + curve.tilt * -(d.x * LIGHT.x + d.y * LIGHT.y);
        mesh.vertices.push(Vertex {
            pos: c + d * r * (1.0 + hex * (hr - 1.0)),
            uv: WHITE_UV,
            color: shade(col, f),
        });
    }
    for i in 0..N {
        mesh.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % N);
    }
}

/// A flat round blob. The cheap way to put one into the shared mesh instead of
/// spending a separate anti-aliased shape on it.
fn disc(mesh: &mut Mesh, c: Pos2, r: f32, col: Color32) {
    fan(mesh, c, r, 0.0, col, Curve::FLAT);
}

/// The highlight a wet surface throws back at the light: a soft spot up and to
/// the left of centre. Honey glistens, bee bread does not, and that difference
/// alone tells the two apart before any question of colour.
fn glint(mesh: &mut Mesh, c: Pos2, r: f32, strength: f32) {
    if r < 1.2 || strength <= 0.0 {
        return;
    }
    let p = c - LIGHT * r * 0.46;
    let a = |x: f32| (x * strength).clamp(0.0, 255.0) as u8;
    disc(
        mesh,
        p,
        r * 0.26,
        Color32::from_rgba_unmultiplied(255, 250, 232, a(34.0)),
    );
    disc(
        mesh,
        p,
        r * 0.11,
        Color32::from_rgba_unmultiplied(255, 255, 248, a(80.0)),
    );
}

/// Draw one comb cell: its wax socket and whatever is in it.
///
/// Everything goes into `mesh`, so the whole comb — wax, stores, brood and all
/// — costs the tessellator a single shape instead of several thousand.
pub fn draw_cell(mesh: &mut Mesh, c: Pos2, size: f32, cell: Cell, st: &Style) {
    let wall = wax(st.stain, st.seed);
    // Bare foundation is a flat sheet with the cell pattern merely pressed into
    // it, so it gets the same socket at a fraction of the depth: enough to read
    // as embossed wax rather than as a blank panel, nowhere near enough to be
    // mistaken for comb the bees have actually drawn out.
    let (base, depth) = if cell.is_bare() {
        (shade(FOUNDATION, 1.0 + jitter(st.seed, 2, 0.08)), 0.30)
    } else {
        (wall, 1.0)
    };

    let cup = socket(mesh, c, size, &base, depth);
    if cell.is_bare() {
        return;
    }

    // Pollen cells hold several times what an open store does, so each cell
    // is shaded against its own capacity rather than a honey cell's.
    let fill = cell.fill_frac();
    match cell {
        Cell::Bare | Cell::Comb => {}
        Cell::Honey(_) => liquid(mesh, c, cup, HONEY, fill, 1.0),
        Cell::Nectar(_) => liquid(mesh, c, cup, NECTAR, fill, 1.3),
        Cell::Syrup(_) => liquid(mesh, c, cup, SYRUP, fill, 1.4),
        Cell::Pollen(_) => bee_bread(mesh, c, cup, st, fill, false),
        Cell::BeeBread(_) => bee_bread(mesh, c, cup, st, fill, true),
        Cell::CappedHoney(_) => honey_capping(mesh, c, cup, fill, st),
        Cell::Egg { age } => egg(mesh, c, cup.mouth, age, st),
        Cell::Larva { age } => larva(mesh, c, cup.mouth, age, st),
        Cell::Capped { .. } => brood_capping(mesh, c, cup, st),
    }
}

/// The wax tube itself: a lit outer lip, a wall that is bright on its lower
/// right and dark on its upper left, and a floor sunk into shadow. Returns the
/// radius of the cell's mouth, which is what anything stored in it has to fit
/// inside.
///
/// Every cell is the same perfect hexagon, drawn at full size so that
/// neighbouring cells share a wall the way comb is actually built. Two things
/// follow from that and both matter. Leaving a gap between cells — as the
/// flat-chip version did — turns a continuous sheet of wax into a tray of
/// separate tiles; and wobbling the corners, even by a percent, opens hairline
/// cracks between neighbours that the dark hive body behind shows straight
/// through as a black lattice. So the cells are rigidly uniform in *shape*, and
/// all of the variation that stops the comb looking stamped out lives in the
/// colour instead. The hexagons are drawn a hair over size so that neighbours
/// overlap rather than merely touch, which keeps the anti-aliasing along a
/// shared edge from thinning it to a seam.
fn socket(mesh: &mut Mesh, c: Pos2, size: f32, base: &Color32, depth: f32) -> Socket {
    let outer = size * 1.01;
    let mouth = (outer - size * WALL).max(size * 0.2);

    let lit = |d: Vec2| d.x * LIGHT.x + d.y * LIGHT.y;
    let base_i = mesh.vertices.len() as u32;
    for d in CORNERS {
        // The lip is a ridge: bright on the side turned into the light.
        mesh.vertices.push(Vertex {
            pos: c + d * outer,
            uv: WHITE_UV,
            color: shade(*base, 1.0 + depth * LIP * -lit(d)),
        });
        // The wall is a hole: the side you can see on the lower right is the
        // one turned into the light, so this is the lip's shading inverted.
        mesh.vertices.push(Vertex {
            pos: c + d * mouth,
            uv: WHITE_UV,
            color: shade(*base, 1.0 - depth * (MOUTH_SHADE - TUBE * lit(d))),
        });
    }
    // The floor, deepest in shadow of all.
    let floor = mesh.vertices.len() as u32;
    mesh.vertices.push(Vertex {
        pos: c,
        uv: WHITE_UV,
        color: shade(*base, 1.0 - depth * SUNK),
    });

    for i in 0..6u32 {
        let (a, b) = (base_i + 2 * i, base_i + 2 * ((i + 1) % 6));
        mesh.add_triangle(a, b, b + 1);
        mesh.add_triangle(a, b + 1, a + 1);
        mesh.add_triangle(floor, a + 1, b + 1);
    }
    Socket {
        mouth,
        lip: mouth + (outer - mouth) * 0.5,
        brim: outer,
    }
}

/// The three radii of a drawn cell that anything put into it has to work to.
///
/// `mouth` is the inside of the wall, `brim` the outer lip where this cell
/// meets its neighbours, and `lip` the middle of the wall band. The last one
/// is what open stores fill to: a load of honey wets the wall it is held by
/// and runs up into it, so stopping the contents dead at `mouth` leaves the
/// whole shaded wall band showing as a dark ring round every full cell. Half
/// the band covered hides that while leaving the bright outer edge, which is
/// the part that actually separates one cell from the next.
#[derive(Clone, Copy)]
struct Socket {
    mouth: f32,
    lip: f32,
    brim: f32,
}

/// Honey, nectar or syrup standing open in a cell.
///
/// A part-full cell is not a paler full one: it is a load lying at the bottom
/// of a tube, so what changes with the fill is how deep in shadow the surface
/// sits. The surface then gets the two things that say "wet" before any colour
/// does — a meniscus brightening where it climbs the lit wall, and a highlight.
///
/// The pool is drawn as a hexagon at very nearly the full width of the cell
/// whatever the fill. Liquid in a tube is bounded by the tube: it wets the
/// wall right round and takes the wall's shape, so it is hexagonal all the way
/// down, and shrinking it into a smaller rounded blob as the cell empties was
/// both wrong and the thing that made the contents look like a scatter of
/// mismatched lumps rather than a worked sheet of comb.
fn liquid(mesh: &mut Mesh, c: Pos2, cup: Socket, col: Color32, fill: f32, wet: f32) {
    let r = cup.mouth * 0.95 + (cup.lip - cup.mouth * 0.95) * fill;
    // Down a deep tube, less of the light reaches it.
    let sunk = 0.60 + 0.40 * fill;
    fan(
        mesh,
        c,
        r,
        1.0,
        shade(col, sunk),
        Curve::new(1.03, 0.90, 0.11),
    );
    glint(mesh, c, r * 0.88, wet);
}

/// Stored pollen, raw (`cured` false) or cured into bee bread. It is rammed
/// into the cell rather than poured, so unlike the open stores it sits packed
/// and domed and barely shines at all — and its colour is whatever flower it
/// came off, which is why this takes its hue from the caller rather than having
/// one of its own.
///
/// Curing darkens it: the ferment dulls the pollen and the house bees glaze the
/// cell with a little honey before they seal it, so cured cells read as older
/// and wetter than the bright raw loads still being rammed in beside them.
fn bee_bread(mesh: &mut Mesh, c: Pos2, cup: Socket, st: &Style, fill: f32, cured: bool) {
    // Rammed in with the head, so it is packed against the wall all round and
    // takes the cell's shape; a light load sits lower, it does not sit narrower.
    let r = cup.mouth * 0.95 + (cup.lip - cup.mouth * 0.95) * fill;
    let col = shade(st.pollen, 0.78 + 0.20 * fill);
    fan(mesh, c, r, 1.0, col, Curve::new(1.04, 0.92, 0.07));
    // Packed pellets, not a poured liquid: a few grains of shade break up the
    // surface. Only worth drawing when the cell is big enough to see them.
    if r > 4.0 {
        for g in 0..5 {
            let a = rnd(st.seed, 40 + g) * std::f32::consts::TAU;
            let d = rnd(st.seed, 50 + g).sqrt() * r * 0.66;
            disc(
                mesh,
                c + vec2(a.cos(), a.sin()) * d,
                r * 0.12,
                shade(col, 0.86).gamma_multiply(0.22),
            );
        }
    }
    glint(mesh, c, r, if cured { 0.5 } else { 0.14 });
}

/// The wax capping over sealed honey.
///
/// Cappings are not a whitewash over the cell: the bees seal each one
/// separately and the edge where it meets the rim is irregular.
///
/// Their colour, though, has to stay nearly constant, and that is a decision
/// about what the view is *for*. Sealed honey is the one thing on a frame the
/// player has to be able to total up at a glance, because it is what decides
/// whether the frame is worth taking — so it must read as a single
/// unmistakable material, the way a slab of cappings does in the hand. Real
/// cappings do run from translucent amber ("wet", laid down on the honey) to
/// opaque snow-white ("dry", with a film of air behind), but that is mostly a
/// property of the flow and of when the patch was sealed, not of the
/// individual cell: it comes in regions. So the variation is taken from the
/// block hash and kept narrow, and how full the cell is barely shows at all —
/// a sealed cell is opaque, and you cannot see through a capping to judge the
/// honey behind it anyway.
fn honey_capping(mesh: &mut Mesh, c: Pos2, cup: Socket, fill: f32, st: &Style) {
    let honey = shade(HONEY, 0.90 + 0.10 * fill);
    let dry = rnd(st.patch, 3);
    // A narrow spread on purpose. Cappings really do run from translucent
    // amber to opaque white, but swung across that whole range cell by cell
    // they become a glitter of light and dark chips that reads as noise, and
    // the arch of sealed stores stops being legible as one thing.
    let col = lerp(honey, CAPPING, 0.76 + 0.14 * dry);
    const N: u32 = 12;
    let base = mesh.vertices.len() as u32;
    mesh.vertices.push(Vertex {
        pos: c,
        uv: WHITE_UV,
        color: shade(col, 1.04),
    });
    for i in 0..N {
        let (d, hr) = hex_point(i);
        // Each capping is spun separately, so the line where it meets the wall
        // is never straight and never quite the same twice.
        // Sealed out to the rim, so no wall shows round a capped cell at all —
        // and only a whisker of variation, since any more opens a dark gap at
        // the corners where the cell behind shows through.
        let r = cup.brim * hr * (1.0 + jitter(st.seed, 60 + i, 0.03));
        let f = 0.93 + 0.09 * -(d.x * LIGHT.x + d.y * LIGHT.y);
        mesh.vertices.push(Vertex {
            pos: c + d * r,
            uv: WHITE_UV,
            color: shade(col, f),
        });
    }
    for i in 0..N {
        mesh.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % N);
    }
}

/// A grub, drawn as a chain of overlapping spheres down a curve: `at(i)` gives
/// each one's centre, its radius and how far along the body it sits.
///
/// Both an egg and a larva are smooth, rounded, soft-bodied things with no
/// straight line and no corner anywhere on them, and both change thickness
/// along their length. Stroking a polyline gives neither: it comes out as a
/// ribbon of even width with a mitred corner at every joint, which at the size
/// of a comb cell reads as a bent piece of pipe. A row of overlapping spheres
/// costs about the same, rounds its own ends, tapers wherever it likes — and,
/// for a larva, leaves exactly the segmentation a real one has.
fn body(mesh: &mut Mesh, col: Color32, n: usize, at: impl Fn(usize) -> (Pos2, f32, f32)) {
    for i in 0..n {
        let (p, r, u) = at(i);
        if r < 0.3 {
            continue;
        }
        fan(
            mesh,
            p,
            r,
            0.0,
            shade(col, 0.94 + 0.10 * u),
            Curve::new(1.05, 0.86, 0.16),
        );
    }
}

/// An egg: a single grain of rice, stuck on end to the floor of the cell.
///
/// Eggs do *not* lie about at odd angles. The queen glues each one by its base
/// to the middle of the cell floor and leaves it standing straight up, so every
/// egg on a frame points the same way — out of its cell, at whoever is looking
/// down it. This view looks straight down the cells, which means a fresh egg is
/// seen end-on: a bright speck dead centre, and nothing more.
///
/// What changes is the lean, and a beekeeper reads the egg's age off it. Over
/// the three days before it hatches it tips further and further over, until on
/// the third morning it is lying flat on the cell floor. Seen end-on that shows
/// as foreshortening — the speck draws out into a grain of rice as it goes
/// down. Only *which way* it topples varies from one cell to the next.
fn egg(mesh: &mut Mesh, c: Pos2, mouth: f32, age: u32, st: &Style) {
    let t = (age as f32 / EGG_TICKS as f32).clamp(0.0, 1.0);
    let w = (mouth * 0.21).max(0.9);
    // Upright when laid, flat by the time it hatches.
    let lean = (0.10 + 1.42 * t).min(std::f32::consts::FRAC_PI_2);
    // Looking down the cell, only the part of its length lying across the view
    // can be seen at all, which is what makes a day-old egg a dot.
    let len = mouth * 0.58 * lean.sin();
    let about = rnd(st.seed, 5) * std::f32::consts::TAU;
    let fall = vec2(about.cos(), about.sin());
    // It stays fixed by its base to the centre of the floor and it is the free
    // end that swings over, so the egg pivots about its foot rather than
    // sliding off to one side of the cell.
    let foot = c - fall * len * 0.3;
    // It is a half-millimetre of translucent white at the bottom of a cell, in
    // a hive. Eggs are genuinely hard to see, and drawn at full strength they
    // shout louder across a frame than the sealed brood does.
    let col = shade(BROOD_WHITE, 0.74);
    // An egg has no segments: unlike the larva it will become, it wants enough
    // spheres down its length that they overlap into one smooth grain rather
    // than showing as a string of beads.
    const N: usize = 9;
    body(mesh, col, N, |i| {
        let u = i as f32 / (N - 1) as f32;
        // Fattest a little above the base, as a grain of rice is.
        (
            foot + fall * len * u,
            w * (0.46 + 0.18 * (u * 2.4).min(1.0) - 0.16 * u * u),
            u,
        )
    });
}

/// A larva: a pearl-white grub, curled in the bottom of its cell.
///
/// This is the stage that actually shows the colony's shape, because a larva
/// grows roughly fifteen hundred-fold in five days — from a speck barely bigger
/// than the egg it hatched out of to a C that fills the cell wall to wall and
/// is about to be sealed in. Drawing all of them as one dot threw away the only
/// thing on the frame that says how fast the brood is coming on.
fn larva(mesh: &mut Mesh, c: Pos2, mouth: f32, age: u32, st: &Style) {
    let t = (age as f32 / LARVA_TICKS as f32).clamp(0.0, 1.0);
    // She coils tighter and fatter as she grows, until she is a full C.
    let coil = mouth * (0.13 + 0.38 * t);
    let w = (mouth * (0.15 + 0.52 * t)).max(0.9);
    // A C, never a ring: curled past about two-thirds of a circle she closes up
    // into a doughnut, which is the one shape a grub in a cell never makes.
    let span = std::f32::consts::PI * (0.70 + 0.48 * t);
    let about = rnd(st.seed, 6) * std::f32::consts::TAU;

    // A young larva floats in a pool of royal jelly the nurses keep topped up;
    // an old one has eaten hers and lies dry in the cell.
    let jelly = (1.0 - t / 0.7).clamp(0.0, 1.0);
    if jelly > 0.0 {
        let r = mouth * 0.92;
        let col = Color32::from_rgba_unmultiplied(250, 246, 224, (64.0 * jelly) as u8);
        fan(mesh, c, r, 0.9, col, Curve::FLAT);
        glint(mesh, c, r * 0.8, 0.6 * jelly);
    }

    let col = shade(BROOD_WHITE, 0.92 + 0.08 * t);
    const N: usize = 11;
    body(mesh, col, N, |i| {
        let u = i as f32 / (N - 1) as f32;
        let a = about + span * (u - 0.5);
        // Blunt at the head, tapering away to the tail she is curled on.
        (
            c + vec2(a.cos(), a.sin()) * coil,
            w * (0.40 + 0.14 * (1.0 - u) - 0.16 * u * u),
            1.0 - u,
        )
    });
}

/// A sealed brood cell. Unlike a honey capping, this one is domed — the pupa
/// inside is longer than the cell is deep, so the bees build out over her — and
/// it is porous, because she has to breathe through it, which is why it is matte
/// biscuit-brown rather than wet and white.
///
/// Its colour is a tint of the comb's own wax — see
/// [`crate::comb_palette::brood_capping`] — and takes no notice of how far the
/// pupa underneath has developed. The old drawing ramped it with her age,
/// which cannot be seen through an opaque lid in a real hive and which smeared
/// a gradient across a patch of sealed brood, hiding the one thing the capping
/// can honestly report: how old and how stained the comb it is spun from is.
fn brood_capping(mesh: &mut Mesh, c: Pos2, cup: Socket, st: &Style) {
    let col = shade(
        c32(crate::comb_palette::brood_capping(st.stain)),
        1.0 + jitter(st.seed, 7, 0.09),
    );
    // Raised proud of the rim: it stands above the surrounding wax, which is
    // what makes a slab of sealed brood look quilted rather than tiled.
    let r = cup.brim;
    fan(mesh, c, r, 0.94, col, Curve::new(1.07, 0.88, 0.10));
    if r > 3.5 {
        // The capping is spun from wax mixed with pollen and left porous, so it
        // has a visible grain to it rather than a polished surface.
        for g in 0..4 {
            let a = rnd(st.seed, 70 + g) * std::f32::consts::TAU;
            let d = rnd(st.seed, 80 + g).sqrt() * r * 0.58;
            disc(
                mesh,
                c + vec2(a.cos(), a.sin()) * d,
                r * 0.11,
                shade(col, 0.84).gamma_multiply(0.20),
            );
        }
    }
    glint(mesh, c, r, 0.12);
}

/// A soft shadow cast on the comb by a bee standing on it, so the crowd sits on
/// the wax instead of floating over a picture of it.
///
/// It does a second job that matters more than the first. A bee is a warm
/// amber-and-brown thing standing on warm amber-and-brown wax, and at this
/// size the two tones are close enough that a still frame can read as an empty
/// one. A dark pool under each bee puts a hard edge between her and the comb
/// wherever her own colour does not, which is how you pick the bees out of a
/// photograph of a frame too.
pub fn bee_shadow(top: &mut Mesh, c: Pos2, r: f32, vis: f32) {
    // A flat disc, cut into twelve, rather than a `Shape::circle_filled`: every
    // bee on the frame casts one, and they go into a mesh the whole crowd
    // shares rather than becoming hundreds of separate shapes to tessellate.
    let fill = Color32::from_rgba_unmultiplied(14, 9, 3, (90.0 * vis) as u8);
    if fill.a() == 0 {
        return;
    }
    const N: u32 = 12;
    let c = c + LIGHT * r * 0.26;
    let r = r * 0.84;
    #[cfg(test)]
    super::bee::charge(1 + N as usize);
    let base = top.vertices.len() as u32;
    top.vertices.push(Vertex {
        pos: c,
        uv: WHITE_UV,
        color: fill,
    });
    for i in 0..N {
        let a = i as f32 * std::f32::consts::TAU / N as f32;
        let (sin, cos) = a.sin_cos();
        top.vertices.push(Vertex {
            pos: c + vec2(cos, sin) * r,
            uv: WHITE_UV,
            color: fill,
        });
    }
    for i in 0..N {
        top.add_triangle(base, base + 1 + i, base + 1 + (i + 1) % N);
    }
}

/// A slow darkening toward the corners of the frame. A hive is a box with one
/// small door, and the light in it falls away fast; without this the comb is
/// evenly lit from edge to edge, which is the look of a flat illustration
/// rather than of something inside a box.
pub fn vignette(out: &mut Vec<Shape>, rect: egui::Rect, strength: f32) {
    let n = 24;
    let c = rect.center();
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex {
        pos: c,
        uv: WHITE_UV,
        color: Color32::TRANSPARENT,
    });
    let edge = Color32::from_rgba_unmultiplied(10, 6, 2, (255.0 * strength) as u8);
    for i in 0..n {
        let a = std::f32::consts::TAU * i as f32 / n as f32;
        // Reach past the corners, so the darkening is complete by the edge of
        // the panel rather than stopping short of it in a visible ring.
        let d = vec2(a.cos() * rect.width(), a.sin() * rect.height());
        mesh.vertices.push(Vertex {
            pos: c + d,
            uv: WHITE_UV,
            color: edge,
        });
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 1 + ((i as u32 + 1) % n as u32));
    }
    out.push(Shape::mesh(mesh));
}

/// A stable per-cell hash, so every cell's wobbles stay put as the frame
/// redraws instead of boiling from one frame to the next.
pub fn cell_seed(fi: usize, x: usize, y: usize) -> u32 {
    let h = (fi as u32).wrapping_mul(0x9E37_79B9)
        ^ (x as u32).wrapping_mul(0x85EB_CA6B)
        ^ (y as u32).wrapping_mul(0xC2B2_AE35);
    let h = h ^ (h >> 15);
    h.wrapping_mul(0x2545_F491)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::sim::interior::{CAPPED_TICKS, CELL_UNITS, POLLEN_CELL_UNITS};

    /// One cell drawn on its own, as the mesh it costs.
    fn cell_mesh(cell: Cell, stain: f32) -> Mesh {
        let mut mesh = Mesh::default();
        let st = Style {
            stain,
            seed: 12345,
            pollen: Color32::from_rgb(190, 150, 90),
            patch: 999,
        };
        draw_cell(&mut mesh, Pos2::new(50.0, 50.0), 10.0, cell, &st);
        mesh
    }

    /// Every class of cell a frame can hold, for the budget test below.
    fn every_cell() -> Vec<(&'static str, Cell)> {
        vec![
            ("bare", Cell::Bare),
            ("comb", Cell::Comb),
            ("honey", Cell::Honey(CELL_UNITS)),
            ("capped honey", Cell::CappedHoney(CELL_UNITS)),
            ("nectar", Cell::Nectar(CELL_UNITS)),
            ("syrup", Cell::Syrup(CELL_UNITS)),
            ("pollen", Cell::Pollen(POLLEN_CELL_UNITS)),
            ("bee bread", Cell::BeeBread(POLLEN_CELL_UNITS)),
            ("egg", Cell::Egg { age: 0 }),
            ("larva", Cell::Larva { age: 0 }),
            ("capped brood", Cell::Capped { age: 0 }),
        ]
    }

    /// A brood capping takes no notice of how far the pupa under it has
    /// developed.
    ///
    /// You cannot see through an opaque wax lid, so a capping that darkened
    /// with the pupa's age was reporting something no beekeeper can observe —
    /// and worse, it smeared a gradient of colour across a patch of sealed
    /// brood, which is the one place the view most needs to read as a single
    /// solid slab.
    #[test]
    fn a_brood_capping_ignores_the_pupas_age() {
        for stain in [0.0, 0.5, 1.0] {
            let fresh = cell_mesh(Cell::Capped { age: 0 }, stain);
            let old = cell_mesh(
                Cell::Capped {
                    age: CAPPED_TICKS - 1,
                },
                stain,
            );
            let cols = |m: &Mesh| m.vertices.iter().map(|v| v.color).collect::<Vec<_>>();
            assert_eq!(
                cols(&fresh),
                cols(&old),
                "capping colour moved with the pupa's age at stain {stain}"
            );
        }
    }

    /// ...and it does take notice of the comb it is spun from, which is the
    /// one thing it can honestly report: the bees build it out of the wax to
    /// hand, so a capping in a black old brood frame is a dark capping.
    #[test]
    fn a_brood_capping_takes_the_combs_own_colour() {
        let new = cell_mesh(Cell::Capped { age: 0 }, 0.0);
        let old = cell_mesh(Cell::Capped { age: 0 }, 1.0);
        let lum = |m: &Mesh| {
            let c = m.vertices[0].color;
            crate::comb_palette::luma((c.r(), c.g(), c.b()))
        };
        assert!(
            lum(&new) > lum(&old) + 10.0,
            "a capping in old comb must be darker than one in new: {} vs {}",
            lum(&new),
            lum(&old)
        );
    }

    /// The palette work must not have bought its legibility with more
    /// geometry: a frame is hundreds of cells and every extra triangle is paid
    /// for 560 times over, every frame.
    ///
    /// These are the counts as they stood before the palette was reworked —
    /// nothing here draws a shape it did not draw before, and the capping
    /// actually drops a `lerp` of two constants for a lookup. The budget is an
    /// upper bound so that a later change which *removes* work is not a
    /// failure, and a later change which adds a layer to a cell is.
    #[test]
    fn no_cell_costs_more_geometry_than_it_used_to() {
        let budget = [
            ("bare", 13),
            ("comb", 13),
            ("honey", 52),
            ("capped honey", 26),
            ("nectar", 52),
            ("syrup", 52),
            ("pollen", 117),
            ("bee bread", 117),
            ("egg", 130),
            ("larva", 195),
            ("capped brood", 117),
        ];
        for (name, cell) in every_cell() {
            let m = cell_mesh(cell, 0.5);
            let want = budget.iter().find(|(n, _)| *n == name).unwrap().1;
            assert!(
                m.vertices.len() <= want,
                "{name}: {} vertices, budget {want}",
                m.vertices.len()
            );
            assert!(
                m.indices.len().is_multiple_of(3) && !m.indices.is_empty(),
                "{name}: broken triangle list"
            );
        }
    }

    #[test]
    fn wax_darkens_with_use() {
        let fresh = wax(0.0, 0);
        let old = wax(1.0, 0);
        assert!(old.r() < fresh.r() && old.g() < fresh.g());
    }

    #[test]
    fn light_is_a_unit_vector() {
        assert!((LIGHT.length() - 1.0).abs() < 1e-3);
    }
}
