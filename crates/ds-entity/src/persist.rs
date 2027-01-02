//! Saving and loading an entity as NBT, in the keys the game itself writes.
//!
//! A world is not ours alone: a save file written here has to be readable by the game and a chunk saved by
//! the game has to be readable here, so the key names and their types are the game's, not a design of ours.
//! The set below is the part of `Entity.saveWithoutId` this crate models; anything it does not model is
//! dropped on the floor rather than guessed at, and the round trip is tested both ways.

use std::collections::BTreeMap;

use ds_nbt::Tag;

use crate::geometry::Vec3;
use crate::registry::{EntityKind, EntityRegistry};

/// What can go wrong reading an entity out of NBT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntitySaveError {
    /// The tag was not a compound at all.
    NotCompound,
    /// A key the format requires was absent.
    Missing(&'static str),
    /// A key was present but held the wrong kind of tag.
    WrongType(&'static str),
    /// The `id` named a type this registry does not have.
    UnknownType(String),
    /// A list that must hold numbers did not.
    Malformed(&'static str),
}

impl std::fmt::Display for EntitySaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotCompound => f.write_str("the tag is not a compound"),
            Self::Missing(key) => write!(f, "no {key}"),
            Self::WrongType(key) => write!(f, "{key} holds the wrong kind of tag"),
            Self::UnknownType(name) => write!(f, "unknown entity type {name}"),
            Self::Malformed(key) => write!(f, "{key} is malformed"),
        }
    }
}

impl std::error::Error for EntitySaveError {}

/// An entity as it appears in a save file: everything that survives a restart.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedEntity {
    pub kind: EntityKind,
    /// The entity's position: the centre of its feet.
    pub feet: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Health, for a type that has it.
    pub health: Option<f32>,
    pub absorption: f32,
    pub fall_distance: f64,
    pub hurt_time: u16,
    pub fire_ticks: i32,
    pub air: i32,
    pub on_ground: bool,
    pub no_gravity: bool,
}

fn doubles(values: [f64; 3]) -> Tag {
    Tag::List(values.iter().map(|v| Tag::Double(*v)).collect())
}

fn read_triple(tag: &Tag, key: &'static str) -> Result<[f64; 3], EntitySaveError> {
    let Tag::List(items) = tag else {
        return Err(EntitySaveError::WrongType(key));
    };
    if items.len() < 3 {
        return Err(EntitySaveError::Malformed(key));
    }
    let mut out = [0.0; 3];
    for (slot, item) in out.iter_mut().zip(items.iter()) {
        *slot = match item {
            Tag::Double(v) => *v,
            Tag::Float(v) => f64::from(*v),
            _ => return Err(EntitySaveError::Malformed(key)),
        };
    }
    Ok(out)
}

/// Write an entity the way the game writes one: `id`, `Pos`, `Motion`, `Rotation` and the counters.
#[must_use]
pub fn entity_to_nbt(registry: &EntityRegistry, saved: &SavedEntity) -> Tag {
    let mut compound = BTreeMap::new();
    let name = registry.get(saved.kind).map_or_else(
        || "minecraft:pig".to_string(),
        |t| t.name.as_str().to_string(),
    );
    compound.insert("id".to_string(), Tag::String(name));
    compound.insert(
        "Pos".to_string(),
        doubles([saved.feet.x, saved.feet.y, saved.feet.z]),
    );
    compound.insert(
        "Motion".to_string(),
        doubles([saved.velocity.x, saved.velocity.y, saved.velocity.z]),
    );
    compound.insert(
        "Rotation".to_string(),
        Tag::List(vec![Tag::Float(saved.yaw), Tag::Float(saved.pitch)]),
    );
    compound.insert(
        "FallDistance".to_string(),
        Tag::Float(saved.fall_distance as f32),
    );
    compound.insert("HurtTime".to_string(), Tag::Short(saved.hurt_time as i16));
    compound.insert("Fire".to_string(), Tag::Short(saved.fire_ticks as i16));
    compound.insert("Air".to_string(), Tag::Short(saved.air as i16));
    compound.insert("OnGround".to_string(), Tag::Byte(i8::from(saved.on_ground)));
    compound.insert(
        "NoGravity".to_string(),
        Tag::Byte(i8::from(saved.no_gravity)),
    );
    if let Some(health) = saved.health {
        compound.insert("Health".to_string(), Tag::Float(health));
        compound.insert("AbsorptionAmount".to_string(), Tag::Float(saved.absorption));
    }
    Tag::Compound(compound)
}

/// Read an entity back out of a compound tag.
pub fn entity_from_nbt(
    registry: &EntityRegistry,
    tag: &Tag,
) -> Result<SavedEntity, EntitySaveError> {
    let Tag::Compound(compound) = tag else {
        return Err(EntitySaveError::NotCompound);
    };
    let id = match compound.get("id") {
        Some(Tag::String(name)) => name.clone(),
        Some(_) => return Err(EntitySaveError::WrongType("id")),
        None => return Err(EntitySaveError::Missing("id")),
    };
    let kind = registry
        .kind(&id)
        .ok_or_else(|| EntitySaveError::UnknownType(id.clone()))?;
    let position = read_triple(
        compound.get("Pos").ok_or(EntitySaveError::Missing("Pos"))?,
        "Pos",
    )?;
    let motion = match compound.get("Motion") {
        Some(tag) => read_triple(tag, "Motion")?,
        None => [0.0; 3],
    };
    let (yaw, pitch) = match compound.get("Rotation") {
        Some(Tag::List(items)) if items.len() >= 2 => {
            let yaw = match &items[0] {
                Tag::Float(v) => *v,
                _ => return Err(EntitySaveError::Malformed("Rotation")),
            };
            let pitch = match &items[1] {
                Tag::Float(v) => *v,
                _ => return Err(EntitySaveError::Malformed("Rotation")),
            };
            (yaw, pitch)
        }
        Some(_) => return Err(EntitySaveError::WrongType("Rotation")),
        None => (0.0, 0.0),
    };
    let float = |key: &'static str| -> Result<Option<f32>, EntitySaveError> {
        match compound.get(key) {
            Some(Tag::Float(v)) => Ok(Some(*v)),
            Some(_) => Err(EntitySaveError::WrongType(key)),
            None => Ok(None),
        }
    };
    let short = |key: &'static str| -> Result<Option<i16>, EntitySaveError> {
        match compound.get(key) {
            Some(Tag::Short(v)) => Ok(Some(*v)),
            Some(_) => Err(EntitySaveError::WrongType(key)),
            None => Ok(None),
        }
    };
    let boolean = |key: &'static str| -> bool { matches!(compound.get(key), Some(Tag::Byte(1))) };
    Ok(SavedEntity {
        kind,
        feet: Vec3::new(position[0], position[1], position[2]),
        velocity: Vec3::new(motion[0], motion[1], motion[2]),
        yaw,
        pitch,
        health: float("Health")?,
        absorption: float("AbsorptionAmount")?.unwrap_or(0.0),
        fall_distance: f64::from(float("FallDistance")?.unwrap_or(0.0)),
        hurt_time: short("HurtTime")?.unwrap_or(0).max(0) as u16,
        fire_ticks: i32::from(short("Fire")?.unwrap_or(0)),
        air: i32::from(short("Air")?.unwrap_or(300)),
        on_ground: boolean("OnGround"),
        no_gravity: boolean("NoGravity"),
    })
}
