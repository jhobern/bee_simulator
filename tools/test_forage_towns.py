"""Focused revision-30 garden placement, retained-layout and publication checks."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import town_garden_study as town


class TownGardenTests(unittest.TestCase):
    def test_roots_are_inset_from_beds_and_clear_of_entrance(self):
        for variant in (1, 2):
            for bounds in town.bed_bounds(variant):
                x, y, width, depth = bounds
                for xx, yy, _, _ in town.roots_for_bed(bounds, 78):
                    self.assertTrue(x + 10 < xx < x + width - 10)
                    self.assertTrue(y + 7 < yy < y + depth - 12)
                    if variant == 1:
                        left = 203 - (yy - 301) * 66 / 149
                        right = 244 + (yy - 301) * 134 / 149
                    else:
                        left = 91 + (yy - 296) * 11 / 154
                        right = 164 + (yy - 296) * 73 / 154
                    self.assertFalse(left <= xx <= right)

    def test_flowerless_gardens_never_draw_flowers(self):
        with patch.object(town.Drawing, "flower", side_effect=AssertionError("Flower in BareTown")):
            for variant in (1, 2):
                svg = town.render("BareTown", variant)
                self.assertIn('href="data:image/png;base64,', svg)

    def test_flowers_are_attached_to_drawn_stalk_tips(self):
        d = town.Drawing(1)
        flowers, lines = [], []
        with patch.object(d, "flower", side_effect=lambda x, y, *a, **k: flowers.append((x, y))), \
                patch.object(d, "line", side_effect=lambda x, y, xx, yy, *a, **k: lines.append((xx, yy))):
            town.garden_plant(d, 0, 0, 1, 471, flowers=True)
        self.assertGreater(len(flowers), 0)
        self.assertTrue(all(tip in lines for tip in flowers))

    def test_terrace_beds_and_tree_extents_clear_road(self):
        for x, y, scale in ((331, 303, .27), (518, 306, .29), (252, 362, .43), (582, 365, .43)):
            center = x + town.TERRACE_SHIFT[x]
            # A conservative 125-unit crown covers the corrected cherry renderer.
            for yy in range(round(y - 205 * scale), round(y + 7)):
                if yy < 278:
                    continue
                left = 348 - (yy - 278) * 168 / 172
                right = 471 + (yy - 278) * 144 / 172
                extent = max(23, 125 * scale) if yy < y - 65 * scale else 23
                self.assertTrue(center + extent < left or center - extent > right)

    def test_square_upper_planters_converge_and_are_behind_trees(self):
        for old, new in town.SQUARE_BACK_BEDS.items():
            self.assertLess(abs(new + 43 - 400), abs(old + 43 - 400))
        svg = town.dense_scene(3)
        back = svg.index('<rect x="190" y="291"')
        central = svg.index('<rect x="207" y="350"')
        self.assertLess(back, central)

    def test_retained_courtyard_and_helpers_are_unchanged(self):
        original = town.towns.scene(2)
        old_bed, old_tree = town.towns.garden_bed, town.towns.corrected_tree
        self.assertEqual(original, town.dense_scene(2))
        self.assertIs(old_bed, town.towns.garden_bed)
        self.assertIs(old_tree, town.towns.corrected_tree)
        with patch.object(town.towns, "scene", side_effect=ValueError("failed renderer")):
            with self.assertRaises(ValueError):
                town.dense_scene(1)
        self.assertIs(old_bed, town.towns.garden_bed)
        self.assertIs(old_tree, town.towns.corrected_tree)

    def test_publication_associates_supplements_without_new_originals(self):
        with tempfile.TemporaryDirectory(dir=town.ROOT / "target", prefix="town-catalog-test-") as directory:
            out = Path(directory)
            (out / "index.html").write_text("<header></header>")
            with patch.object(town, "OUT", out), patch.object(town, "card", return_value="<article></article>"), \
                    patch("forage_gallery.build"):
                town.publish()
            catalog = json.loads((out / "proposals-r30.json").read_text())
            self.assertEqual(len(catalog), 6)
            self.assertEqual({row["scene_id"] for row in catalog}, set(town.SCENES))
            self.assertEqual([len(row["images"]) for row in catalog], [3, 3, 3, 3, 2, 2])
            page = (out / "town-gardens.html").read_text()
            self.assertIn('<div id="Apartment">', page)
            self.assertNotIn('data-set="r30-Apartment"', page)

    def test_interrupted_batch_resumes_and_publishes_without_rerender(self):
        with tempfile.TemporaryDirectory(dir=town.ROOT / "target", prefix="town-recovery-test-") as directory:
            root = Path(directory)
            out = root / "gallery"
            out.mkdir()
            (out / "index.html").write_text("<header></header>")
            calls = []

            def raster(scene, variant, path, renderer=None):
                calls.append((scene, variant))
                if len(calls) == 2:
                    raise RuntimeError("interrupted")
                town.gallery.Image.new("RGB", (1600, 900)).save(path)

            with patch.object(town, "ROOT", root), patch.object(town, "OUT", out), \
                    patch.object(town.gallery, "ROOT", root), patch.object(town.gallery, "OUT", out), \
                    patch.object(town.gallery, "source_digest", return_value="frozen-town-source"), \
                    patch.object(town.gallery, "render_image", side_effect=raster), \
                    patch.object(town, "card", return_value=""), patch("forage_gallery.build"):
                with self.assertRaisesRegex(RuntimeError, "interrupted"):
                    town.build(render_only=True)
                checkpoint = out / "proposals-r30-progress.json"
                self.assertEqual(json.loads(checkpoint.read_text())["status"], "failed")
                town.build(render_only=True)
                self.assertEqual(json.loads(checkpoint.read_text())["status"], "rendered")
                self.assertFalse((out / "proposals-r30.json").exists())
                with patch.object(town.gallery, "render_image", side_effect=AssertionError("rerender")):
                    town.build()
                state = json.loads(checkpoint.read_text())
                self.assertEqual(state["status"], "complete")
                self.assertEqual(len(state["completed"]), 10)
                self.assertEqual(calls.count(("CottageGarden", 1)), 1)


if __name__ == "__main__":
    unittest.main()
