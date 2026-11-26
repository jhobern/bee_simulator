"""Focused flower quality and canopy variation regressions."""

from collections import Counter
from io import BytesIO
import json
from pathlib import Path
import random
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

import crop_bloom_study as study


class CropBloomTests(unittest.TestCase):
    def test_lavender_nonflower_drawing_is_identical_to_the_accepted_foliage(self):
        for scale in (.2, .7, 1.8):
            old, new = study.Drawing(0), study.Drawing(0)
            with patch.object(old, "flower"), patch.object(study, "lavender_spike"):
                study.previous.lavender(old, 200, 400, scale, 260005)
                study.lavender(new, 200, 400, scale, 260005)
            self.assertEqual(old.finish(), new.finish())
        for variant in (1, 2):
            with patch.object(study.gallery, "backdrop"), \
                    patch.object(study, "lavender"), patch.object(study.previous, "lavender"):
                self.assertEqual(study.render("Lavender", variant), study.previous.render("Lavender", variant))

    def test_spikes_have_irregular_tapered_three_dimensional_whorls_and_maturity(self):
        forms = []
        for seed in range(8):
            florets, length = study.lavender_florets(2.6, seed)
            self.assertEqual(florets, sorted(florets))
            self.assertGreater(len({round(item[2], 2) for item in florets}), len(florets)*.8)
            self.assertTrue(any(item[5] for item in florets))
            self.assertTrue(any(not item[5] for item in florets))
            tip = [abs(item[1]) for item in florets if item[6] > .82]
            middle = [abs(item[1]) for item in florets if .25 < item[6] < .65]
            self.assertLess(max(tip), max(middle))
            self.assertGreater(length, 9)
            self.assertLess(length, 12)
            d = study.Drawing(0)
            with patch.object(d, "ellipse") as ellipses, patch.object(d, "line", wraps=d.line) as stalks:
                study.lavender_spike(d, 2.6, seed)
            ellipses.assert_not_called()
            self.assertEqual({call.args[2:4] for call in stalks.call_args_list},
                             {(item[1], item[2]) for item in florets})
            forms.append(d.finish())
        self.assertEqual(len(set(forms)), 8)

    def test_spike_raster_is_not_the_previous_mirrored_horizontal_stripes(self):
        d = study.Drawing(0)
        d.group(200, 200, 12)
        study.lavender_spike(d, 2.6, 35200)
        d.end()
        with Image.open(BytesIO(study.gallery.cairosvg.svg2png(bytestring=d.finish().encode()))) as im:
            crop = im.getchannel("A").crop((170, 120, 230, 270))
            asymmetry = sum(abs(a-b) for a, b in zip(crop.getdata(),
                            crop.transpose(Image.Transpose.FLIP_LEFT_RIGHT).getdata()))
            self.assertGreater(asymmetry, 100000)
            widths = [sum(crop.getpixel((x, y)) > 100 for x in range(crop.width))
                      for y in range(crop.height)]
            self.assertGreater(len(set(widths)), 20)

    def test_canola_keeps_all_roots_and_has_spatial_not_screen_band_variation(self):
        for variant in (1, 2):
            positions = study.layout.field_positions(variant)
            with patch.object(study.gallery, "backdrop"), patch.object(study, "canola") as plants:
                study.render("Canola", variant)
            self.assertEqual(plants.call_count, len(positions))
            self.assertEqual([call.args[2] for call in plants.call_args_list], [p[3] for p in positions])
            near = [study.stand_conditions(x, scale, variant) for x, y, scale, _ in positions
                    if 380 < y < 455]
            self.assertGreater(max(c[0] for c in near)-min(c[0] for c in near), .20)
            self.assertGreater(max(c[1] for c in near)-min(c[1] for c in near), .24)
        # Adjacent plants share growing conditions; moving in either world
        # direction changes them without stamping screen-horizontal bands.
        here = study.stand_conditions(420, 1.2, 1)
        close = study.stand_conditions(421, 1.2, 1)
        far = study.stand_conditions(550, 1.2, 1)
        self.assertLess(sum(abs(a-b) for a, b in zip(here, close)),
                        sum(abs(a-b) for a, b in zip(here, far)))

    def test_canola_preserves_leaf_primitive_and_attaches_flowers_buds_and_pods(self):
        old_counts, new_counts = [], []
        for seed in range(20):
            old, new = study.Drawing(0), study.Drawing(0)
            with patch.object(study.previous, "canola_leaf") as old_leaves, \
                    patch.object(old, "flower") as old_flowers:
                study.previous.canola(old, random.Random(seed))
            with patch.object(study.previous, "canola_leaf") as leaves, \
                    patch.object(new, "flower") as flowers, patch.object(new, "line") as lines:
                study.canola(new, random.Random(seed), seed, (1, .65, 0))
            self.assertEqual([call.args[2:] for call in leaves.call_args_list],
                             [call.args[2:] for call in old_leaves.call_args_list])
            endpoints = {call.args[2:4] for call in lines.call_args_list}
            for call in flowers.call_args_list:
                self.assertIn(call.args[:2], endpoints)
                self.assertEqual(call.kwargs["petals"], 4)
            old_counts.append(old_flowers.call_count)
            new_counts.append(flowers.call_count)
        ratio = sum(new_counts)/sum(old_counts)
        self.assertGreater(ratio, .65)
        self.assertLess(ratio, .90)
        self.assertGreater(len(Counter(new_counts)), 5)

    def test_build_preserves_latest_town_navigation_and_reuses_four_final_images(self):
        import forage_gallery as metadata
        gallery = study.gallery
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "images").mkdir()
            for scene in study.SCENES:
                Image.new("RGB", (800, 450), "#557744").save(root / f"images/{scene}-0.png")
            link = '<p><a href="town-grounded.html"><strong>Latest towns</strong></a></p>'
            (root / "index.html").write_text("<header>"+link+"</header>")
            with patch.object(gallery, "OUT", root), patch.object(gallery, "ROOT", root), \
                    patch.object(metadata, "OUT", root), \
                    patch.object(gallery, "source_digest", return_value="bloom-inputs"), \
                    patch.object(study, "render", return_value=gallery.Drawing(0).finish()) as render:
                study.build(render_only=True)
                self.assertFalse((root / "crop-blooms.html").exists())
                study.build()
                self.assertEqual(render.call_count, 4)
            self.assertIn(link, (root / "index.html").read_text())
            self.assertEqual((root / "crop-blooms.html").read_text().count("<article "), 6)
            self.assertEqual(json.loads((root / "proposals-r35-progress.json").read_text())["status"], "complete")
            self.assertIn(Path(study.previous.__file__), study.EXTRA_PATHS)
            for path in study.previous.EXTRA_PATHS:
                self.assertIn(path, study.EXTRA_PATHS)


if __name__ == "__main__":
    unittest.main()
