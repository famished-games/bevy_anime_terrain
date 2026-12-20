//! The map being edited, its history, and the files it comes from.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        mpsc::{Receiver, channel},
    },
    thread,
};

use bevy::prelude::*;
use bevy_anime_terrain::{AnimeTerrain, AnimeTerrainStyle, TerrainFile, TerrainFileError};

/// Cheap to clone: what is painted is shared between the copies.
#[derive(Clone, PartialEq, Default)]
pub struct Map {
    pub terrain: AnimeTerrain,
    pub style: AnimeTerrainStyle,
}

const MOST_UNDOS: usize = 300;

#[derive(Resource)]
pub struct Document {
    pub map: Map,
    pub path: Option<PathBuf>,
    /// As of the last step of the history.
    committed: Map,
    saved: Map,
    undo: Vec<Map>,
    redo: Vec<Map>,
}

impl Document {
    pub fn new(map: Map, path: Option<PathBuf>) -> Self {
        let (committed, saved) = (map.clone(), map.clone());
        Self {
            map,
            path,
            committed,
            saved,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Makes a step of everything that changed since the last one. Called between two
    /// gestures, hence one step for a whole brush stroke.
    pub fn commit(&mut self) {
        if self.map != self.committed {
            self.undo
                .push(std::mem::replace(&mut self.committed, self.map.clone()));
            self.redo.clear();
            if self.undo.len() > MOST_UNDOS {
                self.undo.remove(0);
            }
        }
    }

    pub fn undo(&mut self) -> bool {
        self.commit();
        let previous = self.undo.pop();
        if let Some(map) = &previous {
            self.redo
                .push(std::mem::replace(&mut self.committed, map.clone()));
            self.map = map.clone();
        }
        previous.is_some()
    }

    pub fn redo(&mut self) -> bool {
        self.commit();
        let next = self.redo.pop();
        if let Some(map) = &next {
            self.undo
                .push(std::mem::replace(&mut self.committed, map.clone()));
            self.map = map.clone();
        }
        next.is_some()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.map != self.committed
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty() && self.map == self.committed
    }

    pub fn is_modified(&self) -> bool {
        self.map != self.saved
    }

    pub fn name(&self) -> String {
        let name = self.path.as_ref().and_then(|path| path.file_stem());
        name.map_or("Sans titre".into(), |name| {
            name.to_string_lossy().into_owned()
        })
    }

    pub fn save(&mut self, path: PathBuf) -> Result<(), TerrainFileError> {
        TerrainFile::new(self.map.terrain.clone(), self.map.style.clone()).save(&path)?;
        self.saved = self.map.clone();
        self.path = Some(path);
        Ok(())
    }

    pub fn open(path: PathBuf) -> Result<Self, TerrainFileError> {
        let TerrainFile { terrain, style, .. } = TerrainFile::load(&path)?;
        Ok(Self::new(Map { terrain, style }, Some(path)))
    }
}

/// What a file dialog is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Open,
    Save,
    /// Copy a model into the assets.
    Import,
}

/// The dialog of the system, on its own thread so that the editor stays alive.
#[derive(Resource, Default)]
pub struct FileDialogs(Option<(Purpose, Mutex<Receiver<Option<PathBuf>>>)>);

impl FileDialogs {
    pub fn ask(&mut self, purpose: Purpose, folder: &Path, name: &str) {
        if self.0.is_some() {
            return;
        }
        let mut dialog = rfd::FileDialog::new();
        if purpose == Purpose::Import {
            dialog = dialog
                .set_title("Importer un modèle")
                .add_filter("Modèle glTF", &["glb", "gltf"]);
        } else {
            let folder = folder.join("maps");
            // Only a suggestion: the dialog copes with a missing folder.
            let _ = std::fs::create_dir_all(&folder);
            dialog = dialog
                .set_directory(folder)
                .add_filter("Carte", &["terrain"]);
        }
        let name = format!("{name}.terrain");
        let (sender, receiver) = channel();
        thread::spawn(move || {
            let answer = match purpose {
                Purpose::Save => dialog.set_file_name(name).save_file(),
                Purpose::Open | Purpose::Import => dialog.pick_file(),
            };
            // The editor may have been closed meanwhile.
            let _ = sender.send(answer);
        });
        self.0 = Some((purpose, Mutex::new(receiver)));
    }

    pub fn answer(&mut self) -> Option<(Purpose, PathBuf)> {
        let (purpose, receiver) = self.0.as_ref()?;
        let purpose = *purpose;
        let answer = receiver.lock().ok()?.try_recv();
        match answer {
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Ok(Some(path)) => {
                self.0 = None;
                Some((purpose, path))
            }
            _ => {
                self.0 = None;
                None
            }
        }
    }
}

/// The assets of the game the maps are for.
#[derive(Resource)]
pub struct AssetFolder {
    pub root: PathBuf,
    /// Models, relative to the root, as the asset server expects them.
    pub models: Vec<String>,
}

impl AssetFolder {
    pub fn new(root: PathBuf) -> Self {
        let mut folder = Self {
            root,
            models: Vec::new(),
        };
        folder.refresh();
        folder
    }

    pub fn refresh(&mut self) {
        self.models.clear();
        let mut folders = vec![(self.root.clone(), 0)];
        while let Some((folder, depth)) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if depth < 6 {
                        folders.push((path, depth + 1));
                    }
                    continue;
                }
                let extension = path.extension().map(|e| e.to_ascii_lowercase());
                if extension.is_some_and(|e| e == "glb" || e == "gltf")
                    && let Ok(relative) = path.strip_prefix(&self.root)
                {
                    let parts = relative
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy());
                    self.models.push(parts.collect::<Vec<_>>().join("/"));
                }
            }
        }
        self.models.sort();
    }

    /// Copies a model into the assets, and returns its asset path.
    pub fn import(&mut self, file: &Path) -> Result<String, String> {
        if let Ok(relative) = file.strip_prefix(&self.root) {
            return Ok(relative.to_string_lossy().replace('\\', "/"));
        }
        let name = file.file_name().ok_or("fichier invalide")?;
        let folder = self.root.join("models");
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let to = folder.join(name);
        if to.exists() {
            return Err(format!(
                "{} existe déjà dans assets/models",
                name.to_string_lossy()
            ));
        }
        std::fs::copy(file, to).map_err(|error| error.to_string())?;
        self.refresh();
        Ok(format!("models/{}", name.to_string_lossy()))
    }
}

/// `plants/tall_fern.glb` gives `tall fern`.
pub fn pretty(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
    name.replace(['_', '-'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_goes_back_and_forth() {
        let mut document = Document::new(Map::default(), None);
        assert!(!document.can_undo() && !document.is_modified());
        document.map.terrain.seed = 5;
        document.map.terrain.seed = 6;
        document.commit();
        // Not committed yet: it is a step all the same.
        document.map.terrain.sculpt.set(IVec2::ONE, 3.0);
        assert!(document.can_undo() && document.undo());
        assert!(document.map.terrain.seed == 6 && document.map.terrain.sculpt.is_empty());
        assert!(document.undo() && !document.is_modified() && !document.undo());
        assert!(document.redo() && document.redo() && !document.redo());
        assert_eq!(document.map.terrain.sculpt.get(IVec2::ONE), 3.0);
        // A new change forgets what was undone.
        document.undo();
        document.map.terrain.seed = 9;
        document.commit();
        assert!(!document.can_redo());
    }

    #[test]
    fn names_are_readable() {
        assert_eq!(pretty("plants/tall_fern.glb"), "tall fern");
    }
}
