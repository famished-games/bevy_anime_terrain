//! What the mouse may select, as in the selection filter of KiCad.

use std::collections::BTreeSet;

use bevy_anime_terrain::AnimeTerrain;

use crate::tools::Selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Roads,
    /// Ends, junctions, points and arrows of the roads.
    RoadPoints,
    Landforms,
    Props,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Roads, Self::RoadPoints, Self::Landforms, Self::Props];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    kinds: [bool; 4],
    /// Models left out, by their path.
    hidden: BTreeSet<String>,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            kinds: [true; 4],
            hidden: BTreeSet::new(),
        }
    }
}

impl Filter {
    pub fn has(&self, kind: Kind) -> bool {
        self.kinds[kind as usize]
    }

    pub fn set(&mut self, kind: Kind, on: bool) {
        self.kinds[kind as usize] = on;
    }

    pub fn has_model(&self, asset: &str) -> bool {
        self.has(Kind::Props) && !self.hidden.contains(asset)
    }

    pub fn set_model(&mut self, asset: &str, on: bool) {
        if on {
            self.hidden.remove(asset);
        } else {
            self.hidden.insert(asset.into());
        }
    }

    pub fn is_everything(&self) -> bool {
        *self == Self::default()
    }

    /// Roads come with their points, or they could not be bent.
    pub fn only(&mut self, kind: Kind) {
        let roads = kind == Kind::Roads;
        self.kinds = Kind::ALL.map(|k| k == kind || (roads && k == Kind::RoadPoints));
        self.hidden.clear();
    }

    pub fn only_model(&mut self, asset: &str, terrain: &AnimeTerrain) {
        self.only(Kind::Props);
        let others = models(terrain).into_iter().filter(|other| other != asset);
        self.hidden.extend(others);
    }

    pub fn allows(&self, selection: Selection, terrain: &AnimeTerrain) -> bool {
        match selection {
            Selection::Nothing => true,
            Selection::Landform(_) | Selection::Rim(_) => self.has(Kind::Landforms),
            Selection::Prop(i) => terrain
                .props
                .get(i)
                .is_some_and(|prop| self.has_model(&prop.asset)),
            Selection::Shaft(_) => self.has(Kind::Props),
            Selection::Road(_) => self.has(Kind::Roads),
            Selection::Node(_) | Selection::Via(..) | Selection::Arrow(..) => {
                self.has(Kind::RoadPoints)
            }
        }
    }
}

/// The models placed on the map.
pub fn models(terrain: &AnimeTerrain) -> BTreeSet<String> {
    terrain
        .props
        .iter()
        .map(|prop| prop.asset.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_anime_terrain::Prop;

    #[test]
    fn filters_by_kind_and_by_model() {
        let prop = |asset: &str| Prop {
            asset: asset.into(),
            ..Default::default()
        };
        let terrain = AnimeTerrain {
            props: vec![prop("cabin.glb"), prop("fence.glb")],
            ..Default::default()
        };
        let mut filter = Filter::default();
        assert!(filter.allows(Selection::Prop(1), &terrain));
        filter.only_model("cabin.glb", &terrain);
        assert!(filter.allows(Selection::Prop(0), &terrain));
        assert!(!filter.allows(Selection::Prop(1), &terrain));
        assert!(!filter.allows(Selection::Road(0), &terrain));
        filter.only(Kind::Roads);
        assert!(filter.allows(Selection::Via(0, 0), &terrain));
        assert!(!filter.allows(Selection::Landform(0), &terrain));
        filter = Filter::default();
        assert!(filter.is_everything());
    }
}
