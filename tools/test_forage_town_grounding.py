"""Visible soil contacts, all-surface clearance and immutable r34 recovery."""

from collections import Counter
from io import BytesIO
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import cairosvg
from PIL import Image, ImageChops

import town_grounding_study as town
from test_forage_town_gateways import raster


class GroundingTests(unittest.TestCase):
    def test_hidden_box_faces_do_not_cover_soil_beneath_roots(self):
        bounds = (9.75, 10.1, 2.36, 2.75)
        images = []
        for draw in (town.previous.projected_bed, town.projected_bed):
            d = town.Drawing(1)
            draw(d, bounds, None)
            images.append(raster(d))
        points = [tuple(round(v) for v in town.project(x, depth, .09))
                  for x, depth, _, _ in town.previous.bed_roots(bounds, 472)]
        soil = (98, 93, 64)
        old_hidden = [p for p in points if images[0].getpixel(p)[:3] != soil]
        self.assertTrue(old_hidden, "The regression must exercise the old overpaint defect")
        self.assertTrue(all(images[1].getpixel(p)[:3] == soil for p in points))
        for scene in town.SCENES:
            for bounds in town.courtyard_layout(scene)[0]:
                d = town.Drawing(1)
                town.projected_bed(d, bounds, None)
                image = raster(d)
                for x, depth, _, _ in town.previous.bed_roots(bounds, 470):
                    px, py = (round(v) for v in town.project(x, depth, .09))
                    if 0 <= px < 800 and 0 <= py < 450:
                        self.assertEqual(image.getpixel((px, py))[:3], soil)

    def test_retained_plant_calls_unchanged_and_removed_strips_leave_no_plants(self):
        plant = town.previous.previous.previous
        for scene in town.SCENES:
            recorded = []
            for renderer in (town.previous.render, town.render):
                calls = []
                with patch.object(plant, "garden_plant",
                                  side_effect=lambda d, *a, **k: calls.append((a, tuple(sorted(k.items()))))):
                    renderer(scene, 2)
                recorded.append(Counter(calls))
            self.assertFalse(recorded[1] - recorded[0], scene)
            if scene != "CottageGarden":
                self.assertTrue(recorded[0] - recorded[1], scene)
            self.assertTrue(all(bounds[0] < 9 for bounds in town.courtyard_layout(scene)[0]))
        with patch.object(town.Drawing, "flower", side_effect=AssertionError("BareTown flowered")):
            town.render("BareTown", 1)
            town.render("BareTown", 2)

    def test_post_shoes_are_grounded_without_a_planter_and_wires_still_join(self):
        d = town.Drawing(1)
        lines, shoes = [], []
        with patch.object(town, "projected_bed", side_effect=AssertionError("post planter")), \
                patch.object(d, "line", side_effect=lambda *a, **k: lines.append(a)), \
                patch.object(d, "ellipse", side_effect=lambda *a, **k: shoes.append(a)), \
                patch.object(town.previous.previous.previous, "espalier"):
            town.trellis(d)
        self.assertEqual([shoe[:2] for shoe in shoes],
                         [town.project(x, town.previous.TRELLIS_DEPTH) for x in town.previous.TRELLIS_POSTS])
        wires = [line for line in lines if line[-2:] == ("#6d7965", .8)]
        self.assertEqual(len(wires), 3)
        for wire, level in zip(wires, (54, 88, 122)):
            height = .09 + level * town.previous.TRELLIS_DEPTH / town.previous.FOCAL_LENGTH
            self.assertEqual(wire[:2], town.project(town.previous.TRELLIS_POSTS[0], town.previous.TRELLIS_DEPTH, height))
            self.assertEqual(wire[2:4], town.project(town.previous.TRELLIS_POSTS[1], town.previous.TRELLIS_DEPTH, height))

    def test_gates_are_pixel_identical_and_new_description_corrects_old_label(self):
        for style in (1, 2):
            images = []
            for renderer in (town.previous.render, town.render):
                svg = renderer("BareTown", style)
                images.append(Image.open(BytesIO(cairosvg.svg2png(
                    bytestring=svg.encode(), output_width=800, output_height=450))).convert("RGB"))
            self.assertIsNone(ImageChops.difference(images[0].crop((80, 125, 180, 298)),
                                                   images[1].crop((80, 125, 180, 298))).getbbox())
        self.assertIn("description was inaccurate", town.PAGE)
        self.assertIn("appearance and swing are unchanged", town.PAGE)
        self.assertTrue(all("inward" not in label for labels in town.SCENES.values() for label in labels))

    def test_every_tree_and_flowerbox_pixel_clears_all_non_garden_surfaces(self):
        ground = town.Drawing(1)
        town.street_ground(ground)
        town.street_buildings(ground)
        background = raster(ground).convert("RGB")
        forbidden = Image.new("L", background.size)
        forbidden.putdata([0 if pixel == (129, 146, 93) else 255 for pixel in background.getdata()])
        for index, depth in enumerate(town.previous.TREE_DEPTHS):
            for side, seed in zip((-1, 1), ((634, 824), (614, 947))[index]):
                d = town.Drawing(1)
                town.terrace_tree(d, side, depth, seed)
                self.assertIsNone(ImageChops.multiply(raster(d).getchannel("A"), forbidden).getbbox(),
                                  ("tree, planter, concrete or facade conflict", side, depth))
            self.assertAlmostEqual(400 - town.street_project(-town.TREE_SETBACK, depth)[0],
                                   town.street_project(town.TREE_SETBACK, depth)[0] - 400)
        for side in (-1, 1):
            d = town.Drawing(1)
            town.terrace_flowers(d, side)
            self.assertIsNone(ImageChops.multiply(raster(d).getchannel("A"), forbidden).getbbox(),
                              ("flowerbox conflict", side))

    def test_pavement_turns_connect_and_far_city_covers_full_frontage(self):
        d = town.Drawing(1)
        town.street_ground(d)
        image = raster(d).convert("RGB")
        for side in (-1, 1):
            # A continuous L-route through the corner, not two disconnected rectangles.
            route = [(side * 5.2, z) for z in (15, 22, 25.6)]
            route += [(side * x, 25.6) for x in (5.2, 7, 12, 20, 30)]
            for x, depth in route:
                point = tuple(round(v) for v in town.street_project(x, depth))
                if 0 <= point[0] < 800:
                    self.assertEqual(image.getpixel(point), (222, 210, 181))
        buildings = []
        with patch.object(town.previous, "street_building", side_effect=lambda d, *args: buildings.append(args)):
            town.street_buildings(town.Drawing(1))
        frontage = [b for b in buildings if b[2] == town.FAR_WALK]
        self.assertGreater(len(frontage), 5)
        self.assertLess(town.street_project(frontage[0][0], town.FAR_WALK)[0], 0)
        self.assertGreater(town.street_project(frontage[-1][1], town.FAR_WALK)[0], 800)
        self.assertTrue(all(a[1] == b[0] for a, b in zip(frontage, frontage[1:])))
        for left, right, depth, height, color in frontage:
            faces = []
            with patch.object(town.previous, "polygon",
                              side_effect=lambda d, points, fill, *a: faces.append((points, fill))):
                town.previous.street_building(town.Drawing(1), left, right, depth, height, color)
            door = next(points for points, fill in faces if fill == "#5d7568")
            dx0, dx1 = min(p[0] for p in door), max(p[0] for p in door)
            dy0, dy1 = min(p[1] for p in door), max(p[1] for p in door)
            self.assertAlmostEqual((dx0 + dx1) / 2, town.street_project((left + right) / 2, depth)[0])
            for points, fill in faces:
                if fill == "#eaddbd":
                    self.assertFalse(min(p[0] for p in points) < dx1 and max(p[0] for p in points) > dx0
                                     and min(p[1] for p in points) < dy1 and max(p[1] for p in points) > dy0)

    def test_interrupted_terrace_reuses_completed_courtyards_and_frozen_publication(self):
        with tempfile.TemporaryDirectory(dir=town.gallery.ROOT / "target", prefix="grounding-r34-test-") as folder:
            root, calls = Path(folder), []
            out = root / "gallery"
            out.mkdir()

            def render(scene, variant, image, renderer=None):
                calls.append((scene, variant))
                if len(calls) == 9:
                    raise RuntimeError("terrace interrupted")
                Image.new("RGB", (1600, 900)).save(image)

            with patch.object(town, "OUT", out), patch.object(town.gallery, "ROOT", root), \
                    patch.object(town.gallery, "OUT", out), \
                    patch.object(town.gallery, "source_digest", return_value="frozen"), \
                    patch.object(town.gallery, "render_image", side_effect=render), patch.object(town, "publish"):
                with self.assertRaisesRegex(RuntimeError, "terrace interrupted"):
                    town.build(True)
                town.build(True)
                self.assertEqual(calls.count(("CottageGarden", 1)), 1)
                with patch.object(town.gallery, "render_image", side_effect=AssertionError("rerender")):
                    town.build()
                state = json.loads((out / "proposals-r34-progress.json").read_text())
                self.assertEqual(state["status"], "complete")
                self.assertEqual(len(state["completed"]), 9)


if __name__ == "__main__":
    unittest.main()
