#!/usr/bin/env python3
"""Revision 30: planted town gardens and targeted, retained-layout town corrections."""

import argparse
import base64
import fcntl
import html
import json
from pathlib import Path
import random
import re
import traceback

import forage_proposals as gallery
import town_study as towns
from forage_gallery import Drawing, OUT, ROOT, atomic_text, cottage, note_form

REVISION = 30
SCENES = {
    "CottageGarden": ("Mixed front beds and grouped pots", "Boundary planting and an open courtyard gate"),
    "TownAppleBlossom": ("Apple blossom over a planted front garden", "Trained apple branches in a walled garden"),
    "TownCherryBlossom": ("Layered cherry blossom and rectangular beds", "Cherry blossom above courtyard borders"),
    "BareTown": ("Cared-for flowerless residential garden", "Leafy, flowerless walled courtyard"),
}
RENDER_SCENES = {**SCENES, "TownLayout": ("Terrace verge correction", "Square perspective correction")}
EXTRA_PATHS = (Path(__file__), Path(towns.__file__), ROOT / "tools/serve_forage_gallery.py",
               *(OUT / "images" / f"{scene}-0.png" for scene in SCENES),
               *(OUT / "images" / f"HighDensityTown-r4-{variant}.png" for variant in (1, 2, 3)))
TERRACE_SHIFT = {331: -40, 518: 40, 252: -42, 582: 42}
SQUARE_BACK_BEDS = {18: 190, 690: 526}


def garden_backdrop(d):
    data = base64.b64encode((OUT / "images/BareGrass-0.png").read_bytes()).decode()
    d.add(f'<image href="data:image/png;base64,{data}" width="800" height="450"/>')
    for x, y, scale in ((38, 271, .36), (419, 267, .27), (742, 276, .43)):
        gallery.trees.blue_gum(d, x, y, scale, 1, round(x), species="BlueGum",
                               flowers=False, refined=True)


def bed_bounds(variant):
    if variant == 1:
        return [(12, 316, 121, 30), (446, 303, 334, 45),
                (0, 369, 124, 72), (404, 378, 384, 63)]
    return [(2, 304, 57, 131), (268, 298, 518, 51), (312, 393, 474, 49)]


def roots_for_bed(bounds, seed):
    """Plant crowns are inset from the hard edge, including its curved front."""
    x, y, width, depth = bounds
    rng = random.Random(seed)
    rows = max(2, round(depth / 13))
    columns = max(2, round(width / 17))
    for row in range(rows):
        for column in range(columns):
            xx = x + 11 + (width - 22) * (column + rng.uniform(.15, .85)) / columns
            yy = y + 8 + (depth - 21) * (row + rng.uniform(.15, .85)) / rows
            yield xx, yy, (column // 3 + row // 2) % 4, rng.randrange(100000)


def garden_plant(d, x, y, scale, seed, kind=0, flowers=True):
    rng = random.Random(seed)
    d.group(x, y, scale)
    for branch in range(5 if kind != 3 else 8):
        height = rng.uniform(17, 31) if kind != 3 else rng.uniform(23, 42)
        end_x = (branch - 2) * 4 + rng.uniform(-4, 4)
        curve = ((0, 0), (end_x * .3, -height * .66), (end_x, -height))
        gallery.twig(d, curve, "#667e48" if kind != 3 else "#736c4b", .95)
        for index, t in enumerate((.22, .43, .65, .85)):
            node = gallery.trees.at(curve, t)
            for side in (-1, 1):
                angle = side * rng.uniform(43, 69)
                size = rng.uniform(.27, .43) if kind != 2 else rng.uniform(.4, .55)
                d.leaf(*node, size, angle,
                       rng.choice(("#527344", "#729250", "#92ac64", "#668d60")),
                       "gum" if kind == 1 else "orchard" if kind == 3 else "oval")
        if flowers and kind != 3:
            tip = (end_x + rng.uniform(-2, 2), -height - rng.uniform(7, 14))
            d.line(*curve[-1], *tip, "#71894e", .85)
            if kind == 1:
                d.flower(*tip, 1.9, "spike", "#8765a1")
            else:
                d.flower(*tip, rng.uniform(2.4, 3.5),
                         color=("#cd8195", "#8765a1", "#f3e7b9")[kind],
                         petals=5 if kind == 0 else 9)
    d.end()


def planted_bed(d, bounds, seed, flowers=True, curved=False):
    x, y, width, depth = bounds
    end = y + depth
    front = (f"Q{x+width*.68},{end+5} {x+width*.36},{end-2} "
             f"Q{x+width*.12},{end-8} {x},{end}" if curved else f"H{x}")
    d.path(f"M{x},{y} H{x+width} V{end} {front}Z", "#625d40")
    d.line(x, y, x + width, y, "#b3a281", 3)
    for xx, yy, kind, plant_seed in sorted(roots_for_bed(bounds, seed), key=lambda p: p[1]):
        scale = .52 + (yy - 290) / 190
        garden_plant(d, xx, yy, scale, plant_seed, kind, flowers)
    d.path(f"M{x+width},{y} V{end} {front}", stroke="#bfa17a", width=6)
    d.path(f"M{x+width},{end-3} {front}", stroke="#dac09a", width=1.4)


def pot(d, x, y, size, seed, flowers):
    d.path(f"M{x-size},{y} h{size*2} l{-size*.26},{size*1.3} h{-size*1.48}Z", "#ac7254")
    d.path(f"M{x-size*.8},{y+3} l{size*.2},{size*.95}", stroke="#cb9470", width=2)
    d.ellipse(x, y, size, size * .23, "#705b41")
    garden_plant(d, x, y, size / 13, seed, kind=3 if not flowers else seed % 3, flowers=flowers)
    d.path(f"M{x-size},{y} Q{x},{y+size*.4} {x+size},{y}", stroke="#d0946f", width=2)


def courtyard(d):
    start = len(d.parts)
    cottage(d, 2)
    d.parts[start:] = [part for part in d.parts[start:]
                       if 'stroke="#786b50"' not in part and 'stroke="#837759"' not in part]
    # Replace the old filled arch and unsupported overhead bar, not the liked wall.
    d.rect(76, 166, 103, 130, "#ba957b")
    d.rect(176, 166, 523, 130, "#ba957b")
    for y in range(174, 297, 16):
        d.line(76, y, 699, y, "#d5b496", 2)
        for x in range(78 + (y // 16 % 2) * 25, 699, 51):
            d.line(x, y, x, y + 16, "#d5b496", 2)
    d.rect(0, 158, 800, 9, "#dfbb96")
    d.rect(91, 205, 73, 91, "#465f4b")
    d.path("M91,296 L164,296 237,450 H102Z", "#d9c7a6")
    for x in (84, 165):
        d.rect(x, 193, 8, 107, "#e0c19a")
        d.rect(x - 3, 190, 14, 7, "#efe0bd")
    # An inward-swinging gate leaf leaves a usable opening and visible hinges/latch.
    d.path("M92,213 L117,225 V300 L92,291Z", "#718775", "#405e50", 2)
    for x in (98, 105, 112):
        offset = (x - 92) * .48
        d.line(x, 215 + offset, x, 291 + offset * .3, "#acc0a0", 2)
    d.line(94, 286, 115, 230, "#496653", 2)
    for y in (225, 281):
        d.line(88, y, 97, y + 2, "#46564a", 2)
    d.ellipse(113, 261, 1.8, 1.8, "#dcc18a")


def espalier(d, x, y, seed):
    rng = random.Random(seed)
    d.line(x, y, x - 2, y - 140, "#7d654d", 4)
    for level in (54, 88, 122):
        for side in (-1, 1):
            start = (x - 1, y - level + 7)
            curve = (start, (x + side * 31, y - level), (x + side * 82, y - level))
            gallery.twig(d, curve, "#917554", 2.8)
            for i in range(8):
                node = gallery.trees.at(curve, .14 + i * .115)
                tip = (node[0] + side * rng.uniform(0, 5), node[1] - rng.uniform(12, 24))
                shoot = (node, (node[0], tip[1] + 8), tip)
                gallery.twig(d, shoot, "#788150", .85)
                for t in (.26, .58, .85):
                    for turn in (-52, 50):
                        d.leaf(*gallery.trees.at(shoot, t), rng.uniform(.28, .42),
                               turn, rng.choice(("#577943", "#759551", "#8aaa62")), "orchard")
                d.flower(*tip, 2.8, color="#f8e9dc")
                d.flower(tip[0] + 3, tip[1] - 2, 2.1, color="#eecdd2")
            for t in (.38, .8):
                xx, yy = gallery.trees.at(curve, t)
                d.line(xx, yy - 3, xx + 1, yy + 3, "#566452", .8)


def garden_scene(scene_id, variant):
    d = Drawing(3030 + variant)
    garden_backdrop(d)
    if variant == 1:
        cottage(d, 1)
        for x, y, size in ((336, 322, 12), (362, 326, 14), (386, 330, 10)):
            pot(d, x, y, size, round(x), scene_id != "BareTown")
    else:
        courtyard(d)
    active = scene_id != "BareTown"
    beds = bed_bounds(variant)
    # Back borders first; front borders follow the trees so foliage layers naturally.
    for index, bounds in enumerate(beds):
        if bounds[1] < 360:
            planted_bed(d, bounds, 470 + index, active, curved=variant == 2)
    species = "AppleBlossom" if "Apple" in scene_id or not active else "CherryBlossom"
    if scene_id == "TownAppleBlossom" and variant == 2:
        for x in (280, 777):
            d.line(x, 161, x, 321, "#877457", 4)
        for y in (188, 222, 256):
            d.line(280, y, 777, y, "#6d7965", .8)
        for x in (388, 634):
            espalier(d, x, 310, x)
    elif scene_id != "CottageGarden":
        gallery.trees.blue_gum(d, 581, 325, .96 if variant == 1 else .88, 1, 906,
                               species=species, flowers=active, refined=True)
    else:
        for x in (488, 689):
            garden_plant(d, x, 329, 1.22, x, 3, flowers=False)
    if variant == 2:
        for x, y, size in ((220, 330, 13), (249, 338, 16), (277, 347, 11)):
            pot(d, x, y, size, x, active)
    for index, bounds in enumerate(beds):
        if bounds[1] >= 360:
            planted_bed(d, bounds, 470 + index, active, curved=variant == 2)
    return d.finish()


def dense_scene(variant):
    """Inject only placement corrections; retain the original architecture and seed."""
    if variant == 2:
        return towns.scene(variant)
    old_bed, old_tree = towns.garden_bed, towns.corrected_tree
    back_beds = []

    def bed(d, x, y, width, depth, flowers=True):
        if variant == 3 and y == 350:
            d.add("<!-- SQUARE BACK BEDS -->")
        if variant == 1 and depth == 9:
            x += TERRACE_SHIFT[x + 20]
        elif variant == 3 and y == 291:
            x = SQUARE_BACK_BEDS[x]
            start = len(d.parts)
            old_bed(d, x, y, width, depth, flowers=flowers)
            back_beds.extend(d.parts[start:])
            del d.parts[start:]
            return
        old_bed(d, x, y, width, depth, flowers=flowers)

    def tree(d, species, x, y, scale):
        if variant == 1:
            d.group(TERRACE_SHIFT.get(x, 0), 0)
        old_tree(d, species, x, y, scale)
        if variant == 1:
            d.end()

    # Offline generation is single-threaded. Restore helpers even when rendering fails.
    towns.garden_bed, towns.corrected_tree = bed, tree
    try:
        return towns.scene(variant).replace("<!-- SQUARE BACK BEDS -->", "".join(back_beds))
    finally:
        towns.garden_bed, towns.corrected_tree = old_bed, old_tree


def render(scene_id, variant):
    if scene_id not in RENDER_SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported town proposal: {scene_id}/{variant}")
    return dense_scene(1 if variant == 1 else 3) if scene_id == "TownLayout" else garden_scene(scene_id, variant)


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Town gardens and retained neighbourhoods")
PAGE = PAGE.replace(
    "First new batch: seven scenes, each with the original and two 1600 x 900 proposals.\n"
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.\n"
    "Background vegetation is illustrative, not sampled from neighbouring map tiles yet.",
    "Four original town scenes, each with two new 1600 × 900 garden proposals. "
    "Rectangular front beds, curved boundary edges and grouped pots leave entrances clear; "
    "branching plants and opaque trees replace oval islands. The flowerless gardens contain no flowers. "
    "Background vegetation remains illustrative, not sampled from map tiles.<br>"
    "Below these are targeted corrections to the approved terrace and square layouts, "
    "plus the apartment courtyard retained unchanged. These are supplemental studies, not new game scene types. "
    "Your layout approval is retained; these new comparisons do not invent an A/B vote.<br>"
    '<a href="high-density-town.html">Earlier neighbourhood studies and saved notes</a>.')


def card(image, title, choose=True):
    source = OUT / "images" / f"{image}.png"
    crop = source.with_name(f"{image}-r30-detail.png")
    if not crop.exists():
        with gallery.Image.open(source) as full:
            factor = full.width / 800
            box = (180, 260, 620, 440) if "TownLayout" in image or "HighDensity" in image else (260, 220, 730, 440)
            temporary = crop.with_name(f".{crop.stem}.part.png")
            full.crop(tuple(round(n * factor) for n in box)).save(temporary)
            temporary.replace(crop)
    return (f'<article data-image="{image}"><h3>{html.escape(title)}</h3>'
            f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
            f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{html.escape(title)}"></a>'
            + (f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>' if choose else "")
            + f'<p><a href="images/{image}.png" target="_blank" rel="noopener">Open full-size image</a></p>'
            f'<details><summary>Actual-scene close-up</summary><a href="images/{crop.name}" target="_blank" rel="noopener">'
            f'<img loading="lazy" src="images/{crop.name}" alt="Crop of {image}"></a></details>{note_form(image)}</article>')


def publish():
    catalog, sections = [], []
    titles = {row[0]: row[1] for row in gallery.SCENES}
    groups = [(scene, titles[scene], [f"{scene}-0", f"{scene}-r30-1", f"{scene}-r30-2"],
               ("Original game scene", *labels), scene, "")
              for scene, labels in SCENES.items()]
    groups.extend([
        ("Terrace", "Approved terrace street — road clearance correction",
         ["HighDensityTown-r4-1", "TownLayout-r30-1"],
         ("Earlier approved layout; road overlap noted", "Same frontage; tree beds moved off the road"), "BareTown",
         "Only the four tree-and-bed placements move onto the verges; architecture, road and flower beds are retained."),
        ("Square", "Approved neighbourhood square — perspective correction",
         ["HighDensityTown-r4-3", "TownLayout-r30-2"],
         ("Earlier approved layout; planter perspective noted", "Same square; upper planters moved inward"), "BareTown",
         "The upper planters now converge toward the centre, following the retained apartment courtyard reference."),
    ])
    for key, title, images, labels, scene_id, explanation in groups:
        set_id = f"r30-{key}"
        catalog.append({"id": set_id, "scene_id": scene_id, "images": images})
        sections.append(f'<section id="{key}" data-set="{set_id}"><h2>{html.escape(title)}</h2>'
                        f'<p>{explanation}</p><div class="cards">{"".join(card(i, t) for i, t in zip(images, labels))}</div>'
                        '<p><button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                        '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    # A div rather than a voting section: the approved reference has notes, never a new vote.
    sections.append('<div id="Apartment"><h2>Approved apartment courtyard — retained unchanged</h2>'
                    '<p>Perspective reference. This is the exact earlier image, not a regenerated proposal; '
                    'its existing notes remain attached.</p><div class="cards">'
                    + card("HighDensityTown-r4-2", "Retained approved apartment courtyard", choose=False) + "</div></div>")
    page = PAGE.replace("<!-- SECTIONS -->", "".join(sections)).replace("/* SETS */", json.dumps(catalog))
    gallery.write_review(OUT / "proposals-r30.json", catalog)
    atomic_text(OUT / "town-gardens.html", page)
    from forage_gallery import build as build_gallery
    index = OUT / "index.html"
    earlier_links = re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>', index.read_text())
    build_gallery(render_images=False)
    link = '<p><a href="town-gardens.html"><strong>New: town gardens and retained neighbourhoods</strong></a></p>'
    updated = index.read_text()
    links = [item for item in dict.fromkeys([*earlier_links, link]) if item not in updated]
    atomic_text(index, updated.replace("</header>", "".join(links) + "</header>", 1))


def build(render_only=False):
    gallery.build(render_only=True, revision=REVISION, scenes=RENDER_SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name="town-gardens.html", template=PAGE)
    if render_only:
        return
    # Supplemental pairs have existing study references, not invented original game scenes.
    # Keep the same recovery lock and publication states around this specialized catalog.
    with (ROOT / "target/forage-gallery/proposals-r30.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        checkpoint = OUT / "proposals-r30-progress.json"
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Town renderer inputs changed before publication.")
        try:
            state.update(status="publishing", error=None)
            gallery.write_review(checkpoint, state)
            publish()
            state["status"] = "complete"
            gallery.write_review(checkpoint, state)
        except Exception:
            state.update(status="failed", error=traceback.format_exc())
            gallery.write_review(checkpoint, state)
            raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render-only", action="store_true", help="Recoverably render without changing the live chooser")
    build(render_only=parser.parse_args().render_only)
