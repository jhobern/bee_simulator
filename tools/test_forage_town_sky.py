"""Exact backdrop registration and strictly sky-only r37 recovery."""

import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import cairosvg
from PIL import Image, ImageChops

import town_sky_study as town


def raster(svg):
    return Image.open(io.BytesIO(cairosvg.svg2png(bytestring=svg.encode(),
                                               output_width=1600, output_height=900))).convert("RGB")


class TownSkyTests(unittest.TestCase):
    def test_exact_backdrop_pixels_not_aperture_gradient_and_only_one_primitive_changes(self):
        for style in (1, 2):
            old, new = town.previous.Drawing(1), town.previous.Drawing(1)
            for d in (old, new):
                town.previous.gateway.previous.backdrop(d, "BareTown")
            # Use the actual embedded image alone, with the same viewport/raster scale.
            image_part = next(p for p in new.parts if p.startswith("<image "))
            reference = town.previous.Drawing(1)
            reference.add(image_part)
            town.ORIGINAL_ENTRANCE(old, style)
            town.entrance(new, style)
            differences = [(a, b) for a, b in zip(old.parts, new.parts) if a != b]
            self.assertEqual(len(old.parts), len(new.parts))
            self.assertEqual(len(differences), 1)
            self.assertIn('fill="#8daec8"', differences[0][0])
            self.assertEqual(differences[0][1], image_part)
            expected, before, after = raster(reference.finish()), raster(old.finish()), raster(new.finish())
            for point in ((240, 322), (260, 338), (275, 352)):
                self.assertNotEqual(before.getpixel(point), expected.getpixel(point))
                self.assertEqual(after.getpixel(point), expected.getpixel(point))
            delta = ImageChops.difference(before, after)
            box = delta.getbbox()
            self.assertIsNotNone(box)
            self.assertGreaterEqual(box[0], 160)
            self.assertLessEqual(box[2], 350)
            self.assertLessEqual(box[3], 401)

    def test_all_species_and_flowerless_variants_preserve_every_other_svg_byte(self):
        for scene in town.SCENES:
            for variant in (1, 2):
                old = town.previous.render(scene, variant)
                new = town.render(scene, variant)
                import re
                sky = re.search(r'<rect x="80" y="125" width="95" height="180" fill="#8daec8"[^>]*/>', old)
                backdrop = re.search(r'<image href="data:image/png;base64,[^>]*/>', old)
                self.assertIsNotNone(sky)
                self.assertIsNotNone(backdrop)
                self.assertEqual(new, old.replace(sky[0], backdrop[0], 1))
        self.assertEqual(town.render("Terrace", 1), town.previous.render("Terrace", 1))

    def test_interruption_reuse_publication_navigation_and_fingerprint(self):
        import forage_gallery as metadata
        with tempfile.TemporaryDirectory(dir=town.gallery.ROOT / "target", prefix="sky-r37-test-") as folder:
            root, calls = Path(folder), []
            out = root / "gallery"
            (out / "images").mkdir(parents=True)
            links = ''.join(f'<p><a href="{page}.html"><strong>{page}</strong></a></p>'
                            for page in ("town-details", "crop-blooms"))
            (out / "index.html").write_text("<header>" + links + "</header>")
            for scene in town.SCENES:
                for variant in (1, 2):
                    Image.new("RGB", (1600, 900)).save(out / "images" / f"{scene}-r36-{variant}.png")

            def render(scene, variant, path, renderer=None):
                calls.append((scene, variant))
                if len(calls) == 3:
                    raise RuntimeError("interrupted")
                Image.new("RGB", (1600, 900)).save(path)

            with patch.object(town, "OUT", out), patch.object(town.gallery, "OUT", out), \
                    patch.object(town.gallery, "ROOT", root), patch.object(metadata, "OUT", out), \
                    patch.object(town.gallery, "source_digest", return_value="frozen"), \
                    patch.object(town.gallery, "render_image", side_effect=render):
                with self.assertRaisesRegex(RuntimeError, "interrupted"):
                    town.build(True)
                town.build(True)
                self.assertFalse((out / town.PAGE_NAME).exists())
                with patch.object(town.gallery, "render_image", side_effect=AssertionError("rerender")):
                    town.build()
                self.assertEqual(len(calls), 9)
                self.assertIn(links, (out / "index.html").read_text())
                self.assertEqual((out / town.PAGE_NAME).read_text().count("<article "), 16)
                state = json.loads((out / "proposals-r37-progress.json").read_text())
                self.assertEqual(state["status"], "complete")
                self.assertEqual(len(state["completed"]), 8)
                with patch.object(town.gallery, "source_digest", return_value="changed"):
                    with self.assertRaisesRegex(ValueError, "Renderer inputs changed"):
                        town.build(True)


if __name__ == "__main__":
    unittest.main()
