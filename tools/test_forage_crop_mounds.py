"""Regression tests for visible crop foliage, separate from nominal attachments."""

from io import BytesIO
import json
from pathlib import Path
import random
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

import crop_mound_study as study


def leaf_mask(leaves):
    drawing = study.Drawing(0)
    drawing.group(200, 200, 4)
    for leaf in leaves:
        study.layout.curved_leaf(drawing, *leaf)
    drawing.end()
    png = study.gallery.cairosvg.svg2png(bytestring=drawing.finish().encode())
    with Image.open(BytesIO(png)) as image:
        return image.getchannel("A")


def basal_stalk_cover(mask, stalks):
    values = []
    for curve in stalks:
        for t in (0, .1, .2):
            x, y = (round(200+v*4) for v in study.gallery.trees.at(curve, t))
            values.append(sum(mask.crop((x-6, y-6, x+7, y+7)).getdata())/(169*255))
    return sum(values)/len(values)


class CropMoundTests(unittest.TestCase):
    def test_mound_redistributes_existing_leaves_around_internal_flowering_axes(self):
        for scale in (.2, .7, 1.5):
            old_shoots, old_leaves, old_flowers = study.previous.lavender_structure(scale, 32)
            supports, stalks, leaves, flowers = study.lavender_structure(scale, 32)
            self.assertEqual(flowers, old_flowers)
            self.assertEqual(len(leaves), len(old_leaves))
            self.assertEqual(sorted(leaf[2:] for leaf in leaves),
                             sorted(leaf[2:] for leaf in old_leaves))
            self.assertGreater(len(supports), len(stalks), "A leafy subshrub needs vegetative shoots")
            for support, stalk, flower in zip(supports, stalks, flowers):
                self.assertNotEqual(stalk[0], support[-1])
                self.assertEqual(stalk[0], study.gallery.trees.at(support, .63))
                self.assertEqual(stalk[-1], flower[0])
                self.assertLess(stalk[0][1], -15)

    def test_actual_foliage_screens_stalk_bases_more_than_the_old_terminal_pairs(self):
        for scale in (.2, 1):
            for seed in (32, 260005):
                old_shoots, old_leaves, _ = study.previous.lavender_structure(scale, seed)
                _, stalks, leaves, _ = study.lavender_structure(scale, seed)
                old_cover = basal_stalk_cover(leaf_mask(old_leaves), [s[1] for s in old_shoots])
                new_cover = basal_stalk_cover(leaf_mask(leaves), stalks)
                self.assertGreater(new_cover, old_cover*1.2)
                self.assertGreater(new_cover, .3 if scale < .35 else .6)

    def test_canola_blades_no_longer_form_the_same_large_planar_leaf_at_both_nodes(self):
        masks = []
        for upper in (False, True):
            d = study.Drawing(0)
            study.canola_leaf(d, (200, 200), 55, 28, 6, upper)
            with Image.open(BytesIO(study.gallery.cairosvg.svg2png(
                    bytestring=d.finish().encode(), output_width=1600, output_height=900))) as image:
                masks.append(image.getchannel("A"))
        lower_box, upper_box = [mask.getbbox() for mask in masks]
        areas = [sum(i*n for i, n in enumerate(mask.histogram())) for mask in masks]
        self.assertLess(areas[1], areas[0]*.5)
        self.assertLess(upper_box[3]-upper_box[1], lower_box[3]-lower_box[1])
        old = study.Drawing(0)
        study.layout.previous.lobed_leaf(old, (200, 200), 55, 28, 6, "#88a47c")
        with Image.open(BytesIO(study.gallery.cairosvg.svg2png(
                bytestring=old.finish().encode(), output_width=1600, output_height=900))) as image:
            old_area = sum(i*n for i, n in enumerate(image.getchannel("A").histogram()))
        self.assertLess(areas[0], old_area*.65)
        self.assertGreater(areas[0], old_area*.2)

    def test_canola_change_is_only_foliage_not_flower_amounts_stems_or_planting(self):
        for seed in (12, 268000, 286056):
            rendered = []
            for draw in (study.previous.canola, study.canola):
                d = study.Drawing(0)
                with patch.object(study.layout.previous, "lobed_leaf"), patch.object(study, "canola_leaf"):
                    draw(d, random.Random(seed))
                rendered.append(d.finish())
            self.assertEqual(*rendered)
        for species, plant in (("Canola", "canola"), ("Lavender", "lavender")):
            for variant in (1, 2):
                with patch.object(study.gallery, "backdrop"), \
                        patch.object(study.previous, plant), patch.object(study, plant):
                    self.assertEqual(study.render(species, variant),
                                     study.previous.render(species, variant))
        with self.assertRaises(ValueError):
            study.render("Poppy", 1)

    def test_recoverable_publication_preserves_town_and_crop_navigation(self):
        import forage_gallery as metadata
        gallery = study.gallery
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "images").mkdir()
            for scene in study.SCENES:
                Image.new("RGB", (800, 450), "#557744").save(root / f"images/{scene}-0.png")
            links = ['<p><a href="town-gardens.html"><strong>Towns</strong></a></p>',
                     '<p><a href="connected-crops.html"><strong>Earlier crops</strong></a></p>']
            (root / "index.html").write_text("<header>"+"".join(links)+"</header>")
            (root / "town-gardens.html").write_text("Preserved town artwork")
            with patch.object(gallery, "OUT", root), patch.object(gallery, "ROOT", root), \
                    patch.object(metadata, "OUT", root), \
                    patch.object(gallery, "source_digest", return_value="mound-inputs"), \
                    patch.object(study, "render", return_value=gallery.Drawing(0).finish()) as render:
                study.build(render_only=True)
                self.assertFalse((root / "crop-mounds.html").exists())
                study.build()
                study.build()
                self.assertEqual(render.call_count, 4)
            index = (root / "index.html").read_text()
            for link in links:
                self.assertEqual(index.count(link), 1)
            self.assertEqual(index.count('href="crop-mounds.html"'), 1)
            self.assertEqual((root / "town-gardens.html").read_text(), "Preserved town artwork")
            self.assertEqual((root / "crop-mounds.html").read_text().count("<article "), 6)
            self.assertEqual(json.loads((root / "proposals-r31-progress.json").read_text())["status"], "complete")


if __name__ == "__main__":
    unittest.main()
