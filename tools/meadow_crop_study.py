#!/usr/bin/env python3
"""Revision 25: fine-leaved lavender, full meadows and naturally planted crops."""

import argparse
import math
from pathlib import Path
import random

import forage_gallery as original
import forage_proposals as gallery
from forage_gallery import Drawing

REVISION = 25
SCENES = {
    "Lavender": ("Fine-leaved lavender rows", "Closer view along flowering lavender"),
    "WhiteClover": ("Full clover pasture", "Clover bank beside a clear track"),
    "Wildflower": ("Intermingled flowering meadow", "Among taller mixed wildflowers"),
    "Flatweed": ("Rosettes throughout rough pasture", "Flowering rosettes beside a verge"),
    "Poppy": ("Full rows of pale mauve poppies", "Close poppy rows and seed heads"),
    "Tulip": ("Full staggered tulip rows", "Close view along colourful tulip rows"),
    "Canola": ("Continuous flowering canola paddock", "Among tall branching canola"),
}


def narrow_leaf(d, node, angle, length, width, color):
    d.group(*node)
    d.add(f'<g transform="rotate({angle})">')
    d.path(f"M0,0 Q{-width},{-length*.5} 0,{-length} "
           f"Q{width},{-length*.45} 0,0Z", color)
    d.end()
    d.end()


def lobed_leaf(d, node, angle, length, width, color):
    d.group(*node)
    d.add(f'<g transform="rotate({angle})">')
    points = [(0, 0)]
    for side in (-1, 1):
        steps = range(1, 49) if side == -1 else range(48, 0, -1)
        for i in steps:
            t = i / 49
            envelope = math.sin(math.pi * t) ** .7
            lobes = .86 + .14 * math.cos(t * math.pi * 9)
            points.append((side * width * envelope * lobes, -length * t))
        if side == -1:
            points.append((0, -length))
    d.path("M" + " L".join(f"{x:.3f},{y:.3f}" for x, y in points) + "Z", color)
    d.line(0, 0, 0, -length * .94, "#b1c2a2", .45)
    d.end()
    d.end()


def poppy(d, x, y, scale, seed):
    rng = random.Random(seed)
    d.group(x, y, scale)
    tip = (rng.uniform(-4, 4), -rng.uniform(63, 76))
    stem = ((0, 0), (tip[0] * .4, tip[1] * .5), tip)
    gallery.twig(d, stem, "#6a9167", 1.8)
    for t, side in ((.18, -1), (.43, 1)):
        lobed_leaf(d, gallery.trees.at(stem, t), side * rng.uniform(48, 70),
                   rng.uniform(24, 31), rng.uniform(5.5, 7.5), "#98b5a3")
    if rng.random() < .08:
        d.ellipse(*tip, 5, 6, "#9eaf96")
        d.line(tip[0] - 5, tip[1] - 5, tip[0] + 5, tip[1] - 5, "#758b74", 1.4)
    else:
        d.flower(*tip, 8, "poppy", "#dfb2d0")
    d.end()


def lavender(d, x, y, scale, seed):
    rng = random.Random(seed)
    d.group(x, y, scale)
    count = max(8, round(24 * min(1, scale)))
    stems = []
    for i in range(count):
        spread = -30 + 60 * (i + rng.random()) / count
        base = (rng.uniform(-12, 12), rng.uniform(-1, 2))
        height = rng.uniform(19, 34) * (1 - abs(spread) / 110)
        tip = (spread, -height)
        curve = (base, (spread * .65, -height * .65), tip)
        stems.append((rng.random(), curve))
        gallery.twig(d, curve, "#6d7058", 1.0)
    for _, curve in sorted(stems):
        color = rng.choice(("#526f60", "#668474", "#7d9986", "#91aa91"))
        for j in range(2 if scale < .4 else 5):
            node = gallery.trees.at(curve, .22 + j * (.32 if scale < .4 else .16))
            for side in (-1, 1):
                narrow_leaf(d, node, side * rng.uniform(35, 75),
                            rng.uniform(7, 12), rng.uniform(.7, 1.2), color)
        if rng.random() < .9:
            start = curve[-1]
            tip = (start[0] + rng.uniform(-6, 6), start[1] - rng.uniform(15, 29))
            d.line(*start, *tip, "#80947c", .85)
            d.group(*tip)
            angle = math.degrees(math.atan2(tip[0] - start[0], start[1] - tip[1]))
            d.add(f'<g transform="rotate({angle})">')
            d.flower(0, 0, rng.uniform(2.3, 2.8), "spike", "#8057a2")
            d.end()
            d.end()
    d.end()


def row_geometry(row, y, species, variant):
    depth = (y - 274) / 196
    perspective = .10 + .90 * depth
    spacing = 140 if species == "Lavender" else 82
    vanishing_x = 400 if variant == 1 else 320
    near_x = 400 + row * spacing
    center = vanishing_x + (near_x - vanishing_x) * perspective
    return center, spacing * .72 * perspective


def row_positions(species, variant):
    rng = random.Random(2530 + variant)
    positions = []
    steps = 30 if species == "Lavender" else 42
    for step in range(steps):
        depth = (step / (steps - 1)) ** 1.7
        y = 275 + 195 * depth
        scale = .13 + depth * (1.35 if variant == 1 else 1.65)
        for row in range(-60, 61):
            yy = y + rng.uniform(-.6, .6) * (1 + depth * 4)
            center, width = row_geometry(row, yy, species, variant)
            x = center + rng.uniform(-.12, .12) * width
            if -40 * scale < x < 800 + 40 * scale:
                positions.append((x, yy, scale * rng.uniform(.9, 1.08), row,
                                  25300 + step * 131 + row))
    return sorted(positions, key=lambda p: p[1])


def crop_rows(d, species, variant):
    d.path("M0,274 H800 V450 H0Z", "#8d8861")
    for row in range(-60, 61):
        far, fw = row_geometry(row, 274, species, variant)
        near, nw = row_geometry(row, 480, species, variant)
        d.path(f"M{far-fw/2},274 L{far+fw/2},274 {near+nw/2},480 {near-nw/2},480Z",
               "#62764c" if species == "Lavender" else "#68814d")
    for x, y, scale, row, seed in row_positions(species, variant):
        if species == "Lavender":
            lavender(d, x, y, scale, seed)
        elif species == "Poppy":
            poppy(d, x, y, scale, seed)
        else:
            color = ("#d97685", "#efba68", "#efe1bd", "#b45c88")[row % 4]
            original.crop_plant(d, species, x, y, scale, color)


def field_positions(species, variant):
    rng = random.Random(2570 + variant)
    spacing = {"Canola": 34, "WhiteClover": 34, "Wildflower": 36, "Flatweed": 42}[species]
    bands = {"Canola": 42, "WhiteClover": 30, "Wildflower": 28, "Flatweed": 24}[species]
    positions = []
    for band in range(bands):
        depth = (band / (bands - 1)) ** 1.5
        y = 275 + 197 * depth
        scale = .15 + depth * (1.05 if variant == 1 else 1.5)
        gap = spacing * (.2 + depth)
        count = math.ceil(840 / gap)
        for i in range(count):
            x = -20 + (i + rng.uniform(.05, .95)) * gap
            yy = y + rng.uniform(-1, 1) * (1 + depth * 4)
            positions.append((x, yy, scale * rng.uniform(.8, 1.15),
                              25700 + band * 211 + i))
    return sorted(positions, key=lambda p: p[1])


def track_bounds(y):
    depth = (y - 274) / 206
    center = 470 + 150 * depth + 20 * math.sin(math.pi * depth)
    width = 6 + 72 * depth
    return center - width / 2, center + width / 2


def track_path():
    ys = list(range(274, 480, 4)) + [480]
    points = [(track_bounds(y)[0], y) for y in ys]
    points += [(track_bounds(y)[1], y) for y in reversed(ys)]
    return "M" + " L".join(f"{x},{y}" for x, y in points) + "Z"


def clover(d, rng):
    curve = ((-15, 0), (0, -4), (18, 1))
    gallery.twig(d, curve, "#56783e", .8)
    for t in (.05, .34, .64, .95):
        node = gallery.trees.at(curve, t)
        tip = (node[0] + rng.uniform(-3, 3), node[1] - rng.uniform(5, 12))
        d.line(*node, *tip, "#6f9252", .7)
        for angle in (-58, 0, 58):
            theta = math.radians(angle)
            xx, yy = tip[0] + math.sin(theta) * 4, tip[1] - math.cos(theta) * 4
            d.ellipse(xx, yy, 3.8, 5, rng.choice(("#528341", "#68974e", "#7ca25a")), angle)
            d.path(f"M{xx-2},{yy} l2,-1.7 2,1.7", stroke="#b4c591", width=.65)
    for i in range(rng.choice((1, 1, 2))):
        node = gallery.trees.at(curve, .3 + i * .45)
        tip = (node[0] + rng.uniform(-3, 3), node[1] - rng.uniform(18, 29))
        d.line(*node, *tip, "#769969", .95)
        d.flower(*tip, 4.5, "clover", "#fff5db")


def flatweed(d, rng):
    for i in range(6):
        d.leaf(0, 0, rng.uniform(.5, .8), -110 + i * 44 + rng.uniform(-9, 9),
               rng.choice(("#58813f", "#6b914f", "#7b9b52")), "tooth")
    tip = (rng.uniform(-7, 7), -rng.uniform(34, 52))
    stem = ((0, 0), (tip[0] * .4, tip[1] * .5), tip)
    gallery.twig(d, stem, "#81915a", 1.1)
    d.flower(*tip, 4.7, color="#f4d050", petals=18)
    node = gallery.trees.at(stem, .57)
    end = (node[0] + rng.choice((-1, 1)) * rng.uniform(9, 17), tip[1] + rng.uniform(3, 9))
    d.line(*node, *end, "#81915a", .9)
    d.flower(*end, 3.8, color="#f4d050", petals=18)


def wildflower(d, rng):
    color, petals = rng.choice((("#f8efd3", 12), ("#889fcc", 5),
                               ("#b593ba", 5), ("#f0d261", 9)))
    tip = (rng.uniform(-8, 8), -rng.uniform(24, 58))
    stem = ((0, 0), (tip[0] * .7, tip[1] * .5), tip)
    gallery.twig(d, stem, "#68834c", 1)
    for t, side in ((.14, -1), (.31, 1), (.48, -1)):
        narrow_leaf(d, gallery.trees.at(stem, t), side * rng.uniform(40, 70),
                    rng.uniform(9, 15), 1.5, "#6d8d50")
    d.flower(*tip, rng.uniform(4.3, 5.8), color=color, petals=petals)


def canola(d, rng):
    tip = (rng.uniform(-5, 5), -rng.uniform(76, 91))
    stem = ((0, 0), (tip[0] * .3, -45), tip)
    gallery.twig(d, stem, "#648d62", 1.8)
    for j in range(5):
        t = .25 + j * .13
        node = gallery.trees.at(stem, t)
        side = -1 if j % 2 else 1
        if j < 3:
            lobed_leaf(d, node, side * 65, 27 - j * 3, 6 - j * .6, "#81a27e")
        end = (node[0] + side * rng.uniform(10, 23), node[1] - rng.uniform(12, 24))
        branch = (node, (end[0], node[1] - 8), end)
        gallery.twig(d, branch, "#759761", 1)
        for k in range(5):
            point = gallery.trees.at(branch, .45 + k * .13)
            flower = (point[0] + (-1 if k % 2 else 1) * rng.uniform(2, 4),
                      point[1] - rng.uniform(1, 3))
            d.line(*point, *flower, "#84964b", .55)
            d.flower(*flower, rng.uniform(2.5, 3.2), color="#f8d745", petals=4)
        d.ellipse(*end, 1.2, 1.8, "#b8b850")
    d.flower(*tip, 2.8, color="#f8d745", petals=4)


def meadow(d, species, variant):
    track = variant == 2 and species in ("WhiteClover", "Flatweed")
    if track:
        path = track_path()
        d.path(path, "#b7ad88")
        d.add('<defs><clipPath id="meadow-planting">'
              f'<path d="M-100,200 H900 V550 H-100Z {path}" clip-rule="evenodd"/>'
              '</clipPath></defs><g clip-path="url(#meadow-planting)">')
    draw = {"WhiteClover": clover, "Flatweed": flatweed, "Wildflower": wildflower, "Canola": canola}[species]
    for x, y, scale, seed in field_positions(species, variant):
        if track:
            left, right = track_bounds(y)
            if left - scale * 16 < x < right + scale * 16:
                continue
        d.group(x, y, scale)
        draw(d, random.Random(seed))
        d.end()
    if track:
        d.end()


def render(scene_id, variant):
    if scene_id not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported meadow/crop proposal: {scene_id}/{variant}")
    d = Drawing(2500 + variant)
    gallery.backdrop(d, variant)
    if scene_id in ("Lavender", "Poppy", "Tulip"):
        crop_rows(d, scene_id, variant)
    else:
        meadow(d, scene_id, variant)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Meadows and flowering crops")
PAGE = PAGE.replace("First new batch: seven scenes, each with the original and two 1600 x 900 proposals.",
                    "Seven meadow and crop scenes, each with the original and two new 1600 x 900 proposals.")
PAGE = PAGE.replace(
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.",
    "Lavender has narrow silver-green leaves on woody shoots instead of solid backing ovals. "
    "Meadow plants continue into the distance, wildflower colours intermingle, paths stay clear, "
    "and crops fill their planting rows. Canola forms a continuous paddock rather than spaced rows.")
PAGE = PAGE.replace(
    '<h1>Meadows and flowering crops</h1>',
    '<h1>Meadows and flowering crops</h1>'
    '<p><a href="rooted-blackberry.html">Latest blackberry round</a> | '
    '<a href="shrub-proposals.html">Other shrubs</a>. '
    'These flowering concepts are not calibrated low/medium/high game-density presets.</p>')


def build(render_only=False):
    gallery.build(render_only, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=(Path(__file__),), page_name="meadow-crops.html", template=PAGE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render-only", action="store_true")
    args = parser.parse_args()
    build(args.render_only)
