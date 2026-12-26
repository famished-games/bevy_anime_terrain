//! Sends the painted part of a map to the GPU, rather than the whole texture.

use std::mem;

use bevy::{
    asset::AssetId,
    math::URect,
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
        },
        renderer::RenderQueue,
        texture::GpuImage,
    },
};

pub(crate) struct MapUpdate {
    pub image: AssetId<Image>,
    pub rect: URect,
    /// Texels of `rect` only.
    pub pixels: Vec<u8>,
    /// Frames spent waiting for the texture, which may not exist yet, or any more.
    pub age: u32,
}

#[derive(Resource, Default)]
pub(crate) struct MapUpdates(pub Vec<MapUpdate>);

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<MapUpdates>();
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .init_resource::<MapUpdates>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, write.in_set(RenderSystems::PrepareResources));
    }
}

fn extract(mut main_world: ResMut<MainWorld>, mut updates: ResMut<MapUpdates>) {
    let fresh = mem::take(&mut main_world.resource_mut::<MapUpdates>().0);
    updates.0.extend(fresh);
}

fn write(
    mut updates: ResMut<MapUpdates>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
) {
    // In order: a later stroke may cover an earlier one.
    updates.0.retain_mut(|update| {
        let Some(image) = images.get(update.image) else {
            update.age += 1;
            return update.age < 120;
        };
        let size = update.rect.size();
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &image.texture,
                mip_level: 0,
                origin: Origin3d {
                    x: update.rect.min.x,
                    y: update.rect.min.y,
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            &update.pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(update.pixels.len() as u32 / size.y.max(1)),
                rows_per_image: None,
            },
            Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
        );
        false
    });
}
