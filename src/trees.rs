//! Trees made from a few settings, with as many triangles as their distance deserves.

use std::f32::consts::{PI, TAU};

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
};
use serde::{Deserialize, Serialize};

use crate::plants::{self, CARD, SMOOTH};

/// What grows on the trunk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Crown {
    /// Clumps of leaves at the end of branches.
    #[default]
    Round,
    /// Tiers of needles around the trunk.
    Cone,
    /// Nothing but branches.
    Bare,
}

impl Crown {
    pub const ALL: [Self; 3] = [Self::Round, Self::Cone, Self::Bare];
}

/// How close the tree is meant to be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeDetail {
    Near,
    Middle,
}

/// The recipe of a tree, in metres. Its leaves take the `tints` of the
/// [`ScatterLayer`](crate::ScatterLayer), and its wood the `center` colour.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeDesign {
    pub crown: Crown,
    pub height: f32,
    /// Height of the trunk below the crown.
    pub trunk: f32,
    pub trunk_radius: f32,
    /// How far the top is from being above the root.
    pub lean: f32,
    /// Across the whole crown.
    pub width: f32,
    /// Where the crown is the widest: 0 for its bottom, 1 for its top.
    pub widest: f32,
    /// Clumps of leaves, tiers of needles, or main branches.
    pub clumps: u32,
    /// Size of a clump relative to the crown. For needles, how much the tiers overlap.
    pub clump_size: f32,
    pub roughness: f32,
    /// Bunches of painted leaves, needles or twigs: 0 to 1.
    pub leaves: f32,
    pub seed: u32,
}

impl Default for TreeDesign {
    fn default() -> Self {
        Self {
            crown: Crown::Round,
            height: 8.0,
            trunk: 2.0,
            trunk_radius: 0.24,
            lean: 0.4,
            width: 6.0,
            widest: 0.45,
            clumps: 14,
            clump_size: 0.5,
            roughness: 0.3,
            leaves: 0.6,
            seed: 1,
        }
    }
}

/// The colours chosen by the layer: see `PlantMesh::Custom`.
const WOOD: f32 = 0.5;
const LEAF: f32 = 1.0;

/// A small generator, the same on all machines.
pub(crate) struct Dice(u32);

impl Dice {
    pub(crate) fn new(seed: u32, stream: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B1) ^ stream.wrapping_mul(0x85EB_CA77) ^ 0x5BD1_E995)
    }

    /// 0 to 1.
    pub(crate) fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9);
        let mut h = self.0;
        h = (h ^ (h >> 16)).wrapping_mul(0x21F0_AAAD);
        h = (h ^ (h >> 15)).wrapping_mul(0x735A_2D97);
        ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
    }

    pub(crate) fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
    }

    fn direction(&mut self) -> Vec3 {
        let y = self.between(-1.0, 1.0);
        let (s, c) = (self.roll() * TAU).sin_cos();
        let flat = (1.0 - y * y).max(0.0).sqrt();
        Vec3::new(c * flat, y, s * flat)
    }
}

#[derive(Default)]
struct Builder {
    positions: Vec<Vec3>,
    masks: Vec<f32>,
    normals: Vec<Vec3>,
    leaves: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Builder {
    /// `normal` is that of the whole shape there, not of a face.
    fn add(&mut self, p: Vec3, mask: f32, normal: Vec3, tone: f32) -> u32 {
        self.positions.push(p);
        self.masks.push(mask);
        self.normals.push(normal.normalize_or(Vec3::Y));
        self.leaves.push([SMOOTH, tone, 0.0, 0.0]);
        self.positions.len() as u32 - 1
    }

    /// A bunch of painted leaves which always faces the camera.
    fn card(&mut self, center: Vec3, size: f32, normal: Vec3, tone: f32, picture: u32) {
        let first = self.positions.len() as u32;
        for corner in 0..4 {
            self.add(center, LEAF, normal, tone);
            let last = self.leaves.len() - 1;
            self.leaves[last] = [CARD, tone, size, (corner + picture * 4) as f32];
        }
        self.indices.extend([0, 1, 3, 0, 3, 2].map(|i| first + i));
    }

    /// A branch going through some points, each with its radius.
    fn tube(&mut self, way: &[(Vec3, f32)], sides: u32) {
        let mut previous: Option<u32> = None;
        for (i, &(p, radius)) in way.iter().enumerate() {
            let along = way[(i + 1).min(way.len() - 1)].0 - way[i.saturating_sub(1)].0;
            let along = along.normalize_or(Vec3::Y);
            let side = along.cross(Vec3::X).try_normalize().unwrap_or(Vec3::Z);
            let other = along.cross(side);
            let first = self.positions.len() as u32;
            for k in 0..sides {
                let (s, c) = (k as f32 / sides as f32 * TAU).sin_cos();
                let out = side * c + other * s;
                self.add(p + out * radius, WOOD, out, 0.5);
            }
            if let Some(before) = previous {
                for k in 0..sides {
                    let next = (k + 1) % sides;
                    let [a, b, c, d] = [before + k, before + next, first + k, first + next];
                    self.indices.extend([a, b, c, b, d, c]);
                }
            }
            previous = Some(first);
        }
    }

    fn mesh(self) -> Mesh {
        let uvs: Vec<_> = self.masks.iter().map(|mask| [*mask, 0.0]).collect();
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(plants::LEAF, self.leaves)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// A ball of 20 triangles, or of 80.
fn ball(fine: bool) -> (Vec<Vec3>, Vec<[usize; 3]>) {
    let g = (1.0 + 5.0_f32.sqrt()) / 2.0;
    let corners = [
        [-1.0, g, 0.0],
        [1.0, g, 0.0],
        [-1.0, -g, 0.0],
        [1.0, -g, 0.0],
        [0.0, -1.0, g],
        [0.0, 1.0, g],
        [0.0, -1.0, -g],
        [0.0, 1.0, -g],
        [g, 0.0, -1.0],
        [g, 0.0, 1.0],
        [-g, 0.0, -1.0],
        [-g, 0.0, 1.0],
    ];
    let mut points = corners.map(|p| Vec3::from(p).normalize()).to_vec();
    let mut faces = vec![[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11]];
    faces.extend([[1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8]]);
    faces.extend([[3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9]]);
    faces.extend([[4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]]);
    if fine {
        let mut middles = HashMap::new();
        let mut split = Vec::with_capacity(faces.len() * 4);
        for [a, b, c] in faces {
            let [ab, bc, ca] = [(a, b), (b, c), (c, a)].map(|(i, j): (usize, usize)| {
                *middles.entry((i.min(j), i.max(j))).or_insert_with(|| {
                    points.push((points[i] + points[j]).normalize());
                    points.len() - 1
                })
            });
            split.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
        }
        faces = split;
    }
    (points, faces)
}

struct Clump {
    center: Vec3,
    radius: f32,
}

impl Clump {
    /// Clumps are a little flat.
    const FLAT: f32 = 0.82;

    fn contains(&self, p: Vec3) -> bool {
        let d = (p - self.center) / Vec3::new(1.0, Self::FLAT, 1.0);
        d.length() < self.radius * 0.86
    }
}

impl TreeDesign {
    /// Root at the origin. UV.x selects the colour, as `PlantMesh::Custom` expects. Only
    /// the plants of this crate know how to open its bunches of leaves: in an ordinary
    /// material, they are nothing but points.
    pub fn mesh(&self, detail: TreeDetail) -> Mesh {
        let tree = self.sane();
        let mut to = Builder::default();
        tree.wood(&mut to, detail);
        match tree.crown {
            Crown::Round => tree.round(&mut to, detail),
            Crown::Cone => tree.cone(&mut to, detail),
            Crown::Bare => tree.bare(&mut to, detail),
        }
        to.mesh()
    }

    /// Whatever was read from a file must make a tree.
    fn sane(&self) -> Self {
        let within = |v: f32, low: f32, high: f32| {
            if v.is_finite() {
                v.clamp(low, high)
            } else {
                low
            }
        };
        let height = within(self.height, 0.3, 80.0);
        Self {
            crown: self.crown,
            height,
            trunk: within(self.trunk, 0.0, height * 0.85),
            trunk_radius: within(self.trunk_radius, 0.01, 5.0),
            lean: within(self.lean, -height, height),
            width: within(self.width, 0.1, 80.0),
            widest: within(self.widest, 0.05, 0.95),
            clumps: self.clumps.clamp(1, 40),
            clump_size: within(self.clump_size, 0.1, 1.0),
            roughness: within(self.roughness, 0.0, 1.0),
            leaves: within(self.leaves, 0.0, 1.0),
            seed: self.seed,
        }
    }

    /// The middle of the trunk, `t` being 0 at the root and 1 at the top.
    fn spine(&self, t: f32) -> Vec3 {
        let mut dice = Dice::new(self.seed, 1);
        let (s, c) = (dice.roll() * TAU).sin_cos();
        let (s2, c2) = (dice.roll() * TAU).sin_cos();
        let sway = (t * PI * 1.6).sin() * self.lean * 0.18;
        let lean = self.lean * t.max(0.0).powf(1.6);
        Vec3::new(c * lean + c2 * sway, t * self.height, s * lean + s2 * sway)
    }

    fn wood(&self, to: &mut Builder, detail: TreeDetail) {
        let near = detail == TreeDetail::Near;
        let top = match self.crown {
            Crown::Round => (self.trunk / self.height + 0.35).min(0.8),
            Crown::Cone => 0.94,
            Crown::Bare => 1.0,
        };
        let steps = if near { 6 } else { 2 };
        // Starts below the ground, for slopes.
        let below = self.spine(0.0) - Vec3::Y * self.trunk_radius * 2.0;
        let mut way = vec![(below, self.trunk_radius * 1.7)];
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let flare = if i == 0 { 1.35 } else { 1.0 };
            way.push((
                self.spine(t * top),
                self.trunk_radius * flare * (1.0 - 0.82 * t),
            ));
        }
        to.tube(&way, if near { 7 } else { 4 });
    }

    fn clump_list(&self) -> Vec<Clump> {
        let mut dice = Dice::new(self.seed, 2);
        let (wide, tall) = (self.width * 0.5, (self.height - self.trunk) * 0.5);
        let middle = self.trunk + tall;
        let turn = dice.roll() * TAU;
        let steady = 1.0 - self.roughness * 0.5;
        (0..self.clumps)
            .map(|i| {
                // From the top down, around a spiral.
                let v = if self.clumps == 1 {
                    0.0
                } else {
                    1.0 - 2.0 * (i as f32 + 0.15) / (self.clumps as f32 - 0.7)
                };
                let v = (v + dice.between(-0.25, 0.25) * self.roughness).clamp(-1.0, 1.0);
                // 0 to 1 from the bottom, with the widest part moved to 0.5.
                let u = (v * 0.5 + 0.5).powf(0.5_f32.ln() / self.widest.ln());
                let profile = (1.0 - (u * 2.0 - 1.0).powi(2)).max(0.0).sqrt();
                let size = self.clump_size * wide.min(tall * 1.4);
                let radius = size * dice.between(steady, 1.0) * (0.75 + 0.25 * profile);
                let (s, c) = (turn + i as f32 * 2.399_963).sin_cos();
                let out = profile * (wide - radius).max(0.0) * dice.between(steady, 1.0);
                let y = middle + v * (tall - radius * Clump::FLAT).max(0.0);
                let spine = self.spine(y / self.height);
                Clump {
                    center: Vec3::new(spine.x + c * out, y, spine.z + s * out),
                    radius,
                }
            })
            .collect()
    }

    fn round(&self, to: &mut Builder, detail: TreeDetail) {
        let near = detail == TreeDetail::Near;
        let clumps = self.clump_list();
        let hidden = |p: Vec3, own: usize| {
            clumps
                .iter()
                .enumerate()
                .any(|(i, clump)| i != own && clump.contains(p))
        };
        if near {
            for clump in clumps.iter().step_by(2) {
                let y = (clump.center.y - clump.center.xz().length() * 0.7)
                    .clamp(self.trunk * 0.7, self.height * 0.75);
                let from = self.spine(y / self.height);
                let bend = from.lerp(clump.center, 0.5) - Vec3::Y * clump.radius * 0.2;
                let thick = self.trunk_radius * 0.42;
                to.tube(
                    &[
                        (from, thick),
                        (bend, thick * 0.7),
                        (clump.center, thick * 0.4),
                    ],
                    4,
                );
            }
        }
        // The crown is lit as one large ball, each clump being a bump on it.
        let tall = (self.height - self.trunk) * 0.5;
        let middle = self.spine((self.trunk + tall * 0.8) / self.height);
        let room = Vec3::new(self.width * 0.5, tall * 1.1, self.width * 0.5);
        let normal = |p: Vec3, out: Vec3| {
            let whole = ((p - middle) / room).clamp_length_max(1.0);
            whole * 0.55 + out * 0.75 + Vec3::Y * 0.1
        };
        let (points, faces) = ball(false);
        // Without leaves, balls are all there is to see.
        let inside = if self.leaves > 0.05 { 0.86 } else { 1.0 };
        let tone = if self.leaves > 0.05 { 0.12 } else { 0.5 };
        for (i, clump) in clumps.iter().enumerate() {
            let mut dice = Dice::new(self.seed, 100 + i as u32);
            let shape = Vec3::new(1.0, Clump::FLAT, 1.0) * clump.radius;
            let first = to.positions.len();
            for p in &points {
                let bump = inside + (dice.roll() - 0.5) * self.roughness * 0.4;
                let at = clump.center + *p * shape * bump;
                to.add(at, LEAF, normal(at, *p), tone);
            }
            for face in &faces {
                // What is inside of another clump cannot be seen.
                if !face.iter().all(|k| hidden(to.positions[first + k], i)) {
                    to.indices.extend(face.map(|k| (first + k) as u32));
                }
            }
            // From afar, many clumps need fewer leaves each.
            let few = 8.0 * (14.0 / clumps.len() as f32).min(1.0);
            let cards = (self.leaves * if near { 30.0 } else { few }).ceil() as u32;
            let turn = dice.roll() * TAU;
            for k in 0..cards {
                // Evenly spread over the clump.
                let y = 1.0 - 2.0 * (k as f32 + 0.5) / cards as f32;
                let flat = (1.0 - y * y).sqrt();
                let (s, c) = (turn + k as f32 * 2.399_963).sin_cos();
                let out = (Vec3::new(c * flat, y, s * flat) + dice.direction() * 0.25)
                    .normalize_or(Vec3::Y);
                let at = clump.center + out * shape * 0.84;
                if hidden(clump.center + out * shape, i) {
                    continue;
                }
                let size = if near {
                    (clump.radius * 0.5).min(1.15)
                } else {
                    clump.radius * 0.72
                };
                let depth = ((at - middle) / room).length().min(1.0);
                // Dark under the crown and in its hollows.
                let high = ((at.y - middle.y) / room.y).clamp(-1.0, 1.0);
                let tone = 0.3 + depth * 0.2 + y * 0.1 + high * 0.1 + dice.between(-0.07, 0.07);
                let picture = (dice.roll() * 4.0) as u32 % 4;
                to.card(
                    at,
                    size * dice.between(0.85, 1.15),
                    normal(at, out),
                    tone,
                    picture,
                );
            }
        }
    }

    fn cone(&self, to: &mut Builder, detail: TreeDetail) {
        let near = detail == TreeDetail::Near;
        let mut dice = Dice::new(self.seed, 3);
        let step = (self.height - self.trunk) / self.clumps as f32;
        // Hidden behind the needles, if there are some.
        let inside = if self.leaves > 0.05 { 0.72 } else { 1.0 };
        let tips = if near {
            7 + (self.leaves * 8.0) as u32
        } else {
            6
        };
        for i in 0..self.clumps {
            let mut tier = Dice::new(self.seed, 200 + i);
            let bottom = self.trunk + step * i as f32;
            let top = (bottom + step * (1.25 + self.clump_size * 1.6)).min(self.height);
            let left = 1.0 - i as f32 / self.clumps as f32;
            let radius = self.width
                * 0.5
                * left.powf(0.5 + self.widest * 0.8)
                * dice.between(1.0 - self.roughness * 0.35, 1.0);
            let turn = dice.roll() * TAU;
            let center = self.spine(bottom / self.height);
            let shade = |near_tip: f32| {
                if self.leaves > 0.05 {
                    0.12 + near_tip * 0.2
                } else {
                    0.5
                }
            };
            let apex = to.add(self.spine(top / self.height), LEAF, Vec3::Y, shade(0.0));
            let ring = to.positions.len() as u32;
            // The tips hang lower than the hollows between them.
            for k in 0..tips * 2 {
                let tip = k % 2 == 0;
                let (s, c) = (turn + k as f32 / (tips * 2) as f32 * TAU).sin_cos();
                let uneven = 1.0 + (tier.roll() - 0.5) * self.roughness * 0.6;
                let r = radius * uneven * inside * if tip { 1.0 } else { 0.7 };
                let y = uneven * if tip { -0.08 } else { 0.16 } * radius;
                let out = Vec3::new(c, 0.45, s);
                to.add(
                    center + Vec3::new(c * r, y, s * r),
                    LEAF,
                    out,
                    shade(f32::from(tip)),
                );
            }
            let under = to.add(
                center + Vec3::Y * (top - bottom) * 0.3,
                LEAF,
                Vec3::NEG_Y,
                0.0,
            );
            // Branches hang along the slope, in rings.
            let rings = if near { 3 } else { 1 };
            let slope = Vec2::new(radius, top - bottom);
            for ring in 0..rings {
                let along = if near { 0.93 - ring as f32 * 0.27 } else { 0.8 };
                let full = if near {
                    6.0 + self.leaves * 9.0
                } else {
                    3.0 + self.leaves * 3.0
                };
                let cards = if self.leaves > 0.05 {
                    (full * (0.4 + 0.6 * along)) as u32
                } else {
                    0
                };
                let size = (radius * if near { 0.36 } else { 0.5 })
                    .clamp(0.25, if near { 1.05 } else { 3.0 });
                for k in 0..cards {
                    let around = turn
                        + (k as f32 + ring as f32 * 0.5 + tier.between(-0.2, 0.2)) / cards as f32
                            * TAU;
                    let (s, c) = around.sin_cos();
                    let r = slope.x * along * tier.between(0.88, 1.06);
                    let y = slope.y * (1.0 - along) * 0.85 + size * 0.1;
                    let out = Vec3::new(c, 0.5 + 0.35 * (1.0 - along), s);
                    let tone = 0.34 + along * 0.16 + tier.between(-0.12, 0.12);
                    let picture = 4 + (tier.roll() * 4.0) as u32 % 4;
                    to.card(
                        center + Vec3::new(c * r, y, s * r),
                        size,
                        out,
                        tone,
                        picture,
                    );
                }
            }
            if i + 1 == self.clumps && self.leaves > 0.05 {
                // Around the bare tip.
                for k in 0..3 {
                    let at = center.lerp(self.spine(1.0), 0.55 + k as f32 * 0.17);
                    let size = (top - bottom) * (0.3 - k as f32 * 0.06);
                    to.card(at, size, Vec3::Y, 0.5, 4 + k);
                }
            }
            for k in 0..tips * 2 {
                let (a, b) = (ring + k, ring + (k + 1) % (tips * 2));
                to.indices.extend([apex, b, a]);
                if near || i == 0 {
                    to.indices.extend([under, a, b]);
                }
            }
        }
    }

    fn bare(&self, to: &mut Builder, detail: TreeDetail) {
        let near = detail == TreeDetail::Near;
        let first = self.trunk / self.height;
        let farthest = self.widest.max(1.0 - self.widest);
        for i in 0..self.clumps {
            let mut dice = Dice::new(self.seed, 300 + i);
            let part = (i as f32 + 0.5) / self.clumps as f32;
            let t = first + (0.95 - first) * part;
            let from = self.spine(t);
            let turn = i as f32 * 2.399_963 + dice.between(-0.5, 0.5) * self.roughness;
            let profile = 1.0 - ((part - self.widest) / farthest).powi(2) * 0.75;
            let length = self.width * 0.5 * profile * dice.between(1.0 - self.roughness * 0.6, 1.0);
            let out = Vec3::new(turn.cos(), 0.0, turn.sin());
            // Not above the top of the tree.
            let rise = (length * dice.between(0.4, 0.8)).min(self.height - from.y);
            let bend = from + out * length * 0.5 + Vec3::Y * rise * 0.4;
            let tip = from + out * length + Vec3::Y * rise;
            let thick = self.trunk_radius * (1.0 - 0.75 * t) * 0.55;
            let way = [(from, thick), (bend, thick * 0.6), (tip, thick * 0.12)];
            to.tube(&way, if near { 5 } else { 3 });
            if near {
                let twigs = 2 + (self.leaves * 4.0) as u32;
                for k in 0..twigs {
                    let at = bend.lerp(tip, k as f32 / twigs as f32);
                    let away = dice.direction() * 0.8 + out * 0.5 + Vec3::Y * 0.6;
                    let end = at + away.normalize_or(Vec3::Y) * length * dice.between(0.2, 0.4);
                    to.tube(&[(at, thick * 0.4), (end, thick * 0.08)], 3);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(mesh: &Mesh) -> (Vec<Vec3>, usize) {
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let points = positions.iter().map(|p| Vec3::from(*p)).collect();
        (points, mesh.indices().unwrap().len() / 3)
    }

    #[test]
    fn trees_are_as_large_as_asked() {
        for crown in Crown::ALL {
            let design = TreeDesign {
                crown,
                lean: 0.0,
                roughness: 0.2,
                ..default()
            };
            let (near, fine) = read(&design.mesh(TreeDetail::Near));
            let (middle, coarse) = read(&design.mesh(TreeDetail::Middle));
            assert!(
                fine > coarse * 2 && fine < 1800 && coarse < 500,
                "{crown:?}: {fine} {coarse}"
            );
            for points in [near, middle] {
                let top = points.iter().map(|p| p.y).fold(0.0, f32::max);
                let side = points.iter().map(|p| p.xz().length()).fold(0.0, f32::max);
                assert!((7.0..9.8).contains(&top), "{crown:?}: {top}");
                assert!((2.0..4.4).contains(&side), "{crown:?}: {side}");
            }
        }
    }

    #[test]
    fn any_setting_makes_a_tree() {
        for value in [0.0, -5.0, 1e9, f32::NAN] {
            for crown in Crown::ALL {
                let design = TreeDesign {
                    crown,
                    height: value,
                    trunk: value,
                    trunk_radius: value,
                    lean: value,
                    width: value,
                    widest: value,
                    clumps: 0,
                    clump_size: value,
                    roughness: value,
                    leaves: value,
                    seed: 0,
                };
                for detail in [TreeDetail::Near, TreeDetail::Middle] {
                    let (points, triangles) = read(&design.mesh(detail));
                    let finite = points.iter().all(|p| p.is_finite());
                    assert!(triangles > 0 && finite, "{crown:?} {value}");
                }
            }
        }
    }
}
