#!/usr/bin/env python3
"""Build an offline art-direction gallery, without changing game artwork.

First: cargo test --no-default-features --features gui --lib export_forage_gallery -- --ignored
Then:  python3 tools/forage_gallery.py
Requires Pillow and CairoSVG. Originals are rendered by src/gui/forage/gallery.rs.
"""

import html
import json
import math
from pathlib import Path
import random
import re
import tempfile
import os

import cairosvg
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs" / "forage-gallery"
TAU = math.tau
TREE_SPECIES = {
    "Leatherwood", "BlueGum", "Wattle", "AppleBlossom", "CherryBlossom",
    "WhiteGum", "BlackGum", "Stringybark", "Banksia",
}
REVISED_TREES = TREE_SPECIES | {
    "BareForest", "BareTown", "TownAppleBlossom", "TownCherryBlossom", "Ivy", "IvyFruit",
}
WOODLAND_TREES = TREE_SPECIES - {"AppleBlossom", "CherryBlossom"}
SHARED_TREE_FEEDBACK = [
    "Keep the original canopy's layered, irregular foliage masses and visible depth; no flat green ovals.",
    "Attach leaves and flowers to the same branching structure; no independent canopy scatter.",
    "Keep the textured crowns, but replace fully exposed star-shaped branch fans with branching shoots whose inner sections are hidden by foliage.",
    "Use slightly smaller leaves and more clusters of each tree's species-specific foliage across the textured crown.",
    "Let species-specific foliage define every clump's edges, with textured masses behind it; vary canopy depth, overlap and shading instead of placing every clump in one plane.",
    "Use natural bark patches, not straight parallel vertical stripes.",
    "Pending fix: vary bark markings and peeling patches per tree in shape, position and extent, following trunk contours; no identical stamped-on marks.",
    "Pending fix: blend every tree's trunk base into the ground instead of ending it in a rounded cap near the ground.",
    "Background trees must stay solid: wash out their colours, not their opacity.",
]
GARDEN_SCENES = {"BareTown", "CottageGarden", "TownAppleBlossom", "TownCherryBlossom"}
SHARED_GARDEN_FEEDBACK = [
    "Use rectangular beds, grouped pots, or boundary-side planting with a freeform curved exposed edge; avoid oval garden islands.",
    "All three high-density town layouts are approved; preserve their buildings, gardens and composition while improving tree foliage.",
]

# id, title, current limitation, proposal A, proposal B, botanical direction
SCENES = [
    ("Leatherwood", "Leatherwood", "The generic rounded canopy loses the rainforest character.",
     "Rainforest opening", "Creekside flowering bough",
     "Small, paired glossy leaves; white four-petalled flowers; moss, ferns and layered wet forest."),
    ("WhiteClover", "White clover", "Flowers sit on grass-like tufts rather than a creeping clover mat.",
     "Clover-rich pasture", "Low view into a clover bank",
     "Three rounded leaflets with pale chevrons, creeping growth and rounded white flower heads."),
    ("BlueGum", "Blue gum", "The same round canopy used by orchard trees hides the gum's structure.",
     "Open blue-gum woodland", "Peeling trunk and hanging boughs",
     "Tall pale peeling trunks, blue-green hanging lanceolate adult leaves and creamy stamen brushes."),
    ("Blackberry", "Blackberry", "The isolated arches need a believable thicket, leaf groups and habitat.",
     "Arching bramble along a fence", "Bramble spilling into a ditch",
     "Rooted arching thorny canes, serrated compound leaves and white-to-pale-pink five-petalled flowers."),
    ("Wattle", "Wattle", "A gum-shaped canopy with yellow dots does not read as wattle.",
     "Silver-wattle grove", "Feathery flowering sprays",
     "Use silver wattle (Acacia dealbata) as the representative: finely divided blue-grey foliage and golden puffball sprays."),
    ("Wildflower", "Mixed wildflowers", "Uniform yellow flowers on identical tufts feel planted, not wild.",
     "Layered native meadow", "Wildflower verge and winding track",
     "Separate drifts of daisies, blue flax-like flowers and small purple blooms; varied heights and open grass between."),
    ("AppleBlossom", "Apple blossom", "The universal tree silhouette does not suggest a tended orchard.",
     "Old Huon orchard", "Blossom-lined orchard lane",
     "Low spreading scaffold branches, fresh oval leaves and white flowers opening from pink buds."),
    ("CherryBlossom", "Cherry blossom", "Changing blossom colour alone does not distinguish cherry from apple.",
     "Upright cherry orchard", "Spring canopy over a grassy lane",
     "Upright branching, reddish bark with horizontal lenticels, pale pink-to-white blossom clusters and sparse spring leaves."),
    ("Lavender", "Lavender", "Small generic spikes do not form rounded bushes or convincing field rows.",
     "Sweeping lavender rows", "Close lavender mounds beside a path",
     "Rounded silver-green woody mounds, narrow foliage and many upright purple flower spikes."),
    ("Poppy", "Opium poppy", "Tiny cups on grass-like stems miss the scale and foliage of the crop.",
     "Pale-mauve Midlands crop", "Field edge with cups and seed heads",
     "Papaver somniferum: broad glaucous leaves, pale pink/mauve cups with dark basal marks; not red corn poppies."),
    ("Tulip", "Tulips", "The flowers look too small and the rows lack strong planted colour bands.",
     "Table Cape colour bands", "Eye-level tulip rows",
     "Upright cups on single stems, broad strap leaves and distinct cultivar-colour bands."),
    ("TeaTree", "Tea-tree", "An open generic shrub does not convey fine-leaved, blossom-covered scrub.",
     "Tea-tree along a wet bank", "White-flowered heath thicket",
     "Leptospermum-like fine narrow foliage, twiggy branching and small white five-petalled flowers with dark centres."),
    ("WhiteGum", "White gum", "Its slightly different tint is doing almost all the identification work.",
     "Manna gums over pasture", "Ribbon bark and drooping crown",
     "Eucalyptus viminalis: pale smooth upper trunks, hanging bark ribbons and long narrow pendant leaves."),
    ("BlackGum", "Black gum", "The canopy does not show a swamp gum or its lowland setting.",
     "Swamp gums on a damp flat", "Low branching gum beside a wet swale",
     "Eucalyptus ovata: dark rough lower bark, broader green leaves, a spreading crown and damp sedgy ground."),
    ("Stringybark", "Stringybark", "The shared trunk and crown miss a tall, rough-barked wet-forest tree.",
     "Tall wet-forest stand", "Stringy bark above a fern floor",
     "Eucalyptus obliqua: deeply fibrous brown bark, tall straight trunks, asymmetrical lanceolate leaves and high crowns."),
    ("Bursaria", "Prickly box", "Sparse branches need recognisable white terminal sprays and dry-country context.",
     "Christmas bush on a dry slope", "Airy sprays beside an old fence",
     "Fine thorny branchwork, small leaves and loose terminal panicles of creamy star flowers, not round flower balls."),
    ("Banksia", "Silver banksia", "Yellow puffballs on a generic tree are not banksia flower spikes.",
     "Wind-shaped coastal banksias", "Golden brushes and silver-backed leaves",
     "Banksia marginata: upright cylindrical brushes, narrow toothed leaves with pale undersides, and irregular woody branching."),
    ("Gorse", "Gorse", "A mound needs sharper spines and recognisable pea flowers rather than yellow dots.",
     "Spiny roadside hedge", "Golden gorse on a rocky bank",
     "Dense angular green spines and vivid yellow pea flowers on woody stems; keep the interior dark."),
    ("Flatweed", "Flatweed", "Flowers on generic grass tufts hide the plant's basal rosette and bare stems.",
     "Flatweed in rough pasture", "Rosettes along a gravel verge",
     "Low lobed basal leaves and tall, mostly leafless branching stalks ending in yellow dandelion-like heads."),
    ("Canola", "Canola", "Short uniform plants do not convey a tall yellow crop or branched racemes.",
     "Broad yellow paddock", "Standing among canola stalks",
     "Tall blue-green branching stems; many small four-petalled yellow flowers above a dense leafy crop."),
    ("Ivy", "Ivy", "Separate dead supports read as random logs rather than one established climbing plant.",
     "Ivy over a warm stone wall", "Ivy climbing a living tree",
     "Lobed juvenile leaves below; oval adult leaves and green-yellow spherical umbels on sunlit upper shoots."),
    ("CottageGarden", "Cottage garden", "Grey town ground and small bed plants overwhelm the garden's warmth.",
     "Weatherboard cottage and lush borders", "Sunny brick courtyard garden",
     "Green lawn or warm paving, deep planted beds, distinct flower forms, and a house that supports rather than dominates the scene."),
    ("BareGrass", "Grassland / no flower patch", "Uniform scattered blades give little local character.",
     "Tussock pasture with a timber fence", "Grazed paddock and shaded verge",
     "No invented forage flowers: vary grass height, dry seed stems and patches of exposed warm earth."),
    ("BareMeadow", "Meadow / no flower patch", "The same grass treatment makes open habitats hard to distinguish.",
     "Unmown meadow layers", "Damp grassy swale",
     "Keep this flowerless; taller mixed grasses, seed heads and irregular patches establish depth."),
    ("BareForest", "Forest / no flower patch", "Generic round trees miss a convincing forest floor and canopy.",
     "Ferny wet-forest opening", "Open dry-gum woodland",
     "Two habitat directions, not extra forage: layered trunks, natural canopy gaps and a readable understorey."),
    ("BareHill", "Hill / no flower patch", "A plain meadow does not explain why this tile is a hill.",
     "Dolerite outcrop and tussocks", "Exposed grassy ridgeline",
     "Visible slope, angular rock, stunted vegetation and a long view; no added flower resource."),
    ("BareTown", "Town / no flower patch", "Broad neutral ground makes a residential scene feel grey and empty.",
     "Leafy front yard", "Warm paved courtyard",
     "Give non-forage areas lawn, hedges, pots and warm materials; avoid presenting decorative beds as an active resource."),
    ("BareMoor", "Moorland / no flower patch", "A meadow fallback hides the moor's wiry tussocks and wet dark ground.",
     "Buttongrass plain", "Peaty drainage through low heath",
     "Amber-green wiry tussocks, peaty hollows, low heath and exposed distant ridges; no showy forage flowers."),
    ("WaterNear", "Water / accessible shore", "Repeated lily pads and rocks make every watering place feel interchangeable.",
     "Tea-tree creek and wet pebbles", "Farm-dam shallows and sedges",
     "Give bees safe damp stone or muddy-margin landing spots; local bank vegetation rather than obligatory lily pads."),
    ("WaterDistant", "Water / distant shore", "Water has little sense of the land beyond its generic ridges.",
     "Lake with a wooded far shore", "Broad estuary and distant pasture",
     "Only distant vegetation across open water: no foreground banks or bee landing spots on an offshore tile."),
    ("WaterOpen", "Water / no visible shore", "The same fine horizontal lines offer little water character.",
     "Soft open-water swell", "Wind-streaked blue water",
     "An uninterrupted horizon and coherent wave/glint scale. No trees, land, lily pads or water-forager perches."),
    ("TownAppleBlossom", "Town / apple trees", "A generic tree in the garden needs to read as a real garden apple.",
     "Old apple tree in a cottage garden", "Espalier apples in a courtyard",
     "Retain the town setting but give its actual forage the lead: spreading apple branches or trained horizontal espaliers."),
    ("TownCherryBlossom", "Town / cherry trees", "The garden's shared round tree shape loses cherry's spring character.",
     "Cherry over a front garden", "Blossoming cherry by a courtyard wall",
     "A pale spring blossom canopy with reddish scaffold branches; colour-rich ground planting, not a grey field."),
    ("BlackberryFruit", "Blackberry / fruiting", "The seasonal fruit needs a readable cane-and-leaf setting.",
     "Ripe berries in a fence-line tangle", "Berry-laden canes over a ditch",
     "Clusters of recognisable black drupelets with some red unripe berries; no blossoms or bees feeding on fruit."),
    ("IvyFruit", "Ivy / fruiting", "Fruit on the dead-support composition still reads as disconnected furniture.",
     "Winter ivy berries over stone", "Berry umbels on a living trunk",
     "Blue-black berries in upper adult foliage; lobed juvenile leaves below. No simultaneous flowers or fruit-foraging bees."),
]


class Drawing:
    def __init__(self, seed):
        self.rng = random.Random(seed)
        self.parts = [
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 450">',
            '<defs><linearGradient id="sky" x2="0" y2="1">'
            '<stop stop-color="#94bec8"/><stop offset="1" stop-color="#eef0d1"/></linearGradient>'
            '<linearGradient id="land" x2="0" y2="1">'
            '<stop stop-color="#9eae73"/><stop offset="1" stop-color="#3d5b3c"/></linearGradient>'
            '<linearGradient id="water" x2="0" y2="1">'
            '<stop stop-color="#b0d0ca"/><stop offset="1" stop-color="#326c7a"/></linearGradient>'
            '</defs>',
        ]

    def add(self, text):
        self.parts.append(text)

    def path(self, d, fill="none", stroke="none", width=1, opacity=1):
        self.add(f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{width:.2f}" '
                 f'opacity="{opacity}" stroke-linecap="round" stroke-linejoin="round"/>')

    def ellipse(self, x, y, rx, ry, color, angle=0, opacity=1):
        self.add(f'<ellipse cx="{x:.2f}" cy="{y:.2f}" rx="{rx:.2f}" ry="{ry:.2f}" '
                 f'fill="{color}" transform="rotate({angle:.1f} {x:.2f} {y:.2f})" opacity="{opacity}"/>')

    def line(self, x, y, xx, yy, color, width=1, opacity=1):
        self.path(f'M{x:.2f},{y:.2f} L{xx:.2f},{yy:.2f}', stroke=color, width=width, opacity=opacity)

    def rect(self, x, y, w, h, color):
        self.add(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{color}"/>')

    def group(self, x=0, y=0, scale=1, opacity=1):
        self.add(f'<g transform="translate({x} {y}) scale({scale})" opacity="{opacity}">')

    def end(self):
        self.add("</g>")

    def leaf(self, x, y, size, angle, color, kind="oval"):
        self.group(x, y, size)
        self.add(f'<g transform="rotate({angle})">')
        if kind == "ivy":
            self.path("M0,0 L-4,-3 -10,-5 -5,-8 -7,-14 -2,-12 0,-21 4,-13 10,-15 8,-8 13,-4 5,-3 Z", color)
        elif kind == "tooth":
            self.path("M0,0 L-4,-4 -7,-5 -5,-8 -8,-10 -5,-12 -7,-15 -3,-17 0,-23 "
                      "3,-17 7,-15 5,-12 8,-10 5,-8 7,-5 4,-4 Z", color)
        elif kind == "gum":
            self.path("M0,0 Q-7,-19 5,-36 Q-1,-13 0,0", color)
        elif kind == "banksia":
            self.path("M0,0 L-3,-5 -5,-7 -3,-9 -5,-12 -3,-14 -5,-17 -3,-19 "
                      "-4,-22 0,-29 4,-22 3,-19 5,-17 3,-14 5,-12 3,-9 5,-7 3,-5 Z", color)
        elif kind == "orchard":
            self.path("M0,0 Q-6,-3 -7,-10 L-6,-11 -7,-13 -5,-14 -5.5,-16 "
                      "-3.5,-17 -3,-19 0,-24 3,-19 3.5,-17 5.5,-16 5,-14 "
                      "7,-13 6,-11 7,-10 Q6,-3 0,0Z", color)
        else:
            self.path("M0,0 Q-12,-12 0,-24 Q12,-12 0,0", color)
        self.line(0, 0, 0, -17, "#c9d1a0", 0.55, 0.48)
        self.end()
        self.end()

    def flower(self, x, y, r, kind="star", color="#fff6df", petals=5):
        if kind in ("puff", "clover", "umbel", "berry"):
            for n in range(11):
                a = n * 2.4
                d = r * math.sqrt(n / 11) * 0.76
                xx, yy = x + math.cos(a) * d, y + math.sin(a) * d
                if kind == "umbel":
                    self.line(x, y + r * 0.7, xx, yy, "#9b9e52", r * 0.13)
                c = color if n % 3 else {"puff": "#ffe68a", "berry": "#655b76",
                                        "umbel": "#d7d894", "clover": "#d9c6ba"}[kind]
                self.ellipse(xx, yy, r * 0.28, r * 0.28, c)
            return
        if kind in ("spike", "brush"):
            self.line(x, y + r * 2, x, y - r * 2, "#667b4e", r * 0.28)
            for row in range(9):
                yy = y - r * 1.9 + row * r * 0.43
                if kind == "brush":
                    self.line(x - r * 0.75, yy, x + r * 0.75, yy - r * 0.15, color, r * 0.29)
                    self.ellipse(x - r * 0.6, yy - r * 0.1, r * 0.2, r * 0.12, "#fff1ad")
                else:
                    for side in [-1, 1]:
                        self.ellipse(x + side * r * 0.3, yy, r * 0.45, r * 0.28,
                                     color if row % 2 else "#c5a0dc", side * 25)
            return
        if kind == "filament":
            self.ellipse(x, y + r * 0.45, r * 0.45, r * 0.3, "#9e9370")
            for n in range(17):
                a = n / 17 * TAU
                xx, yy = x + math.cos(a) * r, y + math.sin(a) * r * 0.8
                self.line(x, y + r * 0.3, xx, yy, color, max(0.5, r * 0.11))
                self.ellipse(xx, yy, r * 0.11, r * 0.11, "#fffbd8")
            return
        if kind in ("cup", "poppy", "pea"):
            self.ellipse(x, y, r * 0.95, r * 0.72, color)
            if kind == "pea":
                self.ellipse(x, y - r * 0.55, r * 0.65, r * 0.8, "#ffdf54")
                self.ellipse(x + r * 0.35, y + r * 0.4, r * 0.45, r * 0.3, "#d29a21")
            else:
                for dx in [-0.5, 0, 0.5]:
                    self.ellipse(x + dx * r, y + r * 0.1, r * 0.48, r * 0.9, color, dx * 22)
                self.path(f'M{x-r*.45},{y-r*.1} Q{x},{y+r} {x+r*.45},{y-r*.15}',
                          stroke="#ffffff", width=r * 0.08, opacity=0.45)
                if kind == "poppy":
                    self.ellipse(x, y - r * 0.25, r * 0.42, r * 0.23, "#59394f")
                    self.ellipse(x, y - r * 0.28, r * 0.18, r * 0.14, "#ccd29c")
            return
        for n in range(petals):
            a = n / petals * TAU
            self.ellipse(x + math.cos(a) * r * 0.53, y + math.sin(a) * r * 0.53,
                         r * 0.52, r * 0.32, color, math.degrees(a))
        self.ellipse(x, y, r * 0.23, r * 0.23, "#d8ae55")

    def frond(self, x, y, length, angle, color="#7d9e8a"):
        self.group(x, y)
        self.add(f'<g transform="rotate({angle})">')
        self.line(0, 0, 0, -length, color, 1)
        for i in range(1, 10):
            yy = -length * i / 10
            spread = length * 0.23 * math.sin(i / 11 * math.pi)
            for side in [-1, 1]:
                self.line(0, yy, spread * side, yy - length * 0.13, color, 0.8)
                for j in range(1, 7):
                    xx = spread * side * j / 7
                    yyy = yy - length * 0.13 * j / 7
                    self.ellipse(xx, yyy - 1.5, length * 0.032, length * 0.012, color, 60 * side)
                    self.ellipse(xx, yyy + 1.5, length * 0.032, length * 0.012, color, 60 * side)
        self.end()
        self.end()

    def tuft(self, x, y, s=1, dry=False):
        for _ in range(9):
            dx = self.rng.uniform(-16, 16) * s
            h = self.rng.uniform(15, 35) * s
            color = self.rng.choice(["#758349", "#a5a365", "#485e3b"] if not dry
                                    else ["#a69a61", "#c0ae76", "#7b814f"])
            self.path(f'M{x:.1f},{y:.1f} Q{x+dx*.3:.1f},{y-h:.1f} {x+dx:.1f},{y-h*.8:.1f}',
                      stroke=color, width=1.2 * s)

    def finish(self):
        return "".join(self.parts) + "</svg>"


def backdrop(d, variant, water=False, bare=False):
    d.rect(0, 0, 800, 450, "url(#sky)")
    d.ellipse(620, 68, 32, 32, "#f7efd0", opacity=0.72)
    for x, y, w in [(100, 70, 90), (345, 43, 75), (705, 130, 85)]:
        d.ellipse(x, y, w, 9, "#f8f4df", opacity=0.32)
    d.path("M0,231 Q90,152 180,203 T340,199 Q460,142 590,198 T800,180 L800,310 H0Z", "#96b2a5")
    d.path("M0,245 Q150,189 265,233 T470,218 Q625,184 800,224 L800,340 H0Z", "#819a83")
    d.rect(0, 258, 800, 192, "url(#water)" if water else "url(#land)")
    if not water:
        d.path("M0,304 Q180,247 390,295 T800,284 L800,344 Q570,308 350,331 T0,348Z",
               "#bcc08a", opacity=0.23)
        for _ in range(100):
            y = d.rng.uniform(276, 450)
            d.tuft(d.rng.uniform(0, 800), y, (y - 240) / 290, bare)
    # Illustrative neighbour patches, deliberately subordinate to the subject.
    neighbours(d, variant)


def neighbours(d, variant):
    if variant == 1:
        # A recognisable pale-trunk gum patch at left, not a clone of the subject.
        for x, h in [(14, 70), (55, 89), (93, 64), (127, 74)]:
            d.line(x, 269, x - 5, 269 - h, "#a5af9a", 4)
            for dx, dy in [(-15, 5), (6, -8), (20, 14)]:
                d.ellipse(x + dx, 260 - h + dy, 24, 12, "#638777", -15, 0.62)
        for y in [256, 262, 269]:
            d.path(f"M600,{y} Q700,{y-5} 800,{y+2}", stroke="#cbc476", width=3, opacity=0.65)
    else:
        # A softer wattle boundary opposite a distant orchard.
        for x in [42, 85, 119]:
            d.line(x, 269, x + 2, 219, "#8d977b", 3)
            for dx, dy in [(-11, 0), (10, 6), (0, -8)]:
                d.ellipse(x + dx, 221 + dy, 19, 14, "#929f64")
                for j in range(5):
                    d.ellipse(x + dx + j * 5 - 10, 218 + dy + j % 2 * 4, 2, 2, "#d4c775")
        for x in [667, 710, 752, 793]:
            d.line(x, 270, x, 246, "#9c9277", 2)
            d.ellipse(x, 244, 16, 12, "#a1ad85")


def fence(d, y=312, stone=False):
    if stone:
        d.path(f"M0,{y} Q380,{y-28} 800,{y-9} L800,{y+61} H0Z", "#98947b")
        for row in range(4):
            yy = y + row * 15
            for i in range(15):
                x = i * 63 + (row % 2) * 28 - 35
                d.path(f"M{x},{yy} l53,-2 5,12 -55,2Z",
                       d.rng.choice(["#b4ae8e", "#bdb599", "#a09f83"]), "#85866e", 1)
    else:
        for yy in [y - 30, y - 13]:
            d.line(0, yy, 800, yy - 18, "#8c7e5b", 4)
        for x in range(10, 820, 84):
            d.path(f"M{x},{y+6} l-3,-61 9,-3 3,61Z", "#776d52")


def tree(d, species, x, y, scale=1, close=False, flowers=True):
    d.group(x, y, scale)
    gum = species in ("BlueGum", "WhiteGum", "BlackGum", "Stringybark", "BareForest")
    orchard = species in ("AppleBlossom", "CherryBlossom")
    wattle = species == "Wattle"
    banksia = species == "Banksia"
    leather = species == "Leatherwood"
    trunk = {"BlueGum": "#d7d4b5", "WhiteGum": "#ded6bb", "BlackGum": "#6d6954",
             "Stringybark": "#7b624b", "CherryBlossom": "#8c6555", "Wattle": "#84816a"}.get(species, "#857359")
    height = 208 if gum else 135 if orchard else 155
    d.ellipse(0, 3, 99, 12, "#253e35", opacity=0.2)
    d.path(f"M-14,0 Q-4,-65 -13,-{height} L-3,-{height+13} Q12,-75 17,0Z", trunk)
    for i in range(7):
        xx = -11 + i * 3.7
        d.path(f"M{xx},0 Q{xx+5},-60 {xx-2},-{height-10}",
               stroke="#544f40" if species in ("Stringybark", "BlackGum") else "#a1967a",
               width=1.4, opacity=0.55)
    if species in ("BlueGum", "WhiteGum"):
        for xx in [-12, 8, 15]:
            d.path(f"M{xx},-170 q-15,30 -3,52 t-2,35", stroke="#a78d6e", width=3)
    if species == "CherryBlossom":
        for yy in range(-130, -5, 13):
            d.line(-9, yy, 4, yy - 2, "#d0a58b", 1.5)
    clusters = [(-89, -height + 5), (-43, -height - 39), (11, -height - 65),
                (64, -height - 31), (105, -height + 17), (20, -height + 12)]
    if species == "CherryBlossom":
        clusters = [(xx * 0.7, yy - abs(xx) * 0.35) for xx, yy in clusters]
    for idx, (cx, cy) in enumerate(clusters):
        d.path(f"M0,-{height*.55:.1f} Q{cx*.4:.1f},{cy+40:.1f} {cx},{cy}",
               stroke=trunk, width=7 if gum else 5)
        if wattle:
            for _ in range(13):
                xx, yy = cx + d.rng.uniform(-30, 30), cy + d.rng.uniform(-18, 24)
                d.line(cx, cy + 18, xx, yy, "#7f8762", 0.9)
                d.frond(xx, yy + 20, d.rng.uniform(24, 47), d.rng.uniform(-80, 80),
                        d.rng.choice(["#719d8b", "#96b3a0", "#648c7b"]))
            if flowers:
                for _ in range(32):
                    xx, yy = cx + d.rng.uniform(-34, 34), cy + d.rng.uniform(-30, 8)
                    d.line(cx, cy + 14, xx, yy, "#a29a5a", 0.65)
                    d.flower(xx, yy, d.rng.uniform(2.8, 4.4), "puff", "#edc43b")
            continue
        if not orchard and not banksia:
            d.ellipse(cx, cy + 4, 34 if gum else 43, 17 if gum else 25,
                      "#476657" if gum else "#365d45", -10, 0.72)
        count = 38 if leather else 26 if gum else 21
        for _ in range(count):
            xx, yy = cx + d.rng.uniform(-39, 39), cy + d.rng.uniform(-26, 25)
            color = d.rng.choice(["#5d8270", "#86a28b", "#a0b39b"] if gum
                                else ["#426b48", "#618653", "#85a46a"])
            if species == "BlueGum":
                color = d.rng.choice(["#739b95", "#91b2a6", "#517c76"])
            size = d.rng.uniform(0.7, 1.25)
            if gum:
                d.leaf(xx, yy, size * (0.75 if species == "BlackGum" else 1),
                       d.rng.uniform(120, 225), color, "oval" if species == "BlackGum" else "gum")
            elif banksia:
                d.leaf(xx, yy, size, d.rng.uniform(-100, 100),
                       "#c6c9a4" if idx % 2 else color, "banksia")
            elif leather:
                d.line(xx, yy, xx + 4, yy - 20, "#a7a27e", 0.7)
                d.leaf(xx, yy, size * 0.52, -48, color)
                d.leaf(xx + 3, yy - 7, size * 0.52, 48, color)
            elif species != "CherryBlossom" or d.rng.random() < 0.25:
                d.leaf(xx, yy, size * 0.75, d.rng.uniform(-90, 90), color, "tooth")
        if flowers:
            for _ in range(3 if banksia else 11 if orchard else 7):
                xx, yy = cx + d.rng.uniform(-32, 32), cy + d.rng.uniform(-28, 13)
                if banksia:
                    d.flower(xx, yy, 5.8, "brush", "#d9b951")
                elif gum:
                    for off in [-3, 3]:
                        d.flower(xx + off, yy + off * 0.3, 3.7, "filament")
                else:
                    d.flower(xx, yy, 4.8 if orchard else 4.0, color="#f9e1db" if orchard else "#fff6df",
                             petals=4 if leather else 5)
                    if orchard:
                        d.ellipse(xx + 4, yy + 6, 1.8, 2.2, "#d79b9b")
    if close and leather:
        for xx in [-100, -40, 60, 110]:
            for a in [-50, -15, 25, 65]:
                d.frond(xx, 15, 44, a, "#608052")
    d.end()


def tree_scene(d, species, v, draw_tree=tree):
    backdrop(d, v)
    if species in ("AppleBlossom", "CherryBlossom"):
        d.path("M350,270 L388,270 590,450 193,450Z", "#b5b18a")
        for s, yy, xs in [(0.24, 281, [278, 490]), (0.43, 307, [207, 560]), (0.75, 360, [105, 678])]:
            for xx in xs:
                draw_tree(d, species, xx, yy, s)
        if v == 2:
            draw_tree(d, species, 105, 432, 1.55)
            draw_tree(d, species, 750, 435, 1.25)
        else:
            draw_tree(d, species, 268, 408, 1.22)
    else:
        if species in ("Leatherwood", "BlackGum"):
            d.path("M516,268 Q350,310 506,360 T476,450 L686,450 Q473,337 550,267Z",
                   "#759e98", opacity=0.8)
        for xx, yy, s in [(115, 286, 0.52), (669, 299, 0.62)]:
            draw_tree(d, species, xx, yy, s)
        if v == 1:
            draw_tree(d, species, 310, 390, 1.12, True)
            draw_tree(d, species, 585, 371, 0.87, True)
        else:
            draw_tree(d, species, 450, 447, 1.65, True)
        if species == "Banksia":
            for x, y in [(90, 366), (661, 391), (740, 419)]:
                rock(d, x, y, 32)


def rock(d, x, y, size):
    d.path(f"M{x-size},{y} l{size*.2},-{size*.55} {size*.7},-{size*.25} "
           f"{size*.85},{size*.5} {size*.12},{size*.3}Z", "#989987")
    d.path(f"M{x-size*.8},{y-size*.55} l{size*.7},-{size*.25} {size*.22},{size*.8}Z", "#bab79b")


def shrub_scene(d, species, v, fruit=False, draw_tree=tree):
    backdrop(d, v)
    if species == "Ivy":
        ivy(d, v, fruit, draw_tree)
        return
    if v == 1:
        fence(d)
    else:
        d.path("M493,263 Q350,320 510,370 T468,450 L668,450 Q527,356 542,267Z", "#738e77")
        for xx, yy in [(630, 368), (710, 408)]:
            rock(d, xx, yy, 29)
    if species == "Blackberry":
        bramble(d, v, fruit)
        return
    for x, y, s in [(124, 317, 0.55), (618, 317, 0.55), (260, 397, 1.0),
                    (537, 407, 1.05 if v == 1 else 1.38)]:
        d.group(x, y, s)
        if species in ("Gorse", "TeaTree"):
            for _ in range(38):
                xx = d.rng.uniform(-77, 77)
                yy = -d.rng.uniform(25, 135)
                d.ellipse(xx, yy, d.rng.uniform(15, 27), d.rng.uniform(18, 30),
                          d.rng.choice(["#405c3b", "#49663e", "#587448"]), opacity=0.82)
        for branch in range(21):
            xx = d.rng.uniform(-104, 104)
            yy = -d.rng.uniform(75, 182)
            d.path(f"M0,0 Q{xx*.4},-75 {xx},{yy}", stroke="#646344", width=2.3)
            for j in range(9):
                f = j / 9
                px = xx * f + d.rng.uniform(-13, 13)
                py = yy * f
                if species == "Gorse":
                    for side in [-1, 1]:
                        d.line(px, py, px + side * 13, py - 21, "#415e3d", 1.6)
                else:
                    d.leaf(px, py, 0.43 if species == "TeaTree" else 0.34,
                           -55 if j % 2 else 55, "#638254", "gum" if species == "TeaTree" else "oval")
                if j > 3:
                    if species == "Gorse":
                        d.flower(px, py, 4.4, "pea", "#e9bd26")
                    elif species == "TeaTree":
                        d.flower(px, py, 4.1, color="#f7efde")
                        d.ellipse(px, py, 1, 1, "#925f51")
            if species == "Bursaria":
                for j in range(12):
                    px = xx + d.rng.uniform(-14, 14)
                    py = yy - d.rng.uniform(0, 33)
                    d.line(xx, yy + 6, px, py, "#959671", 0.6)
                    d.flower(px, py, 2.6, color="#f5edce")
        d.end()


def bramble(d, v, fruit):
    for cx, yy, size in [(125, 326, 0.58), (600, 340, 0.67), (335, 416, 1.0 if v == 1 else 1.25)]:
        d.group(cx, yy, size)
        for _ in range(85):
            x, y = d.rng.uniform(-132, 132), -d.rng.uniform(15, 102)
            for a in [-55, 0, 55]:
                d.leaf(x, y, d.rng.uniform(0.5, 0.8), a,
                       d.rng.choice(["#3c603b", "#4b713d", "#608047"]), "tooth")
        for i in range(15):
            side = -1 if i % 2 else 1
            end = side * d.rng.uniform(75, 228)
            height = d.rng.uniform(110, 210)
            d.path(f"M0,0 Q{end*.18},-{height*1.75} {end},-20", stroke="#654b48", width=2.6)
            for j in range(1, 12):
                t = j / 12
                x = 2 * (1-t) * t * end * 0.18 + t*t*end
                y = -2*(1-t)*t*height*1.75 - t*t*20
                d.line(x, y, x + side*4, y-5, "#9b665b", 1.1)
                if j % 2:
                    for a in [-60, 0, 60]:
                        d.leaf(x, y, 0.68, a + side*28,
                               d.rng.choice(["#466d42", "#66884a", "#87a25a"]), "tooth")
                else:
                    d.line(x, y, x+8, y-14, "#6c8052", 1)
                    if fruit:
                        d.flower(x+8, y-14, 6, "berry", "#252436" if j % 4 else "#9e4652")
                    else:
                        d.flower(x+8, y-14, 5.8, color="#fbefeb")
                        d.ellipse(x+14, y-10, 2, 2, "#d1a5b0")
        d.end()


def ivy(d, v, fruit, draw_tree=tree):
    if v == 1:
        fence(d, 270, stone=True)
        fence(d, 320, stone=True)
        d.path("M0,381 Q250,360 450,378 T800,357 L800,450 H0Z", "#496844")
        bases = [(x, 325 + d.rng.uniform(-5, 12)) for x in range(-10, 830, 29)]
    else:
        draw_tree(d, "BlueGum", 435, 416, 1.25, flowers=False)
        d.path("M409,419 Q434,273 398,160 L440,143 Q461,303 455,420Z", "#756e53")
        bases = [(d.rng.uniform(385, 466), y) for y in range(179, 422, 11)]
    for x, y in bases:
        length = d.rng.uniform(55, 115)
        dx = d.rng.uniform(-27, 27)
        d.path(f"M{x},{y} Q{x+dx},{y-length/2} {x+dx*.3},{y-length}", stroke="#777c48", width=1.6)
        for j in range(8):
            f = j/8
            xx, yy = x + dx*math.sin(f*math.pi), y - f*length
            adult = (v == 1 and yy < 261) or (v == 2 and yy < 245)
            d.leaf(xx, yy, d.rng.uniform(0.65, 1.0), (-55 if j % 2 else 55),
                   d.rng.choice(["#30583d", "#456e43", "#6b8b50"]), "oval" if adult else "ivy")
            if adult and j % 3 == 0:
                d.line(xx, yy, xx+5, yy-14, "#8e9857", 1)
                d.flower(xx+5, yy-14, 5, "berry" if fruit else "umbel",
                         "#282f39" if fruit else "#b4bd69")


def crop_plant(d, sp, x, y, s, color=None, flower=True):
    d.group(x, y, s)
    if sp == "Lavender":
        d.ellipse(0, -11, 26, 16, "#769078")
        for j in range(13):
            dx = (j-6)*3.7
            h = d.rng.uniform(28, 52)
            d.line(dx*.5, 0, dx, -h, "#80947c", 1.2)
            if flower:
                d.flower(dx, -h, 2.6, "spike", "#8057a2")
    elif sp == "Canola":
        d.line(0, 0, 0, -83, "#6c9766", 2.3)
        for j in range(7):
            side = -1 if j % 2 else 1
            yy = -20 - j*8
            dx = side * d.rng.uniform(12, 23)
            d.line(0, yy+9, dx, yy-5, "#759761", 1.5)
            if j < 3:
                d.leaf(0, yy+15, 0.85, side*65, "#81a27e", "tooth")
            if flower:
                for k in range(4):
                    d.flower(dx + d.rng.uniform(-5, 5), yy - 5-k*4, 3, color="#f8d745", petals=4)
    else:
        h = 45 if sp == "Tulip" else 69
        d.line(0, 0, 2, -h, "#6a9167", 2)
        for side in [-1, 1]:
            if sp == "Tulip":
                d.path(f"M0,0 Q{side*23},-20 {side*14},-43 Q{side*4},-23 0,0", "#7a9c78")
            else:
                d.leaf(0, -12 if side == -1 else -29, 1.0, side*65, "#98b5a3", "tooth")
        if flower:
            if sp == "Poppy" and d.rng.random() < 0.08:
                d.ellipse(2, -h, 5, 6, "#9eaf96")
                d.line(-3, -h-5, 7, -h-5, "#758b74", 1.4)
            else:
                d.flower(2, -h, 8, "cup" if sp == "Tulip" else "poppy",
                         color or "#dfb2d0")
    d.end()


def crop_scene(d, sp, v):
    backdrop(d, v)
    d.path("M0,282 L800,282 V450 H0Z", "#8c8e58" if sp == "Canola" else "#9a9270")
    for row in range(10):
        # Rows converge in the distance; the close alternative puts the viewer
        # among tall plants instead of simply changing the flower colour.
        far = 150 + row*51
        near = -500 + row*185
        d.path(f"M{far},277 L{far+15},277 {near+81},450 {near},450Z",
               "#8e9a62" if sp == "Canola" else "#657451")
        for step in range(15):
            f = step/14
            y = 279 + 176*f*f
            x = far*(1-f*f) + near*f*f + d.rng.uniform(-4, 4)
            s = 0.13 + f*f*(1.0 if v == 1 else 1.7)
            color = ["#d97685", "#efba68", "#efe1bd", "#b45c88"][row % 4] if sp == "Tulip" else None
            crop_plant(d, sp, x, y, s, color)
    if v == 2:
        for x in [75, 140, 580, 674, 741]:
            crop_plant(d, sp, x, 474, 2.0, "#e5a9c9" if sp == "Tulip" else None)


def meadow_scene(d, sp, v):
    backdrop(d, v)
    if v == 2:
        d.path("M427,263 Q440,310 565,338 T706,450 L530,450 Q577,374 444,338 T405,263Z", "#c0b99b")
    plants = sorted([(d.rng.uniform(0, 800), d.rng.uniform(278, 461)) for _ in range(145)], key=lambda p: p[1])
    for x, y in plants:
        if v == 2 and abs(x-(420+(y-263)*0.95)) < (y-260)*0.19:
            continue
        s = (0.18+(y-278)/155)*(1.18 if v == 2 else 1)
        d.group(x, y, s)
        if sp == "WhiteClover":
            for k in range(3):
                bx, by = (k-1)*13, -k%2*5
                for a in [-60, 60, 180]:
                    rad = math.radians(a)
                    xx, yy = bx+math.sin(rad)*6, by+math.cos(rad)*6
                    d.ellipse(xx, yy, 5.5, 7, "#689356", a)
                    d.path(f"M{xx-3},{yy} l3,-2 3,2", stroke="#b4c591", width=1)
            d.line(0, 0, 3, -22, "#769969", 1.2)
            d.flower(3, -24, 5.7, "clover", "#fff5db")
        elif sp == "Flatweed":
            for a in [-100, -55, 0, 55, 100]:
                d.leaf(0, 0, 0.7, a, "#6b914f", "tooth")
            d.line(0, 0, -2, -42, "#81915a", 1.3)
            d.line(-1, -23, 13, -38, "#81915a", 1)
            d.flower(-2, -43, 5, color="#f4d050", petals=18)
            d.flower(13, -39, 4, color="#f4d050", petals=18)
        else:
            h = d.rng.uniform(15, 48)
            d.line(0, 0, 0, -h, "#728658", 1.2)
            d.leaf(0, -7, 0.46, 55, "#6d8a55", "gum")
            col, petals = [("#f8efd3", 12), ("#889fcc", 5), ("#b593ba", 5)][int(x/150) % 3]
            d.flower(0, -h, 5, color=col, petals=petals)
        d.end()


def cottage(d, v):
    if v == 1:
        d.rect(96, 162, 253, 139, "#ece0bc")
        for y in range(170, 300, 10):
            d.line(98, y, 348, y, "#c5bca0", 1)
        d.path("M69,164 L219,77 374,164Z", "#85756b")
        d.path("M219,77 L374,164 346,164 209,94Z", "#a58b77")
        d.rect(268, 83, 22, 58, "#a18067")
        d.rect(203, 217, 41, 84, "#718b83")
        for x in [123, 281]:
            d.rect(x, 207, 37, 48, "#526f70")
            d.line(x+18, 207, x+18, 255, "#eee5c8", 3)
            d.line(x, 232, x+37, 232, "#eee5c8", 3)
        for x in [82, 361]:
            d.line(x, 202, x, 304, "#dfd4b4", 5)
        d.path("M66,207 L89,186 359,186 382,207Z", "#8d9d8b")
        d.path("M203,301 L244,301 378,450 137,450Z", "#c1b599")
    else:
        d.rect(0, 166, 800, 130, "#ba957b")
        for row in range(8):
            y = 174 + row*16
            d.line(0, y, 800, y, "#d5b496", 2)
            for x in range(-20 + row%2*25, 800, 51):
                d.line(x, y, x, y+16, "#d5b496", 2)
        d.path("M0,303 L800,290 V450 H0Z", "#c6b38e")
        for y in [321, 355, 402]:
            d.line(0, y, 800, y, "#a9987c", 1)
        for x in range(-100, 900, 95):
            d.line(400+(x-400)*0.32, 295, x, 450, "#a9987c", 1)
        d.path("M83,293 V218 Q127,154 171,218 V293Z", "#697e68")
        for x in [90, 104, 119, 134, 149, 163]:
            d.line(x, 218, x, 290, "#82947b", 2)
        d.line(179, 177, 691, 177, "#786b50", 8)
        for x in [184, 686]:
            d.line(x, 172, x, 313, "#837759", 7)


def garden_scene(d, scene, v, draw_tree=tree):
    backdrop(d, v)
    cottage(d, v)
    sp = "AppleBlossom" if "Apple" in scene else "CherryBlossom"
    if scene.startswith("Town"):
        if scene == "TownAppleBlossom" and v == 2:
            for x in [370, 570]:
                d.line(x, 309, x, 162, "#88704e", 5)
                for y in [184, 222, 261]:
                    d.line(x-72, y, x+72, y, "#88704e", 3)
                    for dx in range(-65, 70, 13):
                        if draw_tree is tree:
                            d.leaf(x+dx, y, 0.55, -28, "#6e965d", "tooth")
                            d.flower(x+dx, y-12, 4.2, color="#f9e2df")
                        else:
                            tip = (x + dx + 2, y - 12)
                            d.line(x + dx, y, *tip, "#7f8863", 1.1)
                            d.leaf(x + dx + 1, y - 5, 0.55, -28, "#6e965d", "tooth")
                            d.flower(*tip, 4.2, color="#f9e2df")
        else:
            draw_tree(d, sp, 565 if v == 1 else 550, 325, 0.9 if v == 1 else 0.79)
    elif scene == "BareTown":
        draw_tree(d, "AppleBlossom", 594, 320, 0.8, flowers=False)
    active = scene != "BareTown"
    for side in [0, 1]:
        x0, x1 = (0, 144) if side == 0 else (388, 800)
        d.ellipse((x0+x1)/2, 379, (x1-x0)/2+5, 62, "#526a41")
        d.ellipse((x0+x1)/2, 387, (x1-x0)/2, 46, "#425c39")
        for j in range(62):
            x = d.rng.uniform(x0, x1)
            y = 354 + j/62*86
            s = 0.6+(y-350)/110
            kind = int((x-x0)/55) % 5
            if kind == 1:
                crop_plant(d, "Lavender", x, y, s*0.72, flower=active)
            else:
                h = [42, 60, 19, 29, 46][kind]*s
                d.line(x, y, x+2, y-h, "#75945a", 1.5)
                d.leaf(x, y-8, s*0.7, -60, "#88a661", "tooth")
                if active:
                    colors = ["#c87382", "#9878b0", "#edbf67", "#f9eed6", "#8cacc0"]
                    d.flower(x+2, y-h, 5.2*s, color=colors[kind], petals=12 if kind == 3 else 5)
    if v == 2:
        for x in [265, 744]:
            d.path(f"M{x-18},322 h36 l-7,35 h-23Z", "#aa7355")
            d.ellipse(x, 322, 19, 5, "#81684d")
            for dx in [-9, 0, 8]:
                d.leaf(x+dx, 322, 1.5, dx*4, "#6f9161", "gum")


def bare_scene(d, scene, v, draw_tree=tree):
    if scene == "BareTown":
        garden_scene(d, scene, v, draw_tree)
        return
    backdrop(d, v, bare=True)
    if scene == "BareForest":
        for x, y, s in [(150, 355, 1.2), (640, 343, 1.15), (398, 296, 0.68)]:
            draw_tree(d, "Stringybark" if v == 1 else "BlueGum", x, y, s, flowers=False)
        if v == 1:
            for x in range(15, 820, 39):
                for a in [-50, -20, 15, 45]:
                    d.frond(x, d.rng.uniform(386, 453), 58, a, "#648454")
    elif scene == "BareHill":
        d.path("M0,389 Q282,312 395,295 T800,264 V450 H0Z", "#909466")
        for x, y, s in [(345, 365, 80), (510, 349, 55), (718, 308, 43)]:
            rock(d, x, y, s if v == 1 else s*0.55)
        for _ in range(60):
            d.tuft(d.rng.uniform(0, 800), d.rng.uniform(369, 455), 0.9, True)
    elif scene == "BareMoor":
        d.path("M337,262 Q412,325 369,365 T525,450 H655 Q391,338 373,262Z", "#6e705b")
        for _ in range(150):
            y = d.rng.uniform(281, 460)
            x = d.rng.uniform(0, 800)
            d.tuft(x, y, (y-250)/135, True)
            if v == 2:
                d.ellipse(x, y, (y-250)/10, 3, "#697348", opacity=0.4)
    else:
        if v == 1:
            fence(d, 292)
        else:
            d.path("M525,268 Q390,338 494,450 H664 Q445,335 552,268Z", "#7b8b61")
        for _ in range(140):
            y = d.rng.uniform(292, 454)
            x = d.rng.uniform(0, 800)
            s = (y-270)/130
            d.tuft(x, y, s, scene == "BareGrass")
            if scene == "BareMeadow":
                d.line(x, y, x+6*s, y-47*s, "#abb080", 1)
                d.ellipse(x+6*s, y-47*s, 1.5*s, 5*s, "#c0b88d", 12)


def water_scene(d, scene, v):
    if scene == "WaterOpen":
        d.rect(0, 0, 800, 450, "url(#sky)")
        d.rect(0, 254, 800, 196, "url(#water)")
    else:
        backdrop(d, v, water=True)
    if scene == "WaterDistant":
        d.path("M0,259 Q270,250 411,261 T800,254", stroke="#617d6c", width=4)
    for _ in range(190):
        x, y = d.rng.uniform(-10, 810), d.rng.uniform(265, 455)
        w = (y-245)*d.rng.uniform(0.05, 0.27)
        d.path(f"M{x},{y} q{w/2},{-2 if v == 1 else -4} {w},-1",
               stroke=d.rng.choice(["#c0d9cc", "#88b7b4", "#528a94"]),
               width=(y-230)/100, opacity=0.5)
    if scene == "WaterNear":
        if v == 1:
            d.path("M0,271 Q115,260 246,324 T261,450 H0Z", "#66865b")
            d.path("M800,308 Q671,323 645,450 H800Z", "#7a8258")
        else:
            d.path("M0,371 Q161,343 291,407 T800,409 V450 H0Z", "#98956d")
        for x, y, s in [(184, 366, 24), (273, 410, 32), (593, 417, 22), (683, 370, 16)]:
            d.ellipse(x, y+3, s*1.3, 4, "#bcd1b5", opacity=0.6)
            rock(d, x, y, s)
        for x in [23, 65, 94, 706, 749, 785]:
            for j in range(8):
                xx = x + d.rng.uniform(-17, 17)
                yy = d.rng.uniform(360, 460)
                d.tuft(xx, yy, 1.8)
                d.line(xx, yy, xx+9, yy-87, "#7b8c56", 1.5)
        if v == 1:
            # Fine-leaved tea-tree on the bank, a visible neighbour rather
            # than arbitrary tropical water plants.
            for xx in [21, 50, 95]:
                d.line(xx, 324, xx+10, 194, "#776e54", 3)
                for _ in range(35):
                    x, y = xx+d.rng.uniform(-25, 30), d.rng.uniform(185, 301)
                    d.leaf(x, y, 0.47, d.rng.uniform(-80, 80), "#63836b", "gum")
                    d.flower(x, y, 2.6)


def render(scene_id, variant, revised=False):
    d = Drawing(2300 + sum(map(ord, scene_id)) + variant*100)
    species = scene_id.removesuffix("Fruit")
    draw_tree = tree
    if revised:
        from blue_gum_study import corrected_tree, scene
        draw_tree = corrected_tree
        if scene_id in TREE_SPECIES:
            return scene(variant, species=scene_id)
    if scene_id.startswith("Water"):
        water_scene(d, scene_id, variant)
    elif scene_id.startswith("Bare"):
        bare_scene(d, scene_id, variant, draw_tree)
    elif scene_id.startswith("Town") or scene_id == "CottageGarden":
        garden_scene(d, scene_id, variant, draw_tree)
    elif species in ("Blackberry", "Ivy", "Gorse", "TeaTree", "Bursaria"):
        shrub_scene(d, species, variant, scene_id.endswith("Fruit"), draw_tree)
    elif species in ("Lavender", "Poppy", "Tulip", "Canola"):
        crop_scene(d, species, variant)
    elif species in ("WhiteClover", "Flatweed", "Wildflower"):
        meadow_scene(d, species, variant)
    else:
        tree_scene(d, species, variant, draw_tree)
    return d.finish()


def note_form(image_id):
    return "".join(
        f'<details class="fix-note" data-image="{image_id}" data-kind="{kind}" data-title="{title}">'
        f'<summary>{title}</summary><label>{prompt}'
        f'<textarea rows="3" maxlength="4000" placeholder="{placeholder}"></textarea></label>'
        '<button type="button" class="save-note">Save note</button>'
        '<span class="note-status" role="status">Saves when you leave the box or click Save note.</span></details>'
        for kind, title, prompt, placeholder in [
            ("likes", "Notes — what I like", "What would you keep from this image?",
             "e.g. Keep the pale trunk and branching, and the fullness of this canopy."),
            ("fixes", "Needs fixing", "What needs fixing in this image?",
             "e.g. The canopy is too sparse; flowers appear detached from the branches."),
        ]
    )


def image_ids(scene_id):
    if scene_id in WOODLAND_TREES:
        return [f"{scene_id}-0", f"{scene_id}-r4-1", f"{scene_id}-r4-2"]
    if scene_id in REVISED_TREES:
        return [f"{scene_id}-0", f"{scene_id}-r3-1", f"{scene_id}-r3-2"]
    return [f"{scene_id}-{option}" for option in range(3)]


def earlier_image_ids(scene_id):
    images = [f"{scene_id}-{v}" for v in (1, 2)] if scene_id in REVISED_TREES else []
    if scene_id in WOODLAND_TREES:
        images += [f"{scene_id}-r3-{v}" for v in (1, 2)]
    if scene_id in TREE_SPECIES:
        images += [f"{scene_id}-r{revision}-{v}" for revision in (5, 6, 7, 8) for v in (1, 2)]
    if scene_id == "BareTown":
        images += [f"HighDensityTown-r{revision}-{v}" for revision in (1, 2, 3) for v in (1, 2, 3)]
    return images


def preview_image_ids(scene_id):
    if scene_id == "BareTown":
        return [f"HighDensityTown-r4-{v}" for v in (1, 2, 3)]
    return [f"{scene_id}-r9-{v}" for v in (1, 2)] if scene_id in TREE_SPECIES else []


def focused_image_ids(scene_id, revision=17):
    return [f"BlueGum-r{revision}-{v}" for v in (1, 2)] if scene_id == "BlueGum" else []


def sheet_image_ids(scene_id):
    if scene_id not in TREE_SPECIES:
        return []
    return [f"{scene_id}-r18-{variant}" for variant in ((2,) if scene_id == "BlueGum" else (1, 2))]


def banksia_image_ids(scene_id):
    return [f"Banksia-r19-{variant}" for variant in (1, 2)] if scene_id == "Banksia" else []


def option_titles(scene_id, a, b):
    if scene_id == "BlueGum":
        return ["Keep current", "Layered blue-gum woodland", "Large foreground gum"]
    if scene_id == "Wattle":
        return ["Keep current", "Layered wattle grove", "Large foreground wattle"]
    return ["Keep current", a, b]


def proposal_sets():
    sets = []
    for path in sorted(OUT.glob("proposals-r*.json")):
        if re.fullmatch(r"proposals-r\d+", path.stem):
            sets.extend(json.loads(path.read_text()))
    return sets


def atomic_text(path, text):
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, prefix=".forage-page-", delete=False) as file:
        temporary = Path(file.name)
        try:
            file.write(text)
            file.flush()
            os.fsync(file.fileno())
            file.close()
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


def build(reuse_images=True, render_images=True):
    OUT.mkdir(parents=True, exist_ok=True)
    assets = OUT / "images"
    assets.mkdir(exist_ok=True)
    expected = {row[0] for row in SCENES}
    originals = ROOT / "target" / "forage-gallery"
    missing = expected - {p.stem for p in originals.glob("*.ppm")}
    if render_images and missing:
        raise RuntimeError(f"Render current scenes first; missing: {sorted(missing)}")
    if render_images:
        from blue_gum_study import build_improvements
        build_improvements(reuse_images=reuse_images)
        from town_study import build as build_town_study
        build_town_study(reuse_images=reuse_images)
    rows = []
    for index, (key, title, issue, a, b, botany) in enumerate(SCENES, 1):
        if render_images and (not reuse_images or not (assets / f"{key}-0.png").exists()):
            with Image.open(originals / f"{key}.ppm") as image:
                image.save(assets / f"{key}-0.png", optimize=True)
        for variant in [1, 2]:
            if not render_images:
                break
            path = assets / f"{key}-{variant}.png"
            if not reuse_images or not path.exists():
                cairosvg.svg2png(bytestring=render(key, variant).encode(),
                                write_to=str(path), output_width=800, output_height=450)
            if key in REVISED_TREES:
                path = assets / f"{image_ids(key)[variant]}.png"
                if not reuse_images or not path.exists():
                    cairosvg.svg2png(bytestring=render(key, variant, revised=True).encode(),
                                    write_to=str(path), output_width=800, output_height=450)
        options = []
        for variant, label in enumerate(option_titles(key, a, b)):
            image_id = image_ids(key)[variant]
            filename = f"{image_id}.png"
            options.append(
                f'<div class="option" data-option="{variant + 1}"><label><input type="radio" name="{key}" value="{variant + 1}">'
                f'<span class="option-title"></span>'
                f'<img loading="lazy" src="images/{filename}" width="800" height="450" '
                f'alt="{html.escape(title)} scene option"></label>'
                f'<a class="enlarge" href="images/{filename}" target="_blank" rel="noopener">'
                f'Open full-size image ↗</a>{note_form(image_id)}</div>'
            )
        archive = ""
        if key in REVISED_TREES:
            archive = '<details class="draft-archive"><summary>Earlier drafts and their saved notes</summary><div class="old-drafts">'
            for image_id in earlier_image_ids(key):
                archive += (f'<article><h3>Earlier draft: {image_id}</h3><img loading="lazy" '
                            f'src="images/{image_id}.png" alt="Earlier {title} draft">'
                            f'{note_form(image_id)}</article>')
            archive += "</div></details>"
        neighbour_note = ("No invented neighbours on an offshore horizon." if key == "WaterOpen" else
                          "Background study: option 2 uses a gum boundary / crop patch; option 3 uses "
                          "wattle / orchard silhouettes. Illustrative neighbours, not sampled map tiles.")
        rows.append(
            f'<section id="{key}" hidden>'
            f'<div class="section-head"><span class="number">{index:02}</span>'
            f'<div><h2>{html.escape(title)}</h2><p class="critique">{html.escape(issue)}</p>'
            '<p class="result"></p></div></div>'
            f'<div class="options">{"".join(options)}</div>'
            f'<p class="botany"><strong>Plant / habitat cues</strong> {html.escape(botany)}</p>'
            f'<p class="neighbours">{neighbour_note}</p>{archive}</section>'
        )
    proposals = proposal_sets()
    manifest = [{"id": r[0], "title": r[1], "options": option_titles(r[0], r[3], r[4]),
                 "images": image_ids(r[0]),
                 "previous_images": earlier_image_ids(r[0]),
                 "preview_images": preview_image_ids(r[0]) + [
                     image for revision in range(10, 18) for image in focused_image_ids(r[0], revision)
                     if (assets / f"{image}.png").exists()
                 ] + [image for image in sheet_image_ids(r[0]) + banksia_image_ids(r[0])
                      if (assets / f"{image}.png").exists()]
                 + [image for group in proposals if group["scene_id"] == r[0] for image in group["images"][1:]],
                 "proposal_sets": [group for group in proposals if group["scene_id"] == r[0]],
                 "shared_feedback": ((SHARED_TREE_FEEDBACK if r[0] in REVISED_TREES else [])
                                     + (SHARED_GARDEN_FEEDBACK if r[0] in GARDEN_SCENES else []))}
                for r in SCENES]
    atomic_text(OUT / "manifest.json", json.dumps(manifest, indent=2) + "\n")
    atomic_text(OUT / "notes.js", NOTES_JS)
    page = PAGE.replace("<!-- ROWS -->", "\n".join(rows)).replace("/* MANIFEST */", json.dumps(manifest))
    focus_link = ('<p><a href="blue-gum-focus.html"><strong>Focused blue-gum study: '
                  'canopy coverage and drooping leaves</strong></a></p>')
    page = page.replace("<!-- FOCUS -->", focus_link if (OUT / "blue-gum-focus.html").exists() else "")
    sheet_link = ('<p><a href="tree-sheet.html"><strong>High-resolution tree sheet: '
                  'approved foliage treatment and varied flower angles</strong></a></p>')
    page = page.replace("<!-- TREE SHEET -->", sheet_link if (OUT / "tree-sheet.html").exists() else "")
    banksia_link = ('<p><a href="banksia-focus.html"><strong>Banksia: new cylindrical flower spikes</strong></a></p>')
    page = page.replace("<!-- BANKSIA -->", banksia_link if (OUT / "banksia-focus.html").exists() else "")
    shrub_link = '<p><a href="shrub-proposals.html"><strong>New: natural shrubs and climbers</strong></a></p>'
    page = page.replace("<!-- SHRUBS -->", shrub_link if (OUT / "shrub-proposals.html").exists() else "")
    bramble_link = '<p><a href="bramble-ivy.html"><strong>New: wild blackberry and connected ivy</strong></a></p>'
    page = page.replace("<!-- BRAMBLE IVY -->", bramble_link if (OUT / "bramble-ivy.html").exists() else "")
    atomic_text(OUT / "index.html", page)
    if render_images:
        from blue_gum_study import build as build_tree_study
        build_tree_study(reuse_images=reuse_images)
    print(f"Updated {len(SCENES)} comparisons: {OUT / 'index.html'}")


PAGE = """<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Forage scenes — art direction choices</title>
<style>
:root{color-scheme:light;--paper:#f4f1e8;--ink:#243b32;--muted:#657368;--line:#d6dccd;--accent:#426e50}
*{box-sizing:border-box}body{margin:0;background:var(--paper);color:var(--ink);font:15px/1.5 system-ui,sans-serif}
header,main{max-width:1720px;margin:auto;padding:32px 38px}header{padding-bottom:20px}
.eyebrow{font-size:12px;letter-spacing:.2em;text-transform:uppercase;color:var(--accent);font-weight:750}
h1{font:500 clamp(30px,4vw,44px)/1.12 Georgia,serif;margin:12px 0 18px;letter-spacing:-.025em}
header p{max-width:1040px;color:var(--muted);margin:10px 0}.intro{font-size:17px}
.note{border-left:3px solid #afae72;padding:4px 18px;margin:20px 0}
summary{cursor:pointer;font-weight:600}#status{margin:10px 38px;color:var(--accent)}
footer{padding:24px 38px;color:var(--muted);font-size:12px}
.toolbar{position:sticky;top:0;z-index:2;background:#f4f1e8f5;border-block:1px solid var(--line);
padding:12px 38px;display:flex;align-items:center;gap:14px;flex-wrap:wrap}
button,input[type=search],select{font:inherit;border:1px solid #bdc8b8;border-radius:6px;padding:9px 12px;
background:#fffdf6;color:var(--ink)}button{cursor:pointer}button:hover{background:#e7eddf}
button.primary{background:var(--accent);color:white;border-color:var(--accent)}
button:disabled{opacity:.5;cursor:default}
input[type=search]{width:230px}.progress{font-weight:700;margin-right:auto}
main{padding-top:8px}section{padding:26px 0 32px;border-bottom:1px solid var(--line);scroll-margin-top:110px}
.section-head{display:flex;align-items:center;gap:16px;margin-bottom:16px}
.number{font:26px Georgia,serif;color:#98a48e}h2{font-size:21px;margin:0;font-weight:650}
.section-head p{margin:4px 0 0;color:var(--muted);font-size:14px}.clear{margin-left:auto;font-size:12px;white-space:nowrap}
.options{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:18px}
.option{min-width:0;border:2px solid #d6dccd;border-radius:9px;overflow:hidden;background:#fffcf4;position:relative}
.option:has(input:checked){border-color:var(--accent);box-shadow:0 0 0 2px #426e5029}
.option label{display:block;cursor:pointer}.option input{position:absolute;top:18px;right:12px;accent-color:var(--accent)}
.option-title{display:block;padding:12px 36px 12px 12px;min-height:55px;font-size:14px}
.option-title b{display:inline-grid;place-items:center;width:25px;height:25px;border-radius:50%;
background:#e6ebdc;margin-right:6px}img{display:block;width:100%;height:auto;background:#b8c6ac}
.enlarge{display:block;padding:8px 12px;color:var(--muted);font-size:12px;text-decoration:none}
.fix-note{border-top:1px solid var(--line);padding:10px 12px;font-size:13px}
.fix-note label{cursor:default;display:block;margin:10px 0}
.fix-note textarea{display:block;width:100%;resize:vertical;font:inherit;margin-top:6px;
padding:8px;border:1px solid #bdc8b8;border-radius:4px;background:#fffdf7;color:var(--ink)}
.note-status{display:block;margin-top:7px;color:var(--muted);font-size:12px}
.draft-archive{margin-top:20px}.old-drafts{display:grid;grid-template-columns:1fr 1fr;gap:18px;margin-top:14px}
.old-drafts article{border:1px solid var(--line);background:#fffcf4}.old-drafts h3{margin:12px;font-size:15px}
.attachment-preview{max-width:800px}.attachment-preview img{margin-top:12px}
.fix-note[data-dirty=true] summary{color:#98642d}
.critique,.botany,.neighbours,.result{display:none}
body.results .critique,body.results .botany,body.results .neighbours,body.results .result{display:block}
body.results .result{font-weight:700;color:var(--accent)}section.split .section-head{border-left:4px solid #bb9140;padding-left:12px}
.enlarge:hover{text-decoration:underline}.botany{font-size:14px;margin:14px 0 4px;max-width:1200px}
.botany strong{color:var(--accent);margin-right:10px}.neighbours{font-size:12px;color:var(--muted);margin:5px 0}
#status{font-size:13px;color:#785a3c;max-width:1720px;margin:auto;padding:0 38px}footer{padding:30px 38px;color:var(--muted)}
[hidden]{display:none!important}button:focus-visible,a:focus-visible,input:focus-visible{outline:3px solid #b69336;outline-offset:3px}
@media(max-width:950px){.options{grid-template-columns:1fr}.option-title{min-height:0}.option{max-width:800px}
header,main{padding-inline:18px}.toolbar{padding:10px 18px}.section-head{align-items:flex-start}.clear{font-size:11px}
.section-head p{max-width:60ch}.note{padding-left:12px}}
@media print{.toolbar,.clear,.enlarge{display:none}section{break-inside:avoid}.options{grid-template-columns:repeat(3,1fr)}}
</style></head><body>
<header><div class="eyebrow">Bee simulator / visual review / 35 scenes / one pass</div>
<h1>Choose your forage scenes.</h1>
<!-- FOCUS -->
<!-- TREE SHEET -->
<!-- BANKSIA -->
<!-- SHRUBS -->
<!-- BRAMBLE IVY -->
<p><a href="high-density-town.html"><strong>New: three high-density town options</strong></a></p>
<p><a href="tree-improvements.html"><strong>New: tree improvements and trunk/ground close-ups</strong></a>
— a separate preview pass; your completed review stays unchanged.</p>
<p><a href="blue-gum.html">Blue gum: revised full-canopy study →</a></p>
<details class="note attachment-preview"><summary>Attachment detail preview — leaves, flowers and twigs</summary>
<a href="images/BlueGum-r3-detail.png" target="_blank" rel="noopener">
<img loading="lazy" src="images/BlueGum-r3-detail.png" width="800" height="450"
alt="Enlarged blue-gum twig showing leaf petioles and flower cups joined to shared branch nodes"></a>
<p>This blue-gum construction study illustrates the shared attachment approach.
Click the image to open it full size. It does not show the trunk/ground transition, which still needs fixing.</p>
</details>
<p><strong>Shared tree feedback:</strong> layered canopy depth, leaves and flowers attached to branches,
and no parallel bark stripes apply to <strong>all nine tree species</strong>, town/orchard trees,
flowerless forest trees and ivy's host trees. You do not need to repeat those notes.
Background trees now stay solid, with muted colours instead of transparency.
The revised images appear here; earlier drafts and notes remain beneath each affected scene.
Only changed scenes are reopened for review.</p>
<p><strong>Pending shared fixes:</strong> vary bark markings per tree, and blend trunk bases into the ground
instead of ending them in rounded caps. These are recorded for all trees; no need to repeat them.</p>
<p class="intro">Review each scene <strong>once</strong>. Record what you like and what needs fixing beneath each
image, then choose a favourite or <strong>Prefer a mix</strong>. The app saves your notes and moves on.</p>
<details class="note"><summary>About the images, coverage and neighbouring plants</summary><p><strong>What you are comparing:</strong> one image is a headless render of the current
game's actual scene drawing, at a fixed midday, seed 23 and 85% patch density. Moving bees, weather overlays
and UI are omitted. Both alternatives are original, static vector concept illustrations — not screenshots
of an implemented renderer, and not a promise of its final lighting. During voting, names and option identities
are hidden; the current version is not always on the left. Previous multi-round votes are preserved in the log,
but you no longer need to repeat scenes.</p>
<p><strong>Coverage:</strong> all 22 forage entries, six flowerless terrain fallbacks, three water settings,
two town-orchard examples and the two fruiting designs. Flowering scenes show representative peak bloom;
the existing seasonal rules would still apply. Seed, time, weather and every possible town/plant combination
are not separate designs.</p>
<p><strong>Neighbouring tiles:</strong> the small background patches demonstrate the idea, but are illustrative.
Implementation should read neighbouring species, terrain and season; keep their silhouettes smaller and hazier;
and include neighbour changes in the scene cache key. Do not turn neighbouring flowers into foreground bee
landing targets. Open water must still respect shore visibility.</p>
<p>Click “Open full-size image” to inspect leaf and flower details. The concepts intentionally exaggerate those
details for game-scale readability. Results reveal the names, choices and per-image notes.</p></details>
<p>Nothing is preselected. Nothing changes the simulation. You can stop and resume later;
every choice is logged locally. Your earlier choices are retained.</p>
<p><strong>Notes — what I like</strong> records elements to keep; <strong>Needs fixing</strong> records problems.
Both follow the exact image and are separate from your overall choice.</p>
</header>
<div class="toolbar"><span class="progress" id="progress" aria-live="polite">Connecting…</span>
<button id="previous" aria-label="Previous scene">← Back</button>
<button id="next" aria-label="Skip to next scene">Skip →</button>
<button id="mix">Prefer a mix →</button>
<button id="results">Results</button>
<label id="split-label" hidden><input id="split" type="checkbox"> Mixed preferences only</label>
<button id="download" class="primary">Download vote log</button>
</div><p id="status" role="status"></p><main><!-- ROWS --></main>
<footer>Design study only. No game scenes, species data, saves or forage mechanics have been replaced.
Regenerate with the ignored <code>export_forage_gallery</code> Rust test, then
<code>python3 tools/forage_gallery.py</code>.</footer>
<script src="notes.js"></script><script>
"use strict";
const manifest = /* MANIFEST */;
let review = null;
let current = 0;
let showingResults = false;
let busy = true;
const status = document.querySelector("#status");
function update() {
  if (!review) {
    document.querySelectorAll("section").forEach(section => section.hidden = true);
    document.querySelectorAll(".toolbar button").forEach(button => button.disabled = true);
    return;
  }
  const completed = review.trials.filter(trial => trial.choice !== null).length;
  const trial = review.trials[current];
  document.body.classList.toggle("results", showingResults);
  document.querySelector("#progress").textContent = completed + " / " + review.trials.length + " scenes reviewed" +
    (showingResults ? "" : " · set " + (current + 1));
  document.querySelector("#results").textContent = showingResults ? "Resume voting" : "Results";
  document.querySelector("#split-label").hidden = !showingResults;
  document.querySelector("#download").disabled = false;
  document.querySelector("#results").disabled = busy;
  for (const row of manifest) {
    const section = document.getElementById(row.id);
    const votes = review.trials.filter(t => t.scene_id === row.id && t.choice !== null);
    const counts = [1, 2, 3].map(option => votes.filter(t => t.choice === option).length);
    const split = votes.some(t => t.choice === "mix");
    section.classList.toggle("split", showingResults && split);
    section.hidden = showingResults ? (document.querySelector("#split").checked && !split) : row.id !== trial.scene_id;
    const order = showingResults ? [1, 2, 3] : trial.order;
    const container = section.querySelector(".options");
    order.forEach((option, position) => {
      const card = container.querySelector('[data-option="' + option + '"]');
      container.append(card);
      card.querySelector(".option-title").textContent = showingResults ?
        row.options[option - 1] + (counts[option - 1] ? " · chosen" : "") :
        ["Left", "Middle", "Right"][position];
      card.querySelector("img").alt = row.title + ": " + (showingResults ? row.options[option - 1] : ["left", "middle", "right"][position] + " option");
    });
    section.querySelectorAll("input[type=radio]").forEach(input => {
      input.checked = !showingResults && row.id === trial.scene_id && trial.choice === Number(input.value);
      input.disabled = busy || showingResults;
    });
    section.querySelector(".result").textContent = votes.length === 0 ? "Not reviewed yet." :
      (split ? "Combination requested — use the notes below to identify what to keep and what to fix." :
        "Choice recorded. Per-image notes can refine this preference.");
  }
  document.querySelector("#previous").disabled = busy || showingResults || current === 0;
  document.querySelector("#next").disabled = busy || showingResults;
  document.querySelector("#mix").disabled = busy || showingResults;
}
async function request(path, payload) {
  const response = await fetch(path, payload === undefined ? {} : {
    method: "POST", headers: {"Content-Type": "application/json"}, body: JSON.stringify(payload)
  });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}
function advance() {
  const next = review.trials.findIndex((trial, index) => index > current && trial.choice === null);
  const first = review.trials.findIndex(trial => trial.choice === null);
  if (first === -1) showingResults = true;
  else current = next === -1 ? first : next;
}
async function vote(option) {
  const trial = review.trials[current];
  let saved = false;
  busy = true; update();
  status.textContent = "Saving vote…";
  try {
    await forageNotes.flush();
    review = await request("/api/vote", {
      trial_id: trial.id, option, images: manifest.find(row => row.id === trial.scene_id).images
    });
    status.textContent = "Choice and notes saved to bee_forage_choices.json.";
    advance();
    saved = true;
  } catch (error) {
    status.textContent = "Vote NOT saved: " + error.message + " Please try choosing again.";
  } finally {
    busy = false; update();
    if (saved) document.querySelector("section:not([hidden])")?.scrollIntoView({block: "start"});
  }
}
document.querySelector("main").addEventListener("change", event => {
  if (event.target.matches("input[type=radio]")) vote(Number(event.target.value));
});
document.querySelector("#mix").addEventListener("click", () => vote("mix"));
document.querySelector("#split").addEventListener("change", update);
async function navigate(action) {
  busy = true; update();
  try { await forageNotes.flush(); await action(); }
  catch (error) { status.textContent = "Note NOT saved: " + error.message + " Please retry before continuing."; }
  finally { busy = false; update(); }
}
document.querySelector("#previous").addEventListener("click", () => navigate(() => { current = Math.max(0, current - 1); }));
document.querySelector("#next").addEventListener("click", () => navigate(() => { current = (current + 1) % review.trials.length; }));
document.querySelector("#results").addEventListener("click", () => navigate(() => {
  showingResults = !showingResults;
  if (!showingResults) {
    const next = review.trials.findIndex(trial => trial.choice === null);
    if (next !== -1) current = next;
  }
}));
document.querySelector("#download").addEventListener("click", () => navigate(async () => {
  review = await request("/api/choices");
  const payload = {...review, designs: manifest, results: manifest.map(row => ({
    id: row.id, title: row.title, counts: [1, 2, 3].map(option =>
      review.trials.filter(trial => trial.scene_id === row.id && trial.choice === option).length)
  }))};
  const url = URL.createObjectURL(new Blob([JSON.stringify(payload, null, 2)], {type: "application/json"}));
  const link = document.createElement("a");
  link.href = url; link.download = "forage-scene-votes.json"; link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}));
update();
async function loadServerChoices() {
  try {
    if (location.protocol === "file:") throw new Error("Open this app through tools/serve_forage_gallery.py, not as a file.");
    review = await request("/api/choices");
    if (review.version !== 3 || !Array.isArray(review.trials) || review.trials.length !== manifest.length)
      throw new Error("Invalid review from server.");
    forageNotes.load(review.image_feedback || {});
    const next = review.trials.findIndex(trial => trial.choice === null);
    current = Math.max(0, next);
    showingResults = next === -1;
    status.textContent = "Connected. One review per scene. Notes and choices save locally.";
  } catch (error) {
    review = null;
    status.textContent = "Cannot start review: " + error.message;
  } finally { busy = false; update(); }
}
loadServerChoices();
</script></body></html>
"""

NOTES_JS = """
"use strict";
window.forageNotes = (() => {
  const forms = [...document.querySelectorAll(".fix-note")];
  const dirty = new Set();
  const active = new Map();
  let loaded = false;
  function key(form) { return form.dataset.image + ":" + form.dataset.kind; }
  function status(form, text) { form.querySelector(".note-status").textContent = text; }
  function save(form) {
    const id = key(form);
    if (active.has(id)) return active.get(id);
    if (!dirty.has(id)) return Promise.resolve();
    const note = form.querySelector("textarea").value;
    status(form, "Saving…");
    const promise = (async () => {
      try {
        const response = await fetch("/api/feedback", {method: "POST",
          headers: {"Content-Type": "application/json"}, body: JSON.stringify({
            image_id: form.dataset.image, kind: form.dataset.kind, note})});
        if (!response.ok) throw new Error(await response.text());
        if (form.querySelector("textarea").value === note) {
          dirty.delete(id); form.dataset.dirty = "false";
          status(form, note ? "Saved for this image." : "Note cleared.");
          form.querySelector("summary").textContent = form.dataset.title + (note ? " · saved note" : "");
        } else status(form, "Unsaved changes — click Save note.");
      } catch (error) {
        status(form, "NOT saved: " + error.message + " Retry with Save note.");
        throw error;
      } finally { active.delete(id); }
    })();
    active.set(id, promise);
    return promise;
  }
  forms.forEach(form => {
    const area = form.querySelector("textarea");
    const button = form.querySelector("button");
    area.disabled = button.disabled = true;
    area.addEventListener("input", () => {
      dirty.add(key(form)); form.dataset.dirty = "true"; status(form, "Unsaved changes.");
    });
    // Failures are displayed beside the affected image by save().
    const saveHere = () => { if (loaded) save(form).catch(() => {}); };
    area.addEventListener("blur", saveHere);
    button.addEventListener("click", saveHere);
  });
  window.addEventListener("beforeunload", event => {
    if (dirty.size) { event.preventDefault(); event.returnValue = ""; }
  });
  return {
    load(notes) {
      loaded = true;
      forms.forEach(form => {
        const stored = notes[form.dataset.image] || {};
        const note = typeof stored === "string" ? (form.dataset.kind === "fixes" ? stored : "") :
          (stored[form.dataset.kind] || "");
        form.querySelector("textarea").value = note;
        form.querySelector("textarea").disabled = form.querySelector("button").disabled = false;
        if (note) {
          status(form, "Saved for this image.");
          form.querySelector("summary").textContent = form.dataset.title + " · saved note";
        }
      });
    },
    async flush() {
      while (dirty.size) {
        for (const form of forms) {
          if (dirty.has(key(form))) await save(form);
        }
      }
    }
  };
})();
"""

if __name__ == "__main__":
    build()
