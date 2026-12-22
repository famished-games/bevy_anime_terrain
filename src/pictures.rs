//! Pictures of a plant from all around, drawn on a single card when it is far away. They
//! are painted on the CPU, along with the direction of each face: the sun of the game
//! still lights them.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::{
    ScatterLayer, art,
    plants::{CARD, FACETED, PlantShape},
};

/// Pixels of a picture, before its smaller versions.
const CELL: usize = 128;
/// Pictures around the plant, and their heights in radians. Same in plant.wesl.
const AROUND: usize = 8;
const RINGS: [f32; 3] = [0.09, 0.7, 1.4];
/// Room around the plant in its picture. Same in plant.wesl.
const MARGIN: f32 = 1.1;
/// Versions of the atlas, the last one with pictures of 8 pixels.
const MIPS: usize = 5;
/// For the parts that take the colour of the grass, which a picture cannot know.
const GRASS: [f32; 3] = [0.14, 0.33, 0.05];

/// What is seen through a pixel. Everything is a sum, so that it can be averaged.
#[derive(Clone, Copy)]
struct Texel {
    /// Linear colour of what has its own, and how much of the pixel is covered.
    own: [f32; 4],
    /// Normal in the view, then the parts of `tints` and of `center`.
    look: [f32; 4],
}

impl Texel {
    const EMPTY: Self = Self {
        own: [0.0; 4],
        look: [0.5, 0.5, 0.0, 0.0],
    };
}

/// Right, top, and towards the eye.
fn basis(around: f32, above: f32) -> [Vec3; 3] {
    let ((s, c), (up, flat)) = (around.sin_cos(), above.sin_cos());
    let forward = Vec3::new(s * flat, up, c * flat);
    let right = Vec3::new(c, 0.0, -s);
    [right, forward.cross(right), forward]
}

/// Draws a plant without perspective, in a square of `side` pixels.
fn draw(shape: &PlantShape, around: f32, above: f32, side: usize) -> Vec<Texel> {
    // Twice as large, then averaged.
    let large = side * 2;
    let mut pixels = vec![Texel::EMPTY; large * large];
    let mut depths = vec![f32::NEG_INFINITY; large * large];
    let [right, up, forward] = basis(around, above);
    let center = Vec3::Y * shape.height * 0.5;
    let reach = shape.reach() * MARGIN;
    let half = large as f32 * 0.5;
    let seen: Vec<Vec3> = shape
        .vertices
        .iter()
        .map(|v| {
            let mut p = (v.position - center) / reach;
            if v.leaf[0] == CARD {
                // As in plant.wesl.
                let side = v.side();
                p += (right * side.x + up * side.y + forward * 0.35) * v.leaf[2] / reach;
            }
            Vec3::new(
                (p.dot(right) + 1.0) * half,
                (1.0 - p.dot(up)) * half,
                p.dot(forward),
            )
        })
        .collect();
    let leaves = art::leaves();
    for corners in shape.triangles() {
        let [a, b, c] = corners.map(|i| seen[i]);
        let [first, second, third] = corners.map(|i| &shape.vertices[i]);
        let (mask, kind) = (first.mask, first.leaf[0]);
        let area = (b - a).xy().perp_dot((c - a).xy());
        if area.abs() < 1e-6 {
            continue;
        }
        // The picture goes down where the world goes up.
        let flip = |v: Vec3| Vec3::new(v.x / half, -v.y / half, v.z);
        let normal = flip(b - a).cross(flip(c - a)).normalize_or(Vec3::Z);
        let normal = normal * if normal.z < 0.0 { -1.0 } else { 1.0 };
        let normals = [first, second, third].map(|v| {
            let side = if kind == CARD {
                v.side() * 0.4
            } else {
                Vec2::ZERO
            };
            let n = v.normal;
            Vec3::new(
                n.dot(right) + side.x,
                n.dot(up) + side.y,
                n.dot(forward).max(0.0),
            )
        });
        let uvs = [first, second, third].map(|v| v.uv());
        // The version of the leaves with pixels as large as ours.
        let level = if kind == CARD {
            let texels =
                leaves.width as f32 / art::BUNCHES as f32 / (2.0 * first.leaf[2] / reach * half);
            texels.max(1.0).log2().round() as usize
        } else {
            0
        };
        let (own, tint, wood) = if mask < 0.0 {
            // See `packed` in plants.rs.
            let code = (-mask) as u32 - 1;
            let channel = |shift: u32| (((code >> shift) & 255) as f32 / 255.0).powf(2.2);
            ([channel(16), channel(8), channel(0)], 0.0, 0.0)
        } else if mask > 0.75 {
            (
                [0.0; 3],
                if kind == FACETED {
                    1.0
                } else {
                    0.72 + 0.28 * first.leaf[1]
                },
                0.0,
            )
        } else if mask > 0.25 {
            ([0.0; 3], 0.0, 1.0)
        } else {
            (GRASS, 0.0, 0.0)
        };
        let last = large as f32;
        let low = a
            .min(b)
            .min(c)
            .xy()
            .floor()
            .clamp(Vec2::ZERO, Vec2::splat(last));
        let high = a
            .max(b)
            .max(c)
            .xy()
            .ceil()
            .clamp(Vec2::ZERO, Vec2::splat(last));
        for y in low.y as usize..high.y as usize {
            for x in low.x as usize..high.x as usize {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - a.xy();
                let wb = p.perp_dot((c - a).xy()) / area;
                let wc = (b - a).xy().perp_dot(p) / area;
                if wb < 0.0 || wc < 0.0 || wb + wc > 1.0 {
                    continue;
                }
                let depth = a.z + (b.z - a.z) * wb + (c.z - a.z) * wc;
                let i = y * large + x;
                if depth <= depths[i] {
                    continue;
                }
                let blend = |of: [Vec3; 3]| of[0] * (1.0 - wb - wc) + of[1] * wb + of[2] * wc;
                let normal = if kind == FACETED {
                    normal
                } else {
                    blend(normals).normalize_or(Vec3::Z)
                };
                let mut tint = tint;
                if kind == CARD {
                    let uv = blend(uvs.map(|uv| uv.extend(0.0)));
                    let [tone, cover, ..] = leaves.at(uv.x, uv.y, level);
                    if cover < 0.45 {
                        continue;
                    }
                    // Same in plant.wesl.
                    tint = 0.72 + 0.28 * (tone + first.leaf[1] - 0.5).clamp(0.0, 1.0);
                }
                depths[i] = depth;
                pixels[i] = Texel {
                    own: [own[0], own[1], own[2], 1.0],
                    look: [normal.x * 0.5 + 0.5, normal.y * 0.5 + 0.5, tint, wood],
                };
            }
        }
    }
    halve(&pixels, large)
}

/// Each pixel becomes the average of four.
fn halve(pixels: &[Texel], width: usize) -> Vec<Texel> {
    let height = pixels.len() / width;
    let mut small = Vec::with_capacity(pixels.len() / 4);
    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let i = y * width + x;
            let four = [i, i + 1, i + width, i + width + 1].map(|i| pixels[i]);
            let mean = |of: fn(&Texel) -> &[f32; 4]| {
                std::array::from_fn(|k| four.iter().map(|t| of(t)[k]).sum::<f32>() * 0.25)
            };
            small.push(Texel {
                own: mean(|t| &t.own),
                look: mean(|t| &t.look),
            });
        }
    }
    small
}

/// All the pictures of a plant in one image: a row of views for each height, each one
/// above its normals.
pub(crate) fn atlas(shape: &PlantShape) -> Image {
    let (mut width, height) = (CELL * AROUND, CELL * RINGS.len());
    let mut all = vec![Texel::EMPTY; width * height];
    for (ring, above) in RINGS.into_iter().enumerate() {
        for i in 0..AROUND {
            let cell = draw(shape, i as f32 / AROUND as f32 * TAU, above, CELL);
            for (y, row) in cell.chunks(CELL).enumerate() {
                let at = (ring * CELL + y) * width + i * CELL;
                all[at..at + CELL].copy_from_slice(row);
            }
        }
    }
    let size = Extent3d {
        width: width as u32,
        height: height as u32 * 2,
        depth_or_array_layers: 1,
    };
    let mut bytes = Vec::new();
    for mip in 0..MIPS {
        let byte = |v: [f32; 4]| v.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        for row in all.chunks(width * (CELL >> mip)) {
            bytes.extend(row.iter().flat_map(|t| byte(t.own)));
            bytes.extend(row.iter().flat_map(|t| byte(t.look)));
        }
        if mip + 1 < MIPS {
            all = halve(&all, width);
            width /= 2;
        }
    }
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = MIPS as u32;
    image.data = Some(bytes);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// A picture of a plant for a menu: its side in pixels, then its sRGB pixels, with a
/// transparent background. `mesh` follows the rules of [`PlantMesh::Custom`], and takes
/// the colours of `layer`. `around` and `above` are where it is seen from, in radians.
///
/// With `far`, it is the picture a distant plant shows: the nearest of those taken all
/// around, with as many pixels as them whatever `side` is.
///
/// [`PlantMesh::Custom`]: crate::PlantMesh::Custom
pub fn draw_plant(
    mesh: &Mesh,
    layer: &ScatterLayer,
    (mut around, mut above): (f32, f32),
    side: usize,
    far: bool,
) -> Result<(usize, Vec<[u8; 4]>), String> {
    let shape = PlantShape::read(mesh)?;
    // The sun stays at the left of the picture.
    let [right, _, front] = basis(around, 0.0);
    let sun = (Vec3::Y * 0.75 - right * 0.55 + front * 0.4).normalize();
    above = above.clamp(-FRAC_PI_2, FRAC_PI_2);
    let mut side = side.clamp(8, 1024);
    if far {
        let step = TAU / AROUND as f32;
        around = (around / step).round() * step;
        let nearest = |a: &f32, b: &f32| (a - above).abs().total_cmp(&(b - above).abs());
        above = RINGS.into_iter().min_by(nearest).unwrap_or(above);
        side = CELL;
    }
    let linear = |color: Color| color.to_linear().to_vec3();
    let (tint, center) = (linear(layer.tints[0]), linear(layer.center));
    let [right, up, forward] = basis(around, above);
    let pixels = draw(&shape, around, above, side);
    let painted = shape.painted();
    let colors = pixels.iter().map(|t| {
        let cover = t.own[3];
        if cover == 0.0 {
            return [0; 4];
        }
        // The empty part of the pixel has no normal.
        let flat = Vec2::new(t.look[0] - 0.5, t.look[1] - 0.5) * 2.0 / cover;
        let depth = (1.0 - flat.length_squared()).max(0.0).sqrt();
        let normal = right * flat.x + up * flat.y + forward * depth;
        let own = Vec3::new(t.own[0], t.own[1], t.own[2]);
        let color = (own + tint * t.look[2] + center * t.look[3]) / cover;
        let step = |from: f32, to: f32, v: f32| ((v - from) / (to - from)).clamp(0.0, 1.0);
        let color = if painted && t.look[2] > 0.3 * cover {
            // `leaf_color` in common.wesl.
            let tone = 0.5 + (t.look[2] / cover - 0.86) * 1.5;
            let v = normal.dot(sun) * 0.5 + 0.5 + (tone - 0.5) * 0.6;
            let sky = 0.82 + 0.3 * step(-0.5, 0.7, normal.y);
            let deep = 0.72 + 0.28 * step(0.16, 0.2, v);
            let dark = color * Vec3::new(0.27, 0.47, 0.56) * sky * deep;
            let middle =
                Vec3::new(0.58, 0.76, 0.74).lerp(Vec3::new(0.96, 0.98, 0.9), step(0.54, 0.58, v));
            let bright = color * Vec3::new(1.16, 1.12, 0.96) + Vec3::new(0.035, 0.035, 0.0);
            dark.lerp(color * middle, step(0.37, 0.41, v))
                .lerp(bright, step(0.77, 0.81, v))
        } else {
            color * Vec3::new(0.55, 0.6, 0.75).lerp(Vec3::ONE, step(0.05, 0.25, normal.dot(sun)))
        };
        let [r, g, b, _] = Color::linear_rgb(color.x, color.y, color.z)
            .to_srgba()
            .to_u8_array();
        [r, g, b, (cover * 255.0) as u8]
    });
    Ok((side, colors.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TreeDesign, TreeDetail};

    #[test]
    fn pictures_show_the_whole_plant() {
        let shape = PlantShape::read(&TreeDesign::default().mesh(TreeDetail::Near)).unwrap();
        for above in RINGS {
            let picture = draw(&shape, 0.3, above, 64);
            let filled = |x: usize, y: usize| picture[y * 64 + x].own[3] > 0.0;
            assert!((0..64).all(|i| !filled(i, 0) && !filled(0, i) && !filled(63, i)));
            let count = picture.iter().filter(|t| t.own[3] > 0.5).count();
            assert!((500..3000).contains(&count), "{count}");
        }
        // Leaves at the top, wood at the bottom.
        let picture = draw(&shape, 0.0, 0.0, 64);
        let part = |rows: std::ops::Range<usize>, k: usize| {
            picture[rows.start * 64..rows.end * 64]
                .iter()
                .map(|t| t.look[k])
                .sum::<f32>()
        };
        assert!(part(0..30, 2) > part(0..30, 3) * 5.0);
        assert!(part(52..58, 3) > 1.0 && part(52..58, 2) == 0.0);
    }

    #[test]
    fn atlas_has_all_its_versions() {
        let shape = PlantShape::read(&Mesh::from(Cuboid::from_length(1.0))).unwrap();
        let full = CELL * AROUND * CELL * RINGS.len() * 2 * 4;
        let expected: usize = (0..MIPS).map(|mip| full >> (2 * mip)).sum();
        assert_eq!(atlas(&shape).data.unwrap().len(), expected);
    }

    #[test]
    fn faces_know_where_they_look() {
        let cube = Mesh::from(Cuboid::from_length(1.0)).translated_by(Vec3::Y * 0.5);
        let shape = PlantShape::read(&cube).unwrap();
        // Straight at a face, then at an edge from above.
        let height = |above| draw(&shape, 0.0, above, 16)[6 * 16 + 8].look[1];
        assert!((height(0.0) - 0.5).abs() < 0.01);
        assert!((height(0.7) - 0.5).abs() > 0.2);
    }
}
