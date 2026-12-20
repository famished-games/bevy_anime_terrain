//! Objects placed one by one: any glTF scene, set on the ground and kept there.

use bevy::{prelude::*, world_serialization::WorldAssetRoot};
use serde::{Deserialize, Serialize};

use crate::{AnimeTerrain, TerrainData};

/// An object placed on the terrain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prop {
    /// Path of a glTF file in the assets of the game, such as `props/house.glb`.
    pub asset: String,
    /// On the XZ plane. The height follows the ground.
    pub position: Vec2,
    /// Height above the ground.
    pub lift: f32,
    /// Around the vertical, in radians.
    pub yaw: f32,
    pub scale: f32,
    /// Leans with the slope, instead of staying upright.
    pub align: bool,
}

impl Default for Prop {
    fn default() -> Self {
        Self {
            asset: String::new(),
            position: Vec2::ZERO,
            lift: 0.0,
            yaw: 0.0,
            scale: 1.0,
            align: false,
        }
    }
}

impl Prop {
    pub fn transform(&self, data: &TerrainData) -> Transform {
        let ground = data.height_at(self.position);
        let tilt = if self.align {
            Quat::from_rotation_arc(Vec3::Y, data.normal_at(self.position))
        } else {
            Quat::IDENTITY
        };
        Transform {
            translation: Vec3::new(self.position.x, ground + self.lift, self.position.y),
            rotation: tilt * Quat::from_rotation_y(self.yaw),
            scale: Vec3::splat(self.scale.max(0.001)),
        }
    }
}

/// The entities of the props of a terrain, in the same order.
#[derive(Component, Default)]
pub(crate) struct PropEntities(Vec<(String, Entity)>);

type Moved = Or<(Changed<AnimeTerrain>, Changed<TerrainData>)>;

pub(crate) fn place_props(
    mut commands: Commands,
    mut terrains: Query<
        (
            Entity,
            &AnimeTerrain,
            &TerrainData,
            Option<&mut PropEntities>,
        ),
        Moved,
    >,
    mut transforms: Query<&mut Transform>,
    server: Res<AssetServer>,
) {
    for (terrain, recipe, data, entities) in &mut terrains {
        // Filled right now, even the first time: nothing may ever change again.
        let mut first = PropEntities::default();
        let is_first = entities.is_none();
        let entities = entities.map_or(&mut first, Mut::into_inner);
        while entities.0.len() > recipe.props.len() {
            if let Some((_, entity)) = entities.0.pop() {
                commands.entity(entity).despawn();
            }
        }
        for (i, prop) in recipe.props.iter().enumerate() {
            let transform = prop.transform(data);
            match entities.0.get(i) {
                Some((asset, entity)) if *asset == prop.asset => {
                    if let Ok(mut current) = transforms.get_mut(*entity) {
                        current.set_if_neq(transform);
                    }
                    continue;
                }
                Some((_, entity)) => commands.entity(*entity).despawn(),
                None => {}
            }
            let path = if prop.asset.contains('#') {
                prop.asset.clone()
            } else {
                format!("{}#Scene0", prop.asset)
            };
            let entity = commands
                .spawn((
                    WorldAssetRoot(server.load(path)),
                    transform,
                    ChildOf(terrain),
                ))
                .id();
            let entry = (prop.asset.clone(), entity);
            if i < entities.0.len() {
                entities.0[i] = entry;
            } else {
                entities.0.push(entry);
            }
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
    fn props_are_there_without_any_later_change() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app.init_asset::<bevy::world_serialization::WorldAsset>()
            .add_systems(Update, place_props);
        let recipe = AnimeTerrain {
            size: Vec2::splat(20.0),
            props: vec![
                Prop {
                    asset: "props/cabin.glb".into(),
                    ..default()
                };
                2
            ],
            ..default()
        };
        let data = crate::data::tests::flat(UVec2::splat(20));
        app.world_mut().spawn((recipe, data));
        app.update();
        app.update();
        let mut props = app.world_mut().query::<&WorldAssetRoot>();
        assert_eq!(props.iter(app.world()).count(), 2);
    }
}
