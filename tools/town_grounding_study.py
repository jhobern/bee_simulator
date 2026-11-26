#!/usr/bin/env python3
"""Revision 34: grounded courtyard planting and connected residential streets."""

import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import re
from unittest.mock import patch

import town_gateway_study as previous

gallery, Drawing, OUT = previous.gallery, previous.Drawing, previous.OUT
REVISION = 34
SCENES = {scene: ("Full-wall-height opening — open gate", "Tall arched entrance — open gate")
          for scene in previous.SCENES}
EXTRA_PATHS = (Path(__file__), *previous.EXTRA_PATHS,
               *(OUT / "images" / f"{scene}-r33-{variant}.png"
                 for scene in SCENES for variant in (1, 2)),
               OUT / "images/Terrace-r33-1.png")
ORIGINAL_LAYOUT = previous.courtyard_layout
TREE_SETBACK = 7.1
GARDEN_INNER, GARDEN_OUTER = 5.98, 14.6
CROSS_NEAR, CROSS_FAR, FAR_WALK = 26.5, 29.5, 31.5
NEAR_WALK = CROSS_NEAR - 1.35
project, polygon = previous.project, previous.polygon
street_project, street_quad = previous.street_project, previous.street_quad
STREET_COLORS = ("#c7af90", "#acb7a2", "#d4c39e", "#bba690", "#d1c09e",
                 "#c1987c", "#d2c6a4", "#acb7a2", "#c7af90")


def courtyard_layout(scene):
    beds, patches = ORIGINAL_LAYOUT(scene)
    # Retain the left boundary bed, but omit the tiny orphan strips beyond the trees.
    return [b for b in beds if b[0] < 9], patches


def projected_bed(d, bounds, seed, flowers=True, soil="#625d40", projection=project, height=.09):
    left, right, near, far = bounds
    corners = [(left, far), (right, far), (right, near), (left, near)]
    top = [projection(x, depth, height) for x, depth in corners]
    base = [projection(x, depth) for x, depth in corners]
    # Draw the soil after the walls: hidden far/right faces must not cover its roots.
    for i in range(4):
        j = (i + 1) % 4
        polygon(d, [base[i], base[j], top[j], top[i]], "#ad9270")
    polygon(d, top, soil)
    for i in range(4):
        d.line(*top[i], *top[(i + 1) % 4], "#d7bd96", 2)
    if seed is not None:
        for x, depth, kind, plant_seed in sorted(previous.bed_roots(bounds, seed), key=lambda p: -p[1]):
            xx, yy = projection(x, depth, height)
            scale = 1.9 / depth if projection is project else 5.2 / depth
            previous.previous.previous.garden_plant(d, xx, yy, scale, plant_seed, kind, flowers)
    polygon(d, [base[2], base[3], top[3], top[2]], "#ad9270")
    d.line(*top[2], *top[3], "#d7bd96", 2)


def trellis(d):
    # Post shoes are construction details, not long, empty planting beds.
    for x in previous.TRELLIS_POSTS:
        root = project(x, previous.TRELLIS_DEPTH)
        d.ellipse(*root, 3.1, 1.05, "#827d69")
        d.line(*root, *project(x, previous.TRELLIS_DEPTH, 2.47), "#877457", 3.8)
        d.line(*root, *project(x, previous.TRELLIS_DEPTH, .11), "#696f60", 4.8)
    for level in (54, 88, 122):
        height = .09 + level * previous.TRELLIS_DEPTH / previous.FOCAL_LENGTH
        d.line(*project(previous.TRELLIS_POSTS[0], previous.TRELLIS_DEPTH, height),
               *project(previous.TRELLIS_POSTS[1], previous.TRELLIS_DEPTH, height), "#6d7965", .8)
    for x, seed in zip(previous.TRELLIS_TREES, (388, 634)):
        d.group(*project(x, previous.TRELLIS_DEPTH, .09))
        previous.previous.previous.espalier(d, 0, 0, seed)
        d.end()


def street_ground(d):
    d.rect(0, 0, 800, 450, "url(#sky)")
    d.path("M0,177 Q120,133 255,172 T520,149 T800,159 V450 H0Z", "#92a89a")
    d.rect(0, 220, 800, 230, "#c2b89d")
    street_quad(d, -60, 60, CROSS_NEAR, CROSS_FAR, "#89948a")
    street_quad(d, -previous.ROAD_HALF_WIDTH, previous.ROAD_HALF_WIDTH, 7.5, CROSS_FAR, "#89948a")
    street_quad(d, -60, 60, CROSS_FAR, FAR_WALK, "#ded2b5")
    for side in (-1, 1):
        edges = sorted((side * previous.ROAD_HALF_WIDTH, side * previous.WALK_OUTER))
        street_quad(d, *edges, 7.5, CROSS_NEAR, "#ded2b5")
        edges = sorted((side * previous.ROAD_HALF_WIDTH, side * 60))
        street_quad(d, *edges, NEAR_WALK, CROSS_NEAR, "#ded2b5")
        street_quad(d, *edges, 7.5, 8.2, "#ded2b5")
        edges = sorted((side * GARDEN_INNER, side * GARDEN_OUTER))
        street_quad(d, *edges, 8.2, NEAR_WALK, "#81925d")
        # One connected curb follows the approach and turns along the cross street.
        d.path("M" + " L".join(f"{x:.4f},{y:.4f}" for x, y in (
            street_project(side * previous.ROAD_HALF_WIDTH, 7.5),
            street_project(side * previous.ROAD_HALF_WIDTH, CROSS_NEAR),
            street_project(side * 60, CROSS_NEAR))), stroke="#eee0c2", width=1)
    d.line(*street_project(-60, CROSS_FAR), *street_project(60, CROSS_FAR), "#eee0c2", 1)


def street_buildings(d):
    for i, color in enumerate(STREET_COLORS):
        left = (i - 4) * 11 - 5.5
        previous.street_building(d, left, left + 11, FAR_WALK, 7 + (i % 3) * .15, color)
    for depth, outer, colors in (
            (19.5, 17.4, ("#c7af90", "#acb7a2")),
            (14.5, 17.4, ("#d4c39e", "#bba690")),
            (11.8, 17.6, ("#c1987c", "#d2c6a4"))):
        for side, color in zip((-1, 1), colors):
            previous.street_building(d, *sorted((side * 12.9, side * outer)), depth, 7, color)


def terrace_tree(d, side, depth, seed):
    x = side * TREE_SETBACK
    projected_bed(d, (x - 1, x + 1, depth - .35, depth + .35), None,
                  soil="#6f824c", projection=street_project, height=.2)
    xx, yy = street_project(x, depth, .2)
    gallery.trees.blue_gum(d, xx, yy, .5 * 10.8 / depth, 1, seed,
                           species="CherryBlossom", flowers=True)


def terrace_flowers(d, side):
    projected_bed(d, (*sorted((side * 6.4, side * 9.5)), 9., 9.7),
                  789 if side < 0 else 791, projection=street_project, height=.2)


def terrace_scene():
    d = Drawing(903)
    street_ground(d)
    street_buildings(d)
    for index, depth in enumerate(previous.TREE_DEPTHS):
        for side, seed in zip((-1, 1), ((634, 824), (614, 947))[index]):
            terrace_tree(d, side, depth, seed)
    for side in (-1, 1):
        terrace_flowers(d, side)
    return d.finish()


def render(scene, variant):
    if scene == "Terrace" and variant == 1:
        return terrace_scene()
    original_beds, _ = ORIGINAL_LAYOUT(scene)

    def retained_bed(d, bounds, seed, **kwargs):
        if seed is not None:
            seed = 470 + original_beds.index(bounds)
        projected_bed(d, bounds, seed, **kwargs)

    with ExitStack() as stack:
        for name, value in (("courtyard_layout", courtyard_layout),
                            ("projected_bed", retained_bed), ("trellis", trellis)):
            stack.enter_context(patch.object(previous, name, value))
        return previous.render(scene, variant).replace('data-gateway-layer="inward-leaf"',
                                                       'data-gateway-layer="open-leaf"')


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Grounded gardens and a connected city street")
PAGE = PAGE.replace(
    "First new batch: seven scenes, each with the original and two 1600 x 900 proposals.\n"
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.\n"
    "Background vegetation is illustrative, not sampled from neighbouring map tiles yet.",
    "Each gateway style has its own before/after pair below. <strong>Correction: the earlier "
    "“inward” gate description was inaccurate; the gates open away from this courtyard. "
    "Their appearance and swing are unchanged.</strong> The full-height and arched alternatives remain available.<br>"
    "Trellis posts now use small structural shoes, not narrow garden strips. The tiny orphan flower strips "
    "are removed; surviving beds retain their plants, with soil correctly covering the hidden box faces "
    "so plant bases meet visible earth. The espalier branches, trees and separate tree patches are retained.<br>"
    "The terrace has connected pavement around both T-junction corners, a complete opposite street frontage "
    "and wider residential planting space. Full-size tree forms and flowerboxes have room on both sides, "
    "rather than being shifted from one concrete surface onto another. Apartment, square and front-garden "
    "images are unchanged.<br>"
    '<a href="town-gateways.html">Historical gateway round</a> · '
    '<a href="town-corrections.html">Earlier town corrections</a>. No feedback is treated as a vote.')
PAGE = PAGE.replace("repeat(3,minmax(0,1fr))", "repeat(2,minmax(0,1fr))")


def publish():
    from forage_gallery import build as build_gallery
    catalog, sections = [], []
    titles = {row[0]: row[1] for row in gallery.SCENES}
    groups = [(scene, titles[scene], [
        (f"{scene}-r{revision}-{variant}", f"{'Earlier r33' if revision == 33 else 'Corrected r34'}: {label}")
        for variant, label in enumerate(labels, 1) for revision in (33, 34)])
              for scene, labels in SCENES.items()]
    groups.append(("Terrace", "Terrace — connected pavements and full city frontage", [
        ("Terrace-r33-1", "Earlier r33 terrace"),
        ("Terrace-r34-1", "Corrected r34 — wrapped junction and room for planting")]))
    for scene, title, versions in groups:
        set_id = f"r34-{scene}"
        catalog.append({"id": set_id, "scene_id": scene if scene != "Terrace" else "BareTown",
                        "images": [image for image, _ in versions]})
        cards = []
        for image, label in versions:
            crop = OUT / "images" / f"{image}-r34-grounding.png"
            if not crop.exists():
                with gallery.Image.open(OUT / "images" / f"{image}.png") as full:
                    box = (0, 130, 800, 430) if scene == "Terrace" else (0, 265, 800, 450)
                    temp = crop.with_name(f".{crop.stem}.part.png")
                    full.crop(tuple(v * 2 for v in box)).save(temp)
                    temp.replace(crop)
            detail = "Junction, tree crowns and both sides of planting" if scene == "Terrace" else "Soil surfaces, plant bases and trellis supports"
            cards.append(f'<article data-image="{image}"><h3>{label}</h3>'
                         f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
                         f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{label}"></a>'
                         f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>'
                         f'<details><summary>{detail}</summary><a href="images/{crop.name}" target="_blank" rel="noopener">'
                         f'<img loading="lazy" src="images/{crop.name}" alt="{detail}"></a></details>'
                         f'{previous.previous.previous.note_form(image)}</article>')
        sections.append(f'<section id="{scene}" data-set="{set_id}"><h2>{title}</h2>'
                        f'<div class="cards">{"".join(cards)}</div><p>'
                        '<button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                        '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    gallery.write_review(OUT / "proposals-r34.json", catalog)
    previous.previous.previous.atomic_text(OUT / "town-grounding.html",
        PAGE.replace("<!-- SECTIONS -->", "".join(sections)).replace("/* SETS */", json.dumps(catalog)))
    index = OUT / "index.html"
    links = re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>', index.read_text())
    links.append('<p><a href="town-grounding.html"><strong>New: grounded gardens and connected city street</strong></a></p>')
    build_gallery(render_images=False)
    content = index.read_text()
    previous.previous.previous.atomic_text(index, content.replace("</header>",
        "".join(link for link in dict.fromkeys(links) if link not in content) + "</header>", 1))


def build(render_only=False):
    import fcntl
    import traceback
    checkpoint = OUT / "proposals-r34-progress.json"
    image = OUT / "images/Terrace-r34-1.png"
    if not checkpoint.exists() and image.exists():
        raise ValueError("Terrace image exists without its recovery checkpoint")
    gallery.build(render_only=True, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name="town-grounding.html", template=PAGE)
    with (gallery.ROOT / "target/forage-gallery/proposals-r34.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Grounding source changed before publication")
        try:
            state.update(status="rendering", error=None)
            gallery.write_review(checkpoint, state)
            if image.exists():
                with gallery.Image.open(image) as full:
                    full.load()
                    if full.size != (1600, 900):
                        raise ValueError("Terrace image dimensions changed")
                if "Terrace-r34-1" in state["completed"] and state["completed"]["Terrace-r34-1"] != gallery.digest(image):
                    raise ValueError("Completed terrace image changed")
                print("Reusing Terrace-r34-1", flush=True)
            else:
                if "Terrace-r34-1" in state["completed"]:
                    raise ValueError("Completed terrace image missing")
                print("Rendering Terrace-r34-1", flush=True)
                gallery.render_image("Terrace", 1, image, renderer=render)
            state["completed"]["Terrace-r34-1"] = gallery.digest(image)
            state["status"] = "rendered"
            gallery.write_review(checkpoint, state)
            if not render_only:
                state["status"] = "publishing"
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
