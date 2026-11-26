#!/usr/bin/env python3
"""Revision 23: smaller, more numerous blackberry leaves at similar cover."""

import argparse
from pathlib import Path

import bramble_ivy_study as botany
import forage_proposals as gallery
import light_bramble_ivy_study as previous
from forage_gallery import Drawing

REVISION = 23
SCENES = {
    "Blackberry": ("Hedgerow with finer foliage", "Open brambles with finer foliage"),
    "BlackberryFruit": ("Fruiting hedge with finer foliage", "Open berry bushes with finer foliage"),
}


def render(scene_id, variant):
    if scene_id not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported blackberry leaf proposal: {scene_id}/{variant}")
    d = Drawing(2030 + variant)
    gallery.backdrop(d, variant)
    previous.bramble_scene(d, variant, scene_id.endswith("Fruit"), fine_leaves=True)
    return d.finish()


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Blackberry: finer foliage")
PAGE = PAGE.replace("First new batch: seven scenes, each with the original and two 1600 x 900 proposals.",
                    "Flowering and fruiting blackberry, each with the original and two new 1600 x 900 proposals.")
PAGE = PAGE.replace("Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.",
                    "Leaf clusters are smaller and twice as numerous, attached along the same shoots. "
                    "Bush shapes, stems, flower and berry positions are unchanged from round 22; "
                    "the aim is similar leaf cover with finer texture.")
PAGE = PAGE.replace('<h1>Blackberry: finer foliage</h1>',
                    '<h1>Blackberry: finer foliage</h1>'
                    '<p><a href="bramble-ivy-light.html">Previous blackberry leaves and unchanged ivy (round 22)</a> | '
                    '<a href="shrub-proposals.html">Other unchanged shrubs</a>.</p>'
                    '<p><strong>Flower quantity:</strong> these concepts use a fixed, fairly heavy flowering display, '
                    'not a calibrated low/medium/high setting. Original-game references were captured at 85% patch '
                    'density; that is not an 85% flower-cover measurement. Flower abundance has not been changed '
                    'in this leaf comparison. Fruiting scenes retain berries instead of flowers.</p>')


def build(render_only=False):
    gallery.build(render_only, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=(Path(botany.__file__), Path(previous.__file__), Path(__file__)),
                  page_name="blackberry-leaves.html", template=PAGE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render-only", action="store_true")
    args = parser.parse_args()
    build(args.render_only)
