//! The item registry: every item the game has, and the components that decide how a stack behaves.
//!
//! The stack size is not a property of the item's code any more than it is a property of its name: in this
//! version it is a component, and the game writes every item's components out in its own report. So the
//! numbers here - 64 for most items, 16 for an ender pearl, 1 for a pickaxe, 84 items that take damage -
//! are read from the game rather than written down, and a version bump moves them.

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::ItemError;

/// An item's identity: its place in the item registry, which is the protocol's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(u16);

impl ItemId {
    /// The id with this raw number.
    #[must_use]
    pub const fn new(raw: u16) -> Self {
        Self(raw)
    }

    /// The number itself.
    #[must_use]
    pub const fn raw(self) -> u32 {
        self.0 as u32
    }
}

impl std::fmt::Display for ItemId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// What eating an item does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Food {
    /// Hunger points restored.
    pub nutrition: u32,
    /// Saturation restored, in saturation points.
    pub saturation: f32,
}

/// What an item does to a block it is used on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    /// How many rules the item has, one per block tag it treats specially.
    pub rules: usize,
    /// How much of the tool's durability one block costs, when the item says so.
    pub damage_per_block: Option<u32>,
}

/// One item.
#[derive(Debug, Clone)]
pub struct Item {
    name: String,
    protocol_id: i32,
    max_stack_size: u8,
    max_damage: Option<u32>,
    food: Option<Food>,
    tool: Option<Tool>,
    equippable: Option<String>,
    use_remainder: Option<String>,
}

impl Item {
    /// The item's name, namespaced.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The id the item registry uses for this item.
    #[must_use]
    pub fn protocol_id(&self) -> i32 {
        self.protocol_id
    }

    /// The most one stack of this item can hold.
    #[must_use]
    pub fn max_stack_size(&self) -> u8 {
        self.max_stack_size
    }

    /// Whether the item can be stacked at all.
    #[must_use]
    pub fn is_stackable(&self) -> bool {
        self.max_stack_size > 1
    }

    /// How much damage the item can take before it breaks, if it can.
    #[must_use]
    pub fn max_damage(&self) -> Option<u32> {
        self.max_damage
    }

    /// What eating it does, if it can be eaten.
    #[must_use]
    pub fn food(&self) -> Option<Food> {
        self.food
    }

    /// What it does to blocks, if it is a tool.
    #[must_use]
    pub fn tool(&self) -> Option<Tool> {
        self.tool
    }

    /// The slot it is worn in, if it can be equipped.
    #[must_use]
    pub fn equippable(&self) -> Option<&str> {
        self.equippable.as_deref()
    }

    /// What is left in the hand after using it, if anything.
    #[must_use]
    pub fn use_remainder(&self) -> Option<&str> {
        self.use_remainder.as_deref()
    }
}

/// Every item the game has, addressable by name or by id.
#[derive(Debug, Clone)]
pub struct ItemRegistry {
    items: Vec<Item>,
    by_name: BTreeMap<String, u16>,
}

impl ItemRegistry {
    /// Load `registries.json` and the `item-components` directory from a reports directory.
    pub fn load(dir: &Path) -> Result<Self, ItemError> {
        let path = dir.join("registries.json");
        let registries = std::fs::read_to_string(&path).map_err(|source| ItemError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let components_dir = dir.join("item-components");
        let mut components = BTreeMap::new();
        let entries = std::fs::read_dir(&components_dir).map_err(|source| ItemError::Io {
            path: components_dir.display().to_string(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| ItemError::Io {
                path: components_dir.display().to_string(),
                source,
            })?;
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                let stem = path
                    .file_stem()
                    .map_or_default(|stem| stem.to_string_lossy().into_owned());
                let text = std::fs::read_to_string(&path).map_err(|source| ItemError::Io {
                    path: path.display().to_string(),
                    source,
                })?;
                components.insert(stem, text);
            }
        }
        Self::from_reports(&registries, &components)
    }

    /// Build the registry from the registry report and one component document per item.
    ///
    /// The keys of `components` are item names without their namespace, which is how the game names the
    /// files it writes.
    pub fn from_reports(
        registries_json: &str,
        components: &BTreeMap<String, String>,
    ) -> Result<Self, ItemError> {
        let value: serde_json::Value =
            serde_json::from_str(registries_json).map_err(|error| ItemError::Json {
                path: "registries.json".to_owned(),
                message: error.to_string(),
            })?;
        let entries = value
            .get("minecraft:item")
            .and_then(|registry| registry.get("entries"))
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| ItemError::Shape {
                path: "registries.json".to_owned(),
                message: "no minecraft:item registry".to_owned(),
            })?;
        let mut items = Vec::with_capacity(entries.len());
        for (name, body) in entries {
            let protocol_id = body
                .get("protocol_id")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| ItemError::Shape {
                    path: "registries.json".to_owned(),
                    message: format!("{name} has no protocol_id"),
                })? as i32;
            let path = name.strip_prefix("minecraft:").unwrap_or(name);
            let document = components.get(path).ok_or_else(|| ItemError::Shape {
                path: "item-components".to_owned(),
                message: format!("no components for {name}"),
            })?;
            items.push(parse_item(name, protocol_id, document)?);
        }
        items.sort_by_key(|item| item.protocol_id);
        let mut by_name = BTreeMap::new();
        for (index, item) in items.iter().enumerate() {
            by_name.insert(item.name.clone(), index as u16);
        }
        Ok(Self { items, by_name })
    }

    /// How many items there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the registry is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// An item by name, with or without its namespace.
    #[must_use]
    pub fn item(&self, name: &str) -> Option<&Item> {
        self.by_name
            .get(&normalize(name))
            .map(|index| &self.items[usize::from(*index)])
    }

    /// An item by its id.
    #[must_use]
    pub fn item_by_id(&self, id: ItemId) -> Option<&Item> {
        self.items.get(id.0 as usize)
    }

    /// An item's id.
    #[must_use]
    pub fn id(&self, name: &str) -> Option<ItemId> {
        self.by_name
            .get(&normalize(name))
            .map(|index| ItemId::new(*index))
    }

    /// The items in registry order.
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.items.iter()
    }
}

/// Parse one item's component document.
fn parse_item(name: &str, protocol_id: i32, document: &str) -> Result<Item, ItemError> {
    let value: serde_json::Value =
        serde_json::from_str(document).map_err(|error| ItemError::Json {
            path: format!("item-components/{name}.json"),
            message: error.to_string(),
        })?;
    let components = value
        .get("components")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| ItemError::Shape {
            path: format!("item-components/{name}.json"),
            message: "no components".to_owned(),
        })?;
    let max_stack_size = components
        .get("minecraft:max_stack_size")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| ItemError::Shape {
            path: format!("item-components/{name}.json"),
            message: "no max_stack_size".to_owned(),
        })?;
    let max_damage = components
        .get("minecraft:max_damage")
        .and_then(serde_json::Value::as_u64)
        .map(|value| value as u32);
    let food = components
        .get("minecraft:food")
        .and_then(serde_json::Value::as_object)
        .map(|food| Food {
            nutrition: food
                .get("nutrition")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as u32,
            saturation: food
                .get("saturation")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0) as f32,
        });
    let tool = components
        .get("minecraft:tool")
        .and_then(serde_json::Value::as_object)
        .map(|tool| Tool {
            rules: tool
                .get("rules")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len),
            damage_per_block: tool
                .get("damage_per_block")
                .and_then(serde_json::Value::as_u64)
                .map(|value| value as u32),
        });
    let equippable = components
        .get("minecraft:equippable")
        .and_then(|equippable| equippable.get("slot"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let use_remainder = components
        .get("minecraft:use_remainder")
        .and_then(|remainder| remainder.get("id"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Ok(Item {
        name: name.to_owned(),
        protocol_id,
        max_stack_size: max_stack_size as u8,
        max_damage,
        food,
        tool,
        equippable,
        use_remainder,
    })
}

/// A name with a namespace, defaulting to `minecraft`.
fn normalize(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}
