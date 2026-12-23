//! Meshes and material of the roads: asphalt, sidewalks, islands, signs, lamps and guard rails.
//! Bridges and tunnels are in structures.rs.

use std::f32::consts::TAU;

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};

use crate::{
    inspect::TriangleKey,
    material::StyleUniform,
    roads::{
        CURB, CenterLine, ISLAND_CURB, Mark, NodeKind, Place, RoadMap, RoadProfile, Side,
        Structure, Track, right_of,
    },
    structures,
};

const ROAD_SHADER: &str = "embedded://bevy_anime_terrain/shaders/road.wesl";

/// Mirrors `Road` in road.wesl.
#[derive(ShaderType, Clone, Debug, Default, PartialEq)]
pub(crate) struct RoadUniform {
    /// Half width, lane width, lanes, centre line.
    shape: Vec4,
    /// Edge lines, crosswalks, side of the traffic.
    options: Vec4,
    /// Space between the lamps, and how far from the middle their light falls.
    lamps: Vec4,
}

impl RoadUniform {
    fn new(profile: &RoadProfile, drive_on_left: bool) -> Self {
        let center = match profile.center_line {
            CenterLine::None => 0.0,
            CenterLine::Dashed => 1.0,
            CenterLine::Solid => 2.0,
            CenterLine::Double => 3.0,
        };
        Self {
            shape: Vec4::new(
                profile.half_width(),
                profile.lane_width.max(1.0),
                profile.lanes.max(1) as f32,
                center,
            ),
            options: Vec4::new(
                f32::from(profile.edge_lines),
                f32::from(profile.crosswalks),
                if drive_on_left { -1.0 } else { 1.0 },
                0.0,
            ),
            lamps: Vec4::new(
                profile.lamp_spacing,
                // As in `lamps`.
                profile.half_width() + if profile.sidewalk > 0.0 { 0.45 } else { 1.0 } - 1.9,
                0.0,
                0.0,
            ),
        }
    }
}

/// Material of the roads and of what stands along them.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[bind_group_data(TriangleKey)]
pub struct RoadMaterial {
    #[uniform(0)]
    pub(crate) style: StyleUniform,
    #[uniform(1)]
    pub(crate) road: RoadUniform,
    /// See [`TerrainArt`](crate::TerrainArt).
    #[texture(2)]
    #[sampler(3)]
    pub(crate) paint: Handle<Image>,
}

impl From<&RoadMaterial> for TriangleKey {
    fn from(material: &RoadMaterial) -> Self {
        Self::new(material.style.triangles())
    }
}

impl Material for RoadMaterial {
    fn vertex_shader() -> ShaderRef {
        ROAD_SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        ROAD_SHADER.into()
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        key.bind_group_data.specialize(descriptor);
        // Signs and curbs are thin sheets.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

pub(crate) struct RoadPart {
    pub road: RoadUniform,
    pub mesh: Mesh,
    /// Signs, lamps and guard rails, whose shadows show.
    pub stands: bool,
}

/// What a surface is made of. Same numbers in road.wesl.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Matter {
    /// UV: metres from the centre line and from the start; UV_B.x: metres to the end.
    Road = 0,
    /// UV.x: metres from the edge.
    Place = 1,
    /// UV: metres from the curb and along it.
    Sidewalk = 2,
    Curb = 3,
    Gravel = 4,
    Paint = 5,
    /// The front wall of a tunnel. UV: metres from its middle and above the road. The data
    /// are those of the opening: half its width, the height of its walls and the rise of its
    /// vault.
    Masonry = 6,
}

#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    pub p: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    pub to_end: f32,
    /// Depends on the matter, which is the last component.
    pub data: Vec4,
}

#[derive(Default)]
pub(crate) struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    ends: Vec<[f32; 2]>,
    data: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Builder {
    fn add(&mut self, v: Vertex) -> u32 {
        self.positions.push(v.p.to_array());
        self.normals.push(v.normal.to_array());
        self.uvs.push(v.uv.to_array());
        self.ends.push([v.to_end, 0.0]);
        self.data.push(v.data.to_array());
        self.positions.len() as u32 - 1
    }

    /// Sweeps a cross-section, made of separate segments: two vertices for each.
    pub(crate) fn sweep(&mut self, rows: &[Vec<Vertex>]) {
        let mut previous: Option<Vec<u32>> = None;
        for row in rows {
            let row: Vec<u32> = row.iter().map(|v| self.add(*v)).collect();
            if let Some(previous) = previous {
                for (a, b) in previous
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip(row.as_chunks::<2>().0)
                {
                    self.indices.extend([a[0], a[1], b[0], b[0], a[1], b[1]]);
                }
            }
            previous = Some(row);
        }
    }

    /// A flat convex shape of a single colour.
    pub(crate) fn fan(&mut self, points: &[Vec3], normal: Vec3, color: Vec3) {
        let data = color.extend(Matter::Paint as u32 as f32);
        self.flat(points, normal, data, |_| Vec2::ZERO);
    }

    /// A flat convex shape.
    pub(crate) fn flat(
        &mut self,
        points: &[Vec3],
        normal: Vec3,
        data: Vec4,
        uv: impl Fn(Vec3) -> Vec2,
    ) {
        let first = self.positions.len() as u32;
        for p in points {
            self.add(Vertex {
                p: *p,
                normal,
                uv: uv(*p),
                to_end: 0.0,
                data,
            });
        }
        for i in 2..points.len() as u32 {
            self.indices.extend([first, first + i - 1, first + i]);
        }
    }

    pub(crate) fn cuboid(&mut self, center: Vec3, axes: [Vec3; 3], color: Vec3) {
        for i in 0..3 {
            let (n, u, v) = (axes[i], axes[(i + 1) % 3], axes[(i + 2) % 3]);
            for n in [n, -n] {
                let c = center + n;
                self.fan(
                    &[c - u - v, c + u - v, c + u + v, c - u + v],
                    n.normalize(),
                    color,
                );
            }
        }
    }

    /// A vertical pole with six sides.
    fn pole(&mut self, foot: Vec3, height: f32, radius: Vec2, color: Vec3) {
        for i in 0..6 {
            let [a, b, middle] = [i as f32, i as f32 + 1.0, i as f32 + 0.5]
                .map(|i| Vec3::from_angle_y(i * TAU / 6.0));
            let top = foot + Vec3::Y * height;
            self.fan(
                &[
                    foot + a * radius.x,
                    foot + b * radius.x,
                    top + b * radius.y,
                    top + a * radius.y,
                ],
                middle,
                color,
            );
        }
    }

    fn build(self) -> Option<Mesh> {
        (!self.indices.is_empty()).then(|| {
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.ends)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.data)
            .with_inserted_indices(Indices::U32(self.indices))
        })
    }
}

trait FromAngle {
    fn from_angle_y(angle: f32) -> Vec3;
}

impl FromAngle for Vec3 {
    fn from_angle_y(angle: f32) -> Vec3 {
        Vec3::new(angle.cos(), 0.0, angle.sin())
    }
}

pub(crate) fn flat(v: Vec2) -> Vec3 {
    Vec3::new(v.x, 0.0, v.y)
}

pub(crate) fn at(p: Vec2, height: f32) -> Vec3 {
    Vec3::new(p.x, height, p.y)
}

pub(crate) fn rgb(r: u8, g: u8, b: u8) -> Vec3 {
    Color::srgb_u8(r, g, b).to_linear().to_vec3()
}

/// Cross-section of the curb, of the sidewalk or shoulder, and of the bank below.
fn side_section(edge: Vec3, out: Vec2, up: Vec3, side: Side, along: f32) -> [Vertex; 6] {
    let out = flat(out);
    let top = edge + Vec3::Y * side.height;
    let far = top + out * side.width;
    let (matter, face) = if side.paved {
        (Matter::Sidewalk, Matter::Curb)
    } else {
        (Matter::Gravel, Matter::Gravel)
    };
    let vertex = |p: Vec3, normal: Vec3, across: f32, matter: Matter| Vertex {
        p,
        normal,
        uv: Vec2::new(across, along),
        to_end: 0.0,
        data: Vec4::new(side.width, 0.0, 0.0, matter as u32 as f32),
    };
    [
        // Below the asphalt, so that no light shows through.
        vertex(edge - Vec3::Y * 0.02, -out, 0.0, face),
        vertex(top, -out, 0.0, face),
        vertex(top, up, 0.0, matter),
        vertex(far, up, side.width, matter),
        vertex(far, out, side.width, face),
        vertex(far + out * 0.15 - Vec3::Y * 0.9, out, side.width, face),
    ]
}

/// Knots of a road in one mesh, so that roads are culled piece by piece.
const PIECE: usize = 64;

pub(crate) fn road_parts(map: &RoadMap) -> Vec<RoadPart> {
    let mut parts = Vec::new();
    for track in &map.tracks {
        let road = RoadUniform::new(&track.profile, map.drive_on_left);
        let last = track.knots.len() - 1;
        for start in (0..last).step_by(PIECE) {
            let range = start..=(start + PIECE).min(last);
            let mut builder = Builder::default();
            ribbon(&mut builder, map, track, range.clone());
            let mesh = builder.build();
            parts.extend(mesh.map(|mesh| RoadPart {
                road: road.clone(),
                mesh,
                stands: false,
            }));
            let mut builder = Builder::default();
            lamps(&mut builder, map, track, range.clone());
            guard_rails(&mut builder, map, track, range.clone());
            for (end, knot) in [0, last].into_iter().enumerate() {
                if range.contains(&knot) && map.signs {
                    sign(&mut builder, map, track, end);
                }
            }
            let mesh = builder.build();
            parts.extend(mesh.map(|mesh| RoadPart {
                road: default(),
                mesh,
                stands: true,
            }));
        }
        // Bridges and tunnels cast their shadows.
        let mut builder = Builder::default();
        structures::structures(&mut builder, map, track);
        parts.extend(builder.build().map(|mesh| RoadPart {
            road: default(),
            mesh,
            stands: true,
        }));
    }
    let mut builder = Builder::default();
    for portal in &map.portals {
        structures::front_wall(&mut builder, portal);
    }
    parts.extend(builder.build().map(|mesh| RoadPart {
        road: default(),
        mesh,
        stands: true,
    }));
    for place in &map.places {
        let mut builder = Builder::default();
        pavement(&mut builder, map, place);
        let mesh = builder.build();
        parts.extend(mesh.map(|mesh| RoadPart {
            road: default(),
            mesh,
            stands: false,
        }));
    }
    parts
}

fn inside(map: &RoadMap, p: Vec2) -> bool {
    p.abs().cmple(map.size * 0.5).all()
}

fn ribbon(
    builder: &mut Builder,
    map: &RoadMap,
    track: &Track,
    range: std::ops::RangeInclusive<usize>,
) {
    let knots = &track.knots;
    let length = knots[knots.len() - 1].along;
    let (half, side) = (track.profile.half_width(), track.profile.side());
    let marks = track.marks.map(|mark| mark as u32 as f32);
    let row = |i: usize| -> Vec<Vertex> {
        let knot = &knots[i];
        let right = right_of(knot.direction);
        let (before, after) = (
            &knots[i.saturating_sub(1)],
            &knots[(i + 1).min(knots.len() - 1)],
        );
        let slope = (after.height - before.height) / (after.along - before.along);
        let up = (Vec3::Y - flat(knot.direction) * slope).normalize();
        let asphalt = [-half, half].map(|x| Vertex {
            p: at(knot.p + right * x, knot.height),
            normal: up,
            uv: Vec2::new(x, knot.along),
            to_end: length - knot.along,
            data: Vec4::new(marks[0], marks[1], 0.0, Matter::Road as u32 as f32),
        });
        let sides = [-right, right].map(|out| {
            side_section(
                at(knot.p + out * half, knot.height),
                out,
                up,
                side,
                knot.along,
            )
        });
        asphalt
            .into_iter()
            .chain(sides.into_iter().flatten())
            .collect()
    };
    // Roads may run past the border of the terrain, but are not drawn there.
    let mut rows = Vec::new();
    for i in range.clone() {
        if inside(map, knots[i].p) {
            rows.push(row(i));
            if i < *range.end() {
                continue;
            }
        }
        builder.sweep(&std::mem::take(&mut rows));
    }
    // Close the free ends.
    for (end, knot) in [0, knots.len() - 1].into_iter().enumerate() {
        if range.contains(&knot) && track.marks[end] == Mark::Nothing && inside(map, knots[knot].p)
        {
            let knot = &knots[knot];
            let out = if end == 0 {
                -knot.direction
            } else {
                knot.direction
            };
            let across = right_of(knot.direction) * (half + side.width);
            let points = [-across, across].map(|x| at(knot.p + x, knot.height));
            let down = Vec3::Y * 0.9;
            let corners = [points[0], points[1], points[1] - down, points[0] - down];
            builder.fan(&corners, flat(out), rgb(0x55, 0x52, 0x50));
        }
    }
}

/// The asphalt of a junction or a roundabout, its edges and its islands.
fn pavement(builder: &mut Builder, map: &RoadMap, place: &Place) {
    if !inside(map, place.center) {
        return;
    }
    let h = place.height;
    let vertex = |p: Vec2, from_edge: f32, line: f32| Vertex {
        p: at(p, h),
        normal: Vec3::Y,
        uv: Vec2::new(from_edge, 0.0),
        to_end: 0.0,
        data: Vec4::new(line, 0.0, 0.0, Matter::Place as u32 as f32),
    };
    // Wide enough for the painted edge.
    const BORDER: f32 = 0.8;
    // Slightly under the border of the island: their vertices do not match.
    let hole = if place.hole > 0.0 {
        place.hole + BORDER * 0.7
    } else {
        0.0
    };
    let toward_center = |p: Vec2| place.center + (p - place.center).normalize_or_zero() * hole;

    let mut rim = Vec::new();
    for corner in &place.corners {
        let (mut edge_rows, mut side_rows, mut along) = (vec![], vec![], 0.0);
        for (i, edge) in corner.iter().enumerate() {
            let inner = edge.p + edge.inward * BORDER;
            edge_rows.push(vec![
                vertex(edge.p, 0.0, edge.line),
                vertex(inner, BORDER, edge.line),
            ]);
            along += if i > 0 {
                edge.p.distance(corner[i - 1].p)
            } else {
                0.0
            };
            let section = side_section(at(edge.p, h), -edge.inward, Vec3::Y, edge.side, along);
            side_rows.push(section.to_vec());
            rim.push(inner);
        }
        builder.sweep(&edge_rows);
        builder.sweep(&side_rows);
    }
    // From the rim to the centre, or to the island. The mouths of the roads are cut in
    // small steps to follow the curve of the island.
    let mut rows = Vec::new();
    for (i, a) in rim.iter().enumerate() {
        let b = rim[(i + 1) % rim.len()];
        let steps = (a.distance(b) / 1.5).ceil().max(1.0) as u32;
        for k in 0..steps {
            let p = a.lerp(b, k as f32 / steps as f32);
            rows.push(vec![
                vertex(p, 9.0, 0.0),
                vertex(toward_center(p), 9.0, 0.0),
            ]);
        }
    }
    rows.extend(rows.first().cloned());
    builder.sweep(&rows);

    if place.hole > 0.0 {
        let steps = (place.hole * TAU / 0.8).ceil() as u32;
        let (mut edge_rows, mut curb_rows) = (vec![], vec![]);
        for i in 0..=steps {
            let angle = i as f32 / steps as f32 * TAU;
            let out = Vec2::from_angle(angle);
            let edge = place.center + out * place.hole;
            edge_rows.push(vec![
                vertex(edge, 0.0, 1.0),
                vertex(edge + out * BORDER, BORDER, 1.0),
            ]);
            let side = Side {
                width: ISLAND_CURB,
                height: CURB,
                paved: true,
            };
            let along = angle * place.hole;
            curb_rows.push(side_section(at(edge, h), -out, Vec3::Y, side, along).to_vec());
        }
        builder.sweep(&edge_rows);
        builder.sweep(&curb_rows);
    }
    if let NodeKind::Roundabout { radius } = place.kind {
        for arm in place.arms.iter().filter(|arm| arm.profile.lanes > 1) {
            splitter(builder, place, arm.direction, radius + 0.9);
        }
    }
}

/// The raised triangle that separates entry and exit of a roundabout.
fn splitter(builder: &mut Builder, place: &Place, direction: Vec2, from: f32) {
    let to = place.reach - 0.3;
    if to - from < 1.5 {
        return;
    }
    let right = right_of(direction);
    let low = |x: f32, along: f32| at(place.center + direction * along + right * x, place.height);
    let (wide, narrow) = (((to - from) * 0.22).min(1.1), 0.2);
    let outline = [
        low(-wide + 0.2, from),
        low(wide - 0.2, from),
        low(wide, from + 0.3),
        low(narrow, to),
        low(-narrow, to),
        low(-wide, from + 0.3),
    ];
    let vertex = |p: Vec3, normal: Vec3, matter: Matter| Vertex {
        p,
        normal,
        uv: Vec2::new(1.0, 0.5),
        to_end: 0.0,
        data: Vec4::new(1.0, 0.0, 0.0, matter as u32 as f32),
    };
    let up = Vec3::Y * CURB;
    let top: Vec<u32> = outline
        .iter()
        .map(|p| builder.add(vertex(*p + up, Vec3::Y, Matter::Sidewalk)))
        .collect();
    for i in 2..top.len() {
        builder.indices.extend([top[0], top[i - 1], top[i]]);
    }
    for (i, a) in outline.iter().enumerate() {
        let b = outline[(i + 1) % outline.len()];
        let normal = (b - a).cross(Vec3::Y).normalize();
        builder.sweep(&[
            vec![
                vertex(*a, normal, Matter::Curb),
                vertex(*a + up, normal, Matter::Curb),
            ],
            vec![
                vertex(b, normal, Matter::Curb),
                vertex(b + up, normal, Matter::Curb),
            ],
        ]);
    }
}

/// On the ground beside the road, at the height of the sidewalk or shoulder.
fn beside(track: &Track, knot: usize, right: f32, gap: f32) -> Vec3 {
    let knot = &track.knots[knot];
    let x = (track.profile.half_width() + gap) * right;
    at(
        knot.p + right_of(knot.direction) * x,
        knot.height + track.profile.side().height,
    )
}

fn lamps(
    builder: &mut Builder,
    map: &RoadMap,
    track: &Track,
    range: std::ops::RangeInclusive<usize>,
) {
    let spacing = track.profile.lamp_spacing;
    if spacing < 1.0 {
        return;
    }
    let length = track.knots[track.knots.len() - 1].along;
    let (metal, dark) = (rgb(0x4A, 0x52, 0x60), rgb(0x3A, 0x40, 0x4E));
    let number = |i: usize| (track.knots[i].along / spacing + 0.5) as u32;
    for i in range.skip(1) {
        let along = track.knots[i].along;
        // Clear of the junctions, and out of the tunnels.
        let tunnel = track
            .spans
            .iter()
            .any(|span| span.kind == Structure::Tunnel && span.from <= i && i <= span.to);
        if number(i) == number(i - 1) || along < 12.0 || length - along < 12.0 || tunnel {
            continue;
        }
        let right = if number(i) % 2 == 0 { 1.0 } else { -1.0 };
        // Behind the guard rail of a road without sidewalks.
        let gap = if track.profile.sidewalk > 0.0 {
            0.45
        } else {
            1.0
        };
        let foot = beside(track, i, right, gap) - Vec3::Y * 0.3;
        if !inside(map, foot.xz()) {
            continue;
        }
        let road = flat(right_of(track.knots[i].direction)) * -right;
        let forward = flat(track.knots[i].direction);
        builder.pole(foot, 1.1, Vec2::splat(0.12), dark);
        builder.pole(foot, 6.6, Vec2::new(0.085, 0.055), metal);
        let top = foot + Vec3::Y * 6.55;
        builder.cuboid(
            top + road * 0.85,
            [road * 0.9, Vec3::Y * 0.04, forward * 0.04],
            metal,
        );
        let head = top + road * 1.9;
        builder.cuboid(head, [road * 0.42, Vec3::Y * 0.06, forward * 0.14], dark);
        builder.cuboid(
            head - Vec3::Y * 0.07,
            [road * 0.36, Vec3::Y * 0.02, forward * 0.1],
            rgb(0xFF, 0xF0, 0xC4),
        );
    }
}

/// Corrugated steel beams on posts. They go down into the ground at their ends.
fn guard_rails(
    builder: &mut Builder,
    map: &RoadMap,
    track: &Track,
    range: std::ops::RangeInclusive<usize>,
) {
    /// Height of each fold, and how far it comes towards the road.
    const FOLDS: [Vec2; 7] = [
        Vec2::new(0.80, 0.0),
        Vec2::new(0.74, 0.09),
        Vec2::new(0.67, 0.09),
        Vec2::new(0.61, 0.02),
        Vec2::new(0.55, 0.09),
        Vec2::new(0.48, 0.09),
        Vec2::new(0.42, 0.0),
    ];
    const POSTS: f32 = 4.0;
    let (steel, post) = (rgb(0xC9, 0xCE, 0xD4), rgb(0x7C, 0x84, 0x8E));
    let gap = track.profile.rail_gap();
    let number = |i: usize| (track.knots[i].along / POSTS) as u32;
    for (s, sign) in [-1.0, 1.0].into_iter().enumerate() {
        let mut rows = Vec::new();
        for i in range.clone() {
            let foot = beside(track, i, sign, gap);
            let rail = track.rails[i][s].filter(|_| inside(map, foot.xz()));
            if let Some(to_end) = rail {
                let road = flat(right_of(track.knots[i].direction)) * -sign;
                let sunk = 0.85 * (1.0 - (to_end / 4.0).min(1.0)).powi(2);
                let point = |fold: Vec2| foot + Vec3::Y * (fold.x - sunk) + road * fold.y;
                let row = FOLDS.windows(2).flat_map(|fold| {
                    let [a, b] = [fold[0], fold[1]];
                    // Across the fold, towards the road.
                    let normal = (road * (a.x - b.x) + Vec3::Y * (b.y - a.y)).normalize();
                    [a, b].map(|fold| Vertex {
                        p: point(fold),
                        normal,
                        uv: Vec2::ZERO,
                        to_end: 0.0,
                        data: steel.extend(Matter::Paint as u32 as f32),
                    })
                });
                rows.push(row.collect());
                // The first knot of a piece is the last one of the piece before.
                if i > *range.start() && number(i) != number(i - 1) && to_end > 2.0 {
                    let forward = flat(track.knots[i].direction);
                    let center = foot - road * 0.07 + Vec3::Y * 0.14;
                    builder.cuboid(center, [road * 0.06, Vec3::Y * 0.62, forward * 0.05], post);
                }
            }
            if rail.is_none() || i == *range.end() {
                builder.sweep(&std::mem::take(&mut rows));
            }
        }
    }
}

/// Rows of the letters of STOP, three pixels wide.
const LETTERS: [[u8; 5]; 4] = [
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b010, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b100, 0b100],
];

/// The sign seen by those who arrive at an end of the road.
fn sign(builder: &mut Builder, map: &RoadMap, track: &Track, end: usize) {
    let mark = track.marks[end];
    if !matches!(mark, Mark::Stop | Mark::Yield) {
        return;
    }
    let length = track.knots[track.knots.len() - 1].along;
    // Just before the line, which is further back when there is a crosswalk.
    let back = if track.profile.crosswalks { 6.5 } else { 1.8 };
    let along = if end == 0 { back } else { length - back };
    let Some(i) = track.knots.iter().position(|knot| knot.along >= along) else {
        return;
    };
    let heading = track.knots[i].direction * if end == 0 { -1.0 } else { 1.0 };
    let side = if map.drive_on_left { -1.0 } else { 1.0 };
    let gap = if track.profile.sidewalk > 0.0 {
        0.5
    } else {
        1.3
    };
    let foot = beside(track, i, if end == 0 { -side } else { side }, gap) - Vec3::Y * 0.5;
    if !inside(map, foot.xz()) {
        return;
    }
    let (grey, white, red) = (
        rgb(0x9A, 0xA0, 0xA8),
        rgb(0xF6, 0xF4, 0xEE),
        rgb(0xD2, 0x20, 0x28),
    );
    builder.pole(foot, 3.2, Vec2::splat(0.045), grey);

    let (toward, across) = (flat(-heading), flat(right_of(heading)));
    let center = foot + Vec3::Y * 2.95 + toward * 0.06;
    let mut plate = |sides: u32, radius: f32, turn: f32, layer: f32, color: Vec3, normal: Vec3| {
        let points: Vec<_> = (0..sides)
            .map(|i| {
                let (y, x) = ((i as f32 + turn) / sides as f32 * TAU).sin_cos();
                center + (across * x + Vec3::Y * y) * radius + toward * layer * 0.012
            })
            .collect();
        builder.fan(&points, normal, color);
    };
    if mark == Mark::Stop {
        plate(8, 0.46, 0.5, 0.0, grey, -toward);
        plate(8, 0.46, 0.5, 1.0, white, toward);
        plate(8, 0.415, 0.5, 2.0, red, toward);
        let pixel = 0.042;
        for (n, letter) in LETTERS.iter().enumerate() {
            for (row, bits) in letter.iter().enumerate() {
                for column in (0..3).filter(|column| bits >> (2 - column) & 1 == 1) {
                    let x = (n as f32 * 4.0 + column as f32 - 7.0) * pixel;
                    let y = (2.0 - row as f32) * pixel * 1.25;
                    let middle = center + across * x + Vec3::Y * y + toward * 0.036;
                    let (a, b) = (across * pixel * 0.52, Vec3::Y * pixel * 0.65);
                    let points = [
                        middle - a - b,
                        middle + a - b,
                        middle + a + b,
                        middle - a + b,
                    ];
                    builder.fan(&points, toward, white);
                }
            }
        }
    } else {
        // Pointing down.
        plate(3, 0.56, 2.25, 0.0, grey, -toward);
        plate(3, 0.56, 2.25, 1.0, red, toward);
        plate(3, 0.33, 2.25, 2.0, white, toward);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meshes_are_sound() {
        let map = crate::roads::tests::town();
        let parts = road_parts(&map);
        assert!(parts.iter().any(|part| part.stands));
        for part in parts {
            let vertices = part.mesh.count_vertices();
            assert!(part.mesh.indices().unwrap().iter().all(|i| i < vertices));
            for name in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL] {
                let values = part.mesh.attribute(name).unwrap().as_float3().unwrap();
                assert!(values.iter().flatten().all(|v| v.is_finite()));
            }
        }
    }
}
