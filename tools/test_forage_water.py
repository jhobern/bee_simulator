"""Water-bank contact, offshore emptiness and isolated revision-38 recovery."""

import io
import json
from pathlib import Path
import re
import shutil
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET

import cairosvg
from PIL import Image, ImageChops

import forage_gallery as metadata
import water_study as water


def raster(svg):
    return Image.open(io.BytesIO(cairosvg.svg2png(bytestring=svg.encode(),
                                               output_width=800, output_height=450))).convert("RGB")


class WaterTests(unittest.TestCase):
    def test_original_catalog_and_exported_shore_modes_match(self):
        self.assertEqual(set(water.SCENES), {row[0] for row in metadata.SCENES if row[0].startswith("Water")})
        exporter = (metadata.ROOT / "src/gui/forage/gallery.rs").read_text()
        self.assertEqual(set(re.findall(r'\("(Water\w+)", Shore::\w+\)', exporter)), set(water.SCENES))
        with self.assertRaises(ValueError):
            water.render("WaterInvented", 1)

    def test_rocks_and_reeds_contact_the_actual_bank(self):
        for variant in (1, 2):
            for x, y in water.reed_roots(variant):
                self.assertTrue(water.on_bank(x, y, variant), (variant, x, y))
            for x, y, size in water.shore_rocks(variant):
                self.assertTrue(water.on_bank(x, y, variant))
                # At least half the rock footprint is supported; its outer toe
                # may overhang shallow water as an accessible perch.
                supported = sum(water.on_bank(x + size * n / 10, y, variant) for n in range(-10, 9))
                self.assertGreaterEqual(supported, 10)
            d = water.Drawing(12)
            water.near_bank(d, variant)
            self.assertNotIn("<ellipse", d.finish())

    def test_trees_are_refined_flowerless_and_do_not_change_water_pixels(self):
        for variant in (1, 2):
            with patch.object(water.trees, "blue_gum", wraps=water.trees.blue_gum) as draw:
                actual = raster(water.render("WaterDistant", variant))
            self.assertEqual(draw.call_count, 5)
            for call in draw.call_args_list:
                self.assertTrue(call.kwargs["refined"])
                self.assertFalse(call.kwargs["flowers"])
                self.assertIn(call.kwargs["species"], ("BlueGum", "BlackGum"))
                self.assertLess(call.args[2], water.far_y(call.args[1], variant))
            with patch.object(water.trees, "blue_gum"):
                bare = raster(water.render("WaterDistant", variant))
            self.assertIsNone(ImageChops.difference(actual.crop((0, 264, 800, 450)),
                                                   bare.crop((0, 264, 800, 450))).getbbox())
            self.assertIsNotNone(ImageChops.difference(actual, bare).getbbox())

    def test_no_arbitrary_stripes_or_translucent_vegetation(self):
        for scene in ("WaterNear", "WaterDistant"):
            svg = water.render(scene, 1)
            self.assertNotIn("#cbc476", svg)
            self.assertNotIn("#617d6c", svg)
            root = ET.fromstring(svg)
            ellipses = list(root.iter("{http://www.w3.org/2000/svg}ellipse"))
            # Only the original sun and three clouds; no oval tree or rock mats.
            self.assertEqual(len(ellipses), 4)

    def test_offshore_preserves_liked_palette_and_ripple_alternatives_without_land(self):
        for variant in (1, 2):
            svg = water.render("WaterOpen", variant)
            self.assertNotIn("far-shore", svg)
            self.assertNotIn("near-land", svg)
            self.assertNotIn("<ellipse", svg)
            original = raster(metadata.render("WaterOpen", variant))
            self.assertIsNone(ImageChops.difference(original, raster(svg)).getbbox())
        self.assertNotEqual(water.render("WaterOpen", 1), water.render("WaterOpen", 2))

    def test_interrupted_recovery_publication_navigation_and_corruption_guard(self):
        root = metadata.ROOT / "target/water-r38-unit-check"
        root.mkdir()
        try:
            out, calls = root / "gallery", []
            (out / "images").mkdir(parents=True)
            links = ''.join(f'<p><a href="{page}.html"><strong>{page}</strong></a></p>'
                            for page in ("town-sky", "town-details", "crop-blooms"))
            (out / "index.html").write_text("<header>" + links + "</header>")
            for scene in water.SCENES:
                Image.new("RGB", (1600, 900)).save(out / "images" / f"{scene}-0.png")

            def render(scene, variant, path, renderer=None):
                calls.append((scene, variant))
                if len(calls) == 3:
                    raise RuntimeError("interrupted")
                Image.new("RGB", (1600, 900)).save(path)

            with patch.object(water, "OUT", out), patch.object(water.gallery, "OUT", out), \
                    patch.object(water.gallery, "ROOT", root), patch.object(metadata, "OUT", out), \
                    patch.object(water.gallery, "source_digest", return_value="frozen"), \
                    patch.object(water.gallery, "render_image", side_effect=render):
                with self.assertRaisesRegex(RuntimeError, "interrupted"):
                    water.build(True)
                water.build(True)
                self.assertFalse((out / water.PAGE_NAME).exists())
                with patch.object(water.gallery, "render_image", side_effect=AssertionError("rerender")):
                    water.build()
                self.assertEqual(len(calls), 7)
                page = (out / water.PAGE_NAME).read_text()
                self.assertEqual(page.count("<article "), 9)
                self.assertEqual(page.count("<img "), 18)
                self.assertIn(links, (out / "index.html").read_text())
                catalog = json.loads((out / "proposals-r38.json").read_text())
                self.assertEqual(len(catalog), 3)
                for row in catalog:
                    self.assertEqual(row["images"], [f'{row["scene_id"]}-0',
                                                    f'{row["scene_id"]}-r38-1', f'{row["scene_id"]}-r38-2'])
                state = json.loads((out / "proposals-r38-progress.json").read_text())
                self.assertEqual(state["status"], "complete")
                self.assertEqual(len(state["completed"]), 6)
                with patch.object(water.gallery, "source_digest", return_value="changed"):
                    with self.assertRaisesRegex(ValueError, "Renderer inputs changed"):
                        water.build(True)
                Image.new("RGB", (1600, 900), "red").save(out / "images/WaterNear-r38-1.png")
                with self.assertRaisesRegex(ValueError, "Completed image changed"):
                    water.build(True)
        finally:
            shutil.rmtree(root)


if __name__ == "__main__":
    unittest.main()
