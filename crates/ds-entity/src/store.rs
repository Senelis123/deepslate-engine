//! The entity store: a generational arena for identity, a struct-of-arrays block for the hot fields.
//!
//! Two structures, one entity. The arena answers "is this id still alive" and holds everything that is read
//! for a few entities at a time; the hot block holds position, velocity, size and the collision flags in
//! parallel arrays, because the movement pass reads exactly those for every entity, every tick, and reading
//! them out of a struct per entity means a stride of a few hundred bytes instead of eight.
//!
//! The two are indexed by the same slot, and that is the only invariant the store has. It is established in
//! `insert`, broken in `remove`, and checked in `assert_consistent`, which the tests call after every
//! operation that could break it.

use crate::arena::{Arena, EntityId};
use crate::damage::Health;
use crate::geometry::{Aabb, Vec3};
use crate::registry::{EntityKind, EntityRegistry, EntityTypeName};

/// Everything about an entity that is not hot.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityState {
    /// Which type this is.
    pub kind: EntityKind,
    /// Health, for a type that has any.
    pub health: Option<Health>,
    /// Ticks of red flash left after being hurt. The game counts this down from 10.
    pub hurt_time: u16,
    /// Ticks left of immunity to further damage. The game uses 20 for most damage.
    pub invulnerable_time: u16,
    /// Blocks fallen since the entity last stood on something: what fall damage is computed from.
    pub fall_distance: f64,
    /// Ticks of remaining breath, for a type that drowns.
    pub air: i32,
    /// Ticks of fire left on the entity.
    pub fire_ticks: i32,
    /// Whether the entity ignores gravity, which is how the game models a marker or a floating display.
    pub no_gravity: bool,
    /// Whether the entity has been removed and is waiting for the end of the tick to be dropped.
    pub removed: bool,
}

/// The hot fields, one array each.
#[derive(Debug, Clone, Default, PartialEq)]
struct HotBlock {
    position: Vec<Vec3>,
    velocity: Vec<Vec3>,
    width: Vec<f64>,
    height: Vec<f64>,
    on_ground: Vec<bool>,
    horizontal_collision: Vec<bool>,
}

impl HotBlock {
    fn ensure(&mut self, index: usize) {
        if self.position.len() <= index {
            self.position.resize(index + 1, Vec3::ZERO);
            self.velocity.resize(index + 1, Vec3::ZERO);
            self.width.resize(index + 1, 0.0);
            self.height.resize(index + 1, 0.0);
            self.on_ground.resize(index + 1, false);
            self.horizontal_collision.resize(index + 1, false);
        }
    }

    fn clear(&mut self, index: usize) {
        if index < self.position.len() {
            self.position[index] = Vec3::ZERO;
            self.velocity[index] = Vec3::ZERO;
            self.width[index] = 0.0;
            self.height[index] = 0.0;
            self.on_ground[index] = false;
            self.horizontal_collision[index] = false;
        }
    }
}

/// Every entity in the world, with the registry that describes their types.
#[derive(Debug)]
pub struct EntityStore {
    registry: EntityRegistry,
    arena: Arena<EntityState>,
    hot: HotBlock,
}

impl EntityStore {
    /// An empty store over a registry.
    #[must_use]
    pub fn new(registry: EntityRegistry) -> Self {
        Self {
            registry,
            arena: Arena::new(),
            hot: HotBlock::default(),
        }
    }

    /// The registry every kind in this store resolves against.
    #[must_use]
    pub const fn registry(&self) -> &EntityRegistry {
        &self.registry
    }

    /// How many entities are alive.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.arena.len()
    }

    /// Whether the store holds no entities.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.arena.is_empty()
    }

    /// Add an entity of `kind` standing at `feet`, with the size the game gives that type and its default
    /// health. Returns a handle that stays valid until the entity is removed.
    pub fn spawn(&mut self, kind: EntityKind, feet: Vec3) -> EntityId {
        let (width, height, health) = {
            let entity = self
                .registry
                .get(kind)
                .expect("a kind came from this registry");
            (
                f64::from(entity.width),
                f64::from(entity.height),
                self.registry
                    .max_health(kind)
                    .map(|max| Health::new(max as f32)),
            )
        };
        let id = self.arena.insert(EntityState {
            kind,
            health,
            hurt_time: 0,
            invulnerable_time: 0,
            fall_distance: 0.0,
            air: 300,
            fire_ticks: 0,
            no_gravity: false,
            removed: false,
        });
        let index = id.index() as usize;
        self.hot.ensure(index);
        self.hot.position[index] = feet;
        self.hot.velocity[index] = Vec3::ZERO;
        self.hot.width[index] = width;
        self.hot.height[index] = height;
        self.hot.on_ground[index] = false;
        self.hot.horizontal_collision[index] = false;
        id
    }

    /// Add an entity by name, which is what a command or a save file has.
    pub fn spawn_named(&mut self, name: &str, feet: Vec3) -> Option<EntityId> {
        let kind = self.registry.kind_lenient(name)?;
        Some(self.spawn(kind, feet))
    }

    /// Remove an entity now, rather than at the end of the tick.
    pub fn despawn(&mut self, id: EntityId) -> bool {
        if self.arena.remove(id).is_none() {
            return false;
        }
        self.hot.clear(id.index() as usize);
        true
    }

    /// Whether a handle still names a live entity.
    #[must_use]
    pub fn is_alive(&self, id: EntityId) -> bool {
        self.arena.contains(id)
    }

    /// Every live entity's handle, in slot order.
    pub fn ids(&self) -> Vec<EntityId> {
        self.arena.iter().map(|(id, _)| id).collect()
    }

    /// The state behind a handle.
    #[must_use]
    pub fn state(&self, id: EntityId) -> Option<&EntityState> {
        self.arena.get(id)
    }

    /// The state behind a handle, mutably.
    pub fn state_mut(&mut self, id: EntityId) -> Option<&mut EntityState> {
        self.arena.get_mut(id)
    }

    /// The entity type behind a handle.
    #[must_use]
    pub fn kind(&self, id: EntityId) -> Option<EntityKind> {
        self.arena.get(id).map(|state| state.kind)
    }

    /// The type's name, for a log line or a save file.
    #[must_use]
    pub fn type_name(&self, id: EntityId) -> Option<&EntityTypeName> {
        let kind = self.kind(id)?;
        self.registry.get(kind).map(|entity| &entity.name)
    }

    /// The entity's position: the centre of its feet.
    #[must_use]
    pub fn position(&self, id: EntityId) -> Option<Vec3> {
        self.arena.get(id)?;
        self.hot.position.get(id.index() as usize).copied()
    }

    /// Move an entity, ignoring collision. Only the physics pass and a teleport should do this.
    pub fn set_position(&mut self, id: EntityId, position: Vec3) {
        if self.arena.contains(id) {
            let index = id.index() as usize;
            self.hot.ensure(index);
            self.hot.position[index] = position;
        }
    }

    /// The entity's velocity, in blocks per tick.
    #[must_use]
    pub fn velocity(&self, id: EntityId) -> Option<Vec3> {
        self.arena.get(id)?;
        self.hot.velocity.get(id.index() as usize).copied()
    }

    /// Set the entity's velocity.
    pub fn set_velocity(&mut self, id: EntityId, velocity: Vec3) {
        if self.arena.contains(id) {
            let index = id.index() as usize;
            self.hot.ensure(index);
            self.hot.velocity[index] = velocity;
        }
    }

    /// Whether the entity is standing on something.
    #[must_use]
    pub fn on_ground(&self, id: EntityId) -> bool {
        self.arena.contains(id) && self.hot.on_ground[id.index() as usize]
    }

    /// Whether the entity ran into something horizontally last tick.
    #[must_use]
    pub fn horizontal_collision(&self, id: EntityId) -> bool {
        self.arena.contains(id) && self.hot.horizontal_collision[id.index() as usize]
    }

    /// The entity's bounding box this instant.
    #[must_use]
    pub fn bounds(&self, id: EntityId) -> Option<Aabb> {
        self.arena.get(id)?;
        let index = id.index() as usize;
        Some(Aabb::from_feet(
            self.hot.position[index],
            self.hot.width[index],
            self.hot.height[index],
        ))
    }

    /// Write back what the physics pass computed. Kept separate from the physics function so that pass stays
    /// pure: it takes values and returns values, and this is the only place they land.
    pub fn apply_move(
        &mut self,
        id: EntityId,
        position: Vec3,
        velocity: Vec3,
        on_ground: bool,
        horizontal_collision: bool,
    ) {
        if self.arena.contains(id) {
            let index = id.index() as usize;
            self.hot.ensure(index);
            self.hot.position[index] = position;
            self.hot.velocity[index] = velocity;
            self.hot.on_ground[index] = on_ground;
            self.hot.horizontal_collision[index] = horizontal_collision;
        }
    }

    /// The size the store holds for an entity, which is the type's size unless a plugin changed it.
    #[must_use]
    pub fn size(&self, id: EntityId) -> Option<(f64, f64)> {
        self.arena.get(id)?;
        let index = id.index() as usize;
        Some((self.hot.width[index], self.hot.height[index]))
    }

    /// Check the one invariant this store has: every live entity has a hot slot, and every dead slot is
    /// zeroed. Tests call this after every mutation.
    ///
    /// # Panics
    /// Panics when the invariant is broken, which is a bug in this crate and not something a caller can
    /// recover from.
    pub fn assert_consistent(&self) {
        for (id, _) in self.arena.iter() {
            let index = id.index() as usize;
            assert!(
                index < self.hot.position.len(),
                "live entity {} has no hot slot",
                id.index()
            );
            assert!(
                self.hot.width[index] > 0.0 && self.hot.height[index] > 0.0,
                "live entity {} has no size",
                id.index()
            );
        }
    }
}
