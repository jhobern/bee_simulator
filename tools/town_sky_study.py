#!/usr/bin/env python3
"""Revision 37: reuse the real courtyard backdrop inside both gateway apertures.

Integration handoff: entrance() replaces only r36's flat sky primitive with the
existing scene backdrop image, at its unchanged 800x450 screen-space placement.
Do not use Drawing's unrelated #sky gradient, rescale the image to the aperture,
or sample an average colour. Keep the aperture clip and subsequent artwork.
R36 city and r35 crops remain authoritative. The user mildly prefers the arch;
that is not an A/B vote. Rust integration is deliberately separate.
"""

import argparse
import fcntl
import json
from pathlib import Path
import re
import traceback
from unittest.mock import patch

import town_detail_study as previous

gallery, OUT = previous.gallery, previous.OUT
REVISION = 37
SCENES = previous.SCENES
EXTRA_PATHS = (Path(__file__), *previous.EXTRA_PATHS,
               *(OUT / "images" / f"{scene}-r36-{variant}.png"
                 for scene in SCENES for variant in (1, 2)))
PAGE_NAME = "town-sky.html"
ORIGINAL_ENTRANCE = previous.entrance


def entrance(d, style):
    backdrop = next(part for part in d.parts
                    if part.startswith('<image href="data:image/png;base64,'))
    start = len(d.parts)
    ORIGINAL_ENTRANCE(d, style)
    sky = '<rect x="80" y="125" width="95" height="180" fill="#8daec8"'
    matches = [i for i in range(start, len(d.parts)) if d.parts[i].startswith(sky)]
    if len(matches) != 1:
        raise ValueError("Expected exactly one r36 gateway sky primitive")
    # The existing aperture clips the same full-screen image used behind the wall.
    d.parts[matches[0]] = backdrop


def render(scene, variant):
    with patch.object(previous, "entrance", entrance):
        return previous.render(scene, variant)


PAGE = gallery.PAGE.replace("Natural shrubs and climbers", "Gateway sky — exact scene backdrop")
PAGE = PAGE.replace(
    "First new batch: seven scenes, each with the original and two 1600 x 900 proposals.\n"
    "Foliage grows from branching stems, with natural gaps and overlap rather than large solid backing blobs.\n"
    "Background vegetation is illustrative, not sampled from neighbouring map tiles yet.",
    "Revision 37 changes only the sky seen through the back-garden gateway: the same real backdrop "
    "at the same screen coordinates, not a separate blue fill or gradient. Both gate treatments, "
    "walls, plants, paving and flowerless state are unchanged. Each treatment has a before/after pair. "
    "The mild arch preference is noted, not saved as a vote.<br>"
    '<a href="town-details.html">Latest city and r36 courtyard details</a> · '
    '<a href="crop-blooms.html">Latest lavender and canola</a>.')
PAGE = PAGE.replace("repeat(3,minmax(0,1fr))", "repeat(2,minmax(0,1fr))")


def publish():
    from forage_gallery import build as build_gallery
    catalog, sections = [], []
    titles = {row[0]: row[1] for row in gallery.SCENES}
    for scene, labels in SCENES.items():
        images, cards = [], []
        for variant, label in enumerate(labels, 1):
            for revision in (36, 37):
                image = f"{scene}-r{revision}-{variant}"
                images.append(image)
                title = f"{'Earlier r36' if revision == 36 else 'Matched sky r37'}: {label}"
                detail = OUT / "images" / f"{image}-r37-sky.png"
                if not detail.exists():
                    with gallery.Image.open(OUT / "images" / f"{image}.png") as full:
                        temporary = detail.with_name(f".{detail.stem}.part.png")
                        full.crop((148, 246, 364, 614)).save(temporary)
                        temporary.replace(detail)
                cards.append(
                    f'<article data-image="{image}"><h3>{title}</h3>'
                    f'<a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
                    f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{title}"></a>'
                    f'<button class="pick" data-choice="{image}" disabled>Choose this version</button>'
                    '<details><summary>Gateway sky detail</summary>'
                    f'<a href="images/{detail.name}" target="_blank" rel="noopener">'
                    f'<img loading="lazy" src="images/{detail.name}" alt="{title} gateway"></a></details>'
                    f'{previous.plants.note_form(image)}</article>')
        set_id = f"r37-{scene}"
        catalog.append({"id": set_id, "scene_id": scene, "images": images})
        sections.append(
            f'<section id="{scene}" data-set="{set_id}"><h2>{titles[scene]}</h2>'
            f'<div class="cards">{"".join(cards)}</div><p>'
            '<button class="mix" data-choice="mix" disabled>Prefer a mix</button> '
            '<span class="choice-status" role="status">Loading saved choice...</span></p></section>')
    gallery.write_review(OUT / "proposals-r37.json", catalog)
    gallery.atomic_text(OUT / PAGE_NAME,
                        PAGE.replace("<!-- SECTIONS -->", "".join(sections))
                        .replace("/* SETS */", json.dumps(catalog)))
    index = OUT / "index.html"
    links = re.findall(r'<p><a href="[^"]+\.html"><strong>.*?</strong></a></p>', index.read_text())
    links.append('<p><a href="town-sky.html"><strong>New: gateway sky matched to the scene</strong></a></p>')
    build_gallery(render_images=False)
    content = index.read_text()
    gallery.atomic_text(index, content.replace("</header>",
                        "".join(link for link in dict.fromkeys(links) if link not in content) + "</header>", 1))


def build(render_only=False):
    gallery.build(render_only=True, revision=REVISION, scenes=SCENES, renderer=render,
                  extra_paths=EXTRA_PATHS, page_name=PAGE_NAME, template=PAGE)
    if render_only:
        return
    checkpoint = OUT / "proposals-r37-progress.json"
    with (gallery.ROOT / "target/forage-gallery/proposals-r37.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        state = json.loads(checkpoint.read_text())
        if state["source_digest"] != gallery.source_digest(EXTRA_PATHS):
            raise ValueError("Sky renderer sources changed before publication")
        try:
            state.update(status="publishing", error=None)
            gallery.write_review(checkpoint, state)
            publish()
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
