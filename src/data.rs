//! CPU side of a built terrain: queries for gameplay, and painting.

use std::sync::Arc;

use bevy::{math::URect, prelude::*};

use crate::{edits::Surface, noise::fbm, roads::RoadMap, site::relief};

/// Values of a rectangle of a larger grid.
#[derive(Clone, Debug, Default)]
pub(crate) struct Grid<T> {
    /// `max` excluded.
    pub rect: URect,
    pub values: Vec<T>,
}

impl<T: Copy> Grid<T> {
    #[cfg(test)]
    pub(crate) fn full(size: UVec2, value: T) -> Self {
        let values = vec![value; (size.x * size.y) as usize];
        Self {
            rect: URect {
                min: UVec2::ZERO,
                max: size,
            },
            values,
        }
    }

    pub(crate) fn index(&self, x: u32, y: u32) -> usize {
        let at = UVec2::new(x, y) - self.rect.min;
        at.y as usize * self.rect.width() as usize + at.x as usize
    }

    pub(crate) fn get(&self, x: u32, y: u32) -> T {
        self.values[self.index(x, y)]
    }

    /// Copies a part of the same grid.
    pub(crate) fn paste(&mut self, part: &Self) {
        let width = part.rect.width() as usize;
        if width == 0 {
            return;
        }
        for (y, row) in (part.rect.min.y..).zip(part.values.chunks(width)) {
            let start = self.index(part.rect.min.x, y);
            self.values[start..start + width].copy_from_slice(row);
        }
    }
}

/// Depth of the water, in metres, at which the maps saturate. Same value in ground.wesl.
const DEEPEST: f32 = 12.0;

/// Added to an [`AnimeTerrain`](crate::AnimeTerrain) entity once it is built.
///
/// Positions are local to the terrain, whose centre is the origin.
#[derive(Component, Clone, Debug)]
#[require(crate::SnowTracks)]
pub struct TerrainData {
    pub(crate) size: Vec2,
    /// Cells of the height grid, which has one more vertex on each axis.
    pub(crate) cells: UVec2,
    /// Height of the solid ground, even under water.
    pub(crate) heights: Grid<f32>,
    /// Size of the mask, and of the map baked from it, in texels.
    pub(crate) resolution: UVec2,
    /// Grass, from 0 to 255.
    pub(crate) mask: Grid<u8>,
    /// Rock, snow and sand, from 0 to 255.
    pub(crate) surfaces: Grid<[u8; 3]>,
    pub(crate) seed: u32,
    pub(crate) relief_size: f32,
    pub(crate) relief_height: f32,
    pub(crate) color_patch_size: f32,
    pub(crate) bare_relief: f32,
    pub(crate) water_level: Option<f32>,
    /// The water goes on beyond the terrain, with waves.
    pub(crate) sea: bool,
    /// Colour of the ground beyond `far_distance`, in place of dense flowers.
    pub(crate) far_tint: Vec4,
    pub(crate) far_distance: f32,
    pub(crate) roads: Option<Arc<RoadMap>>,
    /// Texels covered by a road.
    pub(crate) paved: Grid<bool>,
    /// Texels whose baked map is out of date (`max` excluded).
    pub(crate) dirty: Option<URect>,
}

impl TerrainData {
    pub fn size(&self) -> Vec2 {
        self.size
    }

    pub fn contains(&self, p: Vec2) -> bool {
        p.abs().cmple(self.size * 0.5).all()
    }

    pub(crate) fn vertex_height(&self, x: u32, z: u32) -> f32 {
        self.heights.get(x, z)
    }

    pub(crate) fn vertex_position(&self, vertex: UVec2) -> Vec2 {
        (vertex.as_vec2() / self.cells.as_vec2() - 0.5) * self.size
    }

    pub(crate) fn vertex_normal(&self, x: u32, z: u32) -> Vec3 {
        let (x0, x1) = (x.saturating_sub(1), (x + 1).min(self.cells.x));
        let (z0, z1) = (z.saturating_sub(1), (z + 1).min(self.cells.y));
        let cell = self.size / self.cells.as_vec2();
        let dx = self.vertex_height(x1, z) - self.vertex_height(x0, z);
        let dz = self.vertex_height(x, z1) - self.vertex_height(x, z0);
        let run = UVec2::new(x1 - x0, z1 - z0).as_vec2() * cell;
        Vec3::new(-dx / run.x, 1.0, -dz / run.y).normalize()
    }

    /// Lowest and highest ground in a rectangle of cells.
    pub(crate) fn height_range(&self, cells: URect) -> Vec2 {
        let max = cells.max.min(self.cells);
        let mut range = Vec2::new(f32::INFINITY, f32::NEG_INFINITY);
        for z in cells.min.y..=max.y {
            let row = self.heights.index(cells.min.x, z)..=self.heights.index(max.x, z);
            for h in &self.heights.values[row] {
                range = Vec2::new(range.x.min(*h), range.y.max(*h));
            }
        }
        range
    }

    /// Height of the ground, or of the water or road above it. Outside the terrain, the nearest edge is used.
    pub fn height_at(&self, p: Vec2) -> f32 {
        if let Some((height, _)) = self.road_at(p) {
            return height;
        }
        let bed = self.bed_at(p);
        self.water_level.map_or(bed, |level| bed.max(level))
    }

    pub(crate) fn bed_at(&self, p: Vec2) -> f32 {
        let cells = self.cells.as_vec2();
        let g = ((p / self.size + 0.5) * cells).clamp(Vec2::ZERO, cells);
        let c = g.as_uvec2().min(self.cells - 1);
        let f = g - c.as_vec2();
        let near = self
            .vertex_height(c.x, c.y)
            .lerp(self.vertex_height(c.x + 1, c.y), f.x);
        let far = self
            .vertex_height(c.x, c.y + 1)
            .lerp(self.vertex_height(c.x + 1, c.y + 1), f.x);
        near.lerp(far, f.y)
    }

    /// Height and normal of the road.
    fn road_at(&self, p: Vec2) -> Option<(f32, Vec3)> {
        self.roads.as_ref().filter(|_| self.contains(p))?.surface(p)
    }

    /// On a road, its sidewalk or its shoulder.
    pub fn is_road(&self, p: Vec2) -> bool {
        self.road_at(p).is_some()
    }

    pub fn is_water(&self, p: Vec2) -> bool {
        self.water_level
            .is_some_and(|level| self.bed_at(p) <= level)
            && !self.is_road(p)
    }

    /// Normal of the ground, without the painted relief used for shading.
    pub fn normal_at(&self, p: Vec2) -> Vec3 {
        if let Some((_, normal)) = self.road_at(p) {
            normal
        } else if self.is_water(p) {
            Vec3::Y
        } else {
            self.bed_normal_at(p)
        }
    }

    pub(crate) fn bed_normal_at(&self, p: Vec2) -> Vec3 {
        let e = self.size / self.cells.as_vec2();
        let dx = self.bed_at(p + Vec2::X * e.x) - self.bed_at(p - Vec2::X * e.x);
        let dz = self.bed_at(p + Vec2::Y * e.y) - self.bed_at(p - Vec2::Y * e.y);
        Vec3::new(-dx / (2.0 * e.x), 1.0, -dz / (2.0 * e.y)).normalize()
    }

    fn texel_at(&self, p: Vec2) -> UVec2 {
        let resolution = self.resolution.as_vec2();
        ((p / self.size + 0.5) * resolution)
            .clamp(Vec2::ZERO, resolution - 1.0)
            .as_uvec2()
    }

    /// Amount of grass: 0 on bare ground, 1 in full grass.
    pub fn grass_at(&self, p: Vec2) -> f32 {
        let t = self.texel_at(p);
        self.mask.get(t.x, t.y) as f32 / 255.0
    }

    /// How much of the ground is a snowfield, from 0 to 1. The snow of
    /// [`AnimeTerrainStyle::snow_cover`](crate::AnimeTerrainStyle::snow_cover) is not
    /// counted: it lies on everything.
    pub fn snow_at(&self, p: Vec2) -> f32 {
        let t = self.texel_at(p);
        let [_, snow, _] = self.surfaces.get(t.x, t.y);
        f32::from(snow) / 255.0
    }

    /// What the ground is mostly made of, for footsteps or tyres. See also
    /// [`Self::is_road`] and [`Self::is_water`].
    pub fn surface_at(&self, p: Vec2) -> Surface {
        let t = self.texel_at(p);
        let [rock, snow, sand] = self.surfaces.get(t.x, t.y);
        let covers = [
            (rock, Surface::Rock),
            (snow, Surface::Snow),
            (sand, Surface::Sand),
        ];
        match covers.into_iter().max_by_key(|(amount, _)| *amount) {
            Some((128.., surface)) => surface,
            _ if self.mask.get(t.x, t.y) >= 115 => Surface::Grass,
            _ => Surface::Dirt,
        }
    }

    /// Copies a part of the same terrain, built apart.
    pub(crate) fn paste(&mut self, part: &Self) {
        self.heights.paste(&part.heights);
        self.mask.paste(&part.mask);
        self.surfaces.paste(&part.surfaces);
        self.paved.paste(&part.paved);
    }

    /// Paints with a soft round brush: a positive `amount` grows grass, a negative
    /// one digs a path. Roads stay as they are. The change is visible on the next frame.
    ///
    /// Meant for the game: it is lost where the terrain is built again. What belongs to
    /// the terrain goes in [`AnimeTerrain::paint`](crate::AnimeTerrain).
    pub fn paint(&mut self, center: Vec2, radius: f32, amount: f32) {
        let to_texel = self.resolution.as_vec2() / self.size;
        let low = (center - radius + self.size * 0.5) * to_texel;
        let high = (center + radius + self.size * 0.5) * to_texel;
        let limit = self.resolution.as_vec2();
        if radius <= 0.0 || high.cmple(Vec2::ZERO).any() || low.cmpge(limit).any() {
            return;
        }
        let min = low.max(Vec2::ZERO).as_uvec2();
        let max = high.ceil().min(limit).as_uvec2();
        for y in min.y..max.y {
            for x in min.x..max.x {
                let p = (Vec2::new(x as f32, y as f32) + 0.5) / to_texel - self.size * 0.5;
                let falloff = 1.0 - smoothstep(0.4, 1.0, p.distance(center) / radius);
                if self.paved.get(x, y) {
                    continue;
                }
                let index = self.mask.index(x, y);
                let value = &mut self.mask.values[index];
                // Rounded away from zero, so that the lightest touch still paints.
                let change = amount * falloff * 255.0;
                let change = if change > 0.0 {
                    change.ceil()
                } else {
                    change.floor()
                };
                *value = (*value as f32 + change).clamp(0.0, 255.0) as u8;
            }
        }
        // The baked normals read their neighbours, hence the one-texel margin.
        let rect = URect {
            min: min.saturating_sub(UVec2::ONE),
            max: (max + 1).min(self.resolution),
        };
        self.dirty = Some(self.dirty.map_or(rect, |dirty| dirty.union(rect)));
    }

    /// Changes the amount of grass, from 0 to 1, of every texel within `radius` of a point:
    /// `change` is given where the texel is and its amount, and returns the new one. Roads
    /// stay as they are. As [`Self::paint`], it is meant for the game, and visible on the
    /// next frame.
    ///
    /// The grass is drawn between the texels, [`Self::texel_size`] apart: to be rid of it up
    /// to an edge, clear a little beyond.
    pub fn edit_grass(
        &mut self,
        center: Vec2,
        radius: f32,
        mut change: impl FnMut(Vec2, f32) -> f32,
    ) {
        let to_texel = self.resolution.as_vec2() / self.size;
        let limit = self.resolution.as_vec2();
        let low = (center - radius + self.size * 0.5) * to_texel;
        let high = (center + radius + self.size * 0.5) * to_texel;
        if radius <= 0.0 || high.cmple(Vec2::ZERO).any() || low.cmpge(limit).any() {
            return;
        }
        let min = low.max(Vec2::ZERO).as_uvec2();
        let max = high.ceil().min(limit).as_uvec2();
        for y in min.y..max.y {
            for x in min.x..max.x {
                let p = (Vec2::new(x as f32, y as f32) + 0.5) / to_texel - self.size * 0.5;
                if self.paved.get(x, y) || p.distance(center) > radius {
                    continue;
                }
                let index = self.mask.index(x, y);
                let value = &mut self.mask.values[index];
                *value = (change(p, *value as f32 / 255.0).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        // The baked normals read their neighbours, hence the one-texel margin.
        let rect = URect {
            min: min.saturating_sub(UVec2::ONE),
            max: (max + 1).min(self.resolution),
        };
        self.dirty = Some(self.dirty.map_or(rect, |dirty| dirty.union(rect)));
    }

    /// Distance between two texels of the grass, in metres.
    pub fn texel_size(&self) -> f32 {
        (self.size / self.resolution.as_vec2()).max_element()
    }

    /// First point where a local-space ray meets the ground.
    pub fn raycast(&self, ray: Ray3d, max_distance: f32) -> Option<Vec3> {
        let cell = self.size / self.cells.as_vec2();
        let step = cell.min_element() * 0.5;
        let above = |t: f32| {
            let p = ray.get_point(t);
            p.y - self.height_at(p.xz())
        };
        let (mut previous, mut t) = (0.0, 0.0);
        if above(0.0) < 0.0 {
            return None;
        }
        while t < max_distance {
            t += step;
            if above(t) >= 0.0 {
                previous = t;
                continue;
            }
            let (mut low, mut high) = (previous, t);
            for _ in 0..12 {
                let middle = (low + high) * 0.5;
                if above(middle) >= 0.0 {
                    low = middle
                } else {
                    high = middle
                }
            }
            let hit = ray.get_point(high);
            if self.contains(hit.xz()) {
                return Some(hit);
            }
            previous = t;
        }
        None
    }

    /// The RGBA8 texels of `rect` read by the shaders: grass mask, colour variation,
    /// and the X and Z of the shading normal. That normal is the one of a lumpier
    /// ground than the real one: the "transfer normals from a displaced mesh" step.
    ///
    /// Then those of the second map: rock, snow, sand, depth of the water.
    pub(crate) fn bake(&self, rect: URect) -> (Vec<u8>, Vec<u8>) {
        let texel = self.size / self.resolution.as_vec2();
        let center = |x: u32, y: u32| (UVec2::new(x, y).as_vec2() + 0.5) * texel - self.size * 0.5;
        let grass = |x: u32, y: u32| self.mask.get(x, y);

        // The relief and the variation of colour, with the neighbours of the rectangle. By
        // blocks, which stay in the same cells of the noise.
        const BLOCK: usize = 32;
        let min = rect.min.saturating_sub(UVec2::ONE);
        let max = (rect.max + 1).min(self.resolution);
        let width = max.x - min.x;
        let mut noises = vec![(0.0, 0.0); (width * (max.y - min.y)) as usize];
        for left in (min.x..max.x).step_by(BLOCK) {
            for (y, row) in (min.y..).zip(noises.chunks_mut(width as usize)) {
                let row = row[(left - min.x) as usize..].iter_mut().take(BLOCK);
                for (x, (lump, shade)) in (left..).zip(row) {
                    let p = center(x, y);
                    let presence = self.bare_relief.lerp(1.0, grass(x, y) as f32 / 255.0);
                    if presence * self.relief_height != 0.0 {
                        let relief = relief(p / self.relief_size, self.seed);
                        *lump = relief * self.relief_height * presence;
                    }
                    *shade = fbm(p / self.color_patch_size, 2, self.seed ^ 0xC010);
                }
            }
        }
        let noises = |x: u32, y: u32| noises[((y - min.y) * width + x - min.x) as usize];
        let lump = |x: u32, y: u32| noises(x, y).0;

        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let mut pixels = Vec::with_capacity((rect.width() * rect.height() * 4) as usize);
        let mut surfaces = Vec::with_capacity(pixels.capacity());
        for y in rect.min.y..rect.max.y {
            for x in rect.min.x..rect.max.x {
                let (x0, x1) = (x.saturating_sub(1), (x + 1).min(self.resolution.x - 1));
                let (y0, y1) = (y.saturating_sub(1), (y + 1).min(self.resolution.y - 1));
                let slope = Vec2::new(
                    (lump(x1, y) - lump(x0, y)) / ((x1 - x0) as f32 * texel.x),
                    (lump(x, y1) - lump(x, y0)) / ((y1 - y0) as f32 * texel.y),
                );
                let p = center(x, y);
                let ground = self.bed_normal_at(p);
                let normal = Vec3::new(
                    ground.x / ground.y - slope.x,
                    1.0,
                    ground.z / ground.y - slope.y,
                )
                .normalize();
                // 0 is for roads only, where even what grows anywhere does not.
                let paved = self.paved.get(x, y);
                pixels.extend([
                    if paved { 0 } else { grass(x, y).max(4) },
                    byte(smoothstep(-0.28, 0.28, noises(x, y).1)),
                    byte(normal.x * 0.5 + 0.5),
                    byte(normal.z * 0.5 + 0.5),
                ]);
                let [rock, snow, sand] = self.surfaces.get(x, y);
                // More precise where it is shallow.
                let depth = self.water_level.map_or(0.0, |level| level - self.bed_at(p));
                surfaces.extend([rock, snow, sand, byte((depth.max(0.0) / DEEPEST).sqrt())]);
            }
        }
        (pixels, surfaces)
    }
}

pub(crate) fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// One metre per cell, at height 0.
    pub(crate) fn flat(cells: UVec2) -> TerrainData {
        TerrainData {
            size: cells.as_vec2(),
            cells,
            heights: Grid::full(cells + 1, 0.0),
            resolution: UVec2::splat(32),
            mask: Grid::full(UVec2::splat(32), 255),
            surfaces: Grid::full(UVec2::splat(32), [0; 3]),
            seed: 1,
            relief_size: 3.0,
            relief_height: 1.0,
            color_patch_size: 5.0,
            bare_relief: 0.0,
            water_level: None,
            sea: false,
            far_tint: Vec4::ZERO,
            far_distance: 1.0,
            roads: None,
            paved: Grid::full(UVec2::splat(32), false),
            dirty: None,
        }
    }

    /// 8 x 8 m, one cell per metre, sloping up along +X.
    fn slope() -> TerrainData {
        let mut data = flat(UVec2::splat(8));
        data.heights.values = (0..81).map(|i| (i % 9) as f32 * 0.5).collect();
        data
    }

    #[test]
    fn height_is_interpolated_and_clamped() {
        let t = slope();
        assert!((t.height_at(Vec2::ZERO) - 2.0).abs() < 1e-5);
        assert!((t.height_at(Vec2::new(0.5, 3.3)) - 2.25).abs() < 1e-5);
        assert!((t.height_at(Vec2::new(99.0, 0.0)) - 4.0).abs() < 1e-5);
        assert!(t.normal_at(Vec2::ZERO).x < -0.4);
    }

    #[test]
    fn water_covers_the_low_ground() {
        let t = TerrainData {
            water_level: Some(1.0),
            ..slope()
        };
        let (wet, dry) = (Vec2::new(-3.0, 0.0), Vec2::new(1.0, 0.0));
        assert!(t.is_water(wet) && !t.is_water(dry));
        assert_eq!(t.height_at(wet), 1.0);
        assert!((t.height_at(dry) - 2.5).abs() < 1e-5);
        assert_eq!(t.normal_at(Vec2::new(-3.0, 0.0)), Vec3::Y);
    }

    #[test]
    fn raycast_hits_the_ground() {
        let t = slope();
        let down = Ray3d::new(Vec3::new(1.0, 10.0, 1.0), Dir3::NEG_Y);
        let hit = t.raycast(down, 50.0).unwrap();
        assert!((hit.y - 2.5).abs() < 1e-2, "{hit}");
        let outside = Ray3d::new(Vec3::new(20.0, 10.0, 0.0), Dir3::NEG_Y);
        assert!(t.raycast(outside, 50.0).is_none());
    }

    #[test]
    fn edited_grass_comes_back_as_it_was() {
        let mut t = slope();
        t.paint(Vec2::ONE, 1.0, -0.4);
        let before = t.mask.values.clone();
        let mut kept = vec![];
        t.edit_grass(Vec2::ZERO, 1.5, |p, amount| {
            kept.push((p, amount));
            0.0
        });
        assert_eq!(t.grass_at(Vec2::ZERO), 0.0);
        assert_eq!(t.grass_at(Vec2::new(2.0, 0.0)), 1.0);
        t.edit_grass(Vec2::ZERO, 1.5, |p, _| {
            kept.iter().find(|(q, _)| *q == p).unwrap().1
        });
        assert_eq!(t.mask.values, before);
    }

    #[test]
    fn paint_is_local_and_survives_the_borders() {
        let mut t = slope();
        t.paint(Vec2::ZERO, 1.0, -1.0);
        assert_eq!(t.grass_at(Vec2::ZERO), 0.0);
        assert_eq!(t.grass_at(Vec2::new(2.0, 0.0)), 1.0);
        let dirty = t.dirty.unwrap();
        assert!(dirty.min.cmpge(UVec2::splat(10)).all() && dirty.max.cmple(UVec2::splat(22)).all());

        t.dirty = None;
        t.paint(Vec2::splat(50.0), 1.0, -1.0);
        assert!(t.dirty.is_none());
        t.paint(Vec2::splat(4.0), 2.0, -1.0);
        // Baking a part gives the same texels as baking everything.
        let rect = t.dirty.unwrap();
        let (part, whole) = (t.bake(rect).0, t.bake(URect::new(0, 0, 32, 32)).0);
        let width = rect.width() as usize * 4;
        for (row, y) in part.chunks(width).zip(rect.min.y as usize..) {
            let start = y * 32 * 4 + rect.min.x as usize * 4;
            assert_eq!(row, &whole[start..start + width]);
        }
    }
}
