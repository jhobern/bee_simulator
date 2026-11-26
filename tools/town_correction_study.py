#!/usr/bin/env python3
"""Revision 32: local gate depth, complete bed edges and separate orchard planting."""

import argparse
import base64
import fcntl
import html
import json
from pathlib import Path
import re
import traceback

import town_garden_study as previous

gallery = previous.gallery
Drawing, OUT, ROOT = previous.Drawing, previous.OUT, previous.ROOT
REVISION = 32
SCENES = previous.SCENES
EXTRA_PATHS = (Path(__file__), Path(previous.__file__), Path(previous.towns.__file__),
               ROOT / "tools/serve_forage_gallery.py",
               *(OUT / "images" / f"{scene}-r30-{variant}.png"
                 for scene in SCENES for variant in (1, 2)),
               *(OUT / "images" / f"{image}.png" for image in
                 ("TownLayout-r30-1", "TownLayout-r30-2", "HighDensityTown-r4-2")))
FRONT_TREE = (581, 286, .76)
GATE_BOX = (80, 188, 176, 304)
ROAD_VP_Y = 278 - 123 * 172 / 312
BASE_BED = previous.towns.garden_bed
BASE_BUILDING = previous.towns.building


def road_edges(y):
    return 348 - (y - 278) * 168 / 172, 471 + (y - 278) * 144 / 172


def terrace_site(side, y):
    depth = (y - ROAD_VP_Y) / (365 - ROAD_VP_Y)
    edge = road_edges(y)[0 if side < 0 else 1]
    return edge + side * 60 * depth, y, 56 * depth / 39


def terrace_ground(d):
    left, right = road_edges(ROAD_VP_Y + 2)
    d.path(f"M{left},{ROAD_VP_Y+2} H{right} L471,278 H348Z", "#89948a")
    distant_width = 16 * 2 / (278 - ROAD_VP_Y)
    d.path(f"M{left-distant_width},{ROAD_VP_Y+2} H{left} L348,278 H332Z", "#ded2b5")
    d.path(f"M{right},{ROAD_VP_Y+2} H{right+distant_width} L487,278 H471Z", "#ded2b5")
    for side in (-1, 1):
        points = []
        for y, setback in ((278, 24), (450, 24), (450, 96), (278, 96)):
            depth = (y - ROAD_VP_Y) / (365 - ROAD_VP_Y)
            edge = road_edges(y)[0 if side < 0 else 1]
            points.append((edge + side * setback * depth, y))
        d.path("M" + " L".join(f"{x},{y}" for x, y in points) + "Z", "#80915d")


def raised_bed(d, x, y, width, depth, flowers=True):
    start = len(d.parts)
    BASE_BED(d, x, y, width, depth, flowers)
    old = d.parts[start:]
    del d.parts[start:]
    d.add(old[0])
    d.add('<g data-wooden-box="complete">')
    d.rect(x - 3, y - 3, width + 6, 7, "#ac9272")
    for xx, color in ((x - 3, "#997b59"), (x + width - 3, "#b39874")):
        d.path(f"M{xx},{y-3} h6 V{y+depth+7} h-6Z", color)
        d.line(xx + 1, y - 2, xx + 1, y + depth + 5, "#d0b68c", .8)
    d.end()
    d.parts.extend(old[1:])


def facade(d, x, y, width, height, wall, floors=3, shop=False):
    if shop:
        BASE_BUILDING(d, x, y, width, height, wall, floors, shop)
        return
    old_door = x + width * .46
    door = x + (width - 17) / 2
    blocked_rects, blocked_lines = set(), set()
    shifted_rects, shifted_lines = {}, {}
    columns = max(2, int(width / 34))
    yy = y - height + 16 + (floors - 1) * (height - 25) / floors
    for column in range(columns):
        xx = x + (column + .5) * width / columns - 7
        if xx - 2 < door + 20 and xx + 16 > door - 3 and yy + 22 > y - 31:
            rects = ((xx - 2, yy - 2, 18, 24), (xx, yy, 14, 20))
            lines = ((xx + 7, yy, xx + 7, yy + 20), (xx, yy + 8, xx + 14, yy + 8))
            if columns % 2 and column == columns // 2:
                blocked_rects.update(rects)
                blocked_lines.update(lines)
            else:
                delta = door - 3 - (xx + 16) if xx + 7 < x + width / 2 else door + 20 - (xx - 2)
                shifted_rects.update({rect: delta for rect in rects})
                shifted_lines.update({line: delta for line in lines})

    class Openings:
        def __getattr__(self, name):
            return getattr(d, name)

        def rect(self, xx, yy, w, h, color):
            if (xx, yy, w, h) in blocked_rects:
                return
            if (xx, yy, w, h) == (old_door, y - 31, 17, 31):
                xx = door
            elif (xx, yy, w, h) == (old_door - 3, y - 2, 23, 3):
                xx = door - 3
            else:
                xx += shifted_rects.get((xx, yy, w, h), 0)
            d.rect(xx, yy, w, h, color)

        def line(self, *args, **kwargs):
            if args[:4] not in blocked_lines:
                delta = shifted_lines.get(args[:4], 0)
                d.line(args[0] + delta, args[1], args[2] + delta, *args[3:], **kwargs)

        def ellipse(self, xx, yy, rx, ry, color, *args, **kwargs):
            if (xx, yy, rx, ry) == (old_door + 13, y - 14, 1, 1):
                xx = door + 13
            d.ellipse(xx, yy, rx, ry, color, *args, **kwargs)

    BASE_BUILDING(Openings(), x, y, width, height, wall, floors, shop)


def dense_scene(variant):
    towns = previous.towns
    old = towns.Drawing, towns.building, towns.garden_bed, towns.corrected_tree
    back_beds = []

    class GroundDrawing(Drawing):
        def rect(self, x, y, width, height, color):
            # These three distant blocks formerly sealed the street. The original
            # hills now show through the opening; all six actual terraces remain.
            if variant == 1 and ((x in (334, 393, 452) and width == 54)
                                 or (x in (332, 391, 450) and width == 58)):
                return
            super().rect(x, y, width, height, color)
            if variant == 1 and (x, y, width, height) == (0, 277, 800, 173):
                terrace_ground(self)

    def bed(d, x, y, width, depth, flowers=True):
        if variant == 1 and depth == 9:
            side = -1 if x < 400 else 1
            xx, yy, scale = terrace_site(side, 306 if y < 330 else 365)
            d.group(xx, yy, scale)
            raised_bed(d, -19.5, -5, 39, 9, flowers)
            d.end()
            return
        if variant == 3 and y == 350:
            d.add("<!-- REAR SQUARE PLANTERS -->")
        if variant == 3 and y == 291:
            start = len(d.parts)
            raised_bed(d, previous.SQUARE_BACK_BEDS[x], y, width, depth, flowers)
            back_beds.extend(d.parts[start:])
            del d.parts[start:]
        else:
            raised_bed(d, x, y, width, depth, flowers)

    def tree(d, species, x, y, scale):
        if variant == 1:
            xx, yy, _ = terrace_site(-1 if x < 400 else 1, 306 if y < 330 else 365)
            d.group(xx - x, yy - y)
        old[3](d, species, x, y, scale)
        if variant == 1:
            d.end()

    towns.Drawing, towns.building, towns.garden_bed, towns.corrected_tree = GroundDrawing, facade, bed, tree
    try:
        return towns.scene(variant).replace("<!-- REAR SQUARE PLANTERS -->", "".join(back_beds))
    finally:
        towns.Drawing, towns.building, towns.garden_bed, towns.corrected_tree = old


def backdrop(d, scene):
    data = base64.b64encode((OUT / "images/BareGrass-0.png").read_bytes()).decode()
    d.add(f'<image href="data:image/png;base64,{data}" width="800" height="450"/>')
    for i, (x, y, scale) in enumerate(((38, 271, .39), (419, 267, .31), (742, 276, .46))):
        start = len(d.parts)
        species = "AppleBlossom" if "Apple" in scene or i != 1 else "CherryBlossom"
        gallery.trees.blue_gum(d, x, y, scale, 1, round(x), species=species,
                               flowers=scene != "BareTown", refined=True)
        for j in range(start, len(d.parts)):
            d.parts[j] = re.sub(
                r"#[0-9a-fA-F]{6}",
                lambda m: "#" + "".join(f"{round(int(m[0][k:k+2],16)*.75+haze*.25):02x}"
                                       for k, haze in zip((1, 3, 5), (151, 165, 158))), d.parts[j])


def gate_opening(d):
    """A view through the wall precedes its reveals, threshold and open gate leaf."""
    d.add('<defs><clipPath id="gate-repair"><rect x="80" y="188" width="96" height="116"/>'
          '</clipPath><clipPath id="gate-aperture"><rect x="91" y="205" width="74" height="91"/>'
          '</clipPath></defs><g clip-path="url(#gate-repair)">')
    d.path("M91,295 H164 L168,304 H91Z", "#d9c7a6")
    d.add('<g clip-path="url(#gate-aperture)" data-gate-layer="view">')
    d.rect(91, 205, 74, 91, "#a7c3cc")
    d.path("M91,235 Q112,225 131,234 T165,230 V296 H91Z", "#849d85")
    d.path("M91,247 Q115,237 138,247 L165,242 V296 H91Z", "#94aa72")
    d.path("M122,241 L130,241 157,284 99,284Z", "#cfbf9b")
    d.line(117, 254, 140, 254, "#c1b392", .7)
    d.line(109, 269, 149, 269, "#bdaf8d", .8)
    for x, y in ((105, 250), (147, 249), (151, 263)):
        d.path(f"M{x},{y} l-2,-5 M{x},{y} l2,-4", stroke="#6c8756", width=.7)
    d.end()
    d.add('<g data-gate-layer="wall-depth">')
    d.path("M91,205 H165 L157,213 H99Z", "#947c60")
    d.path("M91,205 L99,213 V284 L91,296Z", "#a88d6b")
    d.path("M165,205 L157,213 V284 L165,296Z", "#d5b891")
    for y in (227, 253, 279):
        d.line(91, y, 99, y + 3, "#c1a381", .8)
        d.line(157, y + 3, 165, y, "#ead0a8", .8)
    d.path("M91,296 L99,284 H157 L165,296Z", "#d9cfb3")
    d.line(93, 295, 163, 295, "#a89a7d", 1.1)
    d.rect(90, 201, 76, 5, "#dfc49c")
    d.end()
    d.path("M94,292 L124,277 130,281 98,297Z", "#948c6d", opacity=.32)
    d.add('<g data-gate-layer="open-leaf">')
    # Both top and bottom recede toward eye level: the far stile is shorter.
    for x in (98, 104, 110, 116, 121):
        t = (x - 94) / 30
        d.line(x, 218 + t * 14, x, 292 - t * 15, "#8ea389", 3.1 - t * .8)
    d.path("M94,218 L124,232 V277 L94,292Z", stroke="#426652", width=2.3)
    d.line(96, 288, 122, 235, "#587b60", 2)
    for y in (225, 282):
        d.line(88, y, 95, y, "#435649", 2)
        d.ellipse(94, y, 1.4, 2, "#64725c")
    d.ellipse(124, 254, 1.4, 1.4, "#d9b970")
    d.end()
    d.end()


def planted_bed(d, bounds, seed, flowers=True, *, source_bounds=None):
    x, y, width, depth = bounds
    end = y + depth
    d.rect(x, y, width, depth, "#625d40")
    # Back/side edges sit behind the identical plants; the near edge remains in front.
    d.path(f"M{x},{end} V{y} H{x+width} V{end}", stroke="#bfa17a", width=6)
    d.path(f"M{x-1.5},{end} V{y-1.5} H{x+width}", stroke="#dac09a", width=1.4)
    roots = previous.roots_for_bed(source_bounds or bounds, seed)
    for xx, yy, kind, plant_seed in sorted(roots, key=lambda p: p[1]):
        if source_bounds and not (x + 10 < xx < x + width - 10 and y + 6 < yy < end - 10):
            continue
        previous.garden_plant(d, xx, yy, .52 + (yy - 290) / 190, plant_seed, kind, flowers)
    d.path(f"M{x+width},{y} V{end} H{x}", stroke="#bfa17a", width=6)
    d.path(f"M{x+width},{end-3} H{x}", stroke="#dac09a", width=1.4)


def tree_patch(d, bounds):
    x, y, width, depth = bounds
    d.rect(x, y, width, depth, "#788752")
    d.path(f"M{x},{y+depth} V{y} H{x+width} V{y+depth}", stroke="#bfa17a", width=4)
    d.line(x, y, x + width, y, "#d9bd97", 1.2)
    d.line(x, y + depth, x + width, y + depth, "#bfa17a", 4)


def rear_layout(scene):
    if scene == "TownAppleBlossom":
        return [(268, 298, 54, 51), (453, 298, 115, 51), (698, 298, 88, 51)], [
            (350, 298, 75, 32), (595, 298, 75, 32)]
    if scene in ("TownCherryBlossom", "BareTown"):
        return [(268, 298, 243, 51), (657, 298, 129, 51)], [(536, 300, 94, 46)]
    return [(268, 298, 518, 51)], []


def render(scene, variant):
    if scene == "HighDensityTown" and variant in (1, 2, 3):
        return dense_scene(variant)
    if scene not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported town correction: {scene}/{variant}")
    d = Drawing(3030 + variant)
    backdrop(d, scene)
    active = scene != "BareTown"
    species = "AppleBlossom" if "Apple" in scene or not active else "CherryBlossom"
    if variant == 1:
        previous.cottage(d, 1)
        for x, y, size in ((336, 322, 12), (362, 326, 14), (386, 330, 10)):
            previous.pot(d, x, y, size, round(x), active)
        if scene != "CottageGarden":
            gallery.trees.blue_gum(d, *FRONT_TREE, 1, 906, species=species, flowers=active, refined=True)
        for index, bounds in enumerate(previous.bed_bounds(1)):
            planted_bed(d, bounds, 470 + index, active)
            if index == 1 and scene == "CottageGarden":
                for x in (488, 689):
                    previous.garden_plant(d, x, 329, 1.22, x, 3, flowers=False)
    else:
        previous.courtyard(d)
        gate_opening(d)
        beds, patches = rear_layout(scene)
        planted_bed(d, previous.bed_bounds(2)[0], 470, active)
        for bounds in beds:
            planted_bed(d, bounds, 471, active, source_bounds=previous.bed_bounds(2)[1])
        for bounds in patches:
            tree_patch(d, bounds)
        if scene == "TownAppleBlossom":
            for x in (280, 777):
                d.line(x, 161, x, 321, "#877457", 4)
            for y in (188, 222, 256):
                d.line(280, y, 777, y, "#6d7965", .8)
            for x in (388, 634):
                previous.espalier(d, x, 310, x)
        elif scene != "CottageGarden":
            gallery.trees.blue_gum(d, 581, 325, .88, 1, 906,
                                   species=species, flowers=active, refined=True)
        else:
            for x in (488, 689):
                previous.garden_plant(d, x, 329, 1.22, x, 3, flowers=False)
        for x, y, size in ((220, 330, 13), (249, 338, 16), (277, 347, 11)):
            previous.pot(d, x, y, size, x, active)
        planted_bed(d, previous.bed_bounds(2)[2], 472, active)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Town corrections: gates, bed edges and fruit trees")
PAGE = PAGE.replace("repeat(3,minmax(0,1fr))", "repeat(2,minmax(0,1fr))")
PAGE = PAGE.replace(
    "First new batch: seven scenes, each with the original and two 1600 x 900 proposals.\n"
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.\n"
    "Background vegetation is illustrative, not sampled from neighbouring map tiles yet.",
    "Your liked mixed planting and architecture are retained. Each scene compares its earlier and corrected "
    "front-garden composition A, then its earlier and corrected walled composition B. "
    "Edging is complete; courtyard fronts are straight. Gate openings have wall depth and a continuing path, "
    "with a visibly open, receding gate. Front fruit trees stand on the lawn behind beds; "
    "courtyard trees and trained apples have separate edged patches. Quiet fruit trees replace distant gums, "
    "without flowers in BareTown. Existing plants retain their positions wherever the requested patches allow.<br>"
    "The three neighbourhood layouts follow below: the terrace has paired tree setbacks and a receding road, "
    "all raised planters have complete wooden sides, and residential doors are centred without overlapping windows.<br>"
    "These comments are not A/B votes. "
    '<a href="town-gardens.html">Full earlier town review, originals and retained neighbourhood studies</a>.')


def card(image, title, variant):
    parts = [f'<article data-image="{image}"><h3>{html.escape(title)}</h3>'
             f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
             f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{html.escape(title)}"></a>'
             f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>']
    crops = (("Rear façades and tree setbacks", (145, 175, 610, 383)),
             ("Complete raised wooden borders", (0, 285, 800, 449))) if variant == 0 else (
            ("Gate opening" if variant == 2 else "Tree placement",
             (76, 188, 178, 306) if variant == 2 else (435, 140, 710, 357)),
            ("Bed edges and planting", (260, 290, 790, 449) if variant == 2 else (385, 294, 790, 445)))
    for index, (label, box) in enumerate(crops):
        kind = "edges" if index else "gate" if variant == 2 else "tree" if variant == 1 else "facade"
        crop = OUT / "images" / f"{image}-r32-{kind}.png"
        if not crop.exists():
            with gallery.Image.open(OUT / "images" / f"{image}.png") as full:
                factor = full.width / 800
                temporary = crop.with_name(f".{crop.stem}.part.png")
                full.crop(tuple(round(v * factor) for v in box)).save(temporary)
                temporary.replace(crop)
        parts.append(f'<details><summary>{label}</summary><a href="images/{crop.name}" target="_blank" rel="noopener">'
                     f'<img loading="lazy" src="images/{crop.name}" alt="{html.escape(label)} — {image}"></a></details>')
    return "".join(parts) + previous.note_form(image) + "</article>"


def publish():
    catalog, sections = [], []
    titles = {row[0]: row[1] for row in gallery.SCENES}
    for scene in SCENES:
        images = [f"{scene}-r{revision}-{variant}" for variant in (1, 2) for revision in (30, 32)]
        catalog.append({"id": f"r32-{scene}", "scene_id": scene, "images": images})
        cards = [card(image, f"{'A — front garden' if i < 2 else 'B — walled garden'}: "
                      f"{'earlier r30' if i % 2 == 0 else 'corrected r32'}", 1 if i < 2 else 2)
                 for i, image in enumerate(images)]
        sections.append(f'<section id="{scene}" data-set="r32-{scene}"><h2>{html.escape(titles[scene])}</h2>'
                        f'<div class="cards">{"".join(cards)}</div><p>'
                        '<button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                        '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    for key, variant, earlier, title in (
            ("Terrace", 1, "TownLayout-r30-1", "Terrace — equal setbacks, raised boxes, centred doors and road depth"),
            ("Apartment", 2, "HighDensityTown-r4-2", "Apartment courtyard — complete boxes and separate façade openings"),
            ("Square", 3, "TownLayout-r30-2", "Neighbourhood square — complete raised planter edges")):
        images = [earlier, f"HighDensityTown-r32-{variant}"]
        catalog.append({"id": f"r32-{key}", "scene_id": "BareTown", "images": images})
        cards = [card(image, "Earlier retained layout" if i == 0 else "Same layout with requested corrections", 0)
                 for i, image in enumerate(images)]
        sections.append(f'<section id="{key}" data-set="r32-{key}"><h2>{title}</h2>'
                        f'<div class="cards">{"".join(cards)}</div><p>'
                        '<button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                        '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    gallery.write_review(OUT / "proposals-r32.json", catalog)
    previous.atomic_text(OUT / "town-corrections.html",
                         PAGE.replace("<!-- SECTIONS -->", "".join(sections)).replace("/* SETS */", json.dumps(catalog)))
    from forage_gallery import build as build_gallery
    index = OUT / "index.html"
    links = re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>', index.read_text())
    links.append('<p><a href="town-corrections.html"><strong>New: town gates, complete bed edges and fruit trees</strong></a></p>')
    build_gallery(render_images=False)
    content = index.read_text()
    previous.atomic_text(index, content.replace("</header>", "".join(link for link in dict.fromkeys(links)
                                                                     if link not in content) + "</header>", 1))


def build(render_only=False):
    checkpoint = OUT / "proposals-r32-progress.json"
    if not checkpoint.exists() and any((OUT / "images" / f"HighDensityTown-r32-{v}.png").exists() for v in (1, 2, 3)):
        raise ValueError("Dense town images exist without their recovery checkpoint")
    gallery.build(render_only=True, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name="town-corrections.html", template=PAGE)
    with (ROOT / "target/forage-gallery/proposals-r32.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Town correction inputs changed before publication")
        try:
            state.update(status="rendering", error=None)
            gallery.write_review(checkpoint, state)
            for variant in (1, 2, 3):
                name = f"HighDensityTown-r32-{variant}"
                image = OUT / "images" / f"{name}.png"
                if image.exists():
                    with gallery.Image.open(image) as full:
                        full.load()
                        if full.size != (1600, 900):
                            raise ValueError(f"Invalid dense town image: {name}")
                    if name in state["completed"] and state["completed"][name] != gallery.digest(image):
                        raise ValueError(f"Dense town image changed: {name}")
                    print(f"Reusing {name}", flush=True)
                else:
                    if name in state["completed"]:
                        raise ValueError(f"Completed dense town image missing: {name}")
                    print(f"Rendering {name}", flush=True)
                    gallery.render_image("HighDensityTown", variant, image, renderer=render)
                state["completed"][name] = gallery.digest(image)
                gallery.write_review(checkpoint, state)
            if render_only:
                state["status"] = "rendered"
                gallery.write_review(checkpoint, state)
                return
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
    parser.add_argument("--render-only", action="store_true")
    build(render_only=parser.parse_args().render_only)
