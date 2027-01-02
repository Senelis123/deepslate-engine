//! Positions, boxes and the arithmetic the movement code needs.
//!
//! Positions are `f64` because the game's are: a world is 60 million blocks across, and `f32` cannot hold
//! a sub-block offset at the far end of it. An entity's position is the centre of its feet, which is what
//! the game stores and what `Aabb::from_feet` turns into a box.

use std::ops::{Add, Mul, Neg, Sub};

/// A point or a vector in world space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    /// The origin.
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    /// A vector from its three components.
    #[must_use]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// The dot product.
    #[must_use]
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// The length of the horizontal part, which is what movement speed limits use.
    #[must_use]
    pub fn horizontal_length(self) -> f64 {
        self.x.hypot(self.z)
    }

    /// The length of the whole vector.
    #[must_use]
    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// The horizontal part only, with `y` set to zero.
    #[must_use]
    pub fn horizontal(self) -> Self {
        Self::new(self.x, 0.0, self.z)
    }

    /// Whether every component is finite, which every position must be before it is written anywhere.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Add for Vec3 {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;

    fn mul(self, factor: f64) -> Self {
        Self::new(self.x * factor, self.y * factor, self.z * factor)
    }
}

impl Neg for Vec3 {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// An axis-aligned box, used for every entity's bounding box and for the blocks it can collide with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    /// A box from two opposite corners, with the components put in order.
    #[must_use]
    pub fn new(a: Vec3, b: Vec3) -> Self {
        Self {
            min: Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
            max: Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
        }
    }

    /// The box the game gives an entity standing at `feet`: `width` across in both horizontal axes and
    /// `height` up, centred on the position. This is `Entity.makeBoundingBox`, which is why the width is
    /// halved here and nowhere else.
    #[must_use]
    pub fn from_feet(feet: Vec3, width: f64, height: f64) -> Self {
        let half = width / 2.0;
        Self {
            min: Vec3::new(feet.x - half, feet.y, feet.z - half),
            max: Vec3::new(feet.x + half, feet.y + height, feet.z + half),
        }
    }

    /// A box around a single block.
    #[must_use]
    pub fn block(x: i32, y: i32, z: i32) -> Self {
        let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
        Self {
            min: Vec3::new(x, y, z),
            max: Vec3::new(x + 1.0, y + 1.0, z + 1.0),
        }
    }

    /// The box grown by `delta` in the direction it points, which is how the collision code finds every
    /// block a moving entity could touch this tick.
    #[must_use]
    pub fn expand_towards(self, delta: Vec3) -> Self {
        Self {
            min: Vec3::new(
                self.min.x + delta.x.min(0.0),
                self.min.y + delta.y.min(0.0),
                self.min.z + delta.z.min(0.0),
            ),
            max: Vec3::new(
                self.max.x + delta.x.max(0.0),
                self.max.y + delta.y.max(0.0),
                self.max.z + delta.z.max(0.0),
            ),
        }
    }

    /// The box moved by an offset.
    #[must_use]
    pub fn offset(self, delta: Vec3) -> Self {
        Self {
            min: self.min + delta,
            max: self.max + delta,
        }
    }

    /// Whether two boxes share any volume. Touching faces do not count, which is what the game's strict
    /// comparisons do and what keeps a box resting exactly on the ground out of the ground.
    #[must_use]
    pub fn intersects(self, other: Self) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
            && self.min.z < other.max.z
            && self.max.z > other.min.z
    }

    /// The centre of the box's horizontal extent, on its bottom face: the position an entity standing in it
    /// reports.
    #[must_use]
    pub fn feet(self) -> Vec3 {
        Vec3::new(
            self.min.x.midpoint(self.max.x),
            self.min.y,
            self.min.z.midpoint(self.max.z),
        )
    }
}
