//! Ways of looking at a scene to understand what it is made of.

use bevy::{
    light::NotShadowCaster,
    mesh::{MeshVertexBufferLayoutRef, skinning::SkinnedMesh},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::{
        render_resource::{
            AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
            WgpuFeatures,
        },
        renderer::RenderDevice,
    },
    shader::{ShaderDefVal, ShaderRef},
};

const SHADER: &str = "embedded://bevy_anime_terrain/shaders/inspect_mesh.wesl";

/// What the terrains, their plants, and all meshes with a `StandardMaterial` show.
/// Set this resource to change it, whenever you want.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TerrainView {
    #[default]
    Normal,
    /// The usual picture, and the edges of the triangles over it.
    Wireframe,
    /// Each triangle in a colour of its own.
    Triangles,
    /// Which way the surfaces face.
    Normals,
    /// Which version of each thing is drawn, from green up close to purple.
    Levels,
    /// Sun and shadows on white clay.
    Light,
    /// Which part of the shaders draws what. See [`TerrainView::PARTS`].
    Shaders,
}

impl TerrainView {
    pub const ALL: [Self; 7] = [
        Self::Normal,
        Self::Wireframe,
        Self::Triangles,
        Self::Normals,
        Self::Levels,
        Self::Light,
        Self::Shaders,
    ];

    /// Colours of `Shaders`: ground, roads, grass and flowers, leaves, wood and stone,
    /// distant pictures of plants, then other meshes. Same in inspect.wesl.
    pub const PARTS: [Srgba; 7] = [
        Srgba::rgb(0.72, 0.55, 0.36),
        Srgba::rgb(0.45, 0.50, 0.62),
        Srgba::rgb(0.55, 0.85, 0.30),
        Srgba::rgb(0.10, 0.60, 0.45),
        Srgba::rgb(0.70, 0.30, 0.25),
        Srgba::rgb(0.75, 0.40, 0.90),
        Srgba::rgb(0.98, 0.72, 0.20),
    ];

    /// Colours of `Levels`: at full detail, then simpler and simpler. Same in inspect.wesl.
    pub const DETAILS: [Srgba; 6] = [
        Srgba::rgb(0.30, 0.80, 0.35),
        Srgba::rgb(0.95, 0.85, 0.25),
        Srgba::rgb(0.95, 0.50, 0.20),
        Srgba::rgb(0.88, 0.25, 0.30),
        Srgba::rgb(0.78, 0.28, 0.72),
        Srgba::rgb(0.42, 0.34, 0.85),
    ];

    /// The one `steps` further in the list, which goes round.
    pub fn step(self, steps: i32) -> Self {
        let count = Self::ALL.len() as i32;
        Self::ALL[(self as i32 + steps).rem_euclid(count) as usize]
    }

    /// Whether the shaders must know the triangles, which some graphics cards cannot do.
    fn needs_triangles(self) -> bool {
        matches!(self, Self::Wireframe | Self::Triangles)
    }
}

/// Set for the shaders which need the triangles. The others stay as fast as ever.
pub(crate) fn shader_def() -> ShaderDefVal {
    "TRIANGLES".into()
}

/// Key of the materials: whether their shader needs the triangles.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TriangleKey(u32);

impl TriangleKey {
    pub(crate) fn new(triangles: bool) -> Self {
        Self(u32::from(triangles))
    }

    pub(crate) fn specialize(self, descriptor: &mut RenderPipelineDescriptor) {
        if self.0 == 1
            && let Some(fragment) = &mut descriptor.fragment
        {
            fragment.shader_defs.push(shader_def());
        }
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub(crate) struct InspectUniform {
    mode: Vec4,
}

/// Laid over the meshes whose shader is not ours.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[bind_group_data(TriangleKey)]
pub(crate) struct InspectMaterial {
    #[uniform(0)]
    uniform: InspectUniform,
    view: TerrainView,
}

impl From<&InspectMaterial> for TriangleKey {
    fn from(material: &InspectMaterial) -> Self {
        Self::new(material.view.needs_triangles())
    }
}

impl InspectMaterial {
    fn new(view: TerrainView) -> Self {
        Self {
            uniform: InspectUniform {
                mode: Vec4::splat(view as u32 as f32),
            },
            view,
        }
    }
}

impl Material for InspectMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Mask(0.5)
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        key.bind_group_data.specialize(descriptor);
        descriptor.primitive.cull_mode = None;
        // In front of the mesh it covers.
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.bias.constant = 64;
            depth.bias.slope_scale = 1.0;
        }
        Ok(())
    }
}

/// On the copy of a mesh laid over it.
#[derive(Component)]
pub(crate) struct Overlay;

#[derive(Component)]
pub(crate) struct Covered;

type Coverable = (
    With<MeshMaterial3d<StandardMaterial>>,
    Without<Covered>,
    Without<SkinnedMesh>,
);

/// Gives up on what the graphics card cannot show.
pub(crate) fn check_view(mut view: ResMut<TerrainView>, device: Option<Res<RenderDevice>>) {
    let needed = WgpuFeatures::SHADER_BARYCENTRICS | WgpuFeatures::PRIMITIVE_INDEX;
    if view.needs_triangles() && !device.is_some_and(|device| device.features().contains(needed)) {
        warn!("this graphics card cannot show the triangles");
        *view = TerrainView::Normals;
    }
}

/// Covers the meshes which do not use our shaders.
pub(crate) fn cover_meshes(
    mut commands: Commands,
    view: Res<TerrainView>,
    mut materials: ResMut<Assets<InspectMaterial>>,
    mut shared: Local<Option<Handle<InspectMaterial>>>,
    meshes: Query<(Entity, &Mesh3d), Coverable>,
    covered: Query<Entity, With<Covered>>,
    overlays: Query<Entity, With<Overlay>>,
) {
    if view.is_changed() {
        // Made again, with the new material.
        overlays
            .iter()
            .for_each(|entity| commands.entity(entity).despawn());
        covered.iter().for_each(|entity| {
            commands.entity(entity).remove::<Covered>();
        });
        *shared =
            (*view != TerrainView::Normal).then(|| materials.add(InspectMaterial::new(*view)));
        return;
    }
    let Some(material) = &*shared else { return };
    for (entity, mesh) in &meshes {
        commands.entity(entity).insert(Covered).with_child((
            Overlay,
            mesh.clone(),
            MeshMaterial3d(material.clone()),
            NotShadowCaster,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_go_round() {
        assert_eq!(TerrainView::Normal.step(-1), TerrainView::Shaders);
        assert_eq!(TerrainView::Shaders.step(1), TerrainView::Normal);
        for (i, view) in TerrainView::ALL.into_iter().enumerate() {
            assert_eq!(view as usize, i);
        }
    }

    #[test]
    fn meshes_are_covered_then_uncovered() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<InspectMaterial>()
            .init_resource::<TerrainView>()
            .add_systems(Update, cover_meshes);
        app.world_mut().spawn((
            Mesh3d::default(),
            MeshMaterial3d::<StandardMaterial>::default(),
        ));
        let count = |app: &mut App, view: TerrainView| {
            app.insert_resource(view);
            (0..3).for_each(|_| app.update());
            app.world_mut()
                .query::<&Overlay>()
                .iter(app.world())
                .count()
        };
        assert_eq!(count(&mut app, TerrainView::Normal), 0);
        assert_eq!(count(&mut app, TerrainView::Normals), 1);
        assert_eq!(count(&mut app, TerrainView::Triangles), 1);
        assert_eq!(count(&mut app, TerrainView::Normal), 0);
    }
}
