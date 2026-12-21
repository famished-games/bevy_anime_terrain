//! Shafts of sunlight: beams placed one by one, which come down from wherever the sun is.

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};
use serde::{Deserialize, Serialize};

use crate::{AnimeTerrain, AnimeTerrainStyle, TerrainData, TerrainView, material::StyleUniform};

const SHAFT_SHADER: &str = "embedded://bevy_anime_terrain/shaders/shafts.wesl";

/// Beams of sunlight through the air, as they come between leaves or through a gap in
/// the clouds. They lean with the sun, glow warmer in the evening, fade when clouds pass
/// and are gone at night, apart from faint ones under the moon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightShaft {
    /// Where the light lands, on the XZ plane. The beams go from there towards the sun.
    pub position: Vec2,
    /// Height of that place above the ground.
    pub lift: f32,
    /// Of the patch of light on the ground, in metres.
    pub radius: f32,
    /// How far towards the sun the beams go, in metres.
    pub length: f32,
    /// 1 for the usual brightness.
    pub strength: f32,
    /// How many beams, up to [`Self::MAX_BEAMS`].
    pub beams: u32,
    /// Another number places the beams otherwise.
    pub seed: u32,
}

impl Default for LightShaft {
    fn default() -> Self {
        Self {
            position: Vec2::ZERO,
            lift: 0.0,
            radius: 4.0,
            length: 40.0,
            strength: 1.0,
            beams: 12,
            seed: 0,
        }
    }
}

impl LightShaft {
    /// The most beams in a shaft.
    pub const MAX_BEAMS: u32 = 32;

    pub fn new(position: Vec2) -> Self {
        Self {
            position,
            ..default()
        }
    }

    pub fn transform(&self, data: &TerrainData) -> Transform {
        let ground = data.height_at(self.position);
        Transform::from_xyz(self.position.x, ground + self.lift, self.position.y)
    }

    fn uniform(&self, style: &AnimeTerrainStyle) -> ShaftUniform {
        let to_sun = style.sun_rotation() * Vec3::Z;
        ShaftUniform {
            shape: Vec4::new(
                self.radius.max(0.05),
                self.length.max(0.5),
                self.strength.max(0.0),
                self.beams.min(LightShaft::MAX_BEAMS) as f32,
            ),
            sun: to_sun.extend((self.seed % 4096) as f32 * 1.618),
        }
    }
}

/// Mirrors `Shaft` in shafts.wesl.
#[derive(ShaderType, Clone, Debug)]
pub(crate) struct ShaftUniform {
    shape: Vec4,
    sun: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(crate) struct ShaftMaterial {
    #[uniform(0)]
    style: StyleUniform,
    #[uniform(1)]
    shaft: ShaftUniform,
}

#[cfg(test)]
impl ShaftMaterial {
    pub(crate) fn to_sun(&self) -> Vec3 {
        self.shaft.sun.truncate()
    }
}

impl Material for ShaftMaterial {
    fn vertex_shader() -> ShaderRef {
        SHAFT_SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHAFT_SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    // Beams are turned toward the camera, and light adds up without hiding anything.
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// A quad for each beam, all at the origin: the vertex shader places them. Each corner
/// holds its side, its end (0 on the ground, 1 towards the sun), then its beam.
fn mesh() -> Mesh {
    let mut positions = Vec::with_capacity(LightShaft::MAX_BEAMS as usize * 6);
    for beam in 0..LightShaft::MAX_BEAMS {
        let n = beam as f32;
        for [x, y] in [
            [-1.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [-1.0, 0.0],
            [1.0, 1.0],
            [-1.0, 1.0],
        ] {
            positions.push([x, y, n]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
}

#[derive(Resource)]
pub(crate) struct ShaftMesh(Handle<Mesh>);

impl FromWorld for ShaftMesh {
    fn from_world(world: &mut World) -> Self {
        Self(world.resource_mut::<Assets<Mesh>>().add(mesh()))
    }
}

/// The entities of the shafts of a terrain, in the same order.
#[derive(Component, Default)]
pub(crate) struct ShaftEntities(Vec<(Entity, Handle<ShaftMaterial>)>);

#[allow(clippy::type_complexity)]
pub(crate) fn place_shafts(
    mut commands: Commands,
    mut terrains: Query<(
        Entity,
        Ref<AnimeTerrain>,
        Ref<AnimeTerrainStyle>,
        Ref<TerrainData>,
        Option<&mut ShaftEntities>,
    )>,
    mut transforms: Query<&mut Transform>,
    mut materials: ResMut<Assets<ShaftMaterial>>,
    mesh: Res<ShaftMesh>,
    view: Res<TerrainView>,
) {
    for (terrain, recipe, style, data, entities) in &mut terrains {
        let changed = recipe.is_changed() || style.is_changed() || data.is_changed();
        if !changed && !view.is_changed() {
            continue;
        }
        let mut first = ShaftEntities::default();
        let is_first = entities.is_none();
        let entities = entities.map_or(&mut first, Mut::into_inner);
        while entities.0.len() > recipe.light_shafts.len() {
            if let Some((entity, _)) = entities.0.pop() {
                commands.entity(entity).despawn();
            }
        }
        let uniform = StyleUniform::new(&style, &data, *view);
        for (i, shaft) in recipe.light_shafts.iter().enumerate() {
            let transform = shaft.transform(&data);
            if let Some((entity, handle)) = entities.0.get(i) {
                if let Ok(mut current) = transforms.get_mut(*entity) {
                    current.set_if_neq(transform);
                }
                if let Some(mut material) = materials.get_mut(handle) {
                    material.style = uniform.clone();
                    material.shaft = shaft.uniform(&style);
                }
                continue;
            }
            let material = materials.add(ShaftMaterial {
                style: uniform.clone(),
                shaft: shaft.uniform(&style),
            });
            let entity = commands
                .spawn((
                    Mesh3d(mesh.0.clone()),
                    MeshMaterial3d(material.clone()),
                    transform,
                    NoFrustumCulling,
                    NotShadowCaster,
                    NotShadowReceiver,
                    ChildOf(terrain),
                ))
                .id();
            entities.0.push((entity, material));
        }
        if is_first && !first.0.is_empty() {
            commands.entity(terrain).insert(first);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_maps_have_no_shafts_and_new_ones_keep_theirs() {
        let recipe: AnimeTerrain = ron::from_str("(size: (100.0, 100.0))").unwrap();
        assert!(recipe.light_shafts.is_empty());
        let shaft: LightShaft = ron::from_str("(position: (3.0, -2.0), beams: 400)").unwrap();
        assert_eq!(shaft.radius, LightShaft::default().radius);
        // Never more beams than the mesh has.
        let style = AnimeTerrainStyle::default();
        assert_eq!(shaft.uniform(&style).shape.w, LightShaft::MAX_BEAMS as f32);
        // Towards the sun, which is up in the sky.
        assert!(shaft.uniform(&style).sun.y > 0.1);
    }
}
