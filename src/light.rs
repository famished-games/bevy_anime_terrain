//! The light of an [`AnimeTerrainStyle`]: a sun whose colour follows its height, and what
//! it does in the eye, halos and rays.

use bevy::{
    core_pipeline::{
        Core3dSystems,
        fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin},
        tonemapping::tonemapping,
    },
    ecs::{query::QueryItem, schedule::ScheduleConfigs, system::BoxedSystem},
    platform::collections::HashMap,
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter, bloom},
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems, extract_component::ExtractComponent,
        render_resource::ShaderType, sync_component::SyncComponent,
    },
    shader::ShaderRef,
};

use crate::{AnimeTerrainStyle, TerrainQuality, TerrainView, quality::renew_bind_groups};

const RAYS_SHADER: &str = "embedded://bevy_anime_terrain/shaders/rays.wesl";
/// Below this height of the sun, in degrees, the moon lights the scene.
const MOONRISE: f32 = -3.0;
/// On either side of `MOONRISE`, in degrees, the direct light fades out then back in, so
/// that the sun can hand over to the moon without a jump.
const HANDOVER: f32 = 4.0;
/// How high the moon stands when it takes over, then once the night has fallen, in degrees.
const MOON_RISING: f32 = 8.0;
const MOON_HEIGHT: f32 = 38.0;
/// How far below `MOONRISE` the sun must go for the moon to stand at `MOON_HEIGHT`.
const MOON_CLIMB: f32 = 15.0;
/// Colour of the moonlight, dimmer than the sun for the meshes lit as usual.
const MOONLIGHT: Vec3 = Vec3::new(0.62 * 0.3, 0.72 * 0.3, 0.3);

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// On the `DirectionalLight` of the scene: the style of the terrain then places it and
/// colours it. See [`AnimeTerrainStyle::sun`].
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct StyledSun;

/// On the camera: halos around what is bright, and rays of the sun between what hides it.
/// See [`AnimeTerrainStyle::glow`] and [`AnimeTerrainStyle::rays`].
#[derive(Component, ShaderType, Clone, Copy, Debug, Default)]
#[require(Bloom)]
pub struct StyledView {
    /// On the screen, then how strong the rays are, and the width of the screen for its
    /// height.
    sun: Vec4,
    tint: Vec4,
}

impl SyncComponent<RenderApp> for StyledView {
    type Target = Self;
}

impl ExtractComponent<RenderApp> for StyledView {
    type QueryData = &'static Self;
    type QueryFilter = ();
    type Out = Self;

    /// Without rays to draw, there is no need to copy the picture.
    fn extract_component(view: QueryItem<'_, '_, Self::QueryData>) -> Option<Self> {
        (view.sun.z > 0.001).then_some(*view)
    }
}

impl FullscreenMaterial for StyledView {
    fn fragment_shader() -> ShaderRef {
        RAYS_SHADER.into()
    }

    /// After the halos: left unordered, either may run first, and the halos then show on
    /// some frames only, which makes the sky and the haze flicker.
    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system
            .in_set(Core3dSystems::PostProcess)
            .after(bloom)
            .before(tonemapping)
    }
}

impl AnimeTerrainStyle {
    /// How the light is turned, for a `DirectionalLight`: the sun, or at night the moon.
    pub fn sun_rotation(&self) -> Quat {
        let [around, height] = if self.moon_up() {
            [self.sun.x + 180.0, self.moon_height()]
        } else {
            [self.sun.x, self.sun.y.max(1.5)]
        }
        .map(f32::to_radians);
        Quat::from_euler(EulerRot::YXZ, around, -height, 0.0)
    }

    /// Whether the moon has taken the place of the sun.
    pub fn moon_up(&self) -> bool {
        self.sun.y < MOONRISE
    }

    /// How much direct light there is, from 0 to 1: 1 most of the time, but it fades out
    /// as the sun sets, and back in as the moon rises, so the light never jumps.
    pub fn direct_light(&self) -> f32 {
        smooth((self.sun.y - MOONRISE).abs() / HANDOVER)
    }

    /// How high the moon stands, in degrees: low on the horizon when it takes over, then
    /// higher as the night deepens.
    fn moon_height(&self) -> f32 {
        let t = smooth((MOONRISE - self.sun.y) / MOON_CLIMB);
        MOON_RISING + (MOON_HEIGHT - MOON_RISING) * t
    }

    /// 0 in the day, 1 at night, in between at dusk.
    pub fn night(&self) -> f32 {
        let t = ((2.0 - self.sun.y) / 12.0).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// How hard the gusts blow, from 0 to 1: a storm brings them too.
    pub fn gustiness(&self) -> f32 {
        self.gusts
            .clamp(0.0, 1.0)
            .max(self.storm.clamp(0.0, 1.0) * 0.8)
    }

    /// How much of the sky the clouds hide, from 0 to 1.
    pub fn overcast(&self) -> f32 {
        let wet = |v: f32| v.clamp(0.0, 1.0);
        wet(self.rain)
            .max(wet(self.storm))
            .max(wet(self.snowfall) * 0.85)
            * 0.92
    }

    /// 0 for a high sun, 1 when it is about to set. The evening fades into the night.
    pub(crate) fn lowness(&self) -> f32 {
        let t = ((42.0 - self.sun.y) / 34.0).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t) * self.warmth.clamp(0.0, 1.0) * (1.0 - self.night())
    }

    /// White at noon, golden then orange in the evening, pale blue under the moon. Dimmer
    /// at night, for the meshes lit as usual: the terrain only takes its colour.
    /// Around moonrise, the colour goes from the one to the other, and dims: see
    /// [`direct_light`](Self::direct_light).
    pub fn sun_color(&self) -> Color {
        let moon = smooth((MOONRISE + HANDOVER - self.sun.y) / (2.0 * HANDOVER));
        // Never black: the shaders take the hue of the light, whatever its strength.
        let color = self.day_color().lerp(MOONLIGHT, moon) * self.direct_light().max(0.05);
        Color::linear_rgb(color.x, color.y, color.z)
    }

    /// The colour of the sun, for its height.
    fn day_color(&self) -> Vec3 {
        let noon = Vec3::ONE.lerp(Vec3::new(1.0, 0.96, 0.86), self.warmth.clamp(0.0, 1.0));
        let t = ((42.0 - self.sun.y) / 34.0).clamp(0.0, 1.0);
        let low = t * t * (3.0 - 2.0 * t) * self.warmth.clamp(0.0, 1.0);
        let golden = noon.lerp(Vec3::new(1.0, 0.80, 0.50), (low * 1.6).min(1.0));
        let color = golden.lerp(Vec3::new(1.0, 0.62, 0.36), (low * 2.0 - 1.0).max(0.0));
        color * (1.0 - self.night() * 0.6)
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.add_plugins(FullscreenMaterialPlugin::<StyledView>::default())
        .add_systems(
            PostUpdate,
            (
                place_sun.before(TransformSystems::Propagate),
                light_views.after(TransformSystems::Propagate),
            ),
        );
    // The rays come and go.
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(
            Render,
            renew_bind_groups::<StyledView>.in_set(RenderSystems::PrepareResourcesFlush),
        );
    }
}

fn place_sun(
    styles: Query<Ref<AnimeTerrainStyle>>,
    mut suns: Query<(&mut Transform, &mut DirectionalLight, Ref<StyledSun>)>,
) {
    let Some(style) = styles.iter().next() else {
        return;
    };
    for (mut transform, mut light, marker) in &mut suns {
        if style.is_changed() || marker.is_added() {
            transform.rotation = style.sun_rotation();
            light.color = style.sun_color();
        }
    }
}

/// What `light_views` sets on each camera.
type LitView<'a> = (
    Entity,
    &'a Camera,
    &'a GlobalTransform,
    &'a Projection,
    &'a mut StyledView,
    &'a mut Bloom,
    Option<&'a mut AmbientLight>,
);

fn light_views(
    styles: Query<&AnimeTerrainStyle>,
    suns: Query<(&GlobalTransform, &DirectionalLight)>,
    shown: Res<TerrainView>,
    quality: Res<TerrainQuality>,
    mut views: Query<LitView>,
    // The brightness given by the game, then the one set here.
    mut ambient: Local<HashMap<Entity, (f32, f32)>>,
) {
    let Some(style) = styles.iter().next() else {
        return;
    };
    let sun = suns.iter().next();
    for (entity, camera, transform, projection, mut view, mut bloom, light) in &mut views {
        // Meshes lit as usual get darker at night, and under the clouds.
        if let Some(mut light) = light {
            let (given, set) = ambient.entry(entity).or_insert((light.brightness, -1.0));
            if light.brightness != *set {
                *given = light.brightness;
            }
            let dim = (1.0 - style.night() * 0.85) * (1.0 - style.overcast() * 0.3);
            *set = *given * dim;
            if light.brightness != *set {
                light.brightness = *set;
            }
        }
        // The other views are there to be read.
        let painted = matches!(*shown, TerrainView::Normal | TerrainView::Wireframe);
        let painted = f32::from(painted && quality.glow);
        let glow = style.glow.clamp(0.0, 1.0) * painted;
        if bloom.intensity != glow * 0.3 {
            *bloom = Bloom {
                intensity: glow * 0.3,
                low_frequency_boost: 0.5,
                // The colours are final: only the brightest ones spread.
                prefilter: BloomPrefilter {
                    threshold: 0.72,
                    threshold_softness: 0.5,
                },
                composite_mode: BloomCompositeMode::Additive,
                ..Bloom::NATURAL
            };
        }
        let seen = sun.and_then(|(sun, light)| {
            // Nothing to see from a plan.
            if !matches!(projection, Projection::Perspective(_)) {
                return None;
            }
            let way = sun.back();
            let facing = transform.forward().dot(*way);
            let at = camera.world_to_ndc(transform, transform.translation() + way * 100.0)?;
            let size = camera.physical_viewport_size()?.as_vec2();
            // They fade as the sun leaves the screen.
            let out = at.truncate().abs().max_element();
            let there = 1.0 - ((out - 1.0) / 0.6).clamp(0.0, 1.0);
            // Rays are for the sun: under the moon, they would only be streaks.
            let moon = if style.moon_up() { 0.0 } else { 1.0 };
            let clear = 1.0 - style.overcast();
            let strength = style.rays.clamp(0.0, 1.0)
                * style.direct_light()
                * painted
                * there
                * f32::from(facing > 0.0)
                * moon
                * clear;
            let uv = Vec2::new(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5);
            Some((
                uv.extend(strength).extend(size.x / size.y.max(1.0)),
                light.color.to_linear().to_vec4(),
            ))
        });
        let (sun, tint) = seen.unwrap_or_default();
        if view.sun != sun || view.tint != tint {
            (view.sun, view.tint) = (sun, tint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_low_sun_is_warmer() {
        let at = |height: f32| {
            let style = AnimeTerrainStyle {
                sun: Vec2::new(0.0, height),
                ..default()
            };
            let color = style.sun_color().to_linear();
            (color.red, color.blue)
        };
        let mut last = 2.0;
        for height in [60.0, 35.0, 25.0, 15.0, 6.0] {
            let (red, blue) = at(height);
            assert!(red == 1.0 && blue < last, "{height}: {blue}");
            last = blue;
        }
    }

    #[test]
    fn the_sun_shines_down() {
        for height in [5.0, 42.0, 90.0] {
            let style = AnimeTerrainStyle {
                sun: Vec2::new(-60.0, height),
                ..default()
            };
            let ray = style.sun_rotation() * Vec3::NEG_Z;
            assert!((ray.y + height.to_radians().sin()).abs() < 1e-4);
        }
    }

    #[test]
    fn the_moon_rises_at_night() {
        let at = |height: f32| AnimeTerrainStyle {
            sun: Vec2::new(-60.0, height),
            ..default()
        };
        // Day, dusk, then night.
        assert_eq!(at(30.0).night(), 0.0);
        assert!(at(-2.0).night() > 0.0 && at(-2.0).night() < 1.0);
        assert_eq!(at(-20.0).night(), 1.0);
        assert!(!at(-2.0).moon_up() && at(-20.0).moon_up());
        // From the other side of the sky, and still shining down.
        let sun = at(10.0).sun_rotation() * Vec3::NEG_Z;
        let moon = at(-20.0).sun_rotation() * Vec3::NEG_Z;
        assert!(moon.y < -0.5);
        assert!(sun.xz().dot(moon.xz()) < 0.0);
        // A pale blue light.
        let color = at(-20.0).sun_color().to_linear();
        assert!(color.blue > color.red);
    }

    /// From the sun to the moon, the light seen on the ground changes a little at a time.
    #[test]
    fn the_sun_hands_over_to_the_moon_smoothly() {
        let at = |height: f32| {
            let style = AnimeTerrainStyle {
                sun: Vec2::new(-60.0, height),
                ..default()
            };
            let color = style.sun_color().to_linear();
            let way = style.sun_rotation() * Vec3::NEG_Z;
            (
                way * style.direct_light(),
                Vec3::new(color.red, color.green, color.blue),
            )
        };
        let mut height = 10.0;
        let mut last = at(height);
        while height > -25.0 {
            height -= 0.05;
            let now = at(height);
            assert!(now.0.distance(last.0) < 0.03, "light jumps at {height}");
            assert!(now.1.distance(last.1) < 0.03, "colour jumps at {height}");
            last = now;
        }
        // Gone at the very moment of the handover.
        let style = AnimeTerrainStyle {
            sun: Vec2::new(0.0, MOONRISE),
            ..default()
        };
        assert_eq!(style.direct_light(), 0.0);
    }

    #[test]
    fn a_storm_brings_gusts() {
        assert_eq!(AnimeTerrainStyle::default().gustiness(), 0.0);
        let storm = AnimeTerrainStyle {
            storm: 1.0,
            ..default()
        };
        assert!(storm.gustiness() > 0.5);
        let gusts = AnimeTerrainStyle {
            gusts: 3.0,
            ..default()
        };
        assert_eq!(gusts.gustiness(), 1.0);
    }

    #[test]
    fn the_rain_covers_the_sky() {
        assert_eq!(AnimeTerrainStyle::default().overcast(), 0.0);
        let rain = AnimeTerrainStyle {
            rain: 1.0,
            ..default()
        };
        assert!(rain.overcast() > 0.8);
        let snow = AnimeTerrainStyle {
            snow_cover: 1.0,
            ..default()
        };
        // Snow lying on the ground leaves the sky clear.
        assert_eq!(snow.overcast(), 0.0);
    }

    #[test]
    fn no_warmth_is_a_white_sun() {
        let style = AnimeTerrainStyle {
            sun: Vec2::new(0.0, 5.0),
            warmth: 0.0,
            ..default()
        };
        assert_eq!(style.sun_color().to_linear(), LinearRgba::WHITE);
    }
}
