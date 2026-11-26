"""Regressions for the consolidated, immutable revision-32 town correction."""

from io import BytesIO
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import cairosvg
from PIL import Image, ImageChops

import town_correction_study as town


def raster(drawing):
    return Image.open(BytesIO(cairosvg.svg2png(bytestring=drawing.finish().encode(),
                                             output_width=800, output_height=450))).convert("RGB")


class TownCorrectionTests(unittest.TestCase):
    def test_gate_has_path_and_reveals_without_changing_surroundings(self):
        before, after = town.Drawing(1), town.Drawing(1)
        town.previous.courtyard(before)
        town.previous.courtyard(after)
        town.gate_opening(after)
        a, b = raster(before), raster(after)
        box = ImageChops.difference(a, b).getbbox()
        self.assertIsNotNone(box)
        self.assertTrue(box[0] >= town.GATE_BOX[0] and box[1] >= town.GATE_BOX[1])
        self.assertTrue(box[2] <= town.GATE_BOX[2] and box[3] <= town.GATE_BOX[3])
        self.assertEqual(b.getpixel((140, 274)), (207, 191, 155))  # Beyond-wall path.
        self.assertEqual(b.getpixel((161, 246)), (213, 184, 145))  # Right wall reveal.
        svg = after.finish()
        self.assertLess(svg.index('data-gate-layer="view"'), svg.index('data-gate-layer="wall-depth"'))
        self.assertLess(svg.index('data-gate-layer="wall-depth"'), svg.index('data-gate-layer="open-leaf"'))

    def test_town_border_has_four_connected_sides_behind_plants(self):
        d = town.Drawing(1)
        with patch.object(town.previous, "garden_plant"):
            town.planted_bed(d, (100, 100, 120, 45), 12)
        image = raster(d)
        for point in ((100, 100), (220, 100), (100, 145), (220, 145),
                      (100, 125), (220, 125), (160, 100), (160, 145)):
            self.assertNotEqual(image.getpixel(point), (98, 93, 64))
            self.assertNotEqual(image.getpixel(point), (0, 0, 0))
        parts = []
        with patch.object(town.previous, "garden_plant",
                          side_effect=lambda d, *a, **k: parts.append(len(d.parts))):
            d = town.Drawing(1)
            town.planted_bed(d, (100, 100, 120, 45), 12)
        self.assertTrue(parts)
        self.assertIn('H220 V145', "".join(d.parts[:parts[0]]))

    def test_front_plants_are_identical_and_courtyard_plants_are_retained_subsets(self):
        for scene in town.SCENES:
            for variant in (1, 2):
                old, new = [], []
                with patch.object(town.previous, "garden_plant",
                                  side_effect=lambda d, *a, **k: old.append((a, tuple(sorted(k.items()))))):
                    town.previous.render(scene, variant)
                with patch.object(town.previous, "garden_plant",
                                  side_effect=lambda d, *a, **k: new.append((a, tuple(sorted(k.items()))))):
                    town.render(scene, variant)
                if variant == 1:
                    self.assertEqual(old, new, scene)
                else:
                    self.assertTrue(all(plant in old for plant in new), scene)
                    self.assertGreater(len(new), len(old) * .6, scene)

    def test_tree_roots_and_split_beds_have_separate_ground(self):
        for scene in ("TownAppleBlossom", "TownCherryBlossom", "BareTown"):
            beds, patches = town.rear_layout(scene)
            roots = [(388, 310), (634, 310)] if "Apple" in scene else [(581, 325)]
            for xx, yy in roots:
                self.assertTrue(any(x < xx < x + w and y < yy < y + h for x, y, w, h in patches))
            for x, y, w, h in beds:
                for px, py, pw, ph in patches:
                    self.assertTrue(x + w + 20 <= px or px + pw + 20 <= x)
            _, y, scale = town.FRONT_TREE
            self.assertLess(y + 8 * scale, min(b[1] for b in town.previous.bed_bounds(1)))

    def test_background_species_and_front_tree_paint_order(self):
        calls = []
        with patch.object(town.gallery.trees, "blue_gum",
                          side_effect=lambda d, x, y, *a, **k: calls.append((x, y, k, len(d.parts)))):
            town.render("TownAppleBlossom", 1)
        self.assertEqual(len(calls), 4)
        self.assertTrue(all(c[2]["species"] in ("AppleBlossom", "CherryBlossom") for c in calls))
        self.assertEqual(calls[-1][1], town.FRONT_TREE[1])
        d = town.Drawing(1)
        with patch.object(town.Drawing, "flower", side_effect=AssertionError("Flowerless scene flowered")):
            town.render("BareTown", 1)
            town.render("BareTown", 2)

    def test_equal_terrace_setbacks_and_planters_fit_the_planted_strip(self):
        for y in (306, 365):
            left, right = town.road_edges(y)
            lx, _, scale = town.terrace_site(-1, y)
            rx, _, _ = town.terrace_site(1, y)
            self.assertAlmostEqual(left - lx, rx - right)
            depth = (y - town.ROAD_VP_Y) / (365 - town.ROAD_VP_Y)
            self.assertAlmostEqual((left - lx) / depth, 60)
            self.assertGreater(left - (lx + 22.5 * scale), 24 * depth)
            self.assertGreater(rx - 22.5 * scale - right, 24 * depth)

    def test_raised_box_corners_and_all_dense_layouts_use_it(self):
        d = town.Drawing(1)
        town.raised_bed(d, 100, 200, 120, 25, flowers=False)
        image = raster(d)
        for point in ((98, 198), (222, 198), (98, 230), (222, 230), (98, 215), (222, 215)):
            self.assertNotEqual(image.getpixel(point), (0, 0, 0))
            self.assertNotEqual(image.getpixel(point), (70, 91, 57))
        for variant, count in ((1, 6), (2, 4), (3, 5)):
            self.assertEqual(town.dense_scene(variant).count('data-wooden-box="complete"'), count)

    def test_centred_doors_and_nonoverlapping_window_openings(self):
        for x, y, width, height, floors in (
                (264, 278, 69, 100, 3), (494, 278, 64, 105, 3),
                (154, 307, 105, 152, 3), (563, 310, 102, 155, 3),
                (8, 349, 133, 202, 3), (673, 351, 121, 208, 3),
                (179, 280, 412, 152, 4), (3, 337, 162, 240, 4), (634, 337, 151, 245, 4)):
            rects = []
            d = town.Drawing(1)
            with patch.object(d, "rect", side_effect=lambda *a: rects.append(a)):
                town.facade(d, x, y, width, height, "#d8c7a4", floors)
            door = next(rect for rect in rects if rect[-1] == "#5d7568")
            self.assertAlmostEqual(door[0] + door[2] / 2, x + width / 2)
            for wx, wy, ww, wh, color in rects:
                if color == "#eaddbd":
                    self.assertFalse(wx < door[0] + door[2] and wx + ww > door[0]
                                     and wy < door[1] + door[3] and wy + wh > door[1])

    def test_dense_interruption_resumes_without_rerendering_completed_images(self):
        with tempfile.TemporaryDirectory(dir=town.ROOT / "target", prefix="town-r32-test-") as folder:
            root = Path(folder)
            out = root / "gallery"
            out.mkdir()
            (out / "index.html").write_text("<header></header>")
            calls = []

            def render(scene, variant, path, renderer=None):
                calls.append((scene, variant))
                if len(calls) == 10:
                    raise RuntimeError("interrupted dense correction")
                Image.new("RGB", (1600, 900)).save(path)

            with patch.object(town, "ROOT", root), patch.object(town, "OUT", out), \
                    patch.object(town.gallery, "ROOT", root), patch.object(town.gallery, "OUT", out), \
                    patch.object(town.gallery, "source_digest", return_value="frozen"), \
                    patch.object(town.gallery, "render_image", side_effect=render), \
                    patch.object(town, "card", return_value=""), patch("forage_gallery.build"):
                with self.assertRaisesRegex(RuntimeError, "interrupted dense"):
                    town.build(True)
                town.build(True)
                self.assertEqual(calls.count(("HighDensityTown", 1)), 1)
                self.assertFalse((out / "proposals-r32.json").exists())
                with patch.object(town.gallery, "render_image", side_effect=AssertionError("rerender")):
                    town.build()
                state = json.loads((out / "proposals-r32-progress.json").read_text())
                self.assertEqual(state["status"], "complete")
                self.assertEqual(len(state["completed"]), 11)
                self.assertEqual(len(json.loads((out / "proposals-r32.json").read_text())), 7)


if __name__ == "__main__":
    unittest.main()
