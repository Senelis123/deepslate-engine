//! The entity tick: one pass over every entity, in an order that does not depend on anything but the store.
//!
//! The order inside one entity is the game's: movement first, then the timers, then the damage that follows
//! from having landed, then removal if health ran out. The order between entities is slot order, which is a
//! function of the arena's history, so two runs of the same world produce the same numbers.

use crate::arena::EntityId;
use crate::damage::{DamageSource, DamageType, fall_damage};
use crate::geometry::Vec3;
use crate::physics::{Body, Movement, PhysicsProfile, travel};
use crate::store::EntityStore;
use crate::world::BlockWorld;

/// What one tick did, counted rather than guessed at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TickStats {
    /// Entities the pass moved.
    pub ticked: usize,
    /// Entities that were in the air and came to rest this tick.
    pub landed: usize,
    /// Entities whose health reached zero.
    pub died: usize,
    /// Entities removed at the end of the tick.
    pub removed: usize,
    /// Damage from falling, in half-hearts, summed over the tick.
    pub fall_damage_tenths: u32,
}

/// The safe fall distance the game gives a type through its `safe_fall_distance` attribute.
const DEFAULT_SAFE_FALL_DISTANCE: f64 = 3.0;
/// How long the game makes an entity immune after a hit.
pub const INVULNERABLE_TICKS: u16 = 20;
/// How long the red flash lasts.
pub const HURT_TICKS: u16 = 10;

/// Tick every entity once. `movement` decides what each one is trying to do this tick; pass a function that
/// returns [`Movement::NONE`] for a world where nothing has AI yet.
pub fn tick_store(
    store: &mut EntityStore,
    world: &dyn BlockWorld,
    movement: &dyn Fn(EntityId) -> Movement,
) -> TickStats {
    let mut stats = TickStats::default();
    let ids = store.ids();
    for id in ids {
        let Some(entity) = store.state(id).cloned() else {
            continue;
        };
        if entity.removed {
            continue;
        }
        let (width, height) = store.size(id).expect("a live entity has a size");
        let position = store.position(id).expect("a live entity has a position");
        let velocity = store.velocity(id).expect("a live entity has a velocity");
        let profile = PhysicsProfile::from_registry(store.registry(), entity.kind);
        let body = Body {
            feet: position,
            velocity,
            width,
            height,
            on_ground: store.on_ground(id),
            no_gravity: entity.no_gravity,
        };
        let result = travel(&body, &movement(id), &profile, world);
        store.apply_move(
            id,
            result.feet,
            result.velocity,
            result.on_ground,
            result.horizontal_collision,
        );
        stats.ticked += 1;

        // The landing is computed before the counter is reset: the distance that matters is what the entity
        // had fallen when the ground stopped it, which is what the game's fall-distance accumulator means.
        let landed_from = if result.on_ground {
            entity.fall_distance + result.fallen
        } else {
            0.0
        };
        if let Some(state) = store.state_mut(id) {
            if result.on_ground {
                if state.fall_distance > 0.0 {
                    stats.landed += 1;
                }
                state.fall_distance = 0.0;
            } else {
                state.fall_distance += result.fallen;
            }
            state.hurt_time = state.hurt_time.saturating_sub(1);
            state.invulnerable_time = state.invulnerable_time.saturating_sub(1);
            state.fire_ticks = (state.fire_ticks - 1).max(0);
        }

        if result.on_ground && landed_from > DEFAULT_SAFE_FALL_DISTANCE {
            let damage = fall_damage(landed_from, DEFAULT_SAFE_FALL_DISTANCE, 1.0);
            if damage > 0.0 {
                stats.fall_damage_tenths += (damage * 10.0) as u32;
                apply_damage(
                    store,
                    id,
                    DamageSource::new(DamageType::Fall, damage),
                    &mut stats,
                );
            }
        }

        let dead = store.state(id).is_some_and(|entity| {
            entity
                .health
                .as_ref()
                .is_some_and(crate::damage::Health::is_dead)
        });
        if dead
            && let Some(entity) = store.state_mut(id)
            && !entity.removed
        {
            entity.removed = true;
            stats.died += 1;
        }
    }

    // Removal happens at the end of the pass, so an entity that died this tick was still ticked in it.
    let dead: Vec<EntityId> = store
        .ids()
        .into_iter()
        .filter(|id| store.state(*id).is_some_and(|state| state.removed))
        .collect();
    for id in dead {
        if store.despawn(id) {
            stats.removed += 1;
        }
    }
    stats
}

/// Apply a hit, respecting the immunity window the game gives after one.
pub fn apply_damage(
    store: &mut EntityStore,
    id: EntityId,
    source: DamageSource,
    stats: &mut TickStats,
) {
    let Some(entity) = store.state_mut(id) else {
        return;
    };
    if entity.invulnerable_time > 0 {
        return;
    }
    let Some(health) = entity.health.as_mut() else {
        return;
    };
    let outcome = health.apply(source);
    if outcome.applied > 0.0 || outcome.absorbed > 0.0 {
        entity.invulnerable_time = INVULNERABLE_TICKS;
        entity.hurt_time = HURT_TICKS;
    }
    if outcome.died && !entity.removed {
        entity.removed = true;
        stats.died += 1;
    }
}

/// Set an entity's velocity, which is how a spawn egg, a knockback or a plugin throws one.
pub fn launch(store: &mut EntityStore, id: EntityId, velocity: Vec3) {
    store.set_velocity(id, velocity);
}
