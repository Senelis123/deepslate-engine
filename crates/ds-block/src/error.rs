//! What can go wrong loading the block report, and what can go wrong naming a state.

use std::fmt;

/// A block report that cannot be turned into a registry.
#[derive(Debug)]
pub enum RegistryError {
    /// A file could not be read.
    Io {
        /// The file.
        path: String,
        /// Why it could not be read.
        source: std::io::Error,
    },
    /// A file was not JSON.
    Json {
        /// The file.
        path: String,
        /// The parser's message.
        message: String,
    },
    /// A file parsed but was not the report's shape.
    Shape {
        /// The file.
        path: String,
        /// What was wrong with it.
        message: String,
    },
    /// A block in the block report is not in the block registry, so it has no protocol id.
    Unregistered {
        /// The block.
        block: String,
    },
    /// A block's states are not the cartesian product its properties describe.
    States {
        /// The block.
        block: String,
        /// What did not add up.
        message: String,
    },
    /// A block does not have exactly one default state.
    Default {
        /// The block.
        block: String,
        /// How many it has.
        count: usize,
    },
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegistryError::Io { path, source } => write!(f, "{path}: {source}"),
            RegistryError::Json { path, message } | RegistryError::Shape { path, message } => {
                write!(f, "{path}: {message}")
            }
            RegistryError::Unregistered { block } => {
                write!(f, "{block} has no protocol id in the block registry")
            }
            RegistryError::States { block, message } => write!(f, "{block}: {message}"),
            RegistryError::Default { block, count } => {
                write!(f, "{block} has {count} default states, not one")
            }
        }
    }
}

impl std::error::Error for RegistryError {}

/// A state that cannot be named: an unknown block, property or value, or a text form that does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    /// There is no block with that name.
    UnknownBlock(String),
    /// There is no state with that id.
    UnknownState(u32),
    /// The block has no property with that name.
    UnknownProperty {
        /// The block.
        block: String,
        /// The property.
        property: String,
    },
    /// The property has no such value.
    UnknownValue {
        /// The block.
        block: String,
        /// The property.
        property: String,
        /// The value.
        value: String,
    },
    /// A property was named twice.
    DuplicateProperty {
        /// The property.
        property: String,
    },
    /// A text form that is not a block state.
    Malformed {
        /// What was being parsed.
        text: String,
        /// What was wrong with it.
        message: String,
    },
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StateError::UnknownBlock(name) => write!(f, "no block named {name}"),
            StateError::UnknownState(id) => write!(f, "no block state with id {id}"),
            StateError::UnknownProperty { block, property } => {
                write!(f, "{block} has no property {property}")
            }
            StateError::UnknownValue {
                block,
                property,
                value,
            } => write!(f, "{block}[{property}] has no value {value}"),
            StateError::DuplicateProperty { property } => {
                write!(f, "the property {property} was given twice")
            }
            StateError::Malformed { text, message } => write!(f, "{text}: {message}"),
        }
    }
}

impl std::error::Error for StateError {}
