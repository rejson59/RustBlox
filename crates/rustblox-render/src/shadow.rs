//! Shadows: the scene seen from the sun, and a question asked once per pixel.
//!
//! A place without shadows reads as a pile of coloured boxes no matter how good the shading is: a
//! lamp post casts nothing, a roof does not darken the floor under it. This module is the oldest
//! trick for fixing that — render the scene's depth from the sun's point of view into a small
//! grid, then, when drawing a pixel, ask that grid whether the sun actually reaches the point.
//!
//! The map is orthographic, because the sun is far enough away that its rays are parallel, and it
//! stores the highest point along the direction towards the sun (`max`, not `min`): a point is lit
//! when nothing in the map is standing higher along its own sun ray.

use rustblox_core::Vector3;

use crate::scene::Scene;

/// How many texels the map is on each side.
///
/// 384 is a compromise: the map is rebuilt whenever the scene is rendered, but it never depends on
/// the size of the window, so a 1600×900 window and a 320×200 one cost the same to shadow.
pub const MAP_SIZE: usize = 384;

/// How many studs above a surface the sun has to be for the surface to count as lit.
///
/// Without this every surface shadows itself, because the texel it lands in also holds its own
/// height; the bias is what keeps faces from going black with acne.
pub const BIAS: f32 = 0.4;

/// The scene's depth, as the sun sees it.
#[derive(Clone, Debug)]
pub struct ShadowMap {
    size: usize,
    /// The highest point along the direction towards the sun per texel, `-inf` where nothing is.
    heights: Vec<f32>,
    /// The world point that lands in the map's corner, projected onto the map's two axes.
    origin: [f32; 2],
    /// How many studs the map spans, on both axes.
    span: f32,
    /// The direction from the ground towards the sun.
    to_sun: Vector3,
    /// The map's two in-plane axes, in world space.
    right: Vector3,
    up: Vector3,
}

impl ShadowMap {
    /// Builds the map for a scene lit from `light` (the direction the light travels).
    ///
    /// `None` when there is nothing to shadow: no faces, or a light with no direction.
    pub fn build(scene: &Scene, light: Vector3, size: usize) -> Option<ShadowMap> {
        let size = size.max(8);
        let to_sun = -light.unit();
        if !(to_sun.dot(to_sun) > 0.5) {
            return None;
        }
        // Two axes spanning the plane the sun looks at. The helper is picked so the cross product
        // is never near zero.
        let helper = if to_sun.y.abs() > 0.9 {
            Vector3::new(1.0, 0.0, 0.0)
        } else {
            Vector3::new(0.0, 1.0, 0.0)
        };
        let right = helper.cross(to_sun).unit();
        if !(right.dot(right) > 0.5) {
            return None;
        }
        let up = to_sun.cross(right).unit();

        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for face in &scene.faces {
            for vertex in &face.vertices {
                let x = vertex.dot(right);
                let y = vertex.dot(up);
                if !x.is_finite() || !y.is_finite() {
                    continue;
                }
                min[0] = min[0].min(x);
                min[1] = min[1].min(y);
                max[0] = max[0].max(x);
                max[1] = max[1].max(y);
            }
        }
        if !min[0].is_finite() || !min[1].is_finite() {
            return None;
        }
        // One span for both axes keeps the texels square; the margin stops an edge from landing
        // exactly outside the map.
        let span = (max[0] - min[0]).max(max[1] - min[1]).max(1.0) * 1.02;
        let mut map = ShadowMap {
            size,
            heights: vec![f32::NEG_INFINITY; size * size],
            origin: [min[0], min[1]],
            span,
            to_sun,
            right,
            up,
        };
        map.fill(scene);
        Some(map)
    }

    /// Rasterises every face into the map, keeping the height nearest the sun per texel.
    fn fill(&mut self, scene: &Scene) {
        let size = self.size as f32;
        for face in &scene.faces {
            let mut points = [(0.0_f32, 0.0_f32, 0.0_f32); 3];
            let mut valid = true;
            for (index, vertex) in face.vertices.iter().enumerate() {
                let x = (vertex.dot(self.right) - self.origin[0]) / self.span * size;
                let y = (vertex.dot(self.up) - self.origin[1]) / self.span * size;
                let height = vertex.dot(self.to_sun);
                if !x.is_finite() || !y.is_finite() || !height.is_finite() {
                    valid = false;
                    break;
                }
                points[index] = (x, y, height);
            }
            if !valid {
                continue;
            }
            let (x0, y0, h0) = points[0];
            let (x1, y1, h1) = points[1];
            let (x2, y2, h2) = points[2];
            let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
            if !area.is_finite() || area.abs() < 1e-6 {
                continue;
            }
            let min_x = x0.min(x1).min(x2).floor().max(0.0) as usize;
            let max_x = (x0.max(x1).max(x2).ceil().min(size - 1.0)).max(0.0) as usize;
            let min_y = y0.min(y1).min(y2).floor().max(0.0) as usize;
            let max_y = (y0.max(y1).max(y2).ceil().min(size - 1.0)).max(0.0) as usize;
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let w0 = ((x1 - px) * (y2 - py) - (y1 - py) * (x2 - px)) / area;
                    let w1 = ((x2 - px) * (y0 - py) - (y2 - py) * (x0 - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    // A generous inside test: a texel half in a triangle still occludes.
                    if !(w0 >= -0.02 && w1 >= -0.02 && w2 >= -0.02) {
                        continue;
                    }
                    let height = w0 * h0 + w1 * h1 + w2 * h2;
                    let texel = &mut self.heights[y * self.size + x];
                    if height > *texel {
                        *texel = height;
                    }
                }
            }
        }
    }

    /// The highest point along the sun's direction in the texel a world point lands in.
    fn height_at(&self, point: Vector3) -> f32 {
        let x = (point.dot(self.right) - self.origin[0]) / self.span * self.size as f32;
        let y = (point.dot(self.up) - self.origin[1]) / self.span * self.size as f32;
        if !(x >= 0.0 && y >= 0.0) || x >= self.size as f32 || y >= self.size as f32 {
            // Off the map is "nothing is in the way": a place is not shadowed by its own edge.
            return f32::NEG_INFINITY;
        }
        self.heights[y as usize * self.size + x as usize]
    }

    /// How much sun reaches `point`: `1.0` in the open, `0.0` in shadow.
    pub fn light_at(&self, point: Vector3) -> f32 {
        let height = self.height_at(point);
        if height.is_finite() && height > point.dot(self.to_sun) + BIAS {
            0.0
        } else {
            1.0
        }
    }

    /// The map's size, for tests and for anyone wondering what it cost.
    pub fn size(&self) -> usize {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustblox_core::{CFrame, Color3};

    fn floor_with(roof: Option<Vector3>) -> Scene {
        let mut scene = Scene::default();
        // A wide, thin floor at y = 0.
        scene.faces = crate::scene::box_faces(
            CFrame::from_position(Vector3::ZERO),
            Vector3::new(40.0, 1.0, 40.0),
            Color3::grey(1.0),
        );
        if let Some(centre) = roof {
            scene.faces.extend(crate::scene::box_faces(
                CFrame::from_position(centre),
                Vector3::new(10.0, 1.0, 10.0),
                Color3::grey(1.0),
            ));
        }
        scene
    }

    #[test]
    fn the_map_is_the_size_asked_for_and_has_no_holes() {
        let scene = floor_with(None);
        let map = ShadowMap::build(&scene, Vector3::new(0.0, -1.0, 0.0), 64).unwrap();
        assert_eq!(map.size(), 64);
        assert_eq!(map.heights.len(), 64 * 64);
        // The map is a hair wider than the scene so that no edge falls outside it, so a thin
        // border is allowed to be empty; the body of the map has to be filled.
        let covered = map.heights.iter().filter(|height| height.is_finite()).count();
        assert!(covered * 10 > 64 * 64 * 9, "only {} of {} texels were covered", covered, 64 * 64);
    }

    #[test]
    fn a_roof_shadows_the_floor_under_it_and_nothing_else() {
        let light = Vector3::new(0.0, -1.0, 0.0); // straight down, noon
        let open = ShadowMap::build(&floor_with(None), light, 128).unwrap();
        let roofed = ShadowMap::build(&floor_with(Some(Vector3::new(0.0, 8.0, 0.0))), light, 128).unwrap();

        // The middle of the floor, right under the roof.
        let under = Vector3::new(0.0, 0.5, 0.0);
        assert_eq!(open.light_at(under), 1.0, "nothing above the floor means full sun");
        assert_eq!(roofed.light_at(under), 0.0, "the roof has to cast a shadow");

        // Well outside the roof's footprint the sun still gets through.
        let outside = Vector3::new(18.0, 0.5, 18.0);
        assert_eq!(roofed.light_at(outside), 1.0, "a shadow must not cover the whole place");
    }

    #[test]
    fn a_shadow_moves_with_the_sun() {
        // A post standing to the east of a spot on the floor: with the sun low in the east the
        // post's shadow falls west, with the sun in the west it does not.
        let mut scene = Scene::default();
        scene.faces = crate::scene::box_faces(
            CFrame::from_position(Vector3::ZERO),
            Vector3::new(60.0, 1.0, 60.0),
            Color3::grey(1.0),
        );
        scene.faces.extend(crate::scene::box_faces(
            CFrame::from_position(Vector3::new(-12.0, 6.0, 0.0)),
            Vector3::new(2.0, 12.0, 2.0),
            Color3::grey(1.0),
        ));
        let spot = Vector3::new(-18.0, 0.5, 0.0);
        // Light travelling towards -x means the sun stands in the east: the post's shadow falls
        // west, over the spot. Light travelling towards +x is the opposite afternoon.
        let sun_in_the_east = ShadowMap::build(&scene, Vector3::new(-0.7, -0.7, 0.0), 128).unwrap();
        let sun_in_the_west = ShadowMap::build(&scene, Vector3::new(0.7, -0.7, 0.0), 128).unwrap();
        assert_eq!(sun_in_the_east.light_at(spot), 0.0, "the post's shadow falls west in the morning");
        assert_eq!(sun_in_the_west.light_at(spot), 1.0, "in the afternoon that spot is in the open");
    }

    #[test]
    fn a_map_needs_something_to_draw_and_a_direction() {
        let empty = Scene::default();
        assert!(ShadowMap::build(&empty, Vector3::new(0.0, -1.0, 0.0), 32).is_none());
        let scene = floor_with(None);
        assert!(ShadowMap::build(&scene, Vector3::ZERO, 32).is_none());
    }

    #[test]
    fn points_outside_the_map_are_lit_rather_than_black() {
        let scene = floor_with(None);
        let map = ShadowMap::build(&scene, Vector3::new(0.0, -1.0, 0.0), 64).unwrap();
        assert_eq!(map.light_at(Vector3::new(10_000.0, 0.0, 10_000.0)), 1.0);
    }
}
