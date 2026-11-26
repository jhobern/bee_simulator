#!/usr/bin/env python3
"""Revision 27: leafy lavender collars and subordinate canola supports."""

import argparse
import math
from pathlib import Path
import random

import crop_structure_study as previous

gallery = previous.gallery
Drawing = previous.Drawing
REVISION = 27
SCENES = {
    "Lavender": ("Flower stalks emerging from leafy shoots", "Close lavender with connected leafy collars"),
    "Canola": ("Flowering sprays with finer supporting stems", "Close branching canola with slender stalks"),
}


def lavender_structure(scale, seed):
    rng = random.Random(seed)
    shoots, leaves, flowers = [], [], []
    count = max(9, round(22 * min(1, scale)))
    for i in range(count):
        spread = -29 + 58 * (i + rng.random()) / count
        base = (rng.uniform(-9, 9), rng.uniform(-1, 1))
        height = rng.uniform(23, 35) * (1 - abs(spread) / 140)
        curve = (base, (spread * .42, -height * .72), (spread, -height))
        color = rng.choice(("#627e70", "#739080", "#8ba18d"))
        pairs = 3 if scale < .35 else 5
        for j in range(pairs):
            # Even simplified distant shoots retain a terminal leafy collar.
            t = .18 + .82 * j / (pairs - 1)
            node = gallery.trees.at(curve, t)
            tangent = ((1-t)*(curve[1][0]-base[0]) + t*(spread-curve[1][0]),
                       (1-t)*(curve[1][1]-base[1]) + t*(-height-curve[1][1]))
            angle = math.degrees(math.atan2(tangent[0], -tangent[1]))
            for side in (-1, 1):
                leaf_angle = angle + side * rng.uniform(19, 33)
                length = rng.uniform(7, 10.5)
                width = rng.uniform(.65, .95)
                bend = side * rng.uniform(1.5, 3)
                leaves.append((node, leaf_angle, length, width, bend, color))
        start = curve[-1]
        tip = (start[0] + spread * .15 + rng.uniform(-2, 2),
               start[1] - rng.uniform(17, 27))
        stalk = (start, (start[0], tip[1] + 8), tip)
        shoots.append((curve, stalk))
        flowers.append((tip, math.degrees(math.atan2(tip[0]-start[0], start[1]-tip[1])),
                        rng.uniform(2.3, 2.8)))
    return shoots, leaves, flowers


def lavender(d, x, y, scale, seed):
    shoots, leaves, flowers = lavender_structure(scale, seed)
    d.group(x, y, scale)
    # Supports belong behind this plant's foliage, rather than the next
    # left-to-right shoot painting its bare stalk over a finished leafy clump.
    for curve, stalk in shoots:
        gallery.twig(d, curve, "#70775f", .85)
        gallery.twig(d, stalk, "#80947c", .8)
    for leaf in leaves:
        previous.curved_leaf(d, *leaf)
    for tip, angle, radius in flowers:
        d.group(*tip)
        d.add(f'<g transform="rotate({angle})">')
        d.flower(0, 0, radius, "spike", "#8057a2")
        d.end()
        d.end()
    d.end()


def canola(d, rng):
    height = rng.uniform(66, 101)
    tip = (rng.uniform(-8, 8), -height)
    stem = ((0, 0), (tip[0]*.25, -height*.55), tip)
    gallery.twig(d, stem, "#788e65", .85)
    for t, side in ((.13, -1), (.30, 1)):
        previous.previous.lobed_leaf(d, gallery.trees.at(stem, t), side*rng.uniform(45, 68),
                                     rng.uniform(22, 30), rng.uniform(5, 7), "#88a47c")
    racemes = [stem]
    for j in range(rng.randint(3, 5)):
        t = .30 + j*.115
        node = gallery.trees.at(stem, t)
        side = -1 if j % 2 else 1
        end = (node[0]+side*rng.uniform(12, 27), node[1]-rng.uniform(18, 35))
        branch = (node, (end[0]*.8, node[1]-8), end)
        gallery.twig(d, branch, "#809463", .52)
        racemes.append(branch)
    color = rng.choice(("#f3d04a", "#f8da58", "#e6c341", "#ffe16a"))
    for branch in racemes:
        for k in range(rng.randint(3, 5)):
            point = gallery.trees.at(branch, .64 + k*.065)
            flower = (point[0]+(-1 if k%2 else 1)*rng.uniform(2, 4), point[1]-rng.uniform(1, 3))
            d.line(*point, *flower, "#87994f", .35)
            d.flower(*flower, rng.uniform(2.1, 2.8), color=color, petals=4)
        for t in (.36, .49):
            point = gallery.trees.at(branch, t)
            side = -1 if t < .4 else 1
            d.line(*point, point[0]+side*4, point[1]-6, "#98a45c", .45)
        d.ellipse(*branch[-1], 1.15, 1.6, "#b8ba55")


def render(scene_id, variant):
    if scene_id not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported connected-crop proposal: {scene_id}/{variant}")
    d = Drawing(2500+variant)
    gallery.backdrop(d, variant)
    if scene_id == "Canola":
        for x, y, scale, seed in previous.field_positions(variant):
            d.group(x, y, scale)
            canola(d, random.Random(seed))
            d.end()
    else:
        d.path(f"M0,{previous.HORIZON} H800 V450 H0Z", "#8d8861")
        for row in range(-180, 181):
            far, fw = previous.row_geometry(row, previous.HORIZON+1, "Lavender", variant)
            near, nw = previous.row_geometry(row, 610, "Lavender", variant)
            d.path(f"M{far-fw/2},{previous.HORIZON+1} L{far+fw/2},{previous.HORIZON+1} "
                   f"{near+nw/2},610 {near-nw/2},610Z", "#64794f")
        for x, y, scale, _, seed in previous.row_positions("Lavender", variant):
            lavender(d, x, y, scale, seed)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Connected lavender and finer canola stems")
PAGE = PAGE.replace("First new batch: seven scenes, each with the original and two 1600 x 900 proposals.",
                    "Two focused corrections, each with the original and two new 1600 x 900 proposals.")
PAGE = PAGE.replace(
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.",
    "Lavender flowering stalks emerge from paired terminal leaves on their own connected shoots; "
    "each plant's foliage overlays its supports. Canola's main stalks, branches and pod stalks are "
    "finer and visually subordinate, retaining the same flowers, leaves, plant sizes and field layout.")
PAGE = PAGE.replace(
    "<h1>Connected lavender and finer canola stems</h1>",
    '<h1>Connected lavender and finer canola stems</h1><p>'
    '<a href="crop-structure.html">Previous round, including the unchanged shaded poppies and tulips</a> | '
    '<a href="meadow-crops.html">Unchanged wildflowers, clover and flatweed</a>. '
    'Positive feedback is not a composition vote. These are concept scenes, not calibrated game-density presets.</p>')


def build(render_only=False):
    gallery.build(render_only, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=(Path(__file__), Path(previous.__file__),
                               Path(previous.previous.__file__),
                               Path(__file__).with_name("serve_forage_gallery.py")),
                  page_name="connected-crops.html", template=PAGE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render-only", action="store_true")
    build(parser.parse_args().render_only)
