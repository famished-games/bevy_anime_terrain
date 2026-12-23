//! The broad shape of the ground: which way the whole of it faces, for some metres around.
//! The stones painted on a cliff follow it, or each bump of the cliff would cut them.

use std::f32::consts::TAU;

use bevy::{math::URect, prelude::*};

use crate::{TerrainData, site::in_parallel};

/// Distance between two texels, in metres, unless there would be more than `MOST` in a row.
const TEXEL: f32 = 2.0;
const MOST: u32 = 512;
/// How far around each of them it looks, in metres.
const REACH: f32 = 9.0;

/// Size of the texture, in texels.
pub(crate) fn size(data: &TerrainData) -> UVec2 {
    let size = (data.size() / TEXEL).ceil().as_uvec2();
    size.clamp(UVec2::ONE, UVec2::splat(MOST))
}

fn reach(texel: Vec2) -> f32 {
    REACH.max(texel.max_element() * 1.5)
}

/// The texels which some vertices of the ground change (`max` excluded, as theirs).
pub(crate) fn around(data: &TerrainData, vertices: URect) -> URect {
    let size = size(data);
    let texel = data.size() / size.as_vec2();
    let at = |vertex| (data.vertex_position(vertex) + data.size() * 0.5) / texel;
    let margin = reach(texel) / texel + 1.0;
    URect {
        min: (at(vertices.min) - margin).max(Vec2::ZERO).as_uvec2(),
        max: (at(vertices.max) + margin).ceil().as_uvec2().min(size),
    }
}

/// The RGBA8 texels of `rect`: X and Z of the normal of the whole, then how steep the
/// steepest of it is, see [`rise`].
pub(crate) fn bake(data: &TerrainData, rect: URect) -> Vec<u8> {
    let texel = data.size() / size(data).as_vec2();
    let row = rect.width() as usize * 4;
    let mut texels = vec![0; row * rect.height() as usize];
    let paint = |(y, texels): (u32, &mut [u8])| {
        for (x, to) in (rect.min.x..).zip(texels.as_chunks_mut::<4>().0) {
            let p = (UVec2::new(x, y).as_vec2() + 0.5) * texel - data.size() * 0.5;
            let normal = (-slope(data, p, reach(texel))).extend(1.0).normalize();
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            *to = [
                byte(normal.x * 0.5 + 0.5),
                byte(normal.y * 0.5 + 0.5),
                byte(rise(steepest(data, p, texel)) * 0.5),
                255,
            ];
        }
    };
    let rows = (rect.min.y..).zip(texels.chunks_mut(row.max(1)));
    // A stroke of the brush of an editor is not worth starting threads.
    if rect.width() * rect.height() < 4096 {
        rows.for_each(paint);
    } else {
        in_parallel(rows, paint);
    }
    texels
}

/// How much higher the ground gets, per metre along X and Z, over a disc: the mean of its
/// slope is what its border says of it.
fn slope(data: &TerrainData, p: Vec2, reach: f32) -> Vec2 {
    const RINGS: [f32; 3] = [1.0, 0.7, 0.4];
    const WAYS: u32 = 12;
    let mut sum = Vec2::ZERO;
    for ring in RINGS {
        for i in 0..WAYS {
            let way = Vec2::from_angle((i as f32 + ring * 3.0) * TAU / WAYS as f32);
            sum += way * data.bed_at(p + way * reach * ring) / ring;
        }
    }
    sum * 2.0 / (reach * (RINGS.len() as u32 * WAYS) as f32)
}

/// The slope around a point, where it is the steepest: that of a wall, up to its foot.
fn steepest(data: &TerrainData, p: Vec2, half: Vec2) -> f32 {
    let cells = data.cells.as_vec2();
    let at = |p: Vec2| (p / data.size() + 0.5) * cells;
    let low = at(p - half).max(Vec2::ZERO).as_uvec2().min(data.cells - 1);
    let high = at(p + half).ceil().as_uvec2().clamp(low + 1, data.cells);
    let cell = data.size() / cells;
    let (mut sum, mut count) = (0.0, 0.0);
    for z in low.y..high.y {
        for x in low.x..high.x {
            let height = data.vertex_height(x, z);
            let next = Vec2::new(data.vertex_height(x + 1, z), data.vertex_height(x, z + 1));
            // Steep slopes count for much more, without a single one deciding for all.
            sum += ((next - height) / cell).length_squared().powi(2);
            count += 1.0;
        }
    }
    f32::powf(sum / count, 0.25)
}

/// From which side a slope is painted: 0 from the front for a wall, 1 from halfway up, 2 from
/// above for flat ground. Same as `rise_of` in ground.wesl.
fn rise(slope: f32) -> f32 {
    ((1.15 - slope.atan()) / 0.48).clamp(0.0, 2.0)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_4;

    use super::*;

    /// A wall 6 m high across the middle, facing +Z, which swells and hollows as it goes.
    fn wall() -> TerrainData {
        let mut data = crate::data::tests::flat(UVec2::splat(80));
        for z in 0..=80 {
            for x in 0..=80 {
                let edge = 40.0 + (x as f32 * 0.9).sin() * 2.0;
                let height = 6.0 * (edge + 1.0 - z as f32).clamp(0.0, 1.0);
                let index = data.heights.index(x, z);
                data.heights.values[index] = height;
            }
        }
        data
    }

    fn everything(data: &TerrainData) -> URect {
        URect {
            min: UVec2::ZERO,
            max: size(data),
        }
    }

    #[test]
    fn flat_ground_faces_the_sky() {
        let data = crate::data::tests::flat(UVec2::splat(40));
        let texels = bake(&data, everything(&data));
        assert_eq!(texels.len(), 20 * 20 * 4);
        assert!(texels.chunks(4).all(|t| t == [128, 128, 255, 255]));
    }

    #[test]
    fn a_wall_faces_one_way_whatever_its_bumps() {
        let data = wall();
        // Its own normals go from side to side.
        let turn = |n: Vec2| n.x.atan2(n.y).abs();
        let bumps = (20..60).map(|x| turn(data.vertex_normal(x, 40).xz()));
        assert!(bumps.fold(0.0, f32::max) > FRAC_PI_4);
        let texels = bake(&data, everything(&data));
        for x in 10..30 {
            let at = (20 * 40 + x) * 4;
            let [a, b, rise, _] = texels[at..at + 4] else {
                panic!("no texel")
            };
            let facing = Vec2::new(a as f32, b as f32) - 127.5;
            assert!(turn(facing) < FRAC_PI_4 * 0.5, "texel {x}: {facing}");
            assert!(rise < 64, "texel {x} is not a wall: {rise}");
        }
    }

    #[test]
    fn a_part_is_that_of_the_whole() {
        let mut data = wall();
        let mut texels = bake(&data, everything(&data));
        let changed = URect::new(30, 35, 41, 46);
        for z in changed.min.y..changed.max.y {
            for x in changed.min.x..changed.max.x {
                let index = data.heights.index(x, z);
                data.heights.values[index] += 3.0;
            }
        }
        let part = around(&data, changed);
        assert!(part.width() < 40);
        let width = part.width() as usize * 4;
        for (y, row) in (part.min.y..).zip(bake(&data, part).chunks(width)) {
            let start = (y * size(&data).x + part.min.x) as usize * 4;
            texels[start..start + width].copy_from_slice(row);
        }
        assert!(texels == bake(&data, everything(&data)));
    }
}
