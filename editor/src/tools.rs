//! What the mouse does on the terrain. Nothing here touches the generated ground: the
//! tools only change the recipe, and the plugin follows.

use std::collections::HashMap;

use bevy::{
    input::keyboard::Key,
    prelude::*,
    window::{CursorLeft, CursorMoved},
};
use bevy_anime_terrain::{
    AnimeTerrain, Landform, LandformKind, PlanNodeKind, Prop, RoadPlan, RoadProfile, Surface,
    TerrainData, blend_surface, brush_falloff,
};

use crate::{camera::Rig, document::Document, filter::Filter, transform::Modal, trees::is_tree};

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
}

impl Tool {
    pub const ALL: [Self; 8] = [
        Self::Select,
        Self::Sculpt,
        Self::Landform,
        Self::Surface,
        Self::Road,
        Self::Plants,
        Self::Trees,
        Self::Props,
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

type View<'w, 's> = Single<'w, 's, (&'static Camera, &'static GlobalTransform, &'static Rig)>;

#[allow(clippy::too_many_arguments)]
pub fn use_tools(
    mut editor: ResMut<Editor>,
    mut document: ResMut<Document>,
    pointer: Res<Pointer>,
    buttons: Res<ButtonInput<MouseButton>>,
    codes: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    view: View,
    terrain: Option<Single<&TerrainData>>,
    mut last_click: Local<f32>,
) {
    let (editor, document) = (&mut *editor, &mut *document);
    let Some(data) = terrain else { return };
    if !editor.selection.is_valid(&document.map.terrain) {
        editor.selection = Selection::Nothing;
    }
    editor.layer = editor
        .layer
        .min(document.map.terrain.layers.len().saturating_sub(1));

    let (camera, transform, rig) = *view;
    let ray = pointer
        .0
        .and_then(|p| camera.viewport_to_world(transform, p).ok());
    let sight = rig.sight(data.size());
    let hit = ray
        .and_then(|ray| data.raycast(ray, sight))
        .map(|hit| hit.xz());
    editor.hover = hit.filter(|_| !editor.over_ui || editor.active);
    if editor.swallow || editor.modal.is_some() {
        return;
    }
    if editor.tool == Tool::Select
        && !editor
            .filter
            .allows(editor.selection, &document.map.terrain)
    {
        editor.selection = Selection::Nothing;
    }

    if !buttons.pressed(MouseButton::Left) && editor.active {
        editor.active = false;
        editor.grabbed = None;
        editor.label = None;
        editor.base.clear();
        release(editor, document);
    }
    let pressed = buttons.just_pressed(MouseButton::Left) && !editor.over_ui;
    let shift = codes.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let control = codes.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let screen = |p: Vec2| {
        let p = Vec3::new(p.x, data.height_at(p), p.y);
        camera.world_to_viewport(transform, p).ok()
    };
    if pressed && editor.tool == Tool::Select {
        let map = &document.map.terrain;
        editor.selection = pick(
            editor.selection,
            map,
            &editor.filter,
            pointer.0,
            hit,
            screen,
        );
        editor.grabbed = pointer.0.map(|p| (map.clone(), p));
        if hit.is_none() {
            // From the side, there may be no ground under the mouse: handles still work.
            editor.active = true;
            editor.start = position(editor.selection, map).unwrap_or_default();
        }
    }
    let Some(hit) = hit else { return };
    if pressed {
        editor.active = true;
        editor.start = hit;
        editor.grip = Vec2::ZERO;
    }
    if !editor.active {
        return;
    }
    let dt = time.delta_secs().min(0.1);

    match editor.tool {
        Tool::Select => {
            if pressed {
                let at = position(editor.selection, &document.map.terrain);
                editor.grip = at.map_or(Vec2::ZERO, |p| p - hit);
            } else if hit.distance(editor.start) > 0.6 && !rig.is_level() {
                let road = matches!(editor.selection, Selection::Road(_));
                drag(editor, &mut document.map.terrain, hit, control);
                if road && let Some((before, _)) = &mut editor.grabbed {
                    // The road has a new point, which is the one that moves.
                    *before = document.map.terrain.clone();
                }
            }
        }
        Tool::Sculpt => {
            if pressed {
                editor.level = document.map.terrain.ground_height(hit);
            }
            let mode = match editor.sculpt {
                _ if control => Sculpt::Smooth,
                Sculpt::Raise if shift => Sculpt::Lower,
                Sculpt::Lower if shift => Sculpt::Raise,
                mode => mode,
            };
            sculpt(editor, &mut document.map.terrain, hit, mode, dt);
        }
        Tool::Surface => {
            let surface = if shift || control {
                None
            } else {
                editor.surface
            };
            let paint = &mut document.map.terrain.paint;
            for (at, p) in paint.around(hit, editor.radius) {
                let falloff = brush_falloff(p.distance(hit), editor.radius, editor.softness);
                let amount = falloff * (0.5 + editor.strength * 12.0) * dt;
                paint.set(at, blend_surface(paint.get(at), surface, amount));
            }
        }
        Tool::Plants | Tool::Trees => {
            let Some(layer) = document.map.terrain.layers.get_mut(editor.layer) else {
                return;
            };
            if editor.tool == Tool::Trees && !is_tree(layer) {
                return;
            }
            for (at, p) in layer.painted.around(hit, editor.radius) {
                let falloff = brush_falloff(p.distance(hit), editor.radius, editor.softness);
                let change = falloff * (0.5 + editor.strength * 10.0) * dt * 127.0;
                if change < 0.01 {
                    continue;
                }
                let now = layer.painted.get(at) as f32;
                let goal = if control {
                    0.0
                } else if shift {
                    -127.0
                } else {
                    127.0
                };
                let step = change.ceil().min((goal - now).abs());
                layer
                    .painted
                    .set(at, (now + (goal - now).signum() * step) as i8);
            }
        }
        Tool::Landform => {
            let landforms = &mut document.map.terrain.landforms;
            if pressed {
                landforms.push(Landform {
                    seed: 1 + landforms.len() as u32 * 7,
                    ..Landform::new(editor.landform, hit)
                });
                editor.selection = Selection::Landform(landforms.len() - 1);
            } else if let Selection::Landform(i) = editor.selection
                && hit.distance(editor.start) > 4.0
                && let Some(landform) = landforms.get_mut(i)
            {
                // Drawn from its centre to its edge, with the usual proportions.
                let usual = Landform::new(landform.kind, landform.center);
                landform.radius = hit.distance(editor.start);
                landform.height = usual.height * (landform.radius / usual.radius).powf(0.8);
            }
        }
        Tool::Props => {
            let props = &mut document.map.terrain.props;
            if pressed && editor.prop.is_empty() {
                editor.active = false;
                editor.say("Choisissez d'abord un modèle dans le panneau de droite.");
            } else if pressed {
                let turn = if editor.random_yaw {
                    editor.next_random()
                } else {
                    0.0
                };
                let yaw = turn * std::f32::consts::TAU;
                let (asset, scale) = (editor.prop.clone(), editor.prop_scale);
                props.push(Prop {
                    asset,
                    position: hit,
                    yaw,
                    scale,
                    ..default()
                });
                editor.selection = Selection::Prop(props.len() - 1);
            } else if let Selection::Prop(i) = editor.selection
                && hit.distance(editor.start) > 1.5
                && let Some(prop) = props.get_mut(i)
            {
                let d = hit - editor.start;
                prop.yaw = d.x.atan2(d.y);
            }
        }
        Tool::Road => {
            let profile = editor.profile;
            if !pressed {
                if let Some(draft) = &mut editor.draft {
                    // Pulled from its point, as a pen tool does.
                    if hit.distance(editor.start) > 3.0
                        && let Some(point) = draft.points.last()
                    {
                        let arrow = stepped(hit - point, control);
                        editor.label = Some(arrow_text(arrow));
                        draft.tangents.resize(draft.points.len() - 1, None);
                        draft.tangents.push(Some(arrow));
                        document.map.terrain.road_plan = draft.plan(None, profile);
                    }
                } else if matches!(editor.selection, Selection::Arrow(..))
                    && hit.distance(editor.start) > 0.3
                {
                    drag(editor, &mut document.map.terrain, hit, control);
                }
                return;
            }
            if editor.draft.is_none() {
                let map = &document.map.terrain;
                // The arrows of the last road come before a new one.
                let near = arrows(editor.selection, map)
                    .into_iter()
                    .filter_map(|arrow| {
                        let tip = position(arrow, map).and_then(screen)?;
                        let distance = tip.distance(pointer.0?);
                        (distance < 14.0).then_some((distance, arrow))
                    });
                let near = near.min_by(|a, b| a.0.total_cmp(&b.0));
                editor.selection = near.map_or(Selection::Nothing, |(_, arrow)| arrow);
                if near.is_some() {
                    editor.grip = position(editor.selection, map).map_or(Vec2::ZERO, |p| p - hit);
                    return;
                }
            }
            let now = time.elapsed_secs();
            let before = &document.map.terrain.road_plan;
            let draft = editor.draft.get_or_insert_with(|| Draft {
                before: before.clone(),
                points: vec![],
                tangents: vec![],
            });
            let far = draft
                .points
                .last()
                .is_none_or(|last| last.distance(hit) > 2.0);
            // Joining a road, or clicking twice, ends this one.
            let joins = !draft.points.is_empty() && snapped(&draft.before, hit, &profile).is_some();
            let twice = !far && now - *last_click < 0.4;
            *last_click = now;
            if far {
                let at = snapped(&draft.before, hit, &profile).unwrap_or(hit);
                draft.points.push(at);
                document.map.terrain.road_plan = draft.plan(None, profile);
            }
            if joins || twice {
                editor.finish_road(document);
            }
        }
    }
}

/// Where a road drawn to `p` gets attached, if it does.
pub fn snapped(plan: &RoadPlan, p: Vec2, profile: &RoadProfile) -> Option<Vec2> {
    let snap = snap_distance(profile);
    if let Some((node, _)) = plan.nearest_node(p).filter(|(_, d)| *d <= snap) {
        return Some(plan.nodes[node].position);
    }
    plan.nearest_road(p)
        .filter(|hit| hit.distance <= snap)
        .map(|hit| hit.position)
}

impl Draft {
    pub fn snapped(&self, p: Vec2, profile: &RoadProfile) -> Option<Vec2> {
        snapped(&self.before, p, profile)
    }
}

/// Raises, smooths or flattens the ground under the brush.
fn sculpt(editor: &mut Editor, terrain: &mut AnimeTerrain, center: Vec2, mode: Sculpt, dt: f32) {
    let (radius, softness) = (editor.radius, editor.softness);
    let cells: Vec<_> = terrain.sculpt.around(center, radius).collect();
    let speed = editor.strength * (2.0 + radius * 0.6);
    if let Sculpt::Raise | Sculpt::Lower = mode {
        let sign = if mode == Sculpt::Raise { 1.0 } else { -1.0 };
        for (at, p) in cells {
            let change = sign * speed * dt * brush_falloff(p.distance(center), radius, softness);
            terrain.sculpt.set(at, terrain.sculpt.get(at) + change);
        }
        return;
    }

    let step = terrain.sculpt.cell();
    let base = &mut editor.base;
    let mut height = |at: IVec2| {
        let p = at.as_vec2() * step;
        let sculpted = terrain.sculpt.sample(p);
        let base = base
            .entry(at)
            .or_insert_with(|| terrain.ground_height(p) - sculpted);
        *base + sculpted
    };
    let rate = 1.0 - (-dt * (1.0 + editor.strength * 14.0)).exp();
    let changes: Vec<_> = cells
        .into_iter()
        .map(|(at, p)| {
            let here = height(at);
            let goal = if mode == Sculpt::Flatten {
                editor.level
            } else {
                // Further neighbours under a large brush, or it would barely show.
                let d = ((radius / step * 0.12).round() as i32).max(1);
                let around =
                    [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y].map(|n| height(at + n * d));
                around.into_iter().sum::<f32>() * 0.25
            };
            (
                at,
                (goal - here) * rate * brush_falloff(p.distance(center), radius, softness),
            )
        })
        .collect();
    for (at, change) in changes {
        terrain.sculpt.set(at, terrain.sculpt.get(at) + change);
    }
}

pub fn position(selection: Selection, terrain: &AnimeTerrain) -> Option<Vec2> {
    let plan = &terrain.road_plan;
    match selection {
        Selection::Nothing | Selection::Road(_) => None,
        Selection::Landform(i) => terrain.landforms.get(i).map(|landform| landform.center),
        Selection::Rim(i) => terrain.landforms.get(i).map(rim),
        Selection::Prop(i) => terrain.props.get(i).map(|prop| prop.position),
        Selection::Node(i) => plan.nodes.get(i).map(|node| node.position),
        Selection::Via(i, k) => plan.roads.get(i)?.via.get(k).copied(),
        Selection::Arrow(i, k, forward) => {
            plan.roads.get(i).filter(|road| k < road.points())?;
            Some(plan.point(i, k) + plan.arrow(i, k, forward)?)
        }
    }
}

/// Moves what has a position.
pub fn put(selection: Selection, terrain: &mut AnimeTerrain, to: Vec2) {
    let half = terrain.size * 0.5;
    let inside = to.clamp(-half, half);
    match selection {
        Selection::Nothing | Selection::Road(_) => {}
        Selection::Landform(i) => terrain.landforms[i].center = to,
        Selection::Rim(i) => {
            let landform = &mut terrain.landforms[i];
            let d = to - landform.center;
            landform.radius = (d.length() / landform.stretch.clamp(0.1, 10.0)).max(2.0);
            landform.rotation = d.to_angle();
        }
        Selection::Prop(i) => terrain.props[i].position = inside,
        Selection::Node(i) => terrain.road_plan.nodes[i].position = inside,
        Selection::Via(i, k) => terrain.road_plan.roads[i].via[k] = inside,
        Selection::Arrow(i, k, forward) => {
            let plan = &mut terrain.road_plan;
            let arrow = to - plan.point(i, k);
            // Too short, it would have no direction.
            if arrow.length() > 0.5 {
                plan.set_tangent(i, k, Some(if forward { arrow } else { -arrow }));
            }
        }
    }
}

/// The arrows shown for a selection: the ones of its road, or of the roads at a node.
pub fn arrows(selection: Selection, terrain: &AnimeTerrain) -> Vec<Selection> {
    let plan = &terrain.road_plan;
    let mut points = Vec::new();
    match selection {
        Selection::Road(i) | Selection::Via(i, _) | Selection::Arrow(i, ..) => {
            let count = plan.roads.get(i).map_or(0, |road| road.points());
            points.extend((0..count).map(|k| (i, k)));
        }
        Selection::Node(node) => {
            for (i, road) in plan.roads.iter().enumerate() {
                if road.from == node {
                    points.push((i, 0));
                }
                if road.to == node {
                    points.push((i, road.points() - 1));
                }
            }
        }
        _ => {}
    }
    let sides = points
        .into_iter()
        .flat_map(|(i, k)| [(i, k, true), (i, k, false)]);
    let arrows = sides.filter(|(i, k, forward)| plan.arrow(*i, *k, *forward).is_some());
    arrows
        .map(|(i, k, forward)| Selection::Arrow(i, k, forward))
        .collect()
}

/// Angle of a direction on the map, in degrees: 0 along X, 90 along Y, as in Blender.
pub fn degrees(direction: Vec2) -> f32 {
    (-direction.y).atan2(direction.x).to_degrees()
}

/// The opposite of [`degrees`].
pub fn from_degrees(degrees: f32) -> Vec2 {
    Vec2::from_angle(-degrees.to_radians())
}

/// Every 15 degrees, if asked for.
fn stepped(arrow: Vec2, steps: bool) -> Vec2 {
    if !steps {
        return arrow;
    }
    from_degrees((degrees(arrow) / 15.0).round() * 15.0) * arrow.length()
}

fn arrow_text(arrow: Vec2) -> String {
    format!("{:.0}°   {:.0} m", degrees(arrow), arrow.length())
}

/// Handle on the edge of a landform.
fn rim(landform: &Landform) -> Vec2 {
    let reach = landform.radius * landform.stretch.clamp(0.1, 10.0);
    landform.center + Vec2::from_angle(landform.rotation) * reach
}

/// What is under the mouse: the handles first, then the roads, then the landforms.
fn pick(
    selected: Selection,
    terrain: &AnimeTerrain,
    filter: &Filter,
    pointer: Option<Vec2>,
    hit: Option<Vec2>,
    screen: impl Fn(Vec2) -> Option<Vec2>,
) -> Selection {
    let mut best = (15.0, Selection::Nothing);
    let mut try_handle = |selection: Selection| {
        if !filter.allows(selection, terrain) {
            return;
        }
        let at = position(selection, terrain).and_then(&screen);
        if let (Some(at), Some(pointer)) = (at, pointer)
            && at.distance(pointer) < best.0
        {
            best = (at.distance(pointer), selection);
        }
    };
    let plan = &terrain.road_plan;
    if let Selection::Landform(i) | Selection::Rim(i) = selected {
        try_handle(Selection::Rim(i));
    }
    arrows(selected, terrain)
        .into_iter()
        .for_each(&mut try_handle);
    (0..terrain.props.len()).for_each(|i| try_handle(Selection::Prop(i)));
    (0..plan.nodes.len()).for_each(|i| try_handle(Selection::Node(i)));
    for (i, road) in plan.roads.iter().enumerate() {
        (0..road.via.len()).for_each(|k| try_handle(Selection::Via(i, k)));
    }
    (0..terrain.landforms.len()).for_each(|i| try_handle(Selection::Landform(i)));
    if best.1 != Selection::Nothing {
        return best.1;
    }
    let Some(hit) = hit else {
        return Selection::Nothing;
    };
    if filter.allows(Selection::Road(0), terrain)
        && let Some(near) = plan.nearest_road(hit)
        && near.distance < plan.roads[near.road].profile.half_width() + 1.0
    {
        return Selection::Road(near.road);
    }
    if !filter.allows(Selection::Landform(0), terrain) {
        return Selection::Nothing;
    }
    // The smallest one, which may stand on a larger one.
    let under = terrain.landforms.iter().enumerate();
    let under = under.filter(|(_, landform)| landform.center.distance(hit) < landform.radius * 0.8);
    under
        .min_by(|a, b| a.1.radius.total_cmp(&b.1.radius))
        .map_or(Selection::Nothing, |(i, _)| Selection::Landform(i))
}

fn drag(editor: &mut Editor, terrain: &mut AnimeTerrain, hit: Vec2, steps: bool) {
    let to = hit + editor.grip;
    match editor.selection {
        Selection::Road(i) => {
            // Pulling on a road bends it there.
            let near = terrain.road_plan.nearest_road(editor.start);
            if let Some(near) = near.filter(|near| near.road == i) {
                terrain.road_plan.roads[i].insert_via(near.segment, hit);
                editor.selection = Selection::Via(i, near.segment);
                editor.grip = Vec2::ZERO;
            }
        }
        Selection::Arrow(i, k, _) => {
            let from = terrain.road_plan.point(i, k);
            let arrow = stepped(to - from, steps);
            editor.label = Some(arrow_text(arrow));
            put(editor.selection, terrain, from + arrow);
        }
        selection => put(selection, terrain, to),
    }
}

/// Once a road is where it should be, attaches it to the ones it touches.
fn release(editor: &mut Editor, document: &mut Document) {
    let bent = editor.tool == Tool::Road && matches!(editor.selection, Selection::Arrow(..));
    if editor.tool != Tool::Select && !bent {
        return;
    }
    let plan = &mut document.map.terrain.road_plan;
    let nodes = plan.nodes.len();
    if let Selection::Node(node) = editor.selection
        && let Some(at) = plan.nodes.get(node).map(|node| node.position)
        && editor.start.distance(at) > 0.6
    {
        let near = plan.nodes.iter().enumerate();
        let near = near.filter(|(i, other)| *i != node && other.position.distance(at) < 5.0);
        let near = near.min_by(|a, b| {
            a.1.position
                .distance(at)
                .total_cmp(&b.1.position.distance(at))
        });
        if let Some((into, _)) = near {
            plan.merge(node, into);
            editor.selection = Selection::Nothing;
        }
    }
    if !matches!(
        editor.selection,
        Selection::Landform(_) | Selection::Rim(_) | Selection::Prop(_)
    ) {
        let before = plan.nodes.len();
        plan.join_crossings();
        if plan.nodes.len() != before {
            editor.selection = Selection::Nothing;
        }
    }
    if plan.nodes.len() != nodes {
        editor.say("Les routes qui se touchent ont été reliées par un carrefour.");
    }
}

#[allow(clippy::too_many_arguments)]
pub fn shortcuts(
    mut editor: ResMut<Editor>,
    mut document: ResMut<Document>,
    keys: Res<ButtonInput<Key>>,
    codes: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut rig: Single<&mut Rig>,
    terrain: Option<Single<&TerrainData>>,
) {
    let (editor, document) = (&mut *editor, &mut *document);
    if editor.typing || editor.swallow || editor.modal.is_some() {
        return;
    }
    let control = codes.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = codes.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    // By their letter: these keys move from one keyboard to another.
    let letter = |c: &str| {
        [c.to_lowercase(), c.to_uppercase()]
            .into_iter()
            .any(|c| keys.just_pressed(Key::Character(c.into())))
    };
    if control && !buttons.pressed(MouseButton::Left) {
        if letter("y") || (shift && letter("z")) {
            editor.draft = None;
            document.redo();
        } else if letter("z") {
            if !undo_point(editor, document) {
                document.undo();
            }
        } else if letter("d") {
            editor.selection = editor.selection.duplicate(&mut document.map.terrain);
        }
    }
    if control {
        return;
    }

    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
    ];
    if let Some(i) = digits.iter().position(|digit| codes.just_pressed(*digit)) {
        editor.choose(Tool::ALL[i], document);
    }
    if codes.just_pressed(KeyCode::Enter) {
        editor.finish_road(document);
    }
    if codes.just_pressed(KeyCode::Escape) {
        if let Some(draft) = editor.draft.take() {
            document.map.terrain.road_plan = draft.before;
        } else {
            editor.selection = Selection::Nothing;
        }
    }
    if codes.just_pressed(KeyCode::Backspace) && editor.draft.is_some() {
        undo_point(editor, document);
    } else if codes.any_just_pressed([KeyCode::Delete, KeyCode::Backspace])
        // While dragging, X is an axis.
        || (letter("x") && editor.takes_letters() && !editor.active)
    {
        std::mem::take(&mut editor.selection).delete(&mut document.map.terrain);
    }
    if (letter("f") || codes.just_pressed(KeyCode::NumpadDecimal))
        && let Some(data) = terrain
    {
        let at = position(editor.selection, &document.map.terrain).or(editor.hover);
        if let Some(at) = at {
            rig.look_at(Vec3::new(at.x, data.height_at(at), at.y));
        }
    }
    let grow = codes.any_just_pressed([KeyCode::BracketRight, KeyCode::PageUp, KeyCode::NumpadAdd]);
    let shrink = codes.any_just_pressed([
        KeyCode::BracketLeft,
        KeyCode::PageDown,
        KeyCode::NumpadSubtract,
    ]);
    if grow || shrink {
        editor.radius = (editor.radius * if grow { 1.25 } else { 0.8 }).clamp(1.0, 150.0);
    }
}

/// Takes back the last point of the road being drawn.
fn undo_point(editor: &mut Editor, document: &mut Document) -> bool {
    let profile = editor.profile;
    let Some(draft) = &mut editor.draft else {
        return false;
    };
    draft.points.pop();
    draft.tangents.truncate(draft.points.len());
    document.map.terrain.road_plan = draft.plan(None, profile);
    if draft.points.is_empty() {
        editor.draft = None;
    }
    true
}

/// Names of the kinds of node, with a usual radius.
pub const NODE_KINDS: [(&str, PlanNodeKind); 3] = [
    ("Automatique", PlanNodeKind::Auto),
    ("Rond-point", PlanNodeKind::Roundabout { radius: 15.0 }),
    ("Cul-de-sac", PlanNodeKind::DeadEnd { radius: 9.0 }),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::Kind;

    fn flat() -> AnimeTerrain {
        AnimeTerrain {
            height: bevy_anime_terrain::HeightSource::Flat,
            ..default()
        }
    }

    #[test]
    fn brushes_shape_the_ground() {
        let (mut editor, mut terrain) = (Editor::default(), flat());
        for _ in 0..30 {
            sculpt(&mut editor, &mut terrain, Vec2::ZERO, Sculpt::Raise, 0.03);
        }
        let top = terrain.ground_height(Vec2::ZERO);
        assert!(top > 1.0 && terrain.ground_height(Vec2::X * 20.0) == 0.0);
        // Smoothing lowers the top, flattening brings everything to its level.
        editor.base.clear();
        for _ in 0..30 {
            sculpt(&mut editor, &mut terrain, Vec2::ZERO, Sculpt::Smooth, 0.03);
        }
        assert!(terrain.ground_height(Vec2::ZERO) < top);
        editor.level = 5.0;
        for _ in 0..200 {
            sculpt(&mut editor, &mut terrain, Vec2::ZERO, Sculpt::Flatten, 0.03);
        }
        assert!((terrain.ground_height(Vec2::ONE) - 5.0).abs() < 0.05);
    }

    #[test]
    fn a_draft_can_be_changed_until_it_ends() {
        let mut editor = Editor::default();
        let mut document = Document::new(default(), None);
        let points = vec![Vec2::ZERO, Vec2::X * 30.0, Vec2::new(60.0, 20.0)];
        editor.draft = Some(Draft {
            before: default(),
            points,
            tangents: vec![],
        });
        assert!(undo_point(&mut editor, &mut document));
        assert_eq!(document.map.terrain.road_plan.roads[0].via.len(), 0);
        editor.finish_road(&mut document);
        assert!(editor.draft.is_none() && document.map.terrain.road_plan.roads.len() == 1);
    }

    #[test]
    fn pulling_on_a_road_bends_it() {
        let mut editor = Editor::default();
        let mut terrain = flat();
        terrain
            .road_plan
            .draw(&[Vec2::X * -40.0, Vec2::X * 40.0], RoadProfile::lane(), 1.0);
        editor.selection = Selection::Road(0);
        drag(&mut editor, &mut terrain, Vec2::Y * 12.0, false);
        assert_eq!(editor.selection, Selection::Via(0, 0));
        assert_eq!(terrain.road_plan.roads[0].via, [Vec2::Y * 12.0]);
        editor.selection.delete(&mut terrain);
        assert!(terrain.road_plan.roads[0].via.is_empty());
    }

    #[test]
    fn arrows_are_pulled_by_their_tip() {
        let mut terrain = flat();
        terrain
            .road_plan
            .draw(&[Vec2::X * -40.0, Vec2::X * 40.0], RoadProfile::lane(), 1.0);
        let mut editor = Editor {
            selection: Selection::Road(0),
            ..default()
        };
        // One at each end, towards the road.
        let shown = arrows(editor.selection, &terrain);
        assert_eq!(
            shown,
            [Selection::Arrow(0, 0, true), Selection::Arrow(0, 1, false)]
        );
        assert!(position(shown[1], &terrain).unwrap().x < 40.0);

        editor.selection = shown[1];
        drag(&mut editor, &mut terrain, Vec2::new(40.0, 20.0), false);
        assert_eq!(position(shown[1], &terrain), Some(Vec2::new(40.0, 20.0)));
        assert_eq!(terrain.road_plan.roads[0].tangent(1), Some(Vec2::Y * -20.0));
        // By steps of 15 degrees.
        drag(&mut editor, &mut terrain, Vec2::new(41.0, 20.0), true);
        let arrow = position(shown[1], &terrain).unwrap() - Vec2::X * 40.0;
        assert!((degrees(arrow) + 90.0).abs() < 1e-3);
        editor.selection.delete(&mut terrain);
        assert!(terrain.road_plan.roads[0].tangents.is_empty());
    }

    #[test]
    fn picking_follows_the_filter() {
        let mut terrain = flat();
        terrain
            .road_plan
            .draw(&[Vec2::X * -40.0, Vec2::X * 40.0], RoadProfile::lane(), 1.0);
        terrain.props.push(Prop {
            asset: "cabin.glb".into(),
            ..default()
        });
        let pick = |filter: &Filter| {
            pick(
                Selection::Nothing,
                &terrain,
                filter,
                Some(Vec2::ZERO),
                Some(Vec2::ZERO),
                Some,
            )
        };
        let mut filter = Filter::default();
        assert_eq!(pick(&filter), Selection::Prop(0));
        filter.only(Kind::Roads);
        assert_eq!(pick(&filter), Selection::Road(0));
        filter.only(Kind::Landforms);
        assert_eq!(pick(&filter), Selection::Nothing);
    }
}
