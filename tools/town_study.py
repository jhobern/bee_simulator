#!/usr/bin/env python3
"""Three high-density neighbourhood studies, separate from completed reviews."""

import cairosvg

from forage_gallery import Drawing, OUT, note_form
from blue_gum_study import corrected_tree


def building(d, x, y, width, height, wall, floors=3, shop=False):
    top = y - height
    d.path(f"M{x+width},{top} l18,-9 V{y-9} l-18,9Z", "#8b8878")
    d.rect(x, top, width, height, wall)
    d.path(f"M{x-3},{top} l{width+6},0 18,-9 {-width-6},0Z", "#626f6b")
    d.rect(x - 2, top, width + 4, 5, "#e2d6ba")
    columns = max(2, int(width / 34))
    for floor in range(floors):
        yy = top + 16 + floor * (height - 25) / floors
        if shop and floor == floors - 1:
            continue
        d.line(x + 2, yy + 24, x + width - 2, yy + 24, "#d7c6a7", 2)
        for column in range(columns):
            xx = x + (column + 0.5) * width / columns - 7
            d.rect(xx - 2, yy - 2, 18, 24, "#eaddbd")
            d.rect(xx, yy, 14, 20, "#536f72")
            d.line(xx + 7, yy, xx + 7, yy + 20, "#c8d8c6", 1)
            d.line(xx, yy + 8, xx + 14, yy + 8, "#c8d8c6", 1)
    if shop:
        d.rect(x + 7, y - 42, width - 14, 42, "#506d6b")
        for xx in (x + width * 0.35, x + width * 0.7):
            d.line(xx, y - 42, xx, y, "#e1cfab", 3)
        d.path(f"M{x+2},{y-46} h{width-4} l6,12 h{-width-8}Z", "#759b88")
        for i in range(0, int(width), 15):
            d.path(f"M{x+i},{y-46} h7 l3,12 h-7Z", "#e6d8b7")
    else:
        d.rect(x + width * 0.46, y - 31, 17, 31, "#5d7568")
        d.ellipse(x + width * 0.46 + 13, y - 14, 1, 1, "#dcc58c")
        d.rect(x + width * 0.46 - 3, y - 2, 23, 3, "#c4bea8")


def garden_bed(d, x, y, width, depth, flowers=True):
    d.rect(x, y, width, depth, "#465b39")
    d.path(f"M{x-3},{y} h{width+6} v4 h{-width-6}Z", "#b2a384")
    positions = sorted(
        [(d.rng.uniform(x + 4, x + width - 4), d.rng.uniform(y + 3, y + depth))
         for _ in range(max(14, int(width / 3)))],
        key=lambda p: p[1],
    )
    for i, (xx, yy) in enumerate(positions):
        height = d.rng.uniform(10, 24)
        tip = (xx + d.rng.uniform(-4, 4), yy - height)
        d.line(xx, yy, *tip, "#749251", 1.2)
        for t, angle in ((0.22, -55), (0.52, 60)):
            node = (xx + (tip[0] - xx) * t, yy - height * t)
            d.leaf(*node, 0.28, angle, "#91ac65" if i % 3 else "#597b45")
        if flowers:
            color = ("#e6b866", "#ddd1ee", "#f4e8cd", "#c9808e", "#98b9d6")[i % 5]
            d.flower(*tip, 2.4, color=color, petals=5)
    d.rect(x - 3, y + depth, width + 6, 7, "#ac9272")
    d.line(x - 3, y + depth, x + width + 3, y + depth, "#d4c09a", 2)


def bench(d, x, y):
    for dy in (0, 5, 10):
        d.line(x, y + dy, x + 46, y + dy, "#8f7155", 3)
    for dx in (5, 41):
        d.line(x + dx, y - 2, x + dx, y + 25, "#535f55", 2)
    d.line(x - 2, y + 16, x + 48, y + 16, "#aa8760", 5)


def scene(variant):
    d = Drawing(902 + variant)
    d.rect(0, 0, 800, 450, "url(#sky)")
    d.path("M0,177 Q120,133 255,172 T520,149 T800,159 V300 H0Z", "#92a89a")
    for i in range(15):
        x = i * 59 - 20
        d.rect(x, 181 - (i % 4) * 14, 54, 100 + (i % 4) * 14, "#a5b1a4")
        d.rect(x - 2, 177 - (i % 4) * 14, 58, 4, "#8a9c91")
    d.rect(0, 277, 800, 173, "#c2b89d")
    if variant == 1:
        # Two continuous frontages frame a planted residential street.
        for x, y, width, height, color in (
                (264, 278, 69, 100, "#c7af90"), (494, 278, 64, 105, "#acb7a2"),
                (154, 307, 105, 152, "#d4c39e"), (563, 310, 102, 155, "#bba690"),
                (8, 349, 133, 202, "#c1987c"), (673, 351, 121, 208, "#d2c6a4")):
            building(d, x, y, width, height, color)
        d.path("M348,278 H471 L615,450 H180Z", "#89948a")
        d.path("M332,278 H348 L180,450 H151Z", "#ded2b5")
        d.path("M471,278 H487 L645,450 H615Z", "#ded2b5")
        for x, y, scale in ((331, 303, 0.27), (518, 306, 0.29), (252, 362, 0.43), (582, 365, 0.43)):
            garden_bed(d, x - 20, y - 5, 39, 9, flowers=False)
            corrected_tree(d, "CherryBlossom", x, y, scale)
        garden_bed(d, 12, 388, 138, 31)
        garden_bed(d, 654, 389, 130, 30)
        bench(d, 694, 352)
    elif variant == 2:
        building(d, 179, 280, 412, 152, "#d8c7a4", floors=4)
        building(d, 3, 337, 162, 240, "#b3bfa6", floors=4)
        building(d, 634, 337, 151, 245, "#c6a58a", floors=4)
        for x in (9, 640):
            for y in (151, 204, 257):
                d.rect(x, y, 135, 7, "#ded2b7")
                for xx in range(x + 3, x + 136, 11):
                    d.line(xx, y - 14, xx, y, "#677e70", 1.4)
                d.line(x, y - 14, x + 135, y - 14, "#677e70", 2)
        d.path("M222,305 H572 L637,450 H149Z", "#77975a")
        garden_bed(d, 239, 308, 118, 18)
        garden_bed(d, 436, 310, 117, 18)
        corrected_tree(d, "AppleBlossom", 278, 340, 0.66)
        corrected_tree(d, "CherryBlossom", 519, 352, 0.72)
        bench(d, 368, 331)
        garden_bed(d, 179, 399, 167, 34)
        garden_bed(d, 449, 399, 161, 34)
        for i in range(38):
            x, y = d.rng.uniform(170, 624), d.rng.uniform(361, 394)
            d.tuft(x, y, 0.28)
    else:
        for x, width, height, color in ((0, 153, 149, "#c79b7d"), (157, 162, 185, "#d4c6a3"),
                                       (323, 146, 167, "#b7bfa6"), (473, 165, 200, "#bf9279"),
                                       (642, 153, 153, "#d3bd94")):
            building(d, x, 280, width, height, color, shop=True)
        d.path("M0,295 H800 V450 H0Z", "#c7bb9b")
        for y in (314, 343, 387, 439):
            d.line(0, y, 800, y, "#afa88d", 1)
        for x in range(-100, 950, 90):
            d.line(400 + (x - 400) * 0.5, 295, x, 450, "#afa88d", 1)
        garden_bed(d, 207, 350, 372, 60)
        corrected_tree(d, "Wattle", 306, 377, 0.73)
        corrected_tree(d, "CherryBlossom", 494, 389, 0.78)
        bench(d, 112, 346)
        bench(d, 636, 350)
        garden_bed(d, 18, 291, 87, 15)
        garden_bed(d, 690, 291, 84, 15)
        garden_bed(d, 24, 407, 114, 27)
        garden_bed(d, 662, 407, 113, 27)
    return d.finish()


def build(reuse_images=True):
    cards = []
    for variant, title, caption in (
            (1, "Planted terrace street", "Closely spaced homes, a narrow street and planted verges."),
            (2, "Apartment courtyard", "Four-storey housing around shared lawns, fruit trees and flower beds."),
            (3, "Mixed-use neighbourhood square", "Shops below apartments, with a planted public square and seating.")):
        image = f"HighDensityTown-r4-{variant}"
        path = OUT / "images" / f"{image}.png"
        if not reuse_images or not path.exists():
            cairosvg.svg2png(bytestring=scene(variant).encode(), write_to=str(path))
        cards.append(f'<article><h2>{title}</h2><p>{caption}</p>'
                     f'<a href="images/{image}.png" target="_blank" rel="noopener">'
                     f'<img src="images/{image}.png" width="800" height="450" alt="{title}"></a>'
                     f'<p><a href="images/{image}.png" target="_blank" rel="noopener">Open full-size image ↗</a></p>'
                     f'{note_form(image)}</article>')
    archive = OUT / "high-density-town-r3.html"
    if not archive.exists():
        archive.write_text((OUT / "high-density-town.html").read_text())
    (OUT / "high-density-town.html").write_text(PAGE.replace("<!-- CARDS -->", "".join(cards)))


PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>High-density town options</title>
<style>
*{box-sizing:border-box}body{margin:0;padding:28px;background:#f4f1e8;color:#243b32;font:16px/1.5 system-ui}
header,main{max-width:1700px;margin:auto}header p{max-width:1000px}a{color:#426e50}
h1{font:38px Georgia,serif}h2{font-size:21px}.cards{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:18px}
article{background:#fffcf4;border:1px solid #c9d1bf;border-radius:8px;overflow:hidden}
article h2,article p{margin:12px}img{display:block;width:100%;height:auto;cursor:zoom-in}
summary{cursor:pointer;font-weight:650}.fix-note{padding:12px;border-top:1px solid #d6dccd}
textarea{display:block;width:100%;font:inherit;padding:8px;margin:8px 0}
button{font:inherit;padding:8px;border:1px solid #bdc8b8;border-radius:5px;background:#e7eddf;cursor:pointer}
.note-status{display:block;font-size:12px;margin-top:7px}.fix-note[data-dirty=true] summary{color:#98642d}
@media(max-width:950px){.cards{grid-template-columns:1fr}body{padding:16px}}
</style></head><body><header><a href="/">← Completed scene review</a> ·
<a href="tree-improvements.html">Latest tree improvements</a><h1>Three high-density town options</h1>
<p>The three layouts you approved are retained. Tree foliage now wraps around the textured clump edges;
overlapping clumps have varied depth, shape and shading, with concealed inner branching retained.
These are not existing game screenshots. They are shown with flowering planting
to illustrate forage spaces; seasonal and neighbouring-tile behaviour is not implemented.
These can become complementary variations rather than one winning scene.</p>
<p><a href="high-density-town-r3.html">Earlier images and their saved notes</a></p>
<p>Your 35 completed reviews are unchanged. Notes here save separately for each image.</p>
<p id="status" role="status">Loading saved notes…</p></header><main class="cards"><!-- CARDS --></main>
<script src="notes.js"></script><script>
(async()=>{
  const status=document.querySelector("#status");
  try {
    const response=await fetch("/api/choices");
    if(!response.ok) throw new Error(await response.text());
    const review=await response.json();
    forageNotes.load(review.image_feedback || {});
    status.textContent="Ready. Click an image to inspect it full size; notes do not change your completed votes.";
  } catch(error) {status.textContent="Notes unavailable: "+error.message;}
})();
</script></body></html>
"""
