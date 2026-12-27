#!/usr/bin/env python3
"""Makes the heights of the island Kalvessa: `tools/maps/kalvessa.py packs/std/maps/kalvessa.png`.

The picture covers the whole map from north to south and from west to east. Its darkest value is the bed of the sea and its brightest one lies above the highest summit, as the layer in `packs/std/maps/kalvessa.toml` says.
Positions below are kilometres to the east and north of the middle of the map, and heights are metres. The same input always gives the same file.
"""

import math
import multiprocessing
import random
import struct
import sys
import zlib

SIZE = 24.0
PIXELS = 1280
LOWEST, HIGHEST = -230.0, 470.0
DEPTH = -220.0

# Corners of a smooth curve along the coast of the main island, clockwise from the north.
COAST = [
    (0.35, 6.75), (1.3, 7.9), (2.7, 8.1), (3.7, 6.75), (4.7, 6.65), (5.5, 5.4), (6.8, 5.0), (7.8, 3.9), (8.1, 2.7), (7.0, 1.95),
    (6.42, 1.45), (6.33, 0.8), (6.42, 0.15), (6.95, -0.35), (7.9, -0.9), (8.4, -2.0), (7.3, -2.9), (7.1, -4.3), (5.8, -4.5), (5.7, -6.0),
    (4.2, -7.5), (2.4, -7.0), (0.95, -6.72), (0.25, -6.72), (-0.5, -6.78), (-1.6, -7.8), (-3.2, -7.6), (-3.9, -6.3), (-5.3, -6.2), (-6.0, -5.1),
    (-7.2, -4.6), (-7.72, -3.75), (-8.7, -3.0), (-8.5, -1.8), (-7.15, -1.05), (-7.4, -0.2), (-8.6, 0.7), (-8.8, 2.1), (-7.5, 2.8), (-7.1, 4.1),
    (-5.7, 4.5), (-5.6, 5.9), (-4.4, 7.2), (-2.8, 7.3), (-1.75, 6.65), (-0.95, 6.42), (-0.3, 6.4),
]
# Small islands: middle, radius and height.
ISLETS = [((9.6, 6.9), 0.95, 95.0), ((-9.7, -6.2), 1.1, 70.0)]
# Crests of the mountains: points with their heights, and the width on both sides.
RIDGES = [
    ([(-0.9, 4.0, 275), (0.6, 4.7, 290), (2.2, 4.9, 250), (3.6, 4.2, 190), (4.6, 3.0, 150)], 1.05),
    ([(-0.9, 4.0, 275), (-2.3, 3.7, 265), (-3.7, 4.1, 200), (-4.9, 3.6, 120)], 0.95),
    ([(-0.9, 4.0, 220), (-0.5, 2.6, 180), (0.3, 1.5, 120)], 0.7),
    ([(4.0, 2.6, 130), (4.4, 1.2, 210), (4.3, -0.4, 190), (4.7, -1.7, 110)], 0.62),
    ([(1.1, 0.25, 145), (1.5, 0.05, 120)], 0.42),
    ([(3.6, -3.6, 110), (5.0, -3.2, 170), (6.2, -2.7, 120)], 0.7),
    ([(-4.0, -3.2, 80), (-5.2, -3.4, 145), (-6.3, -3.5, 110)], 0.6),
    ([(-6.4, 2.2, 90), (-7.0, 1.3, 70)], 0.5),
    ([(-0.4, -1.9, 80), (1.6, -1.8, 95)], 0.5),
]
# Ground that rises evenly from the quay of the port to the town: two corners, and the heights at the eastern and at the western side.
SLOPE = ((5.35, 0.05), (6.36, 1.45), 2.5, 34.0)
# Middle of the quay from south to north, and half of its length.
QUAY = (0.69, 0.345)
# Level places for towns and other sites: middle, radius of the calm ground and way to the ground around it.
SITES = [
    ((5.6, 1.8), 0.3, 0.3), ((5.8, -0.5), 0.35, 0.3), ((-3.9, 0.9), 0.5, 0.5), ((2.5, -3.0), 0.5, 0.5),
    ((2.9, 6.3), 0.3, 0.3), ((-2.6, 5.7), 0.22, 0.3), ((-4.6, 5.2), 0.2, 0.3), ((-6.6, 2.95), 0.2, 0.3), ((-6.0, 0.4), 0.22, 0.3),
    ((-5.2, -1.6), 0.25, 0.3), ((-6.7, -2.6), 0.2, 0.3), ((-4.3, -5.2), 0.22, 0.3), ((-2.3, -1.9), 0.25, 0.3), ((-2.0, 2.1), 0.2, 0.3),
    ((0.9, 3.0), 0.18, 0.25), ((2.6, 1.6), 0.2, 0.3), ((2.9, 3.2), 0.17, 0.25), ((5.9, 3.6), 0.2, 0.3), ((4.6, 5.0), 0.2, 0.3),
    ((6.6, -1.7), 0.2, 0.3), ((3.0, -1.0), 0.2, 0.3), ((4.3, -5.2), 0.22, 0.3), ((1.2, -6.2), 0.2, 0.3), ((-2.3, -6.1), 0.2, 0.3),
    ((1.0, -0.8), 0.2, 0.3), ((0.8, 6.0), 0.35, 0.4), ((-0.9, 4.0), 0.03, 0.12),
]
# Beaches: middle of the waterline, heading of the way out to the sea, half of the length, and rise of the ground in percent.
BEACHES = [((-0.95, 6.42), 0.0, 0.30, 5.0), ((-7.72, -3.75), 232.0, 0.26, 17.0), ((0.25, -6.72), 180.0, 0.25, 7.0)]
# Pans of salt behind a flat shore.
SALT = ((-7.05, -0.95), 0.42)
# Water that is dredged for large ships: middle, half of the extent, depth.
HARBOR = [((7.0, 0.75), (0.62, 0.46), -14.0), ((7.95, 1.0), (0.6, 0.22), -17.0)]

random.seed(4711)
TABLE = [random.random() for _ in range(4096)]


def smooth(t):
    t = min(max(t, 0.0), 1.0)
    return t * t * (3.0 - 2.0 * t)


def mix(a, b, t):
    return a + (b - a) * t


def noise(x, y):
    """Smooth noise from 0 to 1 with a period of one unit."""
    i, k = math.floor(x), math.floor(y)
    u, v = x - i, y - k
    u, v = u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v)
    at = lambda i, k: TABLE[(i * 1619 + k * 3167 + (i * k ^ i << 3)) & 4095]
    return mix(mix(at(i, k), at(i + 1, k), u), mix(at(i, k + 1), at(i + 1, k + 1), u), v)


def layered(x, y, octaves):
    total, weight, whole = 0.0, 0.5, 0.0
    for n in range(octaves):
        # Turned from layer to layer, so that the directions of the grids do not show.
        total += noise(x + 17.3 * n, y - 9.1 * n) * weight
        whole += weight
        x, y, weight = 1.6 * x - 1.2 * y, 1.2 * x + 1.6 * y, weight * 0.5
    return total / whole


def curve(points):
    """Closed curve through points."""
    out, count = [], len(points)
    for i in range(count):
        a, b, c, d = (points[(i + k) % count] for k in (-1, 0, 1, 2))
        for step in range(8):
            t = step / 8.0
            out.append(tuple(0.5 * (2 * b[n] + (c[n] - a[n]) * t + (2 * a[n] - 5 * b[n] + 4 * c[n] - d[n]) * t * t + (3 * b[n] - a[n] - 3 * c[n] + d[n]) * t ** 3) for n in (0, 1)))
    return out


SHORE = curve(COAST)


def to_segment(x, y, a, b):
    """Distance from a straight piece and the share of it at the nearest place."""
    dx, dy = b[0] - a[0], b[1] - a[1]
    t = min(max(((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy), 0.0), 1.0)
    return math.hypot(x - a[0] - dx * t, y - a[1] - dy * t), t


def inland(x, y):
    """Distance from the coast of the main island, positive on land."""
    best, inside = 1e9, False
    for i, a in enumerate(SHORE):
        b = SHORE[i - 1]
        dx, dy = b[0] - a[0], b[1] - a[1]
        t = ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy)
        t = 0.0 if t < 0.0 else 1.0 if t > 1.0 else t
        ex, ey = x - a[0] - dx * t, y - a[1] - dy * t
        best = min(best, ex * ex + ey * ey)
        if (a[1] > y) != (b[1] > y) and x < a[0] + dx * (y - a[1]) / dy:
            inside = not inside
    return math.sqrt(best) if inside else -math.sqrt(best)


STEP = 0.08
COUNT = int(SIZE / STEP) + 3


def shore_row(k):
    return [inland(i * STEP - SIZE / 2, k * STEP - SIZE / 2) for i in range(COUNT)]


SHORE_GRID = []


def shore_distance(x, y):
    u, v = (x + SIZE / 2) / STEP, (y + SIZE / 2) / STEP
    u, v = min(max(u, 0.0), COUNT - 1.001), min(max(v, 0.0), COUNT - 1.001)
    i, k = int(u), int(v)
    u, v = u - i, v - k
    low, high = SHORE_GRID[k], SHORE_GRID[k + 1]
    return mix(mix(low[i], low[i + 1], u), mix(high[i], high[i + 1], u), v)


def calm(x, y):
    """Share from 0 to 1 with which the coast keeps to its curve: at the harbor, the beaches and the salt pans."""
    share = smooth((1.55 - math.hypot(x - 6.7, y - 0.7)) / 0.5)
    share = max(share, smooth((1.3 - math.hypot(x - SALT[0][0], y - SALT[0][1])) / 0.5))
    for (at, _, half, _) in BEACHES:
        share = max(share, smooth((half + 0.45 - math.hypot(x - at[0], y - at[1])) / 0.3))
    return share


def wild(x, y):
    """Ground without its sites, beaches and the harbor."""
    rest = 1.0 - calm(x, y)
    wx = (layered(x / 1.7 + 5.0, y / 1.7, 4) - 0.5) * 1.5 * rest
    wy = (layered(x / 1.7, y / 1.7 + 31.0, 4) - 0.5) * 1.5 * rest
    d = shore_distance(x + wx, y + wy) + (layered(x / 0.33, y / 0.33, 3) - 0.5) * 0.12 * rest
    islet = 0.0
    for (at, radius, peak) in ISLETS:
        own = radius - math.hypot(x + wx * 0.8 - at[0], y + wy * 0.8 - at[1])
        if own > d:
            d, islet = own, peak * smooth(own / radius * 1.3) * (0.7 + 0.5 * layered(x / 0.5, y / 0.5, 3))
    # Some coasts are flat, and others fall to the sea as cliffs.
    cliff = smooth((layered(x / 2.3 + 11.0, y / 2.3 + 3.0, 2) - 0.45) / 0.18) * rest
    if d <= 0.0:
        out = -d
        shelf = mix(0.045, 0.10, cliff) * 1000.0
        depth = 1.0 * smooth(out / 0.02) + shelf * min(out, 0.16) + 24.0 * max(out - 0.16, 0.0) ** 0.9
        depth += 150.0 * smooth((out - 0.9) / 2.6) + 9.0 * (layered(x / 0.8, y / 0.8, 3) - 0.5) * smooth(out / 0.5)
        return max(-depth, DEPTH)
    hills = layered(x / 1.25 + 3.0, y / 1.25, 5)
    ground = 2.0 + 26.0 * (1.0 - math.exp(-d / 0.8)) + cliff * 24.0 * smooth(d / 0.07) + (hills - 0.42) * 78.0 * smooth(d / 0.9)
    # A bank behind the beach, which keeps the sand narrow.
    ground += 4.0 * smooth(d / 0.09) * (1.0 - smooth((d - 0.25) / 0.5))
    mountains = 0.0
    for (points, width) in RIDGES:
        near, total, weights = 1e9, 0.0, 0.0
        for a, b in zip(points, points[1:]):
            away, share = to_segment(x + wx * 0.35, y + wy * 0.35, a, b)
            # Every piece has a say, so that the height does not jump where the nearest one changes.
            weight = 1.0 / (away + 0.02) ** 3
            near, total, weights = min(near, away), total + mix(a[2], b[2], share) * weight, weights + weight
        if near < 3.2 * width:
            own = total / weights * math.exp(-((near / width) ** 1.35))
            # The highest crest counts, and passes between two of them stay round.
            mountains = max(mountains, own) + 0.25 * min(mountains, own)
    if mountains > 1.0:
        crest = 1.0 - abs(2.0 * layered(x / 1.05 + 40.0 + wx, y / 1.05 + wy, 5) - 1.0)
        mountains *= 0.56 + 0.56 * crest * crest
    ground = max(ground, 1.5) + (mountains + islet) * smooth(d / 0.45)
    return max(ground, 0.6 + 2.5 * smooth(d / 0.05))


def plane(at, reach):
    """Height and slope of the wild ground around a place, of which gentle ones stay."""
    x, y = at
    ring = [(math.cos(a), math.sin(a)) for a in (n * math.pi / 8 for n in range(16))]
    heights = [wild(x + reach * c, y + reach * s) for c, s in ring]
    middle = (sum(heights) + 4.0 * wild(x, y)) / 20.0
    east = sum(h * c for h, (c, _) in zip(heights, ring)) / 8.0 / reach
    north = sum(h * s for h, (_, s) in zip(heights, ring)) / 8.0 / reach
    steep = math.hypot(east, north)
    gentle = min(1.0, 35.0 / steep) if steep > 0.0 else 0.0
    return middle, east * gentle, north * gentle


PLANES = []


def height(x, y):
    h = wild(x, y)
    for ((cx, cy), radius, blend), (level, east, north) in zip(SITES, PLANES):
        away = math.hypot(x - cx, y - cy)
        if away < radius + blend:
            even = max(level, 4.0) + east * (x - cx) + north * (y - cy) + (h - level) * 0.12
            h = mix(h, even, smooth((radius + blend - away) / blend)) if h > 0.0 else h
    (west, south), (east, north), low, high = SLOPE
    away = math.hypot(max(west - x, x - east, 0.0), max(south - y, y - north, 0.0))
    if away < 0.35 and h > 0.0:
        # The quay itself is level.
        share = min(max((east - 0.24 - x) / (east - 0.24 - west), 0.0), 1.0)
        h = mix(h, low + (high - low) * share ** 1.25 + (h - 20.0) * 0.06 * share, smooth(1.0 - away / 0.35))
        # Beside the quay the shore has a bank as everywhere.
        beside = smooth((abs(y - QUAY[0]) - QUAY[1]) / 0.055)
        h = max(h, 8.0 * smooth(shore_distance(x, y) / 0.11) * beside * smooth(1.0 - away / 0.35))
    (cx, cy), radius = SALT
    away = math.hypot(x - cx, y - cy)
    if away < radius + 0.35:
        h = mix(h, 1.8, smooth((radius + 0.35 - away) / 0.35)) if h > 0.0 else h
    for ((cx, cy), heading, half, percent) in BEACHES:
        ahead = (math.sin(math.radians(heading)), math.cos(math.radians(heading)))
        out = (x - cx) * ahead[0] + (y - cy) * ahead[1]
        side = abs((x - cx) * ahead[1] - (y - cy) * ahead[0])
        share = smooth((half + 0.18 - side) / 0.18) * smooth((out + 0.42) / 0.2) * smooth((0.45 - out) / 0.25)
        if share > 0.0:
            rise = percent * 10.0
            if out < 0.0:
                # Sand up to three metres and a half, and gentle ground behind it.
                sand = 3.5 / rise
                level = -out * rise if -out < sand else 3.5 + (-out - sand) * 20.0
            else:
                level = -out * rise if out * rise < 5.0 else -5.0 - (out - 5.0 / rise) * 45.0
            h = mix(h, level, share)
    for ((cx, cy), (wide, long), depth) in HARBOR:
        share = smooth((wide - abs(x - cx)) / 0.05 + 1.0) * smooth((long - abs(y - cy)) / 0.05 + 1.0)
        if h > depth and share > 0.0:
            h = mix(h, depth, share)
    return h


def row(k):
    y = SIZE / 2 - (k + 0.5) * SIZE / PIXELS
    values = []
    for i in range(PIXELS):
        h = height((i + 0.5) * SIZE / PIXELS - SIZE / 2, y)
        values.append(round((min(max(h, LOWEST), HIGHEST) - LOWEST) / (HIGHEST - LOWEST) * 65535.0))
    return values


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def packed(values, above):
    """Row of a PNG in which every pixel stores the difference to what its neighbours let expect, which makes the file small."""
    raw = struct.pack(f">{len(values)}H", *values)
    out = bytearray([4])
    for i, value in enumerate(raw):
        a, b, c = (raw[i - 2] if i > 1 else 0), above[i], (above[i - 2] if i > 1 else 0)
        p = a + b - c
        best = min((abs(p - a), 0, a), (abs(p - b), 1, b), (abs(p - c), 2, c))[2]
        out.append((value - best) & 255)
    return bytes(out), raw


def main():
    global SHORE_GRID, PLANES
    with multiprocessing.Pool(8) as pool:
        SHORE_GRID = pool.map(shore_row, range(COUNT))
    PLANES = [plane(at, radius + 0.5 * blend) for at, radius, blend in SITES]
    # The workers of this pool know the grid and the planes.
    with multiprocessing.get_context("fork").Pool(8) as pool:
        rows = pool.map(row, range(PIXELS), chunksize=16)
    lines, above = [], bytes(2 * PIXELS)
    for values in rows:
        line, above = packed(values, above)
        lines.append(line)
    header = struct.pack(">IIBBBBB", PIXELS, PIXELS, 16, 0, 0, 0, 0)
    with open(sys.argv[1], "wb") as file:
        file.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(b"".join(lines), 9)) + chunk(b"IEND", b""))
    land = sum(1 for values in rows for v in values if v / 65535.0 * (HIGHEST - LOWEST) + LOWEST > 0.0)
    top = max(max(values) for values in rows) / 65535.0 * (HIGHEST - LOWEST) + LOWEST
    print(f"{land * (SIZE / PIXELS) ** 2:.0f} square kilometres of land, up to {top:.0f} m")


if __name__ == "__main__":
    main()
