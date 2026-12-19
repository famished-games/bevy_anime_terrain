"""Builds a few models for the editor, as examples of what can go in a game's assets.

    blender --background --factory-startup --python blender/generate_samples.py

Unlike the meshes of the plugin, they simply have materials, as any model would: the
colour of a material is the colour on the screen.
"""
import math
import random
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


def cabin():
    wood, dark = material("wood", "B07A4A"), material("beams", "6E4A32")
    roof, door, glass, stone = (material("roof", "B8483C"), material("door", "4F6E8C"),
                                material("glass", "F6E3A0"), material("stone", "A09A92"))
    m = Model()
    m.box((-2.7, -2.2, -1.2), (2.7, 2.2, 0.3), stone)
    m.box((-2.5, -2.0, 0.3), (2.5, 2.0, 2.7), wood)
    # Gables, then the two sides of the roof.
    for x in (-2.5, 2.5):
        m.add([(x, -2.0, 2.7), (x, 2.0, 2.7), (x, 0.0, 4.3)], [(0, 1, 2) if x > 0 else (2, 1, 0)], wood)
    for side in (-1, 1):
        edge, low = side * 2.55, 2.3
        verts = [(-3.0, edge, low), (3.0, edge, low), (3.0, 0, 4.36), (-3.0, 0, 4.36),
                 (-3.0, edge, low + 0.2), (3.0, edge, low + 0.2), (3.0, 0, 4.58), (-3.0, 0, 4.58)]
        faces = [(0, 1, 2, 3), (7, 6, 5, 4), (0, 4, 5, 1), (1, 5, 6, 2), (3, 7, 4, 0)]
        m.add(verts, faces if side > 0 else [f[::-1] for f in faces], roof)
    for x in (-2.5, 2.5):
        for y in (-2.0, 2.0):
            m.box((x - 0.14, y - 0.14, 0.3), (x + 0.14, y + 0.14, 2.75), dark)
    m.box((-0.5, -2.08, 0.3), (0.5, -1.98, 2.2), door)
    for x in (-1.55, 1.55):
        m.box((x - 0.5, -2.1, 1.15), (x + 0.5, -1.98, 2.05), dark)
        m.box((x - 0.4, -2.13, 1.25), (x + 0.4, -2.08, 1.95), glass)
    m.box((1.2, 0.5, 3.0), (1.8, 1.1, 5.1), stone)
    m.export(ASSETS / "props" / "cabin.glb")


def fence():
    wood = material("fence", "A98258")
    m = Model()
    for x in (-1.5, 0.0, 1.5):
        m.box((x - 0.07, -0.07, -0.6), (x + 0.07, 0.07, 1.15), wood)
    for z in (0.4, 0.85):
        m.box((-1.75, -0.1, z), (1.75, -0.05, z + 0.13), wood)
    m.export(ASSETS / "props" / "fence.glb")


def fern():
    """`grass` takes the colour of the meadow, `frond` keeps its own."""
    rng = random.Random(3)
    frond = material("frond", "3F8F4E")
    m = Model()
    for i in range(7):
        yaw = i * math.tau / 7 + rng.uniform(-0.2, 0.2)
        side, ahead = (math.cos(yaw), math.sin(yaw)), (-math.sin(yaw), math.cos(yaw))
        reach, height = rng.uniform(0.5, 0.65), rng.uniform(0.5, 0.7)
        verts = []
        for t, width in ((0.0, 0.02), (0.35, 0.13), (0.7, 0.09)):
            z = height * math.sin(t * 2.2)
            for s in (-width, width):
                verts.append((ahead[0] * reach * t + side[0] * s, ahead[1] * reach * t + side[1] * s, z))
        verts.append((ahead[0] * reach, ahead[1] * reach, height * math.sin(2.2)))
        m.add(verts, [(0, 1, 3, 2), (2, 3, 5, 4), (4, 5, 6)], frond)
    m.export(ASSETS / "plants" / "fern.glb")


cabin()
fence()
fern()
