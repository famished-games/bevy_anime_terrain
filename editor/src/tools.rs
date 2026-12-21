//! What the mouse does on the terrain. Nothing here touches the generated ground: the
//! tools only change the recipe, and the plugin follows.

use std::collections::HashMap;

use bevy::{
    input::keyboard::Key,
    prelude::*,
    window::{CursorLeft, CursorMoved},
};
use bevy_anime_terrain::{
    AnimeTerrain, Landform, LandformKind, LightShaft, PlanNodeKind, Prop, RoadPlan, RoadProfile,
    Surface, TerrainData, blend_surface, brush_falloff,
};

use crate::{camera::Rig, document::Document, filter::Filter, transform::Modal, trees::is_tree};

mod keys;
mod mouse;
mod sculpt;
mod select;
#[cfg(test)]
mod tests;

pub use keys::*;
pub use mouse::*;
use sculpt::*;
pub use select::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Sculpt,
    Landform,
    Surface,
    Road,
    Plants,
    Trees,
    Props,
    Shafts,
}

impl Tool {
    pub const ALL: [Self; 9] = [
        Self::Select,
        Self::Sculpt,
        Self::Landform,
        Self::Surface,
        Self::Road,
        Self::Plants,
        Self::Trees,
        Self::Props,
        Self::Shafts,
    ];

    pub fn has_brush(self) -> bool {
        matches!(
            self,
            Self::Sculpt | Self::Surface | Self::Plants | Self::Trees
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sculpt {
    #[default]
    Raise,
    Lower,
    Smooth,
    Flatten,
}

/// Indices into the lists of the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    Nothing,
    Landform(usize),
    /// The edge of a landform, to resize it.
    Rim(usize),
    Prop(usize),
    /// A shaft of sunlight.
    Shaft(usize),
    Node(usize),
    Road(usize),
    /// A point a road passes through.
    Via(usize, usize),
    /// The tip of the arrow of a point, counted from 0 at the start of the road. Towards
    /// the end of the road, or back.
    Arrow(usize, usize, bool),
}

impl Selection {
    /// Still there, for instance after an undo.
    pub fn is_valid(self, terrain: &AnimeTerrain) -> bool {
        let plan = &terrain.road_plan;
        match self {
            Self::Nothing => true,
            Self::Landform(i) | Self::Rim(i) => i < terrain.landforms.len(),
            Self::Prop(i) => i < terrain.props.len(),
            Self::Shaft(i) => i < terrain.light_shafts.len(),
            Self::Node(i) => i < plan.nodes.len(),
            Self::Road(i) => i < plan.roads.len(),
            Self::Via(i, k) => plan.roads.get(i).is_some_and(|road| k < road.via.len()),
            Self::Arrow(i, k, _) => plan.roads.get(i).is_some_and(|road| k < road.points()),
        }
    }

    pub fn delete(self, terrain: &mut AnimeTerrain) {
        if !self.is_valid(terrain) {
            return;
        }
        match self {
            Self::Nothing => {}
            Self::Landform(i) | Self::Rim(i) => drop(terrain.landforms.remove(i)),
            Self::Prop(i) => drop(terrain.props.remove(i)),
            Self::Shaft(i) => drop(terrain.light_shafts.remove(i)),
            Self::Node(i) => terrain.road_plan.remove_node(i),
            Self::Road(i) => terrain.road_plan.remove_road(i),
            Self::Via(i, k) => terrain.road_plan.roads[i].remove_via(k),
            // Back to the automatic smoothing.
            Self::Arrow(i, k, _) => terrain.road_plan.set_tangent(i, k, None),
        }
    }

    pub fn duplicate(self, terrain: &mut AnimeTerrain) -> Self {
        match self {
            Self::Landform(i) | Self::Rim(i) if i < terrain.landforms.len() => {
                let mut copy = terrain.landforms[i].clone();
                copy.center += copy.radius * 0.6;
                copy.seed = copy.seed.wrapping_add(1);
                terrain.landforms.push(copy);
                Self::Landform(terrain.landforms.len() - 1)
            }
            Self::Prop(i) if i < terrain.props.len() => {
                let mut copy = terrain.props[i].clone();
                copy.position += 3.0;
                terrain.props.push(copy);
                Self::Prop(terrain.props.len() - 1)
            }
            Self::Shaft(i) if i < terrain.light_shafts.len() => {
                let mut copy = terrain.light_shafts[i].clone();
                copy.position += copy.radius * 1.5;
                copy.seed = copy.seed.wrapping_add(1);
                terrain.light_shafts.push(copy);
                Self::Shaft(terrain.light_shafts.len() - 1)
            }
            other => other,
        }
    }
}

/// A road being drawn, point after point.
pub struct Draft {
    /// The plan without it.
    before: RoadPlan,
    pub points: Vec<Vec2>,
    /// The arrow of each point, once it is pulled.
    pub tangents: Vec<Option<Vec2>>,
}

impl Draft {
    /// The plan with this road, through `next` too if given.
    pub fn plan(&self, next: Option<Vec2>, profile: RoadProfile) -> RoadPlan {
        let mut plan = self.before.clone();
        let points: Vec<_> = self.points.iter().copied().chain(next).collect();
        plan.draw_spline(&points, &self.tangents, profile, snap_distance(&profile));
        plan
    }
}

/// How close to a road another one gets attached to it.
pub fn snap_distance(profile: &RoadProfile) -> f32 {
    profile.half_width() + 3.0
}

#[derive(Resource)]
pub struct Editor {
    pub tool: Tool,
    pub selection: Selection,

    pub radius: f32,
    /// From 0 to 1.
    pub strength: f32,
    pub softness: f32,
    pub sculpt: Sculpt,
    /// `None` gives the ground back to the rules.
    pub surface: Option<Surface>,
    pub layer: usize,
    pub landform: LandformKind,
    pub profile: RoadProfile,
    pub prop: String,
    pub prop_scale: f32,
    pub random_yaw: bool,

    /// What can be selected.
    pub filter: Filter,
    /// A movement under way with G, R or S.
    pub modal: Option<Modal>,
    /// The clicks and keys of this frame were for that movement.
    pub swallow: bool,
    /// Written next to the mouse.
    pub label: Option<String>,

    pub draft: Option<Draft>,
    /// The ground under the mouse.
    pub hover: Option<Vec2>,
    /// The mouse is busy with the interface.
    pub over_ui: bool,
    /// A text is being typed.
    pub typing: bool,
    /// The mouse is held on the terrain.
    active: bool,
    /// Between what is dragged and the mouse.
    grip: Vec2,
    start: Vec2,
    /// The map and the mouse before what is selected was dragged.
    grabbed: Option<(AnimeTerrain, Vec2)>,
    /// Goal of the flattening.
    level: f32,
    /// Ground without the sculpting, around the stroke.
    base: HashMap<IVec2, f32>,
    random: u32,
    pub message: Option<(String, f32)>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            selection: Selection::Nothing,
            radius: 12.0,
            strength: 0.5,
            softness: 0.8,
            sculpt: Sculpt::Raise,
            surface: Some(Surface::Grass),
            layer: 0,
            landform: LandformKind::Hill,
            profile: RoadProfile::country(),
            prop: String::new(),
            prop_scale: 1.0,
            random_yaw: true,
            filter: Filter::default(),
            modal: None,
            swallow: false,
            label: None,
            draft: None,
            hover: None,
            over_ui: false,
            typing: false,
            active: false,
            grip: Vec2::ZERO,
            start: Vec2::ZERO,
            grabbed: None,
            level: 0.0,
            base: HashMap::new(),
            random: 1,
            message: None,
        }
    }
}

impl Editor {
    pub fn say(&mut self, message: impl Into<String>) {
        self.message = Some((message.into(), 6.0));
    }

    pub fn choose(&mut self, tool: Tool, document: &mut Document) {
        self.finish_road(document);
        self.tool = tool;
    }

    /// Keeps what is already drawn.
    fn finish_road(&mut self, document: &mut Document) {
        if let Some(draft) = self.draft.take()
            && draft.points.len() > 1
        {
            let plan = draft.plan(None, self.profile);
            let short = plan.too_short().len() > draft.before.too_short().len();
            // Its arrows can be pulled right away.
            let drawn = plan
                .roads
                .len()
                .checked_sub(1)
                .filter(|_| plan != draft.before);
            self.selection = drawn.map_or(Selection::Nothing, Selection::Road);
            document.map.terrain.road_plan = plan;
            if short {
                self.say("Un morceau de route est trop court entre ses carrefours : il n'est pas dessiné.");
            }
        }
    }

    /// The editor is between two gestures.
    pub fn is_idle(&self) -> bool {
        !self.active && self.draft.is_none() && self.modal.is_none() && !self.typing
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Letters are for what is selected, not for the camera.
    pub fn takes_letters(&self) -> bool {
        self.tool == Tool::Select && self.selection != Selection::Nothing
    }

    /// What is being dragged: the map and the mouse before that.
    pub fn dragged(&self) -> Option<(&AnimeTerrain, Vec2, Selection)> {
        let (before, start) = self.grabbed.as_ref().filter(|_| self.active)?;
        Some((before, *start, self.selection))
    }

    pub fn begin(&mut self, modal: Modal) {
        self.active = false;
        self.grabbed = None;
        self.modal = Some(modal);
    }

    /// The map is already as it should be.
    pub fn end_modal(&mut self, confirmed: bool, document: &mut Document) {
        self.label = None;
        if let Some(modal) = self.modal.take()
            && confirmed
        {
            self.start = modal.origin.xz();
            release(self, document);
        }
    }

    fn next_random(&mut self) -> f32 {
        self.random = self
            .random
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        (self.random >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Position of the mouse in the window, in logical pixels.
#[derive(Resource, Default)]
pub struct Pointer(pub Option<Vec2>);

pub fn follow_pointer(
    mut pointer: ResMut<Pointer>,
    mut moves: MessageReader<CursorMoved>,
    mut left: MessageReader<CursorLeft>,
) {
    if left.read().next().is_some() {
        pointer.0 = None;
    }
    if let Some(last) = moves.read().last() {
        pointer.0 = Some(last.position);
    }
}

/// Names of the kinds of node, with a usual radius.
pub const NODE_KINDS: [(&str, PlanNodeKind); 3] = [
    ("Automatique", PlanNodeKind::Auto),
    ("Rond-point", PlanNodeKind::Roundabout { radius: 15.0 }),
    ("Cul-de-sac", PlanNodeKind::DeadEnd { radius: 9.0 }),
];
