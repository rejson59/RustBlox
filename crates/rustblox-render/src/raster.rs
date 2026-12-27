//! The rasteriser: near-plane clipping, perspective projection, z-buffer, flat shading.
//!
//! This is a textbook software renderer, deliberately: clip each triangle against the near
//! plane in view space, project its corners to pixel coordinates, then fill every pixel whose
//! barycentric coordinates are all inside the triangle and whose interpolated depth is nearer
//! than what was drawn there before. No back-face culling, so a mis-wound triangle cannot
//! punch a hole in a part. Lighting is a directional lambert term plus ambient, optionally biased
//! by a sky/ground hemisphere term, and pixels can fade into the sky with distance; both are off at
//! the defaults and turned on by the window. Setting [`RenderOptions::supersample`] above one
//! renders the frame larger and averages it back down, which is the whole anti-aliasing story.
//!
//! Texture coordinates are interpolated the same way as depth and, when a
//! [`Texture`](crate::Texture) is supplied, multiplied into the shaded albedo per pixel.

use crate::scene::Scene;
use crate::shadow::ShadowMap;
use crate::texture::Texture;
use rustblox_core::{Camera, Color3, Vector3};

/// Everything the renderer needs besides the scene itself.
#[derive(Clone, Debug)]
pub struct RenderOptions {
    /// The camera to render from.
    pub camera: Camera,
    /// Output width in pixels.
    pub width: u32,
    /// Output height in pixels.
    pub height: u32,
    /// Whether to apply directional shading (off = flat albedo, handy for debugging).
    pub shading: bool,
    /// Sky colour at the top of the image.
    pub sky_top: Color3,
    /// Sky colour at the bottom of the image.
    pub sky_bottom: Color3,
    /// How much light reaches surfaces facing away from the light, in `0.0..=1.0`.
    pub ambient: f32,
    /// The direction the light travels, pointing from the sun towards the ground.
    ///
    /// The default is the fixed direction this renderer has always used; a place's `Lighting`
    /// replaces it with wherever its sun actually is.
    pub light_direction: Vector3,
    /// The colour of the sunlight, multiplied into every shaded face.
    pub light_color: Color3,
    /// How strongly the sun shows in the sky, `0.0`..=`1.0`. Zero is a plain gradient.
    pub sun_glow: f32,
    /// How dark the shadows go, `0.0` for none and `1.0` for a third of the light lost.
    ///
    /// Off by default: a shadow map costs a pass over the scene and a lookup per pixel, which the
    /// terminal viewport cannot afford and does not need.
    pub shadows: f32,
    /// How much the sky above and the ground below tint the light, in `0.0..=1.0`.
    ///
    /// Zero is the old flat lambert; the window turns it up so a place reads as a place and not
    /// as a pile of equally lit boxes.
    pub hemisphere: f32,
    /// Distance fog, as a density per stud. Zero disables it; `0.01` starts fading at ~100 studs.
    pub fog: f32,
    /// The colour the fog fades towards, or `None` for the bottom of the sky.
    pub fog_color: Option<Color3>,
    /// How many samples per axis the frame is rendered at before being averaged down.
    ///
    /// One draws every pixel once; two renders at twice the resolution and averages 2x2 blocks,
    /// which is the cheapest way to remove the staircase along every edge.
    pub supersample: u32,
    /// An optional texture, multiplied into every part's colour.
    ///
    /// A place's own `Texture`/`Decal` instances name their image by asset id and the bytes
    /// live on Roblox's CDN; supply the image here and the geometry's coordinates will line up
    /// with it.
    pub texture: Option<Texture>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            camera: Camera::default(),
            width: 1280,
            height: 720,
            shading: true,
            sky_top: Color3::from_rgb(32, 52, 78),
            sky_bottom: Color3::from_rgb(176, 200, 214),
            ambient: 0.32,
            light_direction: LIGHT_DIRECTION,
            light_color: Color3::from_rgb(255, 255, 255),
            sun_glow: 0.0,
            shadows: 0.0,
            hemisphere: 0.0,
            fog: 0.0,
            fog_color: None,
            supersample: 1,
            texture: None,
        }
    }
}

/// An RGBA8 image, top row first.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes of RGBA.
    pub pixels: Vec<u8>,
}

impl Image {
    /// A black image of the given size.
    pub fn new(width: u32, height: u32) -> Image {
        Image {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    /// Writes one pixel, clamping `color` into range.
    pub fn set_pixel(&mut self, x: u32, y: u32, color: Color3) {
        if x >= self.width || y >= self.height {
            return;
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        let (r, g, b) = color.clamp().to_rgb_u8();
        self.pixels[index] = r;
        self.pixels[index + 1] = g;
        self.pixels[index + 2] = b;
        self.pixels[index + 3] = 255;
    }

    /// Reads one pixel back as 8-bit channels.
    pub fn pixel(&self, x: u32, y: u32) -> (u8, u8, u8) {
        if x >= self.width || y >= self.height {
            return (0, 0, 0);
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        (self.pixels[index], self.pixels[index + 1], self.pixels[index + 2])
    }
}

/// The direction the light travels in (pointing down and slightly to the side).
const LIGHT_DIRECTION: Vector3 = Vector3 { x: -0.45, y: -1.0, z: -0.35 };

/// Renders a scene into an image, supersampling first when the options ask for it.
pub fn render(scene: &Scene, options: &RenderOptions) -> Image {
    let factor = options.supersample.clamp(1, 4);
    if factor == 1 {
        return render_once(scene, options);
    }
    let mut big = options.clone();
    big.width = options.width.max(1) * factor;
    big.height = options.height.max(1) * factor;
    big.supersample = 1;
    downscale(&render_once(scene, &big), factor)
}

/// Averages every `factor`×`factor` block of `image` into one pixel.
pub fn downscale(image: &Image, factor: u32) -> Image {
    let factor = factor.max(1);
    let width = (image.width / factor).max(1);
    let height = (image.height / factor).max(1);
    let mut out = Image::new(width, height);
    let area = (factor * factor) as f32;
    for y in 0..height {
        for x in 0..width {
            let mut sum = (0.0_f32, 0.0_f32, 0.0_f32);
            for dy in 0..factor {
                for dx in 0..factor {
                    let (r, g, b) = image.pixel(x * factor + dx, y * factor + dy);
                    sum.0 += f32::from(r);
                    sum.1 += f32::from(g);
                    sum.2 += f32::from(b);
                }
            }
            out.set_pixel(
                x,
                y,
                Color3::from_rgb(
                    (sum.0 / area).round().clamp(0.0, 255.0) as u8,
                    (sum.1 / area).round().clamp(0.0, 255.0) as u8,
                    (sum.2 / area).round().clamp(0.0, 255.0) as u8,
                ),
            );
        }
    }
    out
}

/// Renders a scene into an image at exactly the requested size.
fn render_once(scene: &Scene, options: &RenderOptions) -> Image {
    let width = options.width.max(1);
    let height = options.height.max(1);
    let mut image = Image::new(width, height);
    let camera = options.camera;
    let fov_scale = camera.focal_length(height as f32);
    let half_width = width as f32 * 0.5;
    let half_height = height as f32 * 0.5;
    let (right, up, forward) = camera.basis();

    // The sun, before anything else: the sky needs it and so does every face.
    let light = if options.light_direction.dot(options.light_direction) > 0.0 {
        options.light_direction.unit()
    } else {
        LIGHT_DIRECTION.unit()
    };
    let to_sun = -light;
    // How each of the camera's axes points relative to the sun, so a sky pixel can be tested
    // without normalising its ray: most pixels are nowhere near the sun and cost almost nothing.
    let sun_right = right.dot(to_sun);
    let sun_up = up.dot(to_sun);
    let sun_forward = forward.dot(to_sun);

    // Sky gradient, with the sun standing in it where the place put it.
    let glow = options.sun_glow.clamp(0.0, 1.0);
    let halo_colour = options.light_color.lerp(Color3::from_rgb(255, 255, 248), 0.6);
    let last_row = (height - 1).max(1) as f32;
    for y in 0..height {
        let blend = y as f32 / last_row;
        let sky = options.sky_top.lerp(options.sky_bottom, blend);
        for x in 0..width {
            let mut pixel = sky;
            if glow > 0.0 {
                // The ray this pixel looks along, in world space.
                let dx = (x as f32 + 0.5 - half_width) / fov_scale;
                let dy = (half_height - (y as f32 + 0.5)) / fov_scale;
                // The cosine of the angle to the sun, without the square root: `raw` is that
                // cosine times the length of the ray, and the rays are already mostly unit-ish.
                let raw = sun_right * dx + sun_up * dy + sun_forward;
                let length_squared = dx * dx + dy * dy + 1.0;
                // `0.6` squared: only the sky around the sun needs the expensive part, and most of
                // the frame is not it.
                if raw > 0.0 && raw * raw > 0.36 * length_squared {
                    let facing = (raw / length_squared.sqrt()).clamp(-1.0, 1.0);
                    let halo = facing.powf(24.0) * 0.55;
                    let disc = if facing > 0.9993 { 0.95 } else { 0.0 };
                    let amount = (halo.max(disc) * glow).clamp(0.0, 1.0);
                    pixel = pixel.lerp(halo_colour, amount);
                }
            }
            image.set_pixel(x, y, pixel);
        }
    }

    let mut depth_buffer = vec![f32::INFINITY; width as usize * height as usize];
    let light_color = options.light_color.clamp();
    let ambient = options.ambient.clamp(0.0, 1.0);
    let hemisphere = options.hemisphere.clamp(0.0, 1.0);
    let fog = options.fog.max(0.0);
    let haze_color = options.fog_color.unwrap_or(options.sky_bottom);
    let texture = options.texture.as_ref();
    // The lamps in the place: cheap per face, and the only light a night place has.
    let lamps: &[crate::lights::Light] = if options.shading { &scene.lights } else { &[] };
    // One shadow map for the whole frame: the sun does not move between triangles.
    let shadow_strength = options.shadows.clamp(0.0, 1.0);
    let shadows = if shadow_strength > 0.0 {
        ShadowMap::build(scene, light, crate::shadow::MAP_SIZE)
    } else {
        None
    };
    let shadow = shadows.as_ref();

    for face in &scene.faces {
        // `Neon` is emissive: it is as bright at midnight as at noon, which is exactly what makes
        // it read as a light source rather than as a painted box.
        let color = if face.glow {
            face.color.scale(1.15).clamp()
        } else if options.shading {
            // The shape's own normal, not the triangle's: a ball shades as a ball. A malformed face
            // with no normal falls back to the triangle's own plane.
            let normal = if face.normal.dot(face.normal) > 0.5 {
                face.normal.unit()
            } else {
                let edge1 = face.vertices[1] - face.vertices[0];
                let edge2 = face.vertices[2] - face.vertices[0];
                edge1.cross(edge2).unit()
            };
            let lambert = normal.dot(light).abs();
            let mut brightness = ambient + (1.0 - ambient) * lambert;
            // Sky above, ground below: a face looking up keeps its light, one looking down loses
            // up to a third of it, which is what makes a roof different from a floor.
            if hemisphere > 0.0 {
                let upward = (normal.y.clamp(-1.0, 1.0) * 0.5 + 0.5).clamp(0.0, 1.0);
                brightness *= 1.0 - hemisphere * 0.35 * (1.0 - upward);
            }
            let lit = face.color.scale(brightness).multiply(light_color);
            if lamps.is_empty() {
                lit.clamp()
            } else {
                // Lamps add on top of the sun: the part under a street light is brighter than the
                // part across the street, and at midnight it is the only light there is.
                let centre = (face.vertices[0] + face.vertices[1] + face.vertices[2]) * (1.0 / 3.0);
                let mut added = Color3::default();
                for lamp in lamps {
                    let to_lamp = lamp.position - centre;
                    let distance = to_lamp.length();
                    if distance <= 0.0 || distance >= lamp.range {
                        continue;
                    }
                    let amount = lamp.influence(distance, normal.dot(to_lamp.unit()));
                    if amount <= 0.0 {
                        continue;
                    }
                    added = Color3::new(
                        added.r + lamp.color.r * amount,
                        added.g + lamp.color.g * amount,
                        added.b + lamp.color.b * amount,
                    );
                }
                Color3::new(
                    lit.r + face.color.r * added.r,
                    lit.g + face.color.g * added.g,
                    lit.b + face.color.b * added.b,
                )
                .clamp()
            }
        } else {
            face.color
        };

        let view = [
            camera.view_space(face.vertices[0]),
            camera.view_space(face.vertices[1]),
            camera.view_space(face.vertices[2]),
        ];

        for triangle in clip_near(view, camera.z_near) {
            let mut screen = [(0.0_f32, 0.0_f32, 0.0_f32); 3];
            let mut valid = true;
            for index in 0..3 {
                let point = triangle[index];
                if point.z < camera.z_near || !point.z.is_finite() {
                    valid = false;
                    break;
                }
                screen[index] = (
                    point.x * fov_scale / point.z + half_width,
                    half_height - point.y * fov_scale / point.z,
                    point.z,
                );
            }
            if !valid {
                continue;
            }
            rasterize_triangle(
                &mut image,
                &mut depth_buffer,
                screen,
                face.vertices,
                color,
                face.uv,
                texture,
                fog,
                haze_color,
                face.opacity.clamp(0.0, 1.0),
                shadow,
                shadow_strength,
            );
        }
    }

    image
}

/// Clips a view-space triangle against the near plane, returning 0..=2 triangles.
pub fn clip_near(vertices: [Vector3; 3], z_near: f32) -> Vec<[Vector3; 3]> {
    let mut polygon: Vec<Vector3> = Vec::with_capacity(4);
    for index in 0..3 {
        let current = vertices[index];
        let next = vertices[(index + 1) % 3];
        let current_inside = current.z >= z_near;
        let next_inside = next.z >= z_near;
        if current_inside {
            polygon.push(current);
        }
        if current_inside != next_inside {
            let denominator = next.z - current.z;
            if denominator.abs() > f32::EPSILON {
                let t = (z_near - current.z) / denominator;
                polygon.push(current + (next - current) * t.clamp(0.0, 1.0));
            }
        }
    }

    let mut triangles = Vec::new();
    let count = polygon.len();
    if count >= 3 {
        for index in 1..(count - 1) {
            triangles.push([polygon[0], polygon[index], polygon[index + 1]]);
        }
    }
    triangles
}

/// Screen-space vertex: `(x, y, depth)`.
type ScreenPoint = (f32, f32, f32);

fn rasterize_triangle(
    image: &mut Image,
    depth_buffer: &mut [f32],
    points: [ScreenPoint; 3],
    world: [Vector3; 3],
    color: Color3,
    uv: [[f32; 2]; 3],
    texture: Option<&Texture>,
    fog: f32,
    fog_color: Color3,
    opacity: f32,
    shadow: Option<&ShadowMap>,
    shadow_strength: f32,
) {
    let (x0, y0, d0) = points[0];
    let (x1, y1, d1) = points[1];
    let (x2, y2, d2) = points[2];

    let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
    if !area.is_finite() || area.abs() < 1e-6 {
        return;
    }

    let min_x = x0.min(x1).min(x2).floor().max(0.0);
    let max_x = x0.max(x1).max(x2).ceil().min(image.width as f32 - 1.0);
    let min_y = y0.min(y1).min(y2).floor().max(0.0);
    let max_y = y0.max(y1).max(y2).ceil().min(image.height as f32 - 1.0);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let (r, g, b) = color.clamp().to_rgb_u8();

    for y in (min_y as u32)..=(max_y as u32) {
        for x in (min_x as u32)..=(max_x as u32) {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            let w0 = ((x1 - px) * (y2 - py) - (y1 - py) * (x2 - px)) / area;
            let w1 = ((x2 - px) * (y0 - py) - (y2 - py) * (x0 - px)) / area;
            let w2 = 1.0 - w0 - w1;

            let inside = w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0;
            if !inside {
                continue;
            }

            let depth = w0 * d0 + w1 * d1 + w2 * d2;
            let index = y as usize * image.width as usize + x as usize;
            if depth <= 0.0 || depth >= depth_buffer[index] {
                continue;
            }
            let offset = index * 4;
            // What this triangle would put here, before it is known whether it hides what is
            // already there.
            let (mut out_r, mut out_g, mut out_b) = match texture {
                Some(texture) => {
                    // Faces carry uv in tiles; one tile is one whole copy of the image.
                    let u = (w0 * uv[0][0] + w1 * uv[1][0] + w2 * uv[2][0]) * texture.width as f32;
                    let v = (w0 * uv[0][1] + w1 * uv[1][1] + w2 * uv[2][1]) * texture.height as f32;
                    let (tr, tg, tb) = texture.sample(u, v).clamp().to_rgb_u8();
                    (mul_channel(r, tr), mul_channel(g, tg), mul_channel(b, tb))
                }
                None => (r, g, b),
            };
            // Shadows, per pixel: the world point this pixel sits on, and whether the sun reaches
            // it. A face is flat-shaded, but a shadow lands on it unevenly, so this has to happen
            // here and not per triangle.
            if let Some(shadow) = shadow {
                let sun = shadow.light_at(
                    world[0] * w0 + world[1] * w1 + world[2] * w2,
                );
                if sun < 1.0 {
                    let shade = 1.0 - shadow_strength * 0.65 * (1.0 - sun);
                    out_r = (f32::from(out_r) * shade).round() as u8;
                    out_g = (f32::from(out_g) * shade).round() as u8;
                    out_b = (f32::from(out_b) * shade).round() as u8;
                }
            }
            // Distance fog: the further away, the more the pixel takes the sky's colour.
            if fog > 0.0 {
                let haze = (1.0 - (-fog * depth).exp()).clamp(0.0, 1.0);
                if haze > 0.0 {
                    let (fr, fg, fb) = fog_color.clamp().to_rgb_u8();
                    out_r = mix_channel(out_r, fr, haze);
                    out_g = mix_channel(out_g, fg, haze);
                    out_b = mix_channel(out_b, fb, haze);
                }
            }
            if opacity >= 0.999 {
                // Opaque: the pixel is replaced and the depth is written, so nothing further away
                // can draw over it.
                depth_buffer[index] = depth;
                image.pixels[offset] = out_r;
                image.pixels[offset + 1] = out_g;
                image.pixels[offset + 2] = out_b;
            } else {
                // See-through: blend with whatever is behind, and leave the depth alone, so the
                // triangles behind this one still get their turn.
                image.pixels[offset] = mix_channel(image.pixels[offset], out_r, opacity);
                image.pixels[offset + 1] = mix_channel(image.pixels[offset + 1], out_g, opacity);
                image.pixels[offset + 2] = mix_channel(image.pixels[offset + 2], out_b, opacity);
            }
            image.pixels[offset + 3] = 255;
        }
    }
}

/// Blends `base` towards `other` by `amount` (`0` keeps `base`, `1` gives `other`).
fn mix_channel(base: u8, other: u8, amount: f32) -> u8 {
    let mixed = f32::from(base) * (1.0 - amount) + f32::from(other) * amount;
    mixed.round().clamp(0.0, 255.0) as u8
}

/// Multiplies two 8-bit channels without leaving `u8`.
fn mul_channel(base: u8, texture: u8) -> u8 {
    ((u16::from(base) * u16::from(texture) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustblox_core::{radians, CFrame, Instance};

    fn cube(position: Vector3, size: f32, color: Color3) -> Instance {
        Instance::new("Part", "Cube")
            .with_property("CFrame", CFrame::from_position(position))
            .with_property("size", Vector3::splat(size))
            .with_property("Color3uint8", color)
    }

    fn options(width: u32, height: u32) -> RenderOptions {
        RenderOptions {
            camera: Camera::look_at(Vector3::new(0.0, 0.0, 10.0), Vector3::ZERO),
            width,
            height,
            ..RenderOptions::default()
        }
    }

    #[test]
    fn empty_scene_is_a_sky_gradient() {
        let scene = Scene::default();
        let image = render(&scene, &options(8, 8));
        assert_ne!(image.pixel(0, 0), image.pixel(0, 7));
        assert_eq!(image.pixel(0, 0), (32, 52, 78));
        assert_eq!(image.pixel(0, 7), (176, 200, 214));
    }

    #[test]
    fn a_cube_covers_the_centre_of_the_image() {
        let mut scene = Scene::default();
        scene.faces = crate::scene::box_faces(
            CFrame::from_position(Vector3::ZERO),
            Vector3::splat(4.0),
            Color3::from_rgb(200, 40, 40),
        );
        let image = render(&scene, &options(64, 64));
        let (r, _, _) = image.pixel(32, 32);
        let (sky_r, _, _) = image.pixel(1, 1);
        assert!(r > 60, "centre pixel should be the cube, got r={}", r);
        assert_ne!((r, 0, 0), (sky_r, 0, 0));
        // Corners stay sky.
        assert_eq!(image.pixel(0, 0), (32, 52, 78));
    }

    #[test]
    fn the_nearer_cube_wins_the_depth_test() {
        let red = Color3::from_rgb(255, 0, 0);
        let blue = Color3::from_rgb(0, 0, 255);
        let mut scene = Scene::default();
        scene.faces = crate::scene::box_faces(CFrame::from_position(Vector3::ZERO), Vector3::splat(2.0), red);
        scene.faces.extend(crate::scene::box_faces(
            CFrame::from_position(Vector3::new(0.0, 0.0, 4.0)),
            Vector3::splat(2.0),
            blue,
        ));
        let image = render(&scene, &options(64, 64));
        let (r, _, b) = image.pixel(32, 32);
        assert!(b > r, "the blue cube at z=4 is nearer the camera: r={}, b={}", r, b);
    }

    #[test]
    fn clip_near_keeps_the_visible_part() {
        let view = [
            Vector3::new(-1.0, -1.0, -2.0),
            Vector3::new(1.0, -1.0, 1.0),
            Vector3::new(0.0, 1.0, 1.0),
        ];
        let triangles = clip_near(view, 0.1);
        assert!(!triangles.is_empty());
        for triangle in &triangles {
            for vertex in triangle {
                assert!(vertex.z >= 0.1 - 1e-5, "vertex behind the near plane: {}", vertex.z);
            }
        }
    }

    #[test]
    fn clip_near_drops_geometry_behind_the_camera() {
        let view = [
            Vector3::new(0.0, 0.0, -5.0),
            Vector3::new(1.0, 0.0, -6.0),
            Vector3::new(0.0, 1.0, -7.0),
        ];
        assert!(clip_near(view, 0.1).is_empty());
    }

    #[test]
    fn a_texture_varies_the_colour_inside_one_face() {
        let mut scene = Scene::default();
        scene.faces = crate::scene::box_faces(
            CFrame::from_position(Vector3::ZERO),
            Vector3::splat(4.0),
            Color3::from_rgb(255, 255, 255),
        );
        let flat = render(&scene, &options(64, 64));
        let mut options = options(64, 64);
        options.texture = Some(crate::Texture::checker(
            32,
            4,
            Color3::from_rgb(255, 255, 255),
            Color3::from_rgb(0, 0, 0),
        ));
        let textured = render(&scene, &options);

        // The triangles are shaded by the same amount in both renders, so a white texel leaves
        // the pixel alone and a black one takes it almost to zero. Compare against the flat
        // render instead of fixed numbers, which depend on the light.
        let mut bright = 0;
        let mut dark = 0;
        for y in 20..44 {
            for x in 20..44 {
                let (r, _, _) = textured.pixel(x, y);
                let (flat_r, _, _) = flat.pixel(x, y);
                assert!(r <= flat_r, "a texture can only darken a part");
                if r + 6 >= flat_r {
                    bright += 1;
                } else if u16::from(r) * 4 <= u16::from(flat_r) {
                    dark += 1;
                }
            }
        }
        assert!(bright > 0 && dark > 0, "expected both checker cells, bright={}, dark={}", bright, dark);
    }

    /// The mean brightness of the middle of the frame, where the test boxes sit.
    fn centre_brightness(image: &Image) -> f32 {
        let mut total = 0.0_f32;
        let mut count = 0.0_f32;
        for y in 20..44 {
            for x in 20..44 {
                let (r, g, b) = image.pixel(x, y);
                total += (f32::from(r) + f32::from(g) + f32::from(b)) / 3.0;
                count += 1.0;
            }
        }
        total / count.max(1.0)
    }

    fn red_box() -> Scene {
        let mut scene = Scene::default();
        scene.faces = crate::scene::box_faces(
            CFrame::from_position(Vector3::ZERO),
            Vector3::splat(4.0),
            Color3::from_rgb(200, 40, 40),
        );
        scene
    }

    #[test]
    fn supersampling_keeps_the_size_and_changes_the_pixels() {
        let mut options = options(64, 64);
        let plain = render(&red_box(), &options);
        options.supersample = 2;
        let smooth = render(&red_box(), &options);
        assert_eq!((smooth.width, smooth.height), (64, 64), "the output size is what was asked");
        assert_ne!(plain, smooth, "2x2 averaging has to change something");
    }

    #[test]
    fn fog_fades_a_part_towards_the_sky() {
        let mut options = options(64, 64);
        let clear = render(&red_box(), &options);
        options.fog = 0.08;
        let foggy = render(&red_box(), &options);
        // The shaded box is darker than the sky, so fogging it moves every channel upwards.
        let fogged = foggy.pixel(32, 32);
        let plain = clear.pixel(32, 32);
        assert!(
            fogged.0 > plain.0 && fogged.1 > plain.1 && fogged.2 > plain.2,
            "fog should wash the part towards the sky: {:?} vs {:?}",
            fogged,
            plain
        );
    }

    #[test]
    fn hemisphere_light_darkens_the_faces_that_point_down() {
        let mut options = options(64, 64);
        let flat = centre_brightness(&render(&red_box(), &options));
        options.hemisphere = 0.8;
        let sky_lit = centre_brightness(&render(&red_box(), &options));
        assert!(
            sky_lit < flat,
            "hemisphere light made the box brighter ({} vs {})",
            sky_lit,
            flat
        );
    }

    #[test]
    fn a_see_through_part_blends_with_what_is_behind_it() {
        // A red wall with a blue pane in front of it, on the camera's side of the scene.
        let scene_with = |pane_opacity: f32| -> Scene {
            let mut scene = Scene::default();
            let mut faces = crate::scene::box_faces(
                CFrame::from_position(Vector3::new(0.0, 0.0, -2.0)),
                Vector3::splat(6.0),
                Color3::from_rgb(220, 30, 30),
            );
            let mut pane = crate::scene::box_faces(
                CFrame::from_position(Vector3::new(0.0, 0.0, 2.5)),
                Vector3::splat(6.0),
                Color3::from_rgb(30, 30, 220),
            );
            for face in &mut pane {
                face.opacity = pane_opacity;
            }
            faces.extend(pane);
            scene.faces = faces;
            scene
        };
        let mut options = options(64, 64);
        options.fog = 0.0;
        let solid = render(&scene_with(1.0), &options);
        let glassy = render(&scene_with(0.5), &options);
        let front = solid.pixel(32, 32);
        let mix = glassy.pixel(32, 32);
        assert!(front.2 > front.0, "the blue pane should cover the red wall: {:?}", front);
        assert!(mix.0 > front.0, "half a pane lets the red wall through: {:?}", mix);
        assert!(mix.2 < front.2, "and takes some of the blue away: {:?}", mix);
        // The depth of a see-through face is not written, so the wall behind still drew.
        assert!(mix.0 > mix.1 && mix.0 > 20, "the red wall has to be visible: {:?}", mix);
    }

    #[test]
    fn a_glowing_part_stays_bright_when_the_place_is_dark() {
        let mut scene = red_box();
        let mut options = options(64, 64);
        options.ambient = 0.05;
        options.light_color = Color3::from_rgb(30, 30, 40);
        let dim = centre_brightness(&render(&scene, &options));
        for face in &mut scene.faces {
            face.glow = true;
        }
        let glowing = centre_brightness(&render(&scene, &options));
        assert!(
            glowing > dim + 20.0,
            "a neon part should not go dark with the place ({} vs {})",
            glowing,
            dim
        );
    }

    #[test]
    fn the_sun_is_drawn_where_the_place_put_it() {
        let mut options = options(64, 64);
        assert_eq!(RenderOptions::default().sun_glow, 0.0, "the plain gradient stays plain");
        options.sun_glow = 1.0;
        let to_sun = -options.light_direction.unit();
        // Look straight at the sun: the middle of the frame is where it has to be.
        let mut at_the_sun = options.clone();
        at_the_sun.camera = Camera::look_at(Vector3::ZERO, to_sun * 10.0);
        let lit = render(&Scene::default(), &at_the_sun);
        // Look the other way: the same gradient, no sun.
        let mut away = options.clone();
        away.camera = Camera::look_at(Vector3::ZERO, to_sun * -10.0);
        let plain = render(&Scene::default(), &away);
        // Both skies are the same colours, so a sky pixel away from the sun must match exactly.
        assert_eq!(lit.pixel(0, 63), plain.pixel(0, 63), "the corners are untouched");
        let (r, g, b) = lit.pixel(32, 32);
        let (pr, pg, pb) = plain.pixel(32, 32);
        assert!(
            r > pr && g > pg && b > pb,
            "the sun should brighten the middle: {:?} vs {:?}",
            (r, g, b),
            (pr, pg, pb)
        );
    }

    #[test]
    fn a_roof_casts_a_shadow_that_only_ever_darkens() {
        // A wide floor with a slab hanging over it, seen from above at an angle.
        let mut scene = Scene::default();
        scene.faces = crate::scene::box_faces(
            CFrame::from_position(Vector3::ZERO),
            Vector3::new(40.0, 1.0, 40.0),
            Color3::grey(0.85),
        );
        scene.faces.extend(crate::scene::box_faces(
            CFrame::from_position(Vector3::new(6.0, 8.0, -6.0)),
            Vector3::new(8.0, 1.0, 8.0),
            Color3::grey(0.85),
        ));
        let mut options = options(64, 64);
        options.camera = Camera::look_at(Vector3::new(0.0, 34.0, 30.0), Vector3::new(0.0, 0.0, -4.0));
        options.fog = 0.0;
        assert_eq!(RenderOptions::default().shadows, 0.0, "shadows are opt-in");
        let plain = render(&scene, &options);
        options.shadows = 1.0;
        let shadowed = render(&scene, &options);

        let mut darker = 0;
        for y in 0..64 {
            for x in 0..64 {
                let (pr, pg, pb) = plain.pixel(x, y);
                let (sr, sg, sb) = shadowed.pixel(x, y);
                assert!(
                    sr <= pr && sg <= pg && sb <= pb,
                    "a shadow brightened ({}, {}) to ({}, {}, {})",
                    x,
                    y,
                    sr,
                    sg,
                    sb
                );
                if (sr, sg, sb) != (pr, pg, pb) {
                    darker += 1;
                }
            }
        }
        assert!(darker > 20, "the slab cast no shadow at all ({} pixels changed)", darker);
    }

    #[test]
    fn a_lamp_lights_the_part_next_to_it_at_night() {
        let mut scene = red_box();
        let mut options = options(64, 64);
        // Midnight: almost no sun.
        options.ambient = 0.05;
        options.light_color = Color3::from_rgb(20, 22, 30);
        options.fog = 0.0;
        let dark = centre_brightness(&render(&scene, &options));

        // A lamp in front of the box, close enough to reach it.
        scene.lights.push(crate::lights::Light {
            position: Vector3::new(0.0, 0.0, 6.0),
            color: Color3::from_rgb(255, 240, 220),
            brightness: 2.0,
            range: 20.0,
        });
        let lit = centre_brightness(&render(&scene, &options));
        assert!(lit > dark + 5.0, "a lamp has to light the box ({} vs {})", lit, dark);

        // A lamp that is out of range changes nothing.
        scene.lights[0].range = 0.5;
        let too_far = centre_brightness(&render(&scene, &options));
        assert!((too_far - dark).abs() < 0.001, "a lamp out of range lit something");
    }

    #[test]
    fn a_ball_is_shaded_by_its_round_normal_not_by_its_facets() {
        let mut scene = Scene::default();
        scene.faces = crate::shapes::ball_faces(
            CFrame::identity(),
            Vector3::splat(8.0),
            Color3::grey(0.8),
            1.0,
        );
        let mut options = options(96, 96);
        options.camera = Camera::orbit(Vector3::ZERO, 30.0, 15.0, 18.0);
        let round = render(&scene, &options);
        // The same geometry with the normals thrown away shades per facet, as it used to.
        let mut faceted = scene.clone();
        for face in &mut faceted.faces {
            face.normal = Vector3::ZERO;
        }
        let faceted = render(&faceted, &options);
        assert_ne!(round, faceted, "a round normal has to change the shading");
        // Both draw a ball, so both have the ball's silhouette in the middle and sky in a corner.
        assert_ne!(round.pixel(48, 48), round.pixel(1, 1));
        assert_ne!(faceted.pixel(48, 48), faceted.pixel(1, 1));
    }

    #[test]
    fn a_rotated_camera_still_renders() {
        let mut scene = Scene::default();
        scene.faces = crate::scene::box_faces(
            CFrame::angles(0.0, radians(30.0), radians(15.0)),
            Vector3::new(4.0, 1.0, 2.0),
            Color3::from_rgb(90, 200, 120),
        );
        let mut options = options(48, 48);
        options.camera = Camera::orbit(Vector3::ZERO, 30.0, 20.0, 12.0);
        let image = render(&scene, &options);
        let mut colored = 0;
        for y in 0..48 {
            for x in 0..48 {
                let (r, g, b) = image.pixel(x, y);
                if g > r && g > b {
                    colored += 1;
                }
            }
        }
        assert!(colored > 20, "expected the green box to cover pixels, saw {}", colored);
    }
}
