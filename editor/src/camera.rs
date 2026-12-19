//! Turns around a point of the ground.

use bevy::{
    camera::Exposure,
    core_pipeline::tonemapping::Tonemapping,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    light::CascadeShadowConfigBuilder,
    prelude::*,
};
use bevy_anime_terrain::TerrainData;

use crate::tools::Editor;

#[derive(Component)]
pub struct Rig {
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
}

impl Rig {
    /// To see a whole map.
    pub fn over(size: Vec2) -> Self {
        let distance = size.max_element().clamp(20.0, 1200.0) * 0.55;
        Self { target: Vec3::ZERO, distance, yaw: 0.5, pitch: 0.6 }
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
        *self = Self { target: Vec3::new(x, y, z), distance, yaw, pitch };
    }

    fn transform(&self) -> Transform {
        let rotation = Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0);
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
        Self { around: -60.0, height: 42.0 }
    }
}

pub fn setup(mut commands: Commands, document: Res<crate::document::Document>) {
    commands.spawn((
        DirectionalLight { shadow_maps_enabled: true, illuminance: 6000.0, ..default() },
        CascadeShadowConfigBuilder { maximum_distance: 250.0, ..default() }.build(),
    ));
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { far: 6000.0, ..default() }),
        Tonemapping::Linear,
        Exposure::default(),
        AmbientLight { brightness: 900.0, ..default() },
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
    camera: Single<(&mut Rig, &mut Transform)>,
    editor: Res<Editor>,
    buttons: Res<ButtonInput<MouseButton>>,
    codes: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    terrain: Option<Single<&TerrainData>>,
    mut held: Local<Option<MouseButton>>,
) {
    let (mut rig, mut transform) = camera.into_inner();
    // A drag that starts on the terrain goes on over the panels.
    for button in [MouseButton::Right, MouseButton::Middle] {
        if buttons.just_pressed(button) && !editor.over_ui {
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
            rig.yaw -= motion.delta.x * 0.005;
            rig.pitch = (rig.pitch + motion.delta.y * 0.005).clamp(0.03, 1.55);
        }
        Some(_) => {
            step = Vec3::new(-motion.delta.x, 0.0, -motion.delta.y) * rig.distance * 0.0015;
        }
        None => {}
    }
    let control = codes.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if !editor.typing && !control {
        // By their place on the keyboard: WASD, or ZQSD in French.
        let axis = |plus: [KeyCode; 2], minus: [KeyCode; 2]| {
            f32::from(codes.any_pressed(plus)) - f32::from(codes.any_pressed(minus))
        };
        let keys = Vec3::new(
            axis([KeyCode::KeyD, KeyCode::ArrowRight], [KeyCode::KeyA, KeyCode::ArrowLeft]),
            0.0,
            axis([KeyCode::KeyS, KeyCode::ArrowDown], [KeyCode::KeyW, KeyCode::ArrowUp]),
        );
        step += keys.normalize_or_zero() * rig.distance * 1.2 * time.delta_secs();
        let spin = axis([KeyCode::KeyE; 2], [KeyCode::KeyQ; 2]);
        rig.yaw += spin * 1.6 * time.delta_secs();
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
        let ground = data.height_at(at);
        rig.target = Vec3::new(at.x, rig.target.y, at.y);
        let rate = 1.0 - (-time.delta_secs() * 9.0).exp();
        rig.target.y += (ground - rig.target.y) * rate;
        *transform = rig.transform();
        // Never under the ground.
        let eye = transform.translation;
        transform.translation.y = eye.y.max(data.height_at(eye.xz()) + 1.0);
    } else {
        *transform = rig.transform();
    }
}
