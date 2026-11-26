#!/usr/bin/env python3
"""Revision 35: tapered lavender florets and varied flowering-canola canopy."""

import argparse
import fcntl
import json
import math
from pathlib import Path
import random
import re
import traceback

import crop_mound_study as previous

layout = previous.layout
gallery = previous.gallery
Drawing = previous.Drawing
REVISION = 35
SCENES = {
    "Lavender": ("Tapered lavender spikes and fine shaded florets", "Close lavender with irregular flowering whorls"),
    "Canola": ("Interlocking canola sprays at varied flowering stages", "Close canopy with natural height and bloom variation"),
}
EXTRA_PATHS = (Path(__file__), *previous.EXTRA_PATHS)


def lavender_florets(radius, seed):
    rng = random.Random(seed)
    maturity = rng.uniform(.70, .98)
    length = radius*rng.uniform(3.7, 4.4)
    whorls = rng.randint(7, 9)
    florets = []
    for j in range(whorls):
        t = (j+.3)/whorls
        y = radius*1.9-t*length
        girth = radius*(.13+.48*math.sin(math.pi*(.12+t*.82))**.7)
        phase = rng.uniform(-.6, .6)+j*2.4
        for k in range(rng.randint(4, 6)):
            theta = phase+k*2.0+rng.uniform(-.3, .3)
            x = math.sin(theta)*girth
            yy = y+math.cos(theta)*radius*.15+rng.uniform(-.17, .17)*radius
            open_flower = t < maturity and rng.random() > .13
            florets.append((math.cos(theta), x, yy, radius*rng.uniform(.26, .36),
                            math.sin(theta)*38+rng.uniform(-13, 13), open_flower, t))
    return sorted(florets), length


def lavender_spike(d, radius, seed):
    florets, length = lavender_florets(radius, seed)
    d.path(f"M0,{radius*2} Q{radius*.12},0 0,{radius*1.9-length}",
           stroke="#797386", width=.36)
    for depth, x, y, size, angle, opened, t in florets:
        d.line(0, y+size*.4, x, y, "#796883", .18)
        d.group(x, y)
        d.add(f'<g transform="rotate({angle})">')
        calyx = "#705682" if depth < 0 else "#9381a4"
        d.path(f"M0,{size*.85} Q{-size*.75},0 {-size*.45},{-size*.65} "
               f"Q0,{-size*1.1} {size*.45},{-size*.65} Q{size*.65},0 0,{size*.85}Z", calyx)
        if opened:
            shade = "#8863ad" if depth < -.15 else "#c0a0d7" if x < 0 else "#a27dc5"
            d.path(f"M0,{size*.15} C{-size*1.2},{-size*.05} {-size*1.3},{-size*.8} {-size*.45},{-size*.85} "
                   f"C{-size*.65},{-size*1.6} {size*.4},{-size*1.6} {size*.55},{-size*.85} "
                   f"C{size*1.25},{-size*.7} {size*.85},0 0,{size*.15}Z", shade)
        d.end()
        d.end()
    d.path(f"M0,{radius*1.9-length+.7} q{-radius*.32},-.6 0,{-radius*.6} "
           f"q{radius*.28},{radius*.35} 0,{radius*.6}Z", "#9783ac")


def lavender(d, x, y, scale, seed):
    supports, stalks, leaves, flowers = previous.lavender_structure(scale, seed)
    d.group(x, y, scale)
    for curve in supports:
        gallery.twig(d, curve, "#6d8270", .55)
    for stalk in stalks:
        gallery.twig(d, stalk, "#80947c", .8)
    for leaf in leaves:
        layout.curved_leaf(d, *leaf)
    for i, (tip, angle, radius) in enumerate(flowers):
        d.group(*tip)
        d.add(f'<g transform="rotate({angle})">')
        lavender_spike(d, radius, seed*101+i)
        d.end()
        d.end()
    d.end()


def field_noise(x, z, seed):
    ix, iz = math.floor(x), math.floor(z)
    fx, fz = x-ix, z-iz
    fx, fz = fx*fx*(3-2*fx), fz*fz*(3-2*fz)

    def corner(xx, zz):
        return random.Random(seed+xx*73856093+zz*19349663).random()

    a = corner(ix, iz)*(1-fx)+corner(ix+1, iz)*fx
    b = corner(ix, iz+1)*(1-fx)+corner(ix+1, iz+1)*fx
    return a*(1-fz)+b*fz


def stand_conditions(x, scale, variant):
    world_x = (x-(400 if variant == 1 else 320))/scale
    z = 1.5/scale
    vigor = field_noise(world_x/110, z/1.05, 3501)
    phase = field_noise(world_x/135+2.7, z/.85, 3593)
    detail = field_noise(world_x/42, z/.37, 3561)
    return .76+.46*vigor, .44+.50*phase+.12*detail, (detail-.5)*10


def canola(d, rng, seed, conditions):
    vigor, bloom, lean = conditions
    variation = random.Random(seed+350000)
    height = rng.uniform(66, 101)*vigor
    tip = (rng.uniform(-8, 8)+lean, -height)
    stem = ((0, 0), (tip[0]*.25, -height*.55), tip)
    gallery.twig(d, stem, "#788e65", .85)
    for t, side in ((.13, -1), (.30, 1)):
        previous.canola_leaf(d, gallery.trees.at(stem, t), side*rng.uniform(45, 68),
                             rng.uniform(22, 30), rng.uniform(5, 7), upper=t > .2)
    racemes = [stem]
    for j in range(rng.randint(3, 5)):
        t = .30+j*.115
        node = gallery.trees.at(stem, t)
        side = -1 if j % 2 else 1
        end = (node[0]+side*rng.uniform(12, 27)*variation.uniform(.8, 1.15),
               node[1]-rng.uniform(18, 35)*variation.uniform(.70, 1.28))
        branch = (node, (end[0]*.8, node[1]-8), end)
        gallery.twig(d, branch, "#809463", .52)
        racemes.append(branch)
    color = rng.choice(("#f3d04a", "#f8da58", "#e6c341", "#ffe16a"))
    color = layout.tint(color, .91+.09*bloom)
    for index, branch in enumerate(racemes):
        # Different racemes on a real plant progress through flowering, buds
        # and pods; retain every plant instead of cutting holes in the field.
        flowering = index == 0 or variation.random() < bloom
        for k in range(rng.randint(3, 5)):
            point = gallery.trees.at(branch, .64+k*.065)
            flower = (point[0]+(-1 if k%2 else 1)*rng.uniform(2, 4), point[1]-rng.uniform(1, 3))
            radius = rng.uniform(2.1, 2.8)
            d.line(*point, *flower, "#87994f", .35)
            if flowering:
                d.flower(*flower, radius, color=color, petals=4)
            elif index % 2:
                d.ellipse(*flower, .85, 1.2, "#b2b56b", angle=lean)
            else:
                d.line(*flower, flower[0]+(1 if k%2 else -1)*2, flower[1]-4,
                       "#a6ac65", .5)
        for t in (.36, .49):
            point = gallery.trees.at(branch, t)
            side = -1 if t < .4 else 1
            d.line(*point, point[0]+side*4, point[1]-6, "#98a45c", .45)
        d.ellipse(*branch[-1], 1.15, 1.6, "#b8ba55")


def render(scene_id, variant):
    if scene_id not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported crop bloom proposal: {scene_id}/{variant}")
    d = Drawing(2500+variant)
    gallery.backdrop(d, variant)
    if scene_id == "Canola":
        for x, y, scale, seed in layout.field_positions(variant):
            d.group(x, y, scale)
            canola(d, random.Random(seed), seed, stand_conditions(x, scale, variant))
            d.end()
    else:
        d.path(f"M0,{layout.HORIZON} H800 V450 H0Z", "#8d8861")
        for row in range(-180, 181):
            far, fw = layout.row_geometry(row, layout.HORIZON+1, "Lavender", variant)
            near, nw = layout.row_geometry(row, 610, "Lavender", variant)
            d.path(f"M{far-fw/2},{layout.HORIZON+1} L{far+fw/2},{layout.HORIZON+1} "
                   f"{near+nw/2},610 {near-nw/2},610Z", "#64794f")
        for x, y, scale, _, seed in layout.row_positions("Lavender", variant):
            lavender(d, x, y, scale, seed)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Lavender florets and varied canola canopy")
PAGE = PAGE.replace("First new batch: seven scenes, each with the original and two 1600 x 900 proposals.",
                    "Two flowering refinements, each with the original and two new 1600 x 900 proposals.")
PAGE = PAGE.replace(
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.",
    "The liked lavender foliage and its attachments remain unchanged; tapered spikes now have irregular "
    "small shaded florets and buds. Canola keeps every planted root, with locally varying heights, "
    "branching sprays and flowering stages rather than a uniformly yellow canopy.")
PAGE = PAGE.replace(
    "<h1>Lavender florets and varied canola canopy</h1>",
    '<h1>Lavender florets and varied canola canopy</h1><p>'
    '<a href="crop-mounds.html">Previous crop round and accepted lavender foliage</a> | '
    '<a href="crop-structure.html">Unchanged shaded poppies and tulips</a> | '
    '<a href="town-gardens.html">Town gardens</a>. '
    'Leaf approval is not a composition vote. These are flowering concepts, not calibrated game-density presets.</p>')


def build(render_only=False):
    gallery.build(render_only=True, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name="crop-blooms.html", template=PAGE)
    if render_only:
        return
    with (gallery.ROOT / "target/forage-gallery/proposals-r35.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        checkpoint = gallery.OUT / "proposals-r35-progress.json"
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Bloom renderer inputs changed before publication.")
        try:
            state.update(status="publishing", error=None)
            gallery.write_review(checkpoint, state)
            index = gallery.OUT / "index.html"
            old_links = (re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>',
                                   index.read_text()) if index.exists() else [])
            gallery.publish(revision=REVISION, scenes=SCENES, page_name="crop-blooms.html", template=PAGE)
            link = '<p><a href="crop-blooms.html"><strong>New: lavender florets and varied canola canopy</strong></a></p>'
            page = index.read_text()
            links = [item for item in dict.fromkeys([*old_links, link]) if item not in page]
            gallery.atomic_text(index, page.replace("</header>", "".join(links)+"</header>", 1))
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
