//! Movement: the arithmetic the game does to an entity every tick, and the collision sweep under it.
//!
//! The shape of a tick is the game's, read from `LivingEntity.travelInAir` and `Entity.move` in the jar
//! rather than remembered:
//!
//! 1. friction is the block the entity stands on, or `1.0` in the air, modified by the entity's
//!    `friction_modifier` attribute through `computeModifiedFriction`;
//! 2. the player's (or the AI's) input becomes an acceleration, scaled by the friction-influenced speed;
//! 3. the movement is clipped against block boxes, one axis at a time, in the order Y, X, Z;
//! 4. gravity is subtracted from the vertical velocity after the move, not before;
//! 5. the horizontal velocity is multiplied by the air drag, and the vertical by `0.98`.
//!
//! Every constant below was read out of the jar's bytecode and is named after what the game calls it. The
//! composite drag (`0.91 * 0.98`) is the one number here that the game computes rather than stores, and it
//! is measured against a running server in `scripts/entity-oracle.sh`; `ENTITIES.md` records the result.

use crate::geometry::{Aabb, Vec3};
use crate::registry::{EntityKind, EntityRegistry};
use crate::world::BlockWorld;

/// The base horizontal drag the game applies in the air, before the `air_drag_modifier` attribute.
pub const BASE_AIR_DRAG: f64 = 0.91;
/// The second factor the game multiplies the horizontal velocity by, and the whole of the vertical drag.
pub const VERTICAL_AIR_DRAG: f64 = 0.98;
/// The friction of an ordinary block. A block that is not ordinary (ice) would report its own.
pub const BASE_BLOCK_FRICTION: f64 = 0.6;
/// The constant in `getFrictionInfluencedSpeed`, which turns friction into how fast an entity may walk.
pub const FRICTION_SPEED_FACTOR: f64 = 0.216_000_02;
/// The distance an entity may step up without jumping.
pub const STEP_HEIGHT: f64 = 0.6;

/// `LivingEntity.computeModifiedFriction`: a base value pulled towards `1.0` by the attribute, clamped.
///
/// The attribute defaults to `1.0`, which leaves the base untouched, so an entity with no modifiers moves
/// exactly as the game's constants say it should.
#[must_use]
pub fn compute_modified_friction(base: f64, modifier: f64) -> f64 {
    (1.0 - (1.0 - base) * modifier).clamp(0.0, 1.0)
}

/// The same function in `f32`, which is the width the game computes it in.
///
/// This is not pedantry: the game's drag factors are floats widened to doubles, and a trajectory compared
/// against a real server only agrees when the same rounding happens. The measured first-tick fall velocity,
/// `-0.0784000015258789`, is `-0.08 * (0.98 widened from float)`, and nothing else produces it.
#[must_use]
pub fn compute_modified_friction_f32(base: f32, modifier: f32) -> f32 {
    (1.0 - (1.0 - base) * modifier).clamp(0.0, 1.0)
}

/// `LivingEntity.getFrictionInfluencedSpeed`: how much of its movement speed an entity keeps on a surface
/// of this friction. Slippery blocks make an entity faster, which is why it is a division by the cube.
#[must_use]
pub fn friction_influenced_speed(speed: f64, friction: f64) -> f64 {
    speed * (FRICTION_SPEED_FACTOR / (friction * friction * friction))
}

/// What an entity is being asked to do this tick, in the game's own terms: forward and strafe in the range
/// -1 to 1, a yaw in degrees, and the two boolean inputs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Movement {
    pub forward: f64,
    pub strafe: f64,
    pub yaw_degrees: f32,
    pub jumping: bool,
    pub sprinting: bool,
}

impl Movement {
    /// Standing still and not jumping.
    pub const NONE: Self = Self {
        forward: 0.0,
        strafe: 0.0,
        yaw_degrees: 0.0,
        jumping: false,
        sprinting: false,
    };
}

/// The per-type numbers movement uses, taken from the registry's attributes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsProfile {
    /// Downward acceleration per tick, `minecraft:gravity`, `0.08` for most mobs.
    pub gravity: f64,
    /// Walking speed, `minecraft:movement_speed`, `0.1` for most mobs.
    pub movement_speed: f64,
    /// `minecraft:jump_strength`, `0.42` for most mobs.
    pub jump_power: f64,
    /// `minecraft:friction_modifier`, `1.0` unless something changed it.
    pub friction_modifier: f64,
    /// `minecraft:air_drag_modifier`, `1.0` unless something changed it.
    pub air_drag_modifier: f64,
    /// The friction of the block being stood on. The world reports one value for now; ice is a later step.
    pub block_friction: f64,
}

impl Default for PhysicsProfile {
    fn default() -> Self {
        Self {
            gravity: 0.08,
            movement_speed: 0.1,
            jump_power: 0.42,
            friction_modifier: 1.0,
            air_drag_modifier: 1.0,
            block_friction: BASE_BLOCK_FRICTION,
        }
    }
}

impl PhysicsProfile {
    /// The profile the game's own attribute suppliers give this type. A type without an attribute gets the
    /// game's default for it, which is what the supplier does too.
    #[must_use]
    pub fn from_registry(registry: &EntityRegistry, kind: EntityKind) -> Self {
        let defaults = Self::default();
        Self {
            gravity: registry
                .attribute(kind, "minecraft:gravity")
                .unwrap_or(defaults.gravity),
            movement_speed: registry
                .attribute(kind, "minecraft:movement_speed")
                .unwrap_or(defaults.movement_speed),
            jump_power: registry
                .attribute(kind, "minecraft:jump_strength")
                .unwrap_or(defaults.jump_power),
            friction_modifier: registry
                .attribute(kind, "minecraft:friction_modifier")
                .unwrap_or(defaults.friction_modifier),
            air_drag_modifier: registry
                .attribute(kind, "minecraft:air_drag_modifier")
                .unwrap_or(defaults.air_drag_modifier),
            block_friction: BASE_BLOCK_FRICTION,
        }
    }

    /// The horizontal drag factor this profile produces: the game's `0.91 * 0.98` with the attribute
    /// applied to both, computed in `f32` and widened, which is `0.891800045967102` for an unmodified entity.
    #[must_use]
    pub fn horizontal_drag(&self) -> f64 {
        let modifier = self.air_drag_modifier as f32;
        let horizontal = compute_modified_friction_f32(BASE_AIR_DRAG as f32, modifier);
        let vertical = compute_modified_friction_f32(VERTICAL_AIR_DRAG as f32, modifier);
        f64::from(horizontal * vertical)
    }

    /// The vertical drag factor this profile produces, in the width the game uses.
    #[must_use]
    pub fn vertical_drag(&self) -> f64 {
        f64::from(compute_modified_friction_f32(
            VERTICAL_AIR_DRAG as f32,
            self.air_drag_modifier as f32,
        ))
    }
}

/// The moving part of an entity: what the physics pass reads and writes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub feet: Vec3,
    pub velocity: Vec3,
    pub width: f64,
    pub height: f64,
    pub on_ground: bool,
    pub no_gravity: bool,
}

/// What came of moving one body one tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoveResult {
    pub feet: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub horizontal_collision: bool,
    /// How far the body fell this tick, for the fall-damage accumulator. Zero when it rose or stood still.
    pub fallen: f64,
}

/// `Entity.getInputVector`: turn input into an acceleration in the direction the entity faces.
#[must_use]
pub fn input_vector(movement: &Movement, speed: f64) -> Vec3 {
    let mut strafe = movement.strafe;
    let mut forward = movement.forward;
    let length_squared = strafe * strafe + forward * forward;
    if length_squared < 1.0e-7 {
        return Vec3::ZERO;
    }
    if length_squared > 1.0 {
        let length = length_squared.sqrt();
        strafe /= length;
        forward /= length;
    }
    let (strafe, forward) = (strafe * speed, forward * speed);
    let yaw = f64::from(movement.yaw_degrees) * std::f64::consts::PI / 180.0;
    let (sin, cos) = yaw.sin_cos();
    Vec3::new(
        strafe * cos - forward * sin,
        0.0,
        forward * cos + strafe * sin,
    )
}

/// Every solid block box a swept box could touch.
fn collision_boxes(world: &dyn BlockWorld, swept: Aabb) -> Vec<Aabb> {
    let mut boxes = Vec::new();
    let x0 = swept.min.x.floor() as i32;
    let x1 = swept.max.x.ceil() as i32;
    let y0 = swept.min.y.floor() as i32;
    let y1 = swept.max.y.ceil() as i32;
    let z0 = swept.min.z.floor() as i32;
    let z1 = swept.max.z.ceil() as i32;
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                if world.is_solid(x, y, z) {
                    boxes.push(Aabb::block(x, y, z));
                }
            }
        }
    }
    boxes
}

/// Clip a movement against block boxes, one axis at a time, in the game's order: Y, then X, then Z.
///
/// The comparison against the requested movement is exact on purpose: a clip either changed the value or it
/// did not, and a tolerance here would report a collision that never happened.
///
/// Returns the movement that actually happens, whether the body was stopped while moving down (which is
/// what "on ground" means), and whether it was stopped horizontally.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn collide(world: &dyn BlockWorld, bounds: Aabb, delta: Vec3) -> (Vec3, bool, bool) {
    let boxes = collision_boxes(world, bounds.expand_towards(delta));

    let mut dy = delta.y;
    for b in &boxes {
        if bounds.max.x > b.min.x
            && bounds.min.x < b.max.x
            && bounds.max.z > b.min.z
            && bounds.min.z < b.max.z
        {
            if dy > 0.0 && bounds.max.y <= b.min.y {
                dy = dy.min(b.min.y - bounds.max.y);
            } else if dy < 0.0 && bounds.min.y >= b.max.y {
                dy = dy.max(b.max.y - bounds.min.y);
            }
        }
    }
    let on_ground = delta.y < 0.0 && dy > delta.y;
    let after_y = bounds.offset(Vec3::new(0.0, dy, 0.0));

    let mut dx = delta.x;
    for b in &boxes {
        if after_y.max.y > b.min.y
            && after_y.min.y < b.max.y
            && after_y.max.z > b.min.z
            && after_y.min.z < b.max.z
        {
            if dx > 0.0 && after_y.max.x <= b.min.x {
                dx = dx.min(b.min.x - after_y.max.x);
            } else if dx < 0.0 && after_y.min.x >= b.max.x {
                dx = dx.max(b.max.x - after_y.min.x);
            }
        }
    }
    let after_x = after_y.offset(Vec3::new(dx, 0.0, 0.0));

    let mut dz = delta.z;
    for b in &boxes {
        if after_x.max.y > b.min.y
            && after_x.min.y < b.max.y
            && after_x.max.x > b.min.x
            && after_x.min.x < b.max.x
        {
            if dz > 0.0 && after_x.max.z <= b.min.z {
                dz = dz.min(b.min.z - after_x.max.z);
            } else if dz < 0.0 && after_x.min.z >= b.max.z {
                dz = dz.max(b.max.z - after_x.min.z);
            }
        }
    }

    let horizontal = dx != delta.x || dz != delta.z;
    (Vec3::new(dx, dy, dz), on_ground, horizontal)
}

/// One tick of movement for one body: the game's `travelInAir`, step for step.
#[must_use]
pub fn travel(
    body: &Body,
    movement: &Movement,
    profile: &PhysicsProfile,
    world: &dyn BlockWorld,
) -> MoveResult {
    let bounds = Aabb::from_feet(body.feet, body.width, body.height);
    let friction = if body.on_ground {
        compute_modified_friction(profile.block_friction, profile.friction_modifier)
    } else {
        1.0
    };
    let speed = friction_influenced_speed(profile.movement_speed, friction);
    let mut velocity = body.velocity + input_vector(movement, speed);
    if movement.jumping && body.on_ground {
        velocity.y = velocity.y.max(profile.jump_power);
    }

    let (moved, on_ground, horizontal_collision) = collide(world, bounds, velocity);
    let mut velocity = moved;
    if !body.no_gravity {
        velocity.y -= profile.gravity;
    }
    velocity.x *= profile.horizontal_drag();
    velocity.z *= profile.horizontal_drag();
    velocity.y *= profile.vertical_drag();

    let fallen = if moved.y < 0.0 { -moved.y } else { 0.0 };
    MoveResult {
        feet: body.feet + moved,
        velocity,
        on_ground,
        horizontal_collision,
        fallen,
    }
}
