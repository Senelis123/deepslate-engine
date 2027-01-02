//! Entities: the model, the registry, the tick, the physics, the damage and the save file.
//!
//! This crate owns everything about an entity that is not the world it stands in and not the packet that
//! describes it. It is written against the architecture document, section 4.3, and the two claims that
//! section makes are the ones this crate has to earn:
//!
//! 1. **A stale handle is an error, not a use-after-free.** Entities live in a generational arena; an id
//!    carries the generation it was issued in, and an id from a previous life resolves to `None`.
//! 2. **The hot pass reads only what it needs.** Position, velocity, size and the on-ground flag live in a
//!    struct-of-arrays block, because collision, tracking and movement read exactly those for every entity
//!    every tick. AI state, health and everything else is per entity, because it is read for a few at a time.
//!
//! Nothing here guesses at the game's numbers. The registry is loaded from a dump of the game's own
//! `EntityType` registry and attribute suppliers (see `tools/entity/EntityProbe.java` and
//! `scripts/fetch-entity-data.sh`), and the movement constants are the ones measured against a running
//! server, with the measurement recorded in `ENTITIES.md`. A number that has no measurement beside it is
//! marked as assumed where it is defined.
//!
//! # Example
//!
//! ```
//! use ds_entity::{EntityRegistry, EntityStore, Vec3};
//!
//! let registry = EntityRegistry::parse(
//!     "category\tmonster\tmax_per_chunk=70\tno_despawn_distance=32\tdespawn_distance=128\tis_friendly=false\tis_persistent=false\n\
//!      entity\tminecraft:zombie\tid=0\tcategory=monster\twidth=0.6\theight=1.95\tfire_immune=false\tsummonable=true\tserializable=true\ttracking_range=8\tattributes=1\tminecraft:max_health=20.0",
//! )
//! .expect("the dump parses");
//! let mut store = EntityStore::new(registry);
//! let zombie = store.spawn_named("zombie", Vec3::new(0.5, 64.0, 0.5)).expect("zombie exists");
//! assert!(store.is_alive(zombie));
//! assert!(!store.on_ground(zombie));
//! ```

mod arena;
mod damage;
pub mod geometry;
mod persist;
pub mod physics;
mod registry;
mod store;
mod tick;
mod world;

pub use arena::{Arena, EntityId};
pub use damage::{
    DamageOutcome, DamageSource, DamageType, Health, after_armor, after_resistance, fall_damage,
};
pub use geometry::{Aabb, Vec3};
pub use persist::{EntitySaveError, SavedEntity, entity_from_nbt, entity_to_nbt};
pub use physics::{Body, MoveResult, Movement, PhysicsProfile, compute_modified_friction, travel};
pub use registry::{
    EntityKind, EntityRegistry, EntityType, EntityTypeName, MobCategory, RegistryError,
};
pub use store::{EntityState, EntityStore};
pub use tick::{HURT_TICKS, INVULNERABLE_TICKS, TickStats, apply_damage, launch, tick_store};
pub use world::{BlockWorld, FlatWorld, SolidBlocks};
