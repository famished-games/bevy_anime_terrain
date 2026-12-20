//! The textures of the plugin. No file: brush strokes, stone, leaves and clouds are
//! painted once when the game starts, always the same.

use std::{
    f32::consts::{PI, TAU},
    sync::{Mutex, OnceLock},
};

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::{
    horizon::{self, Horizon},
    site::in_parallel,
    trees::Dice,
};

/// The textures shared by all terrains. Replace a handle before the first terrain is
/// made to use a painting of your own, laid out in the same way.
#[derive(Resource, Clone)]
pub struct TerrainArt {
    /// Brush strokes, seamless. r: broad ones, g: dabs, b: soft blots, a: tufts.
    pub paint: Handle<Image>,
    /// Faces of a cliff, seamless. rg: which way they lean, b: their tone, a: cracks.
    pub rock: Handle<Image>,
    /// Bunches of leaves, four a row: broad ones, then needles. r: tone, g: opacity.
    pub leaves: Handle<Image>,
    /// The whole horizon, seamless sideways. rg: direction of the surface, b: which
    /// clouds go first when there are fewer of them, a: opacity. Multiplied by a.
    pub clouds: Handle<Image>,
    /// What [`Horizon`] shows, in the order of its variants after `None`. From 3.5 degrees
    /// under the horizon to 19 above, seamless sideways. r: how much the surface leans to
    /// the right, g: plants, rock then snow, b: haze before it, a: opacity. Multiplied by a.
    pub horizons: [Handle<Image>; Horizon::PAINTED],
}

impl FromWorld for TerrainArt {
    fn from_world(world: &mut World) -> Self {
        let done = Mutex::new([const { None }; 4 + Horizon::PAINTED]);
        in_parallel(0..4 + Horizon::PAINTED, |i| {
            let image = match i {
                0 => paint().image(true),
                1 => rock().image(true),
                2 => leaves().image(false),
                3 => clouds().image(true),
                _ => horizon::painting(Horizon::ALL[i - 3]).image(true),
            };
            done.lock().unwrap()[i] = Some(image);
        });
        let mut images = world.resource_mut::<Assets<Image>>();
        let [paint, rock, leaves, clouds, horizons @ ..] = done
            .into_inner()
            .unwrap()
            .map(|image| images.add(image.unwrap_or_default()));
        Self {
            paint,
            rock,
            leaves,
            clouds,
            horizons,
        }
    }
}

type Texel = [f32; 4];

/// A picture and its smaller versions, each half as large as the one before.
pub(crate) struct Painting {
    pub width: usize,
    pub levels: Vec<Vec<Texel>>,
}

impl Painting {
    /// `weigh` by the opacity in `g`, so that nothing of the empty parts shows.
    pub(crate) fn new(width: usize, texels: Vec<Texel>, smallest: usize, weigh: bool) -> Self {
        let mut levels = vec![texels];
        let mut side = width;
        while levels[levels.len() - 1].len() / side > smallest {
            let large = &levels[levels.len() - 1];
            let height = large.len() / side;
            let mut small = Vec::with_capacity(large.len() / 4);
            for y in (0..height).step_by(2) {
                for x in (0..side).step_by(2) {
                    let i = y * side + x;
                    let four = [i, i + 1, i + side, i + side + 1].map(|i| large[i]);
                    let mut mean = [0.0; 4];
                    let mut total = 0.0;
                    for texel in four {
                        let weight = if weigh { texel[1] + 1e-4 } else { 1.0 };
                        total += weight;
                        for (to, v) in mean.iter_mut().zip(texel) {
                            *to += v * weight;
                        }
                    }
                    mean = mean.map(|v| v / total);
                    if weigh {
                        mean[1] = four.iter().map(|t| t[1]).sum::<f32>() * 0.25;
                    }
                    small.push(mean);
                }
            }
            levels.push(small);
            side /= 2;
        }
        Self { width, levels }
    }

    /// Small versions of a cut-out get thinner: thickens them as needed to cover as much.
    fn keep_cover(mut self) -> Self {
        let covered = |texels: &[Texel], gain: f32| {
            texels.iter().filter(|t| t[1] * gain > 0.5).count() as f32 / texels.len() as f32
        };
        let wanted = covered(&self.levels[0], 1.0);
        for level in &mut self.levels[1..] {
            let (mut low, mut high) = (0.5, 6.0);
            for _ in 0..12 {
                let middle = (low + high) * 0.5;
                if covered(level, middle) < wanted {
                    low = middle
                } else {
                    high = middle
                }
            }
            level.iter_mut().for_each(|t| t[1] = (t[1] * high).min(1.0));
        }
        self
    }

    /// The nearest texel, `u` and `v` going from 0 to 1.
    pub(crate) fn at(&self, u: f32, v: f32, level: usize) -> Texel {
        let level = level.min(self.levels.len() - 1);
        let (texels, width) = (&self.levels[level], self.width >> level);
        let height = texels.len() / width;
        let x = ((u * width as f32) as usize).min(width - 1);
        texels[((v * height as f32) as usize).min(height - 1) * width + x]
    }

    fn image(&self, repeat: bool) -> Image {
        let size = Extent3d {
            width: self.width as u32,
            height: (self.levels[0].len() / self.width) as u32,
            depth_or_array_layers: 1,
        };
        let mut image = Image::new_uninit(
            size,
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        image.data = Some(
            self.levels
                .iter()
                .flatten()
                .flat_map(|t| t.map(byte))
                .collect(),
        );
        image.texture_descriptor.mip_level_count = self.levels.len() as u32;
        let mode = if repeat {
            ImageAddressMode::Repeat
        } else {
            ImageAddressMode::ClampToEdge
        };
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: mode,
            address_mode_v: mode,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            // The ground is nearly always seen at a grazing angle.
            anisotropy_clamp: if repeat { 8 } else { 1 },
            ..default()
        });
        image
    }
}

pub(crate) fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(crate) fn random(x: i32, y: i32, seed: u32) -> f32 {
    Dice::new(seed ^ (x as u32).wrapping_mul(0x9E37_79B1), y as u32).roll()
}

/// Smooth noise repeating after `period` units.
pub(crate) fn noise(p: Vec2, period: i32, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let f = f * f * (3.0 - 2.0 * f);
    let (x, y) = (cell.x as i32, cell.y as i32);
    let at = |dx: i32, dy: i32| {
        random(
            (x + dx).rem_euclid(period),
            (y + dy).rem_euclid(period),
            seed,
        )
    };
    mix(
        mix(at(0, 0), at(1, 0), f.x),
        mix(at(0, 1), at(1, 1), f.x),
        f.y,
    )
}

/// Calls `paint` for every texel around `center`, with its place from there, on a canvas
/// whose sides touch each other.
fn around(center: Vec2, reach: f32, side: usize, mut paint: impl FnMut(usize, Vec2)) {
    let low = (center - reach).floor().as_ivec2();
    let high = (center + reach).ceil().as_ivec2();
    for y in low.y..=high.y {
        for x in low.x..=high.x {
            let wrap = |v: i32| v.rem_euclid(side as i32) as usize;
            paint(
                wrap(y) * side + wrap(x),
                Vec2::new(x as f32, y as f32) + 0.5 - center,
            );
        }
    }
}

/// A canvas covered with overlapping strokes of some length and width, in pixels, which
/// all go roughly the same way.
fn strokes(side: usize, (length, width): (f32, f32), spread: f32, seed: u32) -> Vec<f32> {
    let mut canvas = vec![0.5; side * side];
    let mut dice = Dice::new(seed, 40);
    // Each texel ends up under about five strokes.
    let count = (side * side) as f32 * 5.0 / (length * width);
    for _ in 0..count as u32 {
        let center = Vec2::new(dice.roll(), dice.roll()) * side as f32;
        let along = Vec2::from_angle(dice.between(-spread, spread));
        let (half_length, half_width) = (
            length * dice.between(0.3, 0.6),
            width * dice.between(0.35, 0.6),
        );
        let tone = dice.roll();
        let hair = (dice.roll() * 1e6) as u32;
        let bow = dice.between(-0.25, 0.25) * width;
        around(center, half_length + width, side, |i, p| {
            let x = p.dot(along) / half_length;
            let y = p.perp_dot(along) + bow * x * x;
            // Hairs of the brush: some run out of paint before the others.
            let bristle = noise(Vec2::new(y * 0.9 + 64.0, 0.5), 4096, hair);
            let end = 1.0 - bristle * 0.45;
            let cover = smooth(end, end - 0.12, x.abs())
                * smooth(1.0, 0.75, y.abs() / half_width)
                * mix(0.55, 1.0, bristle);
            canvas[i] = mix(canvas[i], tone, cover);
        });
    }
    canvas
}

fn paint() -> Painting {
    const SIDE: usize = 512;
    let layers = Mutex::new([const { Vec::new() }; 3]);
    in_parallel(0..3, |i| {
        let layer = match i {
            0 => strokes(SIDE, (120.0, 30.0), 0.5, 11),
            1 => strokes(SIDE, (30.0, 10.0), 0.9, 12),
            _ => strokes(SIDE, (16.0, 4.0), 0.5, 13),
        };
        layers.lock().unwrap()[i] = layer;
    });
    let [broad, dabs, tufts] = layers.into_inner().unwrap();
    let texels = (0..SIDE * SIDE).map(|i| {
        let p = Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) / SIDE as f32;
        let blots = noise(p * 8.0, 8, 14) * 0.6 + noise(p * 20.0, 20, 15) * 0.4;
        // Tufts stand upright.
        [
            broad[i],
            dabs[i],
            blots,
            tufts[(i % SIDE) * SIDE + i / SIDE],
        ]
    });
    Painting::new(SIDE, texels.collect(), 4, false)
}

/// Breaks a seamless canvas of 1 by 1 into blocks: something random about the one at
/// `p`, and how far the next one is.
fn block(p: Vec2, count: IVec2, seed: u32) -> (Vec4, f32) {
    let q = p * count.as_vec2();
    let cell = q.floor();
    let (mut nearest, mut second, mut found) = (f32::MAX, f32::MAX, IVec2::ZERO);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let at = cell + Vec2::new(dx as f32, dy as f32);
            let id = at.as_ivec2().rem_euclid(count);
            let center = at
                + 0.5
                + (Vec2::new(random(id.x, id.y, seed), random(id.x, id.y, seed + 1)) - 0.5) * 0.95;
            // Some blocks are larger than others.
            let d = q.distance(center) - random(id.x, id.y, seed + 2) * 0.35;
            if d < nearest {
                (second, nearest, found) = (nearest, d, id);
            } else if d < second {
                second = d;
            }
        }
    }
    let luck = |k: u32| random(found.x, found.y, seed + k);
    (
        Vec4::new(luck(3), luck(4), luck(5), luck(6)),
        second - nearest,
    )
}

/// The side of a cliff: beds wider than tall, broken in blocks then in chips.
fn rock() -> Painting {
    const SIDE: usize = 1024;
    let brush = strokes(SIDE, (90.0, 22.0), 0.7, 21);
    let other = strokes(SIDE, (70.0, 18.0), 1.4, 22);
    let mut texels = vec![[0.0; 4]; SIDE * SIDE];
    in_parallel(texels.chunks_mut(SIDE).zip(0..), |(row, y)| {
        for (x, texel) in row.iter_mut().enumerate() {
            let p = Vec2::new(x as f32, y as f32) / SIDE as f32;
            let strokes = Vec2::new(brush[y * SIDE + x], other[y * SIDE + x]) - 0.5;
            // Nothing is straight in there.
            let bend = Vec2::new(noise(p * 6.0, 6, 23), noise(p * 5.0, 5, 24)) - 0.5;
            let fine = Vec2::new(noise(p * 40.0, 40, 25), noise(p * 40.0, 40, 26)) - 0.5;
            let q = p + bend * 0.11 + fine * 0.007 + strokes * 0.006;
            let q = Vec2::new(q.x, q.y + (q.x * TAU).sin() * 0.035);

            let (bed, bed_edge) = block(q, IVec2::new(4, 9), 30);
            let (middle, middle_edge) = block(q, IVec2::new(9, 17), 40);
            let (small, _) = block(q, IVec2::new(22, 35), 50);
            // Many blocks do not stand out of their bed, nor chips out of their block.
            let middle_weight = smooth(0.3, 0.6, middle.w);
            let small_weight = smooth(0.45, 0.8, small.w) * mix(0.4, 1.0, middle_weight);
            let lean = |v: Vec4| Vec2::new(v.x, v.y) - 0.5;
            let tilt = lean(bed) * 0.7
                + lean(middle) * 0.6 * middle_weight
                + lean(small) * 0.5 * small_weight
                + strokes * 0.22;
            let tone = (bed.z - 0.5) * 0.5
                + (middle.z - 0.5) * 0.4 * middle_weight
                + (small.z - 0.5) * 0.3 * small_weight
                + strokes.x * 0.25;
            // Cracks come and go.
            let broken = smooth(0.42, 0.62, noise(p * 9.0, 9, 27));
            let line = |edge: f32, width: f32| smooth(width, width * 0.25, edge);
            let crack = (line(bed_edge, 0.05) * 0.9)
                .max(line(middle_edge, 0.04) * 0.55 * middle_weight)
                * broken;
            *texel = [
                tilt.x * 0.7 + 0.5,
                tilt.y * 0.7 + 0.5,
                tone * 0.7 + 0.5,
                crack,
            ];
        }
    });
    Painting::new(SIDE, texels, 4, false)
}

/// Bunches of leaves in a row of [`leaves`], and rows.
pub(crate) const BUNCHES: usize = 4;

/// Also read by the CPU, to take pictures of the trees.
pub(crate) fn leaves() -> &'static Painting {
    static LEAVES: OnceLock<Painting> = OnceLock::new();
    LEAVES.get_or_init(|| {
        const CELL: usize = 256;
        let width = CELL * BUNCHES;
        let mut texels = vec![[0.5, 0.0, 0.0, 1.0]; width * CELL * 2];
        for i in 0..BUNCHES * 2 {
            let mut dice = Dice::new(i as u32, 60);
            let corner = Vec2::new((i % BUNCHES) as f32, (i / BUNCHES) as f32) * CELL as f32;
            let half = CELL as f32 * 0.5;
            // From the stem, which way, how long and wide relative to `half`, and the tone.
            let mut leaf = |stem: Vec2, way: Vec2, length: f32, width_of: f32, tone: f32| {
                let way = way.normalize_or(Vec2::Y);
                let stem = corner + (stem + 1.0) * half;
                let (length, thick) = (length * half, width_of * half);
                let low = (stem - length).max(corner + 2.0);
                let high = (stem + length).min(corner + CELL as f32 - 3.0);
                for y in low.y as usize..=high.y.max(0.0) as usize {
                    for x in low.x as usize..=high.x.max(0.0) as usize {
                        let p = Vec2::new(x as f32, y as f32) + 0.5 - stem;
                        let (t, side) = (p.dot(way) / length, p.perp_dot(way));
                        if !(0.0..=1.0).contains(&t) {
                            continue;
                        }
                        let edge = thick * (t.powf(0.7) * PI).sin().max(0.0);
                        let cover = (edge - side.abs() + 0.5).clamp(0.0, 1.0);
                        if cover > 0.0 {
                            let texel = &mut texels[y * width + x];
                            // One half of a leaf catches more light.
                            let lit = tone + if side > 0.0 { 0.07 } else { -0.05 };
                            texel[0] = if texel[1] < 0.5 {
                                lit
                            } else {
                                mix(texel[0], lit, cover)
                            };
                            texel[1] = texel[1].max(cover);
                        }
                    }
                }
            };
            if i < BUNCHES {
                // Puffs made of round dabs, as foliage is painted in anime backgrounds. The
                // dabs at the top of a puff come last, and are the lightest: the light part
                // has a scalloped border.
                let mut dab = |at: Vec2, radius: f32, tone: f32| {
                    let (at, radius) = (corner + (at + 1.0) * half, radius * half);
                    let low = (at - radius - 1.0).max(corner + 2.0);
                    let high = (at + radius + 1.0).min(corner + CELL as f32 - 3.0);
                    for y in low.y as usize..=high.y.max(0.0) as usize {
                        for x in low.x as usize..=high.x.max(0.0) as usize {
                            let p = Vec2::new(x as f32, y as f32) + 0.5 - at;
                            let cover = (radius - p.length() + 0.5).clamp(0.0, 1.0);
                            if cover > 0.0 {
                                let texel = &mut texels[y * width + x];
                                texel[0] = if texel[1] < 0.5 {
                                    tone
                                } else {
                                    mix(texel[0], tone, cover)
                                };
                                texel[1] = texel[1].max(cover);
                            }
                        }
                    }
                };
                const PUFFS: u32 = 17;
                const DABS: u32 = 26;
                for k in 0..PUFFS {
                    // The last ones, on top, are near the middle.
                    let t = k as f32 / (PUFFS - 1) as f32;
                    let way = Vec2::from_angle(k as f32 * 2.399_963 + dice.between(-0.3, 0.3));
                    let center = way * mix(0.6, 0.05, t) * dice.between(0.8, 1.08);
                    let size = dice.between(0.24, 0.33);
                    let base = 0.4 + t * 0.12 - center.y * 0.2 + dice.between(-0.08, 0.08);
                    for m in 0..DABS {
                        // From the bottom to the top of the puff.
                        let up = m as f32 / (DABS - 1) as f32 * 2.0 - 1.0;
                        let flat = (1.0 - up * up).sqrt();
                        let at = Vec2::new(dice.between(-1.0, 1.0) * flat, -up) * size * 0.8;
                        let tone = base + up * 0.3 + dice.between(-0.07, 0.07);
                        dab(center + at, size * dice.between(0.26, 0.42), tone);
                    }
                }
            } else {
                // Twigs hanging from the top, each with its needles.
                for twig in 0..13 {
                    let side = (twig as f32 / 12.0 - 0.5) * 2.0;
                    let end = Vec2::new(
                        side * 0.72,
                        0.78 - side * side * 0.4 + dice.between(-0.15, 0.1),
                    );
                    let start = Vec2::new(side * 0.25, -0.82);
                    let tone = dice.between(0.25, 0.65);
                    for k in 0..64 {
                        let t = k as f32 / 63.0;
                        let stem = start.lerp(end, t) + Vec2::X * side * (t * PI).sin() * 0.1;
                        let turn = if k % 2 == 0 { 0.65 } else { -0.65 };
                        let way =
                            Vec2::from_angle(turn + dice.between(-0.2, 0.2)).rotate(end - start);
                        let length = mix(0.17, 0.1, t);
                        leaf(
                            stem,
                            way,
                            length,
                            0.012,
                            tone + t * 0.2 + dice.between(-0.08, 0.1),
                        );
                    }
                }
            }
        }
        Painting::new(width, texels, 8, true).keep_cover()
    })
}

/// Summer clouds standing on the horizon: heaps of balls with a flat bottom.
fn clouds() -> Painting {
    const WIDTH: usize = 2048;
    const ROWS: usize = 512;
    // Pixels of the sky are not square: 360 degrees by 54, see `CLOUDS_TOP` in sky.wesl.
    // Everything below is in pixels of the width.
    const SQUARE: f32 = 1.65;
    const HEIGHT: f32 = ROWS as f32 / SQUARE;
    let mut texels = vec![[0.0_f32; 4]; WIDTH * ROWS];
    let mut dice = Dice::new(3, 70);
    const CLOUDS: usize = 34;
    for k in 0..CLOUDS {
        // Far ones, small and low on the horizon, among the near ones.
        let i = k * 13 % CLOUDS;
        let near = i >= 22;
        let count = if near { 12 } else { 22 };
        // Those in front are the last to go, not to leave holes in the others.
        let rank = 1.0 - k as f32 / CLOUDS as f32;
        let place = (i % 22) as f32 + dice.between(-0.35, 0.35);
        let middle = place / count as f32 * WIDTH as f32;
        // In pixels, from the bottom.
        let (wide, base) = if near {
            (dice.between(90.0, 210.0), dice.between(32.0, 150.0))
        } else {
            (dice.between(45.0, 120.0), dice.between(4.0, 30.0))
        };
        // Some tower above the others.
        let tower = near && i.is_multiple_of(3);
        let base = if tower { base.min(50.0) } else { base };
        let tall = wide
            * if tower {
                dice.between(0.95, 1.25)
            } else {
                dice.between(0.5, 0.8)
            };
        let tall = tall.min(HEIGHT * 0.94 - base);
        let peak = dice.between(-0.4, 0.4);
        // Buds grow on buds, as on a cauliflower: each ball carries smaller ones, and faces
        // the way its parent does there.
        let mut balls: Vec<(Vec2, f32, Vec2)> = Vec::new();
        let first = if near { 20 } else { 10 };
        for _ in 0..first {
            let t = dice.between(-1.0, 1.0);
            // Higher around the peak, with steps.
            let top = (1.0 - ((t - peak) / (1.0 + peak.abs())).abs().powf(1.5)).max(0.0);
            let top = top * (0.72 + 0.28 * (t * 9.0 + peak * 20.0).sin());
            let size = wide * dice.between(0.14, 0.26);
            let up = dice.roll().sqrt() * (tall * top - size * 0.6).max(0.0);
            let x = middle + t * (wide - size);
            let center = Vec2::new(x, HEIGHT - base - up);
            balls.push((center, size, Vec2::ZERO));
        }
        let mut parents = 0..first;
        for each in if near { [8, 4] } else { [6, 2] } {
            let start = balls.len();
            for parent in parents {
                let (center, size, lean) = balls[parent];
                let turn = dice.roll() * TAU;
                for k in 0..each {
                    let around = turn + (k as f32 + dice.between(-0.3, 0.3)) / each as f32 * TAU;
                    let out = Vec2::from_angle(around) * dice.between(0.45, 0.95);
                    let smaller = size * dice.between(0.34, 0.6);
                    balls.push((center + out * size, smaller, lean * 0.6 + out * 0.6));
                }
            }
            parents = start..balls.len();
        }
        // Each mass of the cloud hides those behind it, which stand higher.
        balls.sort_by(|a, b| (a.0.y - a.1 * 0.5).total_cmp(&(b.0.y - b.1 * 0.5)));
        for (center, size, lean) in balls {
            let reach = size.ceil() as i32 + 1;
            let rows = (size * SQUARE).ceil() as i32 + 1;
            let middle_row = (center.y * SQUARE).floor() as i32;
            for row in (middle_row - rows).max(0)..=(middle_row + rows).min(ROWS as i32 - 1) {
                for dx in -reach..=reach {
                    let p = Vec2::new(center.x.floor() + dx as f32, (row as f32 + 0.5) / SQUARE);
                    let n = (p - center) / size;
                    // The bottom is flat, with a few waves.
                    let floor = HEIGHT - base + (p.x * 0.07).sin() * 2.0 + (p.x * 0.19).sin();
                    let cover = ((1.0 - n.length()) * size * 0.8).clamp(0.0, 1.0)
                        * smooth(floor + 2.0, floor - tall * 0.16, p.y);
                    if cover <= 0.0 {
                        continue;
                    }
                    let x = (p.x as i32).rem_euclid(WIDTH as i32) as usize;
                    let texel = &mut texels[row as usize * WIDTH + x];
                    // The ball, on the side of the whole heap.
                    let heap = Vec2::new((p.x - middle) / wide, (p.y - floor) / tall * 1.8 + 0.7);
                    let side = n * 0.42 + lean * 0.55 + heap * 0.28;
                    let new =
                        [side.x * 0.5 + 0.5, 0.5 - side.y * 0.5, rank].map(|v| v.clamp(0.0, 1.0));
                    // Sharp against the sky and at the top, melting into the others below.
                    let blend = if n.y < 0.2 { 0.12 } else { 0.75 };
                    let inner = cover * smooth(0.0, blend, 1.0 - n.length());
                    let alpha = texel[3].max(cover);
                    let was = texel[3];
                    for (to, v) in texel.iter_mut().zip(new) {
                        let old = if was > 0.0 { *to / was } else { v };
                        *to = mix(old, v, inner) * alpha;
                    }
                    texel[3] = alpha;
                }
            }
        }
    }
    Painting::new(WIDTH, texels, 8, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With `ART=folder`, also writes them there as raw pixels, to look at them.
    #[test]
    fn paintings_fill_their_canvas() {
        let paintings = [
            ("paint", paint()),
            ("rock", rock()),
            ("clouds", clouds()),
            ("mountains", horizon::painting(Horizon::Mountains)),
        ]
        .map(|(n, p)| (n, p.image(true)));
        let all = paintings
            .into_iter()
            .chain([("leaves", leaves().image(false))]);
        for (name, image) in all {
            let data = image.data.as_ref().unwrap();
            if let Ok(folder) = std::env::var("ART") {
                let size = image.size();
                let path = format!("{folder}/{name}_{}x{}.raw", size.x, size.y);
                std::fs::write(path, &data[..(size.x * size.y * 4) as usize]).unwrap();
            }
            let first = data[0];
            assert!(data.iter().any(|v| v.abs_diff(first) > 60), "{name}");
        }
    }

    #[test]
    fn leaves_do_not_vanish_when_small() {
        let leaves = leaves();
        let cover = |level: &Vec<Texel>| {
            level.iter().filter(|t| t[1] > 0.5).count() as f32 / level.len() as f32
        };
        let wanted = cover(&leaves.levels[0]);
        assert!((0.3..0.8).contains(&wanted), "{wanted}");
        for level in &leaves.levels[..5] {
            assert!((cover(level) - wanted).abs() < 0.06);
        }
    }

    #[test]
    fn strokes_have_no_seam() {
        let canvas = strokes(128, (40.0, 12.0), 0.5, 1);
        let jump = |a: usize, b: usize| {
            (0..128)
                .map(|y| (canvas[y * 128 + a] - canvas[y * 128 + b]).abs())
                .sum::<f32>()
        };
        assert!(jump(127, 0) < jump(63, 64) * 2.5 + 2.0);
    }
}
