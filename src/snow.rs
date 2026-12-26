//! What moves in the snow leaves its mark: footprints, furrows, craters, and the powder
//! which flies out of them.
//!
//! The marks are kept in chunks, wherever they are on the terrain. The ground reads those
//! around the camera in a texture, which wraps around as the camera goes.

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::NotShadowCaster,
    math::URect,
    mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    platform::collections::{HashMap, HashSet},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
        TextureDimension, TextureFormat,
    },
    shader::ShaderRef,
};

use crate::{
    AnimeTerrainStyle, GroundMaterial, TerrainData, TerrainView,
    data::smoothstep,
    generate::TerrainAssets,
    material::StyleUniform,
    noise,
    plants::{Cameras, local_cameras},
    upload::{MapUpdate, MapUpdates},
};

const POWDER_SHADER: &str = "embedded://bevy_anime_terrain/shaders/powder.wesl";

/// Side of a texel of the marks, in metres.
const TEXEL: f32 = 0.04;
/// Texels on the side of a chunk, then chunks on the side of the texture.
const SIDE: u32 = 64;
const WINDOW: i32 = 32;
/// Width of what the texture shows, in metres. Same numbers in ground.wesl, for these three.
const SPAN: f32 = TEXEL * SIDE as f32 * WINDOW as f32;
/// Deepest mark, and highest snow thrown up around one, in metres.
const DEEPEST: f32 = 0.6;
const HIGHEST: f32 = 0.3;
/// Most chunks kept, 8 KB each: the oldest ones are smoothed out.
const MOST: usize = 2048;
/// Seconds of the heaviest snowfall to fill the deepest mark.
const FILLED: f32 = 240.0;
/// Levels, out of 255, which each fall of snow takes at once.
const FLAKES: u8 = 4;
/// The snow on what is not a snowfield is only this deep, in metres.
const DUSTING: f32 = 0.12;
/// Bits of powder in the air at the same time.
const POWDER: usize = 768;
/// The longest any of them lives, in seconds. See powder.wesl.
const LIFE: f32 = 1.4;

/// The marks in the snow of a terrain, added next to its [`TerrainData`]. [`SnowTracker`]
/// leaves some by itself; the methods here are for the rest: a snowball, an explosion, a
/// shovel. Points are local to the terrain, in metres.
///
/// They only show where there is snow: see [`TerrainData::snow_at`] and
/// [`AnimeTerrainStyle::snow_cover`]. Falling snow fills them.
#[derive(Component, Default)]
pub struct SnowTracks {
    chunks: HashMap<IVec2, Chunk>,
    /// Chunks changed since they were last sent.
    dirty: HashSet<IVec2>,
    /// Counts the marks, to know the oldest chunks.
    age: u64,
    /// What the texture shows, once there is one.
    shown: Option<Shown>,
    puffs: Vec<Puff>,
    powder: Option<Powder>,
    /// Snow fallen since it last filled the marks, in levels, and how many times it did.
    fallen: f32,
    falls: i32,
}

struct Chunk {
    /// How deep, then how high the snow thrown up is: shares of `DEEPEST` and `HIGHEST`.
    texels: Vec<[u8; 2]>,
    age: u64,
}

struct Shown {
    image: Handle<Image>,
    /// First chunk of the window.
    first: IVec2,
    /// What each place of the texture holds, if not flat snow.
    held: Vec<Option<IVec2>>,
}

struct Puff {
    at: Vec3,
    velocity: Vec3,
    amount: f32,
}

struct Powder {
    entity: Entity,
    mesh: Handle<Mesh>,
    material: Handle<PowderMaterial>,
    bits: Vec<Bit>,
    next: usize,
    /// When the last one was thrown, in seconds of the app.
    last: f32,
}

#[derive(Clone, Copy)]
struct Bit {
    at: Vec3,
    velocity: Vec3,
    birth: f32,
    size: f32,
}

impl SnowTracks {
    /// A round mark, `radius` and `depth` in metres.
    pub fn press(&mut self, center: Vec2, radius: f32, depth: f32) {
        self.drag(center, center, radius * 2.0, depth);
    }

    /// A furrow from one point to another, with round ends. A footprint is a short one.
    pub fn drag(&mut self, from: Vec2, to: Vec2, width: f32, depth: f32) {
        let depth = depth.clamp(0.0, DEEPEST);
        let radius = width * 0.5;
        if !(depth > 0.0 && radius > 0.0 && radius < 50.0 && from.distance(to) < 200.0) {
            return;
        }
        let wall = (depth * 0.5).clamp(0.03, 0.14).min(radius);
        let rim = (depth * 1.1).clamp(0.06, 0.32);
        let axis = to - from;
        let area = Rect::from_corners(from, to).inflate(radius + rim + 0.05);
        self.stamp(area, |p| {
            let along = (p - from).dot(axis) / axis.length_squared().max(1e-6);
            // Powder never breaks along a clean line.
            let outside = p.distance(from + axis * along.clamp(0.0, 1.0)) - radius
                + noise(p / 0.13, 71) * 0.018;
            let inside = 1.0 - smoothstep(-wall, 0.0, outside);
            let lumps = 0.65 + 0.35 * noise(p / 0.24, 72);
            let thrown =
                smoothstep(-wall * 0.5, 0.0, outside) * (1.0 - smoothstep(0.0, rim, outside));
            [depth * inside, depth * 0.45 * thrown * lumps]
        });
    }

    /// Powder flying from a point: `velocity` in metres per second, `amount` from 0 to 1.
    pub fn puff(&mut self, at: Vec3, velocity: Vec3, amount: f32) {
        if amount > 0.0 && at.is_finite() && velocity.is_finite() && self.puffs.len() < 256 {
            let amount = amount.min(1.0);
            self.puffs.push(Puff {
                at,
                velocity,
                amount,
            });
        }
    }

    /// How deep the snow is pressed there, in metres. A character who sinks in it can be
    /// lowered by as much.
    pub fn depth_at(&self, p: Vec2) -> f32 {
        let texel = (p / TEXEL).floor().as_ivec2();
        let side = IVec2::splat(SIDE as i32);
        let chunk = self.chunks.get(&texel.div_euclid(side));
        chunk.map_or(0.0, |chunk| {
            let [deep, _] = chunk.texels[index(texel.rem_euclid(side))];
            f32::from(deep) / 255.0 * DEEPEST
        })
    }

    /// Smooths everything out.
    pub fn clear(&mut self) {
        self.dirty.extend(self.chunks.drain().map(|(at, _)| at));
    }

    /// `mark` gives, for each point, how deep it is and how much snow is thrown there.
    fn stamp(&mut self, area: Rect, mark: impl Fn(Vec2) -> [f32; 2]) {
        if !area.min.is_finite() || !area.max.is_finite() || area.min.abs().max_element() > 1e6 {
            return;
        }
        self.age += 1;
        let first = (area.min / TEXEL).floor().as_ivec2();
        let last = (area.max / TEXEL).ceil().as_ivec2();
        let side = IVec2::splat(SIDE as i32);
        let (low, high) = (first.div_euclid(side), last.div_euclid(side));
        for at in (low.y..=high.y).flat_map(|y| (low.x..=high.x).map(move |x| IVec2::new(x, y))) {
            let chunk = self.chunks.entry(at).or_insert_with(|| Chunk {
                texels: vec![[0; 2]; (SIDE * SIDE) as usize],
                age: 0,
            });
            chunk.age = self.age;
            self.dirty.insert(at);
            let origin = at * side;
            let (from, to) = (
                (first - origin).max(IVec2::ZERO),
                (last - origin).min(side - 1),
            );
            for y in from.y..=to.y {
                for x in from.x..=to.x {
                    let texel = IVec2::new(x, y);
                    let [deep, thrown] = mark(((origin + texel).as_vec2() + 0.5) * TEXEL);
                    let level = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    let old = &mut chunk.texels[index(texel)];
                    let deep = level(deep / DEEPEST);
                    // What was thrown up there is pressed down.
                    if deep > 6 {
                        old[1] = 0;
                    }
                    old[0] = old[0].max(deep);
                    if old[0] <= 6 {
                        old[1] = old[1].max(level(thrown / HIGHEST));
                    }
                }
            }
        }
        while self.chunks.len() > MOST {
            let oldest = self.chunks.iter().min_by_key(|(_, chunk)| chunk.age);
            let Some(at) = oldest.map(|(at, _)| *at) else {
                break;
            };
            self.chunks.remove(&at);
            self.dirty.insert(at);
        }
    }

    /// Snow falls in the marks: `amount` as [`AnimeTerrainStyle::snowfall`].
    fn fill(&mut self, amount: f32, seconds: f32) {
        if self.chunks.is_empty() {
            return;
        }
        // One chunk out of eight at a time.
        const TURNS: i32 = 8;
        self.fallen += amount.clamp(0.0, 1.0) * seconds * 255.0 / FILLED * TURNS as f32;
        while self.fallen >= f32::from(FLAKES) {
            self.fallen -= f32::from(FLAKES);
            self.falls = (self.falls + 1) % TURNS;
            let (turn, dirty) = (self.falls, &mut self.dirty);
            self.chunks.retain(|at, chunk| {
                if (at.x + at.y * 3).rem_euclid(TURNS) != turn {
                    return true;
                }
                dirty.insert(*at);
                let mut left = 0;
                for level in chunk.texels.iter_mut().flatten() {
                    *level = level.saturating_sub(FLAKES);
                    left = left.max(*level);
                }
                left > 0
            });
        }
    }

    /// Sends what changed around a point, or came around it.
    fn show(&mut self, eye: Vec2, images: &mut Assets<Image>, updates: &mut MapUpdates) {
        if self.shown.is_none() {
            if self.chunks.is_empty() {
                return;
            }
            self.shown = Some(Shown {
                image: images.add(blank()),
                first: IVec2::MAX,
                held: vec![None; (WINDOW * WINDOW) as usize],
            });
        }
        let Some(shown) = &mut self.shown else {
            return;
        };
        let first = first_chunk(eye);
        if first != shown.first || !self.dirty.is_empty() {
            shown.first = first;
            for at in (0..WINDOW * WINDOW).map(|i| first + IVec2::new(i % WINDOW, i / WINDOW)) {
                let place = at.rem_euclid(IVec2::splat(WINDOW));
                let held = &mut shown.held[(place.y * WINDOW + place.x) as usize];
                let chunk = self.chunks.get(&at);
                let wanted = chunk.map(|_| at);
                if *held == wanted && !(chunk.is_some() && self.dirty.contains(&at)) {
                    continue;
                }
                *held = wanted;
                let min = place.as_uvec2() * SIDE;
                updates.0.push(MapUpdate {
                    image: shown.image.id(),
                    rect: URect {
                        min,
                        max: min + SIDE,
                    },
                    pixels: chunk.map_or_else(
                        || vec![0; (SIDE * SIDE * 2) as usize],
                        |chunk| chunk.texels.as_flattened().to_vec(),
                    ),
                    age: 0,
                });
            }
        }
        self.dirty.clear();
    }

    /// For the ground: the middle of the window, how far it shows, then 1 if there is one.
    fn window(&self) -> Vec4 {
        self.shown.as_ref().map_or(Vec4::ZERO, |shown| {
            let middle = (shown.first + WINDOW / 2).as_vec2() * SIDE as f32 * TEXEL;
            // The middle only moves by whole chunks.
            middle
                .extend(SPAN * (0.5 - 1.0 / WINDOW as f32))
                .extend(1.0)
        })
    }
}

fn index(texel: IVec2) -> usize {
    (texel.y * SIDE as i32 + texel.x) as usize
}

fn first_chunk(eye: Vec2) -> IVec2 {
    (eye / (SIDE as f32 * TEXEL)).round().as_ivec2() - WINDOW / 2
}

fn blank() -> Image {
    let side = SIDE * WINDOW as u32;
    let mut image = Image::new_fill(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 2],
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// On whatever moves over a terrain: leaves its mark in the snow as it goes, and throws
/// powder when it runs or lands. Nothing happens where there is no snow.
#[derive(Component, Clone, Debug, PartialEq)]
#[require(Way)]
pub struct SnowTracker {
    pub track: SnowTrack,
    /// How deep it sinks, in metres.
    pub depth: f32,
    /// How much powder it throws: 0 for none, 1 as usual.
    pub powder: f32,
    /// How high its origin is when it touches the ground: 0 for the feet of a character,
    /// the radius of a ball.
    pub height: f32,
}

/// The mark something leaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SnowTrack {
    /// The prints of two feet, in metres.
    Steps {
        /// From one foot to the other, when walking. Longer when running.
        stride: f32,
        /// Length, then width of a print.
        foot: Vec2,
        /// From one foot to the other, sideways.
        apart: f32,
    },
    /// A furrow this wide: a ball, a ski, a wheel, something dragged.
    Furrow { width: f32 },
}

/// Where a tracker is on its way.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct Way {
    /// Where it was, local to the terrain.
    last: Option<Vec3>,
    /// Where the last mark is.
    mark: Vec2,
    walked: f32,
    left: bool,
    in_the_air: bool,
    /// How fast it falls.
    falling: f32,
}

impl SnowTracker {
    /// Someone on foot, whose origin is at their feet.
    pub fn steps() -> Self {
        Self::new(
            SnowTrack::Steps {
                stride: 0.75,
                foot: Vec2::new(0.42, 0.2),
                apart: 0.26,
            },
            0.2,
        )
    }

    /// Something that rolls or slides, `width` metres wide.
    pub fn furrow(width: f32) -> Self {
        Self::new(SnowTrack::Furrow { width }, (width * 0.35).clamp(0.06, 0.4))
    }

    fn new(track: SnowTrack, depth: f32) -> Self {
        Self {
            track,
            depth,
            powder: 1.0,
            height: 0.0,
        }
    }

    /// Moves to `p`, local to the terrain. `snow`: how deep it may be at a point.
    fn go(
        &self,
        way: &mut Way,
        p: Vec3,
        ground: f32,
        seconds: f32,
        snow: impl Fn(Vec2) -> f32,
        tracks: &mut SnowTracks,
    ) {
        let feet = p - Vec3::Y * self.height;
        let touching = feet.y - ground < 0.1;
        let Some(last) = way.last.replace(p) else {
            (way.mark, way.in_the_air) = (p.xz(), !touching);
            return;
        };
        let moved = p - last;
        // It was put somewhere else.
        if moved.length() > 5.0 || seconds <= 0.0 {
            if moved.length() > 5.0 {
                (way.mark, way.walked) = (p.xz(), 0.0);
            }
            return;
        }
        if !touching {
            way.in_the_air = true;
            way.falling = -moved.y / seconds;
            return;
        }
        let depth = self.depth.min(snow(p.xz()));
        let on_ground = p.with_y(ground);
        let speed = moved.xz().length() / seconds;
        let ahead = moved.xz().normalize_or_zero();
        let forward = Vec3::new(ahead.x, 0.0, ahead.y);
        if std::mem::take(&mut way.in_the_air) {
            (way.mark, way.walked) = (p.xz(), 0.0);
            // From about 20 cm, up to three metres.
            let force = smoothstep(1.5, 8.0, way.falling);
            if depth > 0.0 && force > 0.0 {
                let wide = match self.track {
                    SnowTrack::Steps { foot, .. } => foot.x * 0.8,
                    SnowTrack::Furrow { width } => width * 0.55,
                };
                tracks.press(
                    p.xz(),
                    wide * (1.0 + force * 0.5),
                    depth * (1.0 + force * 0.6),
                );
                let up = Vec3::Y * (1.2 + force * 1.6);
                tracks.puff(
                    on_ground,
                    up + forward * speed * 0.2,
                    self.powder * (0.3 + force * 0.7),
                );
            }
        }
        way.walked += moved.xz().length();
        let running = smoothstep(3.0, 8.0, speed);
        match self.track {
            SnowTrack::Steps {
                stride,
                foot,
                apart,
            } => {
                if way.walked < stride.max(0.1) * (1.0 + running * 0.7) {
                    return;
                }
                way.walked = 0.0;
                way.left = !way.left;
                let side = if way.left { -0.5 } else { 0.5 };
                let at = p.xz() + Vec2::new(-ahead.y, ahead.x) * apart * side;
                let depth = self.depth.min(snow(at));
                if depth <= 0.0 {
                    return;
                }
                let half = ahead * (foot.x - foot.y).max(0.0) * 0.5;
                tracks.drag(at - half, at + half, foot.y, depth * (1.0 + running * 0.25));
                // Feet throw the powder ahead.
                let kick = forward * speed * 0.35 + Vec3::Y * (0.5 + speed * 0.12);
                tracks.puff(
                    Vec3::new(at.x, ground, at.y),
                    kick,
                    self.powder * (0.06 + running * 0.34),
                );
            }
            SnowTrack::Furrow { width } => {
                if way.mark.distance(p.xz()) < (width * 0.15).max(TEXEL) {
                    return;
                }
                let from = std::mem::replace(&mut way.mark, p.xz());
                if depth <= 0.0 {
                    return;
                }
                tracks.drag(from, p.xz(), width, depth);
                if way.walked > 0.35 {
                    way.walked = 0.0;
                    let up = Vec3::Y * (0.4 + speed * 0.15);
                    let amount = smoothstep(1.0, 9.0, speed) * width.clamp(0.2, 1.0) * 0.5;
                    tracks.puff(on_ground, forward * speed * 0.3 + up, self.powder * amount);
                }
            }
        }
    }
}

/// Runs once the transforms are known.
pub(crate) fn leave_tracks(
    time: Res<Time>,
    mut trackers: Query<(&GlobalTransform, &SnowTracker, &mut Way)>,
    mut terrains: Query<(
        &TerrainData,
        &AnimeTerrainStyle,
        &GlobalTransform,
        &mut SnowTracks,
    )>,
) {
    for (data, style, place, mut tracks) in &mut terrains {
        let to_local = place.affine().inverse();
        let snow = |p: Vec2| {
            if data.snow_at(p) > 0.4 {
                DEEPEST
            } else if style.snow_cover > 0.45 && data.contains(p) && !data.is_water(p) {
                DUSTING
            } else {
                0.0
            }
        };
        for (at, tracker, mut way) in &mut trackers {
            let p = to_local.transform_point3(at.translation());
            if data.contains(p.xz()) {
                let ground = data.height_at(p.xz());
                tracker.go(&mut way, p, ground, time.delta_secs(), snow, &mut tracks);
            }
        }
    }
}

/// Gives the ground what it shows of the marks.
pub(crate) fn show_tracks(
    time: Res<Time>,
    cameras: Cameras,
    mut terrains: Query<(
        &TerrainAssets,
        &AnimeTerrainStyle,
        &GlobalTransform,
        &mut SnowTracks,
    )>,
    mut images: ResMut<Assets<Image>>,
    mut updates: ResMut<MapUpdates>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
) {
    for (assets, style, place, mut tracks) in &mut terrains {
        let tracks = &mut *tracks;
        tracks.fill(style.snowfall, time.delta_secs());
        let eyes = local_cameras(&cameras, place);
        let Some(eye) = eyes.first() else {
            continue;
        };
        tracks.show(eye.xz(), &mut images, &mut updates);
        let window = tracks.window();
        let image = tracks.shown.as_ref().map(|shown| shown.image.clone());
        for ground in assets.grounds() {
            let known = grounds.get(ground);
            if known.is_some_and(|known| known.window != window || known.tracks != image)
                && let Some(mut material) = grounds.get_mut(ground)
            {
                (material.window, material.tracks) = (window, image.clone());
            }
        }
    }
}

/// Mirrors nothing but the style: the bits of powder are in their mesh.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(crate) struct PowderMaterial {
    #[uniform(0)]
    style: StyleUniform,
}

impl Material for PowderMaterial {
    fn vertex_shader() -> ShaderRef {
        POWDER_SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        POWDER_SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Throws the powder. The shader then moves it: nothing is sent until there is more.
pub(crate) fn blow_powder(
    mut commands: Commands,
    time: Res<Time>,
    view: Res<TerrainView>,
    mut terrains: Query<(
        Entity,
        &TerrainData,
        Ref<AnimeTerrainStyle>,
        &mut SnowTracks,
    )>,
    mut shown: Query<&mut Visibility>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<PowderMaterial>>,
) {
    let now = time.elapsed_secs();
    for (terrain, data, style, mut tracks) in &mut terrains {
        let tracks = &mut *tracks;
        let puffs = std::mem::take(&mut tracks.puffs);
        if puffs.is_empty() {
            // They would come back when the clock of the shaders starts again.
            if let Some(powder) = &tracks.powder
                && now - powder.last > LIFE
                && let Ok(mut visibility) = shown.get_mut(powder.entity)
            {
                visibility.set_if_neq(Visibility::Hidden);
            }
            continue;
        }
        let powder = tracks.powder.get_or_insert_with(|| {
            let bit = Bit {
                at: Vec3::ZERO,
                velocity: Vec3::ZERO,
                birth: -1e6,
                size: 0.0,
            };
            let mesh = meshes.add(powder_mesh(&[]));
            let material = materials.add(PowderMaterial {
                style: StyleUniform::new(&style, data, *view),
            });
            let entity = commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    NoFrustumCulling,
                    NotShadowCaster,
                    ChildOf(terrain),
                ))
                .id();
            Powder {
                entity,
                mesh,
                material,
                bits: vec![bit; POWDER],
                next: 0,
                last: now,
            }
        });
        if now - powder.last > LIFE {
            powder.bits.iter_mut().for_each(|bit| bit.birth = -1e6);
            if let Some(mut material) = materials.get_mut(&powder.material) {
                material.style = StyleUniform::new(&style, data, *view);
            }
        }
        if let Ok(mut visibility) = shown.get_mut(powder.entity) {
            visibility.set_if_neq(Visibility::Inherited);
        }
        powder.last = now;
        for puff in puffs {
            let count = (puff.amount * 46.0).ceil() as usize;
            for _ in 0..count {
                let n = powder.next as f32;
                let random = |seed| noise(Vec2::new(n * 7.31 + 0.5, now * 13.7 % 512.0), seed);
                let around = Vec3::new(random(81), random(82).abs(), random(83));
                let push = 0.9 + puff.amount * 2.2;
                let place = powder.next;
                powder.bits[place] = Bit {
                    at: puff.at + around * (0.08 + puff.amount * 0.2),
                    velocity: puff.velocity * (0.75 + 0.5 * random(84)) + around * push,
                    birth: time.elapsed_secs_wrapped(),
                    size: (0.06 + 0.13 * puff.amount) * (1.0 + 0.6 * random(85)),
                };
                powder.next = (place + 1) % POWDER;
            }
        }
        if let Some(mut mesh) = meshes.get_mut(&powder.mesh) {
            *mesh = powder_mesh(&powder.bits);
        }
    }
}

/// A quad for each bit: where it starts, how fast (as a normal), its corners, then when it
/// was thrown and its size.
fn powder_mesh(bits: &[Bit]) -> Mesh {
    let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]];
    let each = |f: &dyn Fn(&Bit) -> [f32; 3]| -> Vec<[f32; 3]> {
        bits.iter().flat_map(|bit| [f(bit); 4]).collect()
    };
    let lives: Vec<_> = bits.iter().flat_map(|b| [[b.birth, b.size]; 4]).collect();
    let indices = (0..bits.len() as u32).flat_map(|i| [0, 1, 2, 0, 2, 3].map(|k| i * 4 + k));
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, each(&|bit| bit.at.to_array()))
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, each(&|bit| bit.velocity.to_array()))
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners.repeat(bits.len()))
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, lives)
    .with_inserted_indices(Indices::U32(indices.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_deep_inside_and_raised_around() {
        let mut tracks = SnowTracks::default();
        // Across chunks, on both sides of zero.
        tracks.drag(Vec2::new(-3.0, 0.0), Vec2::new(3.0, 0.0), 0.6, 0.2);
        for x in [-3.0, -0.01, 0.01, 2.6] {
            assert!(
                (tracks.depth_at(Vec2::new(x, 0.0)) - 0.2).abs() < 0.01,
                "{x}"
            );
        }
        assert_eq!(tracks.depth_at(Vec2::new(0.0, 0.5)), 0.0);
        assert_eq!(tracks.depth_at(Vec2::new(500.0, 0.0)), 0.0);
        let raised = |tracks: &SnowTracks| {
            let texels = tracks.chunks.values().flat_map(|chunk| &chunk.texels);
            texels.filter(|[_, thrown]| *thrown > 20).count()
        };
        assert!(raised(&tracks) > 100);
        // Going over it again digs nothing more.
        let before = raised(&tracks);
        tracks.drag(Vec2::new(-3.0, 0.0), Vec2::new(3.0, 0.0), 0.6, 0.1);
        assert!((tracks.depth_at(Vec2::ZERO) - 0.2).abs() < 0.01);
        assert!(raised(&tracks).abs_diff(before) < before / 50);
        tracks.clear();
        assert_eq!(tracks.depth_at(Vec2::ZERO), 0.0);
    }

    #[test]
    fn absurd_marks_are_ignored() {
        let mut tracks = SnowTracks::default();
        tracks.press(Vec2::NAN, 1.0, 0.2);
        tracks.press(Vec2::ZERO, f32::INFINITY, 0.2);
        tracks.press(Vec2::splat(1e12), 1.0, 0.2);
        tracks.press(Vec2::ZERO, 1.0, -1.0);
        tracks.puff(Vec3::NAN, Vec3::ZERO, 1.0);
        assert!(tracks.chunks.is_empty() && tracks.puffs.is_empty());
    }

    #[test]
    fn falling_snow_fills_the_marks() {
        let mut tracks = SnowTracks::default();
        tracks.press(Vec2::ZERO, 0.5, DEEPEST);
        for _ in 0..120 {
            tracks.fill(1.0, 1.0);
        }
        let half = tracks.depth_at(Vec2::ZERO) / DEEPEST;
        assert!((half - 0.5).abs() < 0.05, "{half}");
        for _ in 0..130 {
            tracks.fill(1.0, 1.0);
        }
        assert!(tracks.chunks.is_empty());
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut tracks = SnowTracks::default();
        for i in 0..MOST + 50 {
            tracks.press(Vec2::new(i as f32 * 2.56 + 1.28, 1.28), 0.2, 0.2);
        }
        assert_eq!(tracks.chunks.len(), MOST);
        assert_eq!(tracks.depth_at(Vec2::splat(1.28)), 0.0);
    }

    /// What is sent, put together, is what is around the camera, wherever it went.
    #[test]
    fn the_texture_follows_the_camera() {
        let mut tracks = SnowTracks::default();
        let (mut images, mut updates) = (Assets::<Image>::default(), MapUpdates::default());
        tracks.show(Vec2::ZERO, &mut images, &mut updates);
        assert!(images.is_empty(), "nothing to show");
        let side = SIDE as usize * WINDOW as usize;
        let mut texture = vec![[0u8; 2]; side * side];
        for eye in [0.0, 30.0, 95.0, 20.0, -4.0].map(|x| Vec2::new(x, x * 0.4)) {
            tracks.drag(eye - 3.0, eye + 3.0, 0.4, 0.3);
            tracks.show(eye, &mut images, &mut updates);
            for update in updates.0.drain(..) {
                let row = SIDE as usize;
                let (x, y) = (update.rect.min.x as usize, update.rect.min.y as usize);
                for (i, texels) in update.pixels.as_chunks::<2>().0.chunks(row).enumerate() {
                    texture[(y + i) * side + x..][..row].copy_from_slice(texels);
                }
            }
            let window = tracks.window();
            assert!(window.xy().distance(eye) < 2.0);
            for i in 0..4000 {
                let away = Vec2::from_angle(i as f32) * window.z * (i as f32 / 4000.0);
                let p = window.xy() + away;
                let at = (p / TEXEL)
                    .floor()
                    .as_ivec2()
                    .rem_euclid(IVec2::splat(side as i32));
                let shown = f32::from(texture[at.y as usize * side + at.x as usize][0]);
                assert_eq!(shown / 255.0 * DEEPEST, tracks.depth_at(p), "{eye} {p}");
            }
        }
        assert_eq!(images.len(), 1);
    }

    fn walk(tracker: &SnowTracker, snow: f32, path: impl Iterator<Item = Vec3>) -> SnowTracks {
        let (mut tracks, mut way) = (SnowTracks::default(), Way::default());
        for p in path {
            tracker.go(&mut way, p, 0.0, 1.0 / 60.0, |_| snow, &mut tracks);
        }
        tracks
    }

    fn dug(tracks: &SnowTracks) -> usize {
        let texels = tracks.chunks.values().flat_map(|chunk| &chunk.texels);
        texels.filter(|[deep, _]| *deep > 20).count()
    }

    #[test]
    fn feet_leave_prints_and_balls_a_furrow() {
        let straight = |speed: f32| (0..240).map(move |i| Vec3::X * i as f32 * speed / 60.0);
        let steps = walk(&SnowTracker::steps(), 1.0, straight(3.0));
        let furrow = walk(&SnowTracker::furrow(0.4), 1.0, straight(3.0));
        // On each side of the way, and nothing between two steps.
        let deep = |side: f32| {
            (0..280)
                .map(|i| steps.depth_at(Vec2::new(i as f32 * 0.04, side * 0.13)) > 0.1)
                .collect::<Vec<_>>()
        };
        for side in [-1.0, 1.0] {
            let prints = deep(side).windows(2).filter(|w| !w[0] && w[1]).count();
            assert!((6..=9).contains(&prints), "{prints}");
        }
        assert!((0..280).all(|i| furrow.depth_at(Vec2::X * (i as f32 * 0.04)) > 0.1));
        // Neither without snow, nor in the air.
        assert_eq!(dug(&walk(&SnowTracker::steps(), 0.0, straight(3.0))), 0);
        let above = straight(3.0).map(|p| p + Vec3::Y);
        assert_eq!(dug(&walk(&SnowTracker::steps(), 1.0, above)), 0);
        // Nor when put somewhere else.
        let jump = [Vec3::ZERO, Vec3::X * 50.0].into_iter();
        assert_eq!(dug(&walk(&SnowTracker::furrow(0.4), 1.0, jump)), 0);
    }

    #[test]
    fn landing_digs_a_crater_and_throws_powder() {
        let fall = |from: f32| {
            (0..90).map(move |i| Vec3::Y * (from - 10.0 * (i as f32 / 60.0).powi(2)).max(0.0))
        };
        let low = walk(&SnowTracker::steps(), 1.0, fall(0.12));
        let high = walk(&SnowTracker::steps(), 1.0, fall(2.5));
        assert!(dug(&high) > dug(&low) && high.depth_at(Vec2::ZERO) > 0.2);
        assert!(high.puffs.len() == 1 && high.puffs[0].amount > 0.8);
    }
}
