"""Makes `assets/maps/falaises.terrain`: white chalk cliffs over a beach, green downs and
sheep, and the little sheep model `assets/props/sheep.glb`, with what the sea leaves on
the beach: shells, starfish, seaweed and driftwood, in `assets/plants`. Only needs Python.

    python tools/make_cliffs.py

The sea is to the west, the cliffs to the north; the downs come down to the beach in the
south, where one looks along the coast.
"""
import json
import math
import random
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_place import ASSETS, Noise, color, colors, pack, ramp, solid  # noqa: E402

SIZE = 640.0
CELL = 1.0


# ---- The sheep: boxes of wool on four legs, in a glTF file.

def box(center, size):
    """Positions, normals and indices of a box, with sharp edges."""
    (cx, cy, cz), (sx, sy, sz) = center, (s / 2 for s in size)
    positions, normals, indices = [], [], []
    for axis in range(3):
        for sign in (-1, 1):
            normal = [0.0, 0.0, 0.0]
            normal[axis] = float(sign)
            u, v = [(1, 2), (2, 0), (0, 1)][axis]
            corners = []
            for a, b in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                p = [0.0, 0.0, 0.0]
                p[axis], p[u], p[v] = sign, a, b
                corners.append(p)
            if sign < 0:
                corners.reverse()
            start = len(positions)
            for p in corners:
                positions.append((cx + p[0] * sx, cy + p[1] * sy, cz + p[2] * sz))
                normals.append(tuple(normal))
            indices += [start, start + 1, start + 2, start, start + 2, start + 3]
    return positions, normals, indices


def write_glb(path, parts):
    """`parts`: (colour as "RRGGBB", boxes as (center, size)). One primitive per colour."""
    shapes = []
    for hex_color, boxes in parts:
        positions, normals, indices = [], [], []
        for center, size in boxes:
            p, n, i = box(center, size)
            indices += [len(positions) + k for k in i]
            positions += p
            normals += n
        shapes.append((None, hex_color, positions, normals, indices))
    write_shapes(path, "sheep", shapes)


def write_shapes(path, name, parts):
    """`parts`: (material name or None, colour as "RRGGBB", positions, normals, indices).
    A material called `tint` or `center` takes the colours of the layer instead."""
    blob, views, accessors, primitives, materials = bytearray(), [], [], [], []

    def add(data, target, kind, form, count, extra):
        while len(blob) % 4:
            blob.append(0)
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(data), "target": target})
        blob.extend(data)
        accessors.append({"bufferView": len(views) - 1, "componentType": form, "count": count,
                          "type": kind, **extra})
        return len(accessors) - 1

    for material_name, hex_color, positions, normals, indices in parts:
        low = [min(p[k] for p in positions) for k in range(3)]
        high = [max(p[k] for p in positions) for k in range(3)]
        flat = lambda values: b"".join(struct.pack("<3f", *v) for v in values)  # noqa: E731
        attributes = {
            "POSITION": add(flat(positions), 34962, "VEC3", 5126, len(positions), {"min": low, "max": high}),
            "NORMAL": add(flat(normals), 34962, "VEC3", 5126, len(normals), {}),
        }
        index = add(struct.pack(f"<{len(indices)}H", *indices), 34963, "SCALAR", 5123, len(indices), {})
        r, g, b = (int(hex_color[k:k + 2], 16) / 255 for k in (0, 2, 4))
        # glTF colours are linear.
        linear = [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in (r, g, b)]
        material = {"pbrMetallicRoughness": {"baseColorFactor": linear + [1.0], "metallicFactor": 0.0,
                                             "roughnessFactor": 1.0}}
        if material_name:
            material = {"name": material_name, **material}
        materials.append(material)
        primitives.append({"attributes": attributes, "indices": index, "material": len(materials) - 1})
    while len(blob) % 4:
        blob.append(0)
    document = {
        "asset": {"version": "2.0", "generator": "tools/make_cliffs.py"},
        "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0, "name": name}],
        "meshes": [{"primitives": primitives}], "materials": materials,
        "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": len(blob)}],
    }
    text = json.dumps(document, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    body = struct.pack("<II", len(text), 0x4E4F534A) + text + struct.pack("<II", len(blob), 0x004E4942) + blob
    path.write_bytes(struct.pack("<III", 0x46546C67, 2, 12 + len(body)) + body)


def sheep():
    wool = [((0.0, 0.78, 0.0), (1.15, 0.62, 0.72)),
            ((0.05, 0.98, 0.0), (0.85, 0.3, 0.6)),
            ((-0.45, 0.8, 0.0), (0.4, 0.5, 0.62)),
            ((0.38, 0.84, 0.0), (0.42, 0.56, 0.66))]
    face = [((0.72, 1.0, 0.0), (0.34, 0.32, 0.28)),
            ((0.86, 0.94, 0.0), (0.14, 0.18, 0.2)),
            ((0.62, 1.12, 0.17), (0.1, 0.07, 0.16)),
            ((0.62, 1.12, -0.17), (0.1, 0.07, 0.16))]
    legs = [((x, 0.26, z), (0.13, 0.52, 0.13)) for x in (-0.38, 0.38) for z in (-0.2, 0.2)]
    write_glb(ASSETS / "props" / "sheep.glb", [("F4F1EA", wool), ("D9CFC6", face), ("8A8079", legs)])


# ---- What the sea leaves on the beach: in metres, lying on the ground at the origin.

class Facets:
    """Triangles with one normal each, for one material."""

    def __init__(self):
        self.positions, self.normals, self.indices = [], [], []

    def add(self, a, b, c, out=(0.0, 1.0, 0.0)):
        """Turned to face the direction `out`."""
        u = [b[k] - a[k] for k in range(3)]
        v = [c[k] - a[k] for k in range(3)]
        n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
        length = math.sqrt(sum(x * x for x in n))
        if length < 1e-12:
            return
        n = [x / length for x in n]
        if sum(n[k] * out[k] for k in range(3)) < 0:
            b, c, n = c, b, [-x for x in n]
        start = len(self.positions)
        self.positions += [tuple(a), tuple(b), tuple(c)]
        self.normals += [tuple(n)] * 3
        self.indices += [start, start + 1, start + 2]

    def quad(self, a, b, c, d, out=(0.0, 1.0, 0.0)):
        self.add(a, b, c, out)
        self.add(a, c, d, out)

    def part(self, name, hex_color):
        return (name, hex_color, self.positions, self.normals, self.indices)


def tube(facets, caps, path, radii, sides=6):
    """A bent stick along `path`, `radii` thick at each point, its ends closed."""
    rings = []
    for i, (p, r) in enumerate(zip(path, radii)):
        a, b = path[max(i - 1, 0)], path[min(i + 1, len(path) - 1)]
        t = [b[k] - a[k] for k in range(3)]
        length = math.sqrt(sum(x * x for x in t))
        t = [x / length for x in t]
        # Any direction across the stick, then the third one.
        side = [-t[2], 0.0, t[0]]
        s = math.sqrt(sum(x * x for x in side)) or 1.0
        side = [x / s for x in side]
        up = [t[1] * side[2] - t[2] * side[1], t[2] * side[0] - t[0] * side[2], t[0] * side[1] - t[1] * side[0]]
        rings.append([tuple(p[k] + r * (math.cos(a) * side[k] + math.sin(a) * up[k]) for k in range(3))
                      for a in (j / sides * math.tau for j in range(sides))])
    for i in range(len(rings) - 1):
        for j in range(sides):
            a, b = rings[i][j], rings[i][(j + 1) % sides]
            c, d = rings[i + 1][(j + 1) % sides], rings[i + 1][j]
            middle = [(path[i][k] + path[i + 1][k]) / 2 for k in range(3)]
            out = [sum(q[k] for q in (a, b, c, d)) / 4 - middle[k] for k in range(3)]
            facets.quad(a, b, c, d, out)
    for ring, end, toward in ((rings[0], path[0], path[1]), (rings[-1], path[-1], path[-2])):
        out = [end[k] - toward[k] for k in range(3)]
        for j in range(sides):
            caps.add(end, ring[j], ring[(j + 1) % sides], out)


def shell():
    """A scallop: a ribbed fan, domed, with its two ears at the hinge."""
    f = Facets()
    radius, ribs, rings, steps = 0.065, 9, 4, 18
    hinge = (0.0, 0.004, -0.03)

    def at(i, j):
        r = radius * i / rings
        a = math.radians(-72 + 144 * j / steps)
        rib = 0.0035 * (1 - math.cos(a * ribs * 2)) * (i / rings)
        y = 0.003 + 0.013 * math.sin(math.pi * min(i / rings * 0.9 + 0.1, 1.0)) ** 0.7 + rib
        return (r * math.sin(a), y, hinge[2] + r * math.cos(a))

    for i in range(rings):
        for j in range(steps):
            if i == 0:
                f.add(hinge, at(1, j), at(1, j + 1))
            else:
                f.quad(at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1))
    # The ears, flat on either side of the hinge.
    for side in (-1, 1):
        f.add(hinge, (side * 0.02, 0.003, hinge[2] - 0.004), (side * 0.016, 0.004, hinge[2] + 0.012))
    write_shapes(ASSETS / "plants" / "shell.glb", "shell", [f.part("tint", "F2D8C4")])


def starfish():
    """Five arms, raised along their middle."""
    f = Facets()
    center = (0.0, 0.012, 0.0)
    for k in range(5):
        a = k / 5 * math.tau + 0.3
        bend = 0.25 * math.sin(k * 2.1)

        def p(r, angle, y):
            return (r * math.cos(angle), y, r * math.sin(angle))

        left, right = p(0.02, a - 0.63, 0.004), p(0.02, a + 0.63, 0.004)
        ridge, tip = p(0.036, a + bend * 0.3, 0.01), p(0.075, a + bend, 0.002)
        f.add(center, left, ridge)
        f.add(center, ridge, right)
        f.add(left, tip, ridge)
        f.add(ridge, tip, right)
    write_shapes(ASSETS / "plants" / "starfish.glb", "starfish", [f.part("tint", "E8823C")])


def seaweed():
    """A tangle of wrack: wavy ribbons lying from a common knot, some darker underneath."""
    rng = random.Random(5)
    top, under = Facets(), Facets()
    for strand in range(9):
        a = strand / 9 * math.tau + rng.uniform(-0.3, 0.3)
        length = rng.uniform(0.22, 0.42)
        lift = 0.004 + 0.002 * strand
        wave, phase = rng.uniform(7, 12), rng.uniform(0, math.tau)
        target = top if strand % 3 else under
        steps = 9
        edges = []
        for i in range(steps + 1):
            t = i / steps
            sway = 0.05 * math.sin(t * wave + phase) * t
            along = (math.cos(a), math.sin(a))
            across = (-along[1], along[0])
            cx, cz = along[0] * t * length + across[0] * sway, along[1] * t * length + across[1] * sway
            width = 0.07 * (1 - 0.55 * t) * (0.8 + 0.4 * math.sin(t * 17 + phase) ** 2)
            y = lift + 0.012 * math.sin(t * math.pi) * (strand % 2)
            edges.append(((cx - across[0] * width, y, cz - across[1] * width),
                          (cx + across[0] * width, y + 0.002, cz + across[1] * width)))
        for (a0, b0), (a1, b1) in zip(edges, edges[1:]):
            target.quad(a0, b0, b1, a1)
    write_shapes(ASSETS / "plants" / "seaweed.glb", "seaweed",
                 [top.part("tint", "6B6A2A"), under.part("center", "3E4A22")])


def driftwood():
    """A bent branch, bleached by the sea, with a broken stub; its cut ends lighter."""
    bark, ends = Facets(), Facets()
    path = [(x, 0.055 + 0.02 * math.sin(x * 2.0), 0.09 * math.sin(x * 2.6 + 0.4)) for x in
            (-0.7 + 1.4 * i / 8 for i in range(9))]
    radii = [0.05 + 0.025 * math.sin(math.pi * i / 8) for i in range(9)]
    tube(bark, ends, path, radii)
    stub = [path[5], (path[5][0] + 0.12, path[5][1] + 0.03, path[5][2] + 0.18),
            (path[5][0] + 0.2, path[5][1] + 0.035, path[5][2] + 0.3)]
    tube(bark, ends, stub, [0.035, 0.03, 0.022], sides=5)
    write_shapes(ASSETS / "plants" / "driftwood.glb", "driftwood",
                 [bark.part("tint", "B8AA98"), ends.part("center", "E2D6C2")])


# ---- The land.

def main():
    sheep()
    shell()
    starfish()
    seaweed()
    driftwood()
    wiggle, rolls, top, sand = Noise(11), Noise(13), Noise(14), Noise(15)

    def coast(z):
        return -150 + 32 * math.sin(z / 110 + 0.6) + 9 * wiggle.at(z / 50, 0.5)

    def height(x, z):
        d = x - coast(z)
        if d < 0:
            return max(-0.5 + d * 0.35, -16.0)
        # From the cliffs in the north to the soft downs in the south.
        cliffs = 1 - ramp(20, 190, z)
        beach = 22 + 10 * sand.at(z / 60, 3.1)
        # The face steps back here and there, as chalk falls.
        wall = beach + 1 + 11 * ramp(-0.25, 0.25, math.sin(z / 38) + 0.6 * math.sin(z / 17 + 1))
        summit = 34 + 7 * top.at(z / 150, 1.3)
        downs = summit + 16 * ramp(wall, wall + 280, d) + 5 * rolls.at(x / 110, z / 110) * ramp(wall, wall + 50, d)
        shore = -0.5 + 1.7 * ramp(0, beach, d)
        if d < beach:
            return shore
        scree = 1.2 + (d - beach) * 1.6
        cliff = scree + (downs - scree) * ramp(wall, wall + 3.5, d)
        gentle = 1.2 + (downs - 1.2) * ramp(beach, beach + 240, d)
        return gentle + (cliff - gentle) * cliffs

    stacks = [(-205, -250, 6, 15), (-196, -205, 4, 9), (-178, -140, 5, 12), (-160, -70, 3, 6)]
    half = int(SIZE / CELL / 2)
    sculpt = {}
    for j in range(-half, half + 1):
        for i in range(-half, half + 1):
            x, z = i * CELL, j * CELL
            h = height(x, z)
            for sx, sz, radius, tall in stacks:
                rise = 1 - ramp(radius * 0.75, radius, math.dist((x, z), (sx, sz)))
                if rise > 0:
                    h = max(h, -4 + (tall + 4) * rise)
            sculpt[i, j] = round(h * 32) / 32
    print("heights done")

    # Flocks on the downs, away from the edge.
    rng = random.Random(3)
    props = []
    for fx, fz, count in [(-40, 230, 14), (30, 150, 10), (-75, 120, 8), (60, 40, 9), (10, -60, 7), (90, 250, 8),
                          (-20, -170, 6)]:
        for _ in range(count):
            px, pz = fx + rng.gauss(0, 14), fz + rng.gauss(0, 10)
            if px - coast(pz) < 45:
                continue
            props.append(f'(asset: "props/sheep.glb", position: ({px:.2f}, {pz:.2f}), lift: 0.00, '
                         f"yaw: {rng.uniform(0, math.tau):.4f}, scale: {rng.uniform(1.1, 1.4):.3f}, align: true)")

    bush = ("Design((crown: Round, height: 1.8, trunk: 0.1, trunk_radius: 0.08, lean: 0.2, width: 2.6, "
            "widest: 0.3, clumps: 7, clump_size: 0.6, roughness: 0.4, leaves: 0.8, seed: 2))")
    layers = [
        "(density: 18.0, height: 0.4)",
        f"(mesh: Flower, far_mesh: None, density: 1.6, height: 0.4, width: 0.4, coverage: 0.12, patch_size: 10.0, "
        f"tints: {colors('F6F6F0', 'F4D25A', 'F6F6F0')}, center: {color('F2B22E')}, wind_response: 0.5, "
        "max_distance: 120.0)",
        solid(bush, "Some(Picture)", "Grass", 0.012, 1.0, "name: \"Buisson\", middle_from: Some(40.0), "
              "far_from: Some(120.0), size_variation: 0.5, coverage: 0.18, patch_size: 30.0, wind_response: 0.1, "
              "max_distance: 900.0", ("2F6E3C", "3B7D40", "2A6438")),
        solid("Rock", "None", "Sand", 0.02, 0.9, "name: \"Craie\", size_variation: 0.9, coverage: 0.35, "
              "patch_size: 20.0, wind_response: 0.0, max_distance: 400.0", ("EEF0EE", "DADFE0", "F6F4EE")),
        # What the sea leaves on the sand.
        solid('File("plants/shell.glb")', "None", "Sand", 0.35, 1.6, "name: \"Coquillages\", size_variation: 0.4, "
              "coverage: 0.55, patch_size: 8.0, wind_response: 0.0, max_distance: 60.0",
              ("FFF4EA", "F49A90", "E8B070")),
        solid('File("plants/starfish.glb")', "None", "Sand", 0.02, 1.4, "name: \"Étoiles de mer\", "
              "size_variation: 0.35, coverage: 0.3, patch_size: 12.0, wind_response: 0.0, max_distance: 60.0",
              ("E8823C", "D9583E", "F0A848")),
        solid('File("plants/seaweed.glb")', "None", "Sand", 0.06, 1.2, "name: \"Algues\", size_variation: 0.5, "
              "coverage: 0.35, patch_size: 14.0, wind_response: 0.0, max_distance: 120.0",
              ("5E6B26", "7C7A2C", "6E4E28"), center="3B4620"),
        solid('File("plants/driftwood.glb")', "None", "Sand", 0.012, 1.0, "name: \"Bois flotté\", "
              "size_variation: 0.5, coverage: 0.5, patch_size: 30.0, wind_response: 0.0, max_distance: 250.0",
              ("B8AA98", "A89C8C", "C6BAA6"), center="E2D6C2"),
    ]
    text = f"""// White cliffs over the sea. Made by tools/make_cliffs.py.
(
    version: 1,
    terrain: (
        size: ({SIZE:.1f}, {SIZE:.1f}),
        height: Flat,
        sculpt: {pack(CELL, sculpt, 'f')},
        grass: Everywhere,
        max_grass_slope: 0.8,
        surfaces: (rock_slope: Some(0.8), snow_line: None, beach: 1.4),
        water_level: Some(0.0),
        sea: true,
        layers: [
            {(","+chr(10)+"            ").join(layers)},
        ],
        props: [
            {(","+chr(10)+"            ").join(props)}
        ],
        cell_size: 1.0,
        map_texel: 0.5,
        chunk_size: 16.0,
    ),
    style: (
        grass: {colors('5DAE3C', '9ED043')},
        grass_shadow: {color('2A7A4C')},
        grass_highlight: {color('C8E85A')},
        dirt: {colors('E6D6AE', 'D6C298')},
        rock: {colors('E4E8E8', 'F8F8F4')},
        rock_shadow: {color('9FB4C8')},
        sand: {color('F0E4C2')},
        sand_shadow: {color('C9BFA6')},
        water: {color('1C8CC8')},
        shallow_water: {color('5CD6D8')},
        haze: {color('BFE4F4')},
        haze_range: (250.0, 1400.0),
        sky: {color('1E7FD6')},
        clouds: 0.7,
        sun: (-35.0, 48.0),
        horizon: Islands,
        horizon_height: 0.5,
    ),
)
"""
    path = ASSETS / "maps" / "falaises.terrain"
    path.write_text(text, encoding="utf8")
    print(f"{path}: {path.stat().st_size / 1e6:.1f} MB, {len(props)} sheep")


if __name__ == "__main__":
    main()
