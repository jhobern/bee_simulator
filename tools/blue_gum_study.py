#!/usr/bin/env python3
"""Render a separate blue-gum revision study; never replace the voting images."""

import math
import base64
import random
import re

import cairosvg
from PIL import Image, ImageDraw

from forage_gallery import Drawing, OUT, TREE_SPECIES, banksia_image_ids, focused_image_ids, note_form, preview_image_ids, sheet_image_ids

BLUE_GUM_SHOOT_COUNT = 26
GUM_SPECIES = {"BlueGum", "WhiteGum", "BlackGum", "Stringybark"}


def foliage_color(species, light):
    tones = {
        "Leatherwood": ((29, 65, 46), (112, 154, 106)),
        "AppleBlossom": ((43, 77, 44), (142, 182, 112)),
        "CherryBlossom": ((49, 79, 46), (140, 176, 112)),
        "Wattle": ((40, 75, 61), (131, 166, 139)),
        "Banksia": ((50, 72, 43), (151, 171, 113)),
    }.get(species, ((43, 82, 66), (140, 177, 137)))
    light = max(0, min(1, light))
    return "#" + "".join(f"{round(a + (b - a) * light):02x}" for a, b in zip(*tones))


def at(curve, t):
    a, b, c = curve
    return tuple((1 - t) ** 2 * a[k] + 2 * (1 - t) * t * b[k] + t * t * c[k] for k in (0, 1))


def branch_tip(curve, start=0.55):
    _, control, tip = curve
    return at(curve, start), tuple((1 - start) * control[k] + start * tip[k] for k in (0, 1)), tip


def branching_shoots(limb, lobe, seed, count, species=None, refined=False):
    rng = random.Random(seed)
    cx, cy, rx, ry = lobe
    shoots = []
    targets = []
    surface_growth = species == "BlueGum" or refined
    edge_count = count // 3 if surface_growth else count * 3 // 4
    for i in range(count):
        edge = i < edge_count
        slots = edge_count if edge else count - edge_count
        if surface_growth and not edge:
            index = i - edge_count
            angle = index * 2.39996 + seed + rng.uniform(-0.12, 0.12)
            reach = 0.98 * math.sqrt((index + 0.5) / slots)
        elif surface_growth:
            # Hanging foliage needs more attachment sites along the upper rim.
            upper_count = (edge_count + 2) // 2
            angle = (math.pi + (i + 0.5) * math.pi / upper_count if i < upper_count else
                     (i - upper_count + 1) * math.pi / (edge_count - upper_count + 1))
            angle += rng.uniform(-0.05, 0.05)
            reach = rng.uniform(1.02, 1.17)
        else:
            angle = ((i if edge else i - edge_count) + rng.uniform(-0.23, 0.23)) * math.tau / slots
            reach = rng.uniform(1.02, 1.17) if edge else rng.uniform(0.25, 0.64)
        targets.append((math.cos(angle) * reach, math.sin(angle) * reach))
    for i, (u, v) in enumerate(sorted(targets, key=lambda p: -p[1])):
        # Shoots fork from different points on the supporting limb, not a hub.
        root = at(limb, 0.18 + 0.46 * (i + 0.5) / count)
        # Target the hanging leaf cluster, not just the twig's endpoint.
        offset = -9 if species == "BlueGum" or (refined and species in GUM_SPECIES) else 6 if refined else 0
        tip = (cx + u * rx, cy + v * ry + offset)
        control = ((root[0] + tip[0]) / 2 + rng.uniform(-rx * 0.15, rx * 0.15),
                   root[1] * 0.65 + tip[1] * 0.35 - rng.uniform(0, ry * 0.15))
        shoots.append((root, control, tip))
    return shoots


def branch(d, curve, width, color):
    points = [at(curve, i / 12) for i in range(13)]
    for i, (a, b) in enumerate(zip(points, points[1:])):
        d.line(*a, *b, color, width * (1 - i / 15))


def leaf(d, node, side, length, color, petiole=1):
    x, y = node
    base = (x + side * 4 * petiole, y + 3 * petiole)
    d.line(x, y, *base, "#8b9b7d", 1.0)
    x, y = base
    tip = (x + side * length * 0.55, y + length)
    d.path(
        f"M{x},{y} Q{x-side*length*.20},{y+length*.60} {tip[0]},{tip[1]} "
        f"Q{x+side*length*.55},{y+length*.30} {x},{y}Z", color,
    )
    d.path(f"M{x},{y} Q{x+side*length*.1},{y+length*.5} {tip[0]},{tip[1]}",
           stroke="#b7c5a0", width=0.38, opacity=0.65)
    return base


def blossom(d, node, side, radius=2.8):
    x, y = node
    cup = (x + side * 3.5, y - 4)
    d.line(x, y, *cup, "#9d9c7d", 0.8)
    d.ellipse(*cup, radius * 0.5, radius * 0.4, "#b7b59a")
    for i in range(17):
        angle = math.pi + i / 16 * math.pi
        tip = (cup[0] + math.cos(angle) * radius, cup[1] + math.sin(angle) * radius * 1.2)
        d.line(*cup, *tip, "#efedd2", 0.55)
        d.ellipse(*tip, 0.4, 0.4, "#fff8df")


def sprig(d, curve, index, detailed=False, species="BlueGum", flowers=True, leaf_angle=0, shade=1, refined=False):
    rng = random.Random(index)
    gum = species in ("BlueGum", "WhiteGum", "BlackGum", "Stringybark")
    if species != "BlueGum" and not refined:
        branch(d, curve, 1.6, "#9ca789" if gum else "#87916c")
    attachments = []
    for j, t in enumerate([0.12, 0.24, 0.36, 0.49, 0.62, 0.75, 0.88]):
        node = at(curve, t)
        side = -1 if (j + index) % 2 else 1
        palette = (("#afc5b3", "#83ad9e", "#426f65", "#c5d1af") if gum else
                   ("#aac5ad", "#78a693", "#c0cba9", "#486f66") if species == "Wattle" else
                   ("#a5c08c", "#4f7b48", "#c0cf91", "#719552"))
        color = palette[(index + j) % len(palette)]
        color = "#" + "".join(f"{min(255, round(int(color[k:k+2], 16) * shade)):02x}" for k in (1, 3, 5))
        d.group(*node)
        d.add(f'<g transform="rotate({leaf_angle + rng.uniform(-14, 14)})">')
        if species == "Wattle":
            d.frond(0, 0, (0.95 if refined else 0.8) * (13 + (index + j) % 9),
                    side * rng.uniform(30, 105), color)
        elif gum:
            leaf(d, (0, 0), side, 0.8 * (13 + (index * 3 + j * 5) % 7), color,
                 petiole=0.35 if species == "BlueGum" or refined else 1)
        else:
            base = (side * 2, -2)
            d.line(0, 0, *base, "#859370", 1.0)
            kind = "banksia" if species == "Banksia" else "oval" if species == "Leatherwood" else "orchard"
            d.leaf(*base, 0.5 if refined else 0.42, side * 50, color, kind)
            if species == "Leatherwood":
                d.leaf(*base, 0.5 if refined else 0.42, -side * 50, color, "oval")
        d.end()
        d.end()
        # The flower cup and leaf petiole share a stem node, not two
        # independently sampled positions in the canopy.
        if flowers and j in (2, 4) and index % 2 == 0:
            if species == "Wattle":
                for k in range(3):
                    angle = rng.uniform(-math.pi, math.pi)
                    reach = rng.uniform(4, 10)
                    tip = (node[0] + math.cos(angle) * reach, node[1] + math.sin(angle) * reach)
                    d.line(*node, *tip, "#9c9b66", 0.6)
                    d.flower(*tip, 1.8 + k * 0.2, "puff", "#edd050")
            elif species in ("BlueGum", "WhiteGum", "BlackGum", "Stringybark"):
                blossom(d, node, -side, 1.65 if species == "BlueGum" else 3.3 if detailed else 2.8)
            elif species == "Banksia":
                center = (node[0] - side * 4, node[1] - 10)
                d.line(*node, center[0], center[1] + 6, "#899570", 0.7)
                d.flower(*center, 3, "brush", "#dbc372")
            else:
                center = (node[0] - side * 4, node[1] - 5)
                d.line(*node, *center, "#899570", 0.7)
                d.flower(*center, 2.9, color="#f7e1df" if species in ("AppleBlossom", "CherryBlossom")
                         else "#f4efd9", petals=4 if species == "Leatherwood" else 5)
        attachments.append(node)
    if species == "BlueGum" or (refined and gum):
        leaf(d, attachments[-1], side, 7, color, petiole=0)
    return attachments


def foliage_blob(d, x, y, rx, ry, seed, color):
    rng = random.Random(seed)
    points = []
    for i in range(17):
        a = i / 17 * math.tau
        ripple = rng.uniform(0.83, 1.14)
        points.append((x + math.cos(a) * rx * ripple, y + math.sin(a) * ry * ripple))
    d.path("M" + " L".join(f"{xx:.2f},{yy:.2f}" for xx, yy in points) + "Z", color)
    return points


def crown_mass(d, x, y, rx, ry, seed, species, depth=0.5):
    rng = random.Random(seed)
    backing = []
    for i in range(8):
        a = i * 2.4
        backing.append(foliage_blob(d, x + math.cos(a) * rx * 0.43, y + math.sin(a) * ry * 0.4,
                                    rx * 0.63, ry * 0.66, seed + i, foliage_color(species, 0.07)))
    clumps = []
    for i in range(38):
        a = rng.uniform(0, math.tau)
        reach = math.sqrt(rng.random()) * 0.82
        dx, dy = math.cos(a) * rx * reach, math.sin(a) * ry * reach
        light = max(0, min(1, 0.30 + depth * 0.25 - dy / ry * 0.50 - dx / rx * 0.23))
        clumps.append((light, x + dx, y + dy, rng.uniform(0.16, 0.29), i))
    for light, xx, yy, size, i in sorted(clumps):
        color = foliage_color(species, light)
        backing.append(foliage_blob(d, xx, yy, rx * size * 1.5, ry * size * 1.3, seed * 41 + i, color))
        if light > 0.67:
            for j in range(3):
                backing.append(foliage_blob(d, xx + (j - 1) * rx * size * 0.4, yy - ry * size * 0.4,
                                            rx * size * 0.30, ry * size * 0.19, seed + i * 5 + j,
                                            foliage_color(species, 0.92)))
    return backing


def inside_crown(point, backing):
    x, y = point
    for polygon in backing:
        inside = False
        for (ax, ay), (bx, by) in zip(polygon, polygon[1:] + polygon[:1]):
            if (ay > y) != (by > y) and x < ax + (y - ay) * (bx - ax) / (by - ay):
                inside = not inside
        if inside:
            return True
    return False


def crown_source(target, lobe, backing, margin=2.5):
    cx, cy, _, _ = lobe
    # Move the source into the painted crown, not merely against another leaf.
    for step in range(21):
        reach = 1 - step / 20
        anchor = (cx + (target[0] - cx) * reach, cy + (target[1] - cy) * reach)
        if all(inside_crown((anchor[0] + dx, anchor[1] + dy), backing)
               for dx in (-margin, 0, margin) for dy in (-margin, 0, margin)):
            return anchor
    raise ValueError("Blue-gum shoot has no source inside its crown")


def hanging_shoot(target, lobe, backing, seed):
    cx, cy, rx, ry = lobe
    anchor = crown_source(target, lobe, backing)
    side = -1 if anchor[0] < cx else 1
    if anchor[1] < cy and abs(anchor[0] - cx) > lobe[2] * 0.3:
        side = -side
    elif abs(anchor[0] - cx) < lobe[2] * 0.6:
        side = -1 if seed % 2 else 1
    spread = side * (10 + seed % 7)
    drop = 10 + seed % 6
    tip = (anchor[0] + spread, anchor[1] + drop)
    if abs(target[0] - cx) > rx * 0.6 and target[1] >= cy - ry * 0.4:
        # Extend the side stem inward without moving its hanging tip farther out.
        anchor = crown_source(target, lobe, backing, margin=8)
    return anchor, (anchor[0] + (tip[0] - anchor[0]) * 0.7,
                    anchor[1] + (tip[1] - anchor[1]) * 0.2), tip


def upper_leaf_curve(curve, lobe):
    _, cy, _, ry = lobe
    # The hidden stem no longer needs headroom above its hanging leaves.
    lift = 3 * max(0, min(1, ((cy - curve[0][1]) / ry - 0.6) / 0.15))
    return tuple((x, y - lift) for x, y in curve)


def species_surface_shoot(target, lobe, backing, seed, species):
    if species in GUM_SPECIES:
        return upper_leaf_curve(hanging_shoot(target, lobe, backing, seed), lobe)
    cx, cy, _, _ = lobe
    anchor = crown_source(target, lobe, backing, margin=4)
    side = -1 if anchor[0] < cx else 1
    spread = side * (9 + seed % 6)
    return anchor, (anchor[0] + spread * 0.6, anchor[1] + 2), (
        anchor[0] + spread, anchor[1] + 5 + seed % 4)


def banksia_spike(d, node, side, seed):
    rng = random.Random(seed)
    x, bottom = node[0] + side * 3, node[1] - 2.5
    height, radius = rng.uniform(9.8, 11.5), rng.uniform(2.4, 2.9)
    top = bottom - height
    d.line(*node, x, bottom, "#88774b", 0.65)
    d.path(f"M{x-radius},{bottom-1} L{x-radius},{top+1.4} "
           f"Q{x-radius},{top-0.7} {x},{top-0.7} "
           f"Q{x+radius},{top-0.7} {x+radius},{top+1.4} L{x+radius},{bottom-1} "
           f"Q{x+radius},{bottom+0.5} {x},{bottom+0.5} "
           f"Q{x-radius},{bottom+0.5} {x-radius},{bottom-1}Z", "#b79539")
    d.ellipse(x - radius * 0.2, top + height * 0.48, radius * 0.74, height * 0.46, "#d2b14b")
    # Stagger individual styles around the cylinder, not across it in bands.
    for i in range(76):
        v = (i + 0.5) / 76
        u = ((i * 0.61803398875 + rng.uniform(-0.06, 0.06)) % 1) * 2 - 1
        cap = min(1, 0.65 + min(v, 1 - v) * 4)
        xx, yy = x + u * radius * cap, top + v * height
        color = "#f0d777" if u < -0.15 else "#ddbe59" if u < 0.55 else "#bea045"
        tip = (xx + u * 0.45, yy - rng.uniform(0.3, 0.65))
        d.line(xx, yy + 0.25, *tip, color, 0.27)
        d.ellipse(*tip, 0.24, 0.18, "#f5de89" if i % 4 else "#dbbb5c")
    for offset in (-0.7, 0.3):
        d.path(f"M{x+offset},{bottom+1.1} l-0.8,-1.3 1.4,0.2Z", "#9b914e")


def angled_flowers(d, node, side, radius, seed, species, banksia_spikes=False):
    rng = random.Random(seed)
    limit = 28 if species == "Banksia" else 115 if species in GUM_SPECIES else 180
    d.group(*node)
    d.add(f'<g transform="rotate({rng.uniform(-limit, limit):.3f}) scale(1 {rng.uniform(0.75, 1):.3f})">')
    if species in GUM_SPECIES:
        blossom(d, (0, 0), side, radius)
    elif species == "Wattle":
        for k in range(3):
            angle = rng.uniform(-math.pi, math.pi)
            reach = rng.uniform(3, 7)
            tip = (math.cos(angle) * reach, math.sin(angle) * reach)
            d.line(0, 0, *tip, "#9c9b66", 0.5)
            d.flower(*tip, 1.5 + k * 0.15, "puff", "#edd050")
    elif species == "Banksia":
        if banksia_spikes:
            banksia_spike(d, (0, 0), side, seed)
        else:
            center = (side * 3, -7)
            d.line(0, 0, center[0], center[1] + 4.5, "#899570", 0.6)
            d.flower(*center, 2.3, "brush", "#dbc372")
    else:
        center = (side * 3, -4)
        d.line(0, 0, *center, "#899570", 0.6)
        d.flower(*center, 2.3, color="#f7e1df" if species in ("AppleBlossom", "CherryBlossom")
                 else "#f4efd9", petals=4 if species == "Leatherwood" else 5)
    d.end()
    d.end()


def canopy_surface(d, lobe, shoots, seed, species, flowers=True, depth=0.5, refined=False, banksia_spikes=False):
    cx, cy, rx, ry = lobe
    # A smaller opaque core supports the leaves without defining their outline.
    backing = crown_mass(d, cx, cy, rx * 0.88, ry * 0.88, seed, species, depth)
    visible = [branch_tip(shoot, 0.72) for shoot in shoots]
    if refined:
        visible = [species_surface_shoot(shoot[2], lobe, backing, seed * 101 + j, species)
                   for j, shoot in enumerate(shoots)]
    elif species == "BlueGum":
        visible = [upper_leaf_curve(hanging_shoot(shoot[2], lobe, backing, seed * 101 + j), lobe)
                   for j, shoot in enumerate(shoots)]
    flower_sites = []
    for j, shoot in enumerate(shoots):
        dx, dy = (shoot[2][0] - cx) / rx, (shoot[2][1] - cy) / ry
        angle = 0
        if species == "BlueGum" or (refined and species in GUM_SPECIES):
            angle = random.Random(seed * 101 + j).uniform(-24, 24)
        elif refined:
            sx, sy = visible[j][0]
            angle = (180 if sy > cy + ry * 0.4 else
                     (60 if sx > cx else -60) if abs(sx - cx) > rx * 0.65 else 0)
        elif dx * dx + dy * dy > 0.8:
            upright = species not in ("BlueGum", "WhiteGum", "BlackGum", "Stringybark")
            angle = (math.degrees(math.atan2(dy, dx)) + (90 if upright else -90) + 180) % 360 - 180
            if not upright:
                angle *= 0.7
        nodes = sprig(d, visible[j], seed * 101 + j, species=species,
                      flowers=flowers and species != "BlueGum" and not refined and j % 4 < 2,
                      leaf_angle=angle, shade=0.82 + depth * 0.18, refined=refined)
        if (species == "BlueGum" or refined) and flowers and j % 2 == 0:
            for k in (2, 4):
                if refined and species == "Banksia" and (k == 4 or j % 4):
                    continue
                side = 1 if (k + seed * 101 + j) % 2 else -1
                flower_sites.append((nodes[k], side, 1.5 + (seed + j + k) % 3 * 0.15, seed * 101 + j * 7 + k))
    for node, side, radius, flower_seed in flower_sites:
        if refined:
            angled_flowers(d, node, side, radius, flower_seed, species, banksia_spikes=banksia_spikes)
        else:
            blossom(d, node, side, radius)


def bark_marks(d, spine, species, trunk, seed):
    rng = random.Random(seed * 137 + sum(map(ord, species)))
    if species == "CherryBlossom":
        for _ in range(rng.randint(4, 8)):
            t = rng.uniform(0.12, 0.75)
            x, y = at(spine, t)
            width = (1 - t * 0.8) * rng.uniform(3, 8)
            d.line(x - width / 2, y, x + width / 2, y + rng.uniform(-1, 1), "#ad8b71", 0.8)
        return
    palette = ("#c4b99d", "#b8b9a0", "#d3cbb1") if species in ("BlueGum", "WhiteGum") else trunk
    for _ in range(rng.randint(2, 6)):
        middle = rng.uniform(0.15, 0.75)
        length = rng.uniform(0.035, 0.11)
        offset, width = rng.uniform(-0.35, 0.25), rng.uniform(0.15, 0.42)
        edges = [[], []]
        for j in range(6):
            t = middle + length * (j / 5 - 0.5) * 2
            x, y = at(spine, t)
            a, b, c = spine
            dx = 2 * ((1 - t) * (b[0] - a[0]) + t * (c[0] - b[0]))
            dy = 2 * ((1 - t) * (b[1] - a[1]) + t * (c[1] - b[1]))
            norm = math.hypot(dx, dy)
            radius = 11 * (1 - t * 0.8)
            spread = width * (0.18 + math.sin(j / 5 * math.pi) * rng.uniform(0.65, 1))
            for edge, side in zip(edges, (-1, 1)):
                distance = radius * (offset + side * spread)
                edge.append((x - dy / norm * distance, y + dx / norm * distance))
        points = edges[0] + list(reversed(edges[1]))
        d.path("M" + " L".join(f"{x:.2f},{y:.2f}" for x, y in points) + "Z", rng.choice(palette))


def trunk_with_roots(d, spine, trunk, seed):
    rng = random.Random(seed + 241)
    root_left, root_right = -rng.uniform(17, 23), rng.uniform(15, 21)
    for left, right, foot_left, foot_right, color in (
            (-1, 1, root_left, root_right, trunk[0]),
            (-0.85, 0.28, root_left + 5, root_right - 8, trunk[1])):
        edges = [[], []]
        for i in range(19):
            t = i / 18
            x, y = at(spine, t)
            radius = 11 * (1 - t * 0.8)
            for edge, side in zip(edges, (left, right)):
                edge.append((x + radius * side, y))
        points = edges[0] + list(reversed(edges[1]))
        outline = " L".join(f"{x:.2f},{y:.2f}" for x, y in points)
        d.path(f"M{foot_left},5 Q{edges[0][0][0]-2},0 {outline} "
               f"Q{edges[1][0][0]+2},0 {foot_right},4 L{foot_right-5},6 4,3 -4,6 {foot_left+5},5Z", color)


def ground_cover(d, seed):
    rng = random.Random(seed + 812)
    for _ in range(8):
        x, y = rng.uniform(-22, 23), rng.uniform(3, 8)
        for _ in range(rng.randint(2, 4)):
            tip_x, height = x + rng.uniform(-5, 5), rng.uniform(3, 10)
            d.path(f"M{x},{y} Q{x},{y-height*.6} {tip_x},{y-height}",
                   stroke=rng.choice(("#48683e", "#547445", "#76964f")), width=rng.uniform(0.6, 1.1))


def blue_gum(d, x, y, scale, variant, seed, wattle=False, species=None, flowers=True,
             refined=False, banksia_spikes=False):
    species = species or ("Wattle" if wattle else "BlueGum")
    wattle = species == "Wattle"
    orchard = species in ("AppleBlossom", "CherryBlossom")
    d.group(x, y, scale)
    rng = random.Random(seed)
    d.group(opacity=0.2)
    foliage_blob(d, 3, 5, 30, 5, seed, "#2b483d")
    d.end()
    lean = rng.uniform(-6, 6)
    spine = ((0, -7), (-9 + lean, -96 if wattle else -115), (3 + lean, -145 if wattle else -188))
    trunk = {
        "Wattle": ("#747564", "#97977f"), "Leatherwood": ("#5b6250", "#99987d"),
        "AppleBlossom": ("#6e6750", "#a89b77"), "CherryBlossom": ("#745c4e", "#ad8b71"),
        "BlackGum": ("#51574a", "#919681"), "Stringybark": ("#66523f", "#9a8060"),
        "Banksia": ("#625f47", "#9f9671"),
    }.get(species, ("#a1aa96", "#dbdcc5"))
    if orchard:
        spine = ((0, -7), (-6 + lean, -76), (3 + lean, -126))
    trunk_with_roots(d, spine, trunk, seed)
    bark_marks(d, spine, species, trunk, seed)
    lobes = ([(-53, -174, 46, 38), (-20, -207, 48, 39), (31, -203, 45, 38),
              (65, -167, 42, 34), (6, -163, 51, 35)] if variant == 1 else
             [(-75, -162, 44, 29), (-43, -206, 47, 32), (14, -221, 43, 35),
              (62, -190, 43, 32), (95, -151, 37, 28), (15, -164, 48, 32)])
    if wattle:
        lobes = [(cx * 1.12, cy * 0.79, rx * 1.07, ry * 0.88) for cx, cy, rx, ry in lobes]
    elif orchard:
        lobes = [(cx * (0.82 if species == "CherryBlossom" else 1.1), cy * 0.72,
                  rx * 0.9, ry * 0.9) for cx, cy, rx, ry in lobes]
    elif species == "Banksia":
        lobes = [(cx * 1.07, cy * 0.87, rx, ry * 0.92) for cx, cy, rx, ry in lobes]
    lobes = [(cx + rng.uniform(-6, 6), cy + rng.uniform(-6, 6),
              rx * rng.uniform(0.92, 1.08), ry * rng.uniform(0.92, 1.08)) for cx, cy, rx, ry in lobes]
    layers = []
    for cx, cy, rx, ry in lobes:
        depth = rng.random()
        perspective = 0.88 + depth * 0.24
        layers.append((depth, (cx, cy + depth * 10, rx * perspective,
                               ry * perspective * rng.uniform(0.87, 1.13))))
    layers.sort(key=lambda layer: layer[0])
    lobes = [lobe for _, lobe in layers]
    leaders = []
    for side in (-1, 1):
        side_lobes = [lobe for lobe in lobes if lobe[0] * side >= 0]
        tip_x = sum(lobe[0] for lobe in side_lobes) / len(side_lobes)
        tip_y = min(lobe[1] for lobe in side_lobes)
        leader = (at(spine, 0.56 if side < 0 else 0.67), (tip_x * 0.45, tip_y + 30), (tip_x, tip_y))
        branch(d, leader, 8, trunk[1])
        leaders.append(leader)
    count = (BLUE_GUM_SHOOT_COUNT if species == "BlueGum" or (refined and species in GUM_SPECIES)
             else 32 if refined else 20 if wattle else 24)
    growth = []
    for i, (cx, cy, rx, ry) in enumerate(lobes):
        leader = leaders[0 if cx < 0 else 1]
        limb = (at(leader, 0.35 + i * 0.08), (cx * 0.9, cy + ry * 0.4), (cx, cy))
        branch(d, limb, 4.2, trunk[1])
        shoots = branching_shoots(limb, (cx, cy, rx, ry), seed * 101 + i, count, species=species, refined=refined)
        if species != "BlueGum" and not refined:
            for shoot in shoots:
                branch(d, shoot, 2.3, "#87916c")
        growth.append(shoots)
    for i, ((depth, lobe), shoots) in enumerate(zip(layers, growth)):
        canopy_surface(d, lobe, shoots, seed * 31 + i, species, flowers, depth,
                       refined=refined, banksia_spikes=banksia_spikes)
    ground_cover(d, seed)
    d.end()


def corrected_tree(d, species, x, y, scale=1, close=False, flowers=True):
    blue_gum(d, x, y, scale, 2 if close else 1, round(x + y), species=species, flowers=flowers)


def distant_tree(d, x, y, scale, variant, seed, species, wash, refined=False, banksia_spikes=False):
    start = len(d.parts)
    blue_gum(d, x, y, scale, variant, seed, species=species, refined=refined, banksia_spikes=banksia_spikes)

    def muted(match):
        color = match.group()
        channels = [int(color[i:i + 2], 16) for i in (1, 3, 5)]
        return "#" + "".join(f"{round(c * (1 - wash) + haze * wash):02x}"
                             for c, haze in zip(channels, (151, 165, 158)))

    # Wash out the paint, not the tree's coverage of the landscape behind it.
    for i in range(start, len(d.parts)):
        d.parts[i] = re.sub(r"#[0-9a-fA-F]{6}", muted, d.parts[i])


def scene(variant, wattle=False, species=None, refined=False, banksia_spikes=False):
    species = species or ("Wattle" if wattle else "BlueGum")
    d = Drawing(712)
    # Preserve the actual game's sky, grass and near-camera grass silhouettes.
    background = base64.b64encode((OUT / "images/BareGrass-0.png").read_bytes()).decode()
    d.add(f'<image href="data:image/png;base64,{background}" width="800" height="450"/>')
    for i in sorted(range(15), key=lambda i: i % 3):
        distant_tree(d, i * 59 - 16, 264 + i % 3 * 3, 0.28 + i % 4 * 0.04,
                     variant, i * 3, species, wash=0.38 + i % 3 * 0.06,
                     refined=refined, banksia_spikes=banksia_spikes)
    trees = [(58, 281, 0.58), (266, 292, 1.02), (480, 278, 0.68),
             (641, 298, 0.78), (780, 281, 0.56)]
    if species in ("AppleBlossom", "CherryBlossom"):
        trees = [(70, 316, 0.70), (244, 302, 0.60), (418, 325, 0.83),
                 (596, 302, 0.64), (760, 320, 0.72)]
    # The foreground subject is additional to the complete middle row.
    for i, (x, y, scale) in sorted(enumerate(trees), key=lambda item: item[1][1]):
        blue_gum(d, x, y, scale, variant, 23 + i * 7, species=species,
                 refined=refined, banksia_spikes=banksia_spikes)
    if species in ("AppleBlossom", "CherryBlossom"):
        foreground = [(268, 408, 1.22)] if variant == 1 else [(105, 432, 1.55), (750, 435, 1.25)]
    else:
        foreground = [(408, 373, 1.42)] if variant == 2 else []
    for i, (x, y, scale) in enumerate(foreground):
        blue_gum(d, x, y, scale, variant, 51 + i * 7, species=species,
                 refined=refined, banksia_spikes=banksia_spikes)
    return d.finish()


def detail():
    d = Drawing(712)
    d.rect(0, 0, 800, 450, "#d7dfca")
    d.group(88, 325, 4)
    curve = ((0, 0), (60, -62), (143, -42))
    branch(d, curve, 2.9, "#7b856b")
    for i, t in enumerate([0.18, 0.36, 0.53, 0.7, 0.86]):
        node = at(curve, t)
        leaf(d, node, -1 if i % 2 else 1, 24, "#5b8370")
        if i in (1, 3):
            blossom(d, node, 1 if i % 2 else -1, 5)
    d.end()
    return d.finish()


def ground_detail():
    d = Drawing(712)
    d.rect(0, 0, 800, 450, "#789553")
    for i in range(100):
        y = d.rng.uniform(300, 450)
        d.tuft(d.rng.uniform(0, 800), y, (y - 270) / 200)
    for x, seed in ((135, 23), (405, 44), (670, 79)):
        blue_gum(d, x, 340, 3, 2, seed, flowers=False)
    return d.finish()


def branching_detail():
    d = Drawing(712)
    d.rect(0, 0, 800, 450, "#d7dfca")
    d.group(400, 225, 2.35)
    lobe = (0, 0, 100, 53)
    limb = ((-60, 44), (-21, 11), (0, 0))
    branch(d, limb, 5, "#9ca789")
    shoots = branching_shoots(limb, lobe, 23, BLUE_GUM_SHOOT_COUNT, species="BlueGum")
    canopy_surface(d, lobe, shoots, 23, "BlueGum")
    d.end()
    return d.finish()


def build_focus(variants=(2,), species="BlueGum"):
    banksia = species == "Banksia"
    if species not in ("BlueGum", "Banksia"):
        raise ValueError(f"No focused study configured for {species}")
    assets = OUT / "images"
    assets.mkdir(parents=True, exist_ok=True)
    sections = []
    for variant in variants:
        candidate = (banksia_image_ids(species) if banksia else focused_image_ids(species))[variant - 1]
        path = assets / f"{candidate}.png"
        if not path.exists():
            print(f"Rendering {species} composition {variant}", flush=True)
            svg = (scene(variant, species=species, refined=True, banksia_spikes=True)
                   if banksia else scene(variant, species=species))
            cairosvg.svg2png(bytestring=svg.encode(), write_to=str(path),
                            output_width=1600, output_height=900)
        cards = []
        options = ((f"Banksia-r18-{variant}", "Previous striped brushes: revision 18"),
                   (candidate, "Dense cylindrical spikes: revision 19")) if banksia else (
                       (f"BlueGum-r16-{variant}", "Previous upper edge: revision 16"),
                       (candidate, "Topmost growth tucked down: revision 17"))
        for image, title in options:
            crops = []
            with Image.open(assets / f"{image}.png") as full:
                boxes = (("canopy", (245, 55, 620, 265) if variant == 2 else (160, 85, 380, 235)),
                         ("flowers", (395, 75, 485, 160) if variant == 2 else (245, 120, 335, 205))) if banksia else (
                             ("canopy", (245, 0, 620, 202) if variant == 2 else (160, 28, 380, 195)),
                             ("distance", (0, 133, 255, 285)),
                             ("sides", (495, 90, 800, 285) if variant == 2 else (570, 100, 800, 285)))
                for name, box in boxes:
                    crop_path = assets / f"{image}-{name}-crop.png"
                    if not crop_path.exists():
                        scaled_box = tuple(round(value * (full.width / 800 if index % 2 == 0 else full.height / 450))
                                           for index, value in enumerate(box))
                        full.crop(scaled_box).save(crop_path)
                    crops.append(f'<details><summary>{name.capitalize()} crop from this image</summary>'
                                 f'<a href="images/{crop_path.name}" target="_blank" rel="noopener">'
                                 f'<img src="images/{crop_path.name}" alt="{title}: enlarged {name} crop"></a>'
                                 '<p>Enlarged crop of the actual scene, not a separate illustration.</p></details>')
            cards.append(f'<article><h3>{title}</h3><a href="images/{image}.png" target="_blank" rel="noopener">'
                         f'<img src="images/{image}.png" width="800" height="450" alt="{title} {species}"></a>'
                         f'<p><a href="images/{image}.png" target="_blank" rel="noopener">Open full-size image ↗</a></p>'
                         f'{"".join(crops)}{note_form(image)}</article>')
        title = "Large foreground tree" if variant == 2 else "Complete woodland row"
        sections.append(f'<section><h2>{title}</h2><div class="cards">{"".join(cards)}</div></section>')
    page = OUT / ("banksia-focus.html" if banksia else "blue-gum-focus.html")
    if not banksia:
        archive = OUT / "blue-gum-focus-r16.html"
        if page.exists() and not archive.exists() and "BlueGum-r17-" not in page.read_text():
            archive.write_text(page.read_text())
    template = BANKSIA_PAGE if banksia else FOCUS_PAGE
    page.write_text(template.replace("<!-- SECTIONS -->", "".join(sections)))
    from forage_gallery import build as build_gallery
    build_gallery(render_images=False)


def build_sheet():
    assets = OUT / "images"
    assets.mkdir(parents=True, exist_ok=True)
    species_order = ["Wattle", "Leatherwood", "WhiteGum", "BlackGum", "Stringybark",
                     "Banksia", "AppleBlossom", "CherryBlossom"]
    sections = []
    contact = Image.new("RGB", (2400, len(species_order) * 510), "#f4f1e8")
    labels = ImageDraw.Draw(contact)
    for row, species in enumerate(species_order + ["BlueGum"]):
        candidates = sheet_image_ids(species)
        for image in candidates:
            variant = int(image.rsplit("-", 1)[1])
            path = assets / f"{image}.png"
            if not path.exists():
                print(f"Rendering {species} composition {variant} at 1600x900", flush=True)
                cairosvg.svg2png(bytestring=scene(variant, species=species, refined=True).encode(),
                                write_to=str(path), output_width=1600, output_height=900)
        previous = f"{species}-r17-2" if species == "BlueGum" else f"{species}-r9-2"
        options = [(previous, "Previous B")] + [
            (image, "Revised " + ("A" if image.endswith("-1") else "B")) for image in candidates]
        cards = []
        for column, (image, label) in enumerate(options):
            with Image.open(assets / f"{image}.png") as full:
                if species != "BlueGum":
                    contact.paste(full.convert("RGB").resize((800, 450), Image.Resampling.LANCZOS),
                                  (column * 800, row * 510 + 50))
                    labels.text((column * 800 + 14, row * 510 + 12), f"{species} - {label}",
                                fill="#243b32", font_size=23)
                variant = int(image.rsplit("-", 1)[1])
                if species in ("AppleBlossom", "CherryBlossom"):
                    box = (140, 180, 390, 350) if variant == 1 else (0, 155, 305, 355)
                elif species in ("Wattle", "Banksia"):
                    box = (160, 85, 380, 235) if variant == 1 else (245, 55, 620, 265)
                else:
                    box = (160, 28, 380, 195) if variant == 1 else (245, 0, 620, 202)
                crop_path = assets / f"{image}-sheet-crop.png"
                if not crop_path.exists():
                    scaled = tuple(round(value * (full.width / 800 if i % 2 == 0 else full.height / 450))
                                   for i, value in enumerate(box))
                    full.crop(scaled).save(crop_path)
            cards.append(f'<article><h3>{label}</h3><a href="images/{image}.png" target="_blank" rel="noopener">'
                         f'<img src="images/{image}.png" width="800" height="450" alt="{species}: {label}" loading="lazy"></a>'
                         f'<p><a href="images/{image}.png" target="_blank" rel="noopener">Open full-size image ↗</a></p>'
                         f'<details><summary>Actual-scene canopy close-up</summary>'
                         f'<a href="images/{crop_path.name}" target="_blank" rel="noopener">'
                         f'<img src="images/{crop_path.name}" alt="{species} canopy crop" loading="lazy"></a>'
                         '<p>Native-resolution crop of the scene above.</p></details>'
                         f'{note_form(image)}</article>')
        title = "Blue gum: flower-angle reference" if species == "BlueGum" else species
        sections.append(f'<section id="{species}"><h2>{title}</h2><div class="cards">{"".join(cards)}</div></section>')
    sheet = assets / "TreeSheet-r18.png"
    if not sheet.exists():
        contact.save(sheet)
    links = " · ".join(f'<a href="#{species}">{species}</a>' for species in species_order + ["BlueGum"])
    (OUT / "tree-sheet.html").write_text(
        SHEET_PAGE.replace("<!-- LINKS -->", links).replace("<!-- SECTIONS -->", "".join(sections)))
    from forage_gallery import build as build_gallery
    build_gallery(render_images=False)


def build_improvements(reuse_images=True):
    from forage_gallery import render
    assets = OUT / "images"
    rows = []
    species_order = ["BlueGum", "Wattle"] + sorted(TREE_SPECIES - {"BlueGum", "Wattle"})
    for species in species_order:
        previews = preview_image_ids(species)
        for variant, image in enumerate(previews, 1):
            path = assets / f"{image}.png"
            if not reuse_images or not path.exists():
                cairosvg.svg2png(bytestring=render(species, variant, revised=True).encode(), write_to=str(path))
        cards = []
        for image, label in [(f"{species}-r8-2", "Previous pass: proposal B"),
                             (previews[0], "Revised proposal A"), (previews[1], "Revised proposal B")]:
            cards.append(f'<article><h3>{label}</h3><a href="images/{image}.png" target="_blank" rel="noopener">'
                         f'<img loading="lazy" src="images/{image}.png" width="800" height="450" alt="{species}: {label}">'
                         f'</a><a class="enlarge" href="images/{image}.png" target="_blank" rel="noopener">'
                         f'Open full-size image ↗</a>{note_form(image)}</article>')
        rows.append(f'<section id="{species}"><h2>{species}</h2><div class="cards">{"".join(cards)}</div></section>')
    for image, svg in (("Tree-r5-ground", ground_detail), ("BlueGum-r9-detail", branching_detail)):
        path = assets / f"{image}.png"
        if not reuse_images or not path.exists():
            cairosvg.svg2png(bytestring=svg().encode(), write_to=str(path))
    links = " · ".join(f'<a href="#{species}">{species}</a>' for species in species_order)
    archive = OUT / "tree-improvements-r8.html"
    if not archive.exists():
        archive.write_text((OUT / "tree-improvements.html").read_text())
    (OUT / "tree-improvements.html").write_text(
        IMPROVEMENTS_PAGE.replace("<!-- LINKS -->", links).replace("<!-- ROWS -->", "\n".join(rows)))


def build(reuse_images=True):
    assets = OUT / "images"
    for species in ["BlueGum", "Wattle"]:
        for variant in [1, 2]:
            path = assets / f"{species}-r4-{variant}.png"
            if not reuse_images or not path.exists():
                cairosvg.svg2png(bytestring=scene(variant, species == "Wattle").encode(),
                                write_to=str(path))
    detail_path = assets / "BlueGum-r3-detail.png"
    if not reuse_images or not detail_path.exists():
        cairosvg.svg2png(bytestring=detail().encode(), write_to=str(detail_path))
    cards = []
    for image, title, caption in [
        ("BlueGum-0", "Existing", "Original game artwork, unchanged."),
        ("BlueGum-r4-1", "A · Layered woodland", "Five prominent trees, solid but muted distant trees, irregular shaded foliage clumps, and the original grass framing."),
        ("BlueGum-r4-2", "B · Large foreground gum", "The same layered foliage and original ground, with a larger foreground tree. No parallel bark stripes."),
    ]:
        cards.append(f'<article><h2>{title}</h2><a href="images/{image}.png" target="_blank">'
                     f'<img src="images/{image}.png" alt="{title} blue gum"></a>'
                     f'<p>{caption}</p>{note_form(image)}</article>')
    (OUT / "blue-gum.html").write_text(PAGE.replace("<!-- CARDS -->", "".join(cards)))
    print(f"Blue-gum study: {OUT / 'blue-gum.html'}")


PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Blue gum — revised canopy study</title>
<style>
*{box-sizing:border-box}body{margin:0;padding:28px;background:#f4f1e8;color:#243b32;font:16px/1.5 system-ui}
h1{font:38px Georgia,serif}h2{font-size:19px}header,main{max-width:1700px;margin:auto}
header p{max-width:1000px}.cards{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:18px}
article{border:1px solid #c9d1bf;border-radius:8px;overflow:hidden;background:#fffcf4}
article h2,article p{margin:12px}img{display:block;width:100%;height:auto}
.fix-note{border-top:1px solid #d6dccd;padding:12px;font-size:14px}summary{cursor:pointer;font-weight:650}
.fix-note label{display:block;margin-top:10px}.fix-note textarea{display:block;width:100%;resize:vertical;
font:inherit;padding:8px;margin:6px 0;border:1px solid #bdc8b8;background:#fffdf7}
button{font:inherit;padding:8px;border:1px solid #bdc8b8;border-radius:5px;background:#e7eddf;cursor:pointer}
.note-status{display:block;margin-top:7px;font-size:12px}.detail{max-width:800px;margin:30px auto}
#status{color:#785a3c}a{color:#426e50}@media(max-width:950px){.cards{grid-template-columns:1fr}body{padding:16px}}
</style></head><body><header><a href="/">← All forage scenes</a><h1>Blue gum: keep the canopy, fix the structure.</h1>
<p>Revision 4 keeps background trees opaque, using muted colours rather than transparency for distance.
It retains irregular shaded foliage clumps rather than flat ovals, more trees in the background,
and the original game's grass framing. A keeps five prominent trees; B retains the large foreground tree you liked.
Leaves and flowers share twig nodes, and the bark no longer uses repeated vertical stripes.</p>
<p>Write <strong>what you like</strong> and <strong>what needs fixing</strong> under each image.
These are separate study images: earlier voting artwork and choices have not been overwritten.</p>
<p id="status" role="status">Loading saved notes…</p></header><main>
<div class="cards"><!-- CARDS --></div>
<div class="detail" id="attachment"><h2>Attachment detail</h2><img src="images/BlueGum-r3-detail.png"
alt="Enlarged branch: alternate leaves joined by petioles, and flower cups rooted at leaf axils">
<p>Enlarged construction study using the same leaf and flower attachment helpers: twig → node → petiole → leaf;
flower cups start at those same nodes. No independently scattered leaves or flowers.
This is a stylised adult blue gum; leaf and flower sizes are exaggerated for readability.</p></div>
</main><script src="notes.js"></script><script>
(async()=>{
  const status=document.querySelector("#status");
  try {
    const response=await fetch("/api/choices");
    if(!response.ok) throw new Error(await response.text());
    const review=await response.json();
    forageNotes.load(review.image_feedback || {});
    status.textContent="Notes save to the same review log, separately for each exact image.";
  } catch(error) {status.textContent="Notes unavailable: "+error.message;}
})();
</script></body></html>
"""

FOCUS_PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Blue gum: focused foliage study</title>
<style>
*{box-sizing:border-box}body{margin:0;padding:24px;background:#f4f1e8;color:#243b32;font:16px/1.5 system-ui}
header,main{max-width:1700px;margin:auto}a{color:#426e50}h1{font:38px Georgia,serif}
.cards{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:18px}
article{background:#fffcf4;border:1px solid #c9d1bf;border-radius:8px;overflow:hidden}
article h3,article p{margin:12px}img{display:block;width:100%;height:auto}a img{cursor:zoom-in}
details{padding:12px}summary{cursor:pointer;font-weight:650}.fix-note{border-top:1px solid #d6dccd}
.fix-note textarea{display:block;width:100%;font:inherit;margin:8px 0;padding:8px}
button{font:inherit;padding:8px;border:1px solid #bdc8b8;background:#e7eddf;border-radius:5px;cursor:pointer}
.note-status{display:block;font-size:12px;margin-top:7px}.fix-note[data-dirty=true] summary{color:#98642d}
@media(max-width:950px){.cards{grid-template-columns:1fr}body{padding:16px}}
</style></head><body><header><a href="/">All forage scenes</a> ·
<a href="tree-improvements.html">Previous all-species pass</a>
<h1>Blue gum: foliage reaching the upper clump edges</h1>
<p>A focused candidate for every tree in the scene, including those in the distance.
The uppermost leaf clusters sit a little lower again to tuck the remaining stalk tips into the crown.
Main spray stems remain hidden. Side foliage, flower size and frequency, trunks and scene layout
are unchanged; attached flowers move with their upper leaf clusters.</p>
<p>The candidate is rendered at 1600 × 900, with native-resolution crops.
The previous revision remains at its original resolution. These are concept renders, not in-app captures.</p>
<p><a href="blue-gum-focus-r16.html">Previous comparison and all earlier passes and notes</a></p>
<p>Click any image or its full-size link to see the entire image. The expandable close-ups are crops from
that exact scene. Notes belong to the full scene above them and save separately for each revision.
All completed choices, other species and town previews are unchanged.</p>
<p id="status" role="status">Loading saved notes…</p></header><main><!-- SECTIONS --></main>
<script src="notes.js"></script><script>
(async()=>{
  const status=document.querySelector("#status");
  try {
    const response=await fetch("/api/choices");
    if(!response.ok) throw new Error(await response.text());
    const review=await response.json();
    forageNotes.load(review.image_feedback || {});
    status.textContent="Your existing review is preserved. Optional notes save against these exact images.";
  } catch(error) {status.textContent="Notes unavailable: "+error.message;}
})();
</script></body></html>
"""

BANKSIA_PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Banksia: cylindrical flower spikes</title>
<style>
*{box-sizing:border-box}body{margin:0;padding:24px;background:#f4f1e8;color:#243b32;font:16px/1.5 system-ui}
header,main{max-width:1700px;margin:auto}a{color:#426e50}h1{font:38px Georgia,serif}
.cards{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:18px}
article{background:#fffcf4;border:1px solid #c9d1bf;border-radius:8px;overflow:hidden}
article h3,article p{margin:12px}img{display:block;width:100%;height:auto}a img{cursor:zoom-in}
details{padding:12px}summary{cursor:pointer;font-weight:650}.fix-note{border-top:1px solid #d6dccd}
.fix-note textarea{display:block;width:100%;font:inherit;margin:8px 0;padding:8px}
button{font:inherit;padding:8px;border:1px solid #bdc8b8;background:#e7eddf;border-radius:5px;cursor:pointer}
.note-status{display:block;font-size:12px;margin-top:7px}.fix-note[data-dirty=true] summary{color:#98642d}
@media(max-width:950px){.cards{grid-template-columns:1fr}body{padding:16px}}
</style></head><body><header><a href="/">Completed review</a> · <a href="tree-sheet.html">All tree comparisons</a>
<h1>Banksia: dense golden cylinders, not striped ladders</h1>
<p>A new flower suggestion for silver banksia: rounded cylindrical spikes with many tiny, staggered florets,
soft side shading and short stalks. No repeated horizontal bars. Flower angles, attachment points,
frequency, foliage and scene layout are retained so this comparison isolates the flower shape.</p>
<p>Both compositions are 1600 × 900. Click an image for the full scene, or expand the flower close-up
to inspect a crop of that actual image. Close-ups are enlarged for inspection, not separately rendered illustrations.</p>
<p>Earlier images and saved feedback are unchanged. Other forage scenes remain at the written-planning stage;
this is a concept preview, not an in-game change.</p>
<p id="status" role="status">Loading saved notes…</p></header><main><!-- SECTIONS --></main>
<script src="notes.js"></script><script>
(async()=>{
  const status=document.querySelector("#status");
  try {
    const response=await fetch("/api/choices");
    if(!response.ok) throw new Error(await response.text());
    const review=await response.json();
    forageNotes.load(review.image_feedback || {});
    status.textContent="Your completed review is preserved. Optional notes save against each exact image.";
  } catch(error) {status.textContent="Notes unavailable: "+error.message;}
})();
</script></body></html>
"""

SHEET_PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Tree sheet: foliage and flower angles</title>
<style>
*{box-sizing:border-box}body{margin:0;padding:24px;background:#f4f1e8;color:#243b32;font:16px/1.5 system-ui}
header,main{max-width:1800px;margin:auto}a{color:#426e50}h1{font:38px Georgia,serif}
.cards{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px}
article{background:#fffcf4;border:1px solid #c9d1bf;border-radius:8px;overflow:hidden}
article h3,article p{margin:12px}img{display:block;width:100%;height:auto}a img{cursor:zoom-in}
details{padding:12px}summary{cursor:pointer;font-weight:650}.fix-note{border-top:1px solid #d6dccd}
.fix-note textarea{display:block;width:100%;font:inherit;margin:8px 0;padding:8px}
button{font:inherit;padding:8px;border:1px solid #bdc8b8;background:#e7eddf;border-radius:5px;cursor:pointer}
.note-status{display:block;font-size:12px;margin-top:7px}.fix-note[data-dirty=true] summary{color:#98642d}
section{scroll-margin-top:12px}nav{margin:18px 0}
@media(max-width:1000px){.cards{grid-template-columns:1fr}body{padding:16px}}
</style></head><body><header><a href="/">Completed review</a> ·
<a href="tree-improvements.html">Previous tree pass</a> · <a href="blue-gum-focus.html">Approved blue-gum foliage</a>
<h1>Other trees: fuller foliage and varied flower angles</h1>
<p>Eight species with the approved hidden-stem foliage treatment, adapted to their own leaf forms.
Compare the previous B image with both revised compositions. Leaves cover the textured canopy,
while trunks, rooted bases, scene layouts and opaque distant trees are retained.
Wattle keeps compound fronds; banksia keeps toothed leaves and upright-leaning brushes;
leatherwood and orchard trees retain their broad leaves and petalled flowers.</p>
<p>Flowers are painted over each clump's leaves at varied angles and viewing depths, still joined to
leaf nodes. Gum flower cups no longer all face upward; banksia brushes retain a more upright habit.
The blue-gum comparison below isolates the flower-angle change from its approved foliage.</p>
<p>New scenes are 1600 × 900, with full-size links and native-resolution close-ups.
These are concept renders, not in-game changes. Earlier images, notes, completed votes and town layouts are unchanged.</p>
<p><a href="images/TreeSheet-r18.png" target="_blank" rel="noopener">Open the complete eight-species comparison sheet ↗</a>
— individual full-size images below show finer detail than the overview.</p>
<nav><!-- LINKS --></nav><p id="status" role="status">Loading saved notes…</p></header>
<main><!-- SECTIONS --></main><script src="notes.js"></script><script>
(async()=>{
  const status=document.querySelector("#status");
  try {
    const response=await fetch("/api/choices");
    if(!response.ok) throw new Error(await response.text());
    const review=await response.json();
    forageNotes.load(review.image_feedback || {});
    status.textContent="Your completed review is preserved. Optional notes save against each exact image.";
  } catch(error) {status.textContent="Notes unavailable: "+error.message;}
})();
</script></body></html>
"""

IMPROVEMENTS_PAGE = """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Tree improvements — foliage edges and canopy depth</title>
<style>
*{box-sizing:border-box}body{margin:0;padding:28px;background:#f4f1e8;color:#243b32;font:16px/1.5 system-ui}
header,main{max-width:1700px;margin:auto}header p{max-width:1000px}a{color:#426e50}
h1{font:38px Georgia,serif}h2{margin-top:36px}h3{font-size:17px;margin:12px}
.cards{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:18px}
article{background:#fffcf4;border:1px solid #c9d1bf;border-radius:8px;overflow:hidden}
img{display:block;width:100%;height:auto}.detail{max-width:800px;margin:24px auto}
.enlarge{display:block;padding:10px 12px}a img{cursor:zoom-in}
summary{cursor:pointer;font-weight:650}.fix-note{padding:12px;border-top:1px solid #d6dccd}
.fix-note textarea{display:block;width:100%;font:inherit;margin:8px 0;padding:8px}
button{font:inherit;padding:8px;border:1px solid #bdc8b8;background:#e7eddf;border-radius:5px;cursor:pointer}
.note-status{display:block;font-size:12px;margin-top:7px}.fix-note[data-dirty=true] summary{color:#98642d}
@media(max-width:950px){.cards{grid-template-columns:1fr}body{padding:16px}}
</style></head><body><header><a href="/">← Completed scene review</a>
<h1>Tree improvements: foliage edges and canopy depth</h1>
<p><a href="high-density-town.html">Also new: three high-density town options</a></p>
<p>Your completed choices are unchanged. Species-specific leaves now reach around the top, bottom and sides of
each clump, with the textured core behind them. Clumps sit at varied depths, with differing size, shape and shading;
nearer clumps overlap the foliage of those behind. Small leaves and concealed inner branches are retained.
The full middle row, solid backgrounds, road-free orchards, varied bark and rooted
trunk bases are retained. The previous B image is a reference, not an assumed winner.</p>
<p><a href="tree-improvements-r8.html">Previous pass and all its saved notes</a></p>
<p>This is not the final combined design or an in-game change. Other feedback remains outstanding, including
species silhouettes, garden layouts, background scenery in non-woodland scenes, and banksia flower shapes.
Notes here are optional and never reopen or replace your completed votes.</p>
<nav><!-- LINKS --></nav><p><a href="#ground">Trunk/ground close-up</a> ·
<a href="#attachment">Attachment detail</a></p><p id="status" role="status">Loading saved notes…</p>
</header><main>
<details class="detail" id="ground"><summary>Trunk/ground close-up — three different trees</summary>
<a href="images/Tree-r5-ground.png" target="_blank" rel="noopener"><img loading="lazy"
src="images/Tree-r5-ground.png" alt="Three gum trunks with different bark markings and grass overlapping their root flares"></a>
<a class="enlarge" href="images/Tree-r5-ground.png" target="_blank" rel="noopener">Open full-size image ↗</a></details>
<details class="detail" id="attachment"><summary>Branching detail — shoots emerging through foliage</summary>
<a href="images/BlueGum-r9-detail.png" target="_blank" rel="noopener">
<img loading="lazy" src="images/BlueGum-r9-detail.png" alt="Gum foliage wrapping around the edges of a textured canopy core"></a>
<a class="enlarge" href="images/BlueGum-r9-detail.png" target="_blank" rel="noopener">Open full-size image ↗</a></details>
<!-- ROWS -->
</main><script src="notes.js"></script><script>
(async()=>{
  const status=document.querySelector("#status");
  try {
    const response=await fetch("/api/choices");
    if(!response.ok) throw new Error(await response.text());
    const review=await response.json();
    forageNotes.load(review.image_feedback || {});
    status.textContent="Your existing review is preserved. Optional notes save against these exact images.";
  } catch(error) {status.textContent="Notes unavailable: "+error.message;}
})();
</script></body></html>
"""

if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--focus", action="store_true", help="Render only the focused blue-gum comparison")
    parser.add_argument("--both", action="store_true", help="Include both blue-gum compositions with --focus")
    parser.add_argument("--sheet", action="store_true", help="Render the high-resolution other-tree comparison sheet")
    parser.add_argument("--banksia", action="store_true", help="Render only the new banksia flower comparison")
    args = parser.parse_args()
    if args.banksia and (args.focus or args.sheet or args.both):
        parser.error("--banksia cannot be combined with other study options")
    if args.sheet and (args.focus or args.both):
        parser.error("--sheet cannot be combined with --focus or --both")
    if args.both and not args.focus:
        parser.error("--both requires --focus")
    if args.banksia:
        build_focus((2, 1), species="Banksia")
    elif args.sheet:
        build_sheet()
    elif args.focus:
        build_focus((2, 1) if args.both else (2,))
    else:
        build()
