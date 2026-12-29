//! The vanilla data the engine has to match, read from the game's own reports.
//!
//! Every count in the tracker that says "there are 1311 blocks" comes from a file the game generated
//! about itself. This crate reads those files and exposes them as data the rest of the engine and the
//! tests can check against, so a claim like "we have all the blocks" is decided by a comparison rather
//! than by someone's memory of the wiki.
//!
//! The files are generated into `fixtures/vanilla-26.4.1/` by `scripts/fetch-vanilla-fixtures.sh` from the
//! official server jar (the recipe is in that directory's README). They are data about the game, not
//! code from it: names and numbers, no Mojang source.

use std::collections::BTreeMap;
use std::path::Path;

/// One entry in a registry: its name and the id the protocol uses for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub protocol_id: i32,
}

/// One block and how many states it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockEntry {
    pub name: String,
    pub states: usize,
    pub properties: Vec<String>,
}

/// The packet ids for one connection state and direction.
pub type PacketMap = BTreeMap<String, i32>;

/// Everything the engine has to match, loaded once.
#[derive(Debug, Clone)]
pub struct VanillaData {
    /// Registries by name, each sorted by protocol id.
    pub registries: BTreeMap<String, Vec<Entry>>,
    /// Blocks by name, sorted.
    pub blocks: Vec<BlockEntry>,
    /// The total number of block states in the game.
    pub total_block_states: usize,
    /// Packet ids: state -> direction -> packet name -> id.
    pub packets: BTreeMap<String, BTreeMap<String, PacketMap>>,
}

/// What can go wrong loading the data.
#[derive(Debug)]
pub enum VanillaError {
    /// A file could not be read.
    Io {
        path: String,
        source: std::io::Error,
    },
    /// A file was not the JSON we expect.
    Json { path: String, message: String },
    /// A file parsed but did not have the shape the report has.
    Shape { path: String, message: String },
}

impl std::fmt::Display for VanillaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VanillaError::Io { path, source } => write!(f, "{path}: {source}"),
            VanillaError::Json { path, message } | VanillaError::Shape { path, message } => {
                write!(f, "{path}: {message}")
            }
        }
    }
}

impl std::error::Error for VanillaError {}

fn read_json(path: &Path) -> Result<serde_json::Value, VanillaError> {
    let text = std::fs::read_to_string(path).map_err(|source| VanillaError::Io {
        path: path.display().to_string(),
        source,
    })?;
    serde_json::from_str(&text).map_err(|e| VanillaError::Json {
        path: path.display().to_string(),
        message: e.to_string(),
    })
}

impl VanillaData {
    /// Load the three reports from a directory.
    pub fn load(dir: &Path) -> Result<Self, VanillaError> {
        let registries = load_registries(&dir.join("registries.json"))?;
        let (blocks, total_block_states) = load_blocks(&dir.join("blocks-index.json"))?;
        let packets = load_packets(&dir.join("packets.json"))?;
        Ok(Self {
            registries,
            blocks,
            total_block_states,
            packets,
        })
    }

    /// A registry by name, for example `minecraft:block`.
    #[must_use]
    pub fn registry(&self, name: &str) -> Option<&[Entry]> {
        self.registries.get(name).map(Vec::as_slice)
    }

    /// How many entries a registry has.
    #[must_use]
    pub fn registry_len(&self, name: &str) -> usize {
        self.registries.get(name).map_or(0, Vec::len)
    }

    /// The protocol id of a named entry.
    #[must_use]
    pub fn protocol_id(&self, registry: &str, name: &str) -> Option<i32> {
        self.registry(registry)?
            .iter()
            .find(|entry| entry.name == name)
            .map(|e| e.protocol_id)
    }

    /// A block by name.
    #[must_use]
    pub fn block(&self, name: &str) -> Option<&BlockEntry> {
        self.blocks.iter().find(|block| block.name == name)
    }

    /// How many block states the game has in total.
    #[must_use]
    pub fn total_block_states(&self) -> usize {
        self.total_block_states
    }
}

fn load_registries(path: &Path) -> Result<BTreeMap<String, Vec<Entry>>, VanillaError> {
    let value = read_json(path)?;
    let object = value.as_object().ok_or_else(|| VanillaError::Shape {
        path: path.display().to_string(),
        message: "expected an object of registries".to_owned(),
    })?;
    let mut registries: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
    for (registry, body) in object {
        let entries = body
            .get("entries")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| VanillaError::Shape {
                path: path.display().to_string(),
                message: format!("registry {registry} has no entries"),
            })?;
        let mut list = Vec::with_capacity(entries.len());
        for (name, entry) in entries {
            let id = entry
                .get("protocol_id")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| VanillaError::Shape {
                    path: path.display().to_string(),
                    message: format!("{registry}/{name} has no protocol_id"),
                })?;
            list.push(Entry {
                name: name.clone(),
                protocol_id: id as i32,
            });
        }
        list.sort_by_key(|entry| entry.protocol_id);
        registries.insert(registry.clone(), list);
    }
    Ok(registries)
}

fn load_blocks(path: &Path) -> Result<(Vec<BlockEntry>, usize), VanillaError> {
    let value = read_json(path)?;
    let total = value
        .get("total_states")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| VanillaError::Shape {
            path: path.display().to_string(),
            message: "no total_states".to_owned(),
        })? as usize;
    let object = value
        .get("blocks")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| VanillaError::Shape {
            path: path.display().to_string(),
            message: "no blocks object".to_owned(),
        })?;
    let mut blocks = Vec::with_capacity(object.len());
    for (name, body) in object {
        let states = body
            .get("states")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize;
        let properties: Vec<String> =
            match body.get("properties").and_then(serde_json::Value::as_array) {
                Some(list) => list
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                None => Vec::new(),
            };
        blocks.push(BlockEntry {
            name: name.clone(),
            states,
            properties,
        });
    }
    blocks.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((blocks, total))
}

fn load_packets(
    path: &Path,
) -> Result<BTreeMap<String, BTreeMap<String, PacketMap>>, VanillaError> {
    let value = read_json(path)?;
    let states = value.as_object().ok_or_else(|| VanillaError::Shape {
        path: path.display().to_string(),
        message: "expected an object of states".to_owned(),
    })?;
    let mut packets: BTreeMap<String, BTreeMap<String, PacketMap>> = BTreeMap::new();
    for (state, directions) in states {
        let mut by_direction = BTreeMap::new();
        if let Some(dirs) = directions.as_object() {
            for (direction, list) in dirs {
                let mut map = PacketMap::new();
                if let Some(entries) = list.as_object() {
                    for (packet, body) in entries {
                        if let Some(id) =
                            body.get("protocol_id").and_then(serde_json::Value::as_i64)
                        {
                            map.insert(packet.clone(), id as i32);
                        }
                    }
                }
                by_direction.insert(direction.clone(), map);
            }
        }
        packets.insert(state.clone(), by_direction);
    }
    Ok(packets)
}
