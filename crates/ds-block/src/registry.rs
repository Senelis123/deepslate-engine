//! The block registry: every block, every state it has, and the id that names one.
//!
//! The game's own report is the source. `blocks.json` lists each block's properties and every state it
//! has, with the id the protocol uses; `registries.json` gives the block's protocol id. This crate reads
//! both and checks them against each other rather than trusting them: a block whose state list is not the
//! cartesian product of its properties, a block with two default states, a block with no protocol id, or a
//! state id that does not follow the numbering are all refused at load, because every one of them would
//! otherwise become a silent off-by-one in a palette somewhere.

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::{RegistryError, StateError};
use crate::property::Property;
use crate::state::{StateId, StateView};

/// One block: its name, its protocol id, its properties, and the states it owns.
#[derive(Debug, Clone)]
pub struct Block {
    name: String,
    protocol_id: i32,
    properties: Vec<Property>,
    first_state: u32,
    state_count: u32,
    default_state: u32,
    values_offset: u32,
}

impl Block {
    /// The block's name, namespaced, for example `minecraft:oak_log`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The id the block registry uses for this block.
    #[must_use]
    pub fn protocol_id(&self) -> i32 {
        self.protocol_id
    }

    /// The block's properties, in the order the state numbering uses.
    #[must_use]
    pub fn properties(&self) -> &[Property] {
        &self.properties
    }

    /// One property by name.
    #[must_use]
    pub fn property(&self, name: &str) -> Option<&Property> {
        self.property_index(name)
            .map(|index| &self.properties[index])
    }

    /// Where a property sits in the numbering, or `None` if the block has no such property.
    #[must_use]
    pub fn property_index(&self, name: &str) -> Option<usize> {
        self.properties
            .iter()
            .position(|property| property.name() == name)
    }

    /// The first state id the block owns. Its states are contiguous from here.
    #[must_use]
    pub fn first_state(&self) -> StateId {
        StateId::new(self.first_state)
    }

    /// How many states the block has.
    #[must_use]
    pub fn state_count(&self) -> u32 {
        self.state_count
    }

    /// Every state the block owns, in id order.
    pub fn states(&self) -> impl Iterator<Item = StateId> + '_ {
        (self.first_state..self.first_state + self.state_count).map(StateId::new)
    }

    /// The state the game starts a fresh block at.
    #[must_use]
    pub fn default_state(&self) -> StateId {
        StateId::new(self.default_state)
    }

    /// Whether a state of this block is its default.
    #[must_use]
    pub fn is_default(&self, id: StateId) -> bool {
        id == self.default_state()
    }

    /// The state's index within the block, which is also the value it has in a palette that stores the
    /// block's states locally.
    #[must_use]
    pub fn index_of_state(&self, id: StateId) -> Option<u32> {
        let offset = id.raw().checked_sub(self.first_state)?;
        (offset < self.state_count).then_some(offset)
    }
}

/// Every block the game has, with every state, addressable by name or by state id.
#[derive(Debug, Clone)]
pub struct BlockRegistry {
    blocks: Vec<Block>,
    by_name: BTreeMap<String, u16>,
    values: Vec<u8>,
    state_block: Vec<u16>,
}

impl BlockRegistry {
    /// Load `blocks.json` and `registries.json` from a reports directory.
    pub fn load(dir: &Path) -> Result<Self, RegistryError> {
        let blocks = read(dir, "blocks.json")?;
        let registries = read(dir, "registries.json")?;
        Self::from_reports(&blocks, &registries)
    }

    /// Build the registry from the two reports' text.
    pub fn from_reports(blocks_json: &str, registries_json: &str) -> Result<Self, RegistryError> {
        let protocol_ids = block_protocol_ids(registries_json)?;
        let report: serde_json::Value =
            serde_json::from_str(blocks_json).map_err(|error| RegistryError::Json {
                path: "blocks.json".to_owned(),
                message: error.to_string(),
            })?;
        let object = report.as_object().ok_or_else(|| RegistryError::Shape {
            path: "blocks.json".to_owned(),
            message: "expected an object of blocks".to_owned(),
        })?;
        let mut parsed = Vec::with_capacity(object.len());
        for (name, body) in object {
            parsed.push(parse_block(name, body)?);
        }
        parsed.sort_by_key(|block| block.first_state);
        // The state ids must tile the whole space from zero with no gap and no overlap, or a palette
        // written from one block's numbering reads back as another block.
        let mut next = 0u32;
        for block in &parsed {
            if block.first_state != next {
                return Err(RegistryError::States {
                    block: block.name.clone(),
                    message: format!(
                        "its first state is {} but the states before it end at {next}",
                        block.first_state
                    ),
                });
            }
            next += block.state_count;
        }
        let state_total = next;
        let mut values =
            Vec::with_capacity(parsed.iter().map(|block| block.values.len()).sum::<usize>());
        let mut state_block = Vec::with_capacity(state_total as usize);
        for (index, block) in parsed.iter_mut().enumerate() {
            block.values_offset = values.len() as u32;
            values.extend_from_slice(&block.values);
            state_block.extend(std::iter::repeat_n(
                index as u16,
                block.state_count as usize,
            ));
        }
        let mut blocks: Vec<Block> = parsed
            .into_iter()
            .map(|block| Block {
                protocol_id: protocol_ids.get(&block.name).copied().unwrap_or(-1),
                name: block.name,
                properties: block.properties,
                first_state: block.first_state,
                state_count: block.state_count,
                default_state: block.default_state,
                values_offset: block.values_offset,
            })
            .collect();
        for block in &blocks {
            if block.protocol_id < 0 {
                return Err(RegistryError::Unregistered {
                    block: block.name.clone(),
                });
            }
        }
        blocks.sort_by_key(|block| block.protocol_id);
        let mut by_name = BTreeMap::new();
        for (index, block) in blocks.iter().enumerate() {
            by_name.insert(block.name.clone(), index as u16);
        }
        Ok(Self {
            blocks,
            by_name,
            values,
            state_block,
        })
    }

    /// How many blocks there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Whether the registry is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// How many block states there are in total.
    #[must_use]
    pub fn state_count(&self) -> usize {
        self.state_block.len()
    }

    /// A block by name, with or without its namespace.
    #[must_use]
    pub fn block(&self, name: &str) -> Option<&Block> {
        self.by_name
            .get(&normalize(name))
            .map(|index| &self.blocks[usize::from(*index)])
    }

    /// A block by its place in the block registry.
    #[must_use]
    pub fn block_at(&self, index: u16) -> Option<&Block> {
        self.blocks.get(usize::from(index))
    }

    /// A block by the protocol id it is registered under.
    #[must_use]
    pub fn block_by_protocol_id(&self, id: i32) -> Option<&Block> {
        usize::try_from(id)
            .ok()
            .and_then(|index| self.blocks.get(index))
    }

    /// The blocks in registry order.
    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.blocks.iter()
    }

    /// One state, or `None` if the id is past the end of the state space.
    #[must_use]
    pub fn state(&self, id: StateId) -> Option<StateView<'_>> {
        (id.raw() < self.state_block.len() as u32).then(|| StateView::new(self, id))
    }

    /// The block a state belongs to.
    #[must_use]
    pub fn block_of_state(&self, id: StateId) -> &Block {
        &self.blocks[usize::from(self.state_block[id.raw() as usize])]
    }

    /// A block's default state.
    #[must_use]
    pub fn default_state(&self, name: &str) -> Option<StateId> {
        self.block(name).map(Block::default_state)
    }

    /// The state a name and some of its properties describe, with the rest taken from the block's
    /// default state.
    pub fn id_of(&self, name: &str, properties: &[(&str, &str)]) -> Result<StateId, StateError> {
        let block = self
            .block(name)
            .ok_or_else(|| StateError::UnknownBlock(name.to_owned()))?;
        let mut indices: Vec<u8> = self.values_of(block.default_state()).to_vec();
        let mut given = vec![false; block.properties().len()];
        for (key, value) in properties {
            let index = block
                .property_index(key)
                .ok_or_else(|| StateError::UnknownProperty {
                    block: block.name().to_owned(),
                    property: (*key).to_owned(),
                })?;
            if given[index] {
                return Err(StateError::DuplicateProperty {
                    property: (*key).to_owned(),
                });
            }
            given[index] = true;
            indices[index] = block.properties()[index].index_of(value).ok_or_else(|| {
                StateError::UnknownValue {
                    block: block.name().to_owned(),
                    property: (*key).to_owned(),
                    value: (*value).to_owned(),
                }
            })?;
        }
        let offset = offset_of(block, &indices);
        Ok(StateId::new(block.first_state().raw() + offset))
    }

    /// Parse the game's text form, `minecraft:oak_log[axis=y]`, or a bare block name.
    pub fn parse_state(&self, text: &str) -> Result<StateId, StateError> {
        crate::text::parse_state(self, text)
    }

    /// Write a state in the game's text form.
    pub fn format_state(&self, id: StateId) -> Result<String, StateError> {
        crate::text::format_state(self, id)
    }

    /// The values of a state, as indices into its block's properties.
    pub(crate) fn values_of(&self, id: StateId) -> &[u8] {
        let block = self.block_of_state(id);
        let width = block.properties().len();
        if width == 0 {
            return &[];
        }
        let offset =
            block.values_offset as usize + block.index_of_state(id).unwrap_or(0) as usize * width;
        &self.values[offset..offset + width]
    }
}

/// A block as it is parsed, before the state space is assembled.
#[derive(Debug)]
struct ParsedBlock {
    name: String,
    properties: Vec<Property>,
    first_state: u32,
    state_count: u32,
    default_state: u32,
    values_offset: u32,
    values: Vec<u8>,
}

/// The protocol id of every block in the block registry.
fn block_protocol_ids(registries_json: &str) -> Result<BTreeMap<String, i32>, RegistryError> {
    let value: serde_json::Value =
        serde_json::from_str(registries_json).map_err(|error| RegistryError::Json {
            path: "registries.json".to_owned(),
            message: error.to_string(),
        })?;
    let entries = value
        .get("minecraft:block")
        .and_then(|registry| registry.get("entries"))
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| RegistryError::Shape {
            path: "registries.json".to_owned(),
            message: "no minecraft:block registry".to_owned(),
        })?;
    let mut ids = BTreeMap::new();
    for (name, body) in entries {
        let id = body
            .get("protocol_id")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(|| RegistryError::Shape {
                path: "registries.json".to_owned(),
                message: format!("{name} has no protocol_id"),
            })?;
        ids.insert(name.clone(), id as i32);
    }
    Ok(ids)
}

/// Parse one block's properties and states, checking that the two agree.
fn parse_block(name: &str, body: &serde_json::Value) -> Result<ParsedBlock, RegistryError> {
    let properties = parse_properties(name, body)?;
    let states = body
        .get("states")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| RegistryError::Shape {
            path: "blocks.json".to_owned(),
            message: format!("{name} has no states"),
        })?;
    let (values, first_state, default_state) = parse_states(name, states, &properties)?;
    Ok(ParsedBlock {
        name: name.to_owned(),
        properties,
        first_state,
        state_count: states.len() as u32,
        default_state,
        values_offset: 0,
        values,
    })
}

/// Parse a block's properties: each one's name and the values it allows, in report order.
fn parse_properties(name: &str, body: &serde_json::Value) -> Result<Vec<Property>, RegistryError> {
    let path = "blocks.json".to_owned();
    let mut properties = Vec::new();
    let Some(map) = body
        .get("properties")
        .and_then(serde_json::Value::as_object)
    else {
        return Ok(properties);
    };
    for (property_name, values) in map {
        let list = values.as_array().ok_or_else(|| RegistryError::Shape {
            path: path.clone(),
            message: format!("{name}[{property_name}] is not a list of values"),
        })?;
        let list: Vec<String> = list
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| RegistryError::Shape {
                        path: path.clone(),
                        message: format!(
                            "{name}[{property_name}] has a value that is not a string"
                        ),
                    })
            })
            .collect::<Result<_, _>>()?;
        properties.push(Property::new(property_name.clone(), list)?);
    }
    Ok(properties)
}

/// Parse a block's states, checking that they are the product of its properties and numbered the way
/// the properties say.
///
/// Returns the property value indices of every state in id order, the block's first state id, and its
/// default state id.
fn parse_states(
    name: &str,
    states: &[serde_json::Value],
    properties: &[Property],
) -> Result<(Vec<u8>, u32, u32), RegistryError> {
    let path = "blocks.json".to_owned();
    let expected: u32 = properties
        .iter()
        .map(|property| property.len() as u32)
        .product();
    if states.len() as u32 != expected {
        return Err(RegistryError::States {
            block: name.to_owned(),
            message: format!(
                "{} states, but its properties describe {expected}",
                states.len()
            ),
        });
    }
    let strides = strides(properties);
    let mut values = Vec::with_capacity(states.len() * properties.len());
    let mut first_state = None;
    let mut default_state = None;
    for (index, state) in states.iter().enumerate() {
        let id = state
            .get("id")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| RegistryError::Shape {
                path: path.clone(),
                message: format!("{name} has a state with no id"),
            })? as u32;
        match first_state {
            None => first_state = Some(id),
            Some(first) if id == first + index as u32 => {}
            Some(_) => {
                return Err(RegistryError::States {
                    block: name.to_owned(),
                    message: format!("state {index} has id {id}, which is not contiguous"),
                });
            }
        }
        if state
            .get("default")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            if default_state.is_some() {
                return Err(RegistryError::Default {
                    block: name.to_owned(),
                    count: 2,
                });
            }
            default_state = Some(id);
        }
        let offset = state_values(name, id, index, state, properties, &strides, &mut values)?;
        if offset != index as u32 {
            return Err(RegistryError::States {
                block: name.to_owned(),
                message: format!(
                    "state {index} has id {id} but the property numbering puts it at {offset}"
                ),
            });
        }
    }
    let first_state = first_state.ok_or_else(|| RegistryError::States {
        block: name.to_owned(),
        message: "no states".to_owned(),
    })?;
    let default_state = default_state.ok_or_else(|| RegistryError::Default {
        block: name.to_owned(),
        count: 0,
    })?;
    Ok((values, first_state, default_state))
}

/// Read one state's property values, and answer where the numbering puts it.
fn state_values(
    name: &str,
    id: u32,
    index: usize,
    state: &serde_json::Value,
    properties: &[Property],
    strides: &[u32],
    values: &mut Vec<u8>,
) -> Result<u32, RegistryError> {
    let state_properties = state
        .get("properties")
        .and_then(serde_json::Value::as_object);
    let mut offset = 0u32;
    for (position, property) in properties.iter().enumerate() {
        let value = state_properties
            .and_then(|map| map.get(property.name()))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| property.values().first().map_or("", String::as_str));
        let value_index = property
            .index_of(value)
            .ok_or_else(|| RegistryError::States {
                block: name.to_owned(),
                message: format!(
                    "state {id} at {index} has {}={value}, which the property does not allow",
                    property.name()
                ),
            })?;
        values.push(value_index);
        offset += u32::from(value_index) * strides[position];
    }
    Ok(offset)
}

/// How far a step along each property moves the state id: the last property moves it by one.
fn strides(properties: &[Property]) -> Vec<u32> {
    let mut strides = vec![1u32; properties.len()];
    for position in (0..properties.len().saturating_sub(1)).rev() {
        strides[position] = strides[position + 1] * properties[position + 1].len() as u32;
    }
    strides
}

/// The offset of a state inside its block, from its property value indices.
fn offset_of(block: &Block, indices: &[u8]) -> u32 {
    let strides = strides(block.properties());
    indices
        .iter()
        .zip(strides)
        .map(|(index, stride)| u32::from(*index) * stride)
        .sum()
}

/// A name with a namespace, defaulting to `minecraft`.
fn normalize(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

/// Read one report file.
fn read(dir: &Path, name: &str) -> Result<String, RegistryError> {
    let path = dir.join(name);
    std::fs::read_to_string(&path).map_err(|source| RegistryError::Io {
        path: path.display().to_string(),
        source,
    })
}
