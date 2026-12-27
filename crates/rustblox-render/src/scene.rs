//! Turning an instance tree into triangles.
//!
//! Every `BasePart` is tessellated in its own local space and then placed in the world by its
//! `CFrame`; the shapes themselves live in [`crate::shapes`]. Real Roblox meshes (`MeshPart`,
//! `UnionOperation`, `SpecialMesh`) are still approximated by a box — their geometry lives in a
//! separate mesh asset and not in the place file, so a box keeps the scene readable instead of
//! empty. Everything else Studio would draw, it draws. The place's `Lighting` travels with the
//! scene as well, in [`Scene::lighting`], so a render can use the place's own sun.

use crate::lights::{self, Light};
use crate::lighting::Lighting;
use crate::shapes;
use rustblox_core::{Aabb, Color3, Instance, Vector3};

/// One triangle of the scene, in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// The three corners, in world space.
    pub vertices: [Vector3; 3],
    /// The albedo of the triangle, before shading and before any texture is multiplied in.
    pub color: Color3,
    /// Texture coordinates of the three corners, in tiles. Only sampled when the renderer is
    /// given a [`Texture`](crate::Texture).
    pub uv: [[f32; 2]; 3],
    /// How opaque the face is: `1.0` hides whatever is behind it, `0.5` lets half of it through.
    ///
    /// This is `Part.Transparency` turned around, plus the materials that are see-through whatever
    /// their transparency says (`Glass`, `ForceField`).
    pub opacity: f32,
    /// Whether the face emits its own light: `Neon` parts ignore the sun and the shade.
    pub glow: bool,
    /// The direction the face points, in world space and unit length.
    ///
    /// This is the shape's *true* normal, not the normal of the triangle: a ball carries the normal
    /// of the sphere at that spot, so the shading runs smoothly across its facets instead of giving
    /// every flat triangle its own shade. For a block the two are the same thing.
    pub normal: Vector3,
}

/// A flattened, renderable view of a place.
#[derive(Clone, Debug)]
pub struct Scene {
    /// All triangles, world space.
    pub faces: Vec<Face>,
    /// The bounding box of every triangle.
    pub bounds: Aabb,
    /// How many parts contributed geometry.
    pub part_count: usize,
    /// How many parts were invisible (`Transparency >= 1`) and therefore left out.
    pub hidden_count: usize,
    /// How many `BasePart`s had no `CFrame`/`size` and were skipped.
    pub skipped_count: usize,
    /// How many parts of each shape ended up in the scene, keyed by `Enum.PartType` name.
    pub shape_counts: Vec<(&'static str, usize)>,
    /// How many studs one texture tile spans (Roblox's `StudsPerTileU`/`StudsPerTileV`).
    pub studs_per_tile: f32,
    /// The place's own `Lighting`: where its sun is and what its sky looks like.
    pub lighting: Lighting,
    /// Every lamp in the place: street lights, lit signs, glowing eyes.
    pub lights: Vec<Light>,
}

/// How a part's material and transparency change the way it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// `1.0` for a solid part, lower for anything that lets the scene show through.
    pub opacity: f32,
    /// Whether the part emits its own light (`Neon`).
    pub glow: bool,
}

impl Look {
    /// A solid, sunlit part.
    pub const OPAQUE: Look = Look { opacity: 1.0, glow: false };

    /// Reads a material name and a `Transparency` into the two things the renderer understands.
    ///
    /// Most materials only change the colour and the texture a place uses, which the place file
    /// already stores; what is left is the difference between a wall and a window. `Glass` and
    /// `ForceField` are see-through whatever their `Transparency` says, and `Neon` is emissive.
    pub fn of(material: &str, transparency: f32) -> Look {
        let material = material.trim();
        let mut opacity = (1.0 - transparency.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        if material.eq_ignore_ascii_case("Glass") || material.eq_ignore_ascii_case("ForceField") {
            opacity = opacity.min(GLASS_OPACITY);
        }
        Look { opacity, glow: material.eq_ignore_ascii_case("Neon") }
    }
}

/// How much of the scene shows through a `Glass` part, which is drawn as a pane rather than a wall.
pub const GLASS_OPACITY: f32 = 0.35;

/// Fallback colour for parts without a `Color`/`BrickColor` (Studio's medium stone grey).
pub const DEFAULT_PART_COLOR: (u8, u8, u8) = (163, 162, 165);

impl Default for Scene {
    fn default() -> Self {
        Scene {
            faces: Vec::new(),
            bounds: Aabb::empty(),
            part_count: 0,
            hidden_count: 0,
            skipped_count: 0,
            shape_counts: Vec::new(),
            studs_per_tile: DEFAULT_STUDS_PER_TILE,
            lighting: Lighting::default(),
            lights: Vec::new(),
        }
    }
}

/// One texture tile covers one stud, which is Roblox's default for a `Texture`.
pub const DEFAULT_STUDS_PER_TILE: f32 = 1.0;

impl Scene {
    /// Builds a scene from an instance tree. The root itself may be a part (model files).
    pub fn from_instance(root: &Instance) -> Scene {
        Scene::from_instance_with(root, DEFAULT_STUDS_PER_TILE)
    }

    /// Builds a scene, choosing how many studs one texture tile spans.
    pub fn from_instance_with(root: &Instance, studs_per_tile: f32) -> Scene {
        let mut scene = Scene {
            bounds: Aabb::empty(),
            lighting: Lighting::from_instance(root),
            lights: lights::collect(root),
            studs_per_tile: if studs_per_tile > 0.0 {
                studs_per_tile
            } else {
                DEFAULT_STUDS_PER_TILE
            },
            ..Scene::default()
        };
        scene.add_instance(root);
        for descendant in root.descendants() {
            scene.add_instance(descendant);
        }
        scene
    }

    fn add_instance(&mut self, instance: &Instance) {
        if !instance.is_base_part() {
            return;
        }
        if instance.transparency() >= 1.0 {
            self.hidden_count += 1;
            return;
        }
        let cframe = match instance.cframe() {
            Some(cframe) => cframe,
            None => {
                self.skipped_count += 1;
                return;
            }
        };
        let size = match instance.size() {
            Some(size) => size,
            None => {
                self.skipped_count += 1;
                return;
            }
        };
        if size.x <= 0.0 || size.y <= 0.0 || size.z <= 0.0 {
            self.skipped_count += 1;
            return;
        }

        let color = match instance.color() {
            Some(color) => color,
            None => {
                let (r, g, b) = DEFAULT_PART_COLOR;
                Color3::from_rgb(r, g, b)
            }
        };

        // Materials and transparency: what the renderer needs to know about a wall and a window.
        let look = Look::of(instance.material().unwrap_or("Plastic"), instance.transparency());

        self.part_count += 1;
        let shape = instance.part_type();
        match self.shape_counts.iter_mut().find(|entry| entry.0 == shape.name()) {
            Some(entry) => entry.1 += 1,
            None => self.shape_counts.push((shape.name(), 1)),
        }
        for mut face in shapes::part_faces(shape, cframe, size, color, self.studs_per_tile) {
            face.opacity = look.opacity;
            face.glow = look.glow;
            for vertex in &face.vertices {
                self.bounds.expand_point(*vertex);
            }
            self.faces.push(face);
        }
    }

    /// How many lamps ended up in the scene.
    pub fn light_count(&self) -> usize {
        self.lights.len()
    }

    /// How many triangles the scene holds.
    pub fn triangle_count(&self) -> usize {
        self.faces.len()
    }

    /// Whether the scene has anything to draw.
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }
}

/// The twelve triangles of an axis-aligned box, placed by `cframe`.
///
/// Texture coordinates come out at one tile per stud; use
/// [`shapes::block_faces`](crate::shapes::block_faces) to choose a tile size.
pub fn box_faces(
    cframe: rustblox_core::CFrame,
    size: Vector3,
    color: Color3,
) -> Vec<Face> {
    shapes::block_faces(cframe, size, color, DEFAULT_STUDS_PER_TILE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustblox_core::CFrame;

    fn part(name: &str, position: Vector3, size: Vector3, color: Color3) -> Instance {
        Instance::new("Part", name)
            .with_property("CFrame", CFrame::from_position(position))
            .with_property("size", size)
            .with_property("Color3uint8", color)
    }

    #[test]
    fn a_single_part_becomes_twelve_triangles() {
        let tree = Instance::with_class("Workspace")
            .with_child(part("Block", Vector3::ZERO, Vector3::splat(4.0), Color3::from_rgb(255, 0, 0)));
        let scene = Scene::from_instance(&tree);
        assert_eq!(scene.part_count, 1);
        assert_eq!(scene.triangle_count(), 12);
        assert_eq!(scene.bounds.min, Vector3::splat(-2.0));
        assert_eq!(scene.bounds.max, Vector3::splat(2.0));
        assert_eq!(scene.faces[0].color, Color3::from_rgb(255, 0, 0));
    }

    #[test]
    fn cframe_places_the_geometry() {
        let tree = Instance::with_class("Workspace").with_child(part(
            "Block",
            Vector3::new(0.0, 10.0, 0.0),
            Vector3::splat(2.0),
            Color3::grey(0.5),
        ));
        let scene = Scene::from_instance(&tree);
        assert_eq!(scene.bounds.center(), Vector3::new(0.0, 10.0, 0.0));
    }

    #[test]
    fn invisible_and_broken_parts_are_counted_not_drawn() {
        let invisible = part("Ghost", Vector3::ZERO, Vector3::splat(2.0), Color3::grey(1.0))
            .with_property("Transparency", 1.0_f32);
        let no_size = Instance::new("Part", "Broken").with_property("CFrame", CFrame::identity());
        let tree = Instance::with_class("Workspace").with_child(invisible).with_child(no_size);
        let scene = Scene::from_instance(&tree);
        assert_eq!(scene.hidden_count, 1);
        assert_eq!(scene.skipped_count, 1);
        assert!(scene.is_empty());
    }

    #[test]
    fn shapes_come_out_of_the_shape_property() {
        let wedge = Instance::new("Part", "Ramp")
            .with_property("CFrame", CFrame::identity())
            .with_property("size", Vector3::splat(4.0))
            .with_property("shape", rustblox_core::Value::Enum("3".into()));
        let ball = Instance::new("Part", "Ball")
            .with_property("CFrame", CFrame::identity())
            .with_property("size", Vector3::splat(4.0))
            .with_property("shape", rustblox_core::Value::Enum("0".into()));
        let implied = Instance::new("WedgePart", "Implied")
            .with_property("CFrame", CFrame::identity())
            .with_property("size", Vector3::splat(4.0));
        let tree = Instance::with_class("Workspace")
            .with_child(wedge)
            .with_child(ball)
            .with_child(implied);
        let scene = Scene::from_instance(&tree);
        assert_eq!(scene.part_count, 3);
        let ball = shapes::ball_faces(CFrame::identity(), Vector3::splat(4.0), Color3::grey(1.0), 1.0).len();
        assert_eq!(scene.triangle_count(), 8 + ball + 8);
        assert_eq!(
            scene.shape_counts,
            vec![("Wedge", 2), ("Ball", 1)]
        );
        assert_eq!(
            rustblox_core::PartType::from_name("Wedge"),
            Some(rustblox_core::PartType::Wedge)
        );
    }

    #[test]
    fn glass_lets_the_scene_through_and_neon_is_its_own_light() {
        let glass = Instance::new("Part", "Window")
            .with_property("CFrame", CFrame::identity())
            .with_property("size", Vector3::splat(4.0))
            .with_property("Material", rustblox_core::Value::Enum("Glass".into()));
        let neon = Instance::new("Part", "Sign")
            .with_property("CFrame", CFrame::identity())
            .with_property("size", Vector3::splat(4.0))
            .with_property("Material", rustblox_core::Value::Enum("Neon".into()));
        let ghost = part("Ghost", Vector3::ZERO, Vector3::splat(4.0), Color3::grey(1.0))
            .with_property("Transparency", 0.5_f32);
        let wall = part("Wall", Vector3::ZERO, Vector3::splat(4.0), Color3::grey(1.0));
        let tree = Instance::with_class("Workspace")
            .with_child(glass)
            .with_child(neon)
            .with_child(ghost)
            .with_child(wall);
        let scene = Scene::from_instance(&tree);

        // Four blocks, twelve faces each, in tree order.
        assert_eq!(scene.triangle_count(), 4 * 12);
        let block = |index: usize| -> &[Face] { &scene.faces[index * 12..(index + 1) * 12] };
        assert!(
            block(0).iter().all(|face| face.opacity == GLASS_OPACITY),
            "a glass part is see-through"
        );
        assert!(block(1).iter().all(|face| face.glow), "a neon part is its own light");
        assert!(
            block(2).iter().all(|face| (face.opacity - 0.5).abs() < 1e-6 && !face.glow),
            "half transparency is half opacity"
        );
        assert!(
            block(3).iter().all(|face| face.opacity == 1.0 && !face.glow),
            "a plastic wall is solid and sunlit"
        );
    }

    #[test]
    fn a_lamp_in_a_part_ends_up_in_the_scene() {
        let bulb = part("Bulb", Vector3::new(0.0, 12.0, 0.0), Vector3::splat(1.0), Color3::grey(1.0))
            .with_child(
                Instance::with_class("PointLight")
                    .with_property("Brightness", 2.0_f32)
                    .with_property("Range", 24.0_f32),
            );
        let tree = Instance::with_class("Workspace").with_child(bulb);
        let scene = Scene::from_instance(&tree);
        assert_eq!(scene.light_count(), 1);
        assert_eq!(scene.lights[0].position, Vector3::new(0.0, 12.0, 0.0));
        assert!((scene.lights[0].range - 24.0).abs() < 1e-6);
        // A part without a lamp contributes nothing.
        let plain = Instance::with_class("Workspace")
            .with_child(part("Wall", Vector3::ZERO, Vector3::splat(4.0), Color3::grey(1.0)));
        assert_eq!(Scene::from_instance(&plain).light_count(), 0);
    }

    #[test]
    fn the_scene_carries_the_places_lighting() {
        let lighting = Instance::with_class("Lighting")
            .with_property("ClockTime", 2.0_f32)
            .with_property("FogEnd", 500.0_f32);
        let tree = Instance::with_class("DataModel")
            .with_child(Instance::with_class("Workspace"))
            .with_child(lighting);
        let scene = Scene::from_instance(&tree);
        assert!((scene.lighting.clock_time - 2.0).abs() < 1e-4);
        assert_eq!(scene.lighting.fog_density(), Some(3.0 / 500.0));
        assert!(scene.lighting.is_night(), "02:00 has no sun");
        // A place without a Lighting instance is Studio's default, not darkness.
        assert_eq!(Scene::default().lighting, Lighting::default());
    }

    #[test]
    fn rotation_moves_the_corners() {
        let rotated = Instance::new("Part", "Tilted")
            .with_property("CFrame", CFrame::angles(0.0, 0.0, rustblox_core::radians(45.0)))
            .with_property("size", Vector3::new(4.0, 2.0, 2.0));
        let tree = Instance::with_class("Workspace").with_child(rotated);
        let scene = Scene::from_instance(&tree);
        // A 4x2 box rotated by 45 degrees around Z is about 1.41 * 3 tall.
        let height = scene.bounds.max.y - scene.bounds.min.y;
        assert!((height - 4.2426).abs() < 0.01, "height was {}", height);
    }
}
