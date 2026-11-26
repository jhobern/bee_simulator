#!/usr/bin/env python3
"""Revision 26: coherent foliage, projected crop rows and branching field depth."""

import argparse
import math
from pathlib import Path
import random

import meadow_crop_study as previous

gallery = previous.gallery
Drawing = previous.Drawing
REVISION = 26
SCENES = {
    "Lavender": ("Curved silver-green lavender shoots", "Among coherent lavender sprays"),
    "Poppy": ("Shaded mauve cups along planted rows", "Close poppies with varied cups and seed heads"),
    "Tulip": ("Individual cups in continuous cultivar rows", "Close staggered tulips and folded leaves"),
    "Canola": ("Continuous field of varied flowering sprays", "Among branching canola and developing pods"),
}
HORIZON = 266
CAMERA_HEIGHT = 174


def tint(color, factor):
    values = [round(min(255, int(color[i:i + 2], 16) * factor)) for i in (1, 3, 5)]
    return "#" + "".join(f"{value:02x}" for value in values)


def curved_leaf(d, node, angle, length, width, bend, color):
    d.group(*node)
    d.add(f'<g transform="rotate({angle})">')
    d.path(f"M0,0 C{-width},{-length*.32} {bend-width},{-length*.8} {bend},{-length} "
           f"C{bend+width},{-length*.72} {width},{-length*.18} 0,0Z", color)
    d.end()
    d.end()


def lavender(d, x, y, scale, seed):
    rng = random.Random(seed)
    d.group(x, y, scale)
    count = max(9, round(22 * min(1, scale)))
    for i in range(count):
        spread = -29 + 58 * (i + rng.random()) / count
        base = (rng.uniform(-9, 9), rng.uniform(-1, 1))
        height = rng.uniform(23, 35) * (1 - abs(spread) / 140)
        curve = (base, (spread * .42, -height * .72), (spread, -height))
        gallery.twig(d, curve, "#70775f", .85)
        color = rng.choice(("#627e70", "#739080", "#8ba18d"))
        for j in range(3 if scale < .35 else 5):
            t = .23 + j * .145
            node = gallery.trees.at(curve, t)
            tangent = ((1-t)*(curve[1][0]-base[0]) + t*(spread-curve[1][0]),
                       (1-t)*(curve[1][1]-base[1]) + t*(-height-curve[1][1]))
            angle = math.degrees(math.atan2(tangent[0], -tangent[1]))
            for side in (-1, 1):
                curved_leaf(d, node, angle + side * rng.uniform(19, 33),
                            rng.uniform(7, 10.5), rng.uniform(.65, .95),
                            side * rng.uniform(1.5, 3), color)
        start = curve[-1]
        tip = (start[0] + spread * .15 + rng.uniform(-2, 2),
               start[1] - rng.uniform(17, 27))
        gallery.twig(d, (start, (start[0], tip[1] + 8), tip), "#80947c", .8)
        d.group(*tip)
        d.add(f'<g transform="rotate({math.degrees(math.atan2(tip[0]-start[0], start[1]-tip[1]))})">')
        d.flower(0, 0, rng.uniform(2.3, 2.8), "spike", "#8057a2")
        d.end()
        d.end()
    d.end()


def cup(d, tip, rng, color, poppy=False):
    """Retain the familiar cup silhouette, with overlapping lit/shaded petals."""
    r = rng.uniform(7.2, 8.6)
    d.group(*tip)
    d.add(f'<g transform="rotate({rng.uniform(-17,17)}) scale({rng.uniform(.86,1.08)} 1)">')
    color = tint(color, rng.uniform(.92, 1.05))
    d.ellipse(0, -r*.08, r*.92, r*.74, tint(color, .86))
    for dx, shade in ((-.48, .94), (.48, .84), (0, 1.04)):
        d.ellipse(dx*r, r*.14, r*.48, r*.87, tint(color, shade), dx*22)
    d.path(f"M{-r*.37},{r*.04} Q{-r*.14},{r*.7} {r*.16},{r*.62}",
           stroke=tint(color, 1.16), width=.6, opacity=.7)
    if poppy:
        d.ellipse(0, -r*.27, r*.4, r*.21, "#59394f")
        d.ellipse(0, -r*.29, r*.17, r*.12, "#ccd29c")
    d.end()
    d.end()


def flower_plant(d, species, x, y, scale, seed, row):
    rng = random.Random(seed)
    d.group(x, y, scale)
    poppy = species == "Poppy"
    height = rng.uniform(59, 79) if poppy else rng.uniform(39, 57)
    tip = (rng.uniform(-5, 5), -height)
    stem = ((0, 0), (tip[0]*.2, -height*.55), tip)
    gallery.twig(d, stem, rng.choice(("#668760", "#729368", "#79986f")), 1.6)
    if poppy:
        for t, side in ((.16, -1), (.38, 1)):
            previous.lobed_leaf(d, gallery.trees.at(stem, t), side*rng.uniform(45, 67),
                                rng.uniform(22, 30), rng.uniform(4.5, 6.5),
                                rng.choice(("#88a897", "#9bb5a2", "#799e90")))
    else:
        for t, side in ((.02, -1), (.19, 1)):
            node = gallery.trees.at(stem, t)
            length = height*rng.uniform(.6, .84)
            curved_leaf(d, node, side*rng.uniform(15, 28), length, rng.uniform(3, 4.3),
                        side*rng.uniform(6, 12), rng.choice(("#739673", "#87a27c", "#628568")))
    if poppy and rng.random() < .085:
        d.ellipse(*tip, 4.3, 5.8, "#91a58e")
        d.line(tip[0]-4, tip[1]-4.5, tip[0]+4, tip[1]-4.5, "#718772", 1.2)
    else:
        color = "#dfb2d0" if poppy else ("#d97685", "#efba68", "#efe1bd", "#b45c88")[row % 4]
        cup(d, tip, rng, color, poppy)
    d.end()


def project(world_x, z, variant):
    scale = 1.5 / z
    height = CAMERA_HEIGHT if variant == 1 else 150
    return (400 if variant == 1 else 320) + world_x*scale, HORIZON + height*scale, scale


def row_geometry(row, y, species, variant):
    scale = (y-HORIZON) / (CAMERA_HEIGHT if variant == 1 else 150)
    spacing = 105 if species == "Lavender" else 65
    return (400 if variant == 1 else 320) + row*spacing*scale, spacing*.65*scale


def row_positions(species, variant):
    spacing = 105 if species == "Lavender" else 65
    positions = []
    # Independent row phases prevent cross-field bands. Distant samples thin out
    # below pixel scale; roots, scale and strips still share one world projection.
    step = .25 if species == "Lavender" else .13
    for row in range(-180, 181):
        rng = random.Random(26000 + variant*1000 + row)
        z = (.87 if variant == 1 else .65) + rng.random()*step
        index = 0
        while z < 28:
            zz = z + rng.uniform(-.16, .16)*step
            xx = row*spacing + rng.uniform(-.065, .065)*spacing
            x, y, scale = project(xx, zz, variant)
            if -38*scale < x < 800+38*scale:
                positions.append((x, y, scale, row, 260000 + row*997 + index))
            z += max(step, z*(.12 if species == "Lavender" else .085))*rng.uniform(.91, 1.09)
            index += 1
    return sorted(positions, key=lambda p: p[1])


def crop_rows(d, species, variant):
    d.path(f"M0,{HORIZON} H800 V450 H0Z", "#8d8861")
    for row in range(-180, 181):
        far, fw = row_geometry(row, HORIZON+1, species, variant)
        near, nw = row_geometry(row, 610, species, variant)
        d.path(f"M{far-fw/2},{HORIZON+1} L{far+fw/2},{HORIZON+1} "
               f"{near+nw/2},610 {near-nw/2},610Z",
               "#64794f" if species == "Lavender" else "#6a8052")
    for x, y, scale, row, seed in row_positions(species, variant):
        if species == "Lavender":
            lavender(d, x, y, scale, seed)
        else:
            flower_plant(d, species, x, y, scale, seed, row)


def canola(d, rng):
    height = rng.uniform(66, 101)
    tip = (rng.uniform(-8, 8), -height)
    stem = ((0, 0), (tip[0]*.25, -height*.55), tip)
    gallery.twig(d, stem, "#678b60", 1.65)
    for t, side in ((.13, -1), (.30, 1)):
        previous.lobed_leaf(d, gallery.trees.at(stem, t), side*rng.uniform(45, 68),
                            rng.uniform(22, 30), rng.uniform(5, 7), "#88a47c")
    racemes = [stem]
    for j in range(rng.randint(3, 5)):
        t = .30 + j*.115
        node = gallery.trees.at(stem, t)
        side = (-1 if j % 2 else 1)
        end = (node[0]+side*rng.uniform(12, 27), node[1]-rng.uniform(18, 35))
        branch = (node, (end[0]*.8, node[1]-8), end)
        gallery.twig(d, branch, "#75935c", .9)
        racemes.append(branch)
    color = rng.choice(("#f3d04a", "#f8da58", "#e6c341", "#ffe16a"))
    for branch in racemes:
        for k in range(rng.randint(3, 5)):
            point = gallery.trees.at(branch, .64 + k*.065)
            flower = (point[0]+(-1 if k%2 else 1)*rng.uniform(2, 4), point[1]-rng.uniform(1, 3))
            d.line(*point, *flower, "#87994f", .5)
            d.flower(*flower, rng.uniform(2.1, 2.8), color=color, petals=4)
        for t in (.36, .49):
            point = gallery.trees.at(branch, t)
            side = -1 if t < .4 else 1
            d.line(*point, point[0]+side*4, point[1]-6, "#98a45c", .75)
        d.ellipse(*branch[-1], 1.15, 1.6, "#b8ba55")


def field_positions(variant):
    rng = random.Random(2680+variant)
    positions = []
    # Jitter a two-dimensional planting lattice in world coordinates; no crop
    # strips or screen-space horizontal bands determine the flowering canopy.
    z = .85 if variant == 1 else .65
    band = 0
    while z < 28:
        vanishing_x = 400 if variant == 1 else 320
        left = -vanishing_x*(z+.105)/1.5-55
        right = (800-vanishing_x)*(z+.105)/1.5+55
        for i in range(math.floor(left/29), math.ceil(right/29)):
            zz = z+rng.uniform(-.105, .105)
            xx = (i+rng.uniform(-.48, .48))*29
            x, y, scale = project(xx, zz, variant)
            if -40*scale < x < 800+40*scale:
                positions.append((x, y, scale, 268000+band*3001+i))
        z += max(.24, z*.12)
        band += 1
    return sorted(positions, key=lambda p: p[1])


def render(scene_id, variant):
    if scene_id not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported crop-structure proposal: {scene_id}/{variant}")
    d = Drawing(2500+variant)
    gallery.backdrop(d, variant)
    if scene_id == "Canola":
        for x, y, scale, seed in field_positions(variant):
            d.group(x, y, scale)
            canola(d, random.Random(seed))
            d.end()
    else:
        crop_rows(d, scene_id, variant)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Crop structure and flowering depth")
PAGE = PAGE.replace("First new batch: seven scenes, each with the original and two 1600 x 900 proposals.",
                    "Four crop scenes, each with the original and two new 1600 x 900 proposals.")
PAGE = PAGE.replace(
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.",
    "Lavender leaves curve together along their shoots. Mauve poppies and colourful tulips have "
    "shaded individual cups, varied heights and planting rows projected consistently to the edges. "
    "Canola stays a continuous field, with varied branching sprays, developing pods and canopy depth.")
PAGE = PAGE.replace(
    "<h1>Crop structure and flowering depth</h1>",
    '<h1>Crop structure and flowering depth</h1><p>'
    '<a href="meadow-crops.html">Previous round, including unchanged wildflowers, clover and flatweed</a>. '
    'No preference is inferred from feedback. These are concept scenes, not calibrated game-density presets.</p>')


def build(render_only=False):
    gallery.build(render_only, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=(Path(__file__), Path(previous.__file__),
                               Path(__file__).with_name("serve_forage_gallery.py")),
                  page_name="crop-structure.html", template=PAGE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render-only", action="store_true")
    build(parser.parse_args().render_only)
