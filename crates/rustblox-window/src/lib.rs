//! The state a window needs, kept apart from the window itself.
//!
//! Everything here is a pure function of numbers: the flight camera, the pixel conversion and the
//! frame renderer. None of it touches an operating system, so it can be unit-tested on a machine
//! with no display — which is exactly what CI is. The `window` feature adds the binary that puts
//! these numbers into a real window.
//!
//! What this is *not*: a copy of the Roblox client's window. Same place files, same shapes, the
//! same renderer as the terminal viewport, but no meshes, no terrain, no physics, no avatar and no
//! game session — those are the parts that are either not implemented here or proprietary.

pub mod hud;

use rustblox_core::{Aabb, Camera, Vector3};
use rustblox_render::{render, Image, RenderOptions, Scene, Texture};

/// How far the camera looks, in degrees.
pub const DEFAULT_FOV: f32 = 70.0;

/// The free camera of the window: where it looks, from how far, and with which toggles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    /// What the camera is looking at (the point WASD walks around).
    pub target: Vector3,
    /// Rotation around the world Y axis, degrees.
    pub yaw: f32,
    /// Elevation, degrees, kept inside `-85..=85`.
    pub pitch: f32,
    /// How far from `target` the camera sits.
    pub distance: f32,
    /// Whether directional shading is on.
    pub shading: bool,
    /// Whether the checkerboard texture is on.
    pub textured: bool,
}

impl Default for Flight {
    fn default() -> Flight {
        Flight {
            target: Vector3::ZERO,
            yaw: 45.0,
            pitch: 30.0,
            distance: 60.0,
            shading: true,
            textured: false,
        }
    }
}

impl Flight {
    /// A flight that looks at the middle of `bounds` from far enough away to see all of it.
    pub fn framing(bounds: &Aabb) -> Flight {
        Flight { target: bounds.center(), distance: framing_distance(bounds), ..Flight::default() }
    }

    /// The camera these numbers describe, for a viewport of the given aspect ratio.
    pub fn camera(&self, aspect: f32) -> Camera {
        let mut camera = Camera::orbit(self.target, self.yaw, self.pitch, self.distance);
        camera.fov_y_degrees = DEFAULT_FOV;
        // A tall, narrow window would otherwise crop the place horizontally: keep the horizontal
        // view as wide as it is on a square window by opening the vertical one up.
        if aspect < 1.0 {
            let half = (DEFAULT_FOV.to_radians() * 0.5).tan() / aspect.max(0.05);
            let widened = 2.0 * half.atan().to_degrees();
            camera.fov_y_degrees = widened.clamp(DEFAULT_FOV, 130.0);
        }
        camera
    }

    /// Turns the camera: `dx` and `dy` are mouse deltas in pixels.
    pub fn turn(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw - dx * 0.25).rem_euclid(360.0);
        self.pitch = (self.pitch + dy * 0.25).clamp(-85.0, 85.0);
    }

    /// Zooms: `factor < 1` moves closer, `factor > 1` moves away.
    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(0.5, 100_000.0);
    }

    /// Walks the camera: `forward` along the view direction, `right` along the camera's right,
    /// `up` along world Y. Distances are in studs, so the step does not depend on the zoom.
    pub fn walk(&mut self, forward: f32, right: f32, up: f32) {
        let camera = self.camera(1.0);
        let (basis_right, _, basis_forward) = camera.basis();
        let flat_forward = Vector3::new(basis_forward.x, 0.0, basis_forward.z).unit();
        self.target = self.target
            + flat_forward * forward
            + basis_right * right
            + Vector3::Y * up;
    }

    /// Back to the framing the place was opened with.
    pub fn reset(&mut self, bounds: &Aabb) {
        *self = Flight::framing(bounds);
    }
}

/// How far from the middle of `bounds` the camera has to sit for the whole box to fit.
pub fn framing_distance(bounds: &Aabb) -> f32 {
    if bounds.is_empty() {
        return 20.0;
    }
    // The bounding sphere, plus a little air, is what the terminal viewport uses too.
    (bounds.radius() * 2.4).max(2.0)
}

/// Loads a place file into a scene, with a sentence that says which file failed and why.
pub fn load_scene(path: &str) -> rustblox_core::Result<Scene> {
    let tree = rustblox_rbx::load(path)?;
    Ok(Scene::from_instance(&tree))
}

/// The options a window renders with: the camera for its aspect, the light, and the toggles.
///
/// The window is where the extra quality is worth paying for — 2×2 supersampling and a sky/ground
/// hemisphere light cost four times the pixels, which is fine at 60 frames and is what makes the
/// edges stop looking like a staircase.
pub fn options(flight: &Flight, width: u32, height: u32) -> RenderOptions {
    let aspect = width as f32 / height.max(1) as f32;
    let mut options = RenderOptions {
        camera: flight.camera(aspect),
        width: width.max(1),
        height: height.max(1),
        shading: flight.shading,
        hemisphere: 0.5,
        fog: 0.004,
        supersample: 2,
        ..RenderOptions::default()
    };
    if flight.textured {
        // A soft checkerboard: enough to see the mapping, not enough to shout.
        options.texture = Some(Texture::checker(
            64,
            8,
            rustblox_core::Color3::grey(1.0),
            rustblox_core::Color3::grey(0.82),
        ));
    }
    options
}

/// Renders one frame as `0x00RRGGBB` pixels, which is what every windowing API wants.
pub fn frame(scene: &Scene, flight: &Flight, width: u32, height: u32) -> Vec<u32> {
    let mut options = options(flight, width, height);
    // The place's own `Lighting` decides the sun, the sky and the fog it asked for; the rest of the
    // look — hemisphere light, the window's default haze, supersampling — stays the window's.
    scene.lighting.apply(&mut options);
    to_pixels(&render(scene, &options))
}

/// Converts an RGBA image into the packed pixels most window APIs take.
pub fn to_pixels(image: &Image) -> Vec<u32> {
    image
        .pixels
        .chunks_exact(4)
        .map(|pixel| {
            (u32::from(pixel[0]) << 16) | (u32::from(pixel[1]) << 8) | u32::from(pixel[2])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustblox_core::CFrame;

    fn bounds() -> Aabb {
        let mut bounds = Aabb::empty();
        for corner in [
            Vector3::new(-10.0, -1.0, -10.0),
            Vector3::new(10.0, 9.0, 10.0),
        ] {
            bounds.expand_point(corner);
        }
        bounds
    }

    #[test]
    fn framing_looks_at_the_middle_from_outside() {
        let flight = Flight::framing(&bounds());
        assert_eq!(flight.target, bounds().center());
        assert!(flight.distance >= 20.0, "distance was {}", flight.distance);
    }

    #[test]
    fn turning_wraps_the_yaw_and_clamps_the_pitch() {
        let mut flight = Flight::default();
        flight.turn(0.0, -10_000.0);
        assert_eq!(flight.pitch, -85.0);
        flight.turn(0.0, 10_000.0);
        assert_eq!(flight.pitch, 85.0);
        flight.yaw = 350.0;
        flight.turn(-100.0, 0.0); // 350 + 25 = 375 -> 15
        assert!((flight.yaw - 15.0).abs() < 1e-3, "yaw was {}", flight.yaw);
    }

    #[test]
    fn zooming_stays_inside_sane_limits() {
        let mut flight = Flight::default();
        for _ in 0..200 {
            flight.zoom(0.5);
        }
        assert!(flight.distance >= 0.5);
        for _ in 0..200 {
            flight.zoom(2.0);
        }
        assert!(flight.distance <= 100_000.0);
    }

    #[test]
    fn walking_moves_along_the_ground_not_towards_the_floor() {
        let mut flight = Flight::default();
        flight.pitch = 89.0; // looking almost straight down: walking must not dive
        let before = flight.target;
        flight.walk(5.0, 0.0, 0.0);
        assert!((flight.target.y - before.y).abs() < 1e-4, "target went vertical");
        assert!((flight.target - before).length() > 0.1, "nothing moved");
    }

    #[test]
    fn a_narrow_window_widens_the_field_of_view() {
        let flight = Flight::default();
        let wide = flight.camera(16.0 / 9.0).fov_y_degrees;
        let tall = flight.camera(0.5).fov_y_degrees;
        assert!((wide - DEFAULT_FOV).abs() < 1e-3, "wide fov was {}", wide);
        assert!(tall > wide, "tall fov was {}", tall);
    }

    #[test]
    fn the_window_turns_the_quality_knobs_on() {
        let options = options(&Flight::default(), 640, 360);
        assert_eq!(options.supersample, 2, "the window anti-aliases 2x2");
        assert!(options.hemisphere > 0.0, "the ground-facing faces are darker");
        assert!(options.fog > 0.0, "the distance fades into the sky");
        assert_eq!((options.width, options.height), (640, 360), "the frame keeps its size");
        // Supersampling happens inside the renderer, so the frame that comes out is the window's.
        let pixels = frame(&Scene::default(), &Flight::default(), 64, 48);
        assert_eq!(pixels.len(), 64 * 48);
    }

    #[test]
    fn a_place_at_midnight_renders_darker_than_the_same_place_at_noon() {
        let grey_box = |clock: f32| {
            let mut scene = Scene::default();
            scene.faces = rustblox_render::scene::box_faces(
                CFrame::from_position(Vector3::ZERO),
                Vector3::splat(4.0),
                rustblox_core::Color3::from_rgb(200, 200, 200),
            );
            scene.lighting.clock_time = clock;
            frame(&scene, &Flight::default(), 48, 48)
        };
        let total = |pixels: &[u32]| -> u64 {
            pixels
                .iter()
                .map(|pixel| {
                    u64::from((pixel >> 16) & 0xFF)
                        + u64::from((pixel >> 8) & 0xFF)
                        + u64::from(pixel & 0xFF)
                })
                .sum()
        };
        let noon = total(&grey_box(12.0));
        let midnight = total(&grey_box(0.0));
        assert!(midnight < noon, "midnight {} was not darker than noon {}", midnight, noon);
    }

    #[test]
    fn pixels_are_packed_rgbfree() {
        let mut image = Image::new(2, 1);
        image.set_pixel(0, 0, rustblox_core::Color3::from_rgb(255, 128, 0));
        image.set_pixel(1, 0, rustblox_core::Color3::from_rgb(0, 0, 255));
        let pixels = to_pixels(&image);
        assert_eq!(pixels, vec![0x00FF_8000, 0x0000_00FF]);
    }

    #[test]
    fn a_rendered_frame_has_one_pixel_per_cell() {
        let mut scene = Scene::default();
        scene.faces = rustblox_render::scene::box_faces(
            CFrame::from_position(Vector3::ZERO),
            Vector3::splat(4.0),
            rustblox_core::Color3::from_rgb(200, 40, 40),
        );
        let pixels = frame(&scene, &Flight::default(), 64, 48);
        assert_eq!(pixels.len(), 64 * 48);
        // The box is in the middle of the frame, so that pixel is not the sky.
        assert_ne!(pixels[24 * 64 + 32], pixels[0]);
    }
}
