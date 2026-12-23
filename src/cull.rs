//! Draws the plants. For each camera, the CPU lists the chunks in view, a compute
//! shader places their plants and keeps those that can be seen, then one indirect draw
//! per mesh draws the survivors. Trees go through it once more for each shadow map.
//! A camera with a depth prepass gets them in it too, drawn by the same vertex shader.

use std::{borrow::Cow, mem, sync::Arc};

use bevy::{
    camera::visibility::RenderLayers,
    core_pipeline::{
        Core3d, Core3dSystems,
        core_3d::{CORE_3D_DEPTH_FORMAT, Opaque3d, Opaque3dBatchSetKey, Opaque3dBinKey},
        prepass::{
            Opaque3dPrepass, OpaqueNoLightmap3dBatchSetKey, OpaqueNoLightmap3dBinKey,
            prepass_target_descriptors,
        },
    },
    ecs::{
        query::ROQueryItem,
        system::{SystemParamItem, lifetimeless::*},
    },
    mesh::{Indices, MeshVertexBufferLayouts, PrimitiveTopology, VertexBufferLayout},
    pbr::{
        MeshPipeline, MeshPipelineKey, MeshPipelineSystems, PrepassPipeline, SetMeshViewBindGroup,
        SetMeshViewBindingArrayBindGroup, SetPrepassViewBindGroup, SetPrepassViewEmptyBindGroup,
        ShadowView, ViewKeyCache, ViewKeyPrepassCache, ViewLightEntities,
    },
    platform::collections::{HashMap, HashSet},
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems,
        diagnostic::RecordDiagnostics,
        mesh::allocator::MeshSlabs,
        render_asset::RenderAssets,
        render_phase::{
            AddRenderCommand, BinnedRenderPhaseType, DrawFunctions, InputUniformIndex, PhaseItem,
            RenderCommand, RenderCommandResult, SetItemPipeline, TrackedRenderPass,
            ViewBinnedRenderPhases,
        },
        render_resource::{
            binding_types::{
                sampler, storage_buffer_read_only_sized, storage_buffer_sized, texture_2d,
                uniform_buffer,
            },
            *,
        },
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        sync_world::MainEntity,
        texture::GpuImage,
        view::{ExtractedView, RetainedViewEntity},
    },
};

use crate::{
    inspect,
    material::{LayerUniform, StyleUniform},
    plants::{Job, LEVELS, LayerData, PlantLayer},
};

const CULL_SHADER: &str = "embedded://bevy_anime_terrain/shaders/cull.wesl";
const PLANT_SHADER: &str = "embedded://bevy_anime_terrain/shaders/plant.wesl";
const SHADOW_SHADER: &str = "embedded://bevy_anime_terrain/shaders/plant_shadow.wesl";

/// Bytes of a `Plant` in plant_field.wesl.
const PLANT_SIZE: u64 = 32;
/// Words, and bytes, of the arguments of an indirect draw.
const ARGS: usize = 5;
const ARGS_SIZE: u64 = ARGS as u64 * 4;
/// Workgroups along X in a dispatch. Same value in cull.wesl.
const DISPATCH_WIDTH: u32 = 256;

pub(crate) fn plugin(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<ExtractedLayers>()
        .init_resource::<PlantBuffers>()
        .add_render_command::<Opaque3d, DrawPlantLayer>()
        .add_render_command::<Opaque3dPrepass, DrawPlantPrepass>()
        .add_systems(RenderStartup, init_pipeline.after(MeshPipelineSystems))
        .add_systems(ExtractSchedule, extract_layers)
        .add_systems(
            Render,
            (
                (queue_plants, queue_prepass).in_set(RenderSystems::Queue),
                prepare_plants.in_set(RenderSystems::PrepareBindGroups),
            ),
        )
        .add_systems(
            Core3d,
            (
                // The prepass needs the plants already placed.
                cull_plants.before(Core3dSystems::Prepass),
                draw_shadows
                    .after(Core3dSystems::Prepass)
                    .before(Core3dSystems::MainPass),
            ),
        );
}

/// Mirrors `Field` in plant_field.wesl.
#[derive(ShaderType, Clone, Debug, Default)]
struct FieldUniform {
    style: StyleUniform,
    layer: LayerUniform,
    world_from_local: Mat4,
    planes: [Vec4; 5],
    eye: Vec4,
    /// First plant of each mesh in the buffer of survivors, and number of jobs.
    starts: UVec4,
    bunches: UVec4,
    bunches2: UVec4,
    scales: Vec4,
    /// Where the middle and far meshes start, and by how much each plant changes early
    /// or late.
    fades: Vec4,
    clip: Mat4,
}

struct ExtractedLayer {
    layer: PlantLayer,
    world_from_local: Mat4,
}

#[derive(Resource, Default)]
struct ExtractedLayers(HashMap<MainEntity, ExtractedLayer>);

fn extract_layers(
    mut extracted: ResMut<ExtractedLayers>,
    layers: Extract<Query<(Entity, &PlantLayer, &GlobalTransform, &InheritedVisibility)>>,
) {
    extracted.0.clear();
    for (entity, layer, transform, visibility) in &layers {
        if visibility.get() {
            let world_from_local = transform.to_matrix();
            let layer = layer.clone();
            extracted.0.insert(
                entity.into(),
                ExtractedLayer {
                    layer,
                    world_from_local,
                },
            );
        }
    }
}

#[derive(Resource)]
struct PlantPipeline {
    mesh_pipeline: MeshPipeline,
    vertex_layouts: MeshVertexBufferLayouts,
    shader: Handle<Shader>,
    cull_layout: BindGroupLayoutDescriptor,
    draw_layout: BindGroupLayoutDescriptor,
    cull: CachedComputePipelineId,
    shadow: CachedRenderPipelineId,
    /// With holes or not, then whether the shader needs the triangles.
    draw: HashMap<(MeshPipelineKey, bool, bool), CachedRenderPipelineId>,
    /// For the depth prepass: with holes or not.
    prepass: HashMap<(MeshPipelineKey, bool), CachedRenderPipelineId>,
}

fn init_pipeline(
    mut commands: Commands,
    mesh_pipeline: Res<MeshPipeline>,
    server: Res<AssetServer>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
) {
    let float = |filterable| texture_2d(TextureSampleType::Float { filterable });
    let cull_layout = BindGroupLayoutDescriptor::new(
        "plant culling",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<FieldUniform>(false),
                float(true),
                sampler(SamplerBindingType::Filtering),
                float(true),
                float(false),
                float(true),
                storage_buffer_read_only_sized(false, None),
                storage_buffer_sized(false, None),
                storage_buffer_sized(false, None),
            ),
        ),
    );
    let draw_layout = BindGroupLayoutDescriptor::new(
        "plants",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::VERTEX,
            (
                (
                    0,
                    uniform_buffer::<FieldUniform>(false).visibility(ShaderStages::VERTEX_FRAGMENT),
                ),
                (1, storage_buffer_read_only_sized(false, None)),
                (2, storage_buffer_read_only_sized(false, None)),
                (3, float(true).visibility(ShaderStages::FRAGMENT)),
                (
                    4,
                    sampler(SamplerBindingType::Filtering).visibility(ShaderStages::FRAGMENT),
                ),
                (5, float(true).visibility(ShaderStages::FRAGMENT)),
                (
                    6,
                    sampler(SamplerBindingType::Filtering).visibility(ShaderStages::FRAGMENT),
                ),
            ),
        ),
    );
    let cull = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("plant culling".into()),
        layout: vec![cull_layout.clone()],
        shader: server.load(CULL_SHADER),
        entry_point: Some(Cow::from("cull")),
        ..default()
    });
    let shadow_shader: Handle<Shader> = server.load(SHADOW_SHADER);
    let shadow = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("plant shadows".into()),
        layout: vec![draw_layout.clone()],
        vertex: VertexState {
            shader: shadow_shader.clone(),
            entry_point: Some("vertex".into()),
            buffers: vec![vertex_layout()],
            ..default()
        },
        fragment: Some(FragmentState {
            shader: shadow_shader,
            entry_point: Some("fragment".into()),
            ..default()
        }),
        primitive: PrimitiveState {
            cull_mode: None,
            // What is between the sun and the view casts shadows too.
            unclipped_depth: device.features().contains(WgpuFeatures::DEPTH_CLIP_CONTROL),
            ..default()
        },
        // The same as those of Bevy, in prepass/mod.rs.
        depth_stencil: Some(DepthStencilState {
            format: CORE_3D_DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::GreaterEqual),
            stencil: default(),
            bias: default(),
        }),
        ..default()
    });
    commands.insert_resource(PlantPipeline {
        mesh_pipeline: mesh_pipeline.clone(),
        vertex_layouts: default(),
        shader: server.load(PLANT_SHADER),
        cull_layout,
        draw_layout,
        cull,
        shadow,
        draw: default(),
        prepass: default(),
    });
}

/// That of `PlantVertex`.
fn vertex_layout() -> VertexBufferLayout {
    let formats = [
        VertexFormat::Sint16x4,
        VertexFormat::Unorm8x4,
        VertexFormat::Sint8x4,
    ];
    VertexBufferLayout::from_vertex_formats(VertexStepMode::Vertex, formats)
}

impl PlantPipeline {
    /// The pipeline Bevy would use for an opaque mesh in this view, with our shader,
    /// buffers and bind group.
    fn draw_pipeline(
        &mut self,
        view_key: MeshPipelineKey,
        holes: bool,
        triangles: bool,
        cache: &PipelineCache,
    ) -> Option<CachedRenderPipelineId> {
        if let Some(id) = self.draw.get(&(view_key, holes, triangles)) {
            return Some(*id);
        }
        let key = view_key
            | MeshPipelineKey::from_primitive_topology_and_strip_index(
                PrimitiveTopology::TriangleList,
                Some(IndexFormat::Uint32),
            );
        // Only there to satisfy `specialize`.
        let layout = Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; 3])
            .with_inserted_indices(Indices::U32(vec![0, 1, 2]))
            .get_mesh_vertex_buffer_layout(&mut self.vertex_layouts);
        let mut pipeline = match self.mesh_pipeline.specialize(key, &layout) {
            Ok(pipeline) => pipeline,
            Err(error) => {
                error!("cannot draw the plants: {error}");
                return None;
            }
        };
        pipeline.label = Some("plants".into());
        pipeline.layout.truncate(2);
        pipeline.layout.push(self.draw_layout.clone());
        pipeline.vertex.shader = self.shader.clone();
        pipeline.vertex.entry_point = Some("vertex".into());
        pipeline.vertex.buffers = vec![vertex_layout()];
        pipeline.primitive.cull_mode = None;
        if let Some(fragment) = &mut pipeline.fragment {
            fragment.shader = self.shader.clone();
            // Holes make the rest slower to draw.
            let entry = if holes { "fragment_cutout" } else { "fragment" };
            fragment.entry_point = Some(entry.into());
            if triangles {
                fragment.shader_defs.push(inspect::shader_def());
            }
        }
        // Smooths the edge of the leaves.
        pipeline.multisample.alpha_to_coverage_enabled = holes && pipeline.multisample.count > 1;
        let id = cache.queue_render_pipeline(pipeline);
        self.draw.insert((view_key, holes, triangles), id);
        Some(id)
    }
}

impl PlantPipeline {
    /// The pipeline of the depth prepass, with the targets Bevy gives to this view: the
    /// same as in `PrepassPipeline::specialize`.
    fn prepass_pipeline(
        &mut self,
        prepass: &PrepassPipeline,
        view_key: MeshPipelineKey,
        holes: bool,
        cache: &PipelineCache,
    ) -> CachedRenderPipelineId {
        let normals = view_key.contains(MeshPipelineKey::NORMAL_PREPASS);
        let motion = view_key.contains(MeshPipelineKey::MOTION_VECTOR_PREPASS);
        let key = view_key
            & (MeshPipelineKey::NORMAL_PREPASS
                | MeshPipelineKey::MOTION_VECTOR_PREPASS
                | MeshPipelineKey::MSAA_RESERVED_BITS);
        *self.prepass.entry((key, holes)).or_insert_with(|| {
            let mut shader_defs: Vec<bevy::shader::ShaderDefVal> = Vec::new();
            if normals {
                shader_defs.push("NORMAL_PREPASS".into());
            }
            if motion {
                shader_defs.push("MOTION_VECTOR_PREPASS".into());
            }
            let mut targets = prepass_target_descriptors(normals, motion, false);
            if targets.iter().all(Option::is_none) {
                targets.clear();
            }
            let entry = match (holes, targets.is_empty()) {
                (true, true) => Some("prepass_depth_cutout"),
                (true, false) => Some("prepass_cutout"),
                (false, false) => Some("prepass_fragment"),
                // Depth only: no fragment shader at all.
                (false, true) => None,
            };
            let view_layout = if motion {
                prepass.view_layout_motion_vectors.clone()
            } else {
                prepass.view_layout_no_motion_vectors.clone()
            };
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("plant prepass".into()),
                layout: vec![
                    view_layout,
                    prepass.empty_layout.clone(),
                    self.draw_layout.clone(),
                ],
                vertex: VertexState {
                    shader: self.shader.clone(),
                    shader_defs: shader_defs.clone(),
                    entry_point: Some("prepass_vertex".into()),
                    buffers: vec![vertex_layout()],
                    ..default()
                },
                fragment: entry.map(|entry| FragmentState {
                    shader: self.shader.clone(),
                    shader_defs,
                    entry_point: Some(entry.into()),
                    targets,
                    ..default()
                }),
                primitive: PrimitiveState {
                    cull_mode: None,
                    ..default()
                },
                // The same as those of Bevy, in prepass/mod.rs.
                depth_stencil: Some(DepthStencilState {
                    format: CORE_3D_DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(CompareFunction::GreaterEqual),
                    stencil: default(),
                    bias: default(),
                }),
                multisample: MultisampleState {
                    count: view_key.msaa_samples(),
                    ..default()
                },
                ..default()
            })
        })
    }
}

type DrawPlantPrepass = (
    SetItemPipeline,
    SetPrepassViewBindGroup<0>,
    SetPrepassViewEmptyBindGroup<1>,
    DrawPlants,
);

/// Adds one item per layer to the depth prepass of each view that has one.
#[allow(clippy::too_many_arguments)]
fn queue_prepass(
    mut pipeline: ResMut<PlantPipeline>,
    prepass: Res<PrepassPipeline>,
    cache: Res<PipelineCache>,
    keys: Res<ViewKeyPrepassCache>,
    layers: Res<ExtractedLayers>,
    draw_functions: Res<DrawFunctions<Opaque3dPrepass>>,
    mut phases: ResMut<ViewBinnedRenderPhases<Opaque3dPrepass>>,
    views: Query<(&ExtractedView, Option<&RenderLayers>)>,
    mut queued: Local<HashSet<(RetainedViewEntity, MainEntity)>>,
) {
    for (view, entity) in queued.drain() {
        if let Some(phase) = phases.get_mut(&view) {
            phase.remove(entity);
        }
    }
    let draw_function = draw_functions.read().id::<DrawPlantPrepass>();
    for (view, render_layers) in &views {
        let id = view.retained_view_entity;
        let (Some(phase), Some(key)) = (phases.get_mut(&id), keys.get(&id)) else {
            continue;
        };
        // The plants are drawn forward: they have nothing to give a deferred G-buffer.
        if key.contains(MeshPipelineKey::DEFERRED_PREPASS) {
            continue;
        }
        if !render_layers.is_none_or(|layers| layers.intersects(&RenderLayers::default())) {
            continue;
        }
        for (entity, layer) in &layers.0 {
            let holes = layer.layer.picture.is_some() || layer.layer.shared.meshes.cards;
            let pipeline = pipeline.prepass_pipeline(&prepass, *key, holes, &cache);
            phase.add(
                OpaqueNoLightmap3dBatchSetKey {
                    draw_function,
                    pipeline,
                    material_bind_group_index: None,
                    slabs: MeshSlabs::default(),
                },
                OpaqueNoLightmap3dBinKey {
                    asset_id: AssetId::<Mesh>::default().untyped(),
                },
                (Entity::PLACEHOLDER, *entity),
                InputUniformIndex::default(),
                BinnedRenderPhaseType::NonMesh,
            );
            queued.insert((id, *entity));
        }
    }
}

type DrawPlantLayer = (
    SetItemPipeline,
    SetMeshViewBindGroup<0>,
    SetMeshViewBindingArrayBindGroup<1>,
    DrawPlants,
);

/// Adds one item per layer to the opaque phase of each view.
#[allow(clippy::too_many_arguments)]
fn queue_plants(
    mut pipeline: ResMut<PlantPipeline>,
    cache: Res<PipelineCache>,
    keys: Res<ViewKeyCache>,
    layers: Res<ExtractedLayers>,
    draw_functions: Res<DrawFunctions<Opaque3d>>,
    mut phases: ResMut<ViewBinnedRenderPhases<Opaque3d>>,
    views: Query<(&ExtractedView, Option<&RenderLayers>)>,
    mut queued: Local<HashSet<(RetainedViewEntity, MainEntity)>>,
) {
    // Bins are kept from one frame to the next.
    for (view, entity) in queued.drain() {
        if let Some(phase) = phases.get_mut(&view) {
            phase.remove(entity);
        }
    }
    let draw_function = draw_functions.read().id::<DrawPlantLayer>();
    for (view, render_layers) in &views {
        let id = view.retained_view_entity;
        let (Some(phase), Some(key)) = (phases.get_mut(&id), keys.get(&id)) else {
            continue;
        };
        if !render_layers.is_none_or(|layers| layers.intersects(&RenderLayers::default())) {
            continue;
        }
        for (entity, layer) in &layers.0 {
            let holes = layer.layer.picture.is_some() || layer.layer.shared.meshes.cards;
            let triangles = layer.layer.style.triangles();
            let Some(pipeline) = pipeline.draw_pipeline(*key, holes, triangles, &cache) else {
                continue;
            };
            phase.add(
                Opaque3dBatchSetKey {
                    draw_function,
                    pipeline,
                    material_bind_group_index: None,
                    lightmap_slab: None,
                    slabs: MeshSlabs::default(),
                },
                Opaque3dBinKey {
                    asset_id: AssetId::<Mesh>::default().untyped(),
                },
                (Entity::PLACEHOLDER, *entity),
                InputUniformIndex::default(),
                BinnedRenderPhaseType::NonMesh,
            );
            queued.insert((id, *entity));
        }
    }
}

/// Meshes of a layer, uploaded once.
struct MeshBuffers {
    source: Arc<LayerData>,
    vertices: Buffer,
    indices: Buffer,
}

/// What a view needs to draw a layer, refilled every frame.
struct ViewBuffers {
    field: UniformBuffer<FieldUniform>,
    jobs: RawBufferVec<Job>,
    args: RawBufferVec<u32>,
    survivors: Option<Buffer>,
    /// Whether each mesh may be needed.
    used: [bool; LEVELS],
    bind_groups: Option<[BindGroup; 2]>,
}

impl Default for ViewBuffers {
    fn default() -> Self {
        Self {
            field: default(),
            jobs: RawBufferVec::new(BufferUsages::STORAGE),
            args: RawBufferVec::new(BufferUsages::STORAGE | BufferUsages::INDIRECT),
            survivors: None,
            used: default(),
            bind_groups: None,
        }
    }
}

#[derive(Resource, Default)]
struct PlantBuffers {
    meshes: HashMap<MainEntity, MeshBuffers>,
    views: HashMap<(RetainedViewEntity, MainEntity), ViewBuffers>,
}

/// Left, right, bottom, top and near planes. Points in view are on their positive side.
fn frustum_planes(clip_from_local: Mat4) -> [Vec4; 5] {
    let [x, y, z, w] = [0, 1, 2, 3].map(|i| clip_from_local.row(i));
    [w + x, w - x, w + y, w - y, w - z].map(|p| p / p.truncate().length().max(1e-9))
}

#[allow(clippy::too_many_arguments)]
fn prepare_plants(
    mut buffers: ResMut<PlantBuffers>,
    layers: Res<ExtractedLayers>,
    pipeline: Res<PlantPipeline>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    phases: Res<ViewBinnedRenderPhases<Opaque3d>>,
    views: Query<(&ExtractedView, Option<&ViewLightEntities>)>,
    lights: Query<&ExtractedView, With<ShadowView>>,
    time: Res<Time>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let PlantBuffers {
        meshes,
        views: view_buffers,
    } = &mut *buffers;
    meshes.retain(|entity, mesh| {
        let layer = layers.0.get(entity);
        layer.is_some_and(|l| Arc::ptr_eq(&l.layer.shared, &mesh.source))
    });
    let mut previous = mem::take(view_buffers);

    let clip_of = |view: &ExtractedView| {
        view.clip_from_world.unwrap_or_else(|| {
            view.clip_from_view * Mat4::from(view.world_from_view.affine().inverse())
        })
    };
    // The cameras, and the shadow maps of their sun, seen from the same place: a plant
    // and its shadow are then always the same.
    let mut targets = Vec::new();
    for (view, shadows) in &views {
        // Shadow maps are views too.
        if !phases.contains_key(&view.retained_view_entity) {
            continue;
        }
        let eye = view.world_from_view.translation();
        let orthographic = view.clip_from_view.w_axis.w == 1.0;
        targets.push((
            view.retained_view_entity,
            clip_of(view),
            eye,
            orthographic,
            false,
        ));
        for light in shadows.iter().flat_map(|shadows| &shadows.lights) {
            if let Ok(light) = lights.get(*light) {
                targets.push((
                    light.retained_view_entity,
                    clip_of(light),
                    eye,
                    orthographic,
                    true,
                ));
            }
        }
    }

    for (view_id, clip_from_world, eye, orthographic, shadow) in targets {
        for (
            entity,
            ExtractedLayer {
                layer,
                world_from_local,
            },
        ) in &layers.0
        {
            if shadow && !layer.uniform.casts_shadows() {
                continue;
            }
            let data = &layer.shared;
            let mut to = previous.remove(&(view_id, *entity)).unwrap_or_default();
            to.bind_groups = None;

            let mut planes = frustum_planes(clip_from_world * *world_from_local);
            if shadow {
                // A tree behind the sun side of the map still casts its shadow in it.
                planes[4] = Vec4::W;
            }
            let eye = world_from_local.inverse().transform_point3(eye);
            // Nothing can be told apart beyond the haze.
            let range = layer.distances.end.min(layer.haze_end);
            to.jobs.clear();
            let capacity = layer.plan(eye, &planes, range, shadow, to.jobs.values_mut());

            let mut total = 0;
            let (mut starts, mut bunches) = ([0; LEVELS], [1; LEVELS]);
            to.args.clear();
            for level in 0..LEVELS {
                let range = data.meshes.ranges[level].unwrap_or_default();
                to.used[level] = capacity[level] > 0;
                starts[level] = total;
                bunches[level] = range.bunch.max(1);
                // The shader counts the instances.
                to.args.extend([
                    range.index_count,
                    0,
                    range.first_index,
                    range.base_vertex,
                    0,
                ]);
                total += capacity[level];
            }
            // Number of survivors, also counted by the shader.
            to.args.extend([0; LEVELS]);

            let textures =
                [&layer.map, &layer.surfaces, &layer.heights, &layer.cover].map(|h| images.get(h));
            // Any texture will do for those that do not read it.
            let picture = images.get(layer.picture.as_ref().unwrap_or(&layer.map));
            let painting = images.get(&layer.painting);
            if let (
                [Some(map), Some(surfaces), Some(heights), Some(cover)],
                Some(picture),
                Some(painting),
                1..,
            ) = (textures, picture, painting, total)
            {
                meshes.entry(*entity).or_insert_with(|| {
                    let upload = |label, contents, usage| {
                        let label = Some(label);
                        device.create_buffer_with_data(&BufferInitDescriptor {
                            label,
                            contents,
                            usage,
                        })
                    };
                    let vertices = bytemuck::cast_slice(&data.meshes.vertices);
                    let indices = bytemuck::cast_slice(&data.meshes.indices);
                    MeshBuffers {
                        source: data.clone(),
                        vertices: upload("plant vertices", vertices, BufferUsages::VERTEX),
                        indices: upload("plant indices", indices, BufferUsages::INDEX),
                    }
                });

                to.field.set(FieldUniform {
                    style: layer.style.clone(),
                    layer: layer.uniform.clone(),
                    world_from_local: *world_from_local,
                    planes,
                    // Hills hide plants from a point, not from the parallel rays of an
                    // orthographic camera. That camera is rare: just skip the test.
                    // Nor do they stop shadows.
                    eye: eye.extend(f32::from(!orthographic && !shadow)),
                    starts: UVec4::new(starts[0], starts[1], starts[2], to.jobs.len() as u32),
                    bunches: UVec4::new(
                        bunches[0],
                        bunches[1],
                        bunches[2],
                        u32::from(layer.picture.is_some()),
                    ),
                    bunches2: UVec4::X * u32::from(data.meshes.painted),
                    scales: Vec3::from(data.meshes.scales).extend(0.0),
                    fades: data.meshes.fades(layer.distances.starts),
                    clip: clip_from_world,
                });
                to.field
                    .get_mut()
                    .layer
                    .set(time.elapsed_secs_wrapped(), &layer.distances);
                to.field.write_buffer(&device, &queue);
                to.jobs.write_buffer(&device, &queue);
                to.args.write_buffer(&device, &queue);

                let size = total as u64 * PLANT_SIZE;
                if to
                    .survivors
                    .as_ref()
                    .is_none_or(|buffer| buffer.size() < size)
                {
                    to.survivors = Some(device.create_buffer(&BufferDescriptor {
                        label: Some("visible plants"),
                        // With some room, not to grow at each step of the camera.
                        size: (total as u64 * 5 / 4).next_multiple_of(1024) * PLANT_SIZE,
                        usage: BufferUsages::STORAGE,
                        mapped_at_creation: false,
                    }));
                }
                if let (Some(field), Some(jobs), Some(args), Some(survivors)) = (
                    to.field.binding(),
                    to.jobs.binding(),
                    to.args.binding(),
                    &to.survivors,
                ) {
                    to.bind_groups = Some([
                        device.create_bind_group(
                            "plant culling",
                            &cache.get_bind_group_layout(&pipeline.cull_layout),
                            &BindGroupEntries::sequential((
                                field.clone(),
                                &map.texture_view,
                                &map.sampler,
                                &surfaces.texture_view,
                                &heights.texture_view,
                                &cover.texture_view,
                                jobs,
                                args.clone(),
                                survivors.as_entire_binding(),
                            )),
                        ),
                        device.create_bind_group(
                            "plants",
                            &cache.get_bind_group_layout(&pipeline.draw_layout),
                            &BindGroupEntries::sequential((
                                field,
                                args,
                                survivors.as_entire_binding(),
                                &picture.texture_view,
                                &picture.sampler,
                                &painting.texture_view,
                                &painting.sampler,
                            )),
                        ),
                    ]);
                }
            }
            view_buffers.insert((view_id, *entity), to);
        }
    }
}

fn cull_plants(
    view: ViewQuery<(&ExtractedView, Option<&ViewLightEntities>)>,
    lights: Query<&ExtractedView, With<ShadowView>>,
    layers: Res<ExtractedLayers>,
    buffers: Res<PlantBuffers>,
    pipeline: Res<PlantPipeline>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    let Some(cull) = cache.get_compute_pipeline(pipeline.cull) else {
        return;
    };
    let (view, shadows) = view.into_inner();
    let shadows = shadows.iter().flat_map(|shadows| &shadows.lights);
    let lights = shadows.filter_map(|light| lights.get(*light).ok());
    let diagnostics = context.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let mut pass = context
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("plant_culling"),
            ..default()
        });
    let span = diagnostics.pass_span(&mut pass, "plant_culling");
    pass.set_pipeline(cull);
    for view in [view].into_iter().chain(lights) {
        for entity in layers.0.keys() {
            let key = (view.retained_view_entity, *entity);
            let Some(layer) = buffers.views.get(&key) else {
                continue;
            };
            let Some([bind_group, _]) = &layer.bind_groups else {
                continue;
            };
            pass.set_bind_group(0, bind_group, &[]);
            let jobs = layer.jobs.len() as u32;
            pass.dispatch_workgroups(jobs.min(DISPATCH_WIDTH), jobs.div_ceil(DISPATCH_WIDTH), 1);
        }
    }
    span.end(&mut pass);
}

/// Adds the trees to the shadow maps of Bevy.
fn draw_shadows(
    view: ViewQuery<&ViewLightEntities>,
    lights: Query<(&ExtractedView, &ShadowView)>,
    layers: Res<ExtractedLayers>,
    buffers: Res<PlantBuffers>,
    pipeline: Res<PlantPipeline>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    let Some(pipeline) = cache.get_render_pipeline(pipeline.shadow) else {
        return;
    };
    let diagnostics = context.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.time_span(context.command_encoder(), "plant_shadows");
    for light in &view.into_inner().lights {
        let Ok((view, shadow)) = lights.get(*light) else {
            continue;
        };
        let drawn: Vec<_> = layers
            .0
            .keys()
            .filter_map(|entity| {
                let layer = buffers.views.get(&(view.retained_view_entity, *entity))?;
                let [_, bind_group] = layer.bind_groups.as_ref()?;
                Some((
                    layer,
                    bind_group,
                    buffers.meshes.get(entity)?,
                    layer.args.buffer()?,
                ))
            })
            .collect();
        if drawn.is_empty() {
            continue;
        }
        // Cleared by whoever comes first.
        let depth = shadow.depth_attachment.get_attachment(StoreOp::Store);
        let mut pass = context.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("plant_shadows"),
            color_attachments: &[],
            depth_stencil_attachment: Some(depth),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_render_pipeline(pipeline);
        for (layer, bind_group, mesh, args) in drawn {
            pass.set_bind_group(0, bind_group, &[]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), IndexFormat::Uint32);
            for (level, used) in layer.used.iter().enumerate() {
                if *used {
                    pass.draw_indexed_indirect(args, level as u64 * ARGS_SIZE);
                }
            }
        }
    }
    span.end(context.command_encoder());
}

struct DrawPlants;

impl<P: PhaseItem> RenderCommand<P> for DrawPlants {
    type Param = SRes<PlantBuffers>;
    type ViewQuery = Read<ExtractedView>;
    type ItemQuery = ();

    fn render<'w>(
        item: &P,
        view: ROQueryItem<'w, '_, Self::ViewQuery>,
        _: Option<()>,
        buffers: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let buffers = buffers.into_inner();
        let entity = item.main_entity();
        let Some(layer) = buffers.views.get(&(view.retained_view_entity, entity)) else {
            return RenderCommandResult::Skip;
        };
        let (Some(mesh), Some([_, bind_group]), Some(args)) = (
            buffers.meshes.get(&entity),
            &layer.bind_groups,
            layer.args.buffer(),
        ) else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(2, bind_group, &[]);
        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
        pass.set_index_buffer(mesh.indices.slice(..), IndexFormat::Uint32);
        for (level, used) in layer.used.iter().enumerate() {
            if *used {
                pass.draw_indexed_indirect(args, level as u64 * ARGS_SIZE);
            }
        }
        RenderCommandResult::Success
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::CameraProjection;

    use super::*;

    #[test]
    fn planes_face_the_view() {
        let projection = PerspectiveProjection {
            near: 0.1,
            ..default()
        }
        .get_clip_from_view();
        let view = Mat4::from_translation(Vec3::Z * -5.0);
        let planes = frustum_planes(projection * view);
        let inside = |p: Vec3| planes.iter().all(|plane| plane.dot(p.extend(1.0)) >= 0.0);
        assert!(inside(Vec3::ZERO) && inside(Vec3::Z * -1000.0));
        assert!(!inside(Vec3::Z * 6.0) && !inside(Vec3::X * 20.0) && !inside(Vec3::Y * -9.0));
    }
}
