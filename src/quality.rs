//! What small graphics cards need: fewer plants, and a smaller picture, enlarged once drawn.

use bevy::{
    camera::{CameraUpdateSystems, MainPassResolutionOverride},
    core_pipeline::{
        Core3dSystems,
        fullscreen_material::{
            FullscreenMaterial, FullscreenMaterialBindGroup, FullscreenMaterialPipelineId,
            FullscreenMaterialPlugin,
        },
    },
    ecs::{query::QueryItem, schedule::ScheduleConfigs, system::BoxedSystem},
    pbr::prepare_lights,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        extract_component::{ComponentUniforms, ExtractComponent},
        render_resource::{BufferId, PipelineCache, ShaderType},
        sync_component::SyncComponent,
        view::ExtractedView,
    },
    shader::ShaderRef,
};

use crate::{StyledView, plants::PlantLayer};

const ENLARGE_SHADER: &str = "embedded://bevy_anime_terrain/shaders/enlarge.wesl";

/// How much the terrains may cost to draw. A resource, which the options of a game can
/// change at any time: nothing is built again.
///
/// The `Msaa` of the cameras and the shadow maps of the sun are left to the game. With
/// [`LOW`](Self::LOW), `Msaa::Sample2` is a good choice.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct TerrainQuality {
    /// Size at which the cameras with a [`StyledView`] draw the scene, from 0.5 to 1: it is
    /// then enlarged to that of their target, along the edges, which stay sharp. What is
    /// drawn over it, such as the interface, keeps its full size.
    ///
    /// Leave it at 1 with the depth of field, the motion blur or the temporal anti-aliasing
    /// of Bevy, which do not know of it; and if a second camera with a [`StyledView`] draws
    /// over the first one, on the same part of the same target.
    pub resolution: f32,
    /// How far from the camera the plants stay as many, and as detailed, as their layer
    /// says: a share of its distances. Beyond, they are fewer, and wider.
    pub plants: f32,
    /// How far they can be seen: a share of the
    /// [`max_distance`](crate::ScatterLayer::max_distance) of their layer. Those with
    /// [`Shading::Relief`](crate::Shading::Relief), whose colour the ground takes beyond,
    /// keep theirs.
    pub plant_distance: f32,
    /// The halos and the rays of the cameras with a [`StyledView`].
    pub glow: bool,
}

impl TerrainQuality {
    /// For the graphics chip of an ordinary laptop.
    pub const LOW: Self = Self {
        resolution: 0.7,
        plants: 0.5,
        plant_distance: 0.7,
        glow: false,
    };
    pub const MEDIUM: Self = Self {
        resolution: 0.85,
        plants: 0.75,
        plant_distance: 1.0,
        glow: true,
    };
    /// Everything as the style and the layers say.
    pub const HIGH: Self = Self {
        resolution: 1.0,
        plants: 1.0,
        plant_distance: 1.0,
        glow: true,
    };
}

impl Default for TerrainQuality {
    fn default() -> Self {
        Self::HIGH
    }
}

/// On the cameras which draw smaller than they show.
#[derive(Component, ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Enlarged {
    /// Where the view is on its target, then its size, in pixels.
    view: Vec4,
    /// Size of the drawing, in the same corner.
    drawn: Vec2,
}

impl SyncComponent<RenderApp> for Enlarged {
    type Target = (Self, MainPassResolutionOverride);
}

impl ExtractComponent<RenderApp> for Enlarged {
    type QueryData = &'static Self;
    type QueryFilter = ();
    type Out = Self;

    /// See [`shrink_views`] for the rest.
    fn extract_component(enlarged: QueryItem<'_, '_, Self::QueryData>) -> Option<Self> {
        Some(*enlarged)
    }
}

impl FullscreenMaterial for Enlarged {
    fn fragment_shader() -> ShaderRef {
        ENLARGE_SHADER.into()
    }

    /// Before the halos, which are for the whole target.
    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system
            .in_set(Core3dSystems::EarlyPostProcess)
            .run_if(all_shrunk)
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<TerrainQuality>()
        .add_plugins(FullscreenMaterialPlugin::<Enlarged>::default())
        .add_systems(PostUpdate, size_views.after(CameraUpdateSystems));
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(
            Render,
            (
                (
                    shrink_views.before(prepare_lights),
                    restore_views.after(prepare_lights),
                )
                    .chain()
                    .in_set(RenderSystems::CreateViews),
                renew_bind_groups::<Enlarged>.in_set(RenderSystems::PrepareResourcesFlush),
            ),
        );
    }
}

/// Also for the plants that have just been made.
pub(crate) fn apply(quality: Res<TerrainQuality>, mut layers: Query<&mut PlantLayer>) {
    for mut layer in &mut layers {
        let wanted = layer.shared.distances.at(&quality);
        if layer.distances != wanted {
            layer.distances = wanted;
        }
    }
}

#[allow(clippy::type_complexity)]
fn size_views(
    mut commands: Commands,
    quality: Res<TerrainQuality>,
    mut cameras: Query<
        (Entity, &Camera, Has<StyledView>, Option<&mut Enlarged>),
        Or<(With<StyledView>, With<Enlarged>)>,
    >,
) {
    let share = quality.resolution.clamp(0.5, 1.0);
    for (entity, camera, styled, enlarged) in &mut cameras {
        let view = camera.physical_viewport_rect().map(|rect| rect.as_rect());
        let wanted = view.filter(|_| styled && share < 1.0).map(|view| Enlarged {
            view: view.min.extend(view.width()).extend(view.height()),
            drawn: (view.size() * share).round().max(Vec2::ONE),
        });
        match (wanted, enlarged) {
            (Some(wanted), Some(mut enlarged)) => {
                enlarged.set_if_neq(wanted);
            }
            (Some(wanted), None) => {
                commands.entity(entity).insert(wanted);
            }
            (None, Some(_)) => {
                commands.entity(entity).remove::<Enlarged>();
            }
            (None, None) => {}
        }
    }
}

/// Draws smaller, once what enlarges is compiled: until then, the picture would stay in a
/// corner.
///
/// The lamps are looked up by where a pixel is in the view, whose size [`prepare_lights`]
/// takes from its viewport: it must be that of the drawing. All else in Bevy expects the
/// whole one, see [`restore_views`].
#[allow(clippy::type_complexity)]
fn shrink_views(
    mut commands: Commands,
    pipelines: Res<PipelineCache>,
    mut views: Query<(
        Entity,
        &mut ExtractedView,
        &Enlarged,
        Option<&FullscreenMaterialPipelineId<Enlarged>>,
    )>,
) {
    for (entity, mut view, enlarged, pipeline) in &mut views {
        if pipeline.is_some_and(|id| pipelines.get_render_pipeline(id.0).is_some()) {
            let drawn = enlarged.drawn.as_uvec2();
            (view.viewport.z, view.viewport.w) = (drawn.x, drawn.y);
            commands
                .entity(entity)
                .insert(MainPassResolutionOverride(drawn));
        } else {
            commands
                .entity(entity)
                .remove::<MainPassResolutionOverride>();
        }
    }
}

fn restore_views(mut views: Query<(&mut ExtractedView, &Enlarged)>) {
    for (mut view, enlarged) in &mut views {
        (view.viewport.z, view.viewport.w) = (enlarged.view.z as u32, enlarged.view.w as u32);
    }
}

/// The shader may be compiled between [`shrink_views`] and the drawing.
fn all_shrunk(whole: Query<(), (With<Enlarged>, Without<MainPassResolutionOverride>)>) -> bool {
    whole.is_empty()
}

/// Bevy keeps the bind groups of a fullscreen material when its uniforms move to a larger
/// buffer, which happens when one more camera has it: they would show those of before.
pub(crate) fn renew_bind_groups<T: FullscreenMaterial>(
    mut commands: Commands,
    uniforms: Res<ComponentUniforms<T>>,
    views: Query<Entity, With<FullscreenMaterialBindGroup<T>>>,
    mut last: Local<Option<BufferId>>,
) {
    let buffer = uniforms.uniforms().buffer().map(|buffer| buffer.id());
    if *last != buffer {
        *last = buffer;
        for view in &views {
            commands
                .entity(view)
                .remove::<FullscreenMaterialBindGroup<T>>();
        }
    }
}
