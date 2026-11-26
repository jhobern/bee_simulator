#!/usr/bin/env python3
"""Revision 38 water proposals only; never changes runtime or historical images.

Recover with: PYTHONDONTWRITEBYTECODE=1 target/forage-tools/bin/python
tools/water_study.py --render-only. Omit the flag only for coordinated publication.
"""

import argparse
import fcntl
import html
import json
import math
from pathlib import Path
import re
import traceback

import forage_proposals as gallery
from forage_gallery import Drawing, rock
import blue_gum_study as trees

OUT = gallery.OUT
REVISION = 38
PAGE_NAME = "water-r38.html"
SCENES = {
    "WaterNear": ("Green-bank inlet · attached reeds and stone perches",
                  "Low rocky bank · wider water and scattered shallows"),
    "WaterDistant": ("Open reach · small gums on the far bank",
                     "Oblique far shore · broader curved ripples"),
    "WaterOpen": ("Offshore · quiet fine ripples", "Offshore · open rolling ripples"),
}
# source_digest also includes forage_proposals, blue_gum_study, forage_gallery,
# and its inherited BareGrass input. Include the original images used by this page.
EXTRA_PATHS = (Path(__file__), gallery.ROOT / "tools/serve_forage_gallery.py",
               *(OUT / "images" / f"{scene}-0.png" for scene in SCENES))


def far_y(x, variant):
    return 258 if variant == 1 else 245 + 17 * x / 800


def left_edge(y):
    return 40 + 220 * math.sin((y - 271) / 179 * math.pi * .68)


def right_edge(y):
    return 800 - 155 * max(0, (y - 308) / 142) ** .7


def low_edge(x):
    return 371 + 38 * x / 800 + 16 * math.sin(math.pi * x / 800)


def bank_paths(variant):
    if variant == 1:
        left = [(left_edge(y), y) for y in range(271, 451)]
        right = [(right_edge(y), y) for y in range(308, 451)]
        return ["M0,271 " + " ".join(f"L{x:.3f},{y}" for x, y in left) + " H0Z",
                "M800,308 " + " ".join(f"L{x:.3f},{y}" for x, y in right) + " H800Z"]
    return ["M0,450 L0,371 " + " ".join(f"L{x},{low_edge(x):.3f}" for x in range(801)) + " V450Z"]


def on_bank(x, y, variant):
    if variant == 1:
        return (y >= 271 and x <= left_edge(y)) or (y >= 308 and x >= right_edge(y))
    return y >= low_edge(x)


def shore_rocks(variant):
    if variant == 1:
        return [(left_edge(347) - 9, 347, 22), (left_edge(409) - 12, 409, 31),
                (right_edge(373) + 8, 373, 17), (right_edge(434) + 9, 434, 26)]
    return [(x, low_edge(x) + inset, size)
            for x, inset, size in ((146, 5, 17), (325, 10, 29), (620, 5, 23), (731, 7, 13))]


def reed_roots(variant):
    return ([(22, 337), (62, 377), (104, 425), (747, 387), (780, 432)]
            if variant == 1 else [(28, 397), (72, 432), (681, 440), (781, 436)])


def background(d, variant):
    d.rect(0, 0, 800, 450, "url(#sky)")
    d.ellipse(620, 68, 32, 32, "#f7efd0", opacity=.72)
    for x, y, w in ((100, 70, 90), (345, 43, 75), (705, 130, 85)):
        d.ellipse(x, y, w, 9, "#f8f4df", opacity=.32)
    d.path("M0,231 Q90,152 180,203 T340,199 Q460,142 590,198 T800,180 L800,310 H0Z", "#96b2a5")
    d.path("M0,245 Q150,189 265,233 T470,218 Q625,184 800,224 L800,340 H0Z", "#819a83")
    # Place and clip actual approved opaque trees to the land above the water,
    # rather than covering the water with an unrelated horizontal ground strip.
    land = f"M0,0 H800 V{far_y(800, variant)} L0,{far_y(0, variant)}Z"
    d.add(f'<defs><clipPath id="far-land"><path d="{land}"/></clipPath></defs>')
    d.add('<g clip-path="url(#far-land)" data-habitat="far-shore">')
    positions = ((35, .115), (72, .145), (111, .12), (682, .095), (718, .115))
    if variant == 2:
        positions = ((80, .105), (111, .13), (615, .115), (659, .15), (704, .125))
    for i, (x, scale) in enumerate(positions):
        trees.blue_gum(d, x, far_y(x, variant) - 2, scale, variant, 821 + i * 13,
                       species="BlueGum" if i % 2 else "BlackGum",
                       flowers=False, refined=True, banksia_spikes=False)
    d.end()


def surface(d, scene, variant):
    y0, y1 = ((254, 254) if scene == "WaterOpen" else (far_y(0, variant), far_y(800, variant)))
    water = f"M0,{y0} L800,{y1} V450 H0Z"
    banks = bank_paths(variant) if scene == "WaterNear" else []
    # The even-odd clip prevents ripples from being painted on either bank.
    holes = " ".join(banks)
    d.add(f'<defs><clipPath id="surface"><path d="{water} {holes}" clip-rule="evenodd"/></clipPath></defs>')
    d.path(water, "url(#water)")
    d.add('<g clip-path="url(#surface)" data-habitat="water">')
    for _ in range(190):
        x, y = d.rng.uniform(-10, 810), d.rng.uniform(265, 455)
        w = (y - 245) * d.rng.uniform(.05, .27)
        bend = -2 if variant == 1 else -4
        d.path(f"M{x},{y} q{w/2},{bend} {w},-1",
               stroke=d.rng.choice(("#c0d9cc", "#88b7b4", "#528a94")),
               width=(y - 230) / 100, opacity=.5)
    d.end()


def near_bank(d, variant):
    paths = bank_paths(variant)
    for path, color in zip(paths, ("#66865b", "#7a8258") if variant == 1 else ("#98956d",)):
        d.path(path, color)
    d.add('<defs><clipPath id="near-land">' +
          "".join(f'<path d="{p}"/>' for p in paths) + "</clipPath></defs>")
    d.add('<g clip-path="url(#near-land)">')
    for _ in range(160):
        x, y = d.rng.uniform(0, 800), d.rng.uniform(280, 450)
        if on_bank(x, y, variant):
            d.tuft(x, y, .16 + (y - 270) / 430)
    d.end()
    for x, y, size in shore_rocks(variant):
        # Contact is a short irregular seam under each angular rock, not an oval.
        d.path(f"M{x-size},{y} l{size*.24},2 {size*1.5},-1 -{size*.15},-3Z", "#596d5d")
        rock(d, x, y, size)
    for x, y in reed_roots(variant):
        for _ in range(9):
            height = d.rng.uniform(23, 66) * (y / 420)
            lean = d.rng.uniform(-21, 21)
            d.path(f"M{x},{y} Q{x+lean*.2},{y-height*.58} {x+lean},{y-height}",
                   stroke=d.rng.choice(("#547044", "#7b8c56", "#a0ad68")), width=1.2)
    if variant == 1:
        for x, y, r in ((left_edge(381) + 24, 381, 8), (left_edge(394) + 42, 394, 6)):
            d.path(f"M{x},{y} l{r},-2 C{x+r},{y-7} {x-r},{y-7} {x-r},{y-1} "
                   f"C{x-r},{y+3} {x+r},{y+3} {x+r},{y-1}Z", "#5f854e", "#416e57", .7)


def render(scene, variant):
    if scene not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported water proposal: {scene}/{variant}")
    d = Drawing(2300 + sum(map(ord, scene)) + variant * 100)
    if scene == "WaterOpen":
        d.rect(0, 0, 800, 450, "url(#sky)")
    else:
        background(d, variant)
    surface(d, scene, variant)
    if scene == "WaterNear":
        near_bank(d, variant)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Water — banks, far shore and open horizon")
PAGE = PAGE.replace(
    "First new batch: seven scenes, each with the original and two 1600 x 900 proposals.\n"
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.\n"
    "Background vegetation is illustrative, not sampled from neighbouring map tiles yet.",
    "Three original water types, each with its original and two revision-38 proposals. "
    "The liked water colours and ripple alternatives remain; rocks and reeds meet the near bank, "
    "small opaque gums stand on the far shore, and offshore horizons stay completely land-free. "
    "No game integration until you approve. Backgrounds are illustrative, not sampled from map neighbours.<br>"
    '<a href="town-sky.html">Gateway sky</a> · <a href="town-details.html">Town details</a> · '
    '<a href="crop-blooms.html">Latest crop blooms</a>.')


def immutable_text(path, text):
    if path.exists():
        if path.read_text() != text:
            raise ValueError(f"Published revision-38 metadata changed: {path}")
        return
    gallery.atomic_text(path, text)


def publish():
    from forage_gallery import build as build_gallery
    catalog, sections = [], []
    titles = {row[0]: row[1] for row in gallery.SCENES}
    for scene, labels in SCENES.items():
        images = [f"{scene}-0", *(f"{scene}-r38-{v}" for v in (1, 2))]
        set_id, cards = f"r38-{scene}", []
        catalog.append({"id": set_id, "scene_id": scene, "images": images})
        for image, label in zip(images, ("Original game scene", *labels)):
            crop = OUT / "images" / f"{image}-r38-detail.png"
            box = ((120, 540, 740, 900) if scene == "WaterNear" else
                   (0, 390, 800, 590) if scene == "WaterDistant" else (500, 470, 1120, 830))
            if not crop.exists():
                with gallery.Image.open(OUT / "images" / f"{image}.png") as full:
                    factor = full.width / 1600
                    temporary = crop.with_name(f".{crop.stem}.part.png")
                    full.crop(tuple(round(v * factor) for v in box)).save(temporary)
                    temporary.replace(crop)
            title = html.escape(label)
            cards.append(
                f'<article data-image="{image}"><h3>{title}</h3>'
                f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
                f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{title}"></a>'
                f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>'
                '<details><summary>Native shoreline / water detail</summary>'
                f'<a href="images/{crop.name}" target="_blank" rel="noopener">'
                f'<img loading="lazy" src="images/{crop.name}" alt="{title} detail"></a></details>'
                f'{gallery.note_form(image)}</article>')
        sections.append(f'<section id="{scene}" data-set="{set_id}"><h2>{titles[scene]}</h2>'
                        f'<div class="cards">{"".join(cards)}</div><p>'
                        '<button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                        '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    immutable_text(OUT / "proposals-r38.json", json.dumps(catalog, indent=2) + "\n")
    immutable_text(OUT / PAGE_NAME, PAGE.replace("<!-- SECTIONS -->", "".join(sections))
                   .replace("/* SETS */", json.dumps(catalog)))
    index = OUT / "index.html"
    links = re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>', index.read_text())
    links.append('<p><a href="water-r38.html"><strong>New: water banks and offshore proposals</strong></a></p>')
    build_gallery(render_images=False)
    content = index.read_text()
    gallery.atomic_text(index, content.replace("</header>",
                        "".join(link for link in dict.fromkeys(links) if link not in content) + "</header>", 1))


def build(render_only=False):
    gallery.build(render_only=True, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name=PAGE_NAME, template=PAGE)
    if render_only:
        return
    checkpoint = OUT / "proposals-r38-progress.json"
    with (gallery.ROOT / "target/forage-gallery/proposals-r38.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Water renderer sources changed before publication")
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
    parser.add_argument("--render-only", action="store_true")
    build(parser.parse_args().render_only)
