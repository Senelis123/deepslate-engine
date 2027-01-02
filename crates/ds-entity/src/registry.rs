//! The entity type registry, loaded from a dump of the game's own registry.
//!
//! Everything a server needs to know about a kind of entity before it has one - how big it is, which spawn
//! category it belongs to, what its default attributes are - comes from the game itself, not from a table
//! typed out here. `tools/entity/EntityProbe.java` walks `BuiltInRegistries.ENTITY_TYPE` in a real jar and
//! writes one line per type; `scripts/fetch-entity-data.sh` runs it into `fixtures/vanilla-26.4.1/`. The
//! dump is the game's output, so like the other fixtures it is generated rather than committed.
//!
//! The registry is dense: an [`EntityKind`] is an index into the type list, and the list is in the game's
//! own registry order, so a kind's number is also the protocol id the network uses. Nothing here is a
//! `HashMap` keyed by a string on the hot path.

use std::collections::BTreeMap;
use std::path::Path;

/// An entity type's name, such as `minecraft:zombie`. Namespaced, because the game's are.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityTypeName(String);

impl EntityTypeName {
    /// A name from a string. A name without a namespace is given `minecraft`, the way the game reads one.
    #[must_use]
    pub fn new(name: &str) -> Self {
        if name.contains(':') {
            Self(name.to_string())
        } else {
            Self(format!("minecraft:{name}"))
        }
    }

    /// The name as the game writes it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EntityTypeName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A dense handle to a type in a registry: its index in the game's own registry order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityKind(u16);

impl EntityKind {
    /// The index, which is also the protocol id.
    #[must_use]
    pub const fn index(self) -> u16 {
        self.0
    }
}

/// One of the game's spawn categories, with the limits that decide how many mobs may exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobCategory {
    /// The category's name, as the game writes it (`monster`, `creature`, ...).
    pub name: String,
    /// How many of this category may spawn per chunk.
    pub max_per_chunk: i32,
    /// Distance at which a mob of this category is never despawned.
    pub no_despawn_distance: i32,
    /// Distance at which a mob of this category is despawned.
    pub despawn_distance: i32,
    /// Whether the category counts as friendly, which the spawner treats differently.
    pub friendly: bool,
    /// Whether mobs of this category persist once spawned.
    pub persistent: bool,
}

/// One entity type, as the game describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityType {
    pub name: EntityTypeName,
    /// The protocol id, which is the type's index in the game's registry.
    pub protocol_id: i32,
    /// The name of the spawn category this type belongs to.
    pub category: String,
    /// Width of the bounding box, in blocks.
    pub width: f32,
    /// Height of the bounding box, in blocks.
    pub height: f32,
    pub fire_immune: bool,
    pub summonable: bool,
    pub serializable: bool,
    pub tracking_range: i32,
    /// The default attribute values, by attribute name.
    pub attributes: BTreeMap<String, f64>,
}

impl EntityType {
    /// A default attribute's value, or `None` when this type does not have that attribute at all.
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<f64> {
        self.attributes.get(name).copied()
    }
}

/// What can go wrong loading a registry dump.
#[derive(Debug)]
pub enum RegistryError {
    /// The file could not be read.
    Io {
        path: String,
        source: std::io::Error,
    },
    /// A line was not the shape the probe writes.
    Malformed { line: usize, message: String },
    /// Two types shared a name or an id.
    Duplicate { line: usize, message: String },
    /// A type named a spawn category that was never described.
    UnknownCategory { line: usize, name: String },
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{path}: {source}"),
            Self::Malformed { line, message } | Self::Duplicate { line, message } => {
                write!(f, "line {line}: {message}")
            }
            Self::UnknownCategory { line, name } => {
                write!(f, "line {line}: no such spawn category {name}")
            }
        }
    }
}

impl std::error::Error for RegistryError {}

/// Every entity type the game has, in the game's own order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EntityRegistry {
    types: Vec<EntityType>,
    by_name: BTreeMap<String, EntityKind>,
    categories: BTreeMap<String, MobCategory>,
}

impl EntityRegistry {
    /// Load a dump written by `EntityProbe`.
    pub fn load(path: &Path) -> Result<Self, RegistryError> {
        let text = std::fs::read_to_string(path).map_err(|source| RegistryError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::parse(&text)
    }

    /// Parse a dump. Public so a test can hold a small one without a file.
    pub fn parse(text: &str) -> Result<Self, RegistryError> {
        let mut types: Vec<EntityType> = Vec::new();
        let mut by_name = BTreeMap::new();
        let mut categories = BTreeMap::new();
        // The probe writes types first, then attributes, then categories; the category check therefore has
        // to happen after every line has been read, not while reading.
        let mut pending: Vec<(usize, String)> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            if line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            match fields[0] {
                "entity" => {
                    let entity = parse_entity(number, &fields)?;
                    if by_name.contains_key(entity.name.as_str()) {
                        return Err(RegistryError::Duplicate {
                            line: number,
                            message: format!("{} appears twice", entity.name),
                        });
                    }
                    if types.len() >= usize::from(u16::MAX) {
                        return Err(RegistryError::Malformed {
                            line: number,
                            message: "more than 65535 entity types".to_string(),
                        });
                    }
                    let kind = EntityKind(
                        u16::try_from(types.len()).expect("checked against u16::MAX above"),
                    );
                    by_name.insert(entity.name.as_str().to_string(), kind);
                    pending.push((number, entity.category.clone()));
                    types.push(entity);
                }
                "category" => {
                    let category = parse_category(number, &fields)?;
                    categories.insert(category.name.clone(), category);
                }
                "attribute" => {}
                other => {
                    return Err(RegistryError::Malformed {
                        line: number,
                        message: format!("unknown record type {other}"),
                    });
                }
            }
        }
        for (line, name) in pending {
            if !categories.contains_key(&name) {
                return Err(RegistryError::UnknownCategory { line, name });
            }
        }
        if types.is_empty() {
            return Err(RegistryError::Malformed {
                line: 0,
                message: "no entity types".to_string(),
            });
        }
        Ok(Self {
            types,
            by_name,
            categories,
        })
    }

    /// How many types the game has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.types.len()
    }

    /// Whether the registry is empty, which only an unparsed one is.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    /// A type by kind.
    #[must_use]
    pub fn get(&self, kind: EntityKind) -> Option<&EntityType> {
        self.types.get(usize::from(kind.0))
    }

    /// A kind by name.
    #[must_use]
    pub fn kind(&self, name: &str) -> Option<EntityKind> {
        self.by_name.get(name).copied()
    }

    /// A kind by name, without the namespace ceremony: `zombie` and `minecraft:zombie` are the same type.
    #[must_use]
    pub fn kind_lenient(&self, name: &str) -> Option<EntityKind> {
        self.kind(EntityTypeName::new(name).as_str())
    }

    /// A spawn category by name.
    #[must_use]
    pub fn category(&self, name: &str) -> Option<&MobCategory> {
        self.categories.get(name)
    }

    /// The category an entity type belongs to.
    #[must_use]
    pub fn category_of(&self, kind: EntityKind) -> Option<&MobCategory> {
        self.categories.get(&self.get(kind)?.category)
    }

    /// Every type, in the game's registry order.
    #[must_use]
    pub fn types(&self) -> &[EntityType] {
        &self.types
    }

    /// A default attribute of a type, or `None` when the type does not have it.
    #[must_use]
    pub fn attribute(&self, kind: EntityKind, name: &str) -> Option<f64> {
        self.get(kind)?.attribute(name)
    }

    /// Maximum health, or `None` for a type that is not alive at all.
    #[must_use]
    pub fn max_health(&self, kind: EntityKind) -> Option<f64> {
        self.attribute(kind, "minecraft:max_health")
    }

    /// The gravity attribute, which is the downward acceleration in blocks per tick squared.
    #[must_use]
    pub fn gravity(&self, kind: EntityKind) -> Option<f64> {
        self.attribute(kind, "minecraft:gravity")
    }
}

fn field<'a>(line: usize, fields: &[&'a str], key: &str) -> Result<&'a str, RegistryError> {
    let prefix = format!("{key}=");
    fields
        .iter()
        .find_map(|f| f.strip_prefix(&prefix))
        .ok_or_else(|| RegistryError::Malformed {
            line,
            message: format!("no {key}"),
        })
}

fn number<T: std::str::FromStr>(
    line: usize,
    fields: &[&str],
    key: &str,
) -> Result<T, RegistryError> {
    let raw = field(line, fields, key)?;
    raw.parse::<T>().map_err(|_| RegistryError::Malformed {
        line,
        message: format!("{key} is not a number: {raw}"),
    })
}

fn flag(line: usize, fields: &[&str], key: &str) -> Result<bool, RegistryError> {
    match field(line, fields, key)? {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(RegistryError::Malformed {
            line,
            message: format!("{key} is not a boolean: {other}"),
        }),
    }
}

fn parse_entity(line: usize, fields: &[&str]) -> Result<EntityType, RegistryError> {
    let name = fields.get(1).ok_or_else(|| RegistryError::Malformed {
        line,
        message: "no name".to_string(),
    })?;
    let declared: usize = number(line, fields, "attributes")?;
    let mut attributes = BTreeMap::new();
    for f in fields {
        if let Some((key, value)) = f.split_once('=')
            && key.starts_with("minecraft:")
            && let Ok(value) = value.parse::<f64>()
        {
            attributes.insert(key.to_string(), value);
        }
    }
    if attributes.len() != declared {
        return Err(RegistryError::Malformed {
            line,
            message: format!(
                "{name} declares {declared} attributes and lists {}",
                attributes.len()
            ),
        });
    }
    Ok(EntityType {
        name: EntityTypeName::new(name),
        protocol_id: number(line, fields, "id")?,
        category: field(line, fields, "category")?.to_string(),
        width: number(line, fields, "width")?,
        height: number(line, fields, "height")?,
        fire_immune: flag(line, fields, "fire_immune")?,
        summonable: flag(line, fields, "summonable")?,
        serializable: flag(line, fields, "serializable")?,
        tracking_range: number(line, fields, "tracking_range")?,
        attributes,
    })
}

fn parse_category(line: usize, fields: &[&str]) -> Result<MobCategory, RegistryError> {
    let name = fields.get(1).ok_or_else(|| RegistryError::Malformed {
        line,
        message: "no category name".to_string(),
    })?;
    Ok(MobCategory {
        name: (*name).to_string(),
        max_per_chunk: number(line, fields, "max_per_chunk")?,
        no_despawn_distance: number(line, fields, "no_despawn_distance")?,
        despawn_distance: number(line, fields, "despawn_distance")?,
        friendly: flag(line, fields, "is_friendly")?,
        persistent: flag(line, fields, "is_persistent")?,
    })
}
