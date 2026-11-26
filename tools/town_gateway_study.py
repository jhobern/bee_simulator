#!/usr/bin/env python3
"""Revision 33: two tall gateway styles on one coherent courtyard ground plane."""

import argparse
import math
from pathlib import Path
import random

import town_correction_study as previous

gallery = previous.gallery
Drawing, OUT = previous.Drawing, previous.OUT
REVISION = 33
SCENES = {scene: ("Full-wall-height opening — inward gate", "Tall arched entrance — inward gate")
          for scene in previous.SCENES}
EXTRA_PATHS = (Path(__file__), Path(previous.__file__), *previous.EXTRA_PATHS[1:],
               *(OUT / "images" / f"{scene}-r32-2.png" for scene in SCENES))
EXTRA_PATHS += (OUT / "images/HighDensityTown-r32-1.png",)
VP = (75., 110.)
CAMERA_HEIGHT = 3.3
FOCAL_LENGTH = 170.
WALL_DEPTH = FOCAL_LENGTH * CAMERA_HEIGHT / (296 - VP[1])
WALL_THICKNESS = .22
LEFT = (91 - VP[0]) * WALL_DEPTH / FOCAL_LENGTH
RIGHT = (164 - VP[0]) * WALL_DEPTH / FOCAL_LENGTH
GATE_WIDTH = RIGHT - LEFT - .14
GATE_HEIGHT = 1.35
GATE_ANGLE = math.radians(72)
OLD_COURTYARD = previous.previous.courtyard


def project(x, depth, height=0):
    return (VP[0] + FOCAL_LENGTH * x / depth,
            VP[1] + FOCAL_LENGTH * (CAMERA_HEIGHT - height) / depth)


def polygon(d, points, fill, stroke="none", width=1):
    d.path("M" + " L".join(f"{x:.4f},{y:.4f}" for x, y in points) + "Z", fill, stroke, width)


def path_edges(depth):
    return project(LEFT, depth), project(RIGHT, depth)


def tile_rows():
    return [WALL_DEPTH - i * .34 for i in range(1, 6)]


def ground(d):
    d.rect(0, 296, 800, 154, "#c6b38e")
    for depth in tile_rows():
        yy = project(0, depth)[1]
        if yy < 450:
            d.line(0, yy, 800, yy, "#ac9d80", .8)
    near = FOCAL_LENGTH * CAMERA_HEIGHT / (450 - VP[1])
    for index in range(-3, 15):
        x = index * .85
        d.line(*project(x, WALL_DEPTH), *project(x, near), "#ac9d80", .8)
    polygon(d, [*path_edges(WALL_DEPTH), *reversed(path_edges(near))], "#d9c7a6")
    for depth in tile_rows():
        if project(0, depth)[1] < 450:
            d.line(*project(LEFT, depth), *project(RIGHT, depth), "#c2b18f", .65)


def gate_point(across, height):
    return project(LEFT + .07 + across * math.cos(GATE_ANGLE),
                   WALL_DEPTH + WALL_THICKNESS + .025 + across * math.sin(GATE_ANGLE), height)


def gate_leaf(d):
    corners = [gate_point(0, .06), gate_point(GATE_WIDTH, .06),
               gate_point(GATE_WIDTH, GATE_HEIGHT), gate_point(0, GATE_HEIGHT)]
    d.add('<g data-gateway-layer="inward-leaf">')
    for i in range(1, 7):
        across = GATE_WIDTH * i / 7
        d.line(*gate_point(across, .1), *gate_point(across, GATE_HEIGHT - .04), "#789580", 1.8)
    polygon(d, corners, "none", "#3f6656", 2.1)
    d.line(*gate_point(.04, .12), *gate_point(GATE_WIDTH - .04, GATE_HEIGHT - .05), "#527861", 1.8)
    for height in (.23, 1.15):
        pin = gate_point(0, height)
        anchor = project(LEFT + .015, WALL_DEPTH + WALL_THICKNESS, height)
        d.line(*anchor, *gate_point(.14, height), "#405b4c", 1.5)
        d.ellipse(*pin, 1.3, 2, "#566e56")
    d.ellipse(*gate_point(GATE_WIDTH, .72), 1.25, 1.25, "#d8bb7a")
    d.end()


def aperture(style, depth=WALL_DEPTH):
    if style == 1:
        height = (296 - 158) * WALL_DEPTH / FOCAL_LENGTH
        return [project(LEFT, depth), project(RIGHT, depth),
                project(RIGHT, depth, height), project(LEFT, depth, height)]
    spring = (296 - 178) * WALL_DEPTH / FOCAL_LENGTH
    rise = (178 - 140) * WALL_DEPTH / FOCAL_LENGTH
    middle, radius = (LEFT + RIGHT) / 2, (RIGHT - LEFT) / 2
    return [project(LEFT, depth), project(RIGHT, depth)] + [
        project(middle + radius * math.cos(t), depth, spring + rise * math.sin(t))
        for t in [i * math.pi / 32 for i in range(33)]]


def gateway(d, style):
    points = aperture(style)
    boundary = "M" + " L".join(f"{x:.4f},{y:.4f}" for x, y in points) + "Z"
    if style == 2:
        # The arch rises above the old coping rather than retaining its low lintel.
        d.path("M83,296 V178 A44,47 0 0 1 172,178 V296 H164 V178 "
               "A36.5,38 0 0 0 91,178 V296Z", "#d9bb94")
    else:
        for x in (83, 164):
            d.rect(x, 151, 8, 145, "#d9bb94")
            d.rect(x - 2, 149, 12, 6, "#e8cba3")
    d.add(f'<defs><clipPath id="gateway-aperture"><path d="{boundary}"/></clipPath></defs>')
    d.add('<g clip-path="url(#gateway-aperture)" data-gateway-layer="beyond-wall">')
    d.rect(80, 125, 95, 180, "#8daec8")
    d.path("M80,199 Q105,173 134,190 T175,181 V296 H80Z", "#91a59a")
    d.path("M80,212 Q110,195 142,205 T175,198 V296 H80Z", "#92a977")
    far = 6.2
    polygon(d, [*path_edges(far), *reversed(path_edges(WALL_DEPTH))], "#d9c7a6")
    for i in range(1, 6):
        depth = WALL_DEPTH + i * .55
        d.line(*project(LEFT, depth), *project(RIGHT, depth), "#bfb28f", .6)
    for x, depth in ((RIGHT + .2, 4.2), (RIGHT + .35, 5.4), (RIGHT + .7, 6.9)):
        xx, yy = project(x, depth)
        d.path(f"M{xx},{yy} l-2,-4 M{xx},{yy} l2,-3", stroke="#738a5b", width=.6)
    gate_leaf(d)
    d.end()
    d.add('<g data-gateway-layer="near-reveals">')
    back = aperture(style, WALL_DEPTH + WALL_THICKNESS)
    polygon(d, [points[0], back[0], back[-1], points[-1]], "#b39773")
    polygon(d, [points[1], back[1], back[2], points[2]], "#d7bb96")
    if style == 2:
        for i in range(2, len(points) - 1):
            polygon(d, [points[i], back[i], back[i + 1], points[i + 1]], "#ad9474")
        for i in (5, 10, 15, 20, 25, 30):
            xx, yy = points[i]
            d.line(xx, yy, xx + (xx - 127.5) * .15, yy - 5, "#b79b79", .7)
    polygon(d, [points[0], points[1], back[1], back[0]], "#d8c9a8")
    d.line(*points[0], *points[1], "#ad9c7c", .9)
    d.end()


def courtyard(d, style):
    start = len(d.parts)
    OLD_COURTYARD(d)
    old = d.parts[start:]
    del d.parts[start:]
    # Retain all original wall masonry; replace only paving and the old gate zone.
    for part in old:
        if '<rect x="91" y="205"' in part:
            break
        if 'd="M0,303 L800,290 V450 H0Z"' not in part and 'stroke="#a9987c"' not in part:
            d.add(part)
    ground(d)
    gateway(d, style)


def render(scene, variant):
    if scene == "Terrace" and variant == 1:
        return terrace_scene()
    if scene not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported gateway proposal: {scene}/{variant}")
    d = Drawing(3032)
    previous.backdrop(d, scene)
    courtyard(d, variant)
    active = scene != "BareTown"
    beds, patches = courtyard_layout(scene)
    for bounds in patches:
        projected_bed(d, bounds, None, flowers=False, soil="#788752")
    if scene == "TownAppleBlossom":
        trellis(d)
    elif scene != "CottageGarden":
        x, y = project(8.55, 2.83, .09)
        gallery.trees.blue_gum(d, x, y, .81, 1, 906,
                               species="CherryBlossom" if active else "AppleBlossom",
                               flowers=active, refined=True)
    else:
        for x in (5.5, 8.7):
            xx, yy = project(x, 2.7, .07)
            previous.previous.garden_plant(d, xx, yy, 1.1, round(x * 100), 3, flowers=False)
    for index, bounds in enumerate(beds):
        projected_bed(d, bounds, 470 + index, flowers=active)
    for x, depth, radius in ((2.14, 2.57, .18), (2.47, 2.48, .22), (2.83, 2.4, .16)):
        xx, yy = project(x, depth)
        previous.previous.pot(d, xx, yy, FOCAL_LENGTH * radius / depth, round(x * 100), active)
    return d.finish()


def courtyard_layout(scene):
    # Bounds are x-left, x-right, near-depth, far-depth in metres, not screen rectangles.
    common = [(-.72, -.22, 1.7, 2.95), (2.36, 7.05, 1.69, 1.98)]
    if scene == "TownAppleBlossom":
        rear = [(2.9, 4.25, 2.36, 2.75), (5.95, 8.05, 2.36, 2.75), (9.75, 10.1, 2.36, 2.75)]
        patches = [(4.55, 5.65, 2.48, 2.965), (8.35, 9.45, 2.48, 2.965)]
    elif scene in ("TownCherryBlossom", "BareTown"):
        rear = [(2.9, 7.5, 2.36, 2.75), (9.6, 10.1, 2.36, 2.75)]
        patches = [(7.8, 9.3, 2.48, 2.965)]
    else:
        rear, patches = [(2.9, 10.1, 2.36, 2.75)], []
    return sorted(common + rear, key=lambda b: b[2], reverse=True), patches


def bed_roots(bounds, seed):
    left, right, near, far = bounds
    rng = random.Random(seed)
    columns, rows = max(2, round((right - left) / .18)), max(2, round((far - near) / .14))
    for row in range(rows):
        for column in range(columns):
            x = left + .07 + (right - left - .14) * (column + rng.uniform(.15, .85)) / columns
            depth = near + .055 + (far - near - .11) * (row + rng.uniform(.15, .85)) / rows
            yield x, depth, (column // 3 + row // 2) % 4, rng.randrange(100000)


def projected_bed(d, bounds, seed, flowers=True, soil="#625d40", projection=project, height=.09):
    left, right, near, far = bounds
    corners = [(left, far), (right, far), (right, near), (left, near)]
    top = [projection(x, depth, height) for x, depth in corners]
    base = [projection(x, depth) for x, depth in corners]
    polygon(d, top, soil)
    for i in range(4):
        j = (i + 1) % 4
        polygon(d, [base[i], base[j], top[j], top[i]], "#ad9270")
        d.line(*top[i], *top[j], "#d7bd96", 2)
    if seed is not None:
        for x, depth, kind, plant_seed in sorted(bed_roots(bounds, seed), key=lambda p: -p[1]):
            xx, yy = projection(x, depth, height)
            scale = 1.9 / depth if projection is project else 5.2 / depth
            previous.previous.garden_plant(d, xx, yy, scale, plant_seed, kind, flowers)
    polygon(d, [base[2], base[3], top[3], top[2]], "#ad9270")
    d.line(*top[2], *top[3], "#d7bd96", 2)


TRELLIS_DEPTH = 2.87
TRELLIS_POSTS = (3.2, 10.4)
TRELLIS_TREES = (5.1, 8.9)


def trellis(d):
    for x in TRELLIS_POSTS:
        projected_bed(d, (x - .12, x + .12, 2.78, 2.96), None, soil="#afaa8b", height=.07)
        d.line(*project(x, TRELLIS_DEPTH, .07), *project(x, TRELLIS_DEPTH, 2.47), "#877457", 3.8)
    for level in (54, 88, 122):
        height = .09 + level * TRELLIS_DEPTH / FOCAL_LENGTH
        d.line(*project(TRELLIS_POSTS[0], TRELLIS_DEPTH, height),
               *project(TRELLIS_POSTS[1], TRELLIS_DEPTH, height), "#6d7965", .8)
    for x, seed in zip(TRELLIS_TREES, (388, 634)):
        d.group(*project(x, TRELLIS_DEPTH, .09))
        previous.previous.espalier(d, 0, 0, seed)
        d.end()


STREET_VP = (400., 125.)
STREET_CAMERA = 8.
STREET_FOCAL = 320.
ROAD_HALF_WIDTH = 4.5
WALK_OUTER = 5.85
TREE_SETBACK = 8.4
TREE_DEPTHS = (14.4, 10.8)
CROSS_NEAR, CROSS_FAR, FAR_WALK = 22.3, 25.3, 27.3


def street_project(x, depth, height=0):
    return (STREET_VP[0] + STREET_FOCAL * x / depth,
            STREET_VP[1] + STREET_FOCAL * (STREET_CAMERA - height) / depth)


def street_quad(d, left, right, near, far, color):
    polygon(d, [street_project(left, near), street_project(right, near),
                street_project(right, far), street_project(left, far)], color)


def street_building(d, left, right, depth, height, color):
    def face(x0, x1, z0, z1, fill):
        polygon(d, [street_project(x0, depth, z0), street_project(x1, depth, z0),
                    street_project(x1, depth, z1), street_project(x0, depth, z1)], fill)

    inside = right if right < 0 else left
    polygon(d, [street_project(inside, depth), street_project(inside, depth + .9),
                street_project(inside, depth + .9, height), street_project(inside, depth, height)], "#8b8878")
    face(left, right, 0, height, color)
    polygon(d, [street_project(left, depth, height), street_project(right, depth, height),
                street_project(right, depth + .9, height), street_project(left, depth + .9, height)], "#626f6b")
    face(left - .06, right + .06, height - .14, height, "#e2d6ba")
    middle = (left + right) / 2
    columns = min(5, max(2, round((right - left) / 1.6)))
    for z in (2.45, 4.9):
        d.line(*street_project(left + .05, depth, z), *street_project(right - .05, depth, z), "#d7c6a7", 1)
    for bottom in (.65, 3., 5.2):
        for i in range(columns):
            center = left + (i + .5) * (right - left) / columns
            if bottom < 2 and abs(center - middle) < 1.05:
                continue
            face(center - .5, center + .5, bottom - .07, bottom + 1.37, "#eaddbd")
            face(center - .43, center + .43, bottom, bottom + 1.3, "#536f72")
            d.line(*street_project(center, depth, bottom), *street_project(center, depth, bottom + 1.3), "#c8d8c6", 1)
            d.line(*street_project(center - .43, depth, bottom + .78),
                   *street_project(center + .43, depth, bottom + .78), "#c8d8c6", 1)
    face(middle - .45, middle + .45, 0, 2.1, "#5d7568")
    d.ellipse(*street_project(middle + .3, depth, 1.05), .9, .9, "#dcc58c")
    face(middle - .52, middle + .52, -.03, .05, "#c4bea8")


def terrace_tree(d, side, depth, seed):
    x = side * TREE_SETBACK
    projected_bed(d, (x - 1, x + 1, depth - .35, depth + .35), None,
                  soil="#6f824c", projection=street_project, height=.2)
    xx, yy = street_project(x, depth, .2)
    gallery.trees.blue_gum(d, xx, yy, .5 * 10.8 / depth, 1, seed,
                           species="CherryBlossom", flowers=True)


def terrace_scene():
    d = Drawing(903)
    d.rect(0, 0, 800, 450, "url(#sky)")
    d.path("M0,177 Q120,133 255,172 T520,149 T800,159 V450 H0Z", "#92a89a")
    d.rect(0, 240, 800, 210, "#c2b89d")
    street_quad(d, -20, 20, CROSS_NEAR, CROSS_FAR, "#89948a")
    street_quad(d, -ROAD_HALF_WIDTH, ROAD_HALF_WIDTH, 7.5, CROSS_FAR, "#89948a")
    street_quad(d, -20, 20, CROSS_FAR, FAR_WALK, "#ded2b5")
    for side in (-1, 1):
        edges = sorted((side * ROAD_HALF_WIDTH, side * WALK_OUTER))
        street_quad(d, *edges, 7.5, CROSS_NEAR, "#ded2b5")
        edges = sorted((side * 6.1, side * 9.65))
        street_quad(d, *edges, 7.5, CROSS_NEAR, "#81925d")
    street_building(d, -5.5, 5.5, FAR_WALK, 7, "#d1c09e")
    for depth, outer, height, colors in (
            (19.5, 14.8, 7.0, ("#c7af90", "#acb7a2")),
            (14.5, 14.8, 7.0, ("#d4c39e", "#bba690")),
            (11.8, 15.0, 7.0, ("#c1987c", "#d2c6a4"))):
        for side, color in zip((-1, 1), colors):
            bounds = sorted((side * 10.3, side * outer))
            street_building(d, *bounds, depth, height, color)
    for index, depth in enumerate(TREE_DEPTHS):
        for side, seed in zip((-1, 1), ((634, 824), (614, 947))[index]):
            terrace_tree(d, side, depth, seed)
    for side in (-1, 1):
        bounds = sorted((side * 7.25, side * 10.35))
        projected_bed(d, (*bounds, 9., 9.7), 789 if side < 0 else 791,
                      projection=street_project, height=.2)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Two taller courtyard gateways")
PAGE = PAGE.replace(
    "First new batch: seven scenes, each with the original and two 1600 x 900 proposals.\n"
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.\n"
    "Background vegetation is illustrative, not sampled from neighbouring map tiles yet.",
    "Each walled scene retains its revision-32 reference beside two new gateway alternatives: "
    "an opening all the way to the wall top, and a taller arched doorway. Both use the same corrected "
    "ground plane for paving, continuing path and a rigid gate swinging inward from recessed hinges. "
    "The taller openings provide standing headroom. Straight beds, wooden sides, separate tree patches "
    "and their roots now share this projection; the liked mixed planting and espalier treatment are retained. "
    "Trellis posts stand on dedicated footings beside the wall, behind the flowers.<br>"
    "A revised terrace study below adds a terminating T-junction and far-side building; projected tree planters "
    "and whole crowns sit outside continuous pavements. Front gardens, apartment courtyard and square are not rerendered.<br>"
    '<a href="town-corrections.html">Previous town corrections and neighbourhood studies</a>. '
    "Your request to see both styles is not an artwork vote.")


def publish():
    import json
    import re
    from forage_gallery import build as build_gallery
    catalog, sections = [], []
    titles = {row[0]: row[1] for row in gallery.SCENES}
    for scene, labels in SCENES.items():
        images = [f"{scene}-r32-2", f"{scene}-r33-1", f"{scene}-r33-2"]
        set_id = f"r33-{scene}"
        catalog.append({"id": set_id, "scene_id": scene, "images": images})
        cards = []
        for image, title in zip(images, ("Earlier r32 courtyard gateway", *labels)):
            parts = [f'<article data-image="{image}"><h3>{title}</h3>'
                     f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
                     f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{title}"></a>'
                     f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>']
            for label, box, kind in (("Gateway and hinges", (74, 125, 180, 310), "gate"),
                                     ("Paving and continuous path", (60, 270, 320, 450), "path"),
                                     ("Projected beds and trellis plane", (220, 140, 800, 450), "beds")):
                crop = OUT / "images" / f"{image}-r33-{kind}.png"
                if not crop.exists():
                    with gallery.Image.open(OUT / "images" / f"{image}.png") as full:
                        temp = crop.with_name(f".{crop.stem}.part.png")
                        full.crop(tuple(v * 2 for v in box)).save(temp)
                        temp.replace(crop)
                parts.append(f'<details><summary>{label}</summary><a href="images/{crop.name}" target="_blank" rel="noopener">'
                             f'<img loading="lazy" src="images/{crop.name}" alt="{label}"></a></details>')
            cards.append("".join(parts) + previous.previous.note_form(image) + "</article>")
        sections.append(f'<section id="{scene}" data-set="{set_id}"><h2>{titles[scene]}</h2>'
                        f'<div class="cards">{"".join(cards)}</div><p>'
                        '<button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                        '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    images = ["HighDensityTown-r32-1", "Terrace-r33-1"]
    catalog.append({"id": "r33-Terrace", "scene_id": "BareTown", "images": images})
    cards = []
    for image, title in zip(images, ("Earlier r32 terrace", "T-junction and clear continuous pavements")):
        crop = OUT / "images" / f"{image}-r33-clearance.png"
        if not crop.exists():
            with gallery.Image.open(OUT / "images" / f"{image}.png") as full:
                temp = crop.with_name(f".{crop.stem}.part.png")
                full.crop((120, 310, 1480, 840)).save(temp)
                temp.replace(crop)
        cards.append(f'<article data-image="{image}"><h3>{title}</h3>'
                     f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
                     f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{title}"></a>'
                     f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>'
                     f'<details><summary>Tree, pavement and junction clearance</summary>'
                     f'<a href="images/{crop.name}" target="_blank" rel="noopener">'
                     f'<img loading="lazy" src="images/{crop.name}" alt="Actual terrace clearance detail"></a></details>'
                     f'{previous.previous.note_form(image)}</article>')
    sections.append('<section id="Terrace" data-set="r33-Terrace"><h2>Terrace — T-junction and clear pavements</h2>'
                    f'<div class="cards">{"".join(cards)}</div><p>'
                    '<button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                    '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    gallery.write_review(OUT / "proposals-r33.json", catalog)
    previous.previous.atomic_text(OUT / "town-gateways.html",
                                  PAGE.replace("<!-- SECTIONS -->", "".join(sections)).replace("/* SETS */", json.dumps(catalog)))
    index = OUT / "index.html"
    links = re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>', index.read_text())
    links.append('<p><a href="town-gateways.html"><strong>New: two taller courtyard gateways</strong></a></p>')
    build_gallery(render_images=False)
    content = index.read_text()
    previous.previous.atomic_text(index, content.replace("</header>", "".join(link for link in dict.fromkeys(links)
                                                                              if link not in content) + "</header>", 1))


def build(render_only=False):
    import fcntl
    import json
    import traceback
    checkpoint = OUT / "proposals-r33-progress.json"
    image = OUT / "images/Terrace-r33-1.png"
    if not checkpoint.exists() and image.exists():
        raise ValueError("Terrace image exists without its recovery checkpoint")
    gallery.build(render_only=True, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name="town-gateways.html", template=PAGE)
    with (previous.ROOT / "target/forage-gallery/proposals-r33.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        checkpoint = OUT / "proposals-r33-progress.json"
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Gateway source changed before publication")
        try:
            state.update(status="rendering", error=None)
            gallery.write_review(checkpoint, state)
            if image.exists():
                with gallery.Image.open(image) as full:
                    full.load()
                    if full.size != (1600, 900):
                        raise ValueError("Terrace image dimensions changed")
                if "Terrace-r33-1" in state["completed"] and state["completed"]["Terrace-r33-1"] != gallery.digest(image):
                    raise ValueError("Completed terrace image changed")
                print("Reusing Terrace-r33-1", flush=True)
            else:
                if "Terrace-r33-1" in state["completed"]:
                    raise ValueError("Completed terrace image missing")
                print("Rendering Terrace-r33-1", flush=True)
                gallery.render_image("Terrace", 1, image, renderer=render)
            state["completed"]["Terrace-r33-1"] = gallery.digest(image)
            state["status"] = "rendered"
            gallery.write_review(checkpoint, state)
            if render_only:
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
    build(parser.parse_args().render_only)
