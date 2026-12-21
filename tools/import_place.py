"""Makes a .terrain map of a real place, from open data. Only needs Python.

    python tools/import_place.py 46.5297 10.4645 --size 3200 2400 --name stelvio

Heights: laser survey of the Province of Bolzano (2.5 m, CC0) where it exists, else the
Terrain Tiles of AWS (whole world, 5 to 30 m). Roads, tracks and buildings: OpenStreetMap,
whose licence (ODbL) asks to write "(c) OpenStreetMap contributors" in the game.

Bridges and tunnels come from the tags of OpenStreetMap, avalanche galleries as tunnels.
Running it again on a map keeps the shafts of sunlight placed on it by hand.

Downloads are kept in a folder, to change the options without asking for them again.
"""
import argparse
import base64
import hashlib
import json
import math
import random
import struct
import sys
import tempfile
import time
import urllib.error
import urllib.request
import zlib
from collections import defaultdict, deque
from pathlib import Path

ASSETS = Path(__file__).resolve().parent.parent / "assets"
TILE = 32  # As in edits.rs.
REACH = 0.36  # `USUAL_REACH` in road_plan.rs.
BOLZANO = ("https://geoservices9.civis.bz.it/geoserver/p_bz-Elevation/wcs?service=WCS&version=2.0.1"
           "&request=GetCoverage&coverageId=p_bz-Elevation__DigitalTerrainModel-2.5m"
           "&subset=E({:.0f},{:.0f})&subset=N({:.0f},{:.0f})&format=image/tiff")
TILES = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{}/{}/{}.png"
OSM = "https://api.openstreetmap.org/api/0.6/map.json?bbox={:.5f},{:.5f},{:.5f},{:.5f}"

MAIN = {"motorway", "trunk", "primary", "secondary", "tertiary"}
MINOR = {"unclassified", "residential"}
TRACKS = {"track", "service"}
# Shorter ones, such as a culvert under the road, stay on the ground.
SHORTEST_STRUCTURE = 20.0


def structure_of(tags, length):
    """`Bridge`, `Tunnel` or None, for a way of OpenStreetMap."""
    if length < SHORTEST_STRUCTURE:
        return None
    if tags.get("bridge", "no") != "no":
        return "Bridge"
    if tags.get("tunnel") in ("yes", "avalanche_protector") or tags.get("covered") == "yes":
        return "Tunnel"
    return None


def kept_shafts(path):
    """The `light_shafts` of a map made before, as their text, or None."""
    if not path.exists():
        return None
    lines = path.read_text(encoding="utf8").split("\n")
    for i, line in enumerate(lines):
        if line.startswith("        light_shafts: ["):
            if line.rstrip().endswith("],"):
                return line.strip()
            end = next(j for j in range(i + 1, len(lines)) if lines[j] == "        ],")
            return "\n".join(lines[i:end + 1]).strip()
    return None


# See `TreeDesign`.
SPRUCE = ("Design((crown: Cone, height: 9.5, trunk: 0.9, trunk_radius: 0.18, lean: 0.1, width: 4.2, "
          "widest: 0.4, clumps: 8, clump_size: 0.5, roughness: 0.35, leaves: 0.7, seed: 1))")
LARCH = ("Design((crown: Round, height: 9.0, trunk: 1.3, trunk_radius: 0.17, lean: 0.35, width: 4.4, "
         "widest: 0.25, clumps: 17, clump_size: 0.5, roughness: 0.4, leaves: 0.7, seed: 5))")
DEAD = ("Design((crown: Bare, height: 7.0, trunk: 2.2, trunk_radius: 0.16, lean: 0.5, width: 2.6, "
        "widest: 0.4, clumps: 9, clump_size: 0.5, roughness: 0.5, leaves: 0.0, seed: 3))")


def fetch(url, cache):
    kept = cache / hashlib.sha1(url.encode()).hexdigest()
    if kept.exists():
        return kept.read_bytes()
    for wait in (3, 10, None):
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "terrain-import/1.0"})
            with urllib.request.urlopen(request, timeout=90) as answer:
                data = answer.read()
            kept.write_bytes(data)
            return data
        except (urllib.error.URLError, TimeoutError) as error:
            # A refusal would be the same a second time.
            refused = isinstance(error, urllib.error.HTTPError) and error.code < 500 and error.code != 429
            if wait is None or refused:
                raise
            time.sleep(wait)


# ---- Positions: UTM, in metres.

class Utm:
    def __init__(self, lon):
        self.zone = int((lon + 180) // 6) + 1
        self.middle = self.zone * 6 - 183

    def forward(self, lat, lon):
        f = 1 / 298.257222101
        n, e = f / (2 - f), math.sqrt(f * (2 - f))
        radius = 6378137.0 / (1 + n) * (1 + n * n / 4 + n ** 4 / 64) * 0.9996
        series = (n / 2 - 2 * n * n / 3 + 5 * n ** 3 / 16, 13 * n * n / 48 - 3 * n ** 3 / 5, 61 * n ** 3 / 240)
        sine, turn = math.sin(math.radians(lat)), math.radians(lon - self.middle)
        t = math.sinh(math.atanh(sine) - e * math.atanh(e * sine))
        x, y = math.atanh(math.sin(turn) / math.hypot(1, t)), math.atan2(t, math.cos(turn))
        east = x + sum(a * math.cos(2 * k * y) * math.sinh(2 * k * x) for k, a in enumerate(series, 1))
        north = y + sum(a * math.sin(2 * k * y) * math.cosh(2 * k * x) for k, a in enumerate(series, 1))
        return 500000 + radius * east, radius * north

    def back(self, east, north):
        lat, lon = north / 111000, self.middle
        for _ in range(12):
            e, n = self.forward(lat, lon)
            lat += (north - n) / 111200
            lon += (east - e) / (111320 * math.cos(math.radians(lat)))
        return lat, lon


# ---- Images.

def read_tiff(data):
    """First band of an uncompressed float image, its corner and its step."""
    end = "<" if data[:2] == b"II" else ">"
    kinds = {1: "B", 2: "s", 3: "H", 4: "I", 5: "Q", 11: "f", 12: "d"}
    at = struct.unpack(end + "I", data[4:8])[0]
    tags = {}
    for i in range(struct.unpack(end + "H", data[at:at + 2])[0]):
        entry = at + 2 + i * 12
        tag, kind, count = struct.unpack(end + "HHI", data[entry:entry + 8])
        if kind not in kinds:
            continue
        size = struct.calcsize("=" + kinds[kind]) * count
        start = entry + 8 if size <= 4 else struct.unpack(end + "I", data[entry + 8:entry + 12])[0]
        tags[tag] = struct.unpack(f"{end}{count}{kinds[kind]}", data[start:start + size])
    if tags[259][0] != 1 or tags[258][0] != 32 or 322 not in tags:
        raise ValueError("unexpected kind of TIFF")
    (width,), (height,), (tw,), (th,) = tags[256], tags[257], tags[322], tags[323]
    rows = [[0.0] * width for _ in range(height)]
    across = -(-width // tw)
    for i, start in enumerate(tags[324]):
        left, top = i % across * tw, i // across * th
        values = struct.unpack(f"{end}{tw * th}f", data[start:start + tw * th * 4])
        for y in range(min(th, height - top)):
            keep = min(tw, width - left)
            rows[top + y][left:left + keep] = values[y * tw:y * tw + keep]
    step, _, _, east, _, down, _, north = (tags[34264] + (0,) * 8)[:8]
    # Rows go south: `down` is negative in the file.
    return rows, east, north, step, abs(down)


def read_png(data):
    """Pixels of an 8-bit RGB image."""
    at, packed, header = 8, b"", None
    while at < len(data):
        size, kind = struct.unpack(">I4s", data[at:at + 8])
        body = data[at + 8:at + 8 + size]
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            packed += body
        at += size + 12
    width, height, depth, color, *_ = header
    if depth != 8 or color not in (2, 6):
        raise ValueError("unexpected kind of PNG")
    wide = 3 if color == 2 else 4
    raw, stride, rows = zlib.decompress(packed), width * wide, []
    before = bytearray(stride)
    for y in range(height):
        mode, *_ = raw[y * (stride + 1):y * (stride + 1) + 1]
        row = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = row[i - wide] if i >= wide else 0
            b, c = before[i], before[i - wide] if i >= wide else 0
            if mode == 1:
                row[i] = (row[i] + a) & 255
            elif mode == 2:
                row[i] = (row[i] + b) & 255
            elif mode == 3:
                row[i] = (row[i] + (a + b) // 2) & 255
            elif mode == 4:
                p = a + b - c
                near = min((abs(p - a), 0, a), (abs(p - b), 1, b), (abs(p - c), 2, c))[2]
                row[i] = (row[i] + near) & 255
        rows.append([tuple(row[i:i + 3]) for i in range(0, stride, wide)])
        before = row
    return rows


# ---- Heights: one for each cell of the sculpting, `columns` by `rows`, from the north-west.

class Ground:
    def __init__(self, utm, center, size, cell, cache):
        self.cell = cell
        # The grid goes a little beyond the map.
        self.half = [math.ceil(side / 2 / cell) + 3 for side in size]
        self.width, self.height = (2 * half + 1 for half in self.half)
        self.utm, self.center, self.cache = utm, center, cache
        survey = self.survey()
        missing = sum(value is None for row in survey for value in row) if survey else None
        if missing == 0:
            self.rows = survey
        else:
            world = self.world()
            self.rows = join(survey, world) if survey else world
        share = 0 if survey is None else 1 - missing / (self.width * self.height)
        print(f"heights: {share:.0%} from the laser survey, the rest from the world tiles")

    def place(self, x, y):
        """East and north of a cell."""
        return (self.center[0] + (x - self.half[0]) * self.cell,
                self.center[1] - (y - self.half[1]) * self.cell)

    def survey(self):
        (west, north), (east, south) = self.place(-2, -2), self.place(self.width + 1, self.height + 1)
        # Where the survey exists, and only in its own zone.
        if self.utm.zone != 32 or not (605000 < east and west < 768200 and 5120000 < north and south < 5220800):
            return None
        try:
            found, left, top, step, down = read_tiff(
                fetch(BOLZANO.format(west, east, south, north), self.cache))
        except (urllib.error.URLError, TimeoutError, ValueError, KeyError) as error:
            print(f"no laser survey: {error}", file=sys.stderr)
            return None

        def value(e, n):
            u, v = (e - left) / step - 0.5, (top - n) / down - 0.5
            i, j = math.floor(u), math.floor(v)
            if not (0 <= i < len(found[0]) - 1 and 0 <= j < len(found) - 1):
                return None
            around = found[j][i], found[j][i + 1], found[j + 1][i], found[j + 1][i + 1]
            # Outside of the province, the survey holds -9999.
            if min(around) < -100:
                return None
            u, v = u - i, v - j
            return ((around[0] * (1 - u) + around[1] * u) * (1 - v)
                    + (around[2] * (1 - u) + around[3] * u) * v)

        return [[value(*self.place(x, y)) for x in range(self.width)] for y in range(self.height)]

    def world(self, zoom=14):
        tiles = {}

        def pixel(x, y):
            key = x // 256, y // 256
            if key not in tiles:
                tiles[key] = read_png(fetch(TILES.format(zoom, *key), self.cache))
            r, g, b = tiles[key][y % 256][x % 256]
            return r * 256 + g + b / 256 - 32768

        def mercator(lat, lon):
            scale = 256 * 2 ** zoom
            return ((lon + 180) / 360 * scale - 0.5,
                    (1 - math.asinh(math.tan(math.radians(lat))) / math.pi) / 2 * scale - 0.5)

        # Straight between the corners: less than a metre away on a few kilometres.
        w, h = self.width - 1, self.height - 1
        nw, ne, sw, se = (mercator(*self.utm.back(*self.place(x, y))) for x, y in ((0, 0), (w, 0), (0, h), (w, h)))
        rows = []
        for y in range(self.height):
            t, row = y / h, []
            start = [a + (b - a) * t for a, b in zip(nw, sw)]
            stop = [a + (b - a) * t for a, b in zip(ne, se)]
            for x in range(self.width):
                u, v = (a + (b - a) * x / w for a, b in zip(start, stop))
                # Smooth: these pixels are wider than the cells.
                i, j = round(u), round(v)
                wx, wy = weights(u - i), weights(v - j)
                row.append(sum(pixel(i + dx - 1, j + dy - 1) * wx[dx] * wy[dy]
                               for dy in range(3) for dx in range(3)))
            rows.append(row)
        return rows

    def at(self, x, z):
        """Height at a place of the map, in metres from its centre."""
        u, v = x / self.cell + self.half[0], z / self.cell + self.half[1]
        i = min(max(int(u), 0), self.width - 2)
        j = min(max(int(v), 0), self.height - 2)
        u, v = u - i, v - j
        a, b = self.rows[j], self.rows[j + 1]
        return (a[i] * (1 - u) + a[i + 1] * u) * (1 - v) + (b[i] * (1 - u) + b[i + 1] * u) * v


def weights(x):
    return 0.5 * (0.5 - x) ** 2, 0.75 - x * x, 0.5 * (0.5 + x) ** 2


def join(survey, world):
    """Fills the holes of the survey with the other heights, without a step at the border."""
    height, width = len(world), len(world[0])
    gap = [[None if s is None else s - w for s, w in zip(*rows)] for rows in zip(survey, world)]
    # The difference at the border is carried into the hole, where it fades away.
    reach = [[0] * width for _ in range(height)]
    edge = deque((x, y) for y in range(height) for x in range(width) if gap[y][x] is not None)
    if not edge:
        return world
    while edge:
        x, y = edge.popleft()
        for i, j in ((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)):
            if 0 <= i < width and 0 <= j < height and gap[j][i] is None:
                gap[j][i], reach[j][i] = gap[y][x], reach[y][x] + 1
                edge.append((i, j))
    # Copied straight from the border, it would make lines: blurred further and further away
    # from the survey, which stays as it is.
    for radius in (24, 12, 6, 3, 1, 1):
        smooth = gap
        for _ in range(2):
            smooth = [list(column) for column in zip(*(blur(row, radius) for row in smooth))]
            smooth = [list(column) for column in zip(*(blur(row, radius) for row in smooth))]
        gap = [[g if d <= radius // 2 else s for g, s, d in zip(*rows)] for rows in zip(gap, smooth, reach)]
    return [[w + g * math.exp(-((d / 120) ** 2)) for w, g, d in zip(*rows)] for rows in zip(world, gap, reach)]


def blur(values, radius):
    total, sums = 0.0, [0.0]
    for value in values:
        total += value
        sums.append(total)
    count = len(values)
    return [(sums[min(i + radius + 1, count)] - sums[max(i - radius, 0)])
            / (min(i + radius + 1, count) - max(i - radius, 0)) for i in range(count)]


# ---- OpenStreetMap.

def roads_of(ways, where, inside):
    """Roads between their ends and junctions: kind of road, and points."""
    links = defaultdict(list)
    for kind, nodes in ways:
        for a, b in zip(nodes, nodes[1:]):
            if a != b and inside(where[a]) and inside(where[b]):
                links[a].append((b, kind))
                links[b].append((a, kind))
    stops = {n for n, ends in links.items() if len(ends) != 2 or ends[0][1] != ends[1][1]}
    done, roads = set(), []
    # What is left without any stop is a loop.
    for start in [*stops, *links]:
        for second, kind in links[start]:
            if (start, second) in done or (start not in stops and any((start, n) in done for n, _ in links[start])):
                continue
            path = [start, second]
            done |= {(start, second), (second, start)}
            while path[-1] not in stops and path[-1] != start:
                following = next((n for n, _ in links[path[-1]] if (path[-1], n) not in done), None)
                if following is None:
                    break
                done |= {(path[-1], following), (following, path[-1])}
                path.append(following)
            roads.append((kind, path))
    return roads


def simplify(points, tolerance):
    """Douglas-Peucker: only the points the curve needs."""
    keep, ranges = {0, len(points) - 1}, [(0, len(points) - 1)]
    while ranges:
        low, high = ranges.pop()
        far = max(((to_segment(points[i], points[low], points[high]), i) for i in range(low + 1, high)), default=(0, 0))
        if far[0] > tolerance:
            keep.add(far[1])
            ranges += [(low, far[1]), (far[1], high)]
    return [points[i] for i in sorted(keep)]


def to_segment(p, a, b):
    d = b[0] - a[0], b[1] - a[1]
    long = d[0] ** 2 + d[1] ** 2
    t = min(max(((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / long, 0), 1) if long else 0
    return math.dist(p, (a[0] + d[0] * t, a[1] + d[1] * t))


def road_curve(points):
    """The curve of the game through the points of a road, one list for each segment. As
    `through` in road_plan.rs."""
    def toward(i):
        sides = [(a, b) for a, b in ((i - 1, i), (i, i + 1)) if a >= 0 and b < len(points)]
        x = y = 0.0
        for a, b in sides:
            square = max(math.dist(points[a], points[b]), 1e-3) ** 2
            x += (points[b][0] - points[a][0]) / square
            y += (points[b][1] - points[a][1]) / square
        length = math.hypot(x, y) or 1.0
        return x / length, y / length

    ways, pieces = [toward(i) for i in range(len(points))], []
    for a, d, u, v in zip(points, points[1:], ways, ways[1:]):
        gap = math.dist(a, d)
        b = a[0] + u[0] * gap * REACH, a[1] + u[1] * gap * REACH
        c = d[0] - v[0] * gap * REACH, d[1] - v[1] * gap * REACH
        steps = max(math.ceil(gap), 2)
        piece = []
        for i in range(steps + 1):
            t = i / steps
            w = (1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3
            piece.append(tuple(w[0] * a[k] + w[1] * b[k] + w[2] * c[k] + w[3] * d[k] for k in (0, 1)))
        pieces.append(piece)
    return pieces


def fit_road(line, tolerance=0.6):
    """Few points, whose curve stays on the line. Also returns the curve."""
    far = [0.0]
    for a, b in zip(line, line[1:]):
        far.append(far[-1] + math.dist(a, b))

    def at(s):
        i = max(next((i for i, f in enumerate(far) if f >= s), len(far) - 1), 1)
        t = (s - far[i - 1]) / ((far[i] - far[i - 1]) or 1)
        a, b = line[i - 1], line[i]
        return a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t

    kept = set(simplify(line, 0.5))
    places = [0.0]
    for p, s in zip(line[1:-1], far[1:-1]):
        # Points too close to each other would make kinks.
        if p in kept and s - places[-1] > 4 and far[-1] - s > 4:
            places.append(s)
    places.append(far[-1])
    for _ in range(8):
        pieces, more = road_curve([at(s) for s in places]), []
        for low, high, piece in zip(places, places[1:], pieces):
            spots = [at(low + (high - low) * i / 12) for i in range(13)]
            off = max(min(to_segment(p, a, b) for a, b in zip(spots, spots[1:])) for p in piece)
            if off > tolerance and high - low > 10:
                more.append((low + high) / 2)
        if not more:
            break
        places = sorted([*places, *more])
    points = [at(s) for s in places]
    return points, [p for piece in road_curve(points) for p in piece]


def along(points, step):
    """Places every `step` metres, with the direction there."""
    left = step / 2
    for a, b in zip(points, points[1:]):
        length = math.dist(a, b)
        while left < length:
            t = left / length
            yield ((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t),
                   ((b[0] - a[0]) / length, (b[1] - a[1]) / length))
            left += step
        left -= length


def box_around(points):
    """Smallest rectangle around a footprint: centre, direction of the long side, sides."""
    best = None
    for a, b in zip(points, points[1:]):
        length = math.dist(a, b)
        if length < 0.5:
            continue
        u = (b[0] - a[0]) / length, (b[1] - a[1]) / length
        across = [p[0] * u[0] + p[1] * u[1] for p in points]
        up = [p[1] * u[0] - p[0] * u[1] for p in points]
        long, wide = max(across) - min(across), max(up) - min(up)
        if best is None or long * wide < best[0]:
            m, n = (max(across) + min(across)) / 2, (max(up) + min(up)) / 2
            middle = m * u[0] - n * u[1], m * u[1] + n * u[0]
            best = long * wide, middle, u if long >= wide else (-u[1], u[0]), max(long, wide), min(long, wide)
    return best and best[1:]


# ---- What covers the ground.

class Noise:
    def __init__(self, seed):
        self.seed, self.known = seed, {}

    def corner(self, x, y):
        if (x, y) not in self.known:
            self.known[x, y] = random.Random(f"{self.seed} {x} {y}").uniform(-1, 1)
        return self.known[x, y]

    def at(self, x, y):
        total = 0.0
        for octave in (1, 2, 4):
            u, v = x * octave, y * octave
            i, j = math.floor(u), math.floor(v)
            u, v = u - i, v - j
            u, v = u * u * (3 - 2 * u), v * v * (3 - 2 * v)
            i, j = i + octave * 977, j
            total += ((self.corner(i, j) * (1 - u) + self.corner(i + 1, j) * u) * (1 - v)
                      + (self.corner(i, j + 1) * (1 - u) + self.corner(i + 1, j + 1) * u) * v) / octave
        return total


def ramp(low, high, x):
    t = min(max((x - low) / (high - low), 0), 1)
    return t * t * (3 - 2 * t)


# ---- The file.

def pack(cell, values, form):
    """As `EditGrid::pack`. `values` maps a cell, counted from the centre, to its value."""
    tiles = defaultdict(dict)
    for (x, y), value in values.items():
        tiles[x // TILE, y // TILE][y % TILE * TILE + x % TILE] = value
    zero = b"\0" * struct.calcsize("<" + form)
    data = bytearray()
    for (x, y), tile in sorted(tiles.items()):
        cells = [zero] * (TILE * TILE)
        for i, value in tile.items():
            cells[i] = struct.pack("<" + form, *value) if isinstance(value, tuple) else struct.pack("<" + form, value)
        data += struct.pack("<ii", x, y) + b"".join(cells)
    squeeze = zlib.compressobj(9, zlib.DEFLATED, -15)
    text = base64.b64encode(squeeze.compress(bytes(data)) + squeeze.flush()).decode()
    return f'(cell: {float(cell)}, data: "{text}")'


def forest(woods):
    """Shares a forest, as cells of 5 m, between spruces, larches and dead trees: larches stand
    in groups, and where the trees get sparse."""
    broad, fine = Noise(3), Noise(4)
    spruces, larches, dead = {}, {}, {}
    for (x, y), value in woods.items():
        thick = max(value, 0) / 127
        group = broad.at(x / 19, y / 19) + fine.at(x / 5, y / 5) * 0.35
        share = max(ramp(0.05, 0.4, group), 0.75 * (1 - thick) * ramp(-0.45, 0.0, group))
        for cells, part in ((spruces, thick * (1 - share * 0.9)), (larches, min(thick * 1.3, 1) * share),
                            (dead, thick * ramp(0.1, 0.35, fine.at(x / 7 + 50, y / 7)))):
            if part > 0.02:
                cells[x, y] = int(part * 127)
    return spruces, larches, dead


def tree_layers(woods):
    spruces, larches, dead = forest(woods)
    rest = ("middle_from: Some({}), far_from: Some({}), size_variation: 0.4, coverage: 0.0, wind_response: {}, "
            "full_density_distance: 40.0, max_distance: 1500.0, painted: {}")
    return [
        solid(SPRUCE, "Some(Picture)", "Grass", 0.03, 0.9, "name: \"Sapin\", "
              + rest.format("40.0", "110.0", 0.06, pack(5.0, spruces, "b")), ("2E6B4A", "3A7C4E", "275C48")),
        solid(LARCH, "Some(Picture)", "Grass", 0.024, 0.9, "name: \"Mélèze\", "
              + rest.format("40.0", "110.0", 0.08, pack(5.0, larches, "b")), ("7FA33F", "93AE45", "6A963F")),
        solid(DEAD, "Some(Picture)", "Grass", 0.0025, 0.9, "name: \"Arbre mort\", "
              + rest.format("40.0", "90.0", 0.02, pack(5.0, dead, "b")), ("8C8378", "7A7268", "9A9184"), "8C8378"),
    ]


def color(text):
    r, g, b = (int(text[i:i + 2], 16) / 255 for i in (0, 2, 4))
    return f"Srgba((red: {r:.4f}, green: {g:.4f}, blue: {b:.4f}, alpha: 1.0))"


def colors(*texts):
    return "(" + ", ".join(color(text) for text in texts) + ")"


def solid(mesh, far, habitat, density, height, rest, tints, center="6A4C3A"):
    return (f"(mesh: {mesh}, far_mesh: {far}, habitat: {habitat}, shading: Faceted, density: {density}, "
            f"height: {height}, width: {height}, min_density: 1.0, tints: {colors(*tints)}, "
            f"center: {color(center)}, {rest})")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("lat", type=float, help="latitude of the centre")
    parser.add_argument("lon", type=float, help="longitude of the centre")
    parser.add_argument("--size", type=float, nargs=2, default=(2000, 2000), metavar=("WIDTH", "HEIGHT"),
                        help="in metres")
    parser.add_argument("--name", default="place", help="of the file, in assets/maps")
    parser.add_argument("--base", type=float, help="altitude of the height 0 (default: the lowest point)")
    parser.add_argument("--tree-line", type=float, default=2250, help="altitude of the last pines")
    parser.add_argument("--rock-line", type=float, default=2650, help="altitude where rock replaces grass")
    parser.add_argument("--snow-line", type=float, default=2750, help="altitude of the first patches of snow")
    parser.add_argument("--pass-sign", help="model to place at a mountain pass")
    parser.add_argument("--cache", type=Path, default=Path(tempfile.gettempdir()) / "terrain_import")
    args = parser.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)

    utm = Utm(args.lon)
    center = utm.forward(args.lat, args.lon)
    half = args.size[0] / 2, args.size[1] / 2
    ground = Ground(utm, center, args.size, 2.5, args.cache)
    base = args.base if args.base is not None else math.floor(min(map(min, ground.rows)))
    print(f"altitudes: {min(map(min, ground.rows)):.0f} to {max(map(max, ground.rows)):.0f} m, 0 is {base:.0f} m")

    corners = [utm.back(center[0] + x, center[1] + y) for x in (-half[0], half[0]) for y in (-half[1], half[1])]
    lats, lons = zip(*corners)
    elements = json.loads(fetch(OSM.format(min(lons), min(lats), max(lons), max(lats)), args.cache))["elements"]
    where, passes = {}, []
    for e in elements:
        if e["type"] == "node":
            east, north = utm.forward(e["lat"], e["lon"])
            where[e["id"]] = east - center[0], center[1] - north
            if e.get("tags", {}).get("mountain_pass") == "yes":
                passes.append(where[e["id"]])

    def inside(p, margin=3.0):
        return abs(p[0]) < half[0] - margin and abs(p[1]) < half[1] - margin

    ways = [(e.get("tags", {}), [n for n in e["nodes"] if n in where]) for e in elements if e["type"] == "way"]

    # Roads. A car park or an area is not one.
    def length_of(nodes):
        return sum(math.dist(where[a], where[b]) for a, b in zip(nodes, nodes[1:]))

    # A bridge or a tunnel is a road of its own, cut where it starts and ends.
    chosen = [(("main" if tags["highway"] in MAIN else "minor", structure_of(tags, length_of(nodes))), nodes)
              for tags, nodes in ways
              if tags.get("highway") in MAIN | MINOR and tags.get("area") != "yes"]
    profiles = {
        "main": "(lanes: 2, lane_width: 2.8, sidewalk: 0.0, center_line: Dashed, edge_lines: true, "
                "crosswalks: false, lamp_spacing: 0.0, guard_rails: Drops, corner_radius: 5.0, smoothing: 14.0)",
        "minor": "(lanes: 1, lane_width: 3.6, sidewalk: 0.0, center_line: None, edge_lines: false, "
                 "crosswalks: false, lamp_spacing: 0.0, guard_rails: Drops, corner_radius: 4.0, smoothing: 10.0)",
    }
    nodes, plan, lines = {}, [], []
    structures = defaultdict(int)
    for kind, path in roads_of(chosen, where, inside):
        points = [where[n] for n in path]
        length = sum(map(math.dist, points, points[1:]))
        if length < 15:
            continue
        points, curve = fit_road(points)
        ends = [nodes.setdefault(n, len(nodes)) for n in (path[0], path[-1])]
        text = ", ".join(f"({x:.2f}, {z:.2f})" for x, z in points[1:-1])
        road, structure = kind
        carried = f", structure: Some({structure})" if structure else ""
        plan.append(f"(from: {ends[0]}, to: {ends[1]}, via: [{text}], profile: {profiles[road]}{carried})")
        structures[structure] += structure is not None
        lines.append((road, curve, length))
    print(f"roads: {len(plan)}, {sum(line[2] for line in lines) / 1000:.1f} km, "
          f"{structures['Bridge']} bridges, {structures['Tunnel']} tunnels")

    # Buckets of road points, to find the closest one.
    near = defaultdict(list)
    for kind, points, _ in lines:
        for p, d in along(points, 2):
            near[int(p[0] // 20), int(p[1] // 20)].append((p, 3.2 if kind == "main" else 2.0))

    def close_to(p):
        x, y = int(p[0] // 20), int(p[1] // 20)
        return [found for i in range(-2, 3) for j in range(-2, 3) for found in near.get((x + i, y + j), ())]

    def from_road(p):
        """Distance to the border of the closest road, and its centre."""
        return min(((math.dist(p, q) - wide, q) for q, wide in close_to(p)), default=(99.0, None))

    props = []

    def prop(asset, p, yaw, scale=1.0, lift=0.0):
        props.append(f'(asset: "props/{asset}.glb", position: ({p[0]:.2f}, {p[1]:.2f}), lift: {lift:.2f}, '
                     f"yaw: {yaw % math.tau:.4f}, scale: {scale:.3f}, align: false)")

    # Buildings: the model closest to the footprint, its door towards the road.
    for tags, path in ways:
        if tags.get("building", "no") in ("no", "ruins") or len(path) < 4:
            continue
        box = box_around([where[n] for n in path])
        if not box or not inside(box[0], 20):
            continue
        middle, u, long, wide = box
        distance, road = from_road(middle)
        if long < 5 or distance < wide * 0.3:
            continue
        church = "church" in tags.get("building", "") or tags.get("amenity") == "place_of_worship"
        model, sides = (("chapel", (12, 7)) if church else ("hotel", (30, 13)) if long > 26
                        else ("lodge", (16, 10)) if long > 12 else ("cabin", (6, 5)))
        scale = min(max(math.sqrt(long * wide / (sides[0] * sides[1])), 0.6), 1.5)
        yaw = math.atan2(-u[1], u[0])
        if road and math.sin(yaw) * (road[0] - middle[0]) + math.cos(yaw) * (road[1] - middle[1]) < 0:
            yaw += math.pi
        # These models are not exactly the footprint: none may stand on a road.
        across = [(side * scale / 2 + extra) for side, extra in zip(sides, (1.2, 1.2))]
        for _ in range(60):
            hits = []
            for q, half_road in close_to(middle):
                dx, dy = q[0] - middle[0], q[1] - middle[1]
                a, b = dx * math.cos(yaw) - dy * math.sin(yaw), dx * math.sin(yaw) + dy * math.cos(yaw)
                deep = min(across[0] + half_road - abs(a), across[1] + half_road - abs(b))
                if deep > 0:
                    hits.append((deep, dx, dy))
            if not hits:
                break
            _, dx, dy = max(hits)
            length = math.hypot(dx, dy) or 1
            middle = middle[0] - dx / length * 0.5, middle[1] - dy / length * 0.5
        else:
            continue
        prop(model, middle, yaw, scale)

    print(f"buildings: {len(props)}")

    if args.pass_sign:
        for p in passes:
            # Beside the road, facing those who come.
            _, road = from_road(p)
            if road:
                d = min((math.dist(q, road), d) for _, points, _ in lines for q, d in along(points, 2))[1]
                prop(args.pass_sign, (road[0] - d[1] * 6, road[1] + d[0] * 6), math.atan2(-d[1], d[0]) + math.pi / 2)

    # Rock, scree and snow with the altitude, pines below.
    broad, fine = Noise(1), Noise(2)
    sculpt, paint, pines = {}, {}, {}
    for y in range(ground.height):
        for x in range(ground.width):
            at = x - ground.half[0], y - ground.half[1]
            height = ground.rows[y][x]
            sculpt[at] = round((height - base) * 32) / 32
            px, pz = at[0] * ground.cell, at[1] * ground.cell
            rough = broad.at(px / 90, pz / 90)
            detail = fine.at(px / 14, pz / 14)
            bare = ramp(args.rock_line - 150, args.rock_line + 150, height + rough * 130 + detail * 50)
            # Snow stays on the sides that look north, in the hollows.
            north = ground.rows[max(y - 2, 0)][x] - ground.rows[min(y + 2, ground.height - 1)][x]
            shade = min(max(-north / 8, -1), 1)
            snow = ramp(0.1, 0.35, (height - args.snow_line) / 200 + shade * 0.45 + rough * 0.6 + detail * 0.15 - 0.15)
            if height < args.snow_line - 60:
                snow = 0
            if bare + snow > 0.02:
                rock = ramp(-0.3, 0.3, detail + rough * 0.4)
                left = bare * (1 - snow) * 0.92
                paint[at] = (0, int(left * (1 - rock) * 255), int(left * rock * 255), int(snow * 255), 0)
            if x % 2 == 0 and y % 2 == 0 and height < args.tree_line + 60:
                wood = ramp(-0.1, 0.5, rough + detail * 0.3) * (1 - ramp(args.tree_line - 60, args.tree_line + 60, height))
                if wood > 0.02:
                    pines[at[0] // 2, at[1] // 2] = int(wood * 127)

    # Tracks are only dirt.
    for tags, path in ways:
        if tags.get("highway") in TRACKS and tags.get("area") != "yes":
            for p, _ in along([where[n] for n in path], 1):
                if inside(p):
                    at = round(p[0] / ground.cell), round(p[1] / ground.cell)
                    paint[at] = (0, 255, 0, 0, 0)

    positions = [f"(position: ({where[n][0]:.2f}, {where[n][1]:.2f}))" for n in nodes]
    layers = [
        "(density: 16.0, height: 0.36)",
        f"(mesh: Flower, far_mesh: None, density: 1.8, height: 0.45, width: 0.45, coverage: 0.14, patch_size: 9.0, "
        f"tints: {colors('F4F4F0', 'FACB62', 'B58CE0')}, center: {color('F2B22E')}, wind_response: 0.5, "
        "max_distance: 120.0)",
        *tree_layers(pines),
        solid("Rock", "None", "Anywhere", 0.02, 1.1, "size_variation: 0.8, coverage: 0.4, patch_size: 30.0, "
              "wind_response: 0.0, max_distance: 350.0", ("A8A096", "989490", "B8AEA0")),
    ]
    path = ASSETS / "maps" / f"{args.name}.terrain"
    shafts = kept_shafts(path)
    if shafts:
        print("kept the shafts of sunlight of the map")
    text = f"""// Heights: Autonomous Province of Bolzano (CC0) and Terrain Tiles (AWS open data).
// Roads and buildings: (c) OpenStreetMap contributors, ODbL.
// Altitude of the height 0: {base:.0f} m. Made by tools/import_place.py.
(
    version: 1,
    terrain: (
        size: ({args.size[0]:.1f}, {args.size[1]:.1f}),
        height: Flat,
        sculpt: {pack(ground.cell, sculpt, 'f')},
        grass: Everywhere,
        max_grass_slope: 0.82,
        surfaces: (rock_slope: Some(0.74), snow_line: None, beach: 0.0),
        paint: {pack(ground.cell, paint, '5B')},
        layers: [
            {(","+chr(10)+"            ").join(layers)},
        ],
        road_plan: (
            nodes: [{", ".join(positions)}],
            roads: [
                {(","+chr(10)+"                ").join(plan)},
            ],
        ),
        props: [
            {(","+chr(10)+"            ").join(props)}
        ],{(chr(10) + "        " + shafts) if shafts else ""}
        cell_size: 1.25,
        map_texel: 0.5,
        chunk_size: 16.0,
    ),
    style: (
        grass: {colors('4F9A4A', '8CBE4A')},
        grass_shadow: {color('235E4C')},
        grass_highlight: {color('B4DC62')},
        dirt: {colors('B4A586', 'A09072')},
        dirt_shadow: {color('6C6866')},
        haze: {color('B9DAF2')},
        haze_range: (700.0, 5000.0),
        horizon: Mountains,
    ),
)
"""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf8")
    print(f"{path}: {path.stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
