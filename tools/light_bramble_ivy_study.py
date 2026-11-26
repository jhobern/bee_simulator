#!/usr/bin/env python3
"""Revision 22: earlier bramble fullness and localized, connected ivy."""

import argparse
import math
from pathlib import Path
import random

import bramble_ivy_study as previous
import forage_proposals as gallery
from forage_gallery import Drawing

REVISION = 22
SCENES = {
    "Blackberry": ("Earlier hedgerow fullness, corrected leaves", "Open bramble grouping, corrected leaves"),
    "BlackberryFruit": ("Earlier berry hedge, corrected leaves", "Open fruiting bramble grouping"),
    "Ivy": ("Patchy ground ivy along the wall", "Localized ivy mat around the tree"),
    "IvyFruit": ("Wall berries with patchy ground ivy", "Tree berries above a localized mat"),
}


def compound_leaf(d, node, angle, size, color):
    previous.compound_leaf(d, node, angle, size * .82, color)


def bramble_scene(d, variant, fruit, fine_leaves=False, grounded=False, heavy_bloom=False):
    # Keep the r20 layout and cane structure; only the leaf form changes.
    positions = ([(45, 307, .44), (286, 301, .5), (545, 302, .49), (780, 309, .44),
                  (65, 386, .9), (306, 393, 1.03), (568, 379, .94), (796, 400, .91)]
                 if variant == 1 else
                 [(55, 306, .48), (288, 305, .5), (540, 306, .51), (772, 307, .49),
                  (107, 382, .8), (663, 370, .86), (387, 431, 1.35)])
    for i, (x, y, scale) in enumerate(sorted(positions, key=lambda p: p[1])):
        gallery.bramble(d, x, y, scale, 101 + i * 31, fruit,
                        leaf_draw=compound_leaf, fine_leaves=fine_leaves,
                        grounded=grounded, heavy_bloom=heavy_bloom)


def ground_network(variant):
    rng = random.Random(2260 + variant)
    roots = [(x, 355 - x * .014) for x in (100, 370, 680)] if variant == 1 else [(483, 391)]
    network = []
    for root_index, root in enumerate(roots):
        offsets = ((-80, 16), (-42, 42), (23, 50), (86, 24)) if variant == 1 else (
            (-142, -5), (-103, 23), (-58, 52), (13, 61), (72, 43), (136, 13), (72, -20))
        for dx, dy in offsets:
            end = (root[0] + dx, root[1] + dy)
            curve = (root, (root[0] + dx * .5 + rng.uniform(-12, 12), root[1] + dy * .4), end)
            network.append((curve, root_index))
            for t in (.26, .49, .72):
                node = gallery.trees.at(curve, t)
                for side in (-1, 1):
                    target = (node[0] + side * rng.uniform(16, 33), node[1] + rng.uniform(-12, 18))
                    child = (node, ((node[0] + target[0]) / 2, node[1] - 4), target)
                    network.append((child, root_index))
    return roots, network


def ivy_mat(d, variant, fruit):
    roots, network = ground_network(variant)
    foliage = []
    rng = random.Random(2290 + variant)
    for curve, root_index in network:
        gallery.twig(d, curve, "#536b3e", .6)
        length = math.dist(curve[0], curve[1]) + math.dist(curve[1], curve[2])
        count = max(3, math.ceil(length / 6))
        for i in range(count):
            node = gallery.trees.at(curve, (i + rng.uniform(.15, .85)) / count)
            distance = math.dist(node, roots[root_index])
            taper = max(.45, 1 - distance / 210)
            side = -1 if i % 2 else 1
            tip = (node[0] + side * rng.uniform(2, 5), node[1] - rng.uniform(0, 3))
            size = (.65 + (node[1] - 350) / 160) * taper * rng.uniform(.85, 1.1)
            angle = side * rng.uniform(40, 125)
            color = rng.choice(("#30563c", "#3d6542", "#52794a", "#6b8c55"))
            foliage.append((node[1], node, tip, size, angle, color))
        node = gallery.trees.at(curve, .5)
        d.line(*node, node[0] + 2, node[1] + 2, "#625f40", .3)
    for _, node, tip, size, angle, color in sorted(foliage, key=lambda item: item[0]):
        d.line(*node, *tip, "#738454", .4)
        d.group(*tip)
        d.add('<g transform="scale(1 .62)">')
        d.leaf(0, 0, size, angle, color, "ivy")
        d.end()
        d.end()
    if variant == 2:
        lean = random.Random(83).uniform(-6, 6)
        spine = ((0, -7), (-9 + lean, -115), (3 + lean, -188))
        for side in (-1, 1):
            for i in range(3):
                top = gallery.trees.at(spine, .10 + i * .04)
                end = (483 + top[0] * 1.12 + side * 3, 395 + top[1] * 1.12)
                curve = (roots[0], (483 + side * 10, 383 - i * 4), end)
                gallery.ivy_runner(d, curve, 2290 + side * 13 + i, .9 - i * .05)


def render(scene_id, variant):
    if scene_id not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported lighter proposal: {scene_id}/{variant}")
    d = Drawing(2030 + variant)
    gallery.backdrop(d, variant)
    fruit = scene_id.endswith("Fruit")
    if scene_id.startswith("Blackberry"):
        bramble_scene(d, variant, fruit)
    else:
        gallery.ivy_scene(d, variant, fruit, ground_draw=ivy_mat)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Lighter blackberry and ivy")
PAGE = PAGE.replace("First new batch: seven scenes, each with the original and two 1600 x 900 proposals.",
                    "A lighter round: four scenes, each with the original and two new 1600 x 900 proposals.")
PAGE = PAGE.replace("Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.",
                    "Blackberry returns to the earlier bush layout and fullness, keeping broad serrated leaflets. "
                    "Ivy is concentrated around its supports, with connected runners tapering into visible ground.")
PAGE = PAGE.replace('<h1>Lighter blackberry and ivy</h1>',
                    '<h1>Lighter blackberry and ivy</h1>'
                    '<p><a href="shrub-proposals.html">Earlier, more open round (20)</a> | '
                    '<a href="bramble-ivy.html">Denser round (21)</a>. '
                    'Tea tree, gorse and prickly box remain unchanged. Previous choices and notes are preserved.</p>')


def build(render_only=False):
    gallery.build(render_only, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=(Path(previous.__file__), Path(__file__)),
                  page_name="bramble-ivy-light.html", template=PAGE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render-only", action="store_true")
    args = parser.parse_args()
    build(args.render_only)
