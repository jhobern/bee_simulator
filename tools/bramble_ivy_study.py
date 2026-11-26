#!/usr/bin/env python3
"""Revision 21: broad blackberry leaflets, wild thickets and connected ivy mats."""

import argparse
import math
from pathlib import Path
import random

import forage_proposals as gallery
from forage_gallery import Drawing

REVISION = 21
SCENES = {
    "Blackberry": ("Continuous wild bramble bank", "Sprawling creekside thicket"),
    "BlackberryFruit": ("Berry-laden wild bramble bank", "Fruiting creekside thicket"),
    "Ivy": ("Ground mat merging into wall ivy", "Ivy carpet climbing a living tree"),
    "IvyFruit": ("Winter ivy mat and wall", "Ground cover and climbing berry umbels"),
}


def leaflet_outline(length, width):
    points = [(0, 0)]
    for side in (-1, 1):
        indices = range(1, 25) if side == -1 else range(24, 0, -1)
        for i in indices:
            t = i / 25
            envelope = width * math.sin(math.pi * t) ** .82 * (1.13 - .27 * t)
            serration = 1 if i % 2 else .88
            points.append((side * envelope * serration, -length * t))
        if side == -1:
            points.append((0, -length))
    return points


def leaflet(d, x, y, length, width, angle, color):
    d.group(x, y)
    d.add(f'<g transform="rotate({angle})">')
    points = leaflet_outline(length, width)
    d.path("M" + " L".join(f"{xx:.3f},{yy:.3f}" for xx, yy in points) + "Z", color)
    d.path(f"M0,0 Q-.4,{-length*.45} 0,{-length}", stroke="#a4b87a", width=.35)
    for side in (-1, 1):
        for t in (.2, .34, .48, .62, .76):
            end_t = min(.96, t + .13)
            span = width * math.sin(math.pi * end_t) ** .82 * .9
            d.path(f"M0,{-length*t} Q{side*span*.65},{-length*(t+.06)} "
                   f"{side*span},{-length*end_t}", stroke="#90a868", width=.22)
    d.end()
    d.end()


def compound_leaf(d, node, angle, size, color):
    seed = round(node[0] * 173 + node[1] * 719 + angle * 31)
    rng = random.Random(seed)
    d.group(*node, size)
    d.add(f'<g transform="rotate({angle})">')
    d.line(0, 0, 0, -5, "#687c4c", .6)
    attachments = [(-58, 12.8, 4.0), (58, 12.8, 4.0), (0, 17.5, 6)]
    if rng.random() < .58:
        attachments = [(-104, 9.5, 3.2), (104, 9.5, 3.2), *attachments]
    for turn, length, stalk in attachments:
        turn += rng.uniform(-9, 9)
        theta = math.radians(turn)
        endpoint = (math.sin(theta) * stalk, -5 - math.cos(theta) * stalk)
        d.line(0, -5, *endpoint, "#768857", .48)
        length *= rng.uniform(.89, 1.09)
        leaflet(d, *endpoint, length, length * rng.uniform(.28, .34), turn, color)
    d.end()
    d.end()


def bramble_positions(variant):
    rng = random.Random(512 + variant)
    positions = []
    for row, (spacing, base_y, size) in enumerate(((120, 311, .58), (153, 372, .98), (178, 439, .91))):
        limit = 800 if variant == 1 else (560 if row == 0 else 485 if row == 1 else 400)
        for i, x in enumerate(range(-80, limit + 80, spacing)):
            positions.append((x + rng.uniform(-18, 18), base_y + rng.uniform(-13, 13),
                              size * rng.uniform(.88, 1.12), 510 + row * 173 + i * 23))
    return sorted(positions, key=lambda p: p[1])


def bramble_scene(d, variant, fruit):
    if variant == 2:
        d.path("M590,265 Q615,329 511,450 H725 Q672,347 635,265Z", "#6eaaa7")
        d.path("M635,265 Q672,347 725,450 H800 V290Z", "#6c874c")
        rng = random.Random(750)
        for i in range(75):
            t = rng.random()
            y = 273 + t * 177
            x = 620 - 44 * t + rng.uniform(-10, 35) * t
            d.path(f"M{x},{y} q{5+t*12},-1 {10+t*15},-2", stroke="#b5d2c4", width=.5 + t)
        for x, y, size in ((700, 427, 22), (672, 393, 15), (648, 356, 12), (634, 325, 8)):
            gallery.rock(d, x, y, size)
    for x, y, scale, seed in bramble_positions(variant):
        gallery.bramble(d, x, y, scale, seed, fruit, leaf_draw=compound_leaf)


def ground_network(variant):
    rng = random.Random(640 + variant)
    roots = [(x, 355 - x * .014) for x in (40, 210, 385, 560, 745)] if variant == 1 else [(483, 391)]
    curves = []

    def grow(start, end, depth, root_index):
        control = ((start[0] + end[0]) / 2 + rng.uniform(-8, 8),
                   (start[1] + end[1]) / 2 + rng.uniform(-4, 4))
        curve = (start, control, end)
        curves.append((curve, root_index))
        if depth:
            for t in (.24, .48, .73, .96):
                node = gallery.trees.at(curve, t)
                reach = rng.uniform(28, 63)
                for side in (-1, 1):
                    target = (node[0] + side * reach, min(459, max(350, node[1] + rng.uniform(-21, 30))))
                    grow(node, target, depth - 1, root_index)

    for index, root in enumerate(roots):
        if variant == 1:
            targets = [(root[0] + dx, y) for dx, y in ((-150, 420), (-55, 455), (80, 449), (145, 402))]
        else:
            targets = [(x, y) for x, y in ((-10, 380), (60, 421), (156, 450), (275, 460),
                                          (391, 460), (535, 462), (669, 458), (786, 440),
                                          (824, 396), (761, 354), (120, 350))]
        for target in targets:
            grow(root, target, 2, index)
    return roots, curves


def ivy_mat(d, variant, fruit):
    roots, branches = ground_network(variant)
    foliage = []
    rng = random.Random(962 + variant)
    for curve, _ in branches:
        gallery.twig(d, curve, "#536b3e", .7)
        length = math.dist(curve[0], curve[1]) + math.dist(curve[1], curve[2])
        count = max(3, math.ceil(length / 6))
        for i in range(count):
            t = (i + rng.uniform(.1, .85)) / count
            node = gallery.trees.at(curve, t)
            side = -1 if i % 2 else 1
            tip = (node[0] + side * rng.uniform(2, 5), node[1] - rng.uniform(0, 3))
            scale = (.55 + (node[1] - 350) / 125) * rng.uniform(.8, 1.1)
            angle = side * rng.uniform(40, 125)
            color = rng.choice(("#30563c", "#3d6542", "#52794a", "#6b8c55"))
            foliage.append((node[1], node, tip, scale, angle, color))
        # Rootlets connect ground-contact nodes to the soil under the foliage.
        node = gallery.trees.at(curve, .5)
        for dx in (-2, 2):
            d.line(*node, node[0] + dx, node[1] + 2.5, "#625f40", .35)
    for _, node, tip, scale, angle, color in sorted(foliage, key=lambda item: item[0]):
        d.line(*node, *tip, "#738454", .45)
        d.group(*tip)
        d.add('<g transform="scale(1 .62)">')
        d.leaf(0, 0, scale, angle, color, "ivy")
        d.end()
        d.end()
    if variant == 2:
        # The root flare is the shared source of the ground mat and climbing shoots.
        lean = random.Random(83).uniform(-6, 6)
        spine = ((0, -7), (-9 + lean, -115), (3 + lean, -188))
        for side in (-1, 1):
            for i in range(7):
                t = .10 + i * .035
                top = gallery.trees.at(spine, t)
                start = roots[0]
                end = (483 + top[0] * 1.12 + side * (2 + i % 3), 395 + top[1] * 1.12)
                curve = (start, (483 + side * 12, 384 - i * 3), end)
                gallery.ivy_runner(d, curve, 980 + side * 13 + i, 1.02 - i * .03)


def render(scene_id, variant):
    if scene_id not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported focused proposal: {scene_id}/{variant}")
    d = Drawing(2030 + variant)
    gallery.backdrop(d, variant)
    fruit = scene_id.endswith("Fruit")
    if scene_id.startswith("Blackberry"):
        bramble_scene(d, variant, fruit)
    else:
        gallery.ivy_scene(d, variant, fruit, ground_draw=ivy_mat)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Wild blackberry and connected ivy")
PAGE = PAGE.replace("First new batch: seven scenes, each with the original and two 1600 x 900 proposals.",
                    "Four revised scenes, each with the original and two new 1600 x 900 proposals.")
PAGE = PAGE.replace("Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.",
                    "Blackberry has broad, finely serrated leaflets and continuous wild thickets. "
                    "Ivy forms a connected, overlapping ground mat that merges into climbing growth.")
PAGE = PAGE.replace('<h1>Wild blackberry and connected ivy</h1>',
                    '<h1>Wild blackberry and connected ivy</h1>'
                    '<p><a href="shrub-proposals.html">Previous proposals and their notes</a>. '
                    'Tea tree, gorse and prickly box are unchanged. '
                    'Earlier choices remain separate from this revision.</p>')


def build(render_only=False):
    gallery.build(render_only, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=(Path(__file__),), page_name="bramble-ivy.html", template=PAGE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render-only", action="store_true")
    args = parser.parse_args()
    build(args.render_only)
