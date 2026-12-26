//! Turns an [`AnimeTerrain`] into heights, maps and meshes, in the background.
//!
//! When the recipe changes, only what differs from the previous one is computed again:
//! a brush stroke or a new road updates the ground around it, not the whole terrain.

use std::sync::Arc;

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::{NotShadowCaster, NotShadowReceiver},
    math::URect,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

use crate::{
    AnimeTerrain, AnimeTerrainStyle, GrassSource, HeightSource, PlantMesh, ScatterLayer,
    TerrainArt, TerrainData, broad,
    edits::EditGrid,
    ground::{GroundTile, water_mesh},
    inspect::TerrainView,
    material::{GroundMaterial, LayerUniform, PortalUniform, StyleUniform},
    pictures,
    plants::{
        Distances, LEVELS, LayerData, LayerMeshes, PlantGrid, PlantLayer, PlantLibrary, Shapes,
    },
    road_mesh::{RoadMaterial, RoadPart, RoadUniform, road_parts},
    roads::RoadMap,
    site::{LayerCover, Site, Window, far_cover, in_parallel, layer_seed},
    sky::{self, Sky, SkyMaterial},
    surroundings::{self, Surroundings},
    upload::{MapUpdate, MapUpdates},
    weather::{self, Fall, FallMaterial},
};

/// The terrain must be built, as soon as the assets it refers to are loaded.
#[derive(Component)]
pub(crate) struct Pending;

/// The terrain is being built. The previous one, if any, stays in place meanwhile.
#[derive(Component)]
pub(crate) struct Building(Task<Built>);

/// Generated child of a terrain, despawned when the terrain is rebuilt.
#[derive(Component)]
pub(crate) struct Generated;

/// Assets to update when the style, the mask or the recipe changes.
#[derive(Component)]
pub(crate) struct TerrainAssets {
    /// The recipe this was built from.
    built: AnimeTerrain,
    map: Handle<Image>,
    surfaces: Handle<Image>,
    broad: Handle<Image>,
    heights: Handle<Image>,
    ground: Handle<GroundMaterial>,
    /// The same, open where the tunnels are.
    mouths: Handle<GroundMaterial>,
    sky: Handle<SkyMaterial>,
    road_materials: Vec<(RoadUniform, Handle<RoadMaterial>)>,
    road_parts: Vec<Entity>,
    plants: Vec<Entity>,
    grid: Arc<PlantGrid>,
    covers: Vec<BuiltCover>,
    /// Those of the far plants, by the plant they show.
    pictures: Vec<(PlantMesh, Handle<Image>)>,
}

/// The cover of a layer, kept as long as what it depends on does not change.
#[derive(Clone)]
struct BuiltCover {
    key: CoverKey,
    image: Handle<Image>,
    inhabited: Option<Arc<Vec<bool>>>,
}

#[derive(Clone, PartialEq)]
struct CoverKey {
    coverage: f32,
    patch_size: f32,
    painted: EditGrid<i8>,
    seed: u32,
}

impl CoverKey {
    fn new(layer: &ScatterLayer, seed: u32) -> Self {
        let ScatterLayer {
            coverage,
            patch_size,
            ref painted,
            ..
        } = *layer;
        Self {
            coverage,
            patch_size,
            painted: painted.clone(),
            seed,
        }
    }
}

/// What differs between two recipes.
#[derive(Debug, Default)]
struct Changes {
    /// The whole terrain must be computed again.
    everything: bool,
    areas: Vec<Rect>,
    roads: bool,
    layers: bool,
}

impl Changes {
    /// Only what needs no building changed, such as the props or the shafts of light.
    fn is_empty(&self) -> bool {
        !self.everything && self.areas.is_empty() && !self.roads && !self.layers
    }

    fn all() -> Self {
        Self {
            everything: true,
            areas: Vec::new(),
            roads: true,
            layers: true,
        }
    }

    fn between(old: &AnimeTerrain, new: &AnimeTerrain) -> Self {
        // Whatever is not handled below needs a complete build.
        let same = AnimeTerrain {
            landforms: new.landforms.clone(),
            sculpt: new.sculpt.clone(),
            paint: new.paint.clone(),
            roads: new.roads.clone(),
            road_plan: new.road_plan.clone(),
            layers: new.layers.clone(),
            props: new.props.clone(),
            light_shafts: new.light_shafts.clone(),
            ..old.clone()
        };
        if same != *new {
            return Self::all();
        }
        let mut areas = Vec::new();
        for (a, b) in [
            (&old.landforms, &new.landforms),
            (&new.landforms, &old.landforms),
        ] {
            let changed = a
                .iter()
                .enumerate()
                .filter(|(i, shape)| b.get(*i) != Some(shape));
            areas.extend(changed.map(|(_, shape)| shape.area()));
        }
        old.sculpt.changes(&new.sculpt, &mut areas);
        let reshaped = !areas.is_empty();
        old.paint.changes(&new.paint, &mut areas);
        Self {
            everything: false,
            areas,
            // Roads follow the ground.
            roads: (reshaped && !(new.roads.is_empty() && new.road_plan.is_empty()))
                || old.roads != new.roads
                || old.road_plan != new.road_plan,
            layers: old.layers != new.layers,
        }
    }
}

struct Recipe {
    terrain: AnimeTerrain,
    changes: Changes,
    height_image: Option<Image>,
    grass_image: Option<Image>,
    /// For each layer, if they changed.
    shapes: Vec<Shapes>,
    /// Those that are already built.
    covers: Vec<CoverKey>,
    pictures: Vec<PlantMesh>,
    old_roads: Option<Arc<RoadMap>>,
}

struct Built {
    terrain: AnimeTerrain,
    patches: Vec<Patch>,
    complete: Option<Complete>,
    /// If they changed.
    roads: Option<(Option<Arc<RoadMap>>, Vec<RoadPart>)>,
    layers: Option<(Vec<Shapes>, Vec<KeyedCover>)>,
    /// The new ones.
    pictures: Vec<(PlantMesh, Image)>,
}

type KeyedCover = (CoverKey, Option<LayerCover>);

/// A part of the terrain, computed again.
struct Patch {
    data: TerrainData,
    window: Window,
    map: Vec<u8>,
    surfaces: Vec<u8>,
    heights: Vec<u8>,
}

struct Complete {
    data: TerrainData,
    map: Image,
    surfaces: Image,
    broad: Image,
    heights: Image,
    tiles: Vec<(GroundTile, Mesh)>,
    surroundings: Option<Mesh>,
    grid: PlantGrid,
}

impl TerrainAssets {
    /// Every material of the ground.
    pub(crate) fn grounds(&self) -> [&Handle<GroundMaterial>; 2] {
        [&self.ground, &self.mouths]
    }

    /// What may have a hole is drawn even where it is hidden: only the tiles which need one.
    fn ground_of(
        &self,
        tile: &GroundTile,
        roads: Option<&RoadMap>,
    ) -> MeshMaterial3d<GroundMaterial> {
        let portals = roads.into_iter().flat_map(|roads| &roads.portals);
        let open = portals
            .map(PortalUniform::reach)
            .any(|(center, reach)| tile.is_near(center, reach));
        MeshMaterial3d(if open { &self.mouths } else { &self.ground }.clone())
    }
}

pub(crate) fn mark_changed(mut commands: Commands, changed: Query<Entity, Changed<AnimeTerrain>>) {
    for entity in &changed {
        commands.entity(entity).insert(Pending);
    }
}

type ToBuild<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static AnimeTerrain,
        Option<&'static mut TerrainAssets>,
        Option<&'static TerrainData>,
    ),
    (With<Pending>, Without<Building>),
>;

pub(crate) fn start_builds(
    mut commands: Commands,
    mut pending: ToBuild,
    mut library: PlantLibrary,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
) {
    for (entity, terrain, mut assets, data) in &mut pending {
        if let Some(path) = failed_image(terrain, &server) {
            error!("anime terrain {entity} cannot be built: {path} failed to load");
            commands.entity(entity).remove::<Pending>();
            continue;
        }
        let mut terrain = terrain.clone();
        terrain.repair();
        let terrain = &terrain;
        let changes = assets.as_ref().map_or_else(Changes::all, |assets| {
            Changes::between(&assets.built, terrain)
        });
        // Nothing to compute: no task, which would hold back the next edits.
        if let Some(assets) = &mut assets
            && changes.is_empty()
        {
            assets.built = terrain.clone();
            commands.entity(entity).remove::<Pending>();
            continue;
        }
        let assets = assets.map(|assets| &*assets.into_inner());
        let shapes = if changes.layers {
            // Asks for all the missing files at once.
            let shapes: Vec<_> = terrain
                .layers
                .iter()
                .map(|layer| library.shapes(layer))
                .collect();
            shapes.into_iter().collect::<Option<_>>()
        } else {
            Some(Vec::new())
        };
        let height_image = match &terrain.height {
            HeightSource::Image { image, .. } => images.get(image).cloned().map(Some),
            _ => Some(None),
        };
        let grass_image = match &terrain.grass {
            GrassSource::Image(image) => images.get(image).cloned().map(Some),
            _ => Some(None),
        };
        // `None` while something is loading.
        let (Some(shapes), Some(height_image), Some(grass_image)) =
            (shapes, height_image, grass_image)
        else {
            continue;
        };
        let covers = assets.into_iter().flat_map(|assets| &assets.covers);
        // A complete build forgets them.
        let pictures = assets.filter(|_| !changes.everything).into_iter();
        let pictures = pictures.flat_map(|assets| &assets.pictures);
        let pictures = pictures.map(|(mesh, _)| mesh.clone()).collect();
        let recipe = Recipe {
            terrain: terrain.clone(),
            changes,
            height_image,
            grass_image,
            shapes,
            covers: covers.map(|cover| cover.key.clone()).collect(),
            pictures,
            old_roads: data.and_then(|data| data.roads.clone()),
        };
        let task = AsyncComputeTaskPool::get().spawn(async move { build(recipe) });
        commands
            .entity(entity)
            .insert(Building(task))
            .remove::<Pending>();
    }
}

type InProgress<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Building,
        &'static AnimeTerrainStyle,
        Option<&'static Children>,
        Option<&'static mut TerrainData>,
        Option<&'static mut TerrainAssets>,
    ),
>;

#[allow(clippy::too_many_arguments)]
pub(crate) fn finish_builds(
    mut commands: Commands,
    mut building: InProgress,
    generated: Query<(), With<Generated>>,
    mut tiles: Query<(&mut GroundTile, &mut MeshMaterial3d<GroundMaterial>)>,
    mut around: Query<&mut Surroundings>,
    time: Res<Time>,
    mut layers: Query<&mut PlantLayer>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut ground_materials: ResMut<Assets<GroundMaterial>>,
    mut road_materials: ResMut<Assets<RoadMaterial>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    mut fall_materials: ResMut<Assets<FallMaterial>>,
    art: Res<TerrainArt>,
    view: Res<TerrainView>,
    mut updates: ResMut<MapUpdates>,
) {
    for (entity, mut task, style, children, mut data, mut assets) in &mut building {
        let Some(built) = check_ready(&mut task.0) else {
            continue;
        };
        commands.entity(entity).remove::<Building>();
        let Built {
            terrain,
            patches,
            complete,
            roads,
            layers: new_layers,
            pictures,
        } = built;

        let mut fresh = None;
        if let Some(Complete {
            data,
            map,
            surfaces,
            broad,
            heights,
            tiles,
            surroundings,
            grid,
        }) = complete
        {
            for child in children.into_iter().flatten() {
                if generated.contains(*child) {
                    commands.entity(*child).despawn();
                }
            }
            let [map, surfaces, broad] = [map, surfaces, broad].map(|image| images.add(image));
            let whole = GroundMaterial {
                style: StyleUniform::new(style, &data, *view),
                map: map.clone(),
                surfaces: surfaces.clone(),
                paint: art.paint.clone(),
                rock: art.rock.clone(),
                portals: default(),
                broad: broad.clone(),
                // See snow.rs.
                window: Vec4::ZERO,
                tracks: None,
            };
            let mouths = ground_materials.add(GroundMaterial {
                portals: PortalUniform::new(data.roads.as_deref()),
                ..whole.clone()
            });
            let ground = ground_materials.add(whole);
            let sky = sky_materials.add(SkyMaterial {
                style: StyleUniform::new(style, &data, *view),
                clouds: art.clouds.clone(),
                paint: art.paint.clone(),
                horizon: art.horizons[style.horizon.index().unwrap_or(0)].clone(),
            });
            let assets = TerrainAssets {
                built: terrain.clone(),
                map,
                surfaces,
                broad,
                heights: images.add(heights),
                ground: ground.clone(),
                mouths,
                sky: sky.clone(),
                road_materials: Vec::new(),
                road_parts: Vec::new(),
                plants: Vec::new(),
                grid: Arc::new(grid),
                covers: Vec::new(),
                pictures: Vec::new(),
            };
            commands.entity(entity).with_children(|parent| {
                for (tile, mesh) in tiles {
                    let mut tile = parent.spawn((
                        Generated,
                        assets.ground_of(&tile, data.roads.as_deref()),
                        tile,
                        Mesh3d(meshes.add(mesh)),
                        crate::ground::unmorphed(),
                    ));
                    if !terrain.ground_casts_shadows {
                        tile.insert(NotShadowCaster);
                    }
                }
                parent.spawn((
                    Generated,
                    Sky,
                    Mesh3d(meshes.add(sky::mesh())),
                    MeshMaterial3d(sky),
                    sky::visibility(style),
                    NoFrustumCulling,
                    NotShadowCaster,
                ));
                let drops = meshes.add(weather::mesh());
                for fall in Fall::ALL {
                    parent.spawn((
                        Generated,
                        fall,
                        Mesh3d(drops.clone()),
                        MeshMaterial3d(fall_materials.add(FallMaterial {
                            style: StyleUniform::new(style, &data, *view),
                            fall: fall.uniform(style),
                        })),
                        fall.visibility(style),
                        NoFrustumCulling,
                        NotShadowCaster,
                        NotShadowReceiver,
                    ));
                }
                if let Some(mesh) = surroundings {
                    parent.spawn((
                        Generated,
                        Surroundings::default(),
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(ground.clone()),
                        surroundings::visibility(style),
                        NotShadowCaster,
                    ));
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
            fresh = Some((data, assets));
        } else if let (Some(data), Some(assets)) = (&mut data, &mut assets) {
            if let Some((map, _)) = &roads {
                data.roads.clone_from(map);
            }
            if new_layers.is_some() {
                (data.far_tint, data.far_distance) = far_cover(&terrain);
            }
            let mut touched: Vec<Entity> = Vec::new();
            for patch in &patches {
                apply_patch(data, assets, patch);
                for child in children.into_iter().flatten() {
                    if let Ok(mut around) = around.get_mut(*child) {
                        around.touch(patch.window.vertices, data, time.elapsed_secs());
                    }
                }
                touched.extend(children.into_iter().flatten().filter(|child| {
                    tiles
                        .get(**child)
                        .is_ok_and(|(tile, _)| tile.touches(patch.window.vertices))
                }));
            }
            for tile in &touched {
                if let Ok((mut tile, _)) = tiles.get_mut(*tile) {
                    tile.measure(data);
                }
            }
            if !patches.is_empty() {
                for plants in &assets.plants {
                    if let Ok(mut layer) = layers.get_mut(*plants) {
                        layer.grid = assets.grid.clone();
                    }
                }
            }
            for Patch {
                window,
                map,
                surfaces,
                heights,
                ..
            } in patches
            {
                let around = broad::around(data, window.vertices);
                for (image, rect, pixels) in [
                    (&assets.map, window.texels, map),
                    (&assets.surfaces, window.texels, surfaces),
                    (&assets.broad, around, broad::bake(data, around)),
                    (&assets.heights, window.vertices, heights),
                ] {
                    updates.0.push(MapUpdate {
                        image: image.id(),
                        rect,
                        pixels,
                        age: 0,
                    });
                }
            }
            assets.built = terrain.clone();
        }

        let (data, assets) = match (&mut fresh, &data, &mut assets) {
            (Some((data, assets)), ..) => (&*data, assets),
            (None, Some(data), Some(assets)) => (&**data, &mut **assets),
            _ => continue,
        };
        let uniform = StyleUniform::new(style, data, *view);
        if let Some((_, parts)) = roads {
            let roads = data.roads.as_deref();
            if let Some(mut material) = ground_materials.get_mut(&assets.mouths) {
                material.portals = PortalUniform::new(roads);
            }
            for child in children.into_iter().flatten() {
                if let Ok((tile, mut material)) = tiles.get_mut(*child) {
                    material.set_if_neq(assets.ground_of(&tile, roads));
                }
            }
            for part in assets.road_parts.drain(..) {
                commands.entity(part).despawn();
            }
            // One material for each kind of road.
            let kinds = &mut assets.road_materials;
            kinds.clear();
            for RoadPart { road, mesh, stands } in parts {
                let known = kinds
                    .iter()
                    .find(|(kind, _)| *kind == road)
                    .map(|(_, m)| m.clone());
                let material = known.unwrap_or_else(|| {
                    let material = RoadMaterial {
                        style: uniform.clone(),
                        road: road.clone(),
                        paint: art.paint.clone(),
                    };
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
                assets.road_parts.push(part.id());
            }
        }
        if let Some((shapes, covers)) = new_layers {
            for ground in assets.grounds() {
                if let Some(mut material) = ground_materials.get_mut(ground) {
                    material.style = uniform.clone();
                }
            }
            for plants in assets.plants.drain(..) {
                commands.entity(plants).despawn();
            }
            let old = std::mem::take(&mut assets.covers);
            for (key, cover) in covers {
                let kept = old.iter().find(|old| cover.is_none() && old.key == key);
                assets.covers.push(kept.cloned().unwrap_or_else(|| {
                    // A single texel for the layers that are everywhere.
                    let (size, texels, inhabited) = match cover {
                        Some(LayerCover {
                            size,
                            texels,
                            inhabited,
                        }) => (size, texels, Some(Arc::new(inhabited))),
                        None => (UVec2::ONE, vec![255], None),
                    };
                    let image = images.add(texture(size, texels, TextureFormat::R8Unorm));
                    BuiltCover {
                        key,
                        image,
                        inhabited,
                    }
                }));
            }
            let new = pictures
                .into_iter()
                .map(|(mesh, image)| (mesh, images.add(image)));
            assets.pictures.extend(new);
            assets
                .pictures
                .retain(|(mesh, _)| terrain.layers.iter().any(|l| l.mesh == *mesh));
            for (index, shapes) in shapes.into_iter().enumerate() {
                let layer = plant_layer(entity, &terrain, index, shapes, data, assets, &art);
                if let Some(layer) = layer {
                    let layer = PlantLayer {
                        style: uniform.clone(),
                        haze_end: style.haze_range.y,
                        ..layer
                    };
                    let layer = commands.spawn((Generated, layer, ChildOf(entity)));
                    assets.plants.push(layer.id());
                }
            }
        }
        if let Some(fresh) = fresh {
            commands.entity(entity).insert(fresh);
        }
    }
}

/// `None` if the mesh of the layer cannot be used.
fn plant_layer(
    entity: Entity,
    terrain: &AnimeTerrain,
    index: usize,
    shapes: Shapes,
    data: &TerrainData,
    assets: &TerrainAssets,
    art: &TerrainArt,
) -> Option<PlantLayer> {
    let layer = &terrain.layers[index];
    let mut usable = [const { None }; LEVELS];
    for (to, shape) in usable.iter_mut().zip(shapes) {
        match shape.transpose() {
            Ok(shape) => *to = shape,
            Err(reason) => error!("anime terrain {entity}, layer {index}: {reason}"),
        }
    }
    let near = usable[0].as_ref()?;
    let (grid, cover) = (&assets.grid, &assets.covers[index]);
    let chunk_area = (data.size / grid.count.as_vec2()).element_product();
    let count = ((layer.density * chunk_area).round() as u32).clamp(1, 1 << 16);
    // Room for the widest, tallest, most bent plant.
    let up = near.height * layer.height * (1.0 + layer.size_variation) * 1.25;
    let side = near.radius * layer.width * (1.0 + layer.size_variation) * 2.5 + up * 1.5;
    let seed = layer_seed(terrain, index);
    let distances = Distances::new(layer);
    Some(PlantLayer {
        style: default(),
        haze_end: 0.0,
        distances,
        uniform: LayerUniform::new(layer, count, grid.count, data.cells, seed, near),
        map: assets.map.clone(),
        surfaces: assets.surfaces.clone(),
        heights: assets.heights.clone(),
        cover: cover.image.clone(),
        painting: if layer.mesh == PlantMesh::Rock {
            art.rock.clone()
        } else {
            art.leaves.clone()
        },
        picture: assets
            .pictures
            .iter()
            .find(|(mesh, _)| layer.far_mesh == Some(PlantMesh::Picture) && *mesh == layer.mesh)
            .map(|(_, image)| image.clone()),
        grid: grid.clone(),
        inhabited: cover.inhabited.clone(),
        shared: Arc::new(LayerData {
            size: data.size,
            count,
            meshes: LayerMeshes::new(usable.each_ref().map(Option::as_ref)),
            distances,
            margin: Vec2::new(side, up),
        }),
    })
}

/// Copies a part computed again into the terrain.
fn apply_patch(data: &mut TerrainData, assets: &mut TerrainAssets, patch: &Patch) {
    data.paste(&patch.data);
    let grid = Arc::make_mut(&mut assets.grid);
    let (count, cells) = (grid.count, data.cells);
    let vertices = patch.window.vertices;
    let from = (vertices.min * count / cells).saturating_sub(UVec2::ONE);
    let to = (vertices.max * count / cells + 1).min(count - 1);
    for z in from.y..=to.y {
        for x in from.x..=to.x {
            grid.heights[(z * count.x + x) as usize] = chunk_heights(data, UVec2::new(x, z), count);
        }
    }
}

/// Lowest and highest ground of a chunk of plants, widened to whole cells.
fn chunk_heights(data: &TerrainData, chunk: UVec2, count: UVec2) -> Vec2 {
    data.height_range(URect {
        min: chunk * data.cells / count,
        max: ((chunk + 1) * data.cells).map(|c| c + 1) / count + 1,
    })
}

/// Re-bakes the painted part of the map.
pub(crate) fn apply_painting(
    mut terrains: Query<(&mut TerrainData, &TerrainAssets), Changed<TerrainData>>,
    mut updates: ResMut<MapUpdates>,
) {
    for (mut data, assets) in &mut terrains {
        let Some(rect) = data.bypass_change_detection().dirty.take() else {
            continue;
        };
        let (pixels, _) = data.bake(rect);
        updates.0.push(MapUpdate {
            image: assets.map.id(),
            rect,
            pixels,
            age: 0,
        });
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn apply_style(
    terrains: Query<(
        Ref<AnimeTerrainStyle>,
        &TerrainData,
        &TerrainAssets,
        &Children,
    )>,
    mut around: Query<&mut Visibility, With<Surroundings>>,
    mut falls: Query<
        (&mut Visibility, &Fall, &MeshMaterial3d<FallMaterial>),
        Without<Surroundings>,
    >,
    mut skies: Query<&mut Visibility, (With<Sky>, Without<Surroundings>, Without<Fall>)>,
    mut fall_materials: ResMut<Assets<FallMaterial>>,
    view: Res<TerrainView>,
    mut ground_materials: ResMut<Assets<GroundMaterial>>,
    mut road_materials: ResMut<Assets<RoadMaterial>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    mut layers: Query<&mut PlantLayer>,
    art: Res<TerrainArt>,
) {
    for (style, data, assets, children) in &terrains {
        if !style.is_changed() && !view.is_changed() {
            continue;
        }
        for child in children {
            if let Ok(mut visibility) = around.get_mut(*child) {
                *visibility = surroundings::visibility(&style);
            }
            if let Ok(mut visibility) = skies.get_mut(*child) {
                *visibility = sky::visibility(&style);
            }
        }
        let uniform = StyleUniform::new(&style, data, *view);
        for child in children {
            if let Ok((mut visibility, fall, material)) = falls.get_mut(*child) {
                *visibility = fall.visibility(&style);
                if let Some(mut material) = fall_materials.get_mut(&material.0) {
                    material.style = uniform.clone();
                    material.fall = fall.uniform(&style);
                }
            }
        }
        for ground in assets.grounds() {
            if let Some(mut material) = ground_materials.get_mut(ground) {
                material.style = uniform.clone();
            }
        }
        if let Some(mut material) = sky_materials.get_mut(&assets.sky) {
            material.style = uniform.clone();
            material.horizon = art.horizons[style.horizon.index().unwrap_or(0)].clone();
        }
        for (_, road) in &assets.road_materials {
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

fn failed_image(terrain: &AnimeTerrain, server: &AssetServer) -> Option<String> {
    let mut ids = Vec::new();
    if let HeightSource::Image { image, .. } = &terrain.height {
        ids.push(image.id());
    }
    if let GrassSource::Image(image) = &terrain.grass {
        ids.push(image.id());
    }
    ids.into_iter()
        .find(|id| {
            server
                .get_load_state(*id)
                .is_some_and(|state| state.is_failed())
        })
        .map(|id| {
            server
                .get_path(id)
                .map_or("an image".into(), |path| path.to_string())
        })
}

fn build(recipe: Recipe) -> Built {
    let Recipe {
        terrain,
        changes,
        height_image,
        grass_image,
        shapes,
        covers,
        pictures,
        old_roads,
    } = recipe;
    let mut site = Site::new(&terrain, height_image.as_ref(), grass_image.as_ref());
    let Changes {
        everything,
        mut areas,
        roads: mut roads_changed,
        layers,
    } = changes;

    if roads_changed {
        site.lay_roads();
        if !everything {
            roads_changed = old_roads != site.roads;
            RoadMap::changes(old_roads.as_deref(), site.roads.as_deref(), &mut areas);
        }
    } else {
        site.roads = old_roads;
    }

    let complete = everything.then(|| complete(&site, &terrain));
    let patches = merge(areas).into_iter().filter_map(|area| {
        let window = site.window(area)?;
        let data = site.build(window);
        let (map, surfaces) = bake(&data, window.texels);
        let heights = bytemuck::cast_slice(&data.heights.values).to_vec();
        Some(Patch {
            data,
            window,
            map,
            surfaces,
            heights,
        })
    });
    let patches = patches.collect();
    let roads = roads_changed.then(|| {
        let parts = site
            .roads
            .as_ref()
            .map_or(Vec::new(), |roads| road_parts(roads));
        (site.roads.clone(), parts)
    });
    let pictures = if layers {
        new_pictures(&terrain, &shapes, pictures)
    } else {
        Vec::new()
    };
    let layers = layers.then(|| {
        let count = chunk_count(&site, &terrain);
        let new_covers = terrain.layers.iter().enumerate().map(|(index, layer)| {
            let seed = layer_seed(&terrain, index);
            let key = CoverKey::new(layer, seed);
            let known = !everything && covers.contains(&key);
            let cover = if known {
                None
            } else {
                LayerCover::new(layer, site.size, count, seed)
            };
            (key, cover)
        });
        (shapes, new_covers.collect())
    });
    Built {
        patches,
        complete,
        roads,
        layers,
        pictures,
        terrain,
    }
}

/// Those of the plants that need some, and are not in `known`.
fn new_pictures(
    terrain: &AnimeTerrain,
    shapes: &[Shapes],
    mut known: Vec<PlantMesh>,
) -> Vec<(PlantMesh, Image)> {
    let mut pictures = Vec::new();
    for (layer, shapes) in terrain.layers.iter().zip(shapes) {
        if layer.far_mesh != Some(PlantMesh::Picture) || known.contains(&layer.mesh) {
            continue;
        }
        if let Some(Ok(near)) = &shapes[0] {
            known.push(layer.mesh.clone());
            pictures.push((layer.mesh.clone(), pictures::atlas(near)));
        }
    }
    pictures
}

fn chunk_count(site: &Site, terrain: &AnimeTerrain) -> UVec2 {
    let count = (site.size / terrain.chunk_size.max(0.1)).round().as_uvec2();
    count.clamp(UVec2::ONE, site.cells)
}

fn complete(site: &Site, terrain: &AnimeTerrain) -> Complete {
    let everything = site.everything();
    let data = site.build(everything);
    let (map, surfaces) = bake(&data, everything.texels);

    let mut tiles: Vec<_> = GroundTile::all(&data)
        .into_iter()
        .map(|tile| (tile, None))
        .collect();
    in_parallel(tiles.iter_mut(), |(tile, mesh)| {
        *mesh = Some(tile.coarse_mesh(&data))
    });
    let tiles = tiles
        .into_iter()
        .filter_map(|(tile, mesh)| Some((tile, mesh?)))
        .collect();

    let count = chunk_count(site, terrain);
    let mut ranges = vec![Vec2::ZERO; (count.x * count.y) as usize];
    in_parallel(ranges.chunks_mut(count.x as usize).zip(0..), |(row, z)| {
        for (x, range) in (0..).zip(row) {
            *range = chunk_heights(&data, UVec2::new(x, z), count);
        }
    });
    let heights = bytemuck::cast_slice(&data.heights.values).to_vec();
    Complete {
        map: texture(data.resolution, map, TextureFormat::Rgba8Unorm),
        surfaces: texture(data.resolution, surfaces, TextureFormat::Rgba8Unorm),
        broad: texture(
            broad::size(&data),
            broad::bake(
                &data,
                URect {
                    min: UVec2::ZERO,
                    max: broad::size(&data),
                },
            ),
            TextureFormat::Rgba8Unorm,
        ),
        heights: texture(data.cells + 1, heights, TextureFormat::R32Float),
        tiles,
        // Nothing goes on beyond a sea.
        surroundings: (!data.sea).then(|| surroundings::mesh(&data)),
        grid: PlantGrid {
            count,
            heights: ranges,
        },
        data,
    }
}

/// [`TerrainData::bake`], on several cores.
fn bake(data: &TerrainData, rect: URect) -> (Vec<u8>, Vec<u8>) {
    const STRIP: usize = 32;
    let row = rect.width() as usize * 4;
    let mut map = vec![0; row * rect.height() as usize];
    let mut surfaces = map.clone();
    let strips = map
        .chunks_mut(row * STRIP)
        .zip(surfaces.chunks_mut(row * STRIP))
        .enumerate();
    in_parallel(strips, |(job, (map, surfaces))| {
        let y = rect.min.y + (job * STRIP) as u32;
        let strip = URect::new(
            rect.min.x,
            y,
            rect.max.x,
            (y + STRIP as u32).min(rect.max.y),
        );
        let (a, b) = data.bake(strip);
        map.copy_from_slice(&a);
        surfaces.copy_from_slice(&b);
    });
    (map, surfaces)
}

/// Joins the rectangles that overlap enough for it to save some work.
fn merge(mut areas: Vec<Rect>) -> Vec<Rect> {
    let size = |r: Rect| r.width() * r.height();
    let mut i = 0;
    while i < areas.len() {
        let joined = (i + 1..areas.len())
            .find(|j| size(areas[i].union(areas[*j])) <= (size(areas[i]) + size(areas[*j])) * 1.05);
        if let Some(j) = joined {
            let other = areas.swap_remove(j);
            areas[i] = areas[i].union(other);
            // It may now reach others.
            i = 0;
        } else {
            i += 1;
        }
    }
    areas
}

fn texture(size: UVec2, texels: Vec<u8>, format: TextureFormat) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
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

#[cfg(test)]
mod fuzz;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Landform, LandformKind};

    #[test]
    fn only_what_changed_is_built() {
        let old = AnimeTerrain::default();
        let nothing = Changes::between(&old, &old.clone());
        assert!(
            !nothing.everything && nothing.areas.is_empty() && !nothing.roads && !nothing.layers
        );

        let mut new = old.clone();
        new.landforms
            .push(Landform::new(LandformKind::Hill, Vec2::ZERO));
        let hill = Changes::between(&old, &new);
        assert!(!hill.everything && hill.areas == [new.landforms[0].area()] && !hill.layers);
        // Moved: both places.
        let mut moved = new.clone();
        moved.landforms[0].center.x += 30.0;
        assert_eq!(Changes::between(&new, &moved).areas.len(), 2);

        new.layers[0].density = 3.0;
        assert!(Changes::between(&old, &new).layers);
        assert!(
            Changes::between(
                &old,
                &AnimeTerrain {
                    seed: 5,
                    ..old.clone()
                }
            )
            .everything
        );
    }

    #[test]
    fn areas_merge_only_when_close() {
        let square = |x: f32| Rect::from_center_size(Vec2::new(x, 0.0), Vec2::splat(10.0));
        assert_eq!(
            merge(vec![square(0.0), square(500.0), square(2.0), square(4.0)]).len(),
            2
        );
    }
}
