"""Run with python3 -m unittest discover -s tools -p 'test_forage_gallery.py'."""

from collections import Counter
from copy import deepcopy
from functools import partial
from http.client import HTTPConnection
from http.server import HTTPServer
import json
from pathlib import Path
import random
import tempfile
import threading
import unittest
from unittest.mock import patch

from serve_forage_gallery import Chooser, new_review, single_pass, validate_review

MANIFEST = [
    {"id": f"scene-{i}", "title": f"Scene {i}", "options": ["Current", "A", "B"]}
    for i in range(35)
]


class ReviewTests(unittest.TestCase):
    def test_single_pass_covers_each_scene_with_shuffled_options(self):
        review = new_review(MANIFEST, random.Random(23))
        self.assertEqual(len(review["trials"]), 35)
        self.assertEqual(Counter(t["scene_id"] for t in review["trials"]),
                         {row["id"]: 1 for row in MANIFEST})
        for trial in review["trials"]:
            self.assertEqual(sorted(trial["order"]), [1, 2, 3])
        self.assertGreater(len({tuple(t["order"]) for t in review["trials"]}), 1)
        self.assertEqual(validate_review(review, MANIFEST), review)

    def test_old_repeats_are_archived_without_losing_votes_or_notes(self):
        old = legacy_review()
        old["trials"][35]["choice"] = 2
        old["history"] = [{"scene_id": old["trials"][35]["scene_id"], "option": 2}]
        old["image_feedback"] = {"scene-0-0": {"likes": "Keep the canopy"}}
        serialized = json.dumps(old)
        revised = single_pass(validate_review(old, MANIFEST))
        self.assertEqual(len(revised["trials"]), 35)
        self.assertEqual(revised["trials"][0]["choice"], 2)
        self.assertEqual(revised["image_feedback"], old["image_feedback"])
        revised["history"].append({"new": "entry"})
        self.assertEqual(json.dumps(revised["previous_review"]), serialized)
        self.assertIs(single_pass(revised), revised)

    def test_rejects_malformed_saved_review(self):
        for bad_order in [[1, 1, 2], [1, "2", 3], [True, 2, 3]]:
            review = new_review(MANIFEST, random.Random(1))
            review["trials"][0]["order"] = bad_order
            with self.assertRaises(ValueError):
                validate_review(review, MANIFEST)


class TreeArtTests(unittest.TestCase):
    def test_banksia_spikes_have_attached_stalks_and_individual_styles_not_bars(self):
        import math
        import blue_gum_study as study
        renders = []
        for seed in (23, 24, 23):
            drawing = study.Drawing(0)
            before = drawing.rng.getstate()
            with patch.object(drawing, "line", wraps=drawing.line) as lines, \
                    patch.object(drawing, "flower", wraps=drawing.flower) as legacy_flower:
                study.banksia_spike(drawing, (42, 73), -1, seed)
            legacy_flower.assert_not_called()
            self.assertEqual(lines.call_args_list[0].args[:2], (42, 73))
            styles = [call.args for call in lines.call_args_list[1:]]
            self.assertGreater(len(styles), 40)
            self.assertTrue(all(math.dist(line[:2], line[2:4]) < 1.1 for line in styles))
            self.assertGreater(len({round(line[1], 1) for line in styles}), 35)
            self.assertGreater(len({line[4] for line in styles}), 1)
            self.assertEqual(drawing.rng.getstate(), before)
            renders.append(drawing.finish())
        self.assertEqual(renders[0], renders[2])
        self.assertNotEqual(renders[0], renders[1])

    def test_banksia_focus_reuses_images_and_preserves_other_studies(self):
        from PIL import Image
        import blue_gum_study as study
        import forage_gallery as gallery
        import town_study
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            assets = root / "images"
            assets.mkdir()
            for variant in (1, 2):
                Image.new("RGB", (1600, 900), "#336633").save(assets / f"Banksia-r18-{variant}.png")
            for name in ("tree-sheet.html", "blue-gum-focus.html", "high-density-town.html"):
                (root / name).write_text(f"Previous {name}")
            old = {p: p.read_bytes() for p in root.rglob("*") if p.is_file()}
            with patch.object(study, "OUT", root), patch.object(gallery, "OUT", root), \
                    patch.object(study, "scene", return_value=gallery.Drawing(0).finish()) as scene, \
                    patch.object(study, "build_sheet", side_effect=AssertionError("Other trees")), \
                    patch.object(study, "build_improvements", side_effect=AssertionError("Legacy trees")), \
                    patch.object(study, "build", side_effect=AssertionError("Old study")), \
                    patch.object(town_study, "build", side_effect=AssertionError("Towns")), \
                    patch.object(gallery, "render", side_effect=AssertionError("Full gallery")):
                study.build_focus((2, 1), species="Banksia")
                self.assertEqual([(c.args, c.kwargs) for c in scene.call_args_list],
                                 [((v,), {"species": "Banksia", "refined": True, "banksia_spikes": True})
                                  for v in (2, 1)])
                generated = {p: p.read_bytes() for p in assets.iterdir()}
                study.build_focus((2, 1), species="Banksia")
                self.assertEqual(scene.call_count, 2)
                for path, data in generated.items():
                    self.assertEqual(path.read_bytes(), data)
            for path, data in old.items():
                self.assertEqual(path.read_bytes(), data)
            manifest = json.loads((root / "manifest.json").read_text())
            for row in manifest:
                self.assertEqual(row["images"], gallery.image_ids(row["id"]))
                for image in gallery.banksia_image_ids(row["id"]):
                    self.assertIn(image, row["preview_images"])
            page = (root / "banksia-focus.html").read_text()
            self.assertEqual(page.count("<article>"), 4)
            self.assertIn('data-image="Banksia-r18-2"', page)
            self.assertIn('data-image="Banksia-r19-2"', page)
            self.assertIn('href="banksia-focus.html"', (root / "index.html").read_text())
            with Image.open(assets / "Banksia-r19-2.png") as full, \
                    Image.open(assets / "Banksia-r19-2-flowers-crop.png") as crop:
                self.assertEqual(full.size, (1600, 900))
                self.assertEqual(crop.tobytes(), full.crop((790, 150, 970, 320)).tobytes())

    def test_new_banksia_spikes_are_opt_in_and_reach_distant_trees(self):
        import blue_gum_study as study
        for enabled in (False, True):
            drawing = study.Drawing(0)
            with patch.object(study, "banksia_spike") as spikes, \
                    patch.object(drawing, "flower") as legacy:
                study.angled_flowers(drawing, (42, 73), -1, 2.3, 23, "Banksia", banksia_spikes=enabled)
            self.assertEqual(spikes.called, enabled)
            self.assertEqual(legacy.called, not enabled)
            with patch.object(study, "blue_gum") as tree:
                study.scene(2, species="Banksia", refined=True, banksia_spikes=enabled)
            self.assertEqual(len(tree.call_args_list), 21)
            self.assertTrue(all(c.kwargs["banksia_spikes"] == enabled for c in tree.call_args_list))

    def test_refined_trees_hide_spray_stems_and_keep_species_leaf_forms(self):
        import blue_gum_study as study
        curve = ((80, 100), (90, 105), (95, 112))
        for species in study.TREE_SPECIES:
            drawing = study.Drawing(0)
            with patch.object(study, "branch") as stems, \
                    patch.object(drawing, "frond", wraps=drawing.frond) as frond, \
                    patch.object(drawing, "leaf", wraps=drawing.leaf) as broad_leaf, \
                    patch.object(study, "leaf", wraps=study.leaf) as gum_leaf:
                study.sprig(drawing, curve, 23, species=species, flowers=False, refined=True)
            stems.assert_not_called()
            if species in study.GUM_SPECIES:
                self.assertTrue(gum_leaf.called)
                broad_leaf.assert_not_called()
                frond.assert_not_called()
            elif species == "Wattle":
                self.assertTrue(frond.called)
                broad_leaf.assert_not_called()
                gum_leaf.assert_not_called()
            else:
                kind = "banksia" if species == "Banksia" else "oval" if species == "Leatherwood" else "orchard"
                self.assertTrue(broad_leaf.called)
                self.assertTrue(all(call.args[-1] == kind for call in broad_leaf.call_args_list))
                frond.assert_not_called()
                gum_leaf.assert_not_called()

    def test_flower_angles_vary_repeatably_about_their_attachment_nodes(self):
        import re
        import blue_gum_study as study
        for species in study.TREE_SPECIES:
            angles = []
            for seed in range(12):
                def draw():
                    drawing = study.Drawing(0)
                    with patch.object(study, "blossom", wraps=study.blossom) as gum_flower:
                        study.angled_flowers(drawing, (42, 73), 1, 1.65, seed, species)
                    if species in study.GUM_SPECIES:
                        self.assertEqual(gum_flower.call_args.args[1], (0, 0))
                    return drawing.finish()
                svg = draw()
                self.assertEqual(svg, draw())
                self.assertIn('translate(42 73)', svg)
                match = re.search(r'<g transform="rotate\(([-\d.]+)\) scale\(1 ([-\d.]+)\)">', svg)
                self.assertIsNotNone(match)
                angles.append(float(match[1]))
                self.assertTrue(0.75 <= float(match[2]) <= 1)
            self.assertLess(min(angles), -10)
            self.assertGreater(max(angles), 10)
            if species in study.GUM_SPECIES:
                self.assertGreater(max(angles) - min(angles), 100)
            if species == "Banksia":
                self.assertTrue(all(abs(angle) <= 28 for angle in angles))

    def test_blue_gum_sheet_changes_only_the_approved_trees_flowers(self):
        import blue_gum_study as study
        renders = []
        with patch.object(study, "blossom"), patch.object(study, "angled_flowers"):
            for refined in (False, True):
                drawing = study.Drawing(0)
                study.blue_gum(drawing, 400, 370, 1, 2, 23, species="BlueGum", refined=refined)
                renders.append(drawing.finish())
        self.assertEqual(renders[0], renders[1])

    def test_refined_scene_reaches_foreground_and_background_without_changing_layout(self):
        import blue_gum_study as study
        for species in study.TREE_SPECIES:
            layouts = []
            for refined in (False, True):
                with patch.object(study, "blue_gum") as tree:
                    study.scene(2, species=species, refined=refined)
                layouts.append([call.args[1:] for call in tree.call_args_list])
                self.assertTrue(all(call.kwargs["refined"] == refined for call in tree.call_args_list))
                self.assertTrue(all(call.kwargs["species"] == species for call in tree.call_args_list))
            self.assertEqual(layouts[0], layouts[1])

    def test_tree_sheet_build_preserves_prior_images_and_only_renders_requested_candidates(self):
        from PIL import Image
        import blue_gum_study as study
        import forage_gallery as gallery
        import town_study
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            assets = root / "images"
            assets.mkdir()
            for species in study.TREE_SPECIES:
                revision = 17 if species == "BlueGum" else 9
                Image.new("RGB", (800, 450), "#336633").save(assets / f"{species}-r{revision}-2.png")
            old = {p: p.read_bytes() for p in assets.iterdir()}
            with patch.object(study, "OUT", root), patch.object(gallery, "OUT", root), \
                    patch.object(study, "scene", return_value=gallery.Drawing(0).finish()) as scene, \
                    patch.object(study, "build_improvements", side_effect=AssertionError("Legacy trees")), \
                    patch.object(study, "build", side_effect=AssertionError("Old blue gum")), \
                    patch.object(town_study, "build", side_effect=AssertionError("Towns")), \
                    patch.object(gallery, "render", side_effect=AssertionError("Full gallery")):
                study.build_sheet()
                expected = {(species, variant) for species in study.TREE_SPECIES
                            for variant in ((2,) if species == "BlueGum" else (1, 2))}
                actual = {(call.kwargs["species"], call.args[0]) for call in scene.call_args_list}
                self.assertEqual(actual, expected)
                self.assertEqual(scene.call_count, 17)
                self.assertTrue(all(call.kwargs["refined"] for call in scene.call_args_list))
                generated = {p: p.read_bytes() for p in assets.iterdir()}
                study.build_sheet()
                self.assertEqual(scene.call_count, 17)
                for path, data in generated.items():
                    self.assertEqual(path.read_bytes(), data)
            for path, data in old.items():
                self.assertEqual(path.read_bytes(), data)
            manifest = json.loads((root / "manifest.json").read_text())
            for row in manifest:
                self.assertEqual(row["images"], gallery.image_ids(row["id"]))
                for image in gallery.sheet_image_ids(row["id"]):
                    self.assertIn(image, row["preview_images"])
                    with Image.open(assets / f"{image}.png") as full:
                        self.assertEqual(full.size, (1600, 900))
            page = (root / "tree-sheet.html").read_text()
            self.assertEqual(page.count("<article>"), 26)
            self.assertIn('data-image="BlueGum-r17-2"', page)
            self.assertIn('data-image="BlueGum-r18-2"', page)
            self.assertIn('href="tree-sheet.html"', (root / "index.html").read_text())
            with Image.open(assets / "Wattle-r18-2.png") as full, \
                    Image.open(assets / "Wattle-r18-2-sheet-crop.png") as crop:
                self.assertEqual(crop.tobytes(), full.crop((490, 110, 1240, 530)).tobytes())

    def test_lateral_spray_sources_are_deep_in_the_crown_without_moving_top_sources(self):
        from io import BytesIO
        from PIL import Image
        import blue_gum_study as study
        lobe = (100, 100, 44, 32)
        for seed in range(6):
            drawing = study.Drawing(0)
            backing = study.crown_mass(drawing, 100, 100, 44 * 0.88, 32 * 0.88, seed, "BlueGum")
            with Image.open(BytesIO(study.cairosvg.svg2png(bytestring=drawing.finish().encode()))) as image:
                alpha = image.getchannel("A")
            for target in ((50, 100), (150, 100), (60, 110), (140, 110), (70, 110), (130, 110)):
                spray = study.hanging_shoot(target, lobe, backing, seed)
                for dx in (-6, 0, 6):
                    for dy in (-6, 0, 6):
                        self.assertEqual(alpha.getpixel((round(spray[0][0] + dx), round(spray[0][1] + dy))), 255)
            for target in ((70, 50), (100, 50), (130, 50)):
                self.assertEqual(study.hanging_shoot(target, lobe, backing, seed)[0],
                                 study.crown_source(target, lobe, backing))

    def test_blue_gum_flowers_are_smaller_more_frequent_and_painted_over_leaves(self):
        import blue_gum_study as study
        lobe = (100, 100, 44, 32)
        shoots = study.branching_shoots(((60, 125), (90, 110), (100, 100)),
                                        lobe, 23, study.BLUE_GUM_SHOOT_COUNT, species="BlueGum")
        events, leaf_nodes = [], set()
        sprig = study.sprig

        def paint_sprig(*args, **kwargs):
            events.append("leaves")
            nodes = sprig(*args, **kwargs)
            leaf_nodes.update(nodes)
            return nodes

        def paint_blossom(d, node, side, radius):
            events.append("flower")
            self.assertIn(node, leaf_nodes)
            self.assertLess(radius, 2.8)

        with patch.object(study, "sprig", side_effect=paint_sprig), \
                patch.object(study, "blossom", side_effect=paint_blossom) as flowers:
            study.canopy_surface(study.Drawing(0), lobe, shoots, 23, "BlueGum")
            self.assertGreater(flowers.call_count, 14)
            self.assertTrue(all(event == "leaves" for event in events[:len(shoots)]))
            self.assertTrue(all(event == "flower" for event in events[len(shoots):]))
            flowers.reset_mock()
            study.canopy_surface(study.Drawing(0), lobe, shoots, 23, "BlueGum", flowers=False)
            flowers.assert_not_called()

    def test_blue_gum_sprays_keep_internal_sources_without_visible_main_stems(self):
        from io import BytesIO
        from PIL import Image
        import blue_gum_study as study
        lobe = (100, 100, 44, 32)
        for seed in range(12):
            shoots = study.branching_shoots(((60, 125), (90, 110), (100, 100)),
                                            lobe, seed, study.BLUE_GUM_SHOOT_COUNT, species="BlueGum")
            drawing = study.Drawing(0)
            with patch.object(study, "sprig") as sprays, patch.object(study, "branch") as branches:
                study.canopy_surface(drawing, lobe, shoots, seed, "BlueGum", flowers=False)
            # Only the actual opaque crown has been painted: no stems or leaves can mask a bad source.
            with Image.open(BytesIO(study.cairosvg.svg2png(bytestring=drawing.finish().encode()))) as image:
                alpha = image.getchannel("A")
            branches.assert_not_called()
            self.assertEqual(len(sprays.call_args_list), len(shoots))
            for j, spray in enumerate(sprays.call_args_list):
                exposed = spray.args[1]
                backing = study.crown_mass(study.Drawing(0), 100, 100, 44 * 0.88, 32 * 0.88, seed, "BlueGum")
                original = study.hanging_shoot(shoots[j][2], lobe, backing, seed * 101 + j)
                source = original[0]
                for dx, dy in ((0, 0), (-1, -1), (1, -1), (-1, 1), (1, 1)):
                    self.assertEqual(alpha.getpixel((round(source[0] + dx), round(source[1] + dy))), 255)
                self.assertLessEqual(exposed[0][1], exposed[1][1])
                self.assertLess(exposed[1][1], exposed[2][1])
                with patch.object(study, "branch") as terminal, patch.object(study, "leaf") as leaves:
                    nodes = study.sprig(study.Drawing(0), exposed, seed, flowers=False)
                terminal.assert_not_called()
                self.assertEqual(leaves.call_args.args[1], nodes[-1])
                self.assertEqual(leaves.call_args.kwargs["petiole"], 0)

    def test_upper_leaves_move_up_without_changing_droop_or_side_placement(self):
        from blue_gum_study import upper_leaf_curve
        lobe = (100, 100, 44, 32)
        top = ((100, 73), (110, 76), (115, 86))
        raised = upper_leaf_curve(top, lobe)
        self.assertLess(raised[0][1], top[0][1])
        for before, after in zip(top, raised):
            self.assertEqual(before[0], after[0])
            self.assertEqual(before[1] - after[1], top[0][1] - raised[0][1])
        for side in (((70, 98), (60, 103), (55, 112)), ((130, 94), (142, 97), (145, 108))):
            self.assertEqual(upper_leaf_curve(side, lobe), side)

    def test_other_gum_sprays_retain_their_main_stems(self):
        import blue_gum_study as study
        with patch.object(study, "branch") as stems:
            study.sprig(study.Drawing(0), ((0, 0), (10, 5), (15, 15)), 23, species="WhiteGum")
        stems.assert_called_once()

    def test_blue_gum_leaf_blades_droop_after_all_leaf_rotations(self):
        import math
        import re
        import xml.etree.ElementTree as ET
        from blue_gum_study import BLUE_GUM_SHOOT_COUNT, branching_shoots, canopy_surface
        from forage_gallery import Drawing
        namespace = "{http://www.w3.org/2000/svg}"
        lobe = (100, 100, 44, 32)
        for seed in range(20):
            drawing = Drawing(0)
            shoots = branching_shoots(((60, 125), (90, 110), (100, 100)),
                                      lobe, seed, BLUE_GUM_SHOOT_COUNT, species="BlueGum")
            canopy_surface(drawing, lobe, shoots, seed, "BlueGum")
            sides = set()
            for group in ET.fromstring(drawing.finish()).iter(f"{namespace}g"):
                rotation = re.fullmatch(r"rotate\(([^)]+)\)", group.get("transform", ""))
                if not rotation:
                    continue
                angle = math.radians(float(rotation[1]))
                path = next(p for p in group.findall(f"{namespace}path") if p.get("fill") != "none")
                points = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", path.attrib["d"])]
                bx, by, _, _, tx, ty = points[:6]
                sides.add(bx > 0)
                # SVG's positive y axis points down. Check blade and whole attachment.
                self.assertGreater((tx - bx) * math.sin(angle) + (ty - by) * math.cos(angle), 0)
                self.assertGreater(tx * math.sin(angle) + ty * math.cos(angle), 0)
            self.assertEqual(sides, {False, True})

    def test_rendered_blue_gum_leaves_cover_upper_and_intermediate_surface(self):
        from io import BytesIO
        from PIL import Image
        import blue_gum_study as study
        crown_mass = study.crown_mass
        for seed in (23, 51, 712):
            drawing = study.Drawing(0)
            lobe = (100, 100, 44, 32)
            shoots = study.branching_shoots(((60, 125), (90, 110), (100, 100)),
                                            lobe, seed, study.BLUE_GUM_SHOOT_COUNT, species="BlueGum")
            with patch.object(study, "crown_mass", side_effect=lambda d, *args: crown_mass(study.Drawing(0), *args)), \
                    patch.object(study, "branch"):
                study.canopy_surface(drawing, lobe, shoots, seed, "BlueGum", flowers=False)
            with Image.open(BytesIO(study.cairosvg.svg2png(bytestring=drawing.finish().encode()))) as image:
                alpha = image.getchannel("A")
                for y in (78, 92, 106):
                    for x in (71, 90, 109):
                        pixels = list(alpha.crop((x, y, x + 19, y + 14)).getdata())
                        coverage = sum(p > 127 for p in pixels) / len(pixels)
                        self.assertGreater(coverage, 0.55, (seed, x, y))

    def test_focused_build_only_renders_blue_gum_and_preserves_existing_images(self):
        from PIL import Image
        import blue_gum_study as study
        import forage_gallery as gallery
        import town_study
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            assets = root / "images"
            assets.mkdir()
            reference = assets / "BlueGum-r16-2.png"
            Image.new("RGB", (800, 450), "#336633").save(reference)
            (assets / "BlueGum-r10-2.png").write_bytes(b"earlier drooping leaves")
            (assets / "BlueGum-r11-2.png").write_bytes(b"earlier twig revision")
            (assets / "BlueGum-r12-2.png").write_bytes(b"earlier source revision")
            (assets / "BlueGum-r13-2.png").write_bytes(b"earlier flower revision")
            (assets / "BlueGum-r14-2.png").write_bytes(b"earlier stemless revision")
            (assets / "BlueGum-r15-2.png").write_bytes(b"earlier upper foliage revision")
            (root / "blue-gum-focus.html").write_text("Previous revision 16 comparison")
            untouched = assets / "HighDensityTown-r4-1.png"
            untouched.write_bytes(b"previous artwork")
            before = {p: p.read_bytes() for p in assets.iterdir()}
            with patch.object(study, "OUT", root), patch.object(gallery, "OUT", root), \
                    patch.object(study, "scene", return_value=gallery.Drawing(0).finish()) as scene, \
                    patch.object(study, "build_improvements", side_effect=AssertionError("All species")), \
                    patch.object(study, "build", side_effect=AssertionError("Old study")), \
                    patch.object(town_study, "build", side_effect=AssertionError("Towns")), \
                    patch.object(gallery, "render", side_effect=AssertionError("Full gallery")):
                study.build_focus()
                scene.assert_called_once_with(2, species="BlueGum")
                candidate = assets / "BlueGum-r17-2.png"
                rendered = candidate.read_bytes()
                study.build_focus()
                scene.assert_called_once()
                self.assertEqual(candidate.read_bytes(), rendered)
            for path, data in before.items():
                self.assertEqual(path.read_bytes(), data)
            manifest = json.loads((root / "manifest.json").read_text())
            for row in manifest:
                self.assertEqual(row["images"], gallery.image_ids(row["id"]))
                expected = gallery.preview_image_ids(row["id"])
                self.assertEqual(row["preview_images"], expected + (
                    [f"BlueGum-r{revision}-2" for revision in range(10, 18)]
                    if row["id"] == "BlueGum" else []))
            page = (root / "blue-gum-focus.html").read_text()
            self.assertIn('href="images/BlueGum-r17-2.png"', page)
            self.assertIn('data-image="BlueGum-r16-2"', page)
            self.assertIn('data-image="BlueGum-r17-2"', page)
            self.assertEqual((root / "blue-gum-focus-r16.html").read_text(), "Previous revision 16 comparison")
            with Image.open(reference) as full, Image.open(assets / "BlueGum-r16-2-canopy-crop.png") as crop:
                self.assertEqual(crop.tobytes(), full.crop((245, 0, 620, 202)).tobytes())
            with Image.open(candidate) as full, Image.open(assets / "BlueGum-r17-2-canopy-crop.png") as crop:
                self.assertEqual(full.size, (1600, 900))
                self.assertEqual(crop.size, (750, 404))
                self.assertEqual(crop.tobytes(), full.crop((490, 0, 1240, 404)).tobytes())

    def test_leaf_shoots_fork_at_separate_points_on_the_supporting_limb(self):
        from blue_gum_study import at, branching_shoots
        limb = ((-60, 44), (-21, 11), (0, 0))
        for count in (6, 8, 12, 16, 20, 24):
            shoots = branching_shoots(limb, (0, 0, 100, 53), 23, count)
            roots = [shoot[0] for shoot in shoots]
            self.assertEqual(len(set(roots)), count)
            self.assertNotIn((0, 0), roots)
            for i, root in enumerate(roots):
                self.assertEqual(root, at(limb, 0.18 + 0.46 * (i + 0.5) / count))

    def test_canopy_shoots_reach_every_edge_and_still_fill_the_interior(self):
        from blue_gum_study import branching_shoots
        for seed in range(20):
            shoots = branching_shoots(((-40, 30), (-10, 15), (0, 0)), (0, 0, 40, 30), seed, 24)
            tips = [(curve[2][0] / 40, curve[2][1] / 30) for curve in shoots]
            for axis in (0, 1):
                self.assertLess(min(p[axis] for p in tips), -1)
                self.assertGreater(max(p[axis] for p in tips), 1)
            self.assertTrue(any(x*x + y*y < 0.4 for x, y in tips))

    def test_canopy_clumps_are_painted_in_depth_order_with_distinct_depths(self):
        import blue_gum_study
        from forage_gallery import Drawing
        with patch.object(blue_gum_study, "canopy_surface") as surface:
            blue_gum_study.blue_gum(Drawing(0), 400, 370, 1, 2, 23)
        depths = [call.args[-1] for call in surface.call_args_list]
        self.assertEqual(depths, sorted(depths))
        self.assertGreater(max(depths) - min(depths), 0.5)

    def test_exposed_twig_is_the_exact_end_of_its_hidden_parent_branch(self):
        from blue_gum_study import at, branch_tip
        curve = ((-50, 30), (-20, -40), (45, -25))
        tip = branch_tip(curve, 0.4)
        for t in (0, 0.25, 0.7, 1):
            for actual, expected in zip(at(tip, t), at(curve, 0.4 + 0.6 * t)):
                self.assertAlmostEqual(actual, expected)

    def test_foreground_tree_is_added_to_a_complete_row_and_distant_roots_are_on_grass(self):
        import blue_gum_study
        layouts = []
        for variant in (1, 2):
            with patch.object(blue_gum_study, "blue_gum") as tree:
                blue_gum_study.scene(variant)
                layouts.append([call.args[1:4] for call in tree.call_args_list])
        row = lambda layout: sorted(p for p in layout if p[2] >= 0.5 and p[1] < 350)
        self.assertEqual(row(layouts[0]), row(layouts[1]))
        self.assertEqual(len(layouts[1]), len(layouts[0]) + 1)
        for layout in layouts:
            self.assertTrue(all(y >= 260 for _, y, scale in layout if scale < 0.5))

    def test_revised_orchards_bypass_the_road_and_legacy_neighbour_background(self):
        import forage_gallery
        import blue_gum_study
        with patch.object(forage_gallery, "tree_scene", side_effect=AssertionError("Legacy orchard road")), \
                patch.object(blue_gum_study, "blue_gum") as tree:
            for species in ("AppleBlossom", "CherryBlossom"):
                for variant in (1, 2):
                    tree.reset_mock()
                    forage_gallery.render(species, variant, revised=True)
                    self.assertGreater(len(tree.call_args_list), 20)
                    self.assertTrue(all(call.kwargs["species"] == species for call in tree.call_args_list))

    def test_bark_markings_are_repeatable_per_tree_but_not_repeated_between_trees(self):
        from blue_gum_study import bark_marks
        from forage_gallery import Drawing

        def marks(seed):
            drawing = Drawing(0)
            bark_marks(drawing, ((0, -7), (-9, -115), (3, -188)),
                       "BlueGum", ("#a1aa96", "#dbdcc5"), seed)
            return drawing.finish()

        self.assertEqual(marks(23), marks(23))
        self.assertEqual(len({marks(seed) for seed in (23, 44, 79, 91)}), 4)

    def test_distant_trees_are_muted_but_do_not_show_the_backdrop_through(self):
        from io import BytesIO
        import cairosvg
        from PIL import Image
        import blue_gum_study

        def tree(d, x, y, *args, **kwargs):
            d.rect(x, y - 20, 20, 20, "#284e42")

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "images").mkdir()
            renders = []
            with patch.object(blue_gum_study, "OUT", root), patch.object(blue_gum_study, "blue_gum", tree):
                for backdrop in ("black", "white"):
                    Image.new("RGB", (800, 450), backdrop).save(root / "images/BareGrass-0.png")
                    data = cairosvg.svg2png(bytestring=blue_gum_study.scene(1).encode())
                    with Image.open(BytesIO(data)) as image:
                        renders.append(image.convert("RGB"))
            self.assertEqual(renders[0].getpixel((51, 253)), renders[1].getpixel((51, 253)))
            self.assertNotEqual(renders[0].getpixel((10, 400)), renders[1].getpixel((10, 400)))
            self.assertTrue(all(c > original for c, original in
                                zip(renders[0].getpixel((51, 253)), (40, 78, 66))))


def legacy_review():
    base = new_review(MANIFEST, random.Random(7))
    base["version"] = 2
    base["trials"] = [
        {**trial, "round": round_index, "id": f"{round_index}-{trial['scene_id']}"}
        for round_index in [1, 2, 3] for trial in base["trials"]
    ]
    return base


class ConnectedCropArtTests(unittest.TestCase):
    def test_every_lavender_stalk_has_its_own_terminal_leaf_pair_at_all_detail_levels(self):
        from io import BytesIO
        from PIL import Image
        import connected_crop_study as study
        for scale in (.15, .34, .35, 1, 2):
            shoots, leaves, _ = study.lavender_structure(scale, 32)
            for curve, stalk in shoots:
                self.assertEqual(curve[-1], stalk[0])
                collar = [leaf for leaf in leaves if leaf[0] == stalk[0]]
                self.assertEqual(len(collar), 2)
                self.assertLess(collar[0][4], 0)
                self.assertGreater(collar[1][4], 0)
                # Verify rendered foliage touches the junction, not just the
                # mathematical shoot: a displaced transform also breaks this.
                d = study.Drawing(0)
                d.group(200, 200, 4)
                for leaf in collar:
                    study.previous.curved_leaf(d, *leaf)
                d.end()
                with Image.open(BytesIO(study.gallery.cairosvg.svg2png(
                        bytestring=d.finish().encode()))) as image:
                    x, y = (round(200+coordinate*4) for coordinate in stalk[0])
                    self.assertGreater(max(image.getchannel("A").crop(
                        (x-3, y-3, x+4, y+4)).getdata()), 128)

    def test_lavender_preserves_shoot_and_flower_geometry_but_layers_foliage_over_supports(self):
        import connected_crop_study as study
        for scale in (.2, 1, 1.8):
            old = study.Drawing(0)
            with patch.object(study.gallery, "twig") as twigs, \
                    patch.object(study.previous, "curved_leaf") as leaves, \
                    patch.object(old, "flower") as flowers:
                study.previous.lavender(old, 0, 0, scale, 32)
            shoots, new_leaves, new_flowers = study.lavender_structure(scale, 32)
            self.assertEqual([call.args[1] for call in twigs.call_args_list],
                             [curve for pair in shoots for curve in pair])
            self.assertEqual([call.args[3:] for call in leaves.call_args_list],
                             [leaf[2:] for leaf in new_leaves])
            self.assertEqual([call.args[2] for call in flowers.call_args_list],
                             [flower[2] for flower in new_flowers])
            order = []
            d = study.Drawing(0)
            with patch.object(study.gallery, "twig", side_effect=lambda *a: order.append("stem")), \
                    patch.object(study.previous, "curved_leaf", side_effect=lambda *a: order.append("leaf")), \
                    patch.object(d, "flower", side_effect=lambda *a: order.append("flower")):
                study.lavender(d, 0, 0, scale, 32)
            self.assertEqual(order, sorted(order, key=("stem", "leaf", "flower").index))

    def test_canola_retains_connections_flowers_and_leaves_with_less_support_stroke_area(self):
        from io import BytesIO
        from PIL import Image
        import connected_crop_study as study
        for seed in (12, 268000):
            structures, blooms, foliage, stalks, coverage = [], [], [], [], []
            for draw in (study.previous.canola, study.canola):
                d = study.Drawing(0)
                d.group(400, 400, 3)
                with patch.object(study.gallery, "twig", wraps=study.gallery.twig) as branches, \
                        patch.object(study.previous.previous, "lobed_leaf") as leaves, \
                        patch.object(d, "flower") as flowers, patch.object(d, "ellipse"), \
                        patch.object(d, "line", wraps=d.line) as lines:
                    draw(d, random.Random(seed))
                d.end()
                structures.append([call.args[1] for call in branches.call_args_list])
                blooms.append([(call.args, call.kwargs) for call in flowers.call_args_list])
                foliage.append([call.args[1:] for call in leaves.call_args_list])
                stalks.append([call.args[:4] for call in lines.call_args_list])
                with Image.open(BytesIO(study.gallery.cairosvg.svg2png(
                        bytestring=d.finish().encode()))) as image:
                    coverage.append(sum(i*n for i, n in enumerate(image.getchannel("A").histogram())))
            self.assertEqual(structures[0], structures[1])
            self.assertEqual(blooms[0], blooms[1])
            self.assertEqual(foliage[0], foliage[1])
            self.assertEqual(stalks[0], stalks[1])
            self.assertGreater(coverage[1]/coverage[0], .45)
            self.assertLess(coverage[1]/coverage[0], .65)
            for flower, _ in blooms[1]:
                self.assertIn(flower[:2], [line[2:] for line in stalks[1]])

    def test_followup_preserves_both_compositions_and_rejects_unrelated_species(self):
        import connected_crop_study as study
        for species in study.SCENES:
            old_name = "lavender" if species == "Lavender" else "canola"
            for variant in (1, 2):
                with patch.object(study.gallery, "backdrop"), \
                        patch.object(study.previous, old_name), patch.object(study, old_name):
                    self.assertEqual(study.render(species, variant), study.previous.render(species, variant))
        for species in ("Poppy", "Tulip", "WhiteClover"):
            with self.assertRaises(ValueError):
                study.render(species, 1)

    def test_followup_renders_only_four_images_and_reuses_them_when_publishing(self):
        from PIL import Image
        import connected_crop_study as study
        import forage_gallery as metadata
        gallery = study.gallery
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "images").mkdir()
            for scene in study.SCENES:
                Image.new("RGB", (800, 450), "#557744").save(root / f"images/{scene}-0.png")
            (root / "crop-structure.html").write_text("Accepted poppy/tulip shading")
            with patch.object(gallery, "OUT", root), patch.object(gallery, "ROOT", root), \
                    patch.object(metadata, "OUT", root), \
                    patch.object(gallery, "source_digest", return_value="connected-crops") as fingerprint, \
                    patch.object(study, "render", return_value=gallery.Drawing(0).finish()) as render:
                study.build(render_only=True)
                self.assertFalse((root / "connected-crops.html").exists())
                study.build()
                self.assertEqual(render.call_count, 4)
                self.assertIn(Path(study.previous.__file__), fingerprint.call_args.args[0])
                self.assertIn(Path(study.previous.previous.__file__), fingerprint.call_args.args[0])
            self.assertEqual((root / "crop-structure.html").read_text(), "Accepted poppy/tulip shading")
            self.assertEqual((root / "connected-crops.html").read_text().count("<article "), 6)
            state = json.loads((root / "proposals-r27-progress.json").read_text())
            self.assertEqual(state["status"], "complete")
            self.assertEqual(len(state["completed"]), 4)


class CropStructureArtTests(unittest.TestCase):
    def test_projection_preserves_row_alignment_at_roots_and_canopy_to_both_edges(self):
        import crop_structure_study as study
        for species in ("Lavender", "Poppy", "Tulip"):
            for variant in (1, 2):
                positions = study.row_positions(species, variant)
                self.assertEqual(positions, sorted(positions, key=lambda p: p[1]))
                height = study.CAMERA_HEIGHT if variant == 1 else 150
                vanishing_x = 400 if variant == 1 else 320
                for x, y, scale, row, _ in positions:
                    center, width = study.row_geometry(row, y, species, variant)
                    self.assertLessEqual(abs(x-center), width*.101)
                    self.assertAlmostEqual((y-study.HORIZON)/height, scale)
                    # A vertical plant's crown projects to the same vanishing
                    # point as its root, including rows far outside the centre.
                    head_y = y-50*scale
                    self.assertAlmostEqual((head_y-study.HORIZON)/(height-50), scale)
                    self.assertAlmostEqual((x-vanishing_x)/scale,
                                           (x-vanishing_x)*(height-50)/(head_y-study.HORIZON))
                for low, high in ((278, 300), (400, 450)):
                    xs = [x for x, y, *_ in positions if low <= y <= high]
                    self.assertLess(min(xs), 20)
                    self.assertGreater(max(xs), 780)
                self.assertTrue(any(y > 450 for _, y, *_ in positions),
                                "Offscreen roots must still supply visible foreground crowns")
                depths = [{round(y, 5) for _, y, _, r, _ in positions if r == row}
                          for row in (-1, 0, 1)]
                self.assertFalse(depths[0] & depths[1] & depths[2])

    def test_lavender_leaves_curve_from_shoot_nodes_with_coherent_angles(self):
        import crop_structure_study as study
        drawing = study.Drawing(0)
        with patch.object(study.gallery, "twig", wraps=study.gallery.twig) as stems, \
                patch.object(study, "curved_leaf") as leaves, \
                patch.object(drawing, "flower"), patch.object(drawing, "ellipse") as ellipse:
            study.lavender(drawing, 400, 400, 1, 32)
        ellipse.assert_not_called()
        shoots = [call.args[1] for call in stems.call_args_list[::2]]
        nodes = [study.gallery.trees.at(curve, .23+j*.145) for curve in shoots for j in range(5)]
        for first, second in zip(leaves.call_args_list[::2], leaves.call_args_list[1::2]):
            self.assertIn(first.args[1], nodes)
            self.assertEqual(first.args[1], second.args[1])
            self.assertLess(second.args[2]-first.args[2], 67)
            self.assertLess(first.args[5], 0)
            self.assertGreater(second.args[5], 0)
        leaf = study.Drawing(0)
        study.curved_leaf(leaf, (0, 0), 20, 10, .8, 2, "#789080")
        self.assertIn(" C", leaf.finish())

    def test_cups_keep_species_identity_with_variable_height_angle_and_shading(self):
        import crop_structure_study as study
        for species in ("Poppy", "Tulip"):
            heights, forms = set(), set()
            for seed in range(10):
                drawing = study.Drawing(0)
                with patch.object(study, "cup", wraps=study.cup) as cup:
                    study.flower_plant(drawing, species, 0, 0, 1, seed, 0)
                if cup.called:
                    heights.add(cup.call_args.args[1][1])
                    self.assertEqual(cup.call_args.args[-1], species == "Poppy")
                    forms.add(drawing.finish())
            self.assertGreater(len(heights), 6)
            self.assertGreater(len(forms), 6)

    def test_canola_flowers_attach_to_racemes_and_field_does_not_draw_rows(self):
        import crop_structure_study as study
        counts = set()
        for seed in range(6):
            drawing = study.Drawing(0)
            with patch.object(drawing, "flower") as flowers, patch.object(drawing, "line") as stalks:
                study.canola(drawing, random.Random(seed))
            endpoints = {call.args[2:4] for call in stalks.call_args_list}
            for call in flowers.call_args_list:
                self.assertIn(call.args[:2], endpoints)
            counts.add(flowers.call_count)
        self.assertGreater(len(counts), 2)
        with patch.object(study.gallery, "backdrop"), patch.object(study, "crop_rows") as rows, \
                patch.object(study, "field_positions", return_value=[]):
            study.render("Canola", 1)
        rows.assert_not_called()
        with self.assertRaises(ValueError):
            study.render("Wildflower", 1)
        for variant in (1, 2):
            positions = study.field_positions(variant)
            for low, high in ((277, 300), (330, 360), (400, 450)):
                xs = [x for x, y, *_ in positions if low <= y <= high]
                self.assertLess(min(xs), 10)
                self.assertGreater(max(xs), 790)

    def test_four_scene_round_reuses_images_and_preserves_previous_page_and_sets(self):
        from PIL import Image
        import crop_structure_study as study
        import forage_proposals as gallery
        import forage_gallery as metadata
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "images").mkdir()
            for scene in study.SCENES:
                Image.new("RGB", (800, 450), "#557744").save(root / f"images/{scene}-0.png")
            old_catalog = [{"id": "r25-Lavender", "scene_id": "Lavender",
                            "images": ["Lavender-0", "Lavender-r25-1", "Lavender-r25-2"]}]
            (root / "proposals-r25.json").write_text(json.dumps(old_catalog))
            (root / "meadow-crops.html").write_text("Preserved meadows")
            with patch.object(gallery, "OUT", root), patch.object(gallery, "ROOT", root), \
                    patch.object(metadata, "OUT", root), \
                    patch.object(gallery, "source_digest", return_value="crop-structure-round") as fingerprint, \
                    patch.object(study, "render", return_value=gallery.Drawing(0).finish()) as render:
                study.build(render_only=True)
                self.assertFalse((root / "crop-structure.html").exists())
                study.build()
                self.assertEqual(render.call_count, 8)
                inputs = fingerprint.call_args.args[0]
                self.assertIn(Path(study.previous.__file__), inputs)
                self.assertIn(Path(study.__file__), inputs)
            self.assertEqual((root / "meadow-crops.html").read_text(), "Preserved meadows")
            self.assertEqual(json.loads((root / "proposals-r25.json").read_text()), old_catalog)
            page = (root / "crop-structure.html").read_text()
            self.assertEqual(page.count("<article "), 12)
            self.assertIn('href="meadow-crops.html"', page)
            catalog = json.loads((root / "proposals-r26.json").read_text())
            self.assertEqual({row["scene_id"] for row in catalog}, set(study.SCENES))
            manifest = json.loads((root / "manifest.json").read_text())
            lavender = next(row for row in manifest if row["id"] == "Lavender")
            self.assertEqual(len(lavender["proposal_sets"]), 2)


class MeadowCropArtTests(unittest.TestCase):
    def test_crop_roots_follow_the_drawn_row_centers_including_outer_rows(self):
        import meadow_crop_study as study
        for species in ("Lavender", "Poppy", "Tulip"):
            for variant in (1, 2):
                positions = study.row_positions(species, variant)
                for x, y, _, row, _ in positions:
                    center, width = study.row_geometry(row, y, species, variant)
                    self.assertLessEqual(abs(x - center), width * .13)
                for low, high in ((275, 300), (400, 450)):
                    band = [x for x, y, *_ in positions if low <= y <= high]
                    self.assertLess(min(band), 40)
                    self.assertGreater(max(band), 760)

    def test_lavender_uses_attached_fine_leaves_not_a_backing_oval(self):
        import meadow_crop_study as study
        drawing = study.Drawing(0)
        with patch.object(study.gallery, "twig", wraps=study.gallery.twig) as stems, \
                patch.object(study, "narrow_leaf") as leaves, \
                patch.object(drawing, "flower"), patch.object(drawing, "ellipse") as ellipse:
            study.lavender(drawing, 400, 400, 1, 32)
        ellipse.assert_not_called()
        attachment_nodes = [study.gallery.trees.at(call.args[1], .22 + j * .16)
                            for call in stems.call_args_list for j in range(5)]
        self.assertGreater(len(leaves.call_args_list), len(stems.call_args_list))
        for call in leaves.call_args_list:
            self.assertIn(call.args[1], attachment_nodes)
            self.assertLess(call.args[4], call.args[3] / 4)

    def test_track_clip_keeps_overhanging_foliage_off_the_actual_track(self):
        from io import BytesIO
        from PIL import Image
        import meadow_crop_study as study
        drawing = study.Drawing(0)
        drawing.rect(0, 0, 800, 450, "#ffffff")
        # Deliberately oversized plants exercise silhouette clipping, not just root exclusion.
        with patch.object(study, "clover", side_effect=lambda d, rng: d.rect(-100, -100, 200, 200, "#224422")):
            study.meadow(drawing, "WhiteClover", 2)
        with Image.open(BytesIO(study.gallery.cairosvg.svg2png(bytestring=drawing.finish().encode()))) as image:
            for y in range(285, 450, 15):
                left, right = study.track_bounds(y)
                self.assertEqual(image.getpixel((round((left + right) / 2), y))[:3], (183, 173, 136))
                self.assertEqual(image.getpixel((round(left - 8), y))[:3], (34, 68, 34))

    def test_wildflower_colors_intermingle_across_the_field(self):
        import meadow_crop_study as study
        colors = [set() for _ in range(4)]
        for x, _, _, seed in study.field_positions("Wildflower", 1):
            if not 0 <= x < 800:
                continue
            drawing = study.Drawing(0)
            with patch.object(drawing, "flower") as flower:
                study.wildflower(drawing, random.Random(seed))
            colors[int(x / 200)].add(flower.call_args.kwargs["color"])
        self.assertTrue(all(len(group) == 4 for group in colors))

    def test_canola_has_connected_racemes_and_does_not_use_crop_rows(self):
        import meadow_crop_study as study
        drawing = study.Drawing(0)
        with patch.object(drawing, "flower") as flowers, patch.object(drawing, "line") as stalks:
            study.canola(drawing, random.Random(12))
        endpoints = {call.args[2:4] for call in stalks.call_args_list}
        for call in flowers.call_args_list[:-1]:
            self.assertIn(call.args[:2], endpoints)
        with patch.object(study.gallery, "backdrop"), patch.object(study, "crop_rows") as rows, \
                patch.object(study, "meadow") as field:
            study.render("Canola", 1)
        rows.assert_not_called()
        self.assertEqual(field.call_args.args[1:], ("Canola", 1))

    def test_meadow_crop_batch_publishes_only_fourteen_new_candidates(self):
        from PIL import Image
        import meadow_crop_study as study
        import forage_proposals as gallery
        import forage_gallery as metadata
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "images").mkdir()
            for scene in study.SCENES:
                Image.new("RGB", (800, 450), "#557744").save(root / f"images/{scene}-0.png")
            (root / "rooted-blackberry.html").write_text("Previous blackberry round")
            with patch.object(gallery, "OUT", root), patch.object(gallery, "ROOT", root), \
                    patch.object(metadata, "OUT", root), \
                    patch.object(gallery, "source_digest", return_value="meadow-crop-round"), \
                    patch.object(study, "render", return_value=gallery.Drawing(0).finish()) as render:
                study.build(render_only=True)
                self.assertFalse((root / "meadow-crops.html").exists())
                self.assertEqual({call.args for call in render.call_args_list},
                                 {(scene, v) for scene in study.SCENES for v in (1, 2)})
                study.build()
                self.assertEqual(render.call_count, 14)
            self.assertEqual((root / "rooted-blackberry.html").read_text(), "Previous blackberry round")
            self.assertEqual((root / "meadow-crops.html").read_text().count("<article "), 21)
            rows = json.loads((root / "manifest.json").read_text())
            for row in rows:
                self.assertEqual(row["images"], metadata.image_ids(row["id"]))
                self.assertEqual(len(row["proposal_sets"]), 1 if row["id"] in study.SCENES else 0)


class ProposalArtTests(unittest.TestCase):
    def test_grounded_blackberry_preserves_foliage_and_connects_grass_to_each_cane(self):
        import forage_proposals as gallery
        import light_bramble_ivy_study as previous
        for fruit in (False, True):
            renders, branches = [], []
            for grounded in (False, True):
                drawing = gallery.Drawing(0)
                with patch.object(gallery, "twig") as twig, patch.object(gallery, "cane_base") as base:
                    gallery.bramble(drawing, 400, 350, 1, 287, fruit,
                                    leaf_draw=previous.compound_leaf, fine_leaves=True,
                                    grounded=grounded)
                renders.append(drawing.finish())
                branches.append([call.args[1:] for call in twig.call_args_list])
                if grounded:
                    cane_roots = [curve[0] for curve, _, width in branches[-1] if width == 1.7]
                    self.assertEqual([call.args[1] for call in base.call_args_list], cane_roots)
                else:
                    base.assert_not_called()
            self.assertEqual(renders[0], renders[1], "Only shoot styling and ground contact may change")
            self.assertEqual([b[0] for b in branches[0]], [b[0] for b in branches[1]])
            self.assertTrue(any(new[2] > old[2] and new[1] != old[1]
                                for old, new in zip(branches[0], branches[1])))

    def test_heavy_blackberry_bloom_adds_attached_clusters_without_changing_leaves_or_berries(self):
        import forage_proposals as gallery
        import light_bramble_ivy_study as previous
        for fruit in (False, True):
            flowers, leaves, lines = [], [], []
            for heavy in (False, True):
                drawing = gallery.Drawing(0)
                with patch.object(drawing, "flower") as flower, \
                        patch.object(drawing, "line") as line, \
                        patch.object(previous, "compound_leaf") as leaf:
                    gallery.bramble(drawing, 400, 350, 1, 101, fruit,
                                    leaf_draw=previous.compound_leaf, fine_leaves=True,
                                    grounded=True, heavy_bloom=heavy)
                flowers.append([(call.args, call.kwargs) for call in flower.call_args_list])
                leaves.append([call.args[1:] for call in leaf.call_args_list])
                lines.append([call.args for call in line.call_args_list])
            self.assertEqual(leaves[0], leaves[1])
            if fruit:
                self.assertEqual(flowers[0], flowers[1])
                self.assertEqual(lines[0], lines[1])
            else:
                self.assertGreater(len(flowers[1]), len(flowers[0]) * 2)
                original_tips = {args[:2] for args, _ in flowers[0]}
                for args, kwargs in flowers[0]:
                    self.assertIn((args, kwargs), flowers[1])
                for args, kwargs in flowers[1]:
                    if (args, kwargs) not in flowers[0]:
                        self.assertTrue(any(line[:2] in original_tips and line[2:4] == args[:2]
                                            for line in lines[1]))

    def test_rooted_blackberry_round_retains_fine_leaves_and_limits_changes_to_blackberry(self):
        import rooted_blackberry_study as study
        for scene in ("Blackberry", "BlackberryFruit"):
            for variant in (1, 2):
                with patch.object(study.gallery, "backdrop"), \
                        patch.object(study.layout, "bramble_scene") as render:
                    study.render(scene, variant)
                self.assertEqual(render.call_args.args[1:], (variant, scene.endswith("Fruit")))
                self.assertEqual(render.call_args.kwargs,
                                 {"fine_leaves": True, "grounded": True, "heavy_bloom": True})
        with self.assertRaises(ValueError):
            study.render("Ivy", 1)

    def test_finer_blackberry_changes_only_leaf_count_size_and_attachment_spacing(self):
        import forage_proposals as gallery
        import light_bramble_ivy_study as previous
        for fruit in (False, True):
            renders, leaves = [], []
            for fine in (False, True):
                drawing = gallery.Drawing(0)
                with patch.object(previous, "compound_leaf") as leaf:
                    gallery.bramble(drawing, 400, 350, 1, 101, fruit,
                                    leaf_draw=previous.compound_leaf, fine_leaves=fine)
                renders.append(drawing.finish())
                leaves.append([call.args[1:] for call in leaf.call_args_list])
            self.assertEqual(renders[0], renders[1], "All non-leaf geometry, including flowers, must stay identical")
            self.assertEqual(len(leaves[1]), len(leaves[0]) * 2)
            for old, first, second in zip(leaves[0], leaves[1][::2], leaves[1][1::2]):
                self.assertLess(first[2], old[2] * .8)
                self.assertEqual(first[2], second[2])
                self.assertNotEqual(first[0], second[0])

    def test_finer_blackberry_keeps_roughly_the_same_visible_leaf_cover(self):
        from io import BytesIO
        from PIL import Image
        import forage_proposals as gallery
        import light_bramble_ivy_study as previous
        for seed in (101, 287):
            coverage = []
            for fine in (False, True):
                drawing = gallery.Drawing(0)
                with patch.object(gallery, "twig"), patch.object(gallery, "rooted_grass"), \
                        patch.object(drawing, "line"), patch.object(drawing, "flower"), \
                        patch.object(drawing, "ellipse"):
                    gallery.bramble(drawing, 400, 350, 1, seed, False,
                                    leaf_draw=previous.compound_leaf, fine_leaves=fine)
                png = gallery.cairosvg.svg2png(bytestring=drawing.finish().encode())
                with Image.open(BytesIO(png)) as image:
                    coverage.append(sum(image.getchannel("A").histogram()[128:]))
            self.assertGreater(coverage[1] / coverage[0], .9)
            self.assertLess(coverage[1] / coverage[0], 1.1)

    def test_blackberry_leaf_round_only_renders_four_candidates(self):
        from PIL import Image
        import blackberry_leaf_study as study
        import forage_proposals as gallery
        import forage_gallery as metadata
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "images").mkdir()
            for scene in study.SCENES:
                Image.new("RGB", (800, 450), "#557744").save(root / f"images/{scene}-0.png")
            (root / "bramble-ivy-light.html").write_text("Approved earlier round")
            with patch.object(gallery, "OUT", root), patch.object(gallery, "ROOT", root), \
                    patch.object(metadata, "OUT", root), \
                    patch.object(gallery, "source_digest", return_value="leaf-round"), \
                    patch.object(study, "render", return_value=gallery.Drawing(0).finish()) as render:
                study.build(render_only=True)
                self.assertFalse((root / "blackberry-leaves.html").exists())
                self.assertEqual({call.args for call in render.call_args_list},
                                 {(scene, v) for scene in study.SCENES for v in (1, 2)})
                study.build()
                self.assertEqual(render.call_count, 4)
            self.assertEqual((root / "bramble-ivy-light.html").read_text(), "Approved earlier round")
            page = (root / "blackberry-leaves.html").read_text()
            self.assertEqual(page.count("<article "), 6)
            self.assertIn("not a calibrated low/medium/high setting", page)
            rows = json.loads((root / "manifest.json").read_text())
            for row in rows:
                self.assertEqual(row["images"], metadata.image_ids(row["id"]))
                self.assertEqual(len(row["proposal_sets"]), 1 if row["id"] in study.SCENES else 0)

    def test_lighter_blackberry_restores_earlier_layout_and_keeps_corrected_leaves(self):
        import forage_proposals as original
        import light_bramble_ivy_study as study
        for variant in (1, 2):
            with patch.object(original, "backdrop"), patch.object(original, "bramble") as bushes:
                original.render("Blackberry", variant)
                expected = [call.args[1:] for call in bushes.call_args_list]
                bushes.reset_mock()
                study.render("Blackberry", variant)
                self.assertEqual([call.args[1:] for call in bushes.call_args_list], expected)
                self.assertTrue(all(call.kwargs["leaf_draw"] is study.compound_leaf
                                    for call in bushes.call_args_list))
        with patch.object(study.previous, "compound_leaf") as corrected:
            study.compound_leaf(original.Drawing(0), (12, 35), 40, .9, "#456733")
        self.assertEqual(corrected.call_args.args[1:3], ((12, 35), 40))
        self.assertLess(corrected.call_args.args[3], .9)
        self.assertGreater(corrected.call_args.args[3], .6)

    def test_lighter_ivy_remains_connected_but_leaves_the_outer_ground_open(self):
        import math
        import light_bramble_ivy_study as study
        for variant in (1, 2):
            roots, network = study.ground_network(variant)
            grown = []
            for curve, root_index in network:
                self.assertTrue(curve[0] == roots[root_index] or any(
                    parent_root == root_index and any(
                        math.dist(curve[0], study.gallery.trees.at(parent, t)) < .000001
                        for t in (.26, .49, .72))
                    for parent, parent_root in grown))
                grown.append((curve, root_index))
            self.assertLess(len(network), len(study.previous.ground_network(variant)[1]) / 4)
            if variant == 2:
                self.assertTrue(all(300 < point[0] < 650 for curve, _ in network for point in curve))
        from io import BytesIO
        from PIL import Image
        coverage = []
        for module in (study.previous, study):
            drawing = study.Drawing(0)
            module.ivy_mat(drawing, 2, False)
            png = study.gallery.cairosvg.svg2png(bytestring=drawing.finish().encode())
            with Image.open(BytesIO(png)) as image:
                alpha = image.getchannel("A").crop((0, 350, 800, 450))
                coverage.append(sum(alpha.histogram()[128:]))
        self.assertLess(coverage[1], coverage[0] * .4)
        self.assertGreater(coverage[1], 1500)

    def test_blackberry_leaflets_are_broad_and_have_shallow_serrations(self):
        import bramble_ivy_study as study
        outline = study.leaflet_outline(18, 5.8)
        left = outline[1:25]
        self.assertGreater(max(abs(x) for x, _ in left), 5)
        for i, (x, _) in enumerate(left, 1):
            if i % 2 == 0 and 4 <= i <= 20:
                neighbours = (abs(left[i - 2][0]) + abs(left[i][0])) / 2
                self.assertGreater(abs(x) / neighbours, .82)
                self.assertLess(abs(x) / neighbours, .98)
        counts = set()
        for x in range(15):
            drawing = study.Drawing(0)
            with patch.object(study, "leaflet", wraps=study.leaflet) as leaflets, \
                    patch.object(drawing, "leaf", side_effect=AssertionError("Generic lobed leaf")):
                study.compound_leaf(drawing, (x, 25), 35, .9, "#608044")
            counts.add(leaflets.call_count)
            self.assertGreater(leaflets.call_args_list[-1].args[3],
                               leaflets.call_args_list[0].args[3])
        self.assertEqual(counts, {3, 5})

    def test_ivy_mat_is_a_connected_branch_network_from_support_roots(self):
        import math
        import bramble_ivy_study as study
        for variant in (1, 2):
            roots, network = study.ground_network(variant)
            grown = []
            for curve, root_index in network:
                node = curve[0]
                connected = node == roots[root_index]
                connected = connected or any(
                    parent_root == root_index and any(
                        math.dist(node, study.gallery.trees.at(parent, t)) < .000001
                        for t in (.24, .48, .73, .96))
                    for parent, parent_root in grown)
                self.assertTrue(connected, curve)
                grown.append((curve, root_index))
            endpoints = [curve[2] for curve, _ in network]
            self.assertLess(min(x for x, _ in endpoints), 30)
            self.assertGreater(max(x for x, _ in endpoints), 770)
            self.assertGreater(max(y for _, y in endpoints), 445)
            self.assertEqual(network, study.ground_network(variant)[1])

    def test_focused_revision_keeps_prior_batch_and_only_builds_requested_scenes(self):
        from PIL import Image
        import forage_proposals as gallery
        import forage_gallery as metadata
        import bramble_ivy_study as study
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "images").mkdir()
            for scene in study.SCENES:
                Image.new("RGB", (800, 450), "#557744").save(root / f"images/{scene}-0.png")
            (root / "shrub-proposals.html").write_text("Previous seven-scene review")
            previous_set = [{"id": "r20-Blackberry", "scene_id": "Blackberry",
                             "images": ["Blackberry-0", "Blackberry-r20-1", "Blackberry-r20-2"]}]
            (root / "proposals-r20.json").write_text(json.dumps(previous_set))
            with patch.object(gallery, "OUT", root), patch.object(gallery, "ROOT", root), \
                    patch.object(metadata, "OUT", root), \
                    patch.object(gallery, "source_digest", return_value="focused-inputs"), \
                    patch.object(study, "render", return_value=gallery.Drawing(0).finish()) as render, \
                    patch.object(metadata, "render", side_effect=AssertionError("Other scenes")):
                study.build(render_only=True)
                self.assertFalse((root / "bramble-ivy.html").exists())
                self.assertEqual(render.call_count, 8)
                expected = {(scene, variant) for scene in study.SCENES for variant in (1, 2)}
                self.assertEqual({call.args for call in render.call_args_list}, expected)
                study.build()
                self.assertEqual(render.call_count, 8)
                self.assertEqual((root / "shrub-proposals.html").read_text(), "Previous seven-scene review")
                self.assertEqual(json.loads((root / "proposals-r20.json").read_text()), previous_set)
            page = (root / "bramble-ivy.html").read_text()
            self.assertEqual(page.count("<article "), 12)
            self.assertIn('href="shrub-proposals.html"', page)
            manifest = json.loads((root / "manifest.json").read_text())
            blackberry = next(row for row in manifest if row["id"] == "Blackberry")
            self.assertEqual([group["id"] for group in blackberry["proposal_sets"]],
                             ["r20-Blackberry", "r21-Blackberry"])
            self.assertEqual(blackberry["images"], metadata.image_ids("Blackberry"))

    def test_failed_render_never_publishes_partial_png(self):
        import forage_proposals as proposals
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "Blackberry-r20-1.png"
            def fail(**kwargs):
                Path(kwargs["write_to"]).write_bytes(b"partial PNG")
                raise OSError("Simulated interrupted rasterisation")
            with patch.object(proposals, "render", return_value="<svg/>"), \
                    patch.object(proposals.cairosvg, "svg2png", side_effect=fail):
                with self.assertRaisesRegex(OSError, "interrupted"):
                    proposals.render_image("Blackberry", 1, path)
            self.assertFalse(path.exists())
            self.assertEqual(list(Path(folder).iterdir()), [])

    def test_resume_keeps_completed_images_and_rejects_changed_inputs(self):
        from PIL import Image
        import forage_proposals as proposals
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            calls = []
            def raster(scene_id, variant, path):
                calls.append((scene_id, variant))
                if len(calls) == 2:
                    raise OSError("Interrupted after one image")
                Image.new("RGB", (1600, 900), "#547541").save(path)
            with patch.object(proposals, "OUT", root), patch.object(proposals, "ROOT", root), \
                    patch.object(proposals, "source_digest", return_value="original-source") as source, \
                    patch.object(proposals, "render_image", side_effect=raster), \
                    patch.object(proposals, "publish") as publish:
                with self.assertRaisesRegex(OSError, "Interrupted"):
                    proposals.build()
                checkpoint = root / "proposals-r20-progress.json"
                state = json.loads(checkpoint.read_text())
                self.assertEqual(len(state["completed"]), 1)
                self.assertEqual(state["status"], "failed")
                publish.assert_not_called()
                first = root / "images/Blackberry-r20-1.png"
                original = first.read_bytes()
                proposals.build(render_only=True)
                self.assertEqual(first.read_bytes(), original)
                self.assertEqual(calls.count(("Blackberry", 1)), 1)
                self.assertEqual(json.loads(checkpoint.read_text())["status"], "rendered")
                publish.assert_not_called()
                proposals.build()
                self.assertEqual(json.loads(checkpoint.read_text())["status"], "complete")
                self.assertEqual(len(json.loads(checkpoint.read_text())["completed"]), 14)
                publish.assert_called_once()
                before = len(calls)
                proposals.build()
                self.assertEqual(len(calls), before)
                source.return_value = "edited-source"
                with self.assertRaisesRegex(ValueError, "inputs changed"):
                    proposals.build()
                source.return_value = "original-source"
                Image.new("RGB", (1600, 900), "#000000").save(first)
                with self.assertRaisesRegex(ValueError, "image changed"):
                    proposals.build()

    def test_publication_adds_separate_choices_without_reopening_original_review(self):
        from PIL import Image
        import forage_proposals as proposals
        import forage_gallery as gallery
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            assets = root / "images"
            assets.mkdir()
            for scene_id in proposals.SHRUBS:
                for image in (f"{scene_id}-0", *(proposals.image_id(scene_id, v) for v in (1, 2))):
                    Image.new("RGB", (1600, 900), "#547541").save(assets / f"{image}.png")
            (root / "proposals-r20-progress.json").write_text('{"status":"rendering"}')
            old = {p: p.read_bytes() for p in assets.iterdir()}
            with patch.object(proposals, "OUT", root), patch.object(gallery, "OUT", root), \
                    patch.object(gallery, "render", side_effect=AssertionError("Legacy renders")):
                proposals.publish()
                proposals.publish()
            for path, data in old.items():
                self.assertEqual(path.read_bytes(), data)
            manifest = json.loads((root / "manifest.json").read_text())
            for row in manifest:
                self.assertEqual(row["images"], gallery.image_ids(row["id"]))
                if row["id"] in proposals.SHRUBS:
                    self.assertEqual(len(row["proposal_sets"]), 1)
                    for v in (1, 2):
                        self.assertIn(proposals.image_id(row["id"], v), row["preview_images"])
                else:
                    self.assertEqual(row["proposal_sets"], [])
            page = (root / "shrub-proposals.html").read_text()
            self.assertEqual(page.count("<article "), 21)
            self.assertIn("/api/proposal-vote", page)
            self.assertIn('href="shrub-proposals.html"', (root / "index.html").read_text())
            from html.parser import HTMLParser
            class Controls(HTMLParser):
                def __init__(self):
                    super().__init__()
                    self.button = False
                    self.link = None
                    self.images = []

                def handle_starttag(self, tag, attrs):
                    attrs = dict(attrs)
                    if tag == "button":
                        self.button = True
                    elif tag == "a":
                        self.link = attrs
                    elif tag == "img":
                        self.images.append((attrs["src"], self.link, self.button))

                def handle_endtag(self, tag):
                    if tag == "button":
                        self.button = False
                    elif tag == "a":
                        self.link = None
            controls = Controls()
            controls.feed(page)
            self.assertEqual(len(controls.images), 42)
            for source, link, inside_button in controls.images:
                self.assertFalse(inside_button)
                self.assertEqual(link["href"], source)
                self.assertEqual(link["target"], "_blank")

    def test_shrub_leaf_shoots_start_on_actual_supporting_branches(self):
        import math
        import forage_proposals as proposals
        for species in ("TeaTree", "Gorse", "Bursaria"):
            framework, shoots = proposals.shrub_structure(23, species)
            support_nodes = [proposals.trees.at(curve, .19 + k * .26)
                             for i, curve in enumerate(framework) if i % 8
                             for k in range(4)]
            self.assertTrue(all(any(math.dist(curve[0], node) < .00001 for node in support_nodes)
                                for _, curve, _ in shoots))

    def test_fruiting_bramble_keeps_structure_without_blossoms(self):
        import forage_proposals as proposals
        geometry = []
        for fruit in (False, True):
            drawing = proposals.Drawing(0)
            with patch.object(proposals, "compound_leaf", wraps=proposals.compound_leaf) as leaves, \
                    patch.object(drawing, "flower", wraps=drawing.flower) as flowers:
                proposals.bramble(drawing, 0, 0, 1, 23, fruit=fruit)
            geometry.append([call.args[1:] for call in leaves.call_args_list])
            self.assertTrue(flowers.called)
            self.assertTrue(all((len(call.args) > 3 and call.args[3] == "berry") == fruit
                                for call in flowers.call_args_list))
        self.assertEqual(geometry[0], geometry[1])


class ServerTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.path = Path(self.temp.name) / "choices.json"
        self.manifest = deepcopy(MANIFEST)
        self.server = HTTPServer(("127.0.0.1", 0), partial(
            Chooser, choices_path=self.path, manifest=self.manifest
        ))
        self.thread = threading.Thread(target=self.server.serve_forever)
        self.thread.start()

    def tearDown(self):
        self.server.shutdown()
        self.thread.join()
        self.server.server_close()
        self.temp.cleanup()

    def request(self, method="GET", payload=None, origin=None, path=None):
        connection = HTTPConnection("127.0.0.1", self.server.server_port, timeout=5)
        headers = {"Content-Type": "application/json"}
        if origin:
            headers["Origin"] = origin
        connection.request(method, path or ("/api/choices" if method == "GET" else "/api/vote"),
                           body=None if payload is None else json.dumps(payload), headers=headers)
        response = connection.getresponse()
        code, data = response.status, json.loads(response.read())
        connection.close()
        return code, data

    def test_choices_and_mix_survive_reload_and_retries_do_not_duplicate(self):
        _, review = self.request()
        first = review["trials"][0]
        other = review["trials"][1]
        for trial, option in [(first, 2), (other, "mix"), (other, "mix")]:
            code, saved = self.request("POST", {"trial_id": trial["id"], "option": option})
            self.assertEqual(code, 200)
        self.assertEqual(len(saved["history"]), 2)
        _, reloaded = self.request()
        self.assertEqual(saved, reloaded)
        self.assertEqual(json.loads(self.path.read_text()), saved)
        self.assertEqual([h["option"] for h in saved["history"]], [2, "mix"])
        self.assertIsNone(saved["history"][1]["position"])
        self.assertEqual(saved["history"][0]["position"], first["order"].index(2) + 1)
        code, revised = self.request("POST", {"trial_id": first["id"], "option": 1})
        self.assertEqual(code, 200)
        self.assertEqual(revised["history"][-1]["previous_choice"], 2)
        self.assertEqual(len(revised["history"]), 3)

    def test_preview_notes_do_not_reopen_or_change_existing_choices(self):
        _, review = self.request()
        trial = review["trials"][0]
        _, completed = self.request("POST", {"trial_id": trial["id"], "option": "mix"})
        row = next(row for row in self.manifest if row["id"] == trial["scene_id"])
        image = f"{row['id']}-r5-1"
        row["preview_images"] = [image]
        code, _ = self.request("POST", {
            "image_id": image, "kind": "likes", "note": "Better trunk base",
        }, path="/api/feedback")
        self.assertEqual(code, 200)
        _, saved = self.request()
        self.assertEqual(saved["trials"], completed["trials"])
        self.assertEqual(saved["history"], completed["history"])
        self.assertEqual(saved["image_feedback"][image]["likes"], "Better trunk base")
        self.assertNotIn("previous_image_reviews", saved)

    def test_new_proposal_choices_are_separate_persistent_and_version_checked(self):
        _, initial = self.request()
        row = self.manifest[0]
        images = [f"{row['id']}-0", f"{row['id']}-r20-1", f"{row['id']}-r20-2"]
        group = {"id": f"r20-{row['id']}", "scene_id": row["id"], "images": images}
        row["proposal_sets"] = [group]
        row["preview_images"] = images[1:]
        payload = {"set_id": group["id"], "images": images, "choice": images[2]}
        for _ in range(2):
            code, saved = self.request("POST", payload, path="/api/proposal-vote")
            self.assertEqual(code, 200)
            self.assertEqual(saved["choice"], images[2])
        _, review = self.request()
        self.assertEqual(review["trials"], initial["trials"])
        self.assertEqual(review["history"], initial["history"])
        self.assertEqual(len(review["proposal_history"]), 1)
        payload["choice"] = "mix"
        self.assertEqual(self.request("POST", payload, path="/api/proposal-vote")[0], 200)
        _, review = self.request()
        self.assertEqual(review["proposal_choices"][group["id"]]["choice"], "mix")
        self.assertEqual(len(review["proposal_history"]), 2)
        before = self.path.read_bytes()
        for invalid, code in (({**payload, "images": list(reversed(images))}, 409),
                              ({**payload, "choice": "unknown-image"}, 400),
                              ({**payload, "set_id": "unknown-set"}, 400)):
            self.assertEqual(self.request("POST", invalid, path="/api/proposal-vote")[0], code)
        self.assertEqual(self.path.read_bytes(), before)

    def test_revised_proposal_choices_do_not_replace_previous_revision_choices(self):
        _, initial = self.request()
        row = self.manifest[0]
        row["proposal_sets"] = []
        row["preview_images"] = []
        for revision in (20, 21):
            images = [f"{row['id']}-0", f"{row['id']}-r{revision}-1", f"{row['id']}-r{revision}-2"]
            group = {"id": f"r{revision}-{row['id']}", "scene_id": row["id"], "images": images}
            row["proposal_sets"].append(group)
            row["preview_images"].extend(images[1:])
            code, _ = self.request("POST", {"set_id": group["id"], "images": images, "choice": images[1]},
                                   path="/api/proposal-vote")
            self.assertEqual(code, 200)
            code, _ = self.request("POST", {"image_id": images[1], "kind": "likes", "note": f"Revision {revision}"},
                                   path="/api/feedback")
            self.assertEqual(code, 200)
        _, saved = self.request()
        self.assertEqual(saved["trials"], initial["trials"])
        self.assertEqual(saved["history"], initial["history"])
        for revision in (20, 21):
            image = f"{row['id']}-r{revision}-1"
            self.assertEqual(saved["proposal_choices"][f"r{revision}-{row['id']}"]["choice"], image)
            self.assertEqual(saved["image_feedback"][image]["likes"], f"Revision {revision}")

    def test_focused_blue_gum_revision_notes_stay_separate_from_previous_notes(self):
        _, review = self.request()
        for trial in review["trials"]:
            self.request("POST", {"trial_id": trial["id"], "option": "mix"})
        _, completed = self.request()
        feedback = [("BlueGum-r17-2", "Approved foliage"), ("BlueGum-r18-2", "Flower angles"),
                    ("Wattle-r18-1", "Compound leaves"), ("Banksia-r18-2", "Upright brushes"),
                    ("Banksia-r19-2", "Dense cylinders")]
        self.manifest[0]["preview_images"] = [image for image, _ in feedback]
        for image, note in feedback:
            code, _ = self.request("POST", {
                "image_id": image, "kind": "fixes", "note": note,
            }, path="/api/feedback")
            self.assertEqual(code, 200)
        _, saved = self.request()
        self.assertEqual(saved["trials"], completed["trials"])
        self.assertEqual(saved["history"], completed["history"])
        for image, note in feedback:
            self.assertEqual(saved["image_feedback"][image]["fixes"], note)

    def test_likes_and_fixes_are_independent_of_votes_and_other_images(self):
        _, review = self.request()
        trial = review["trials"][0]
        self.request("POST", {"trial_id": trial["id"], "option": 2})
        for kind, note in [("likes", "Keep the canopy"), ("fixes", "Attach the leaves"),
                           ("likes", "Keep the canopy")]:
            code, _ = self.request("POST", {"image_id": "scene-0-1", "kind": kind, "note": note},
                                   path="/api/feedback")
            self.assertEqual(code, 200)
        _, saved = self.request()
        self.assertEqual(saved["image_feedback"]["scene-0-1"],
                         {"likes": "Keep the canopy", "fixes": "Attach the leaves"})
        self.assertEqual(len(saved["feedback_history"]), 2)
        self.assertEqual(saved["trials"][0]["choice"], 2)
        self.assertEqual(len(saved["history"]), 1)
        self.request("POST", {"image_id": "scene-0-1", "kind": "likes", "note": ""},
                     path="/api/feedback")
        self.assertEqual(self.request()[1]["image_feedback"]["scene-0-1"],
                         {"fixes": "Attach the leaves"})
        before = self.path.read_bytes()
        for image, kind, note in [("missing", "fixes", "x"), ("scene-0-1", "bad", "x"),
                                  ("scene-0-1", "fixes", "x" * 4001)]:
            self.assertEqual(self.request("POST", {"image_id": image, "kind": kind, "note": note},
                                          path="/api/feedback")[0], 400)
        self.assertEqual(self.path.read_bytes(), before)

    def test_server_migrates_legacy_log_once(self):
        old = legacy_review()
        old["trials"][0]["choice"] = 3
        self.path.write_text(json.dumps(old))
        code, revised = self.request()
        self.assertEqual(code, 200)
        self.assertEqual(revised["previous_review"], old)
        self.assertEqual(revised["trials"][0]["choice"], 3)
        self.assertEqual(self.request()[1], revised)

    def test_new_images_reopen_only_the_changed_scene_and_keep_old_feedback(self):
        _, old = self.request()
        first = old["trials"][0]
        second = old["trials"][1]
        for trial in [first, second]:
            self.request("POST", {"trial_id": trial["id"], "option": 2})
        old_image = f"{first['scene_id']}-1"
        self.request("POST", {"image_id": old_image, "kind": "fixes", "note": "Flat canopy"},
                     path="/api/feedback")
        row = next(row for row in self.manifest if row["id"] == first["scene_id"])
        row["images"] = [f"{row['id']}-0", f"{row['id']}-r3-1", f"{row['id']}-r3-2"]
        row["previous_images"] = [f"{row['id']}-r2-1"]
        _, revised = self.request()
        self.assertIsNone(revised["trials"][0]["choice"])
        self.assertEqual(revised["trials"][1]["choice"], 2)
        self.assertEqual(revised["previous_image_reviews"][0]["choice"], 2)
        self.assertEqual(revised["previous_image_reviews"][0]["images"], first["images"])
        self.assertEqual(revised["image_feedback"][old_image]["fixes"], "Flat canopy")
        self.assertEqual(self.request()[1], revised)
        self.assertEqual(self.request("POST", {
            "image_id": row["previous_images"][0], "kind": "fixes", "note": "Earlier feedback",
        }, path="/api/feedback")[0], 200)
        self.assertEqual(self.request("POST", {
            "image_id": row["images"][1], "kind": "likes", "note": "Better depth",
        }, path="/api/feedback")[0], 200)
        before = self.path.read_bytes()
        self.assertEqual(self.request("POST", {"trial_id": first["id"], "option": 3})[0], 409)
        self.assertEqual(self.request("POST", {
            "trial_id": first["id"], "option": 3, "images": first["images"],
        })[0], 409)
        self.assertEqual(self.path.read_bytes(), before)
        _, voted = self.request("POST", {"trial_id": first["id"], "option": 3, "images": row["images"]})
        self.assertEqual(voted["history"][-1]["images"], row["images"])

    def test_invalid_vote_and_cross_origin_do_not_modify_saved_file(self):
        self.request()
        before = self.path.read_bytes()
        for payload in [{"trial_id": "missing", "option": 1},
                        {"trial_id": "1-scene-0", "option": True},
                        {"trial_id": "1-scene-0", "option": 4}]:
            code, _ = self.request("POST", payload)
            self.assertEqual(code, 400)
        code, _ = self.request("POST", {"trial_id": "1-scene-0", "option": 1},
                               origin="https://example.org")
        self.assertEqual(code, 403)
        self.assertEqual(self.path.read_bytes(), before)

    def test_corrupt_log_is_not_replaced(self):
        self.path.write_text('{"version": 1, "choices": {"Wattle": 2}}')
        before = self.path.read_bytes()
        self.assertEqual(self.request()[0], 500)
        self.assertEqual(self.request("POST", {"trial_id": "1-scene-0", "option": 1})[0], 400)
        self.assertEqual(self.path.read_bytes(), before)


if __name__ == "__main__":
    unittest.main()
