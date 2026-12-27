//! What a place says about its own sky.
//!
//! Every place has a `Lighting` instance, and its values are the difference between a screenshot of
//! a pile of coloured boxes and something that reads as that place at that time of day: the clock
//! decides where the sun is and what colour it is, the sky follows it, the ambient light decides
//! how dark the shadows go, and `FogEnd`/`FogColor` decide how far you can see.
//!
//! Nothing here needs a renderer: it is a struct of numbers read out of the tree, plus arithmetic
//! that can be tested without a display or a window.

use rustblox_core::{Color3, Instance, Value, Vector3};

use crate::raster::RenderOptions;

/// Roblox's own `Lighting` defaults, used when a place has no `Lighting` instance at all.
pub const DEFAULT_BRIGHTNESS: f32 = 2.0;
/// Studio opens a place at 14:00.
pub const DEFAULT_CLOCK_TIME: f32 = 14.0;
/// `Lighting.FogEnd` defaults to a distance nothing can be seen past in practice.
pub const DEFAULT_FOG_END: f32 = 100_000.0;
/// How dark a shadow goes in daylight: two thirds of the light kept, a third lost.
pub const DEFAULT_SHADOWS: f32 = 0.8;
/// How visible the sun is in the sky in daylight: a disc with a halo around it.
pub const DEFAULT_SUN_GLOW: f32 = 0.8;

/// The sun, the sky and the haze, as a place's `Lighting` describes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// `Lighting.Brightness`, `0.0..=3.0` in Studio.
    pub brightness: f32,
    /// `Lighting.ClockTime`, in hours, `0.0..=24.0`. Twelve is noon.
    pub clock_time: f32,
    /// `Lighting.Ambient`, the light in shadow.
    pub ambient: Color3,
    /// `Lighting.OutdoorAmbient`, the light under an open sky.
    pub outdoor_ambient: Color3,
    /// `Lighting.FogEnd`, in studs: everything past it is the fog colour.
    pub fog_end: f32,
    /// `Lighting.FogColor`.
    pub fog_color: Color3,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            brightness: DEFAULT_BRIGHTNESS,
            clock_time: DEFAULT_CLOCK_TIME,
            ambient: Color3::grey(0.0),
            outdoor_ambient: Color3::from_rgb(128, 128, 128),
            fog_end: DEFAULT_FOG_END,
            fog_color: Color3::from_rgb(192, 192, 192),
        }
    }
}

impl Lighting {
    /// Reads the `Lighting` instance of a place; `root` may be the instance itself.
    ///
    /// A place with no `Lighting` gets [`Lighting::default`], which is what Studio's own defaults
    /// describe.
    pub fn from_instance(root: &Instance) -> Lighting {
        let source = if root.is_a("Lighting") {
            Some(root)
        } else {
            root.find_first("Lighting")
        };
        match source {
            Some(instance) => Lighting::from_lighting_instance(instance),
            None => Lighting::default(),
        }
    }

    /// Reads the properties off one `Lighting` instance, keeping the default for anything missing.
    fn from_lighting_instance(instance: &Instance) -> Lighting {
        let defaults = Lighting::default();
        let number = |keys: &[&str], fallback: f32| -> f32 {
            instance.property_any(keys).and_then(Value::as_f32).unwrap_or(fallback)
        };
        let colour = |keys: &[&str], fallback: Color3| -> Color3 {
            instance.property_any(keys).and_then(Value::as_color3).unwrap_or(fallback)
        };
        Lighting {
            brightness: number(&["Brightness", "brightness"], defaults.brightness).clamp(0.0, 5.0),
            clock_time: number(&["ClockTime", "clockTime", "clock_time"], defaults.clock_time)
                .rem_euclid(24.0),
            ambient: colour(&["Ambient", "ambient"], defaults.ambient),
            outdoor_ambient: colour(
                &["OutdoorAmbient", "outdoorAmbient", "outdoor_ambient"],
                defaults.outdoor_ambient,
            ),
            fog_end: number(&["FogEnd", "fogEnd", "fog_end"], defaults.fog_end),
            fog_color: colour(&["FogColor", "fogColor", "fog_color"], defaults.fog_color),
        }
    }

    /// How high the sun is: `1.0` overhead, `0.0` on the horizon, `-1.0` straight below.
    pub fn sun_elevation(&self) -> f32 {
        let hours = self.clock_time.rem_euclid(24.0);
        ((hours - 6.0) / 12.0 * std::f32::consts::PI).sin()
    }

    /// The direction the light travels: from the sun towards the ground.
    ///
    /// The sun rises in the east and sets in the west, so at 06:00 the light comes in
    /// horizontally from the east, at noon it comes almost straight down, and at 18:00 it comes
    /// from the west. The small sideways offset keeps noon from lighting every horizontal face
    /// exactly alike.
    pub fn sun_direction(&self) -> Vector3 {
        let hours = self.clock_time.rem_euclid(24.0);
        let angle = (hours - 6.0) / 12.0 * std::f32::consts::PI;
        // The `0.25` keeps the sun off the exact vertical, so noon still has a lit side and a
        // shaded side; the vector is never zero, so `unit` cannot divide by nothing.
        -Vector3::new(angle.cos(), angle.sin(), 0.25).unit()
    }

    /// The colour of the sunlight: white overhead, warm and weak at the horizon, cold at night.
    pub fn sun_color(&self) -> Color3 {
        let day = Color3::from_rgb(255, 250, 240);
        let golden = Color3::from_rgb(255, 168, 112);
        let night = Color3::from_rgb(66, 82, 128);
        let elevation = self.sun_elevation();
        if elevation >= 0.0 {
            // Near the horizon the sun is warmer; overhead it is close to white.
            day.lerp(golden, (1.0 - elevation.min(1.0)) * 0.75)
        } else {
            // Below the horizon there is no sun left, only a cold sky glow.
            golden.lerp(night, (-elevation).clamp(0.0, 1.0))
        }
    }

    /// The sky as `(top, bottom)` colours.
    ///
    /// Day is blue, the hours around sunrise and sunset are peach at the bottom and slate above,
    /// and night is nearly black with a little blue in it.
    pub fn sky(&self) -> (Color3, Color3) {
        let day = (Color3::from_rgb(106, 158, 212), Color3::from_rgb(206, 226, 242));
        let dusk = (Color3::from_rgb(78, 88, 130), Color3::from_rgb(244, 176, 138));
        let night = (Color3::from_rgb(9, 13, 32), Color3::from_rgb(24, 32, 56));
        let elevation = self.sun_elevation();
        if elevation >= 0.0 {
            let day_amount = elevation.clamp(0.0, 1.0);
            (
                dusk.0.lerp(day.0, day_amount),
                dusk.1.lerp(day.1, day_amount),
            )
        } else {
            let night_amount = (-elevation).clamp(0.0, 1.0);
            (
                dusk.0.lerp(night.0, night_amount),
                dusk.1.lerp(night.1, night_amount),
            )
        }
    }

    /// How much light reaches a surface facing away from the sun, `0.0..=1.0`.
    ///
    /// This is the renderer's `ambient`, derived from `Brightness` and `OutdoorAmbient` rather than
    /// invented: a place lit at midnight is darker than the same place at noon.
    pub fn ambient_level(&self) -> f32 {
        let outdoor = self.outdoor_ambient.brightness().clamp(0.0, 1.0);
        let brightness = self.brightness.clamp(0.0, 3.0) / 3.0;
        let daylight = self.sun_elevation().max(0.0);
        (0.06 + 0.28 * outdoor + 0.10 * brightness + 0.06 * daylight).clamp(0.04, 0.85)
    }

    /// The fog density per stud that puts the fog colour at `FogEnd`, or `None` when the place is
    /// not asking for any fog.
    ///
    /// `FogEnd` is where visibility gives out in Roblox. `1 - exp(-density * FogEnd)` is the amount
    /// of fog at that distance, so a density of `3 / FogEnd` leaves the far edge 95% fogged. The
    /// default `FogEnd` is 100000 studs, which is how a place says "no fog", so anything that far
    /// out returns `None` and the caller keeps whatever it had.
    pub fn fog_density(&self) -> Option<f32> {
        let end = self.fog_end;
        if end.is_finite() && end > 0.0 && end < 20_000.0 {
            Some(3.0 / end)
        } else {
            None
        }
    }

    /// The clock as `"14:30"`, for a HUD or a status line.
    pub fn clock_label(&self) -> String {
        let hours = self.clock_time.rem_euclid(24.0);
        let whole = hours.floor() as u32;
        let minutes = ((hours - whole as f32) * 60.0).round() as u32;
        // 23:60 is not a time; rounding can push the minutes to the next hour.
        if minutes >= 60 {
            let (hours, minutes) = ((whole + 1) % 24, 0);
            return format!("{:02}:{:02}", hours, minutes);
        }
        format!("{:02}:{:02}", whole % 24, minutes)
    }

    /// Whether it is dark enough for the sun to be below the horizon.
    pub fn is_night(&self) -> bool {
        self.sun_elevation() < 0.0
    }

    /// Drives a terminal viewport (or a PNG export) from this place's `Lighting`.
    ///
    /// The terminal draws characters rather than pixels, so the per-pixel extras — the shadow
    /// pass, supersampling, the sun's disc — stay off; what is left is the place's own sun, sky,
    /// ambient light and fog, so both views agree about the time of day.
    pub fn apply_to_viewport(&self, options: &mut RenderOptions) {
        self.apply(options);
        options.shadows = 0.0;
        options.sun_glow = 0.0;
        options.supersample = 1;
    }

    /// Drives a render of this place from its `Lighting`.
    ///
    /// The fog density is only taken from the place when the place asks for fog; otherwise the
    /// options keep the density they were given, which is what lets the window stay atmospheric
    /// without fighting places that never touched their `Lighting`.
    pub fn apply(&self, options: &mut RenderOptions) {
        let (top, bottom) = self.sky();
        options.sky_top = top;
        options.sky_bottom = bottom;
        options.ambient = self.ambient_level();
        options.light_direction = self.sun_direction();
        options.light_color = self.sun_color();
        options.fog_color = Some(self.fog_color);
        // Shadows only make sense while there is a sun: at midnight the map would be built from
        // below the ground and every face would shadow itself.
        options.shadows = if self.is_night() { 0.0 } else { DEFAULT_SHADOWS };
        // And the sun only hangs in the sky while it is above the horizon.
        options.sun_glow = if self.is_night() { 0.0 } else { DEFAULT_SUN_GLOW };
        if let Some(density) = self.fog_density() {
            options.fog = density;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustblox_core::CFrame;

    /// Colours computed twice can differ in the last bit on another architecture, so compare
    /// with a tolerance rather than exactly.
    fn close_color(a: Color3, b: Color3) -> bool {
        (a.r - b.r).abs() < 1e-5 && (a.g - b.g).abs() < 1e-5 && (a.b - b.b).abs() < 1e-5
    }

    /// The same for a direction.
    fn close_vector(a: Vector3, b: Vector3) -> bool {
        (a - b).length() < 1e-5
    }

    fn lighting_with(clock: f32, brightness: f32) -> Lighting {
        Lighting { clock_time: clock, brightness, ..Lighting::default() }
    }

    #[test]
    fn a_place_without_lighting_gets_studios_defaults() {
        let tree = Instance::with_class("Workspace");
        let lighting = Lighting::from_instance(&tree);
        assert_eq!(lighting, Lighting::default());
        assert!(!lighting.is_night(), "Studio opens at 14:00, in daylight");
    }

    #[test]
    fn the_place_clock_and_fog_are_read_from_the_tree() {
        let lighting = Instance::with_class("Lighting")
            .with_property("ClockTime", 21.5_f32)
            .with_property("Brightness", 0.5_f32)
            .with_property("FogEnd", 250.0_f32)
            .with_property("FogColor", Color3::from_rgb(20, 30, 40))
            .with_property("OutdoorAmbient", Color3::from_rgb(40, 40, 40));
        let root = Instance::with_class("DataModel").with_child(lighting);
        let read = Lighting::from_instance(&root);
        assert!((read.clock_time - 21.5).abs() < 1e-4);
        assert!((read.brightness - 0.5).abs() < 1e-4);
        assert_eq!(read.fog_color, Color3::from_rgb(20, 30, 40));
        assert_eq!(read.clock_label(), "21:30");
        assert!(read.is_night(), "21:30 is after sunset");
        // A close FogEnd means real fog; the default one means none.
        assert_eq!(read.fog_density(), Some(3.0 / 250.0));
        assert_eq!(Lighting::default().fog_density(), None);
    }

    #[test]
    fn the_sun_rises_in_the_east_crosses_overhead_and_sets_in_the_west() {
        let noon = lighting_with(12.0, 2.0).sun_direction();
        assert!(noon.y < -0.85, "noon light should come down, got {:?}", noon);
        assert!(noon.x.abs() < 0.3, "noon light should not come from the side");

        let sunrise = lighting_with(6.0, 2.0).sun_direction();
        assert!(sunrise.x < -0.5, "at 06:00 the light comes from the east, got {:?}", sunrise);
        assert!(sunrise.y.abs() < 0.2, "at 06:00 the light is horizontal");

        let sunset = lighting_with(18.0, 2.0).sun_direction();
        assert!(sunset.x > 0.5, "at 18:00 the light comes from the west, got {:?}", sunset);
    }

    #[test]
    fn the_sun_and_the_sky_are_brighter_at_noon_than_at_midnight() {
        let noon = lighting_with(12.0, 2.0);
        let midnight = lighting_with(0.0, 2.0);
        assert!(noon.sun_elevation() > 0.9);
        assert!(midnight.sun_elevation() < -0.9);
        assert!(noon.sun_color().brightness() > midnight.sun_color().brightness() + 0.2);
        assert!(noon.sky().0.brightness() > midnight.sky().0.brightness() + 0.2);
        assert!(noon.ambient_level() > midnight.ambient_level());
        // Sunset is warm: more red than blue.
        let (top, bottom) = lighting_with(18.05, 2.0).sky();
        assert!(bottom.r > bottom.b, "sunset should be peachy: {:?}", (top, bottom));
    }

    #[test]
    fn applying_lighting_fills_in_the_options_without_touching_the_geometry() {
        let lighting = Lighting {
            clock_time: 12.0,
            fog_end: 400.0,
            fog_color: Color3::from_rgb(90, 110, 130),
            ..Lighting::default()
        };
        let mut options = RenderOptions { width: 64, height: 32, ..RenderOptions::default() };
        // The window's own taste: some fog, some hemisphere light, supersampling.
        options.fog = 0.004;
        options.hemisphere = 0.5;
        options.supersample = 2;
        lighting.apply(&mut options);
        assert_eq!((options.width, options.height), (64, 32), "the size is the caller's");
        assert_eq!(options.hemisphere, 0.5, "the look is the caller's");
        assert_eq!(options.supersample, 2);
        assert!(close_color(options.sky_top, lighting.sky().0), "sky {:?}", options.sky_top);
        assert!(close_color(options.sky_bottom, lighting.sky().1));
        assert!(
            close_vector(options.light_direction, lighting.sun_direction()),
            "sun {:?}",
            options.light_direction
        );
        assert_eq!(options.fog_color, Some(lighting.fog_color));
        assert_eq!(options.fog, 3.0 / 400.0, "the place asked for fog, so it wins");

        // A place that never set FogEnd keeps the density the caller chose.
        let mut options = RenderOptions { fog: 0.004, ..RenderOptions::default() };
        Lighting::default().apply(&mut options);
        assert_eq!(options.fog, 0.004);
        assert_eq!(options.shadows, DEFAULT_SHADOWS, "daylight casts shadows");
        assert_eq!(options.sun_glow, DEFAULT_SUN_GLOW, "and a sun hangs in the sky");

        // At night there is no sun to cast them.
        let mut options = RenderOptions::default();
        Lighting { clock_time: 1.0, ..Lighting::default() }.apply(&mut options);
        assert_eq!(options.shadows, 0.0, "no sun, no shadows");
        assert_eq!(options.sun_glow, 0.0, "no sun, no sun in the sky");
    }

    #[test]
    fn a_terminal_viewport_takes_the_light_but_not_the_expensive_extras() {
        let evening = Lighting { clock_time: 19.5, fog_end: 300.0, ..Lighting::default() };
        let mut options = RenderOptions { shadows: 0.8, sun_glow: 0.8, supersample: 2, ..RenderOptions::default() };
        evening.apply_to_viewport(&mut options);
        assert_eq!(options.shadows, 0.0, "a character viewport has no shadow pass");
        assert_eq!(options.sun_glow, 0.0, "nor a sun disc");
        assert_eq!(options.supersample, 1, "nor pixels to supersample");
        // The light itself is the place's: dusk, and the fog it asked for.
        assert!(close_color(options.sky_top, evening.sky().0), "sky {:?}", options.sky_top);
        assert!(close_color(options.sky_bottom, evening.sky().1));
        assert!(
            close_vector(options.light_direction, evening.sun_direction()),
            "sun {:?}",
            options.light_direction
        );
        assert_eq!(options.fog, 3.0 / 300.0);
    }

    #[test]
    fn the_clock_wraps_and_never_shows_sixty_minutes() {
        assert_eq!(lighting_with(0.0, 2.0).clock_label(), "00:00");
        assert_eq!(lighting_with(14.5, 2.0).clock_label(), "14:30");
        assert_eq!(lighting_with(23.999, 2.0).clock_label(), "00:00");
        assert_eq!(lighting_with(26.0, 2.0).clock_label(), "02:00");
        for hour in 0..24 {
            let label = lighting_with(hour as f32 + 0.99, 2.0).clock_label();
            let minutes: u32 = label[3..].parse().unwrap();
            assert!(minutes < 60, "{} came out of hour {}", label, hour);
        }
    }

    #[test]
    fn a_part_inside_a_model_does_not_confuse_the_reading() {
        // The lighting instance is a sibling of Workspace, not a child of it.
        let workspace = Instance::new("Workspace", "Workspace");
        let lighting = Instance::with_class("Lighting").with_property("ClockTime", 7.0_f32);
        let root = Instance::with_class("DataModel").with_child(workspace).with_child(lighting);
        assert_eq!(Lighting::from_instance(&root).clock_time, 7.0);
        // A plain part has no lighting, and reading it is still the default.
        let part = Instance::new("Part", "Block").with_property("CFrame", CFrame::identity());
        assert_eq!(Lighting::from_instance(&part), Lighting::default());
    }
}
