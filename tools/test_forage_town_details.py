"""R36 scene geometry, preserved plants and checkpointed publication."""

from collections import Counter
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image, ImageChops

import town_detail_study as town
from test_forage_town_gateways import raster


class TownDetailTests(unittest.TestCase):
    def test_paving_modules_start_beyond_a_shared_projected_edging(self):
        joints = list(town.paving_joints())
        for side, boundary in ((-1, town.gateway.LEFT), (1, town.gateway.RIGHT)):
            distances = sorted(side * (x - boundary) for x in joints if side * (x - boundary) > 0)
            self.assertAlmostEqual(distances[0], town.EDGE_WIDTH + town.PAVER_WIDTH)
            self.assertTrue(all(abs(b - a - town.PAVER_WIDTH) < 1e-8 for a, b in zip(distances, distances[1:])))
        polygons = []
        with patch.object(town, "polygon", side_effect=lambda d, points, fill: polygons.append((points, fill))):
            town.ground(town.Drawing(1))
        path = next(points for points, fill in polygons if fill == "#d9c7a6")
        edging = [points for points, fill in polygons if fill == "#b8a17d"]
        self.assertEqual(path[:2], list(town.gateway.path_edges(town.gateway.WALL_DEPTH)))
        self.assertEqual(edging[0][1], path[0])
        self.assertEqual(edging[1][0], path[1])

    def test_private_path_stops_but_gate_geometry_is_unchanged_in_both_styles(self):
        for style in (1, 2):
            old, new = town.Drawing(1), town.Drawing(1)
            town.ORIGINAL_GATEWAY(old, style)
            town.entrance(new, style)
            old_leaf = next(i for i, p in enumerate(old.parts) if 'data-gateway-layer="inward-leaf"' in p)
            new_leaf = next(i for i, p in enumerate(new.parts) if 'data-gateway-layer="open-leaf"' in p)
            self.assertEqual([p.replace("inward-leaf", "open-leaf") for p in old.parts[old_leaf:]],
                             new.parts[new_leaf:])
            self.assertNotIn('fill="#d9c7a6"', "".join(new.parts))
            # The distant aperture is green rather than the old path's shrinking beige wedge.
            pixel = tuple(round(v) for v in town.project((town.gateway.LEFT + town.gateway.RIGHT) / 2, 5))
            self.assertEqual(raster(old).getpixel(pixel)[:3], (217, 199, 166))
            self.assertNotEqual(raster(new).getpixel(pixel)[:3], (217, 199, 166))

    def test_short_espalier_beds_contain_root_contacts_and_keep_complete_borders(self):
        old = town.previous.courtyard_layout("TownAppleBlossom")[1]
        new = town.courtyard_layout("TownAppleBlossom")[1]
        for x, before, after in zip(town.gateway.TRELLIS_TREES, old, new):
            left, right, near, far = after
            self.assertTrue(left < x < right and near < town.gateway.TRELLIS_DEPTH < far)
            self.assertLess(far - near, (before[3] - before[2]) * .6)
            d = town.Drawing(1)
            lines = []
            original_line = d.line
            with patch.object(d, "line", side_effect=lambda *args: (lines.append(args), original_line(*args))):
                town.previous.projected_bed(d, after, None, soil="#788752")
            top = [town.project(xx, z, .09) for xx, z in
                   ((left, far), (right, far), (right, near), (left, near))]
            for a, b in zip(top, top[1:] + top[:1]):
                self.assertTrue(any(line[:4] == (*a, *b) for line in lines))
            root = tuple(round(v) for v in town.project(x, town.gateway.TRELLIS_DEPTH, .09))
            self.assertEqual(raster(d).getpixel(root)[:3], (120, 135, 82))

    def test_round_pots_preserve_top_and_plants_with_a_curved_lower_profile(self):
        calls = []
        images = []
        for renderer in (town.plants.pot, town.pot):
            d = town.Drawing(1)
            with patch.object(town.plants, "garden_plant", side_effect=lambda *a, **k: calls.append((a[1:], k))):
                renderer(d, 100, 100, 25, 214, True)
            images.append(raster(d))
        self.assertEqual(calls[0], calls[1])
        self.assertNotEqual(images[0].getpixel((116, 131))[3], images[1].getpixel((116, 131))[3])
        self.assertGreater(images[1].getpixel((100, 133))[3], 0)
        d = town.Drawing(1)
        town.pot(d, 100, 100, 25, 214, True)
        self.assertIn(" C", "".join(d.parts))

    def test_all_retained_botanical_calls_and_post_shoes_unchanged(self):
        for scene in town.SCENES:
            records = []
            for render in (town.previous.render, town.render):
                calls = []
                with patch.object(town.plants, "garden_plant",
                                  side_effect=lambda d, *a, **kw: calls.append((a, tuple(kw.items())))), \
                        patch.object(town.plants, "espalier",
                                     side_effect=lambda d, *a: calls.append(("espalier", a))):
                    render(scene, 2)
                records.append(Counter(calls))
            self.assertEqual(records[0], records[1], scene)
        with patch.object(town.Drawing, "flower", side_effect=AssertionError("BareTown flowers")):
            town.render("BareTown", 2)

    def test_closer_foreground_still_clears_every_concrete_and_building_pixel(self):
        ground = town.Drawing(1)
        town.previous.street_ground(ground)
        town.street_buildings(ground)
        background = raster(ground).convert("RGB")
        forbidden = Image.new("L", background.size)
        forbidden.putdata([0 if pixel == (129, 146, 93) else 255 for pixel in background.getdata()])
        for i, depth in enumerate(town.gateway.TREE_DEPTHS):
            for side, seed in zip((-1, 1), ((634, 824), (614, 947))[i]):
                d = town.Drawing(1)
                town.previous.terrace_tree(d, side, depth, seed)
                self.assertIsNone(ImageChops.multiply(raster(d).getchannel("A"), forbidden).getbbox())
        for side in (-1, 1):
            d = town.Drawing(1)
            town.previous.terrace_flowers(d, side)
            self.assertIsNone(ImageChops.multiply(raster(d).getchannel("A"), forbidden).getbbox())
        depth, inner, _ = town.SIDE_ROWS[-1]
        self.assertGreater(town.street_project(-inner, depth)[0] - town.street_project(-12.9, depth)[0], 60)

    def test_partywalls_are_hidden_and_roofs_are_behind_continuous_facades(self):
        row = town.far_buildings()
        self.assertTrue(all(a[1] == b[0] for a, b in zip(row, row[1:])))
        self.assertLess(town.street_project(row[0][0], row[0][2])[0], 0)
        self.assertGreater(town.street_project(row[-1][1], row[-1][2])[0], 800)
        calls = []
        with patch.object(town, "building", side_effect=lambda d, *a, **k: calls.append((a, k))):
            town.street_buildings(town.Drawing(1))
        self.assertTrue(all(kw == {"facade": False, "party": True} for _, kw in calls[:9]))
        self.assertTrue(all(kw == {"shell": False, "party": True} for _, kw in calls[9:18]))
        d = town.Drawing(1)
        for args in row:
            town.building(d, *args, party=True)
        self.assertNotIn('fill="#8b8878"', "".join(d.parts))
        for args in row:
            old, new = town.Drawing(1), town.Drawing(1)
            town.gateway.street_building(old, *args)
            town.building(new, *args)
            self.assertEqual(Counter(old.parts), Counter(new.parts),
                             "Doors/windows and their centered spacing must be retained")

    def test_interrupted_final_render_reuses_images_and_preserves_index_navigation(self):
        import forage_gallery as metadata
        with tempfile.TemporaryDirectory(dir=town.gallery.ROOT / "target", prefix="town-r36-test-") as folder:
            root, calls = Path(folder), []
            out = root / "gallery"
            (out / "images").mkdir(parents=True)
            link = '<p><a href="crop-blooms.html"><strong>Crop r35</strong></a></p>'
            (out / "index.html").write_text("<header>" + link + "</header>")
            for scene in town.SCENES:
                for variant in (1, 2):
                    Image.new("RGB", (1600, 900)).save(out / "images" / f"{scene}-r34-{variant}.png")
            Image.new("RGB", (1600, 900)).save(out / "images/Terrace-r34-1.png")

            def render(scene, variant, image, renderer=None):
                calls.append((scene, variant))
                if len(calls) == 9:
                    raise RuntimeError("interrupted terrace")
                Image.new("RGB", (1600, 900)).save(image)

            with patch.object(town, "OUT", out), patch.object(town.gallery, "OUT", out), \
                    patch.object(town.gallery, "ROOT", root), patch.object(metadata, "OUT", out), \
                    patch.object(town.gallery, "source_digest", return_value="frozen"), \
                    patch.object(town.gallery, "render_image", side_effect=render):
                with self.assertRaisesRegex(RuntimeError, "interrupted terrace"):
                    town.build(True)
                town.build(True)
                self.assertFalse((out / "town-details.html").exists())
                with patch.object(town.gallery, "render_image", side_effect=AssertionError("rerender")):
                    town.build()
                self.assertEqual(len(calls), 10)
                self.assertIn(link, (out / "index.html").read_text())
                self.assertEqual((out / "town-details.html").read_text().count("<article "), 18)
                state = json.loads((out / "proposals-r36-progress.json").read_text())
                self.assertEqual(state["status"], "complete")
                self.assertEqual(len(state["completed"]), 9)
                with patch.object(town.gallery, "source_digest", return_value="changed"):
                    with self.assertRaisesRegex(ValueError, "Renderer inputs changed"):
                        town.build(True)


if __name__ == "__main__":
    unittest.main()
