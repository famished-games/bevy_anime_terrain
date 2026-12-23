"""Builds the meshes scattered by bevy_anime_terrain.

    blender --background --factory-startup --python blender/generate_assets.py
    blender --background --factory-startup --python blender/generate_assets.py -- rock

Writes src/meshes/*.glb (embedded in the crate) and
blender/assets.blend, which you can open to tweak the shapes by hand.
With names, only makes these, and leaves the others as they are.

Conventions expected by the shader:
  * the pivot is at the root of the plant, +Z up in Blender (+Y in Bevy);
  * UV.x says how a face is coloured: 0 = grass, 0.5 = `center` (flower heart,
    wire), 1 = `tints` (petal, wood).
"""
import math
import random
import sys
from pathlib import Path

import bmesh
import bpy
from mathutils import Matrix, Vector

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src" / "meshes"


def make_object(name, verts, faces, tints):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    uv = mesh.uv_layers.new(name="UVMap")
    for poly, tint in zip(mesh.polygons, tints):
        for loop in poly.loop_indices:
            uv.data[loop].uv = (tint, 0.0)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def blade(verts, faces, base, yaw, height, width, lean, quads):
    """A tapered, forward-leaning blade: `quads` quads and a tip triangle."""
    side = (math.cos(yaw), math.sin(yaw))
    front = (-side[1], side[0])
    start = len(verts)
    for i in range(quads + 1):
        t = i / (quads + 0.9)
        half = width * 0.5 * (1.0 - t ** 1.6)
        push = lean * t * t
        for s in (-half, half):
            verts.append((base[0] + side[0] * s + front[0] * push,
                          base[1] + side[1] * s + front[1] * push,
                          height * t))
    verts.append((base[0] + front[0] * lean, base[1] + front[1] * lean, height))
    for i in range(quads):
        a = start + i * 2
        faces.append((a, a + 1, a + 3, a + 2))
    a = start + quads * 2
    faces.append((a, a + 1, a + 2))


def grass():
    """Four blades, 16 triangles: 2 x 5 (two quads + tip) and 2 x 3 (one quad + tip)."""
    rng = random.Random(4)
    verts, faces = [], []
    for i, (height, quads) in enumerate([(1.0, 2), (0.82, 2), (0.66, 1), (0.56, 1)]):
        yaw = i * math.tau / 4 + rng.uniform(-0.35, 0.35)
        r = 0.10
        base = (-math.sin(yaw) * r, math.cos(yaw) * r)
        blade(verts, faces, base, yaw, height, 0.20, 0.30 + 0.12 * i, quads)
    return make_object("grass", verts, faces, [0.0] * len(faces))


def flower():
    """One stem and five petals around a centre."""
    verts, faces, tints = [], [], []
    blade(verts, faces, (0, 0), 0.4, 0.95, 0.06, 0.05, 1)
    tints += [0.0] * len(faces)
    top, r = 0.95, 0.24
    for i in range(5):
        a = i * math.tau / 5
        start = len(verts)
        for da, dist, dz in ((-0.5, 0.6, 0.05), (0.0, 1.0, 0.09), (0.5, 0.6, 0.05)):
            verts.append((math.cos(a + da) * r * dist, math.sin(a + da) * r * dist, top + dz))
        verts.append((0.0, 0.0, top))
        faces.append((start + 3, start, start + 1, start + 2))
        tints.append(1.0)
    start = len(verts)
    for i in range(5):
        a = i * math.tau / 5
        verts.append((math.cos(a) * 0.07, math.sin(a) * 0.07, top + 0.06))
    faces.append(tuple(range(start, start + 5)))
    tints.append(0.5)
    return make_object("flower", verts, faces, tints)


def poppy():
    """Three blooms per plant, at different heights and tilts, and a leaf."""
    verts, faces, tints = [], [], []

    def bloom(foot, head, radius, tilt, yaw, petals):
        """A stem, then broad cupped petals around a black heart."""
        head = Vector(head)
        lean = Matrix.Rotation(tilt, 3, Vector((math.cos(yaw), math.sin(yaw), 0)))
        start = len(verts)
        verts.extend([(foot[0] - 0.02, foot[1], 0.0), (foot[0] + 0.02, foot[1], 0.0), tuple(head)])
        faces.append((start, start + 1, start + 2))
        tints.append(0.0)

        def put(a, dist, z):
            verts.append(tuple(head + lean @ Vector((math.cos(a) * dist, math.sin(a) * dist, z)) * radius))

        for i in range(petals):
            a = yaw + i * math.tau / petals
            # Alternate petals are wider and more open, as on the real flower.
            reach, lift = (1.0, 0.42) if i % 2 else (0.84, 0.72)
            start = len(verts)
            put(a, 0.0, 0.0)
            for da, dist, z in ((-0.92, 0.72, 0.8), (-0.4, 1.0, 1.0), (0.4, 1.0, 1.0), (0.92, 0.72, 0.8)):
                put(a + da, reach * dist, lift * z)
            for k in range(1, 4):
                faces.append((start, start + k, start + k + 1))
                tints.append(1.0)
        start = len(verts)
        for i in range(4):
            put(yaw + i * math.tau / 4, 0.24, 0.24)
        faces.append((start, start + 1, start + 2, start + 3))
        tints.append(0.5)

    bloom((0.0, 0.0), (0.04, 0.06, 0.96), 0.22, 0.30, 0.4, 4)
    bloom((0.02, 0.0), (0.34, -0.12, 0.78), 0.19, 0.55, 2.3, 4)
    bloom((-0.02, 0.0), (-0.24, -0.26, 0.64), 0.17, 0.65, 4.6, 4)
    before = len(faces)
    blade(verts, faces, (0, 0), 2.2, 0.45, 0.14, 0.22, 1)
    tints += [0.0] * (len(faces) - before)
    return make_object("poppy", verts, faces, tints)


def tube(verts, faces, points, radii, sides, rng=None):
    """A tube along `points`. `rng` breaks its last ring into splinters."""
    start = len(verts)
    for n, (p, r) in enumerate(zip(points, radii)):
        before, after = points[max(n - 1, 0)], points[min(n + 1, len(points) - 1)]
        axis = (Vector(after) - Vector(before)).normalized()
        u = axis.orthogonal().normalized()
        v = axis.cross(u)
        for i in range(sides):
            a = i * math.tau / sides
            q = Vector(p) + (u * math.cos(a) + v * math.sin(a)) * r
            if rng and n == len(points) - 1:
                q += axis * rng.uniform(-0.1, 0.75)
            verts.append(tuple(q))
    for n in range(len(points) - 1):
        for i in range(sides):
            a, b = start + n * sides, start + (n + 1) * sides
            j = (i + 1) % sides
            faces.append((a + i, a + j, b + j, b + i))
    faces.append(tuple(start + (len(points) - 1) * sides + i for i in range(sides)))


def dead_tree():
    """A shell-torn trunk with a few stumps of branches. In metres."""
    rng = random.Random(11)
    verts, faces = [], []
    trunk = [(0, 0, -0.6), (0.02, 0.0, 0.25), (0.12, 0.05, 1.5), (0.10, 0.16, 2.9), (0.26, 0.20, 4.1)]
    tube(verts, faces, trunk, [0.42, 0.27, 0.21, 0.17, 0.13], 7, rng)
    for (x, y, z), yaw, length, rise in (((0.11, 0.08, 2.1), 0.6, 1.0, 0.7), ((0.10, 0.15, 2.8), 3.4, 1.3, 0.9),
                                          ((0.18, 0.18, 3.4), 5.0, 0.7, 0.8)):
        dx, dy = math.cos(yaw), math.sin(yaw)
        tube(verts, faces, [(x, y, z), (x + dx * length * 0.6, y + dy * length * 0.6, z + rise * 0.35),
                            (x + dx * length, y + dy * length, z + rise)], [0.085, 0.055, 0.02], 4)
    return make_object("dead_tree", verts, faces, [1.0] * len(faces))


def barbed_wire():
    """Three leaning stakes joined by sagging wire and a loose coil. In metres."""
    rng = random.Random(3)
    verts, faces = [], []
    tops = []
    for x in (-1.7, 0.0, 1.7):
        lean = (rng.uniform(-0.18, 0.18), rng.uniform(-0.2, 0.2))
        top = (x + lean[0], lean[1], rng.uniform(1.0, 1.25))
        tube(verts, faces, [(x, 0, -0.7), top], [0.055, 0.045], 4)
        tops.append(((x, 0.0, 0.0), top))
    tints = [1.0] * len(faces)
    strands = []
    for (low_a, top_a), (low_b, top_b) in zip(tops, tops[1:]):
        for h in (0.35, 0.65, 0.93):
            a, b = Vector(low_a).lerp(top_a, h), Vector(low_b).lerp(top_b, h)
            sag = rng.uniform(0.06, 0.2)
            strands.append([a.lerp(b, t / 6) - Vector((0, 0, sag * 4 * (t / 6) * (1 - t / 6))) for t in range(7)])
    coil = [Vector((-1.9 + 3.8 * t / 54, 0.35 + 0.33 * math.cos(t * 0.78), 0.34 + 0.33 * math.sin(t * 0.78)))
            for t in range(55)]
    strands.append(coil)
    for strand in strands:
        tube(verts, faces, [tuple(p) for p in strand], [0.011] * len(strand), 3)
        for p in strand[1:-1]:
            # A barb: two crossed slivers.
            for _ in range(2):
                d = Vector((rng.uniform(-1, 1), rng.uniform(-1, 1), rng.uniform(-1, 1))).normalized() * 0.065
                w = d.orthogonal().normalized() * 0.012
                start = len(verts)
                verts += [tuple(p - d), tuple(p + w), tuple(p + d), tuple(p - w)]
                faces.append((start, start + 1, start + 2, start + 3))
    tints += [0.5] * (len(faces) - len(tints))
    return make_object("barbed_wire", verts, faces, tints)


def skirt(verts, faces, center, low, high, radius, points, rng, droop=0.0):
    """A jagged cone, as the branches of a conifer. Returns the points of its border."""
    top = len(verts)
    verts.append((center[0], center[1], high))
    turn = rng.uniform(0, math.tau)
    for i in range(points * 2):
        a = turn + i * math.tau / (points * 2)
        r = radius * (1.0 if i % 2 else 0.74) * rng.uniform(0.92, 1.08)
        z = low + (0.0 if i % 2 else droop)
        verts.append((center[0] + math.cos(a) * r, center[1] + math.sin(a) * r, z))
    ring = list(range(top + 1, top + 1 + points * 2))
    for a, b in zip(ring, ring[1:] + ring[:1]):
        faces.append((top, a, b))
    return ring


PINE = ((1.0, 3.4, 1.75), (2.4, 4.8, 1.4), (3.8, 6.0, 1.02), (5.1, 7.1, 0.62))


def pine(name="pine", tiers=PINE, points=6, snow=False):
    """A trunk and stacked skirts of branches, 7 m tall. In metres."""
    rng = random.Random(21)
    verts, faces = [], []
    tube(verts, faces, [(0, 0, -0.5), (0, 0, 1.9)], [0.2, 0.15], 5 if points > 4 else 3)
    tints = [0.5] * len(faces)
    for low, high, radius in tiers:
        skirt(verts, faces, (0, 0), low, high, radius, points, rng, 0.32)
        tints += [0.5 if snow else 1.0] * (len(faces) - len(tints))
        if snow:
            # A cap lying just above the branches.
            rise = (high - low) * 0.34
            skirt(verts, faces, (0, 0), low + rise, high + 0.08, radius * 0.74, points, rng, 0.2)
            tints += [1.0] * (len(faces) - len(tints))
    return make_object(name, verts, faces, tints)


def lump(verts, faces, center, radius, rng, rough, subdivisions=2, flat=1.0):
    """A deformed ball."""
    ball = bmesh.new()
    bmesh.ops.create_icosphere(ball, subdivisions=subdivisions, radius=1.0)
    start = len(verts)
    for v in ball.verts:
        r = radius * rng.uniform(1.0 - rough, 1.0 + rough)
        verts.append((center[0] + v.co.x * r, center[1] + v.co.y * r, center[2] + v.co.z * r * flat))
    ball.verts.index_update()
    faces.extend(tuple(start + v.index for v in face.verts) for face in ball.faces)
    ball.free()


CROWN = (((0.0, 0.0, 4.3), 1.75), ((1.15, 0.35, 3.5), 1.15), ((-0.95, 0.75, 3.45), 1.2),
         ((-0.2, -1.15, 3.6), 1.15))


def tree(name="tree", crown=CROWN, subdivisions=2):
    """A leafy tree, 6 m tall. In metres."""
    rng = random.Random(8)
    verts, faces = [], []
    tube(verts, faces, [(0, 0, -0.5), (0.05, 0, 1.2), (0.0, 0.05, 3.2)], [0.3, 0.2, 0.14],
         6 if subdivisions > 1 else 3)
    tints = [0.5] * len(faces)
    for center, radius in crown:
        lump(verts, faces, center, radius, rng, 0.1, subdivisions, 0.88)
    tints += [1.0] * (len(faces) - len(tints))
    return make_object(name, verts, faces, tints)


def cut(stone, point, normal):
    """Slices off what is beyond this plane."""
    parts = stone.verts[:] + stone.edges[:] + stone.faces[:]
    done = bmesh.ops.bisect_plane(stone, geom=parts, dist=1e-5, plane_co=point, plane_no=normal,
                                  clear_outer=True)
    rim = [e for e in done["geom_cut"] if isinstance(e, bmesh.types.BMEdge)]
    if len(rim) >= 3:
        bmesh.ops.edgeloop_fill(stone, edges=rim)


def stone(size, rng, chips):
    """Cut by planes: a few large faces, each a flat tone whatever the light."""
    block = bmesh.new()
    bmesh.ops.create_cube(block, size=2.0)
    # Sides which lean back, none parallel to another, then a top which leans one way.
    sides = rng.choice((4, 5))
    turn = rng.uniform(0, math.tau)
    planes = []
    for i in range(sides):
        a = turn + (i + rng.uniform(-0.2, 0.2)) * math.tau / sides
        side = Vector((math.cos(a), math.sin(a), rng.uniform(0.05, 0.45))).normalized()
        planes.append((side, rng.uniform(0.42, 0.5)))
    a, lean = rng.uniform(0, math.tau), rng.uniform(0.15, 0.45)
    top = Vector((math.cos(a) * lean, math.sin(a) * lean, 1)).normalized()
    planes.append((top, rng.uniform(0.36, 0.46)))
    for way, far in planes:
        cut(block, way * far, way)
        # Most of them broke in two or three.
        across = way.orthogonal().normalized()
        across.rotate(Matrix.Rotation(rng.uniform(0, math.tau), 3, way))
        for sign in (1, -1):
            if rng.random() < 0.75:
                bent = (way + across * sign * rng.uniform(0.22, 0.5)).normalized()
                end = max(v.co.dot(bent) for v in block.verts)
                start = (way * far).dot(bent)
                cut(block, bent * (start + (end - start) * rng.uniform(0.25, 0.6)), bent)
    cut(block, Vector((0, 0, -0.3)), Vector((0, 0, -1)))
    for _ in range(chips):
        corner = rng.choice([v for v in block.verts if v.co.z > 0.02])
        way = corner.co.normalized() + Vector((rng.uniform(-0.5, 0.5), rng.uniform(-0.5, 0.5),
                                               rng.uniform(-0.2, 0.5)))
        way.normalize()
        cut(block, corner.co - way * rng.uniform(0.04, 0.12), way)
    for v in block.verts:
        v.co = Vector((v.co.x * size[0], v.co.y * size[1], v.co.z * size[2]))
    return block


def rock():
    """A boulder, 1 m wide, sunk into the ground, with a smaller one against it."""
    rng = random.Random(242)
    blocks = [(stone((1.0, 0.9, 0.95), rng, 3), Vector((0, 0, 0.12)), 0.0)]
    a = rng.uniform(0, math.tau)
    small = stone((0.62, 0.55, 0.66), rng, 2)
    blocks.append((small, Vector((math.cos(a) * 0.4, math.sin(a) * 0.38, 0.0)), rng.uniform(0, 6)))
    verts, faces = [], []
    for block, place, yaw in blocks:
        block.transform(Matrix.Translation(place) @ Matrix.Rotation(yaw, 4, "Z"))
        bmesh.ops.recalc_face_normals(block, faces=block.faces[:])
        block.verts.index_update()
        start = len(verts)
        verts.extend(tuple(v.co) for v in block.verts)
        faces.extend(tuple(start + v.index for v in face.verts) for face in block.faces)
        block.free()
    return make_object("rock", verts, faces, [1.0] * len(faces))


# Cheap versions, drawn beyond a few tens of metres. Same silhouette and colours.

def grass_far():
    """One triangle per blade."""
    rng = random.Random(4)
    verts, faces = [], []
    for i, height in enumerate((1.0, 0.82, 0.66, 0.56)):
        yaw = i * math.tau / 4 + rng.uniform(-0.35, 0.35)
        side, front = (math.cos(yaw), math.sin(yaw)), (-math.sin(yaw), math.cos(yaw))
        lean = 0.1 + 0.30 + 0.12 * i
        start = len(verts)
        for s in (-0.11, 0.11):
            verts.append((front[0] * 0.1 + side[0] * s, front[1] * 0.1 + side[1] * s, 0.0))
        verts.append((front[0] * lean, front[1] * lean, height))
        faces.append((start, start + 1, start + 2))
    return make_object("grass_far", verts, faces, [0.0] * len(faces))


def poppy_middle():
    """Same blooms as the poppy, each a single five-sided cup."""
    verts, faces, tints = [(-0.02, 0, 0), (0.02, 0, 0), (0.04, 0.06, 0.96)], [(0, 1, 2)], [0.0]
    for head, radius, tilt, yaw in (((0.04, 0.06, 0.96), 0.22, 0.30, 0.4),
                                    ((0.34, -0.12, 0.78), 0.19, 0.55, 2.3),
                                    ((-0.24, -0.26, 0.64), 0.17, 0.65, 4.6)):
        lean = Matrix.Rotation(tilt, 3, Vector((math.cos(yaw), math.sin(yaw), 0)))

        def ring(count, dist, lifts):
            first = len(verts)
            for i in range(count):
                a = yaw + i * math.tau / count
                p = Vector((math.cos(a) * dist, math.sin(a) * dist, lifts[i % len(lifts)]))
                verts.append(tuple(Vector(head) + lean @ p * radius))
            return list(range(first, first + count))

        heart = ring(1, 0.0, [0.0])[0]
        rim = ring(5, 1.02, [0.42, 0.66])
        for a, b in zip(rim, rim[1:] + rim[:1]):
            faces.append((heart, a, b))
            tints.append(1.0)
        faces.append(tuple(ring(3, 0.27, [0.24])))
        tints.append(0.5)
    return make_object("poppy_middle", verts, faces, tints)


def poppy_far():
    """One bent quad per bloom, and a single stem."""
    verts, faces, tints = [(-0.02, 0, 0), (0.02, 0, 0), (0.04, 0.06, 0.96)], [(0, 1, 2)], [0.0]
    for head, radius, yaw in (((0.04, 0.06, 0.96), 0.22, 0.4), ((0.34, -0.12, 0.78), 0.19, 2.3),
                              ((-0.24, -0.26, 0.64), 0.17, 4.6)):
        start = len(verts)
        for i in range(4):
            a = yaw + i * math.tau / 4
            z = 0.14 if i % 2 else 0.02
            verts.append((head[0] + math.cos(a) * radius * 1.1, head[1] + math.sin(a) * radius * 1.1, head[2] + z))
        faces.append((start, start + 1, start + 2, start + 3))
        tints.append(1.0)
    return make_object("poppy_far", verts, faces, tints)


def barbed_wire_far():
    """Bare stakes and two flat ribbons of wire."""
    verts, faces = [], []
    for x in (-1.7, 0.0, 1.7):
        tube(verts, faces, [(x, 0, -0.7), (x + 0.08, 0.05, 1.12)], [0.055, 0.045], 3)
    tints = [1.0] * len(faces)
    for h in (0.4, 0.72, 1.0):
        for a, b in ((-1.7, 0.0), (0.0, 1.7)):
            start, m = len(verts), (a + b) / 2
            for x, z in ((a, h), (m, h - 0.12), (b, h)):
                verts.extend([(x, 0.03, z - 0.012), (x, 0.03, z + 0.012)])
            faces += [(start, start + 2, start + 3, start + 1), (start + 2, start + 4, start + 5, start + 3)]
    tints += [0.5] * (len(faces) - len(tints))
    return make_object("barbed_wire_far", verts, faces, tints)


def export(obj):
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.export_scene.gltf(
        filepath=str(OUT / f"{obj.name}.glb"), export_format="GLB",
        use_selection=True, export_yup=True, export_materials="NONE",
        export_normals=True, export_animations=False)
    obj.data.calc_loop_triangles()
    print(f"[assets] {obj.name}: {len(obj.data.loop_triangles)} triangles")


MAKERS = {
    "grass": grass, "flower": flower, "poppy": poppy, "dead_tree": dead_tree,
    "barbed_wire": barbed_wire, "grass_far": grass_far, "poppy_middle": poppy_middle,
    "poppy_far": poppy_far, "barbed_wire_far": barbed_wire_far, "pine": pine,
    "pine_far": lambda: pine("pine_far", ((1.0, 4.6, 1.7), (3.4, 7.1, 1.1)), 3),
    "snowy_pine": lambda: pine("snowy_pine", snow=True),
    "snowy_pine_far": lambda: pine("snowy_pine_far", ((1.0, 4.6, 1.7), (3.4, 7.1, 1.1)), 3,
                                   snow=True),
    "tree": tree,
    "tree_far": lambda: tree("tree_far", (((0.0, 0.0, 4.1), 1.95), ((0.2, 0.0, 3.3), 1.75)), 1),
    "rock": rock,
}
names = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
blend = str(ROOT / "blender" / "assets.blend")
OUT.mkdir(parents=True, exist_ok=True)
if names:
    bpy.ops.wm.open_mainfile(filepath=blend)
for old in list(bpy.data.objects):
    if not names or old.name in names:
        mesh = old.data
        bpy.data.objects.remove(old)
        if isinstance(mesh, bpy.types.Mesh):
            bpy.data.meshes.remove(mesh)
objects = [MAKERS[name]() for name in names or MAKERS]
for o in objects:
    export(o)
for o in objects:
    o.location.x = list(MAKERS).index(o.name) * 4.0  # side by side in the editable file only
bpy.context.preferences.filepaths.save_version = 0
bpy.ops.wm.save_as_mainfile(filepath=blend)
