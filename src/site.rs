//! Evaluates the recipe of an [`AnimeTerrain`]: the height and the cover of any point.
//!
//! Order matters: relief, landforms, cliffs, sculpting, then roads, then what grows.

use std::{
    sync::{Arc, Mutex},
    thread,
};

use bevy::{math::URect, prelude::*};

use crate::{
    AnimeTerrain, GrassSource, Habitat, HeightSource, ScatterLayer, Shading, TerrainData,
    data::{Grid, smoothstep},
    edits::{Surface, sample_density, sample_surface},
    landforms::{islands, mountains, terraces},
    material::linear,
    noise::{NOISE_MOST, fbm, hash, noise, random},
    roads::RoadMap,
};

/// Largest side of the map texture. Larger terrains get larger texels.
const MAX_MAP: f32 = 4096.0;
/// Most cells of the height grid on each axis: the size limit of common textures.
const MAX_CELLS: f32 = 8191.0;
const MAX_COVER: f32 = 2048.0;

pub(crate) struct Site<'a> {
    terrain: &'a AnimeTerrain,
    height_image: Option<&'a Image>,
    grass_image: Option<&'a Image>,
    pub size: Vec2,
    /// Cells of the height grid.
    pub cells: UVec2,
    /// Texels of the maps.
    pub resolution: UVec2,
    pub roads: Option<Arc<RoadMap>>,
}

impl<'a> Site<'a> {
    pub(crate) fn new(
        terrain: &'a AnimeTerrain,
        height_image: Option<&'a Image>,
        grass_image: Option<&'a Image>,
    ) -> Self {
        let size = terrain.size.max(Vec2::splat(0.1));
        let cells = (size / terrain.cell_size.max(0.01)).ceil();
        let cells = cells.clamp(Vec2::ONE, Vec2::splat(MAX_CELLS)).as_uvec2();
        let texel = terrain
            .map_texel
            .max(0.01)
            .max(size.max_element() / MAX_MAP);
        let resolution = (size / texel).round().as_uvec2().max(UVec2::splat(2));
        Self {
            terrain,
            height_image,
            grass_image,
            size,
            cells,
            resolution,
            roads: None,
        }
    }

    /// Fits the roads to the ground. Must be done before anything else.
    pub(crate) fn lay_roads(&mut self) {
        let mut network = self.terrain.roads.clone();
        network.append(self.terrain.road_plan.network());
        self.roads = RoadMap::new(&network, self.size, self.terrain.water_level, |p| {
            self.natural(p)
        });
    }

    /// The ground without its roads.
    pub(crate) fn natural(&self, p: Vec2) -> f32 {
        let (terrain, size, seed) = (self.terrain, self.size, self.terrain.seed);
        let mut height = match &terrain.height {
            HeightSource::Flat => 0.0,
            HeightSource::Hills {
                amplitude,
                wavelength,
            } => fbm(p / wavelength.max(0.01), 4, seed) * amplitude,
            HeightSource::Mountains {
                amplitude,
                wavelength,
            } => mountains(p, *amplitude, *wavelength, seed),
            HeightSource::Islands {
                amplitude,
                wavelength,
            } => {
                let sea = terrain.water_level.unwrap_or(0.0);
                sea + islands(p, size, *amplitude, *wavelength, seed)
            }
            HeightSource::Battlefield {
                amplitude,
                wavelength,
                crater_radius,
                trench_depth,
                trench_spacing,
            } => {
                let hills = fbm(p / wavelength.max(0.01), 3, seed) * amplitude;
                let distance = if *trench_depth > 0.0 {
                    contour_distance(p + zigzag(p), *trench_spacing, seed ^ 0x7E7C)
                } else {
                    f32::INFINITY
                };
                // Trenches were dug through the shell holes, and have a parapet.
                let holes = craters(p, *crater_radius, seed) * smoothstep(0.8, 3.0, distance);
                let parapet = 0.3 * trench_depth * (-((distance - 1.9) / 0.6).powi(2)).exp();
                let floor = trench_depth * (1.0 - smoothstep(0.6, 1.25, distance));
                hills + holes + parapet - floor
            }
            HeightSource::Image { amplitude, .. } => {
                self.height_image
                    .map_or(0.0, |image| sample_image(image, p / size + 0.5))
                    * amplitude
            }
            HeightSource::Function(f) => f(p),
        };
        for landform in &terrain.landforms {
            height = landform.apply(p, height);
        }
        if terrain.cliffs > 0.0 {
            // Counted from the water, so that the sea beats against their foot.
            let base = terrain.water_level.unwrap_or(0.0);
            let above = height - base;
            if above > 0.0 {
                let cut = terraces(p, above, terrain.cliff_height, terrain.cliffs, seed);
                height = base + cut.max(above.min(0.3));
            }
        }
        height + terrain.sculpt.sample(p)
    }

    /// Size of a quad of the ground, in metres.
    pub(crate) fn quad(&self) -> Vec2 {
        self.size / self.cells.as_vec2()
    }

    fn texel(&self) -> Vec2 {
        self.size / self.resolution.as_vec2()
    }

    pub(crate) fn everything(&self) -> Window {
        Window {
            vertices: URect {
                min: UVec2::ZERO,
                max: self.cells + 1,
            },
            texels: URect {
                min: UVec2::ZERO,
                max: self.resolution,
            },
        }
    }

    /// What to compute again when the recipe changed inside `area`.
    pub(crate) fn window(&self, area: Rect) -> Option<Window> {
        let terrain = Rect::from_center_size(Vec2::ZERO, self.size);
        let quad = self.quad().max_element();
        // The normals reach one quad further.
        let area = area.inflate(quad * 2.0).intersect(terrain);
        if area.is_empty() {
            return None;
        }
        let cover = |area: Rect, step: Vec2, limit: UVec2| URect {
            min: ((area.min + self.size * 0.5) / step)
                .floor()
                .max(Vec2::ZERO)
                .as_uvec2()
                .min(limit - 1),
            max: ((area.max + self.size * 0.5) / step)
                .ceil()
                .max(Vec2::ZERO)
                .as_uvec2()
                .min(limit - 1)
                + 1,
        };
        let texel = self.texel().max_element();
        Some(Window {
            vertices: cover(
                area.inflate(quad * 3.0 + texel * 2.0),
                self.quad(),
                self.cells + 1,
            ),
            texels: cover(area, self.texel(), self.resolution),
        })
    }

    /// Computes a part of the terrain. `lay_roads` must have been called.
    pub(crate) fn build(&self, window: Window) -> TerrainData {
        let (terrain, size) = (self.terrain, self.size);
        let quad = self.quad().max_element();
        let roads = self.roads.as_deref();
        let (far_tint, far_distance) = far_cover(terrain);
        // The baked normals read the mask of their neighbours.
        let texels = URect {
            min: window.texels.min.saturating_sub(UVec2::ONE),
            max: (window.texels.max + 1).min(self.resolution),
        };

        let mut data = TerrainData {
            size,
            cells: self.cells,
            heights: par_grid(window.vertices, |x, z| {
                let p = (UVec2::new(x, z).as_vec2() / self.cells.as_vec2() - 0.5) * size;
                let natural = self.natural(p);
                roads.map_or(natural, |roads| roads.shape(p, natural, quad))
            }),
            resolution: self.resolution,
            mask: default(),
            surfaces: default(),
            paved: default(),
            seed: terrain.seed,
            relief_size: terrain.relief_size.max(0.01),
            relief_height: terrain.relief_height,
            color_patch_size: terrain.color_patch_size.max(0.01),
            bare_relief: terrain.bare_relief.clamp(0.0, 1.0),
            water_level: terrain.water_level,
            sea: terrain.sea,
            far_tint,
            far_distance,
            roads: self.roads.clone(),
            dirty: None,
        };
        let (width, count) = (
            texels.width() as usize,
            (texels.width() * texels.height()) as usize,
        );
        let left = texels.min.x;
        let mut mask = vec![0; count];
        let mut surfaces = vec![[0; 3]; count];
        let mut paved = vec![false; count];
        let rows = (texels.min.y..)
            .zip(mask.chunks_mut(width))
            .zip(surfaces.chunks_mut(width))
            .zip(paved.chunks_mut(width));
        in_parallel_from(count, rows, |(((y, mask), surfaces), paved)| {
            let texels = mask.iter_mut().zip(surfaces).zip(paved);
            for (x, ((mask, surfaces), paved)) in (left..).zip(texels) {
                let cover = self.cover(&data, texel_center(x, y, self.resolution, size));
                (*mask, *surfaces, *paved) = (cover.grass, cover.surfaces, cover.paved);
            }
        });
        let rect = texels;
        data.mask = Grid { rect, values: mask };
        data.surfaces = Grid {
            rect,
            values: surfaces,
        };
        data.paved = Grid {
            rect,
            values: paved,
        };
        data
    }

    fn cover(&self, data: &TerrainData, p: Vec2) -> Cover {
        let terrain = self.terrain;
        let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let height = data.bed_at(p);
        let normal = data.bed_normal_at(p);

        // What the rules say.
        let rules = &terrain.surfaces;
        let slope = normal.y.clamp(-1.0, 1.0).acos();
        let above = height - terrain.water_level.unwrap_or(0.0);
        // They end along uneven lines: elsewhere, no need of this noise, which takes time.
        let close = |value: f32, from: f32, to: f32, reach: f32| {
            let reach = reach * NOISE_MOST;
            value + reach > from && value - reach < to
        };
        let beach = rules.beach.max(0.0);
        let uneven = rules
            .rock_slope
            .is_some_and(|from| close(slope, from - 0.07, from + 0.07, 0.16))
            || rules.snow_line.is_some_and(|line| {
                close(slope, 0.75, 0.95, 0.2) || close(height, line - 3.0, line + 3.0, 14.0)
            })
            || beach > 0.0 && close(above, beach * 0.7, beach, beach * 0.6);
        let uneven = if uneven {
            fbm(p / 9.0, 3, terrain.seed ^ 0x50F)
        } else {
            0.0
        };
        let rock = rules.rock_slope.map_or(0.0, |from| {
            smoothstep(from - 0.07, from + 0.07, slope + uneven * 0.16)
        });
        let snow = rules.snow_line.map_or(0.0, |line| {
            // Nothing holds on the steepest slopes.
            let holds = 1.0 - smoothstep(0.75, 0.95, slope + uneven * 0.2);
            smoothstep(line - 3.0, line + 3.0, height + uneven * 14.0) * holds
        });
        let sand = if beach > 0.0 && terrain.water_level.is_some() {
            let above = above + uneven * beach * 0.6;
            (1.0 - smoothstep(beach * 0.7, beach, above)) * (1.0 - rock)
        } else {
            0.0
        };
        let steepest = terrain.max_grass_slope.cos();
        let gentle = smoothstep(steepest - 0.06, steepest + 0.06, normal.y);
        let grass = self.grass(p) * gentle * (1.0 - rock.max(snow).max(sand));

        // What was painted over them.
        let painted = sample_surface(&terrain.paint, p);
        let free = 1.0 - painted.iter().sum::<f32>().min(1.0);
        let mix = |rule: f32, surface: Surface| rule * free + painted[surface as usize];
        let mut grass = mix(grass, Surface::Grass);
        let surfaces = [
            mix(rock, Surface::Rock),
            mix(snow, Surface::Snow),
            mix(sand, Surface::Sand),
        ];

        let mut paved = false;
        if let Some(roads) = &self.roads {
            let around = roads.clearance(p);
            if let Some(border) = around.island {
                let bare = surfaces.iter().sum::<f32>().min(1.0);
                grass = smoothstep(0.1, 0.5, border) * (1.0 - bare);
            } else {
                paved = around.distance < 0.15;
                grass *= smoothstep(0.1, 0.5, around.distance);
            }
        }
        if terrain.water_level.is_some_and(|level| height <= level) {
            grass = 0.0;
        }
        Cover {
            grass: byte(grass),
            surfaces: surfaces.map(byte),
            paved,
        }
    }

    fn grass(&self, p: Vec2) -> f32 {
        let seed = self.terrain.seed;
        match &self.terrain.grass {
            GrassSource::Nowhere => 0.0,
            GrassSource::Everywhere => 1.0,
            GrassSource::Paths { width, spacing } => {
                let distance = contour_distance(p, *spacing, seed ^ 0x5EED);
                smoothstep(width * 0.35, width * 0.75, distance)
            }
            GrassSource::Patches { coverage, size } => {
                patches(p / size.max(0.01), *coverage, seed ^ 0x9A55)
            }
            GrassSource::Image(_) => self
                .grass_image
                .map_or(1.0, |image| sample_image(image, p / self.size + 0.5)),
            GrassSource::Function(f) => f(p).clamp(0.0, 1.0),
        }
    }
}

/// Colour the ground takes far away, if a layer hides it, and from which distance.
pub(crate) fn far_cover(terrain: &AnimeTerrain) -> (Vec4, f32) {
    let surface = terrain.layers.iter().find(|layer| {
        layer.shading == Shading::Relief
            && layer.coverage >= 1.0
            && matches!(
                layer.habitat,
                Habitat::Grass | Habitat::Soil | Habitat::Anywhere
            )
    });
    surface.map_or((Vec4::ZERO, 1.0), |layer| {
        let mean = layer.tints.map(linear).into_iter().sum::<Vec4>() / layer.tints.len() as f32;
        (mean.truncate().extend(0.97), layer.max_distance.max(0.01))
    })
}

/// Vertices and texels to compute, `max` excluded.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Window {
    pub vertices: URect,
    pub texels: URect,
}

#[derive(Clone, Copy, Default)]
struct Cover {
    grass: u8,
    surfaces: [u8; 3],
    paved: bool,
}

/// Where the plants of a layer are: `None` if everywhere.
pub(crate) struct LayerCover {
    pub size: UVec2,
    pub texels: Vec<u8>,
    /// For each chunk.
    pub inhabited: Vec<bool>,
}

impl LayerCover {
    pub(crate) fn new(layer: &ScatterLayer, size: Vec2, chunks: UVec2, seed: u32) -> Option<Self> {
        if layer.coverage >= 1.0 && layer.painted.is_empty() {
            return None;
        }
        let patch = layer.patch_size.max(0.01);
        let mut texel = f32::INFINITY;
        if layer.coverage > 0.0 && layer.coverage < 1.0 {
            texel = patch / 12.0;
        }
        if !layer.painted.is_empty() {
            texel = texel.min(layer.painted.cell());
        }
        let resolution = (size / texel)
            .ceil()
            .clamp(Vec2::ONE, Vec2::splat(MAX_COVER))
            .as_uvec2();
        let texels = par_grid(
            URect {
                min: UVec2::ZERO,
                max: resolution,
            },
            |x, y| {
                let p = texel_center(x, y, resolution, size);
                let cover =
                    patches(p / patch, layer.coverage, seed) + sample_density(&layer.painted, p);
                (cover.clamp(0.0, 1.0) * 255.0).round() as u8
            },
        )
        .values;
        let inhabited = par_grid(
            URect {
                min: UVec2::ZERO,
                max: chunks,
            },
            |x, z| {
                let chunk = UVec2::new(x, z);
                let from = (chunk * resolution / chunks).saturating_sub(UVec2::ONE);
                let to = ((chunk + 1) * resolution / chunks + 1).min(resolution - 1);
                (from.y..=to.y)
                    .any(|y| (from.x..=to.x).any(|x| texels[(y * resolution.x + x) as usize] > 60))
            },
        )
        .values;
        Some(Self {
            size: resolution,
            texels,
            inhabited,
        })
    }
}

pub(crate) fn layer_seed(terrain: &AnimeTerrain, index: usize) -> u32 {
    terrain.seed.wrapping_add(1000 * (index as u32 + 1))
}

/// Bilinear read of the red channel. `uv` is in 0..1.
fn sample_image(image: &Image, uv: Vec2) -> f32 {
    let last = image.size().saturating_sub(UVec2::ONE);
    let t = (uv * image.size_f32() - 0.5).clamp(Vec2::ZERO, last.as_vec2());
    let a = t.as_uvec2();
    let b = (a + 1).min(last);
    let f = t - a.as_vec2();
    // Data, not a colour: keep the stored value of sRGB images.
    let srgb = image.texture_descriptor.format.is_srgb();
    let read = |x, y| match image.get_color_at(x, y) {
        Ok(color) if srgb => color.to_srgba().red,
        Ok(color) => color.to_linear().red,
        Err(_) => 0.0,
    };
    let top = read(a.x, a.y).lerp(read(b.x, a.y), f.x);
    let bottom = read(a.x, b.y).lerp(read(b.x, b.y), f.x);
    top.lerp(bottom, f.y)
}

/// Runs jobs on threads of our own. The pools of Bevy run their jobs in order: the
/// systems of the game would wait behind ours.
pub(crate) fn in_parallel<T>(jobs: impl Iterator<Item = T> + Send, run: impl Fn(T) + Sync) {
    let next = Mutex::new(jobs);
    let work = || loop {
        let Some(job) = next.lock().unwrap().next() else {
            break;
        };
        run(job);
    };
    if cfg!(target_family = "wasm") {
        return work();
    }
    // Leaves some cores to the game.
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    thread::scope(|scope| {
        for _ in 1..(cores * 2 / 3).max(1) {
            scope.spawn(work);
        }
        work();
    });
}

/// Fills a rectangle row by row, on several cores if it is worth it.
fn par_grid<T: Clone + Default + Send>(
    rect: URect,
    value: impl Fn(u32, u32) -> T + Sync,
) -> Grid<T> {
    const ROWS: usize = 4;
    let width = rect.width() as usize;
    let mut values = vec![T::default(); width * rect.height() as usize];
    let fill = |(job, rows): (usize, &mut [T])| {
        for (i, cell) in rows.iter_mut().enumerate() {
            let (x, y) = ((i % width) as u32, (job * ROWS + i / width) as u32);
            *cell = value(rect.min.x + x, rect.min.y + y);
        }
    };
    let count = values.len();
    in_parallel_from(
        count,
        values.chunks_mut((width * ROWS).max(1)).enumerate(),
        fill,
    );
    Grid { rect, values }
}

/// [`in_parallel`], but only if there are enough values for it to be worth it.
fn in_parallel_from<T>(
    values: usize,
    jobs: impl Iterator<Item = T> + Send,
    run: impl Fn(T) + Sync,
) {
    if values < 600 {
        jobs.for_each(run);
    } else {
        in_parallel(jobs, run);
    }
}

/// Centre of a texel of a map stretched over the terrain.
fn texel_center(x: u32, y: u32, resolution: UVec2, size: Vec2) -> Vec2 {
    ((UVec2::new(x, y).as_vec2() + 0.5) / resolution.as_vec2() - 0.5) * size
}

/// Distance in metres to a winding line: a contour of the noise. Dividing by the
/// slope turns noise into metres, hence an even width.
fn contour_distance(p: Vec2, spacing: f32, seed: u32) -> f32 {
    let spacing = spacing.max(0.01);
    let at = |q: Vec2| noise(q / spacing, seed);
    let (n, e) = (at(p), spacing * 0.02);
    let gradient = Vec2::new(at(p + Vec2::X * e) - n, at(p + Vec2::Y * e) - n) / e;
    n.abs() / gradient.length().max(0.15 / spacing)
}

/// 1 inside patches covering about `coverage` of the plane, 0 outside.
fn patches(p: Vec2, coverage: f32, seed: u32) -> f32 {
    if coverage >= 1.0 {
        return 1.0;
    }
    if coverage <= 0.0 {
        return 0.0;
    }
    // Noise gathers around 0.5: stretch it so `coverage` is about a fraction.
    let n = fbm(p, 2, seed) * 0.5 + 0.5;
    let edge = 1.0 - coverage;
    smoothstep(edge - 0.05, edge + 0.05, smoothstep(0.15, 0.85, n))
}

/// Breaks trenches into short angled bays.
fn zigzag(p: Vec2) -> Vec2 {
    let wave = |x: f32| ((x / 9.0).rem_euclid(1.0) * 2.0 - 1.0).abs() * 2.4 - 1.2;
    Vec2::new(wave(p.y), wave(p.x))
}

/// Shell holes of two sizes: a bowl with a raised, uneven rim.
fn craters(p: Vec2, radius: f32, seed: u32) -> f32 {
    let mut height = 0.0;
    for (scale, chance, salt) in [(1.0, 0.75, 0xC4A7), (0.4, 0.7, 0xB0B0)] {
        let largest = radius.max(0.01) * scale;
        // Cells wide enough for a hole and its rim to stay within the neighbours.
        let cell = largest * 2.4;
        let home = (p / cell).floor().as_ivec2();
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = home + IVec2::new(dx, dy);
                let value = |channel: i32| random(c.x, c.y, hash(channel, 0, seed ^ salt));
                if value(0) > chance {
                    continue;
                }
                let center = (c.as_vec2() + Vec2::new(value(1), value(2))) * cell;
                let r = largest * (0.45 + 0.55 * value(3));
                let wobble = 1.0 + 0.16 * noise(p / r * 1.3, seed ^ salt);
                let d = p.distance(center) / r * wobble;
                let bowl = if d < 1.0 { d * d - 1.0 } else { 0.0 };
                let rim = 0.32 * (-((d - 1.05) / 0.22).powi(2)).exp();
                height += (bowl + rim) * r * 0.48;
            }
        }
    }
    height
}

/// Clouds cut into soft terraces: distinct lumps read as brush strokes, where
/// plain noise would only give a blur.
pub(crate) fn relief(p: Vec2, seed: u32) -> f32 {
    const STEPS: f32 = 3.0;
    let n = (fbm(p, 3, seed ^ 0xD15C) * 0.5 + 0.5) * STEPS;
    (n.floor() + smoothstep(0.2, 0.8, n - n.floor())) / STEPS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Landform, LandformKind, RoadProfile};

    /// Editing a part must give exactly what building everything would.
    #[test]
    fn a_window_matches_the_whole() {
        let mut terrain = AnimeTerrain {
            size: Vec2::new(90.0, 70.0),
            water_level: Some(-2.0),
            ..AnimeTerrain::mountains()
        };
        terrain.road_plan.draw(
            &[Vec2::new(-40.0, 0.0), Vec2::new(40.0, 10.0)],
            RoadProfile::street(),
            1.0,
        );
        let mut site = Site::new(&terrain, None, None);
        site.lay_roads();
        let mut whole = site.build(site.everything());

        let mut edited = terrain.clone();
        edited.landforms.push(Landform {
            radius: 9.0,
            ..Landform::new(LandformKind::Plateau, Vec2::new(-20.0, 22.0))
        });
        for (at, _) in edited.sculpt.around(Vec2::new(30.0, 5.0), 5.0) {
            edited.sculpt.set(at, 1.5);
        }
        let mut site = Site::new(&edited, None, None);
        site.lay_roads();
        let expected = site.build(site.everything());

        let mut areas = vec![edited.landforms.last().unwrap().area()];
        terrain.sculpt.changes(&edited.sculpt, &mut areas);
        RoadMap::changes(whole.roads.as_deref(), site.roads.as_deref(), &mut areas);
        assert!(whole.roads != site.roads);
        for area in areas {
            let window = site.window(area).unwrap();
            let part = site.build(window);
            assert_eq!(part.bake(window.texels), expected.bake(window.texels));
            whole.paste(&part);
        }
        assert!(whole.heights.values == expected.heights.values);
        assert!(whole.mask.values == expected.mask.values);
        assert!(whole.surfaces.values == expected.surfaces.values);
    }
}
