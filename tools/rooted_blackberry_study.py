#!/usr/bin/env python3
"""Revision 24: grounded blackberry canes, clear shoots and heavier blossom."""

import argparse
from pathlib import Path

import blackberry_leaf_study as previous
import bramble_ivy_study as botany
import forage_proposals as gallery
import light_bramble_ivy_study as layout
from forage_gallery import Drawing

REVISION = 24
SCENES = {
    "Blackberry": ("Rooted hedgerow in full bloom", "Rooted open brambles in full bloom"),
    "BlackberryFruit": ("Rooted fruiting hedgerow", "Rooted open berry bushes"),
}


def render(scene_id, variant):
    if scene_id not in SCENES or variant not in (1, 2):
        raise ValueError(f"Unsupported rooted blackberry proposal: {scene_id}/{variant}")
    d = Drawing(2030 + variant)
    gallery.backdrop(d, variant)
    layout.bramble_scene(d, variant, scene_id.endswith("Fruit"), fine_leaves=True,
                        grounded=True, heavy_bloom=True)
    return d.finish()


PAGE = previous.PAGE.replace("Blackberry: finer foliage", "Blackberry: rooted canes and fuller blossom")
PAGE = PAGE.replace(
    '<a href="bramble-ivy-light.html">Previous blackberry leaves and unchanged ivy (round 22)</a>',
    '<a href="blackberry-leaves.html">Previous blackberry round (23)</a> | '
    '<a href="bramble-ivy-light.html">Unchanged ivy (round 22)</a>')
PAGE = PAGE.replace(
    "Leaf clusters are smaller and twice as numerous, attached along the same shoots. "
    "Bush shapes, stems, flower and berry positions are unchanged from round 22; "
    "the aim is similar leaf cover with finer texture.",
    "The finer leaves and bush layout are unchanged. Stronger brown-green shoots make the "
    "outer foliage connections clearer; small grass tufts and irregular contact shading "
    "bury the cane bases in the ground. Flowering scenes now carry fuller, branching "
    "blossom clusters. Berry quantity and positions are unchanged.")
PAGE = PAGE.replace(
    "these concepts use a fixed, fairly heavy flowering display, "
    "not a calibrated low/medium/high setting. Original-game references were captured at 85% patch "
    "density; that is not an 85% flower-cover measurement. Flower abundance has not been changed "
    "in this leaf comparison. Fruiting scenes retain berries instead of flowers.",
    "round 23 was closer to a light-to-medium visible bloom, despite its earlier description. "
    "This round adds irregular clusters of three or four flowers at the existing flowering sites "
    "for a visibly heavier display. These are still concept renders, not calibrated game "
    "low/medium/high settings. Fruiting scenes retain the previous berry quantity.")


def build(render_only=False):
    gallery.build(render_only, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=(Path(botany.__file__), Path(layout.__file__),
                               Path(previous.__file__), Path(__file__)),
                  page_name="rooted-blackberry.html", template=PAGE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--render-only", action="store_true")
    args = parser.parse_args()
    build(args.render_only)
