//! Lamps: the `PointLight`s, `SpotLight`s and `SurfaceLight`s a place hangs in its parts.
//!
//! A place at night is mostly its lamps. Roblox stores them as children of a part — a `PointLight`
//! inside a street lamp's bulb, a `SurfaceLight` on a sign — and without them a night place is a
//! black silhouette. This module reads them into a flat list the renderer can add to the sun.
//!
//! The approximation is honest: the light is a point, placed at the centre of its parent part, and
//! a `SpotLight` or `SurfaceLight` lights in every direction instead of a cone. What survives is
//! the thing that reads on screen — the part near a lamp is warmer and brighter than the part
//! across the street.

use rustblox_core::{Color3, Instance, Value, Vector3};

/// The classes that light a place up.
pub const LIGHT_CLASSES: [&str; 3] = ["PointLight", "SpotLight", "SurfaceLight"];

/// Roblox's default range for a `PointLight`, in studs.
pub const DEFAULT_RANGE: f32 = 8.0;
/// Roblox's default range for a `SpotLight`.
pub const DEFAULT_SPOT_RANGE: f32 = 16.0;

/// One lamp in the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Where the lamp hangs: the centre of the part it belongs to.
    pub position: Vector3,
    /// The colour of its light.
    pub color: Color3,
    /// Its `Brightness`.
    pub brightness: f32,
    /// How far it reaches, in studs.
    pub range: f32,
}

impl Light {
    /// How much light this lamp puts on a surface `distance` studs away and facing it.
    ///
    /// Falls to nothing at `range`, and falls faster than linearly, which is what a lamp does
    /// rather than a streetlight-shaped puddle.
    pub fn influence(&self, distance: f32, facing: f32) -> f32 {
        if distance >= self.range || distance < 0.0 {
            return 0.0;
        }
        let falloff = 1.0 - distance / self.range;
        // Half-lambert: a surface turned away from a lamp is dim, not black.
        let shape = (facing * 0.5 + 0.5).clamp(0.0, 1.0);
        self.brightness * falloff * falloff * shape
    }
}

/// Reads every enabled lamp under `root`, placed at the centre of its parent part.
///
/// A light whose parent is not a part with a `CFrame` has no position and is skipped.
pub fn collect(root: &Instance) -> Vec<Light> {
    let mut lights = Vec::new();
    collect_from(root, None, &mut lights);
    lights
}

/// Walks one level of the tree, carrying down the position of the nearest part above.
fn collect_from(instance: &Instance, part_position: Option<Vector3>, lights: &mut Vec<Light>) {
    let here = match instance.cframe() {
        Some(cframe) => Some(cframe.position),
        None => part_position,
    };
    if LIGHT_CLASSES.iter().any(|class| instance.is_a(class)) {
        if let Some(light) = read(instance, here) {
            lights.push(light);
        }
    }
    for child in &instance.children {
        collect_from(child, here, lights);
    }
}

/// Reads one lamp instance, or `None` when it is switched off or has nowhere to stand.
fn read(instance: &Instance, position: Option<Vector3>) -> Option<Light> {
    let position = position?;
    if let Some(enabled) = instance.property_any(&["Enabled", "enabled"]).and_then(Value::as_bool) {
        if !enabled {
            return None;
        }
    }
    let brightness = instance
        .property_any(&["Brightness", "brightness"])
        .and_then(Value::as_f32)
        .unwrap_or(1.0)
        .clamp(0.0, 100.0);
    if brightness <= 0.0 {
        return None;
    }
    let default_range = if instance.is_a("SpotLight") { DEFAULT_SPOT_RANGE } else { DEFAULT_RANGE };
    let range = instance
        .property_any(&["Range", "range"])
        .and_then(Value::as_f32)
        .unwrap_or(default_range)
        .clamp(0.1, 1000.0);
    let color = instance
        .property_any(&["Color", "color"])
        .and_then(Value::as_color3)
        .unwrap_or_else(|| Color3::from_rgb(255, 255, 255));
    Some(Light { position, color, brightness, range })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustblox_core::CFrame;

    fn lamp(position: Vector3) -> Instance {
        Instance::new("Part", "Bulb").with_property("CFrame", CFrame::from_position(position))
    }

    #[test]
    fn a_light_hangs_at_the_centre_of_its_part() {
        let bulb = lamp(Vector3::new(4.0, 6.0, 8.0)).with_child(
            Instance::with_class("PointLight")
                .with_property("Brightness", 3.0_f32)
                .with_property("Range", 30.0_f32)
                .with_property("Color", Color3::from_rgb(255, 200, 120)),
        );
        let tree = Instance::with_class("Workspace").with_child(bulb);
        let lights = collect(&tree);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].position, Vector3::new(4.0, 6.0, 8.0));
        assert!((lights[0].brightness - 3.0).abs() < 1e-6);
        assert!((lights[0].range - 30.0).abs() < 1e-6);
        assert_eq!(lights[0].color, Color3::from_rgb(255, 200, 120));
    }

    #[test]
    fn a_switched_off_light_is_not_a_light() {
        let off = lamp(Vector3::ZERO).with_child(
            Instance::with_class("PointLight").with_property("Enabled", false),
        );
        let dim = lamp(Vector3::new(0.0, 0.0, 4.0)).with_child(
            Instance::with_class("PointLight").with_property("Brightness", 0.0_f32),
        );
        let tree = Instance::with_class("Workspace").with_child(off).with_child(dim);
        assert!(collect(&tree).is_empty());
    }

    #[test]
    fn the_defaults_are_robloxs_own() {
        let point = lamp(Vector3::ZERO).with_child(Instance::with_class("PointLight"));
        let spot = lamp(Vector3::ZERO).with_child(Instance::with_class("SpotLight"));
        let tree = Instance::with_class("Workspace").with_child(point).with_child(spot);
        let lights = collect(&tree);
        assert_eq!(lights.len(), 2);
        assert!((lights[0].range - DEFAULT_RANGE).abs() < 1e-6);
        assert!((lights[0].brightness - 1.0).abs() < 1e-6);
        assert_eq!(lights[0].color, Color3::from_rgb(255, 255, 255));
        assert!((lights[1].range - DEFAULT_SPOT_RANGE).abs() < 1e-6, "a spot reaches further");
    }

    #[test]
    fn a_light_outside_a_part_has_nowhere_to_stand() {
        let floating = Instance::with_class("PointLight");
        let tree = Instance::with_class("Workspace").with_child(floating);
        assert!(collect(&tree).is_empty());
    }

    #[test]
    fn influence_falls_off_with_distance_and_with_the_angle() {
        let light = Light {
            position: Vector3::ZERO,
            color: Color3::from_rgb(255, 255, 255),
            brightness: 1.0,
            range: 10.0,
        };
        assert!(light.influence(0.0, 1.0) > light.influence(5.0, 1.0));
        assert!(light.influence(5.0, 1.0) > light.influence(9.9, 1.0));
        assert_eq!(light.influence(10.0, 1.0), 0.0, "nothing beyond the range");
        assert_eq!(light.influence(100.0, 1.0), 0.0);
        // A surface turned away is dimmer but not black; one turned completely away is dark.
        let dim = light.influence(2.0, -0.5);
        assert!(dim > 0.0 && dim < light.influence(2.0, 1.0));
        assert_eq!(light.influence(2.0, -1.0), 0.0, "the back of a lamp is black");
    }
}
