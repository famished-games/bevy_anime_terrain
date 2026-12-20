"""Builds the models of the mountain maps made by tools/import_place.py.

    blender --background --factory-startup --python blender/generate_alpine.py

Same rules as generate_samples.py. The long side is along X, the door towards -Y. The
foundations go deep: these buildings stand on slopes.
"""
from pathlib import Path

import bpy

ASSETS = Path(__file__).resolve().parent.parent / "assets"


def material(name, color):
    """`color` is sRGB, in hexadecimal."""
    rgb = [int(color[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    linear = [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in rgb]
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    shader = made.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*linear, 1.0)
    shader.inputs["Roughness"].default_value = 1.0
    return made


class Model:
    def __init__(self):
        self.verts, self.faces, self.kinds, self.materials = [], [], [], []

    def add(self, verts, faces, kind):
        if kind not in self.materials:
            self.materials.append(kind)
        start = len(self.verts)
        self.verts += verts
        self.faces += [tuple(start + i for i in face) for face in faces]
        self.kinds += [self.materials.index(kind)] * len(faces)

    def box(self, low, high, kind):
        (a, b, c), (d, e, f) = low, high
        verts = [(a, b, c), (d, b, c), (d, e, c), (a, e, c), (a, b, f), (d, b, f), (d, e, f), (a, e, f)]
        self.add(verts, [(3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)], kind)

    def export(self, path):
        for old in list(bpy.data.objects):
            bpy.data.objects.remove(old)
        mesh = bpy.data.meshes.new(path.stem)
        mesh.from_pydata(self.verts, [], self.faces)
        for kind in self.materials:
            mesh.materials.append(kind)
        for polygon, kind in zip(mesh.polygons, self.kinds):
            polygon.material_index = kind
        obj = bpy.data.objects.new(path.stem, mesh)
        bpy.context.scene.collection.objects.link(obj)
        path.parent.mkdir(parents=True, exist_ok=True)
        bpy.ops.export_scene.gltf(filepath=str(path), export_format="GLB", export_yup=True,
                                  export_animations=False)
        print(f"[samples] {path.name}: {len(self.faces)} faces")


def gable(m, x, y, low, high, out, wall, roof, thick=0.3):
    """Walls under the two sides of a roof whose ridge is along X."""
    for side in (-x, x):
        points = [(side, -y, low), (side, y, low), (side, 0.0, high)]
        m.add(points, [(0, 1, 2) if side > 0 else (2, 1, 0)], wall)
    slope = (high - low) / y
    edge, drop = y + out, low - slope * out
    for side in (-1, 1):
        x2 = x + out
        verts = [(-x2, edge * side, drop), (x2, edge * side, drop), (x2, 0, high), (-x2, 0, high)]
        verts += [(a, b, c + thick) for a, b, c in verts]
        faces = [(0, 1, 2, 3), (7, 6, 5, 4), (0, 4, 5, 1), (1, 5, 6, 2), (3, 7, 4, 0)]
        m.add(verts, faces if side > 0 else [face[::-1] for face in faces], roof)


def windows(m, x, y, rows, count, size, glass, frame):
    """On both long sides."""
    (w, h), step = size, 2 * x / count
    for z in rows:
        for i in range(count):
            at = -x + step * (i + 0.5)
            for side in (-1, 1):
                for grow, out, kind in ((0.14, 0.05, frame), (0.0, 0.09, glass)):
                    low, high = sorted((side * (y - 0.1), side * (y + out)))
                    m.box((at - w / 2 - grow, low, z - grow), (at + w / 2 + grow, high, z + h + grow), kind)


def hotel():
    wall, base, wood = material("plaster", "EFE3CC"), material("stone", "9A948C"), material("wood", "7A5238")
    roof, glass = material("roof", "8E4B3C"), material("glass", "6E93AE")
    m = Model()
    m.box((-15, -6.5, -6), (15, 6.5, 3.2), base)
    m.box((-14.8, -6.3, 3.2), (14.8, 6.3, 12.4), wall)
    gable(m, 14.8, 6.3, 12.4, 17.0, 1.1, wood, roof)
    windows(m, 14.2, 6.3, (4.2, 7.2, 10.2), 9, (1.2, 1.5), glass, wood)
    windows(m, 14.2, 6.5, (0.9,), 6, (2.2, 1.6), glass, wood)
    # Balconies.
    for z in (6.55, 9.55):
        m.box((-13.6, -7.5, z), (13.6, -6.2, z + 0.15), wood)
        m.box((-13.6, -7.55, z + 0.15), (13.6, -7.42, z + 0.75), wood)
    m.box((-1.4, -6.75, 0), (1.4, -6.4, 2.6), wood)
    for x in (-8, 6):
        m.box((x, 1.5, 14), (x + 1.2, 2.7, 18), base)
    m.export(ASSETS / "props" / "hotel.glb")


def lodge():
    wall, base, wood = material("plaster", "F1E8D6"), material("stone", "9A948C"), material("wood", "8A5C3C")
    roof, glass = material("roof", "6F6A68"), material("glass", "6E93AE")
    m = Model()
    m.box((-8, -5, -5), (8, 5, 2.9), wall)
    m.box((-8.1, -5.1, -5), (8.1, 5.1, 0.6), base)
    m.box((-8.05, -5.05, 2.9), (8.05, 5.05, 5.6), wood)
    gable(m, 8.05, 5.05, 5.6, 8.6, 0.9, wood, roof)
    windows(m, 7.6, 5.05, (3.6,), 5, (1.1, 1.2), glass, wall)
    windows(m, 7.6, 5.0, (1.0,), 4, (1.2, 1.2), glass, wood)
    m.box((-0.7, -5.2, 0), (0.7, -4.9, 2.2), wood)
    m.box((4, 1.2, 6), (4.9, 2.1, 9.6), base)
    m.export(ASSETS / "props" / "lodge.glb")


def chapel():
    wall, stone = material("plaster", "F4EEE0"), material("stone", "9A948C")
    roof, wood, gold = material("roof", "5E6A72"), material("wood", "6E4A32"), material("gold", "D8A83A")
    m = Model()
    m.box((-6, -3.5, -4), (5, 3.5, 0.5), stone)
    m.box((-5.8, -3.2, 0.5), (4.8, 3.2, 4.6), wall)
    gable(m, 5.0, 3.2, 4.6, 8.0, 0.4, wall, roof)
    windows(m, 4.0, 3.2, (1.8,), 3, (0.7, 1.9), wood, stone)
    # Bell tower.
    m.box((-7.6, -1.5, -4), (-4.6, 1.5, 10.5), wall)
    for side in (-1, 1):
        low, high = sorted((side * 1.4, side * 1.56))
        m.box((-6.6, low, 8.2), (-5.6, high, 9.8), wood)
    tip, corners = (-6.1, 0, 15.5), [(-7.9, -1.8, 10.5), (-4.3, -1.8, 10.5), (-4.3, 1.8, 10.5), (-7.9, 1.8, 10.5)]
    m.add([*corners, tip], [(0, 1, 4), (1, 2, 4), (2, 3, 4), (3, 0, 4), (3, 2, 1, 0)], roof)
    m.box((-6.16, -0.06, 15.3), (-6.04, 0.06, 16.9), gold)
    m.box((-6.16, -0.45, 16.1), (-6.04, 0.45, 16.22), gold)
    m.box((-0.6, -3.45, 0), (0.6, -3.1, 2.3), wood)
    m.export(ASSETS / "props" / "chapel.glb")


def guard_wall():
    """A piece of the parapet, 4 m long."""
    stone, top = material("stone", "A39C92"), material("cap", "C4BDB1")
    m = Model()
    m.box((-2.1, -0.28, -1.6), (2.1, 0.28, 0.55), stone)
    m.box((-2.15, -0.34, 0.55), (2.15, 0.34, 0.7), top)
    m.export(ASSETS / "props" / "guard_wall.glb")


def stelvio_sign():
    brown, white, post = material("panel", "6B3F2A"), material("white", "F6F3EA"), material("post", "8C8880")
    m = Model()
    for x in (-1.7, 1.7):
        m.box((x - 0.09, -0.09, -1.5), (x + 0.09, 0.09, 4.0), post)
    m.box((-2.4, -0.17, 1.7), (2.4, -0.09, 3.9), white)
    for low, high in ((-0.2, -0.16), (-0.1, -0.06)):
        m.box((-2.3, low, 1.8), (2.3, high, 3.8), brown)
    for text, z, size in (("PASSO DELLO STELVIO", 3.22, 0.38), ("STILFSER JOCH", 2.66, 0.38), ("2757 m", 2.0, 0.46)):
        curve = bpy.data.curves.new("text", "FONT")
        curve.body, curve.size, curve.align_x, curve.resolution_u = text, size, "CENTER", 2
        mesh = bpy.data.objects.new("text", curve).to_mesh()
        # On both sides: the pass is reached from two countries.
        for side, y in ((1, -0.21), (-1, -0.05)):
            m.add([(v.co.x * side, y, z + v.co.y) for v in mesh.vertices],
                  [tuple(p.vertices) for p in mesh.polygons], white)
    m.export(ASSETS / "props" / "stelvio_sign.glb")


hotel()
lodge()
chapel()
guard_wall()
stelvio_sign()
