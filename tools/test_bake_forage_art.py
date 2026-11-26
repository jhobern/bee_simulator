"""Focused compiler tests; no review assets, notes or metadata are written."""

import struct
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET
import zlib

from PIL import Image

import bake_forage_art as bake


class RuntimeArtworkTests(unittest.TestCase):
    def test_instrumentation_preserves_geometry_rng_and_restores_renderers(self):
        original = bake.original.Drawing.flower

        def plant():
            d = bake.original.Drawing(7)
            bake.cups.flower_plant(d, "Tulip", 300, 420, 1, 912, 2)
            return ET.fromstring(d.finish())

        plain = plant()
        with bake.instrumentation():
            tagged = plant()
        self.assertIs(bake.original.Drawing.flower, original)
        self.assertTrue(list(bake.sites(tagged)))
        dormant = bake.seasonal(tagged, "dormant")
        self.assertFalse(list(bake.sites(dormant)))
        # The common foliage and stem are byte-for-byte identical; only the
        # actual cup subtree is removed for the dormant state.
        self.assertLess(len(ET.tostring(dormant)), len(ET.tostring(plain)))
        for parent in tagged.iter():
            for child in list(parent):
                if child.get("data-forage-state"):
                    i = list(parent).index(child)
                    parent.remove(child)
                    for element in reversed(list(child)):
                        parent.insert(i, element)
        self.assertEqual(ET.tostring(plain), ET.tostring(tagged))

    def test_perches_follow_nested_flower_transforms_not_paint_order(self):
        d = bake.original.Drawing(1)
        with bake.instrumentation():
            d.group(200, 300, .5)
            d.add('<g transform="rotate(90)">')
            d.flower(20, -10, 4)
            d.end()
            d.end()
        sites = list(bake.sites(ET.fromstring(d.finish())))
        self.assertEqual(len(sites), 1)
        self.assertAlmostEqual(sites[0][0], 205)
        self.assertAlmostEqual(sites[0][1], 310)
        self.assertAlmostEqual(sites[0][2], 2)

    def test_gate_removes_wall_before_exposing_same_runtime_sky(self):
        for variant in (1, 2):
            d = bake.original.Drawing(1)
            d.rect(0, 0, 800, 450, "url(#sky)")
            d.rect(0, 140, 800, 300, "#aa8866")
            points = bake.city.gateway.aperture(variant)
            path = "M" + " L".join(f"{x},{y}" for x, y in points) + "Z"
            d.add(f'<defs><clipPath id="gateway-aperture"><path d="{path}"/></clipPath></defs>')
            d.add('<g clip-path="url(#gateway-aperture)" data-gateway-layer="beyond-wall">')
            d.add('<image href="placeholder" width="800" height="450"/>')
            d.rect(80, 210, 100, 90, "#335533")
            d.end()
            root = bake.runtime_tree(d.finish(), variant)
            self.assertIsNone(root.find(f".//{bake.NS}image"))
            image = bake.raster(root)
            self.assertEqual(image.getpixel((220, 350))[3], 0, variant)
            self.assertEqual(image.getpixel((120, 350))[3], 255, variant)
            self.assertEqual(image.getpixel((220, 460))[3], 255, variant)
            self.assertEqual(image.getpixel((700, 100))[3], 0, variant)

    def test_panicle_perches_are_florets_not_the_bare_support(self):
        d = bake.original.Drawing(1)
        with bake.instrumentation():
            bake.shrubs.panicle(d, (200, 300), 19)
        perches = list(bake.sites(ET.fromstring(d.finish())))
        self.assertGreater(len(perches), 1)
        self.assertTrue(all(y < 300 for _, y, _ in perches))

    def test_shared_palette_deltas_preserve_unchanged_pixels_and_alpha(self):
        size = (16, 8)
        base = Image.new("RGBA", size, (55, 110, 66, 255))
        base.putpixel((0, 0), (0, 0, 0, 0))
        bloom = base.copy()
        bloom.putpixel((7, 4), (220, 180, 90, 172))
        with patch.object(bake, "SIZE", size):
            raw = zlib.decompress(bake.encode([base, bloom], [[], [(0.4, 0.5, 1.0)]]))
        self.assertEqual(raw[:4], b"FGA2")
        self.assertEqual(struct.unpack("<HHB", raw[4:9]), (*size, 2))
        start = 9 + 768 + 2 + 2 + 12
        count = size[0] * size[1]
        old = raw[start:start + count * 2]
        delta = raw[start + count * 2:]
        restored = bytes(a ^ b for a, b in zip(old, delta))
        self.assertEqual(len(restored), count * 2)
        for i in range(count):
            if i != 4 * size[0] + 7:
                self.assertEqual(restored[i], old[i])
                self.assertEqual(restored[count + i], old[count + i])
        self.assertEqual(restored[count + 4 * size[0] + 7], 172)


if __name__ == "__main__":
    unittest.main()
