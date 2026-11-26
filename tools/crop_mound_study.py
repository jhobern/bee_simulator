#!/usr/bin/env python3
"""Revision 31: leafy lavender mounds and proportionate flowering-canola leaves."""

import argparse
import fcntl
import json
import math
from pathlib import Path
import random
import re
import traceback

import connected_crop_study as previous

layout = previous.previous
gallery = previous.gallery
Drawing = previous.Drawing
REVISION = 31
SCENES = {
    "Lavender": ("Leafy lavender mounds with emerging flower sprays", "Close leafy mounds and purple spikes"),
    "Canola": ("Flowering canola with curved lower leaves", "Close sprays and proportionate clasping leaves"),
}
EXTRA_PATHS = (Path(__file__), Path(previous.__file__), Path(layout.__file__),
               Path(layout.previous.__file__), Path(__file__).with_name("serve_forage_gallery.py"))


def shoot_leaves(curve, samples, phases):
    leaves = []
    for j, t in enumerate(phases):
        node = gallery.trees.at(curve, t)
        a, b, c = curve
        dx = (1-t)*(b[0]-a[0])+t*(c[0]-b[0])
        dy = (1-t)*(b[1]-a[1])+t*(c[1]-b[1])
        tangent = math.degrees(math.atan2(dx, -dy))
        for side, source in zip((-1, 1), samples[j*2:j*2+2]):
            _, _, length, width, bend, color = source
            leaves.append((node, tangent+side*27, length, width, bend, color))
    return leaves


def lavender_structure(scale, seed):
    old_shoots, samples, flowers = previous.lavender_structure(scale, seed)
    rng = random.Random(seed+31000)
    supports, leaves, stalks = [], [], []
    pairs = 3 if scale < .35 else 5
    remaining = []
    for i, ((old_curve, _), (tip, angle, _)) in enumerate(zip(old_shoots, flowers)):
        source = samples[i*pairs*2:(i+1)*pairs*2]
        height = -old_curve[-1][1]+8
        root = (rng.uniform(-6, 6), rng.uniform(-2, 3))
        end = (old_curve[-1][0]*.74, -height*.95)
        curve = (root, (end[0]*.42, -height*.75), end)
        supports.append(curve)
        # A flowering axis branches within a leafy shoot. The continuing leafy
        # tip and the shorter vegetative shoots screen its basal portion.
        start = gallery.trees.at(curve, .63)
        theta = math.radians(angle)
        stalks.append((start, (tip[0]-math.sin(theta)*10, tip[1]+math.cos(theta)*10), tip))
        leaves.extend(shoot_leaves(curve, source[:4], (.55, .96)))
        remaining.extend(source[4:])
    # Redistribute, rather than multiply, the former tall shoot's leaf pairs.
    # Short vegetative shoots create the front and sides of a subshrub mound.
    for i in range(len(remaining)//6):
        u = (i+.5)/(len(remaining)//6)
        x = (u*2-1)*30
        height = 8+22*math.sqrt(max(0, 1-(x/32)**2))
        root = (rng.uniform(-8, 8), rng.uniform(1, 4))
        end = (x, -height+rng.uniform(-2, 2))
        curve = (root, (x*.64, -height*.5), end)
        supports.append(curve)
        leaves.extend(shoot_leaves(curve, remaining[i*6:i*6+6], (.08, .50, .96)))
    return supports, stalks, leaves, flowers


def lavender(d, x, y, scale, seed):
    supports, stalks, leaves, flowers = lavender_structure(scale, seed)
    d.group(x, y, scale)
    for curve in supports:
        gallery.twig(d, curve, "#6d8270", .55)
    for stalk in stalks:
        gallery.twig(d, stalk, "#80947c", .8)
    for leaf in leaves:
        layout.curved_leaf(d, *leaf)
    for tip, angle, radius in flowers:
        d.group(*tip)
        d.add(f'<g transform="rotate({angle})">')
        d.flower(0, 0, radius, "spike", "#8057a2")
        d.end()
        d.end()
    d.end()


def canola_leaf(d, node, angle, length, width, upper):
    d.group(*node)
    d.add(f'<g transform="rotate({angle*.73})">')
    length *= .55 if upper else .72
    width *= .36 if upper else .54
    bend = length*.20
    if upper:
        # Upper flowering-stem leaves are small, sessile and weakly toothed,
        # not another full-size basal blade.
        d.path(f"M0,1 C{-width*1.5},{-length*.1} {-width},{-length*.45} {bend},{-length} "
               f"Q{bend+width},{-length*.45} {width},0 Q0,-2 0,1Z", "#77947b")
    else:
        # Lower canola foliage has a rounded terminal lobe and small lateral
        # lobes along a curved midrib, unlike the old symmetric pointed paddle.
        d.path(f"M0,0 Q{-width*.2},{-length*.14} {-width*.25},{-length*.25} "
               f"C{-width*1.5},{-length*.16} {-width*1.7},{-length*.38} {-width*.3},{-length*.42} "
               f"C{-width*1.4},{-length*.48} {-width*1.2},{-length*.61} {-width*.5},{-length*.61} "
               f"C{bend-width*1.9},{-length*.77} {bend-width*1.6},{-length*1.05} {bend},{-length} "
               f"C{bend+width*1.8},{-length*.94} {bend+width*1.9},{-length*.65} {width*.65},{-length*.53} "
               f"C{width*1.8},{-length*.42} {width*1.4},{-length*.30} {width*.3},{-length*.34} "
               f"Q{width*.5},{-length*.12} 0,0Z", "#7f9b80")
    d.path(f"M0,0 Q0,{-length*.52} {bend},{-length*.89}",
           stroke="#a0b09a", width=.3)
    d.end()
    d.end()


def canola(d, rng):
    height = rng.uniform(66, 101)
    tip = (rng.uniform(-8, 8), -height)
    stem = ((0, 0), (tip[0]*.25, -height*.55), tip)
    gallery.twig(d, stem, "#788e65", .85)
    for t, side in ((.13, -1), (.30, 1)):
        canola_leaf(d, gallery.trees.at(stem, t), side*rng.uniform(45, 68),
                    rng.uniform(22, 30), rng.uniform(5, 7), upper=t > .2)
    racemes = [stem]
    for j in range(rng.randint(3, 5)):
        t = .30+j*.115
        node = gallery.trees.at(stem, t)
        side = -1 if j % 2 else 1
        end = (node[0]+side*rng.uniform(12, 27), node[1]-rng.uniform(18, 35))
        branch = (node, (end[0]*.8, node[1]-8), end)
        gallery.twig(d, branch, "#809463", .52)
        racemes.append(branch)
    color = rng.choice(("#f3d04a", "#f8da58", "#e6c341", "#ffe16a"))
    for branch in racemes:
        for k in range(rng.randint(3, 5)):
            point = gallery.trees.at(branch, .64+k*.065)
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
        raise ValueError(f"Unsupported crop mound proposal: {scene_id}/{variant}")
    d = Drawing(2500+variant)
    gallery.backdrop(d, variant)
    if scene_id == "Canola":
        for x, y, scale, seed in layout.field_positions(variant):
            d.group(x, y, scale)
            canola(d, random.Random(seed))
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


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Leafy lavender mounds and canola foliage")
PAGE = PAGE.replace("First new batch: seven scenes, each with the original and two 1600 x 900 proposals.",
                    "Two focused foliage corrections, each with the original and two new 1600 x 900 proposals.")
PAGE = PAGE.replace(
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.",
    "Lavender has short vegetative shoots forming a leafy body around its flowering axes. "
    "Canola has curved, rounded lower leaves and smaller clasping upper leaves, rather than repeated "
    "large pointed blades. Flower amounts and crop planting layouts are retained.")
PAGE = PAGE.replace(
    "<h1>Leafy lavender mounds and canola foliage</h1>",
    '<h1>Leafy lavender mounds and canola foliage</h1><p>'
    '<a href="connected-crops.html">Previous lavender/canola round</a> | '
    '<a href="crop-structure.html">Unchanged shaded poppies and tulips</a> | '
    '<a href="town-gardens.html">Town gardens</a>. No composition votes are inferred from feedback.</p>')


def build(render_only=False):
    gallery.build(render_only=True, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name="crop-mounds.html", template=PAGE)
    if render_only:
        return
    root = gallery.ROOT
    with (root / "target/forage-gallery/proposals-r31.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        checkpoint = gallery.OUT / "proposals-r31-progress.json"
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Crop renderer inputs changed before publication.")
        try:
            state.update(status="publishing", error=None)
            gallery.write_review(checkpoint, state)
            index = gallery.OUT / "index.html"
            old_links = (re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>',
                                   index.read_text()) if index.exists() else [])
            gallery.publish(revision=REVISION, scenes=SCENES, page_name="crop-mounds.html", template=PAGE)
            new_link = '<p><a href="crop-mounds.html"><strong>New: lavender mounds and canola foliage</strong></a></p>'
            page = index.read_text()
            links = [link for link in dict.fromkeys([*old_links, new_link]) if link not in page]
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
