#!/usr/bin/env python3
"""Revision 36: boundary paving, rounded pots and closer continuous town frontage."""

import argparse
from contextlib import ExitStack
import fcntl
import json
from pathlib import Path
import re
import traceback
from unittest.mock import patch

import town_grounding_study as previous

gateway = previous.previous
plants = gateway.previous.previous
gallery, Drawing, OUT = previous.gallery, previous.Drawing, previous.OUT
project, polygon = gateway.project, gateway.polygon
street_project, street_quad = gateway.street_project, gateway.street_quad
REVISION = 36
SCENES = previous.SCENES
EXTRA_PATHS = (Path(__file__), *previous.EXTRA_PATHS,
               *(OUT / "images" / f"{scene}-r34-{variant}.png"
                 for scene in SCENES for variant in (1, 2)),
               OUT / "images/Terrace-r34-1.png")
EDGE_WIDTH = .14
PAVER_WIDTH = .70
SIDE_ROWS = ((19.5, 12.9, ("#c7af90", "#acb7a2")),
             (14.5, 12.9, ("#d4c39e", "#bba690")),
             (11.8, 10.5, ("#c1987c", "#d2c6a4")))
ORIGINAL_GATEWAY = gateway.gateway


def paving_joints():
    """Lay full modules outward from each path edging, never trim a skinny remnant."""
    for side, origin in ((-1, gateway.LEFT - EDGE_WIDTH), (1, gateway.RIGHT + EDGE_WIDTH)):
        for i in range(1, 25):
            yield origin + side * i * PAVER_WIDTH


def ground(d):
    near = gateway.FOCAL_LENGTH * gateway.CAMERA_HEIGHT / (450 - gateway.VP[1])
    far = gateway.WALL_DEPTH
    d.rect(0, 296, 800, 154, "#c6b38e")
    for depth in gateway.tile_rows():
        if project(0, depth)[1] < 450:
            for left, right in ((-20, gateway.LEFT - EDGE_WIDTH), (gateway.RIGHT + EDGE_WIDTH, 30)):
                d.line(*project(left, depth), *project(right, depth), "#ac9d80", .8)
    for x in paving_joints():
        d.line(*project(x, far), *project(x, near), "#ac9d80", .8)
    polygon(d, [*gateway.path_edges(far), *reversed(gateway.path_edges(near))], "#d9c7a6")
    for left, right in ((gateway.LEFT - EDGE_WIDTH, gateway.LEFT),
                        (gateway.RIGHT, gateway.RIGHT + EDGE_WIDTH)):
        polygon(d, [project(left, far), project(right, far),
                    project(right, near), project(left, near)], "#b8a17d")
        for depth in gateway.tile_rows():
            d.line(*project(left, depth), *project(right, depth), "#dac5a1", .6)
    for depth in gateway.tile_rows():
        if project(0, depth)[1] < 450:
            d.line(*project(gateway.LEFT, depth), *project(gateway.RIGHT, depth), "#c2b18f", .65)


def entrance(d, style):
    start = len(d.parts)
    ORIGINAL_GATEWAY(d, style)
    parts = d.parts[start:]
    del d.parts[start:]
    beyond = next(i for i, p in enumerate(parts) if 'data-gateway-layer="beyond-wall"' in p)
    leaf = next(i for i, p in enumerate(parts) if 'data-gateway-layer="inward-leaf"' in p)
    for part in parts[:beyond + 1]:
        d.add(part)
    d.rect(80, 125, 95, 180, "#8daec8")
    d.path("M80,199 Q105,173 134,190 T175,181 V296 H80Z", "#91a59a")
    d.path("M80,212 Q110,195 142,205 T175,198 V296 H80Z", "#92a977")
    # A separate, crosswise unpaved verge outside the property, not an endless private path.
    polygon(d, [project(-5, 3.2), project(8, 3.2),
                project(8, 4.05), project(-5, 4.05)], "#a6a78d")
    for x, depth in ((gateway.RIGHT + .2, 4.2), (gateway.RIGHT + .35, 5.4),
                     (gateway.LEFT + .1, 5.1)):
        xx, yy = project(x, depth)
        d.path(f"M{xx},{yy} l-2,-4 M{xx},{yy} l2,-3", stroke="#738a5b", width=.6)
    for part in parts[leaf:]:
        d.add(part.replace('data-gateway-layer="inward-leaf"', 'data-gateway-layer="open-leaf"'))


def courtyard_layout(scene):
    beds, patches = previous.courtyard_layout(scene)
    if scene == "TownAppleBlossom":
        patches = [(x - .42, x + .42, 2.72, 2.965) for x in gateway.TRELLIS_TREES]
    return beds, patches


def pot(d, x, y, size, seed, flowers):
    base = y + size * 1.3
    d.ellipse(x, base, size * .62, size * .13, "#958266")
    d.path(f"M{x-size},{y} C{x-size*.96},{y+size*.6} {x-size*.8},{base-size*.12} "
           f"{x-size*.52},{base-size*.05} Q{x},{base+size*.10} {x+size*.52},{base-size*.05} "
           f"C{x+size*.8},{base-size*.12} {x+size*.96},{y+size*.6} {x+size},{y}Z", "#ac7254")
    d.path(f"M{x+size*.6},{y+size*.1} Q{x+size*.7},{y+size*.7} {x+size*.42},{base-size*.1} "
           f"Q{x+size*.12},{base+size*.01} {x-size*.32},{base-size*.03} "
           f"Q{x+size*.5},{base+size*.23} {x+size*.68},{base-size*.19} "
           f"Q{x+size*.92},{y+size*.65} {x+size*.93},{y+size*.06}Z", "#936247")
    d.path(f"M{x-size*.77},{y+size*.22} Q{x-size*.76},{y+size*.73} "
           f"{x-size*.5},{base-size*.21}", stroke="#cb9470", width=2)
    d.ellipse(x, y, size, size * .23, "#705b41")
    plants.garden_plant(d, x, y, size / 13, seed, kind=3 if not flowers else seed % 3, flowers=flowers)
    d.path(f"M{x-size},{y} Q{x},{y+size*.4} {x+size},{y}", stroke="#d0946f", width=2)


def building(d, left, right, depth, height, color, *, shell=True, facade=True, party=False):
    def face(x0, x1, z0, z1, fill):
        polygon(d, [street_project(x0, depth, z0), street_project(x1, depth, z0),
                    street_project(x1, depth, z1), street_project(x0, depth, z1)], fill)

    if shell:
        inside = right if right < 0 else left
        if not party:
            polygon(d, [street_project(inside, depth), street_project(inside, depth + .9),
                        street_project(inside, depth + .9, height),
                        street_project(inside, depth, height)], "#8b8878")
        polygon(d, [street_project(left, depth, height), street_project(right, depth, height),
                    street_project(right, depth + .9, height),
                    street_project(left, depth + .9, height)], "#626f6b")
    if not facade:
        return
    face(left, right, 0, height, color)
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


def far_buildings():
    return [((i - 4) * 11 - 5.5, (i - 4) * 11 + 5.5, previous.FAR_WALK,
             7 + (i % 3) * .15, color) for i, color in enumerate(previous.STREET_COLORS)]


def street_buildings(d):
    row = far_buildings()
    # Shared partywalls are buried by neighbours; paint all roofs behind the continuous streetwall.
    for args in row:
        building(d, *args, facade=False, party=True)
    for args in row:
        building(d, *args, shell=False, party=True)
    for depth, inner, colors in SIDE_ROWS:
        for side, color in zip((-1, 1), colors):
            building(d, *sorted((side * inner, side * (inner + 4.5))), depth, 7, color)


def terrace_scene():
    d = Drawing(903)
    previous.street_ground(d)
    street_buildings(d)
    for index, depth in enumerate(gateway.TREE_DEPTHS):
        for side, seed in zip((-1, 1), ((634, 824), (614, 947))[index]):
            previous.terrace_tree(d, side, depth, seed)
    for side in (-1, 1):
        previous.terrace_flowers(d, side)
    return d.finish()


def render(scene, variant):
    if scene == "Terrace" and variant == 1:
        return terrace_scene()
    original_beds, _ = gateway.courtyard_layout(scene)

    def retained_bed(d, bounds, seed, **kwargs):
        if seed is not None:
            seed = 470 + original_beds.index(bounds)
        previous.projected_bed(d, bounds, seed, **kwargs)

    with ExitStack() as stack:
        for module, name, value in ((gateway, "ground", ground), (gateway, "gateway", entrance),
                                    (gateway, "courtyard_layout", courtyard_layout),
                                    (gateway, "projected_bed", retained_bed),
                                    (gateway, "trellis", previous.trellis), (plants, "pot", pot)):
            stack.enter_context(patch.object(module, name, value))
        return gateway.render(scene, variant)


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Courtyard details and closer city frontage")
PAGE = PAGE.replace(
    "First new batch: seven scenes, each with the original and two 1600 x 900 proposals.\n"
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.\n"
    "Background vegetation is illustrative, not sampled from neighbouring map tiles yet.",
    "Revision 36 refines only the courtyard and terrace. Paving uses full modules beside a deliberate edging "
    "course. Rounded terracotta pots keep their plants and locations; the liked espalier trees keep their "
    "branches, supports and post shoes above shorter root beds with complete borders. The private path stops "
    "at the gate, with a restrained, distinct unpaved verge outside. Both outward-opening gateway alternatives "
    "and their geometry are retained.<br>Closer foreground side buildings frame the unchanged city planters; "
    "deeper houses keep their tree clearances. Full "
    "crowns clear of pavement and concrete. Shared partywalls no longer show through the continuous far row; "
    "wrapped T-junction pavements, doors, windows and the architecture palette remain. Square, apartment and "
    "front-garden artwork is unchanged.<br>"
    '<a href="town-grounding.html">Previous r34 grounding review</a> · '
    '<a href="town-gateways.html">Historical gateways</a> · '
    '<a href="crop-blooms.html">New lavender and canola flowers</a>. No feedback is treated as a vote.')
PAGE = PAGE.replace("repeat(3,minmax(0,1fr))", "repeat(2,minmax(0,1fr))")


def publish():
    from forage_gallery import build as build_gallery
    catalog, sections = [], []
    titles = {row[0]: row[1] for row in gallery.SCENES}
    groups = [(scene, titles[scene], [
        (f"{scene}-r{revision}-{variant}", f"{'Earlier r34' if revision == 34 else 'Refined r36'}: {label}")
        for variant, label in enumerate(labels, 1) for revision in (34, 36)])
              for scene, labels in SCENES.items()]
    groups.append(("Terrace", "Terrace — closer frontage and connected city row", [
        ("Terrace-r34-1", "Earlier r34 terrace"), ("Terrace-r36-1", "Refined r36 frontage")]))
    for scene, title, versions in groups:
        set_id = f"r36-{scene}"
        catalog.append({"id": set_id, "scene_id": scene if scene != "Terrace" else "BareTown",
                        "images": [image for image, _ in versions]})
        cards = []
        for image, label in versions:
            detail = OUT / "images" / f"{image}-r36-detail.png"
            if not detail.exists():
                with gallery.Image.open(OUT / "images" / f"{image}.png") as full:
                    box = (0, 125, 800, 430) if scene == "Terrace" else (75, 180, 800, 450)
                    temp = detail.with_name(f".{detail.stem}.part.png")
                    full.crop(tuple(v * 2 for v in box)).save(temp)
                    temp.replace(detail)
            cards.append(f'<article data-image="{image}"><h3>{label}</h3>'
                         f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
                         f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{label}"></a>'
                         f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>'
                         f'<details><summary>Ground contacts, paving and frontage detail</summary>'
                         f'<a href="images/{detail.name}" target="_blank" rel="noopener">'
                         f'<img loading="lazy" src="images/{detail.name}" alt="{label} detail"></a></details>'
                         f'{plants.note_form(image)}</article>')
        sections.append(f'<section id="{scene}" data-set="{set_id}"><h2>{title}</h2>'
                        f'<div class="cards">{"".join(cards)}</div><p>'
                        '<button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                        '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    gallery.write_review(OUT / "proposals-r36.json", catalog)
    gallery.atomic_text(OUT / "town-details.html",
        PAGE.replace("<!-- SECTIONS -->", "".join(sections)).replace("/* SETS */", json.dumps(catalog)))
    index = OUT / "index.html"
    links = re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>', index.read_text())
    links.append('<p><a href="town-details.html"><strong>New: courtyard details and closer city frontage</strong></a></p>')
    build_gallery(render_images=False)
    content = index.read_text()
    gallery.atomic_text(index, content.replace("</header>",
        "".join(link for link in dict.fromkeys(links) if link not in content) + "</header>", 1))


def build(render_only=False):
    checkpoint = OUT / "proposals-r36-progress.json"
    image = OUT / "images/Terrace-r36-1.png"
    if not checkpoint.exists() and image.exists():
        raise ValueError("Terrace image exists without its recovery checkpoint")
    gallery.build(render_only=True, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name="town-details.html", template=PAGE)
    with (gallery.ROOT / "target/forage-gallery/proposals-r36.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Detail renderer sources changed before publication")
        try:
            state.update(status="rendering", error=None)
            gallery.write_review(checkpoint, state)
            if image.exists():
                with gallery.Image.open(image) as full:
                    full.load()
                    if full.size != (1600, 900):
                        raise ValueError("Terrace image dimensions changed")
                if "Terrace-r36-1" not in state["completed"] or state["completed"]["Terrace-r36-1"] != gallery.digest(image):
                    raise ValueError("Unverified terrace image")
                print("Reusing Terrace-r36-1", flush=True)
            else:
                if "Terrace-r36-1" in state["completed"]:
                    raise ValueError("Completed terrace image missing")
                print("Rendering Terrace-r36-1", flush=True)
                gallery.render_image("Terrace", 1, image, renderer=render)
            state["completed"]["Terrace-r36-1"] = gallery.digest(image)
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
