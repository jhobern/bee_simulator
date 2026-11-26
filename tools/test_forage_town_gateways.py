"""Shared ground-plane, physical gateway and terrace clearance regressions."""

from io import BytesIO
import json
import math
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import cairosvg
from PIL import Image, ImageChops

import town_gateway_study as town


def raster(d):
    return Image.open(BytesIO(cairosvg.svg2png(bytestring=d.finish().encode(),
                                             output_width=800, output_height=450))).convert("RGBA")


def unproject(point, height=0):
    depth = town.FOCAL_LENGTH * (town.CAMERA_HEIGHT - height) / (point[1] - town.VP[1])
    return (point[0] - town.VP[0]) * depth / town.FOCAL_LENGTH, depth


class GatewayPerspectiveTests(unittest.TestCase):
    def test_path_tile_and_bed_depth_edges_share_vanishing_point(self):
        edges = [(town.path_edges(2)[0], town.path_edges(5)[0]),
                 (town.path_edges(2)[1], town.path_edges(5)[1])]
        for scene in town.SCENES:
            beds, patches = town.courtyard_layout(scene)
            for left, right, near, far in beds + patches:
                edges.extend((town.project(x, near), town.project(x, far)) for x in (left, right))
        for a, b in edges:
            cross = (a[0] - town.VP[0]) * (b[1] - town.VP[1]) - (a[1] - town.VP[1]) * (b[0] - town.VP[0])
            self.assertAlmostEqual(cross, 0, places=7)
        depths = town.tile_rows()
        self.assertTrue(all(abs((a - b) - .34) < 1e-8 for a, b in zip(depths, depths[1:])))
        ys = [town.project(0, depth)[1] for depth in depths[:4]]
        gaps = [b - a for a, b in zip(ys, ys[1:])]
        self.assertTrue(all(a < b < 1.5 * a for a, b in zip(gaps, gaps[1:])))

    def test_gate_is_rigid_on_a_recessed_inward_pivot_with_passage(self):
        lengths = []
        for height in (.06, town.GATE_HEIGHT):
            start = unproject(town.gate_point(0, height), height)
            end = unproject(town.gate_point(town.GATE_WIDTH, height), height)
            lengths.append(math.dist(start, end))
            self.assertGreater(start[1], town.WALL_DEPTH + town.WALL_THICKNESS)
            self.assertGreater(end[1], start[1])
            self.assertLess(town.gate_point(town.GATE_WIDTH, height)[1], town.gate_point(0, height)[1])
        for length in lengths:
            self.assertAlmostEqual(length, town.GATE_WIDTH)
        far_x = unproject(town.gate_point(town.GATE_WIDTH, .06), .06)[0]
        self.assertGreater(town.RIGHT - far_x, .85)
        for style in (1, 2):
            opening = town.aperture(style)
            shoulder_y = max(p[1] for p in opening[2:])
            shoulder_height = (296 - shoulder_y) * town.WALL_DEPTH / town.FOCAL_LENGTH
            self.assertGreater(shoulder_height, 2.0)

    def test_gate_path_never_paints_sky_and_reveals_occlude_leaf(self):
        for style in (1, 2):
            d = town.Drawing(1)
            town.gateway(d, style)
            svg = d.finish()
            self.assertLess(svg.index('data-gateway-layer="inward-leaf"'),
                            svg.index('data-gateway-layer="near-reveals"'))
            image = raster(d)
            path_pixels = [(x, y) for y in range(125, 298) for x in range(80, 176)
                           if image.getpixel((x, y))[:3] == (217, 199, 166)]
            self.assertGreater(len(path_pixels), 500)
            self.assertGreaterEqual(min(y for x, y in path_pixels), 200)
            self.assertEqual(image.getpixel((120, 165))[:3], (141, 174, 200))

    def test_plants_stay_inside_projected_beds_and_never_in_path(self):
        for scene in town.SCENES:
            beds, _ = town.courtyard_layout(scene)
            for bounds in beds:
                left, right, near, far = bounds
                for x, depth, kind, seed in town.bed_roots(bounds, 470):
                    self.assertTrue(left < x < right and near < depth < far)
                    self.assertFalse(town.LEFT <= x <= town.RIGHT)
                calls = []
                with patch.object(town.previous.previous, "garden_plant",
                                  side_effect=lambda d, x, y, *a, **k: calls.append((x, y))):
                    town.projected_bed(town.Drawing(1), bounds, 470)
                for point in calls:
                    x, depth = unproject(point, .09)
                    self.assertTrue(left < x < right and near < depth < far)
        with patch.object(town.Drawing, "flower", side_effect=AssertionError("BareTown flowered")):
            town.render("BareTown", 1)
            town.render("BareTown", 2)

    def test_trellis_posts_and_trees_share_plane_with_dedicated_bases(self):
        beds, patches = town.courtyard_layout("TownAppleBlossom")
        for x in town.TRELLIS_POSTS:
            self.assertTrue(2.78 < town.TRELLIS_DEPTH < 2.96)
            for left, right, near, far in beds:
                self.assertFalse(left < x < right and near < town.TRELLIS_DEPTH < far)
        for x in town.TRELLIS_TREES:
            self.assertTrue(any(left < x < right and near < town.TRELLIS_DEPTH < far
                                for left, right, near, far in patches))
        lines = []
        d = town.Drawing(1)
        with patch.object(d, "line", side_effect=lambda *a, **k: lines.append(a)), \
                patch.object(town.previous.previous, "espalier"):
            town.trellis(d)
        wires = [line for line in lines if line[-2:] == ("#6d7965", .8)]
        self.assertEqual(len(wires), 3)
        for wire, level in zip(wires, (54, 88, 122)):
            height = .09 + level * town.TRELLIS_DEPTH / town.FOCAL_LENGTH
            self.assertAlmostEqual(unproject(wire[:2], height)[1], town.TRELLIS_DEPTH)
            self.assertAlmostEqual(unproject(wire[2:4], height)[1], town.TRELLIS_DEPTH)

    def test_all_terrace_tree_and_planter_pixels_clear_both_pavements(self):
        mask = town.Drawing(1)
        for side in (-1, 1):
            left, right = sorted((side * town.ROAD_HALF_WIDTH, side * town.WALK_OUTER))
            town.street_quad(mask, left, right, 7.5, town.CROSS_NEAR, "#ffffff")
        town.street_quad(mask, -20, 20, town.CROSS_FAR, town.FAR_WALK, "#ffffff")
        sidewalk = raster(mask).getchannel("A")
        for depth, seeds in zip(town.TREE_DEPTHS, ((634, 824), (614, 947))):
            for side, seed in zip((-1, 1), seeds):
                d = town.Drawing(1)
                town.terrace_tree(d, side, depth, seed)
                silhouette = raster(d).getchannel("A")
                self.assertIsNone(ImageChops.multiply(silhouette, sidewalk).getbbox(), (side, depth))
            left = town.street_project(-town.TREE_SETBACK, depth)[0]
            right = town.street_project(town.TREE_SETBACK, depth)[0]
            self.assertAlmostEqual(town.STREET_VP[0] - left, right - town.STREET_VP[0])

    def test_t_junction_connects_to_cross_road_not_building(self):
        image = Image.open(BytesIO(cairosvg.svg2png(bytestring=town.terrace_scene().encode(),
                                                  output_width=800, output_height=450))).convert("RGB")
        cross_y = round(town.street_project(0, (town.CROSS_NEAR + town.CROSS_FAR) / 2)[1])
        walk_y = round(town.street_project(0, (town.CROSS_FAR + town.FAR_WALK) / 2)[1])
        self.assertEqual(image.getpixel((400, cross_y)), (137, 148, 138))
        self.assertEqual(image.getpixel((400, 350)), (137, 148, 138))
        self.assertEqual(image.getpixel((400, walk_y)), (222, 210, 181))
        self.assertNotEqual(image.getpixel((400, walk_y - 20)), (137, 148, 138))

    def test_projected_facade_windows_do_not_overlap_centred_doors(self):
        for left, right, depth in ((-15, -10.3, 11.8), (10.3, 15, 11.8), (-5.5, 5.5, town.FAR_WALK)):
            faces = []
            with patch.object(town, "polygon", side_effect=lambda d, points, fill, *a: faces.append((points, fill))):
                town.street_building(town.Drawing(1), left, right, depth, 7, "#d1c09e")
            door = next(points for points, fill in faces if fill == "#5d7568")
            dx0, dx1 = min(p[0] for p in door), max(p[0] for p in door)
            dy0, dy1 = min(p[1] for p in door), max(p[1] for p in door)
            self.assertAlmostEqual((dx0 + dx1) / 2, town.street_project((left + right) / 2, depth)[0])
            for points, fill in faces:
                if fill == "#eaddbd":
                    x0, x1 = min(p[0] for p in points), max(p[0] for p in points)
                    y0, y1 = min(p[1] for p in points), max(p[1] for p in points)
                    self.assertFalse(x0 < dx1 and x1 > dx0 and y0 < dy1 and y1 > dy0)

    def test_terrace_interruption_reuses_all_completed_gateway_images(self):
        with tempfile.TemporaryDirectory(dir=town.previous.ROOT / "target", prefix="gateway-r33-test-") as folder:
            root = Path(folder)
            out = root / "gallery"
            out.mkdir()
            (out / "index.html").write_text("<header></header>")
            calls = []

            def render(scene, variant, image, renderer=None):
                calls.append((scene, variant))
                if len(calls) == 9:
                    raise RuntimeError("terrace interrupted")
                Image.new("RGB", (1600, 900)).save(image)

            with patch.object(town, "OUT", out), patch.object(town.previous, "ROOT", root), \
                    patch.object(town.gallery, "ROOT", root), patch.object(town.gallery, "OUT", out), \
                    patch.object(town.gallery, "source_digest", return_value="frozen"), \
                    patch.object(town.gallery, "render_image", side_effect=render), \
                    patch.object(town, "publish"):
                with self.assertRaisesRegex(RuntimeError, "terrace interrupted"):
                    town.build(True)
                town.build(True)
                self.assertEqual(calls.count(("CottageGarden", 1)), 1)
                with patch.object(town.gallery, "render_image", side_effect=AssertionError("rerender")):
                    town.build()
                state = json.loads((out / "proposals-r33-progress.json").read_text())
                self.assertEqual(state["status"], "complete")
                self.assertEqual(len(state["completed"]), 9)


if __name__ == "__main__":
    unittest.main()
