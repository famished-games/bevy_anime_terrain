//! Turns an [`AnimeTerrain`] into heights, maps and meshes, in the background.

use std::{
    sync::{Arc, Mutex},
    thread,
};

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::NotShadowCaster,
    math::URect,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{futures::check_ready, AsyncComputeTaskPool, Task},
};

use crate::{
    data::smoothstep,
    ground::{water_mesh, GroundTile},
    material::{linear, GroundMaterial, LayerUniform, StyleUniform},
    noise::{fbm, hash, noise, random},
    plants::{LayerData, LayerMeshes, PlantGrid, PlantLayer, PlantShape, LEVELS},
    road_mesh::{road_parts, RoadMaterial, RoadPart, RoadUniform},
    roads::RoadMap,
    upload::{MapUpdate, MapUpdates},
    AnimeTerrain, AnimeTerrainStyle, BuiltinPlants, GrassSource, Habitat, HeightSource, Shading,
    TerrainData,
};

/// Largest side of the map texture. Larger terrains get larger texels.
const MAX_MAP: f32 = 4096.0;
/// Most cells of the height grid on each axis: the size limit of common textures.
const MAX_CELLS: f32 = 8191.0;
const MAX_COVER: f32 = 2048.0;

/// The terrain must be built, as soon as the assets it refers to are loaded.
#[derive(Component)]
pub(crate) struct Pending;

/// The terrain is being built. The previous one, if any, stays in place meanwhile.
#[derive(Component)]
pub(crate) struct Building(Task<Built>);

/// Generated child of a terrain, despawned when the terrain is rebuilt.
#[derive(Component)]
pub(crate) struct Generated;

/// Assets to update when the style or the mask changes.
#[derive(Component)]
pub(crate) struct TerrainAssets {
    map: Handle<Image>,
    ground: Handle<GroundMaterial>,
    roads: Vec<Handle<RoadMaterial>>,
    plants: Vec<Entity>,
}

/// Near, middle and far meshes of a layer.
type Shapes = [Option<Result<PlantShape, &'static str>>; LEVELS];

struct Recipe {
    terrain: AnimeTerrain,
    height_image: Option<Image>,
    grass_image: Option<Image>,
    /// For each layer.
    shapes: Vec<Shapes>,
}

struct Built {
    terrain: AnimeTerrain,
    data: TerrainData,
    /// The baked map of [`TerrainData::bake`].
    map: Image,
    heights: Image,
    tiles: Vec<(GroundTile, Mesh)>,
    roads: Vec<RoadPart>,
    grid: PlantGrid,
    layers: Vec<(Shapes, Option<Cover>)>,
}

/// Where the patches of a layer are.
struct Cover {
    size: UVec2,
    texels: Vec<u8>,
    inhabited: Vec<bool>,
}

pub(crate) fn mark_changed(mut commands: Commands, changed: Query<Entity, Changed<AnimeTerrain>>) {
    for entity in &changed {
        commands.entity(entity).insert(Pending);
    }
}

pub(crate) fn start_builds(
    mut commands: Commands,
    pending: Query<(Entity, &AnimeTerrain), With<Pending>>,
    builtin: Res<BuiltinPlants>,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    meshes: Res<Assets<Mesh>>,
) {
    for (entity, terrain) in &pending {
        if let Some(path) = failed_dependency(terrain, &builtin, &server) {
            error!("anime terrain {entity} cannot be built: {path} failed to load");
            commands.entity(entity).remove::<Pending>();
            continue;
        }
        // `None` while something is loading.
        let recipe = || {
            let shape = |mesh| meshes.get(builtin.resolve(mesh)).map(PlantShape::read);
            let shapes = terrain.layers.iter().map(|layer| {
                let mut shapes = Shapes::default();
                for (to, mesh) in shapes.iter_mut().zip(layer.meshes()) {
                    if let Some(mesh) = mesh {
                        *to = Some(shape(mesh)?);
                    }
                }
                Some(shapes)
            });
            Some(Recipe {
                shapes: shapes.collect::<Option<_>>()?,
                height_image: match &terrain.height {
                    HeightSource::Image { image, .. } => Some(images.get(image)?.clone()),
                    _ => None,
                },
                grass_image: match &terrain.grass {
                    GrassSource::Image(image) => Some(images.get(image)?.clone()),
                    _ => None,
                },
                terrain: terrain.clone(),
            })
        };
        if let Some(recipe) = recipe() {
            let task = AsyncComputeTaskPool::get().spawn(async move { build(recipe) });
            commands.entity(entity).insert(Building(task)).remove::<Pending>();
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn finish_builds(
    mut commands: Commands,
    mut building: Query<(Entity, &mut Building, &AnimeTerrainStyle, Option<&Children>)>,
    generated: Query<(), With<Generated>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut ground_materials: ResMut<Assets<GroundMaterial>>,
    mut road_materials: ResMut<Assets<RoadMaterial>>,
) {
    for (entity, mut task, style, children) in &mut building {
        let Some(built) = check_ready(&mut task.0) else { continue };
        let Built { terrain, data, map, heights, tiles, roads, grid, layers } = built;
        for child in children.into_iter().flatten() {
            if generated.contains(*child) {
                commands.entity(*child).despawn();
            }
        }

        let map = images.add(map);
        let heights = images.add(heights);
        let uniform = StyleUniform::new(style, &data);
        let ground =
            ground_materials.add(GroundMaterial { style: uniform.clone(), map: map.clone() });

        // One material for each kind of road.
        let mut kinds: Vec<(RoadUniform, Handle<RoadMaterial>)> = Vec::new();
        for RoadPart { road, mesh, stands } in roads {
            let known = kinds.iter().find(|(kind, _)| *kind == road).map(|(_, m)| m.clone());
            let material = known.unwrap_or_else(|| {
                let material = RoadMaterial { style: uniform.clone(), road: road.clone() };
                let material = road_materials.add(material);
                kinds.push((road, material.clone()));
                material
            });
            let mut part = commands.spawn((
                Generated,
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material),
                ChildOf(entity),
            ));
            if !stands {
                part.insert(NotShadowCaster);
            }
        }
        let roads = kinds.into_iter().map(|(_, material)| material).collect();

        commands.entity(entity).with_children(|parent| {
            for (tile, mesh) in tiles {
                let mut tile = parent.spawn((
                    Generated,
                    tile,
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(ground.clone()),
                ));
                if !terrain.ground_casts_shadows {
                    tile.insert(NotShadowCaster);
                }
            }
            if let Some(level) = data.water_level {
                parent.spawn((
                    Generated,
                    Mesh3d(meshes.add(water_mesh(&data, level))),
                    MeshMaterial3d(ground.clone()),
                    NotShadowCaster,
                ));
            }
        });

        let everywhere = images.add(texture(UVec2::ONE, vec![255], TextureFormat::R8Unorm));
        let grid = Arc::new(grid);
        let mut plants = Vec::new();
        for (index, (layer, (shapes, cover))) in terrain.layers.iter().zip(layers).enumerate() {
            let mut usable = [const { None }; LEVELS];
            for (to, shape) in usable.iter_mut().zip(shapes) {
                match shape.transpose() {
                    Ok(shape) => *to = shape,
                    Err(reason) => error!("anime terrain {entity}, layer {index}: {reason}"),
                }
            }
            let Some(near) = &usable[0] else { continue };
            let chunk_area = (data.size / grid.count.as_vec2()).element_product();
            let count = ((layer.density * chunk_area).round() as u32).clamp(1, 1 << 16);
            let seed = layer_seed(&terrain, index);
            let (cover, inhabited) = match cover {
                Some(Cover { size, texels, inhabited }) => {
                    (images.add(texture(size, texels, TextureFormat::R8Unorm)), Some(inhabited))
                }
                None => (everywhere.clone(), None),
            };
            // Room for the widest, tallest, most bent plant.
            let up = near.height * layer.height * (1.0 + layer.size_variation);
            let side = near.radius * layer.width * (1.0 + layer.size_variation) * 2.5 + up * 1.5;
            let layer = PlantLayer {
                style: uniform.clone(),
                uniform: LayerUniform::new(layer, count, grid.count, data.cells, seed, near),
                map: map.clone(),
                heights: heights.clone(),
                cover,
                haze_end: style.haze_range.y,
                shared: Arc::new(LayerData {
                    size: data.size,
                    grid: grid.clone(),
                    inhabited,
                    count,
                    meshes: LayerMeshes::new(usable.each_ref().map(Option::as_ref)),
                    margin: Vec2::new(side, up),
                    max_distance: layer.max_distance,
                    full_density_distance: layer.full_density_distance.max(0.01),
                    min_density: layer.min_density.clamp(0.01, 1.0),
                }),
            };
            plants.push(commands.spawn((Generated, layer, ChildOf(entity))).id());
        }

        commands
            .entity(entity)
            .insert((data, TerrainAssets { map, ground, roads, plants }))
            .remove::<Building>();
    }
}

/// Re-bakes the painted part of the map.
pub(crate) fn apply_painting(
    mut terrains: Query<(&mut TerrainData, &TerrainAssets), Changed<TerrainData>>,
    mut updates: ResMut<MapUpdates>,
) {
    for (mut data, assets) in &mut terrains {
        let Some(rect) = data.bypass_change_detection().dirty.take() else { continue };
        let pixels = data.bake(rect);
        updates.0.push(MapUpdate { image: assets.map.id(), rect, pixels, age: 0 });
    }
}

pub(crate) fn apply_style(
    terrains: Query<(&AnimeTerrainStyle, &TerrainData, &TerrainAssets), Changed<AnimeTerrainStyle>>,
    mut ground_materials: ResMut<Assets<GroundMaterial>>,
    mut road_materials: ResMut<Assets<RoadMaterial>>,
    mut layers: Query<&mut PlantLayer>,
) {
    for (style, data, assets) in &terrains {
        let uniform = StyleUniform::new(style, data);
        if let Some(mut material) = ground_materials.get_mut(&assets.ground) {
            material.style = uniform.clone();
        }
        for road in &assets.roads {
            if let Some(mut material) = road_materials.get_mut(road) {
                material.style = uniform.clone();
            }
        }
        for plants in &assets.plants {
            if let Ok(mut layer) = layers.get_mut(*plants) {
                layer.style = uniform.clone();
                layer.haze_end = style.haze_range.y;
            }
        }
    }
}

fn failed_dependency(
    terrain: &AnimeTerrain,
    builtin: &BuiltinPlants,
    server: &AssetServer,
) -> Option<String> {
    let mut ids = Vec::new();
    if let HeightSource::Image { image, .. } = &terrain.height {
        ids.push(image.id().untyped());
    }
    if let GrassSource::Image(image) = &terrain.grass {
        ids.push(image.id().untyped());
    }
    let plants = terrain.layers.iter().flat_map(|l| l.meshes().into_iter().flatten());
    ids.extend(plants.map(|mesh| builtin.resolve(mesh).id().untyped()));
    ids.into_iter()
        .find(|id| server.get_load_state(*id).is_some_and(|state| state.is_failed()))
        .map(|id| server.get_path(id).map_or("an asset".into(), |path| path.to_string()))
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

fn layer_seed(terrain: &AnimeTerrain, index: usize) -> u32 {
    terrain.seed.wrapping_add(1000 * (index as u32 + 1))
}

/// Runs jobs on threads of our own. The pools of Bevy run their jobs in order: the
/// systems of the game would wait behind ours.
fn in_parallel<T>(jobs: impl Iterator<Item = T> + Send, run: impl Fn(T) + Sync) {
    let next = Mutex::new(jobs);
    let work = || loop {
        let Some(job) = next.lock().unwrap().next() else { break };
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

/// Fills a grid row by row, on several cores.
fn par_grid<T: Clone + Default + Send>(size: UVec2, value: impl Fn(u32, u32) -> T + Sync) -> Vec<T> {
    const ROWS: usize = 4;
    let width = size.x as usize;
    let mut grid = vec![T::default(); width * size.y as usize];
    in_parallel(grid.chunks_mut(width * ROWS).enumerate(), |(job, rows)| {
        for (i, cell) in rows.iter_mut().enumerate() {
            *cell = value((i % width) as u32, (job * ROWS + i / width) as u32);
        }
    });
    grid
}

/// Centre of a texel of a map stretched over the terrain.
fn texel_center(x: u32, y: u32, resolution: UVec2, size: Vec2) -> Vec2 {
    ((UVec2::new(x, y).as_vec2() + 0.5) / resolution.as_vec2() - 0.5) * size
}

fn build(recipe: Recipe) -> Built {
    let Recipe { terrain, height_image, grass_image, shapes } = recipe;
    let data = terrain_data(&terrain, height_image.as_ref(), grass_image.as_ref());

    const STRIP: usize = 32;
    let (width, height) = (data.resolution.x, data.resolution.y);
    let mut map = vec![0; width as usize * height as usize * 4];
    in_parallel(map.chunks_mut(width as usize * 4 * STRIP).enumerate(), |(job, strip)| {
        let y = (job * STRIP) as u32;
        strip.copy_from_slice(&data.bake(URect::new(0, y, width, (y + STRIP as u32).min(height))));
    });

    let mut tiles: Vec<_> = GroundTile::all(&data).into_iter().map(|tile| (tile, None)).collect();
    in_parallel(tiles.iter_mut(), |(tile, mesh)| *mesh = Some(tile.coarse_mesh(&data)));
    let tiles = tiles.into_iter().filter_map(|(tile, mesh)| Some((tile, mesh?))).collect();

    let roads = data.roads.as_ref().map_or(Vec::new(), |roads| road_parts(roads));

    let count = (data.size / terrain.chunk_size.max(0.1)).round().as_uvec2();
    let count = count.clamp(UVec2::ONE, data.cells);
    let heights = par_grid(count, |x, z| {
        let chunk = UVec2::new(x, z);
        // Widened to whole cells.
        data.height_range(URect {
            min: chunk * data.cells / count,
            max: ((chunk + 1) * data.cells).map(|c| c + 1) / count + 1,
        })
    });

    let layers = shapes
        .into_iter()
        .enumerate()
        .map(|(index, shapes)| {
            let layer = &terrain.layers[index];
            let cover = (layer.coverage < 1.0).then(|| {
                let patch = layer.patch_size.max(0.01);
                let seed = layer_seed(&terrain, index);
                let size = (data.size / (patch / 12.0)).ceil().clamp(Vec2::ONE, Vec2::splat(MAX_COVER));
                let size = size.as_uvec2();
                let texels = par_grid(size, |x, y| {
                    let p = texel_center(x, y, size, data.size);
                    (patches(p / patch, layer.coverage, seed) * 255.0).round() as u8
                });
                let inhabited = par_grid(count, |x, z| {
                    let chunk = UVec2::new(x, z);
                    let from = (chunk * size / count).saturating_sub(UVec2::ONE);
                    let to = ((chunk + 1) * size / count + 1).min(size - 1);
                    (from.y..=to.y)
                        .any(|y| (from.x..=to.x).any(|x| texels[(y * size.x + x) as usize] > 60))
                });
                Cover { size, texels, inhabited }
            });
            (shapes, cover)
        })
        .collect();

    let grid = PlantGrid { count, heights };
    let map = texture(data.resolution, map, TextureFormat::Rgba8Unorm);
    let heights = bytemuck::cast_slice(&data.heights).to_vec();
    let heights = texture(data.cells + 1, heights, TextureFormat::R32Float);
    Built { terrain, data, map, heights, tiles, roads, grid, layers }
}

fn terrain_data(
    terrain: &AnimeTerrain,
    height_image: Option<&Image>,
    grass_image: Option<&Image>,
) -> TerrainData {
    let size = terrain.size.max(Vec2::splat(0.1));
    let seed = terrain.seed;
    let cells = (size / terrain.cell_size.max(0.01)).ceil();
    let cells = cells.clamp(Vec2::ONE, Vec2::splat(MAX_CELLS)).as_uvec2();
    let texel = terrain.map_texel.max(0.01).max(size.max_element() / MAX_MAP);
    let resolution = (size / texel).round().as_uvec2().max(UVec2::splat(2));

    let height = |p: Vec2| match &terrain.height {
        HeightSource::Flat => 0.0,
        HeightSource::Hills { amplitude, wavelength } => {
            fbm(p / wavelength.max(0.01), 4, seed) * amplitude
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
            height_image.map_or(0.0, |image| sample_image(image, p / size + 0.5)) * amplitude
        }
        HeightSource::Function(f) => f(p),
    };
    let roads = RoadMap::new(&terrain.roads, size, terrain.water_level, height);
    let quad = (size / cells.as_vec2()).max_element();
    let height = |p: Vec2| {
        let natural = height(p);
        roads.as_ref().map_or(natural, |roads| roads.shape(p, natural, quad))
    };
    // The layer, if any, that hides the ground.
    let surface = terrain.layers.iter().find(|layer| {
        layer.shading == Shading::Relief
            && layer.coverage >= 1.0
            && layer.habitat != Habitat::BareGround
    });
    let far_tint = surface.map_or(Vec4::ZERO, |layer| {
        let mean = layer.tints.map(linear).into_iter().sum::<Vec4>() / layer.tints.len() as f32;
        mean.truncate().extend(0.97)
    });

    let mut data = TerrainData {
        size,
        cells,
        heights: par_grid(cells + 1, |x, z| {
            height((UVec2::new(x, z).as_vec2() / cells.as_vec2() - 0.5) * size)
        }),
        resolution,
        mask: Vec::new(),
        seed,
        relief_size: terrain.relief_size.max(0.01),
        relief_height: terrain.relief_height,
        color_patch_size: terrain.color_patch_size.max(0.01),
        bare_relief: terrain.bare_relief.clamp(0.0, 1.0),
        water_level: terrain.water_level,
        far_tint,
        far_distance: surface.map_or(1.0, |layer| layer.max_distance.max(0.01)),
        roads: roads.clone(),
        paved: Vec::new(),
        dirty: None,
    };
    if let Some(roads) = &roads {
        data.paved = par_grid(resolution, |x, y| {
            roads.distance(texel_center(x, y, resolution, size)) < 0.15
        });
    }

    let grass = |p: Vec2| match &terrain.grass {
        GrassSource::Everywhere => 1.0,
        GrassSource::Paths { width, spacing } => {
            let distance = contour_distance(p, *spacing, seed ^ 0x5EED);
            smoothstep(width * 0.35, width * 0.75, distance)
        }
        GrassSource::Patches { coverage, size } => {
            patches(p / size.max(0.01), *coverage, seed ^ 0x9A55)
        }
        GrassSource::Image(_) => {
            grass_image.map_or(1.0, |image| sample_image(image, p / size + 0.5))
        }
        GrassSource::Function(f) => f(p).clamp(0.0, 1.0),
    };
    let steepest = terrain.max_grass_slope.cos();
    data.mask = par_grid(resolution, |x, y| {
        let p = texel_center(x, y, resolution, size);
        if data.is_water(p) {
            return 0;
        }
        let gentle = smoothstep(steepest - 0.06, steepest + 0.06, data.bed_normal_at(p).y);
        let island = roads.as_ref().and_then(|roads| roads.island_at(p));
        if let Some(border) = island {
            return (smoothstep(0.1, 0.5, border) * 255.0).round() as u8;
        }
        let border = roads.as_ref().map_or(1.0, |roads| smoothstep(0.1, 0.5, roads.distance(p)));
        (grass(p) * gentle * border * 255.0).round() as u8
    });
    data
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

fn texture(size: UVec2, texels: Vec<u8>, format: TextureFormat) -> Image {
    let mut image = Image::new(
        Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
        TextureDimension::D2,
        texels,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        ..ImageSamplerDescriptor::linear()
    });
    image
}
