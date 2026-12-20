//! Terrains saved as `.terrain` files: a text with the recipe, never the result.

use std::{fmt, path::Path};

use bevy::{
    asset::{AssetLoader, LoadContext, io::Reader},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use crate::{AnimeTerrain, AnimeTerrainStyle};

/// Written in the files. A newer major format is refused instead of misread.
const VERSION: u32 = 1;

/// What a `.terrain` file holds. Also an asset: see [`TerrainScene`].
#[derive(Asset, TypePath, Clone, Debug, Default, Serialize, Deserialize)]
pub struct TerrainFile {
    version: u32,
    #[serde(default)]
    pub terrain: AnimeTerrain,
    #[serde(default)]
    pub style: AnimeTerrainStyle,
}

#[derive(Debug)]
pub enum TerrainFileError {
    Io(std::io::Error),
    /// The text cannot be read, or holds something that cannot be saved, such as a
    /// [`HeightSource::Function`](crate::HeightSource::Function).
    Format(String),
    /// Written by a newer version of this crate.
    Version(u32),
}

impl fmt::Display for TerrainFileError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Format(error) => write!(f, "{error}"),
            Self::Version(version) => {
                write!(
                    f,
                    "version {version} of the format is newer than this one ({VERSION})"
                )
            }
        }
    }
}

impl std::error::Error for TerrainFileError {}

impl TerrainFile {
    pub fn new(terrain: AnimeTerrain, style: AnimeTerrainStyle) -> Self {
        Self {
            version: VERSION,
            terrain,
            style,
        }
    }

    pub fn to_text(&self) -> Result<String, TerrainFileError> {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::new().depth_limit(5))
            .map_err(|error| TerrainFileError::Format(error.to_string()))
    }

    pub fn from_text(text: &str) -> Result<Self, TerrainFileError> {
        #[derive(Deserialize)]
        #[serde(rename = "TerrainFile")]
        struct Header {
            version: u32,
        }
        let format = |error: ron::error::SpannedError| TerrainFileError::Format(error.to_string());
        // First the version alone: a newer file may not be readable further.
        if let Ok(Header { version }) = ron::from_str::<Header>(text)
            && version > VERSION
        {
            return Err(TerrainFileError::Version(version));
        }
        let mut file: Self = ron::from_str(text).map_err(format)?;
        file.terrain.repair();
        file.terrain.sculpt.make_finite();
        Ok(file)
    }

    /// Writes next to the file first, so that a failure never damages the previous save.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), TerrainFileError> {
        let path = path.as_ref();
        let text = self.to_text()?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(TerrainFileError::Io)?;
        }
        let mut draft = path.as_os_str().to_owned();
        draft.push(".tmp");
        std::fs::write(&draft, text).map_err(TerrainFileError::Io)?;
        std::fs::rename(&draft, path).map_err(TerrainFileError::Io)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, TerrainFileError> {
        Self::from_text(&std::fs::read_to_string(path).map_err(TerrainFileError::Io)?)
    }
}

#[derive(Default, TypePath)]
pub(crate) struct TerrainFileLoader;

impl AssetLoader for TerrainFileLoader {
    type Asset = TerrainFile;
    type Settings = ();
    type Error = TerrainFileError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<TerrainFile, TerrainFileError> {
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .await
            .map_err(TerrainFileError::Io)?;
        let text =
            str::from_utf8(&bytes).map_err(|error| TerrainFileError::Format(error.to_string()))?;
        TerrainFile::from_text(text)
    }

    fn extensions(&self) -> &[&str] {
        &["terrain"]
    }
}

/// A terrain made in the editor:
/// `commands.spawn(TerrainScene(assets.load("maps/island.terrain")))`.
///
/// The [`AnimeTerrain`] and its style are added once the file is loaded, and follow it if
/// Bevy watches the assets.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct TerrainScene(pub Handle<TerrainFile>);

pub(crate) fn spawn_scenes(
    mut commands: Commands,
    mut events: MessageReader<AssetEvent<TerrainFile>>,
    files: Res<Assets<TerrainFile>>,
    scenes: Query<(Entity, Ref<TerrainScene>)>,
) {
    let updated: Vec<_> = events
        .read()
        .filter_map(|event| match event {
            AssetEvent::Added { id } | AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    for (entity, scene) in &scenes {
        if (scene.is_changed() || updated.contains(&scene.0.id()))
            && let Some(file) = files.get(&scene.0)
        {
            commands
                .entity(entity)
                .insert((file.terrain.clone(), file.style.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeightSource, Landform, LandformKind, RoadProfile};

    #[test]
    fn files_give_back_the_same_terrain() {
        let mut terrain = AnimeTerrain::mountains();
        terrain.sculpt.set(IVec2::new(-12, 40), 2.5);
        terrain.paint.set(IVec2::new(3, 3), [0, 9, 0, 200, 0]);
        terrain
            .landforms
            .push(Landform::new(LandformKind::Plateau, Vec2::new(4.0, 5.0)));
        terrain
            .road_plan
            .draw(&[Vec2::ZERO, Vec2::X * 60.0], RoadProfile::avenue(), 2.0);
        terrain
            .road_plan
            .set_tangent(0, 1, Some(Vec2::new(12.0, 8.0)));
        let file = TerrainFile::new(terrain, AnimeTerrainStyle::alpine());
        let text = file.to_text().unwrap();
        let back = TerrainFile::from_text(&text).unwrap();
        assert!(back.terrain == file.terrain);
        assert_eq!(text, back.to_text().unwrap());
    }

    #[test]
    fn missing_fields_take_their_default_and_new_versions_are_refused() {
        let file = TerrainFile::from_text("(version: 1, terrain: (seed: 9))").unwrap();
        assert!(
            file.terrain
                == AnimeTerrain {
                    seed: 9,
                    ..default()
                }
        );
        let newer = TerrainFile::from_text("(version: 99, terrain: (what: 1))");
        assert!(matches!(newer, Err(TerrainFileError::Version(99))));
    }

    #[test]
    fn functions_cannot_be_saved() {
        let height = HeightSource::Function(std::sync::Arc::new(|p: Vec2| p.x));
        let terrain = AnimeTerrain {
            height,
            ..default()
        };
        assert!(TerrainFile::new(terrain, default()).to_text().is_err());
    }
}
