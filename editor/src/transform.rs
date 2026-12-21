//! Moves, turns and scales what is selected with the keyboard and the mouse, as Blender
//! does: G, R or S, then X, Y or Z to stay on an axis, or a number.
//!
//! The axes are named as in Blender too: X and Y lie on the ground, Z is the height.

use bevy::{input::keyboard::Key, prelude::*};
use bevy_anime_terrain::{AnimeTerrain, TerrainData};

use crate::{
    camera::Rig,
    document::Document,
    tools::{self, Editor, Pointer, Selection, Tool},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// In the world of Bevy, where the height is Y.
    pub fn direction(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::NEG_Z,
            Self::Z => Vec3::Y,
        }
    }

    pub fn color(self) -> Color {
        match self {
            Self::X => Color::srgb(1.0, 0.27, 0.33),
            Self::Y => Color::srgb(0.55, 0.86, 0.1),
            Self::Z => Color::srgb(0.25, 0.6, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Grab,
    Rotate,
    Scale,
}

/// A change under way, until a click or Enter.
pub struct Modal {
    pub action: Action,
    pub axis: Option<Axis>,
    pub selection: Selection,
    /// Everything is computed again from there on each frame.
    before: AnimeTerrain,
    /// Where the selection was.
    pub origin: Vec3,
    /// Where the mouse was.
    start: Vec2,
    /// What is typed instead of using the mouse.
    number: String,
    /// Ends when the mouse button is released.
    held: bool,
}

/// How much to change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// In the world of Bevy.
    Move(Vec3),
    /// In radians, clockwise from above.
    Turn(f32),
    Scale(f32),
}

impl Modal {
    /// `None` if the selection cannot be changed that way.
    pub fn new(
        action: Action,
        selection: Selection,
        before: &AnimeTerrain,
        origin: Vec3,
        start: Vec2,
    ) -> Option<Self> {
        let possible = match selection {
            Selection::Nothing => false,
            Selection::Arrow(..) | Selection::Road(_) | Selection::Rim(_) | Selection::Node(_) => {
                action == Action::Grab
            }
            Selection::Landform(_)
            | Selection::Prop(_)
            | Selection::Shaft(_)
            | Selection::Via(..) => true,
        };
        possible.then(|| Self {
            action,
            axis: None,
            selection,
            before: before.clone(),
            origin,
            start,
            number: String::new(),
            held: false,
        })
    }

    fn typed(&self) -> Option<f32> {
        self.number.parse().ok()
    }

    /// Choosing an axis again frees the movement.
    fn toggle(&mut self, axis: Axis) {
        self.axis = if self.axis == Some(axis) {
            None
        } else {
            Some(axis)
        };
    }
}

/// Distance along an axis of the place closest to a ray. `None` when looking along it.
fn along(origin: Vec3, axis: Vec3, ray: Ray3d) -> Option<f32> {
    let cos = axis.dot(*ray.direction);
    let det = 1.0 - cos * cos;
    if det < 1e-3 {
        return None;
    }
    let between = ray.origin - origin;
    Some((axis.dot(between) - cos * ray.direction.dot(between)) / det)
}

fn on_plane(origin: Vec3, normal: Vec3, ray: Ray3d) -> Option<Vec3> {
    let slope = normal.dot(*ray.direction);
    let t = normal.dot(origin - ray.origin) / slope;
    // Above the horizon, the ground is nowhere.
    (slope.abs() > 1e-4 && t > 0.0).then(|| ray.origin + ray.direction * t)
}

/// Steps of `size`, if asked for.
fn snap(value: f32, size: Option<f32>) -> f32 {
    size.map_or(value, |size| (value / size).round() * size)
}

/// Heights follow the ground: only some things have their own.
pub fn has_height(selection: Selection) -> bool {
    matches!(
        selection,
        Selection::Prop(_) | Selection::Shaft(_) | Selection::Landform(_)
    )
}

/// Changes the recipe, from what it was before.
pub fn apply(terrain: &mut AnimeTerrain, selection: Selection, change: Change) {
    let half = terrain.size * 0.5;
    match change {
        Change::Move(by) => {
            let flat = by.xz();
            match selection {
                Selection::Road(i) => {
                    let plan = &mut terrain.road_plan;
                    plan.roads[i].via.iter_mut().for_each(|via| *via += flat);
                    let (from, to) = (plan.roads[i].from, plan.roads[i].to);
                    plan.nodes[from].position += flat;
                    if to != from {
                        plan.nodes[to].position += flat;
                    }
                }
                Selection::Prop(i) => {
                    let prop = &mut terrain.props[i];
                    prop.position = (prop.position + flat).clamp(-half, half);
                    prop.lift += by.y;
                }
                Selection::Shaft(i) => {
                    let shaft = &mut terrain.light_shafts[i];
                    shaft.position = (shaft.position + flat).clamp(-half, half);
                    shaft.lift += by.y;
                }
                Selection::Landform(i) => {
                    terrain.landforms[i].center += flat;
                    terrain.landforms[i].height += by.y;
                }
                _ => {
                    if let Some(at) = tools::position(selection, terrain) {
                        tools::put(selection, terrain, at + flat);
                    }
                }
            }
        }
        Change::Turn(angle) => match selection {
            Selection::Prop(i) => terrain.props[i].yaw -= angle,
            Selection::Landform(i) => terrain.landforms[i].rotation += angle,
            Selection::Via(i, k) => {
                let arrow = terrain.road_plan.arrow(i, k + 1, true);
                let turned = arrow.map(|arrow| Vec2::from_angle(angle).rotate(arrow));
                terrain.road_plan.set_tangent(i, k + 1, turned);
            }
            _ => {}
        },
        Change::Scale(by) => match selection {
            Selection::Prop(i) => {
                let scale = &mut terrain.props[i].scale;
                *scale = (*scale * by).clamp(0.01, 100.0);
            }
            Selection::Shaft(i) => {
                let radius = &mut terrain.light_shafts[i].radius;
                *radius = (*radius * by).clamp(0.05, 1000.0);
            }
            Selection::Landform(i) => {
                let landform = &mut terrain.landforms[i];
                landform.radius = (landform.radius * by).clamp(2.0, 4000.0);
                landform.height *= by;
            }
            Selection::Via(i, k) => {
                let arrow = terrain.road_plan.arrow(i, k + 1, true);
                let scaled = arrow.map(|arrow| arrow * by.max(0.05));
                terrain.road_plan.set_tangent(i, k + 1, scaled);
            }
            _ => {}
        },
    }
}

/// What the mouse and the keyboard ask for.
fn change(
    modal: &Modal,
    now: Vec2,
    stepped: bool,
    level: bool,
    camera: &Camera,
    at: &GlobalTransform,
) -> Option<Change> {
    let ray = |p: Vec2| camera.viewport_to_world(at, p).ok();
    let origin = modal.origin;
    match modal.action {
        Action::Grab => {
            let step = stepped.then_some(1.0);
            let mut by: Vec3 = if let Some(axis) = modal.axis {
                let direction = axis.direction();
                let typed = modal.typed();
                let distance = typed.or_else(|| {
                    let from = along(origin, direction, ray(modal.start)?)?;
                    Some(snap(along(origin, direction, ray(now)?)? - from, step))
                })?;
                direction * distance
            } else if let Some(distance) = modal.typed() {
                // A number alone goes along X, as in Blender.
                Vec3::X * distance
            } else {
                // On the ground, or on the plane of the view when it is seen from the side.
                let normal = if level { *at.forward() } else { Vec3::Y };
                let from = on_plane(origin, normal, ray(modal.start)?)?;
                let by = on_plane(origin, normal, ray(now)?)? - from;
                by.to_array().map(|v| snap(v, step)).into()
            };
            if !has_height(modal.selection) {
                by.y = 0.0;
            }
            by.is_finite().then_some(Change::Move(by))
        }
        Action::Rotate => {
            if let Some(degrees) = modal.typed() {
                return Some(Change::Turn(degrees.to_radians()));
            }
            let pivot = camera.world_to_viewport(at, origin).ok()?;
            let angle = (modal.start - pivot).angle_to(now - pivot);
            let step = stepped.then_some(5.0_f32.to_radians());
            angle.is_finite().then(|| Change::Turn(snap(angle, step)))
        }
        Action::Scale => {
            if let Some(by) = modal.typed() {
                return (by > 0.0).then_some(Change::Scale(by));
            }
            let pivot = camera.world_to_viewport(at, origin).ok()?;
            let by = now.distance(pivot) / modal.start.distance(pivot).max(10.0);
            Some(Change::Scale(snap(by, stepped.then_some(0.1)).max(0.01)))
        }
    }
}

fn describe(modal: &Modal, change: Change) -> String {
    let typed = if modal.number.is_empty() {
        String::new()
    } else {
        format!("  [{}]", modal.number)
    };
    let text = match change {
        Change::Move(by) => match modal.axis {
            Some(axis) => format!("{axis:?} : {:+.2} m", by.dot(axis.direction())),
            None if has_height(modal.selection) && by.y != 0.0 => {
                format!("X {:+.1}   Y {:+.1}   Z {:+.1} m", by.x, -by.z, by.y)
            }
            None => format!("X {:+.1}   Y {:+.1} m", by.x, -by.z),
        },
        Change::Turn(angle) => format!("{:+.1}°", angle.to_degrees()),
        Change::Scale(by) => format!("× {by:.2}"),
    };
    text + &typed
}

/// Digit keys by their place: on a French keyboard they need Shift to be digits.
fn digit(codes: &ButtonInput<KeyCode>) -> Option<char> {
    const ROWS: [[KeyCode; 2]; 10] = [
        [KeyCode::Digit0, KeyCode::Numpad0],
        [KeyCode::Digit1, KeyCode::Numpad1],
        [KeyCode::Digit2, KeyCode::Numpad2],
        [KeyCode::Digit3, KeyCode::Numpad3],
        [KeyCode::Digit4, KeyCode::Numpad4],
        [KeyCode::Digit5, KeyCode::Numpad5],
        [KeyCode::Digit6, KeyCode::Numpad6],
        [KeyCode::Digit7, KeyCode::Numpad7],
        [KeyCode::Digit8, KeyCode::Numpad8],
        [KeyCode::Digit9, KeyCode::Numpad9],
    ];
    let pressed = ROWS.iter().position(|row| codes.any_just_pressed(*row))?;
    char::from_digit(pressed as u32, 10)
}

type View<'w, 's> = Single<'w, 's, (&'static Camera, &'static GlobalTransform, &'static Rig)>;

#[allow(clippy::too_many_arguments)]
pub fn run(
    mut editor: ResMut<Editor>,
    mut document: ResMut<Document>,
    pointer: Res<Pointer>,
    buttons: Res<ButtonInput<MouseButton>>,
    codes: Res<ButtonInput<KeyCode>>,
    keys: Res<ButtonInput<Key>>,
    view: View,
    terrain: Option<Single<&TerrainData>>,
) {
    let (editor, document) = (&mut *editor, &mut *document);
    let (camera, at, rig) = *view;
    editor.swallow = editor.modal.is_some();
    let Some(data) = terrain else { return };
    let letter = |c: &str| {
        [c.to_lowercase(), c.to_uppercase()]
            .into_iter()
            .any(|c| keys.just_pressed(Key::Character(c.into())))
    };
    let control = codes.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = codes.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let axis = [("x", Axis::X), ("y", Axis::Y), ("z", Axis::Z)]
        .into_iter()
        .find_map(|(key, axis)| (letter(key) && !control).then_some(axis));
    let origin = |selection, terrain: &AnimeTerrain| {
        let p = tools::position(selection, terrain).or_else(|| {
            let Selection::Road(i) = selection else {
                return None;
            };
            let curve = terrain.road_plan.curve(i);
            curve.get(curve.len() / 2).map(|p| p.0)
        })?;
        let lift = match selection {
            Selection::Prop(i) => terrain.props[i].lift,
            Selection::Shaft(i) => terrain.light_shafts[i].lift,
            _ => 0.0,
        };
        Some(Vec3::new(p.x, data.height_at(p) + lift, p.y))
    };

    if editor.modal.is_none() {
        if editor.typing
            || control
            || editor.draft.is_some()
            || !editor.selection.is_valid(&document.map.terrain)
        {
            return;
        }
        // While dragging, an axis is enough. From the side, the mouse cannot follow the
        // ground: the plane of the view replaces it.
        let moved = |start: Vec2| pointer.0.is_some_and(|now| now.distance(start) > 4.0);
        if let Some((before, start, selection)) = editor.dragged()
            && (axis.is_some() || (rig.is_level() && moved(start)))
            && let Some(from) = origin(selection, before)
            && let Some(mut modal) = Modal::new(Action::Grab, selection, before, from, start)
        {
            modal.axis = axis;
            modal.held = true;
            editor.begin(modal);
        } else {
            let Some(now) = pointer.0.filter(|_| !editor.is_active()) else {
                return;
            };
            let duplicates = shift && letter("d") && editor.takes_letters();
            let action = if letter("g") || duplicates {
                Action::Grab
            } else if letter("r") {
                Action::Rotate
            } else if letter("s") && editor.takes_letters() {
                Action::Scale
            } else {
                return;
            };
            if !matches!(
                editor.tool,
                Tool::Select | Tool::Props | Tool::Landform | Tool::Shafts
            ) {
                return;
            }
            if duplicates {
                let old = editor.selection;
                let place = tools::position(old, &document.map.terrain);
                let copy = old.duplicate(&mut document.map.terrain);
                if copy == old {
                    return;
                }
                if let Some(place) = place {
                    tools::put(copy, &mut document.map.terrain, place);
                }
                editor.selection = copy;
            }
            let map = &document.map.terrain;
            let Some(from) = origin(editor.selection, map) else {
                return;
            };
            match Modal::new(action, editor.selection, map, from, now) {
                Some(modal) => editor.begin(modal),
                None => {
                    editor.say("Cet élément se déplace seulement (G).");
                    return;
                }
            }
        }
    }

    let Some(modal) = &mut editor.modal else {
        return;
    };
    let mut refused = false;
    if editor.swallow
        && let Some(axis) = axis.filter(|_| modal.action == Action::Grab)
    {
        modal.toggle(axis);
    }
    if modal.axis == Some(Axis::Z) && !has_height(modal.selection) {
        modal.axis = None;
        refused = true;
    }
    if let Some(digit) = digit(&codes) {
        modal.number.push(digit);
    }
    if (letter(".") || letter(",") || codes.just_pressed(KeyCode::NumpadDecimal))
        && !modal.number.contains('.')
    {
        modal.number.push('.');
    }
    if codes.any_just_pressed([KeyCode::NumpadSubtract, KeyCode::Minus]) {
        modal.number = match modal.number.strip_prefix('-') {
            Some(rest) => rest.into(),
            None => format!("-{}", modal.number),
        };
    }
    if codes.just_pressed(KeyCode::Backspace) {
        modal.number.pop();
    }

    let cancel = codes.just_pressed(KeyCode::Escape) || buttons.just_pressed(MouseButton::Right);
    let confirm = codes.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
        || if modal.held {
            !buttons.pressed(MouseButton::Left)
        } else {
            buttons.just_pressed(MouseButton::Left)
        };
    let mut label = None;
    let mut terrain = modal.before.clone();
    if !cancel && let Some(now) = pointer.0 {
        if let Some(change) = change(modal, now, control, rig.is_level(), camera, at) {
            apply(&mut terrain, modal.selection, change);
            label = Some(describe(modal, change));
        } else if let Some(axis) = modal.axis {
            label = Some(format!("{axis:?} : invisible depuis cette vue"));
        }
    }
    if document.map.terrain != terrain {
        document.map.terrain = terrain;
    }
    editor.label = label;
    if refused {
        editor.say("Les routes et les points suivent le sol : pas de mouvement en Z.");
    }
    if cancel || confirm {
        editor.end_modal(confirm && !cancel, document);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_anime_terrain::{Prop, RoadProfile};

    #[test]
    fn rays_find_their_place_on_an_axis() {
        // From above and behind.
        let ray = |x: f32| {
            let from = Vec3::new(0.0, 20.0, 20.0);
            Ray3d::new(from, Dir3::new(Vec3::new(x, 0.0, 0.0) - from).unwrap())
        };
        let at = along(Vec3::ZERO, Vec3::X, ray(7.0)).unwrap();
        assert!((at - 7.0).abs() < 1e-3);
        // Looking straight down, the height cannot be seen.
        let down = Ray3d::new(Vec3::Y * 50.0, Dir3::NEG_Y);
        assert!(along(Vec3::ZERO, Vec3::Y, down).is_none());
        assert!(on_plane(Vec3::ZERO, Vec3::Y, down).unwrap().length() < 1e-4);
    }

    #[test]
    fn changes_apply_to_each_kind() {
        let mut terrain = AnimeTerrain::default();
        terrain.props.push(Prop::default());
        apply(
            &mut terrain,
            Selection::Prop(0),
            Change::Move(Vec3::new(2.0, 3.0, -4.0)),
        );
        apply(&mut terrain, Selection::Prop(0), Change::Scale(2.0));
        let prop = &terrain.props[0];
        assert_eq!(
            (prop.position, prop.lift, prop.scale),
            (Vec2::new(2.0, -4.0), 3.0, 2.0)
        );

        let points = [Vec2::X * -40.0, Vec2::ZERO, Vec2::X * 40.0];
        terrain.road_plan.draw(&points, RoadProfile::lane(), 1.0);
        apply(
            &mut terrain,
            Selection::Road(0),
            Change::Move(Vec3::Z * 10.0),
        );
        let plan = &terrain.road_plan;
        assert_eq!(
            (plan.point(0, 0).y, plan.point(0, 1).y, plan.point(0, 2).y),
            (10.0, 10.0, 10.0)
        );
        // Turning a point turns its arrow.
        apply(
            &mut terrain,
            Selection::Via(0, 0),
            Change::Turn(std::f32::consts::FRAC_PI_2),
        );
        let arrow = terrain.road_plan.arrow(0, 1, true).unwrap();
        assert!(arrow.normalize().dot(Vec2::Y) > 0.999);
    }

    #[test]
    fn an_axis_can_be_chosen_again_to_free_it() {
        let terrain = AnimeTerrain {
            props: vec![Prop::default()],
            ..default()
        };
        let new =
            |action, selection| Modal::new(action, selection, &terrain, Vec3::ZERO, Vec2::ZERO);
        let mut modal = new(Action::Grab, Selection::Prop(0)).unwrap();
        modal.toggle(Axis::X);
        modal.toggle(Axis::Z);
        assert_eq!(modal.axis, Some(Axis::Z));
        modal.toggle(Axis::Z);
        assert_eq!(modal.axis, None);
        modal.number = "-2.5".into();
        assert_eq!(modal.typed(), Some(-2.5));
        assert!(new(Action::Scale, Selection::Road(0)).is_none());
    }
}
