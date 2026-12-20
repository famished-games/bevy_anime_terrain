//! Turns around a point of the ground.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::{
    camera::{Exposure, ScalingMode},
    core_pipeline::tonemapping::Tonemapping,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    light::CascadeShadowConfigBuilder,
    prelude::*,
};
use bevy_anime_terrain::TerrainData;

use crate::{document::Document, tools::Editor};

/// Where to look from, as on the cube of CAD software. Named as in Blender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Top,
    Front,
    Back,
    Right,
    Left,
}

impl Face {
    pub const ALL: [Self; 5] = [Self::Top, Self::Front, Self::Back, Self::Right, Self::Left];

    /// Yaw and pitch.
    pub fn angles(self) -> (f32, f32) {
        match self {
            Self::Top => (0.0, FRAC_PI_2),
            Self::Front => (0.0, 0.0),
            Self::Back => (PI, 0.0),
            Self::Right => (FRAC_PI_2, 0.0),
            Self::Left => (-FRAC_PI_2, 0.0),
        }
    }
}

#[derive(Component)]
pub struct Rig {
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    /// Without perspective.
    flat: bool,
    /// Flat only because it looks at a face: perspective comes back by turning away.
    face: bool,
    /// The view it is turning to.
    goal: Option<(f32, f32)>,
}

/// Vertical field of view, the usual one of Bevy.
const FIELD: f32 = std::f32::consts::FRAC_PI_4;

impl Rig {
    /// To see a whole map.
    pub fn over(size: Vec2) -> Self {
        let distance = size.max_element().clamp(20.0, 1200.0) * 0.55;
        Self::new(Vec3::ZERO, distance, 0.5, 0.6)
    }

    fn new(target: Vec3, distance: f32, yaw: f32, pitch: f32) -> Self {
        Self {
            target,
            distance,
            yaw,
            pitch,
            flat: false,
            face: false,
            goal: None,
        }
    }

    /// How much farther than usual to see, for the haze not to hide a map seen from above.
    pub fn haze_shift(&self) -> f32 {
        ((self.distance - 60.0).max(0.0) / 10.0).round() * 10.0
    }

    pub fn look_at(&mut self, target: Vec3) {
        self.target = target;
        self.distance = self.distance.min(90.0);
    }

    #[cfg(feature = "script")]
    pub fn set(&mut self, values: [f32; 6]) {
        let [x, y, z, distance, yaw, pitch] = values;
        *self = Self::new(Vec3::new(x, y, z), distance, yaw, pitch);
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0)
    }

    pub fn is_flat(&self) -> bool {
        self.flat
    }

    /// Seen exactly from the side: the ground is then only a line.
    pub fn is_level(&self) -> bool {
        self.pitch < 0.02
    }

    pub fn toggle_flat(&mut self) {
        self.flat = !self.flat;
        self.face = false;
    }

    pub fn look_from(&mut self, face: Face) {
        let (yaw, pitch) = face.angles();
        // The shortest way around.
        let turn = (yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        self.goal = Some((self.yaw + turn, pitch));
    }

    pub fn orbit(&mut self, by: Vec2) {
        if by == Vec2::ZERO {
            return;
        }
        self.goal = None;
        if self.face {
            (self.flat, self.face) = (false, false);
        }
        self.yaw -= by.x;
        self.pitch = (self.pitch + by.y).clamp(0.03, 1.55);
    }

    /// Goes on turning towards the chosen view.
    fn turn(&mut self, dt: f32) {
        let Some((yaw, pitch)) = self.goal else {
            return;
        };
        let rate = 1.0 - (-dt * 16.0).exp();
        self.yaw += (yaw - self.yaw) * rate;
        self.pitch += (pitch - self.pitch) * rate;
        if (yaw - self.yaw).abs() + (pitch - self.pitch).abs() < 0.01 {
            (self.yaw, self.pitch, self.goal) = (yaw, pitch, None);
            if !self.flat {
                (self.flat, self.face) = (true, true);
            }
        }
    }

    /// How far a place looks, for the handles to keep their size on the screen.
    pub fn depth(&self, at: Vec3, eye: Vec3) -> f32 {
        if self.flat {
            self.distance
        } else {
            at.distance(eye)
        }
    }

    /// How far to look for the ground.
    pub fn sight(&self, size: Vec2) -> f32 {
        if self.flat {
            (self.back(size) + self.distance) * 2.0
        } else {
            6000.0
        }
    }

    /// Without perspective, what is behind the camera is seen too: nothing is cut.
    fn back(&self, size: Vec2) -> f32 {
        size.length() + 500.0
    }

    fn projection(&self, size: Vec2) -> Projection {
        if !self.flat {
            return Projection::Perspective(PerspectiveProjection {
                far: 6000.0,
                ..default()
            });
        }
        let viewport_height = 2.0 * self.distance * (FIELD * 0.5).tan();
        Projection::Orthographic(OrthographicProjection {
            near: -self.back(size),
            far: self.back(size) + self.distance,
            scaling_mode: ScalingMode::FixedVertical { viewport_height },
            ..OrthographicProjection::default_3d()
        })
    }

    fn transform(&self) -> Transform {
        let rotation = self.rotation();
        Transform::from_translation(self.target + rotation * Vec3::Z * self.distance)
            .with_rotation(rotation)
    }
}

/// Position of the sun, only for the editor: games have their own light.
#[derive(Resource)]
pub struct Sun {
    /// In degrees.
    pub around: f32,
    pub height: f32,
}

impl Default for Sun {
    fn default() -> Self {
        Self {
            around: -60.0,
            height: 42.0,
        }
    }
}

pub fn setup(mut commands: Commands, document: Res<Document>) {
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            illuminance: 6000.0,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: 250.0,
            ..default()
        }
        .build(),
    ));
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            far: 6000.0,
            ..default()
        }),
        Tonemapping::Linear,
        Exposure::default(),
        AmbientLight {
            brightness: 900.0,
            ..default()
        },
        Rig::over(document.map.terrain.size),
    ));
}

pub fn place_sun(sun: Res<Sun>, mut light: Single<&mut Transform, With<DirectionalLight>>) {
    if sun.is_changed() {
        let (around, height) = (sun.around.to_radians(), sun.height.to_radians());
        **light = Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, around, -height, 0.0));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn fly(
    camera: Single<(&mut Rig, &mut Transform, &mut Projection)>,
    editor: Res<Editor>,
    document: Res<Document>,
    buttons: Res<ButtonInput<MouseButton>>,
    codes: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    terrain: Option<Single<&TerrainData>>,
    mut held: Local<Option<MouseButton>>,
    mut shown: Local<Option<(bool, f32, Vec2)>>,
) {
    let (mut rig, mut transform, mut projection) = camera.into_inner();
    let size = document.map.terrain.size;
    rig.turn(time.delta_secs());
    // A drag that starts on the terrain goes on over the panels.
    for button in [MouseButton::Right, MouseButton::Middle] {
        // A right click may have been to give up a movement.
        let free = !editor.swallow || button == MouseButton::Middle;
        if buttons.just_pressed(button) && !editor.over_ui && free {
            *held = Some(button);
        }
    }
    if held.is_some_and(|button| !buttons.pressed(button)) {
        *held = None;
    }
    let turn = Quat::from_rotation_y(rig.yaw);
    let mut step = Vec3::ZERO;
    match *held {
        Some(MouseButton::Right) => {
            rig.orbit(motion.delta * 0.005);
        }
        Some(_) => {
            let by = motion.delta * rig.distance * 0.0015;
            // From the side, up and down instead of near and far.
            let level = rig.is_level();
            step = if level {
                Vec3::new(-by.x, by.y, 0.0)
            } else {
                Vec3::new(-by.x, 0.0, -by.y)
            };
        }
        None => {}
    }
    let control = codes.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let listens = !editor.typing && editor.modal.is_none() && !editor.swallow;
    if listens {
        numpad(&mut rig, &codes, size);
    }
    if listens && !control {
        // By their place on the keyboard: WASD, or ZQSD in French. Once something is
        // selected, letters are shortcuts for it, and only arrows move.
        let letters = !editor.takes_letters();
        let held = |[letter, arrow]: [KeyCode; 2]| {
            f32::from((letters && codes.pressed(letter)) || codes.pressed(arrow))
        };
        let axis = |plus: [KeyCode; 2], minus: [KeyCode; 2]| held(plus) - held(minus);
        let keys = Vec3::new(
            axis(
                [KeyCode::KeyD, KeyCode::ArrowRight],
                [KeyCode::KeyA, KeyCode::ArrowLeft],
            ),
            0.0,
            axis(
                [KeyCode::KeyS, KeyCode::ArrowDown],
                [KeyCode::KeyW, KeyCode::ArrowUp],
            ),
        );
        step += keys.normalize_or_zero() * rig.distance * 1.2 * time.delta_secs();
        if letters {
            let spin = axis([KeyCode::KeyE; 2], [KeyCode::KeyQ; 2]);
            rig.orbit(Vec2::NEG_X * spin * 1.6 * time.delta_secs());
        }
    }
    rig.target += turn * step;
    if !editor.over_ui {
        let zoom = 1.0 - scroll.delta.y.clamp(-3.0, 3.0) * 0.12;
        let before = rig.distance;
        rig.distance = (rig.distance * zoom).clamp(3.0, 2500.0);
        // Closer to what is under the mouse.
        if zoom < 1.0
            && let Some(hover) = editor.hover
        {
            let pull = (1.0 - rig.distance / before) * 0.8;
            let to = Vec3::new(hover.x, rig.target.y, hover.y);
            rig.target = rig.target.lerp(to, pull);
        }
    }
    if let Some(data) = terrain {
        let half = data.size() * 0.5;
        let at = rig.target.xz().clamp(-half, half);
        rig.target = Vec3::new(at.x, rig.target.y, at.y);
        // From the side, the height is free.
        if !rig.is_level() {
            let rate = 1.0 - (-time.delta_secs() * 9.0).exp();
            rig.target.y += (data.height_at(at) - rig.target.y) * rate;
        }
        *transform = rig.transform();
        // Never under the ground.
        if !rig.flat {
            let eye = transform.translation;
            transform.translation.y = eye.y.max(data.height_at(eye.xz()) + 1.0);
        }
    } else {
        *transform = rig.transform();
    }
    let wanted = (rig.flat, if rig.flat { rig.distance } else { 0.0 }, size);
    if *shown != Some(wanted) {
        *shown = Some(wanted);
        *projection = rig.projection(size);
    }
}

/// The views of Blender.
fn numpad(rig: &mut Rig, codes: &ButtonInput<KeyCode>, size: Vec2) {
    let opposite = codes.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    for (key, face, other) in [
        (KeyCode::Numpad7, Face::Top, Face::Top),
        (KeyCode::Numpad1, Face::Front, Face::Back),
        (KeyCode::Numpad3, Face::Right, Face::Left),
    ] {
        if codes.just_pressed(key) {
            rig.look_from(if opposite { other } else { face });
        }
    }
    if codes.just_pressed(KeyCode::Numpad5) {
        rig.toggle_flat();
    }
    if codes.just_pressed(KeyCode::Home) {
        (rig.target, rig.distance) = (Vec3::ZERO, Rig::over(size).distance);
    }
    let step = 15.0_f32.to_radians();
    for (key, by) in [
        (KeyCode::Numpad4, Vec2::X),
        (KeyCode::Numpad6, Vec2::NEG_X),
        (KeyCode::Numpad8, Vec2::Y),
        (KeyCode::Numpad2, Vec2::NEG_Y),
    ] {
        if codes.just_pressed(key) {
            rig.orbit(by * step);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_are_reached_by_the_shortest_way() {
        for face in Face::ALL {
            let mut rig = Rig::new(Vec3::ZERO, 50.0, 7.0, 0.6);
            rig.look_from(face);
            assert!((rig.goal.unwrap().0 - 7.0).abs() <= PI + 1e-4);
            for _ in 0..200 {
                rig.turn(0.016);
            }
            let (yaw, pitch) = face.angles();
            let view = Quat::from_euler(EulerRot::YXZ, yaw, -pitch, 0.0);
            assert!(rig.rotation().angle_between(view) < 1e-2 && rig.flat && rig.goal.is_none());
            // Turning away brings the perspective back.
            rig.orbit(Vec2::X * 0.1);
            assert!(!rig.flat);
        }
    }

    #[test]
    fn a_chosen_projection_is_kept() {
        let mut rig = Rig::over(Vec2::splat(200.0));
        rig.toggle_flat();
        rig.orbit(Vec2::X);
        assert!(rig.flat);
    }
}
