#!/usr/bin/env python3
"""Offline, resumable forage proposals. Run with --batch shrubs; completed PNGs are reused."""

import argparse
import base64
import fcntl
import hashlib
import html
import json
import math
import os
from pathlib import Path
import random
import re
import traceback

import cairosvg
from PIL import Image

import blue_gum_study as trees
from forage_gallery import Drawing, OUT, ROOT, SCENES, atomic_text, note_form, rock
from serve_forage_gallery import write_review

REVISION = 20
SHRUBS = {
    "Blackberry": ("Rooted bramble hedgerow", "Close layered bramble thicket"),
    "BlackberryFruit": ("Fruiting bramble hedgerow", "Close berry-laden thicket"),
    "Ivy": ("Ivy over a vertical stone wall", "Living trunk, fallen log and ground ivy"),
    "IvyFruit": ("Winter berries over stone", "Berry umbels on supported climbing ivy"),
    "TeaTree": ("Fine-leaved tea-tree scrub", "Close asymmetric tea-tree thicket"),
    "Gorse": ("Interlocking spiny hedge", "Gorse on a rocky grassy bank"),
    "Bursaria": ("Layered Christmas-bush stand", "Airy terminal sprays beside rocks"),
}


def image_id(scene_id, variant, revision=REVISION):
    return f"{scene_id}-r{revision}-{variant}"


def curve_path(curve):
    a, b, c = curve
    return f"M{a[0]},{a[1]} Q{b[0]},{b[1]} {c[0]},{c[1]}"


def twig(d, curve, color, width):
    d.path(curve_path(curve), stroke=color, width=width)


def backdrop(d, variant):
    original = base64.b64encode((OUT / "images/BareGrass-0.png").read_bytes()).decode()
    d.add(f'<image href="data:image/png;base64,{original}" width="800" height="450"/>')
    for i, (x, scale) in enumerate(((30, .25), (125, .18), (680, .22), (777, .29))):
        start = len(d.parts)
        trees.blue_gum(d, x, 273 - i % 2 * 5, scale, variant, 14 + i,
                      species="BlueGum", flowers=False, refined=True)
        for j in range(start, len(d.parts)):
            d.parts[j] = re.sub(
                r"#[0-9a-fA-F]{6}",
                lambda m: "#" + "".join(f"{round(int(m[0][k:k+2], 16)*.56 + haze*.44):02x}"
                                       for k, haze in zip((1, 3, 5), (151, 165, 158))),
                d.parts[j],
            )


def rooted_grass(d, x, y, spread, seed):
    rng = random.Random(seed)
    for _ in range(22):
        xx, yy = x + rng.uniform(-spread, spread), y + rng.uniform(-3, 6)
        dx, height = rng.uniform(-6, 6), rng.uniform(4, 12)
        d.path(f"M{xx},{yy} q{dx*.3},{-height} {dx},{-height*.8}",
               stroke=rng.choice(("#526c3c", "#7c974e", "#91a863")), width=.7)


def compound_leaf(d, node, angle, size, color):
    d.group(*node, size)
    d.add(f'<g transform="rotate({angle})">')
    d.line(0, 0, 0, -6, "#647747", .65)
    for y, turn, scale in ((-3, -52, .49), (-3, 52, .49), (-6, 0, .58)):
        d.leaf(0, y, scale, turn, color, "tooth")
    d.end()
    d.end()


def cane_base(d, base, seed):
    rng = random.Random(seed)
    x, y = base
    d.path(f"M{x-3},{y+.7} Q{x-1},{y-1.6} {x+2.7},{y-.2} "
           f"L{x+3.8},{y+1.2} Q{x},{y+2.1} {x-3},{y+.7}Z", "#4c6138", opacity=.65)
    for side in (-1, 1):
        for i in range(3):
            xx = x + side * rng.uniform(.2, 2.4)
            yy = y + rng.uniform(.3, 1.4)
            height = rng.uniform(5, 11)
            reach = side * rng.uniform(1.5, 5)
            d.path(f"M{xx-.6},{yy} Q{xx+reach*.3},{yy-height*.6} {xx+reach},{yy-height} "
                   f"Q{xx+reach*.4+.5},{yy-height*.45} {xx+.6},{yy}Z",
                   ("#5b793e", "#6b8747", "#4f703a")[i])


def bramble(d, x, y, scale, seed, fruit=False, leaf_draw=None, fine_leaves=False,
            grounded=False, heavy_bloom=False):
    leaf_draw = compound_leaf if leaf_draw is None else leaf_draw
    rng = random.Random(seed)
    d.group(x, y, scale)
    shoots = []
    bases = []
    for i in range(24):
        base = (rng.uniform(-88, 88), rng.uniform(-2, 3))
        bases.append(base)
        reach = rng.uniform(-92, 92)
        height = rng.uniform(34, 81) if i % 3 == 0 else rng.uniform(82, 153)
        cane = (base, (base[0] + reach * .5, -height * 1.48),
                (base[0] + reach, -height * rng.uniform(.32, .68)))
        twig(d, cane, "#665344" if i % 3 else "#765846", 1.7)
        for j in range(8):
            node = trees.at(cane, .12 + j * .12)
            side = -1 if (i + j) % 2 else 1
            reach = rng.uniform(18, 43) * side
            tip = (node[0] + reach, node[1] + rng.uniform(-23, 14))
            shoot = (node, (node[0] + reach * .55, node[1] - rng.uniform(8, 25)), tip)
            shoots.append((rng.random(), shoot, rng.randrange(100000)))
    for depth, shoot, leaf_seed in sorted(shoots):
        local = random.Random(leaf_seed)
        twig(d, shoot, "#705d46" if grounded else "#5c6942", 1.05 if grounded else .6)
        color = ("#355b35", "#4b713c", "#618345", "#78934f")[(int(depth * 2) + local.randrange(3)) % 4]
        for k, t in enumerate((.22, .48, .73, .96)):
            node = trees.at(shoot, t)
            angle = (-48 if k % 2 else 48) + local.uniform(-24, 24)
            size = local.uniform(.72, 1.0)
            if fine_leaves:
                # Double the attached clusters at about half the area each.
                jitter = angle - (-48 if k % 2 else 48)
                for offset, direction in ((-.055, -48), (.035, 48)):
                    leaf_draw(d, trees.at(shoot, t + offset), direction + jitter,
                              size * .72, color)
            else:
                leaf_draw(d, node, angle, size, color)
        if leaf_seed % 3 != 0:
            node = trees.at(shoot, .82)
            tip = (node[0] + local.uniform(-6, 6), node[1] - local.uniform(7, 12))
            d.line(*node, *tip, "#738454", .65)
            if fruit:
                for k, (dx, dy) in enumerate(((-2, -2), (3, 1), (0, 6))):
                    d.line(*tip, tip[0] + dx, tip[1] + dy, "#71834e", .5)
                    d.flower(tip[0] + dx, tip[1] + dy, 3.3, "berry",
                             "#282537" if (leaf_seed + k) % 5 else "#99464b")
            else:
                d.flower(*tip, 2.9, color="#f4e7e0")
                d.ellipse(tip[0] + 3, tip[1] + 3, 1, 1.2, "#ceadb4")
                if heavy_bloom:
                    bloom_rng = random.Random(leaf_seed + 7919)
                    offsets = [(-6, -4), (6, -3), (-4, 5)]
                    for dx, dy in offsets[:bloom_rng.choice((2, 3))]:
                        flower = (tip[0] + dx + bloom_rng.uniform(-1.5, 1.5),
                                  tip[1] + dy + bloom_rng.uniform(-1.5, 1.5))
                        d.line(*tip, *flower, "#71804b", .55)
                        d.flower(*flower, bloom_rng.uniform(2.4, 3.1), color="#f4e7e0")
    rooted_grass(d, 0, 1, 95, seed)
    if grounded:
        for i, base in enumerate(bases):
            cane_base(d, base, seed + i * 47)
    d.end()


def shrub_structure(seed, species):
    rng = random.Random(seed)
    framework, shoots = [], []
    for i in range(20):
        base = (rng.uniform(-67, 67), rng.uniform(-2, 2))
        end_x = -102 + (i % 12) * 204 / 11 + rng.uniform(-16, 16)
        height = (rng.uniform(34, 89) if i >= 12 else
                  rng.uniform(99, 155) + 18 * (1 - abs(end_x) / 120))
        cane = (base, (end_x * .43, -height * .66), (end_x, -height))
        framework.append(cane)
        for j in range(7):
            node = trees.at(cane, .16 + j * .135)
            side = -1 if (i + j) % 2 else 1
            reach = rng.uniform(15, 32) * side
            secondary = (node, (node[0] + reach * .45, node[1] - 17),
                         (node[0] + reach, node[1] - rng.uniform(10, 30)))
            framework.append(secondary)
            for k in range(4):
                start = trees.at(secondary, .19 + k * .26)
                dx = rng.uniform(-22, 22)
                length = rng.uniform(12, 24)
                curve = (start, (start[0] + dx * .5, start[1] - length * .6),
                         (start[0] + dx, start[1] - length))
                shoots.append((rng.random(), curve, rng.randrange(100000)))
    return framework, sorted(shoots)


def pea_flower(d, node, seed):
    rng = random.Random(seed)
    d.group(*node, rng.uniform(.75, 1.1))
    d.add(f'<g transform="rotate({rng.uniform(-80, 80)})">')
    d.path("M0,0 C-5,-1 -5,-7 -1,-7 C4,-8 5,-3 0,0Z", "#edc434")
    d.path("M0,0 C-4,2 -5,-2 -2,-3 Q1,-3 0,0Z", "#f2d05c")
    d.path("M0,0 C3,-4 5,-1 3,1 Q1,4 0,0Z", "#d6a21e")
    d.path("M-1,-4 Q0,-2 1,-2", stroke="#bd8a23", width=.4)
    d.end()
    d.end()


def panicle(d, node, seed):
    rng = random.Random(seed)
    tip = (node[0] + rng.uniform(-4, 4), node[1] - rng.uniform(14, 23))
    d.line(*node, *tip, "#85916a", .4)
    for i in range(6):
        t = .2 + i * .14
        at = (node[0] + (tip[0] - node[0]) * t, node[1] + (tip[1] - node[1]) * t)
        for side in (-1, 1):
            end = (at[0] + side * (1 - t) * rng.uniform(7, 14), at[1] - rng.uniform(2, 6))
            d.line(*at, *end, "#8c966e", .35)
            d.flower(*end, rng.uniform(1.1, 1.7), color="#f2eddb")
    d.flower(*tip, 1.4, color="#f7f0dd")


def shrub(d, x, y, scale, seed, species):
    d.group(x, y, scale)
    framework, shoots = shrub_structure(seed, species)
    for i, curve in enumerate(framework):
        twig(d, curve, "#5b6346", 1.2 if i % 8 == 0 else .55)
    for depth, curve, leaf_seed in shoots:
        rng = random.Random(leaf_seed)
        palette = ("#365835", "#496b3b", "#608044", "#78934e")
        color = palette[(int(depth * 2) + rng.randrange(3)) % 4]
        twig(d, curve, color, .45)
        for k in range(8):
            node = trees.at(curve, (k + rng.uniform(.2, .9)) / 8)
            for side in (-1, 1):
                if rng.random() < .12:
                    continue
                angle = side * rng.uniform(32, 100)
                if species == "Gorse":
                    radians = math.radians(angle)
                    length = rng.uniform(5, 10)
                    d.line(*node, node[0] + math.sin(radians) * length,
                           node[1] - math.cos(radians) * length, color, .6)
                elif species == "TeaTree":
                    d.group(*node)
                    d.add(f'<g transform="rotate({angle})">')
                    length = rng.uniform(4, 7)
                    d.path(f"M0,0 Q-2.5,{-length*.5} 0,{-length} Q2.5,{-length*.5} 0,0Z", color)
                    d.end()
                    d.end()
                else:
                    d.leaf(*node, rng.uniform(.18, .25), angle, color, "oval")
        if species == "TeaTree" and leaf_seed % 3 == 0:
            d.flower(*curve[2], 2.0, color="#f4eee2")
            d.ellipse(*curve[2], .55, .55, "#986758")
        elif species == "Gorse" and leaf_seed % 4 == 0:
            pea_flower(d, trees.at(curve, .85), leaf_seed)
        elif species == "Bursaria" and leaf_seed % 9 == 0:
            panicle(d, curve[2], leaf_seed)
    rooted_grass(d, 0, 2, 39, seed)
    d.end()


def ivy_runner(d, curve, seed, scale=1, adult=False, fruit=False):
    rng = random.Random(seed)
    twig(d, curve, "#657448", .65 * scale)
    count = max(7, math.ceil((math.dist(curve[0], curve[1]) + math.dist(curve[1], curve[2])) / 7))
    for j in range(count):
        t = (j + rng.uniform(.15, .85)) / count
        node = trees.at(curve, t)
        side = -1 if j % 2 else 1
        petiole = (node[0] + side * rng.uniform(2, 5) * scale, node[1] - rng.uniform(1, 4) * scale)
        d.line(*node, *petiole, "#738052", .5 * scale)
        d.leaf(*petiole, rng.uniform(.48, .7) * scale,
               side * rng.uniform(35, 95), rng.choice(("#2e5139", "#3c6541", "#557c49", "#6d9056")),
               "oval" if adult else "ivy")
        if adult and j in (count // 3, count * 2 // 3):
            tip = (petiole[0] + side * 3 * scale, petiole[1] - 8 * scale)
            d.line(*petiole, *tip, "#8b945c", .6 * scale)
            d.flower(*tip, 3.3 * scale, "berry" if fruit else "umbel",
                     "#292f3b" if fruit else "#bac679")


def ivy_scene(d, variant, fruit, ground_draw=None):
    rng = random.Random(330 + variant)
    if variant == 1:
        d.path("M-10,218 L810,207 V352 L-10,362Z", "#93917c")
        for row in range(6):
            for i in range(18):
                x = i * 49 - 35 - (row % 2) * 23
                y = 218 + row * 22 - x * .014
                d.path(f"M{x+2},{y+2} l{rng.uniform(39,46)},-1 2,18 -44,2Z",
                       rng.choice(("#aca58c", "#bbb298", "#989780")), "#777c6c", .6)
        d.path("M-10,215 L810,204 V211 L-10,222Z", "#c3b99c")
        for i in range(48):
            x = i * 18 - 20 + rng.uniform(-5, 5)
            top = rng.uniform(228, 289) if i % 6 in (0, 1) else rng.uniform(221, 237)
            curve = ((x, 354 - x * .014), (x + rng.uniform(-13, 13), 298), (x + rng.uniform(-10, 10), top))
            ivy_runner(d, curve, i * 13, 1.05)
            for j in range(3):
                start = trees.at(curve, .25 + j * .26)
                end = (start[0] + rng.uniform(-25, 25), max(219, start[1] - rng.uniform(15, 30)))
                ivy_runner(d, (start, (start[0], end[1]), end), i * 31 + j, .8,
                           adult=j == 2 and i % 3 == 0, fruit=fruit)
    else:
        host_x, host_y, host_scale, host_seed = 483, 395, 1.12, 83
        trees.blue_gum(d, host_x, host_y, host_scale, 2, host_seed,
                      species="BlueGum", flowers=False, refined=True)
        lean = random.Random(host_seed).uniform(-6, 6)
        spine = ((0, -7), (-9 + lean, -115), (3 + lean, -188))
        for i in range(15):
            # Climbing axes stay inside the living trunk, following its actual centreline.
            points = [trees.at(spine, t) for t in (.02, .46, .83 - i % 4 * .025)]
            offset = (i % 5 - 2) * 1.5
            curve = tuple((host_x + (xx + offset) * host_scale, host_y + yy * host_scale)
                          for xx, yy in points)
            ivy_runner(d, curve, i * 17, .95, adult=i % 4 == 0, fruit=fruit)
        log = ((134, 370), (245, 359), (357, 353))
        twig(d, log, "#6e6854", 23)
        twig(d, ((134, 364), (245, 353), (357, 348)), "#96907a", 6)
        d.ellipse(132, 370, 8, 12, "#b3a087", -25)
        for i in range(16):
            a, c = i / 21, min(1, i / 21 + .26)
            start, tip = trees.at(log, a), trees.at(log, c)
            ivy_runner(d, (start, ((start[0] + tip[0]) / 2, start[1] - 5), tip), i * 37, 1)
    if ground_draw is not None:
        ground_draw(d, variant, fruit)
        return
    for i in range(95):
        x, y = rng.uniform(-20, 820), rng.uniform(354, 446)
        reach = rng.uniform(25, 65) * (-1 if i % 2 else 1)
        ivy_runner(d, ((x, y), (x + reach * .45, y - 8), (x + reach, y - rng.uniform(0, 13))),
                   1700 + i, .45 + (y - 350) / 140)


def render(scene_id, variant):
    if scene_id not in SHRUBS or variant not in (1, 2):
        raise ValueError(f"Unsupported proposal: {scene_id}/{variant}")
    d = Drawing(2030 + variant)
    backdrop(d, variant)
    species = scene_id.removesuffix("Fruit")
    if species == "Ivy":
        ivy_scene(d, variant, scene_id.endswith("Fruit"))
    else:
        positions = ([(45, 307, .44), (286, 301, .5), (545, 302, .49), (780, 309, .44),
                      (65, 386, .9), (306, 393, 1.03), (568, 379, .94), (796, 400, .91)]
                     if variant == 1 else
                     [(55, 306, .48), (288, 305, .5), (540, 306, .51), (772, 307, .49),
                      (107, 382, .8), (663, 370, .86), (387, 431, 1.35)])
        if variant == 2 and species in ("Gorse", "Bursaria"):
            for x, y, size in ((92, 410, 25), (711, 422, 36), (628, 391, 16)):
                rock(d, x, y, size)
        for i, (x, y, scale) in enumerate(sorted(positions, key=lambda p: p[1])):
            if species == "Blackberry":
                bramble(d, x, y, scale, 101 + i * 31, scene_id.endswith("Fruit"))
            else:
                shrub(d, x, y, scale, 101 + i * 31, species)
    return d.finish()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def source_digest(extra_paths=()):
    paths = [Path(__file__), Path(trees.__file__), ROOT / "tools/forage_gallery.py",
             OUT / "images/BareGrass-0.png"]
    return hashlib.sha256("".join(digest(path) for path in [*paths, *extra_paths]).encode()).hexdigest()


def render_image(scene_id, variant, path, renderer=None):
    temporary = path.with_name(f".{path.stem}.part.png")
    try:
        cairosvg.svg2png(bytestring=(renderer or render)(scene_id, variant).encode(), write_to=str(temporary),
                        output_width=1600, output_height=900)
        with Image.open(temporary) as image:
            image.load()
            if image.size != (1600, 900):
                raise ValueError(f"Unexpected image dimensions: {temporary}")
        with temporary.open("rb") as file:
            os.fsync(file.fileno())
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def build(render_only=False, *, revision=REVISION, scenes=None, renderer=None, extra_paths=(),
          page_name="shrub-proposals.html", template=None):
    scenes = SHRUBS if scenes is None else scenes
    assets = OUT / "images"
    assets.mkdir(parents=True, exist_ok=True)
    checkpoint = OUT / f"proposals-r{revision}-progress.json"
    lock_path = ROOT / f"target/forage-gallery/proposals-r{revision}.lock"
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    with lock_path.open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        fingerprint = source_digest(extra_paths) if extra_paths else source_digest()
        if not checkpoint.exists() and any(
                (assets / f"{image_id(scene_id, variant, revision)}.png").exists()
                for scene_id in scenes for variant in (1, 2)):
            raise ValueError("Images exist without their recovery checkpoint. Restore the checkpoint or use a new revision.")
        state = json.loads(checkpoint.read_text()) if checkpoint.exists() else {
            "revision": revision, "source_digest": fingerprint, "completed": {},
        }
        if state["source_digest"] != fingerprint:
            raise ValueError("Renderer inputs changed since this batch started. Use a new revision; do not overwrite reviewed images.")
        state.update(status="rendering", error=None)
        write_review(checkpoint, state)
        try:
            for scene_id in scenes:
                for variant in (1, 2):
                    name = image_id(scene_id, variant, revision)
                    path = assets / f"{name}.png"
                    if path.exists():
                        with Image.open(path) as image:
                            image.load()
                            if image.size != (1600, 900):
                                raise ValueError(f"Invalid completed image: {path}")
                        if name in state["completed"] and state["completed"][name] != digest(path):
                            raise ValueError(f"Completed image changed: {path}")
                        print(f"Reusing {name}", flush=True)
                    else:
                        if name in state["completed"]:
                            raise ValueError(f"Completed image is missing: {path}")
                        print(f"Rendering {name}", flush=True)
                        if renderer is None:
                            render_image(scene_id, variant, path)
                        else:
                            render_image(scene_id, variant, path, renderer=renderer)
                    state["completed"][name] = digest(path)
                    write_review(checkpoint, state)
            if render_only:
                state["status"] = "rendered"
            else:
                state["status"] = "publishing"
                write_review(checkpoint, state)
                if revision == REVISION and template is None and page_name == "shrub-proposals.html":
                    publish()
                else:
                    publish(revision=revision, scenes=scenes, page_name=page_name, template=template)
                state["status"] = "complete"
            write_review(checkpoint, state)
        except Exception:
            state.update(status="failed", error=traceback.format_exc())
            write_review(checkpoint, state)
            raise


def publish(*, revision=REVISION, scenes=None, page_name="shrub-proposals.html", template=None):
    from forage_gallery import build as build_gallery
    catalog, sections = [], []
    titles = {row[0]: row[1] for row in SCENES}
    for scene_id, proposals in (SHRUBS if scenes is None else scenes).items():
        images = [f"{scene_id}-0"] + [image_id(scene_id, v, revision) for v in (1, 2)]
        set_id = f"r{revision}-{scene_id}"
        catalog.append({"id": set_id, "scene_id": scene_id, "images": images})
        cards = []
        for image, title in zip(images, ("Original game scene", *proposals)):
            source = OUT / "images" / f"{image}.png"
            crop = OUT / "images" / f"{image}-r{revision}-detail.png"
            with Image.open(source) as full:
                if not crop.exists():
                    box = tuple(round(v * full.width / 800) for v in (220, 225, 530, 400))
                    temporary = crop.with_name(f".{crop.stem}.part.png")
                    full.crop(box).save(temporary)
                    temporary.replace(crop)
            cards.append(
                f'<article data-image="{image}"><h3>{html.escape(title)}</h3>'
                f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
                f'<img loading="lazy" src="images/{image}.png" '
                f'width="800" height="450" alt="{html.escape(title)} — open full size"></a>'
                f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>'
                f'<p><a href="images/{image}.png" target="_blank" rel="noopener">Open full-size image</a></p>'
                f'<details><summary>Actual-scene close-up</summary><a href="images/{crop.name}" target="_blank" '
                f'rel="noopener"><img loading="lazy" src="images/{crop.name}" alt="Crop of {image}"></a></details>'
                f'{note_form(image)}</article>')
        sections.append(f'<section id="{scene_id}" data-set="{set_id}"><h2>{html.escape(titles[scene_id])}</h2>'
                        f'<div class="cards">{"".join(cards)}</div>'
                        '<p><button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
                        '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    page = (PAGE if template is None else template).replace("<!-- SECTIONS -->", "".join(sections)).replace("/* SETS */", json.dumps(catalog))
    write_review(OUT / f"proposals-r{revision}.json", catalog)
    atomic_text(OUT / page_name, page)
    build_gallery(render_images=False)


PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Natural shrubs and climbers</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#f4f1e8;color:#243b32;font:16px/1.5 system-ui}
header,main{max-width:1800px;margin:auto;padding:24px}a{color:#426e50}
h1{font:38px Georgia,serif}section{padding:18px 0;border-bottom:1px solid #cbd1bf}
.cards{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px}
article{min-width:0;background:#fffcf4;border:2px solid #cbd1bf;border-radius:7px;overflow:hidden}
article.selected{border-color:#426e50;box-shadow:0 0 0 2px #426e5055}
.pick{display:block;width:100%;border:0;padding:12px;background:#e7eddf;text-align:left;cursor:pointer}
article h3{font-size:16px;margin:0;padding:12px}.enlarge{display:block;cursor:zoom-in}
img{display:block;width:100%;height:auto}article p,details{margin:0;padding:12px}summary{cursor:pointer}
button,textarea{font:inherit}button{padding:8px;cursor:pointer}button:disabled{cursor:wait}
.fix-note{border-top:1px solid #d6dccd}.fix-note textarea{width:100%;display:block;margin:8px 0;padding:8px}
.note-status{display:block;font-size:12px}.fix-note[data-dirty=true] summary{color:#98642d}
.mix.selected{background:#426e50;color:white}.choice-status{font-weight:600}
@media(max-width:1000px){.cards{grid-template-columns:1fr}header,main{padding:16px}}
</style></head><body><header><a href="/">Earlier completed review</a> | <a href="tree-sheet.html">Trees</a>
<h1>Natural shrubs and climbers</h1>
<p>First new batch: seven scenes, each with the original and two 1600 x 900 proposals.
Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.
Background vegetation is illustrative, not sampled from neighbouring map tiles yet.</p>
<p>Click an image to enlarge it. Only the separate <strong>Choose this version</strong> buttons
or <strong>Prefer a mix</strong> record a preference. These are new choices: your earlier 35 reviews
and all previous notes stay unchanged. This page and saving work locally without internet access.</p>
<p id="status" role="status">Loading...</p></header><main><!-- SECTIONS --></main>
<script src="notes.js"></script><script>
"use strict";
const sets = /* SETS */;
const status = document.querySelector("#status");
let review;
function showChoice(section) {
  const saved=review.proposal_choices?.[section.dataset.set];
  const choice=saved?.choice;
  section.querySelectorAll("article").forEach(a=>a.classList.toggle("selected",a.dataset.image===choice));
  section.querySelector(".mix").classList.toggle("selected",choice==="mix");
  section.querySelector(".choice-status").textContent=choice ? "Saved: "+(choice==="mix"?"a mix":choice) : "Not chosen yet";
}
async function load() {
  try {
    const response=await fetch("/api/choices");
    if(!response.ok) throw new Error(await response.text());
    review=await response.json();
    forageNotes.load(review.image_feedback || {});
    document.querySelectorAll("section").forEach(section=>{
      showChoice(section);
      section.querySelectorAll("[data-choice]").forEach(button=>button.disabled=false);
    });
    status.textContent="Connected. New choices and per-image notes save locally; earlier votes are preserved.";
  } catch(error) {status.textContent="Cannot load saved choices: "+error.message;}
}
document.querySelectorAll("section").forEach(section=>{
  section.querySelectorAll("[data-choice]").forEach(button=>button.addEventListener("click",async()=>{
    const buttons=section.querySelectorAll("[data-choice]");
    buttons.forEach(b=>b.disabled=true);
    try {
      await forageNotes.flush();
      const set=sets.find(s=>s.id===section.dataset.set);
      const response=await fetch("/api/proposal-vote",{method:"POST",headers:{"Content-Type":"application/json"},
        body:JSON.stringify({set_id:set.id,images:set.images,choice:button.dataset.choice})});
      if(!response.ok) throw new Error(await response.text());
      const saved=await response.json();
      review.proposal_choices={...review.proposal_choices,[set.id]:saved};
      showChoice(section);
    } catch(error) {section.querySelector(".choice-status").textContent="Choice NOT saved: "+error.message+" Please retry.";}
    finally {buttons.forEach(b=>b.disabled=false);}
  }));
});
load();
</script></body></html>
"""

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--batch", choices=("shrubs",), required=True)
    parser.add_argument("--render-only", action="store_true", help="Checkpoint the images without publishing; inspect before release")
    args = parser.parse_args()
    build(render_only=args.render_only)
