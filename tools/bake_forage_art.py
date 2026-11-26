#!/usr/bin/env python3
"""Bake final reviewed plant geometry for the game, not the review gallery.

Run with target/forage-tools/bin/python tools/bake_forage_art.py.
Only assets/forage and the generated Rust catalogue are written. Historical
renderers are called with scoped instrumentation, never edited or published.
The game needs neither Python, SVG, Pillow nor the gallery.
"""

import argparse
from concurrent.futures import ProcessPoolExecutor
from contextlib import ExitStack
import copy
import functools
import hashlib
import io
import json
import math
from pathlib import Path
import re
import struct
from unittest.mock import patch
import xml.etree.ElementTree as ET
import zlib

import cairosvg
from PIL import Image, ImageChops

import blue_gum_study as trees
import crop_bloom_study as crops
import crop_structure_study as cups
import forage_gallery as original
import forage_proposals as shrubs
import light_bramble_ivy_study as ivy
import meadow_crop_study as meadows
import rooted_blackberry_study as blackberry
import town_correction_study as front_towns
import town_detail_study as city
import town_sky_study as towns

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "assets/forage"
NS = "{http://www.w3.org/2000/svg}"
SIZE = (1600, 900)
STATES = ("dormant", "bloom", "fruit")


def compositions():
    # The old explicit woodland B selections retain their unchanged layout
    # lineage. New shrub/crop comparisons have no saved choices (the accidental
    # r20 clicks were explicitly cleared); do not resurrect those clicks.
    for name in sorted(original.TREE_SPECIES):
        variants = (1, 2) if name in ("AppleBlossom", "CherryBlossom", "Banksia") else (2,)
        for variant in variants:
            yield name, variant
    for name in ("TeaTree", "Gorse", "Bursaria", "Blackberry", "Ivy",
                 "WhiteClover", "Wildflower", "Flatweed", "Lavender", "Canola"):
        for variant in (1, 2):
            yield name, variant
    # These are real saved original choices, not inferred preference notes.
    yield "Poppy", 1
    yield "Tulip", 2
    for name in ("BareTown", "CottageGarden", "TownAppleBlossom", "TownCherryBlossom"):
        for variant in (0, 1, 2):  # retained front garden, tall opening, arch
            yield name, variant
    for variant in (1, 2, 3):
        yield "City", variant


def tagged(function, site):
    """Enclose actual botanical geometry, preserving all RNG consumption."""
    @functools.wraps(function)
    def draw(d, *args, **kwargs):
        x, y, radius, state = site(*args, **kwargs)
        d.add(f'<g data-forage-state="{state}" data-perch="{x},{y},{radius}">')
        result = function(d, *args, **kwargs)
        d.end()
        return result
    return draw


def instrumentation():
    stack = ExitStack()
    specs = [
        (original.Drawing, "flower",
         lambda x, y, r, kind="star", color=None, petals=5: (x, y, r, "fruit" if kind == "berry" else "bloom")),
        (trees, "blossom",
         lambda node, side, radius=2.8: (node[0] + side * 3.5, node[1] - 4, radius, "bloom")),
        (trees, "banksia_spike",
         lambda node, side, seed: (node[0] + side * 3, node[1] - 8, 3, "bloom")),
        (shrubs, "pea_flower", lambda node, seed: (*node, 3, "bloom")),
        (shrubs, "panicle", lambda node, seed: (*node, 0, "bloom")),
        (cups, "cup", lambda tip, rng, color, poppy=False: (*tip, 7, "bloom")),
        (crops, "lavender_spike", lambda radius, seed: (0, -radius, radius, "bloom")),
    ]
    for module, name, site in specs:
        stack.enter_context(patch.object(module, name, tagged(getattr(module, name), site)))
    return stack


def render(name, variant, fruit=False):
    with instrumentation():
        if name in original.TREE_SPECIES:
            return trees.scene(variant, species=name, refined=name != "BlueGum",
                               banksia_spikes=name == "Banksia")
        if name == "Blackberry":
            return blackberry.render(name + ("Fruit" if fruit else ""), variant)
        if name == "Ivy":
            return ivy.render(name + ("Fruit" if fruit else ""), variant)
        if name in ("TeaTree", "Gorse", "Bursaria"):
            return shrubs.render(name, variant)
        if name in ("WhiteClover", "Wildflower", "Flatweed"):
            return meadows.render(name, variant)
        if name in ("Lavender", "Canola"):
            return crops.render(name, variant)
        if name in ("Poppy", "Tulip"):
            return cups.render(name, variant)
        if name == "City":
            return city.terrace_scene() if variant == 1 else front_towns.dense_scene(variant)
        return front_towns.render(name, 1) if variant == 0 else towns.render(name, variant)


def runtime_tree(svg, variant):
    root = ET.fromstring(svg)
    # R37 repeats the real screen-space backdrop inside the opening. A
    # transparent image alone cannot erase the wall already behind it. Cut the
    # same aperture out of earlier paint, retaining all subsequent landscape,
    # gate leaf and wall-depth geometry. Runtime sky then shows through both.
    aperture = root.find(f".//{NS}clipPath[@id='gateway-aperture']/{NS}path")
    beyond = next((e for e in root if e.get("data-gateway-layer") == "beyond-wall"), None)
    if aperture is not None and beyond is not None:
        points = city.gateway.aperture(variant)
        # aperture() is counter-clockwise, opposite the outer rectangle. Cairo
        # uses winding even when an SVG clip-rule is present.
        hole = "M" + " L".join(f"{x},{y}" for x, y in points) + "Z"
        defs = ET.Element(NS + "defs")
        clip = ET.SubElement(defs, NS + "clipPath", id="runtime-outside-gate")
        ET.SubElement(clip, NS + "path", d="M0,0 H800 V450 H0Z " + hole,
                      attrib={"clip-rule": "evenodd"})
        before = ET.Element(NS + "g", {"clip-path": "url(#runtime-outside-gate)"})
        for element in list(root):
            if element is beyond:
                break
            root.remove(element)
            before.append(element)
        root.insert(0, defs)
        root.insert(1, before)
    for parent in root.iter():
        for child in list(parent):
            if child.tag == NS + "image" or child.get("fill") == "url(#sky)":
                parent.remove(child)
    return root


def multiply(a, b):
    return (a[0]*b[0]+a[2]*b[1], a[1]*b[0]+a[3]*b[1],
            a[0]*b[2]+a[2]*b[3], a[1]*b[2]+a[3]*b[3],
            a[0]*b[4]+a[2]*b[5]+a[4], a[1]*b[4]+a[3]*b[5]+a[5])


IDENTITY = (1, 0, 0, 1, 0, 0)


def transform(text):
    matrix = IDENTITY
    for name, numbers in re.findall(r"(\w+)\(([^)]+)\)", text):
        n = [float(v) for v in re.split(r"[ ,]+", numbers.strip())]
        if name == "translate":
            t = (1, 0, 0, 1, n[0], n[1] if len(n) > 1 else 0)
        elif name == "scale":
            t = (n[0], 0, 0, n[1] if len(n) > 1 else n[0], 0, 0)
        elif name == "rotate":
            c, s = math.cos(math.radians(n[0])), math.sin(math.radians(n[0]))
            t = (c, s, -s, c, 0, 0)
            if len(n) == 3:
                t = multiply(multiply((1, 0, 0, 1, n[1], n[2]), t),
                             (1, 0, 0, 1, -n[1], -n[2]))
        elif name == "matrix":
            t = tuple(n)
        else:
            raise ValueError(f"Unsupported SVG transform: {name}")
        matrix = multiply(matrix, t)
    return matrix


def seasonal(root, state):
    result = copy.deepcopy(root)
    for parent in result.iter():
        for child in list(parent):
            tag = child.get("data-forage-state")
            if tag and tag != state:
                parent.remove(child)
    return result


def sites(root, matrix=IDENTITY):
    matrix = multiply(matrix, transform(root.get("transform", "")))
    if root.get("data-forage-state") == "bloom":
        x, y, r = map(float, root.get("data-perch").split(","))
        if r > 0:
            yield (matrix[0]*x+matrix[2]*y+matrix[4],
                   matrix[1]*x+matrix[3]*y+matrix[5],
                   r * math.sqrt(abs(matrix[0]*matrix[3]-matrix[1]*matrix[2])))
            return
        # Panicles are branching inflorescences: use their individual flower
        # centres, not the bare stem at the base of the whole spray.
    for child in root:
        yield from sites(child, matrix)


def raster(root):
    return Image.open(io.BytesIO(cairosvg.svg2png(
        bytestring=ET.tostring(root), output_width=SIZE[0], output_height=SIZE[1]))).convert("RGBA")


def visible_sites(root, image, dormant):
    delta = ImageChops.difference(image, dormant).convert("RGB")
    seats, occupied = [], set()
    for x, y, radius in sites(root):
        if not (6 < x < 794 and 10 < y < 438 and radius > .65):
            continue
        # Reject flowers hidden by later foreground leaves/architecture and
        # avoid a dense collection of practically identical landing sites.
        box = (int(x*2)-3, int(y*2)-3, int(x*2)+4, int(y*2)+4)
        if max(delta.crop(box).getextrema()[i][1] for i in range(3)) < 16:
            continue
        cell = (round(x/12), round(y/10))
        if cell in occupied:
            continue
        occupied.add(cell)
        seats.append((x/800, y/450, min(1.4, max(.25, radius/4))))
    # Evenly distributed in the geometry's fixed traversal order, never a
    # session random sample. IDs are the same at every light/viewport.
    return seats[::max(1, math.ceil(len(seats)/256))]


def encode(images, anchors):
    # RGB palette plus a lossless independent alpha plane keeps fine leaf
    # edges, unlike RGBA octree quantization which spends colours on opacity.
    combined = Image.new("RGB", (SIZE[0], SIZE[1] * len(images)))
    for i, image in enumerate(images):
        combined.paste(image.convert("RGB"), (0, SIZE[1] * i))
    rgb = combined.quantize(colors=256, method=Image.Quantize.MEDIANCUT)
    palette = bytes(rgb.getpalette()[:768]).ljust(768, b"\0")
    header = b"FGA2" + struct.pack("<HHB", *SIZE, len(images))
    perches = b"".join(struct.pack("<H", len(seats)) +
                      b"".join(struct.pack("<fff", *p) for p in seats) for seats in anchors)
    indices = rgb.tobytes()
    count = SIZE[0] * SIZE[1]
    planes = []
    for i, image in enumerate(images):
        pixels = indices[i*count:(i+1)*count] + image.getchannel("A").tobytes()
        # A shared palette and XOR against the dormant picture retain exact
        # unchanged pixels and compress seasonal differences very compactly.
        planes.append(pixels if i == 0 else bytes(a ^ b for a, b in zip(pixels, planes[0])))
    return zlib.compress(header + palette + perches + b"".join(planes), 9)


def build(name, variant, force=False):
    states = STATES if name in ("Blackberry", "Ivy") else STATES[:2]
    if name == "BareTown":
        states = STATES[:1]
    path = OUT / f"{name}-{variant}.bin.z"
    if not force and path.exists():
        print(f"Retained {name}/{variant}", flush=True)
        return
    root = runtime_tree(render(name, variant), variant)
    dormant = raster(seasonal(root, "dormant"))
    images, all_anchors = [], []
    for state in states:
        tree = root
        if state == "fruit":
            tree = runtime_tree(render(name, variant, fruit=True), variant)
        tree = seasonal(tree, state)
        image = dormant if state == "dormant" else raster(tree)
        anchors = visible_sites(tree, image, dormant) if state == "bloom" else []
        if state == "bloom" and not anchors:
            raise ValueError(f"No visible flower perches: {name}/{variant}")
        images.append(image)
        all_anchors.append(anchors)
    staging = path.with_suffix(".part")
    staging.write_bytes(encode(images, all_anchors))
    staging.replace(path)
    print(f"Baked {path.name}: {path.stat().st_size // 1024} KiB, "
          f"{len(states)} states, {sum(map(len, all_anchors))} seats", flush=True)


def catalogue():
    lines = ["// Generated by tools/bake_forage_art.py; no review assets loaded at runtime.",
             "use super::Asset;", "pub(super) const ASSETS: &[Asset] = &["]
    manifest = []
    for name, variant in compositions():
        filename = f"{name}-{variant}.bin.z"
        path = OUT / filename
        if not path.exists():
            continue
        lines.extend(["    Asset {", f'        family: "{name}",',
                      f"        variant: {variant},",
                      f'        data: include_bytes!("../../../assets/forage/{filename}"),',
                      "    },"])
        manifest.append(dict(file=filename, sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                             bytes=path.stat().st_size))
    lines.append("];\n")
    (ROOT / "src/gui/forage/art_catalogue.rs").write_text("\n".join(lines))
    (OUT / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scene", help="Build one family, without touching the catalogue")
    parser.add_argument("--force", action="store_true")
    parser.add_argument("--jobs", type=int, default=1, choices=(1, 2))
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    selected = [(name, v) for name, v in compositions() if args.scene is None or name == args.scene]
    with ProcessPoolExecutor(max_workers=args.jobs, max_tasks_per_child=1) as pool:
        futures = [pool.submit(build, name, variant, args.force) for name, variant in selected]
        for future in futures:
            future.result()
    if args.scene is None:
        catalogue()


if __name__ == "__main__":
    main()
