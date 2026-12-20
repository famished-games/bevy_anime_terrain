//! The light of an [`AnimeTerrainStyle`]: a sun whose colour follows its height, and what
//! it does in the eye, halos and rays.

use bevy::{
    core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin},
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    prelude::*,
    render::{RenderApp, extract_component::ExtractComponent, render_resource::ShaderType},
    shader::ShaderRef,
};

use crate::{AnimeTerrainStyle, TerrainView};

const RAYS_SHADER: &str = "embedded://bevy_anime_terrain/shaders/rays.wesl";

/// On the `DirectionalLight` of the scene: the style of the terrain then places it and
/// colours it. See [`AnimeTerrainStyle::sun`].
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct StyledSun;

/// On the camera: halos around what is bright, and rays of the sun between what hides it.
/// See [`AnimeTerrainStyle::glow`] and [`AnimeTerrainStyle::rays`].
#[derive(Component, ExtractComponent, ShaderType, Clone, Copy, Debug, Default)]
#[extract_app(RenderApp)]
#[require(Bloom)]
pub struct StyledView {
    /// On the screen, then how strong the rays are, and the width of the screen for its
    /// height.
    sun: Vec4,
    tint: Vec4,
}

impl FullscreenMaterial for StyledView {
    fn fragment_shader() -> ShaderRef {
        RAYS_SHADER.into()
    }
}

impl AnimeTerrainStyle {
    /// How the sun is turned, for a `DirectionalLight`.
    pub fn sun_rotation(&self) -> Quat {
        let [around, height] = self.sun.to_array().map(f32::to_radians);
        Quat::from_euler(EulerRot::YXZ, around, -height, 0.0)
    }

    /// 0 for a high sun, 1 when it is about to set.
    pub(crate) fn lowness(&self) -> f32 {
        let t = ((42.0 - self.sun.y) / 34.0).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t) * self.warmth.clamp(0.0, 1.0)
    }

    /// White at noon, golden then orange in the evening.
    pub fn sun_color(&self) -> Color {
        let noon = Vec3::ONE.lerp(Vec3::new(1.0, 0.96, 0.86), self.warmth.clamp(0.0, 1.0));
        let low = self.lowness();
        let golden = noon.lerp(Vec3::new(1.0, 0.80, 0.50), (low * 1.6).min(1.0));
        let color = golden.lerp(Vec3::new(1.0, 0.62, 0.36), (low * 2.0 - 1.0).max(0.0));
        Color::linear_rgb(color.x, color.y, color.z)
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

fn light_views(
    styles: Query<&AnimeTerrainStyle>,
    suns: Query<(&GlobalTransform, &DirectionalLight)>,
    shown: Res<TerrainView>,
    mut views: Query<(
        &Camera,
        &GlobalTransform,
        &Projection,
        &mut StyledView,
        &mut Bloom,
    )>,
) {
    let Some(style) = styles.iter().next() else {
        return;
    };
    let sun = suns.iter().next();
    for (camera, transform, projection, mut view, mut bloom) in &mut views {
        // The other views are there to be read.
        let painted = f32::from(matches!(
            *shown,
            TerrainView::Normal | TerrainView::Wireframe
        ));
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
            let strength = style.rays.clamp(0.0, 1.0) * painted * there * f32::from(facing > 0.0);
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
    fn no_warmth_is_a_white_sun() {
        let style = AnimeTerrainStyle {
            sun: Vec2::new(0.0, 5.0),
            warmth: 0.0,
            ..default()
        };
        assert_eq!(style.sun_color().to_linear(), LinearRgba::WHITE);
    }
}
