//! The game's text form for a block state: `minecraft:oak_log[axis=y]`.
//!
//! This is the form a command takes and a log line prints. Parsing it here rather than in each caller is
//! what makes "the state the user typed" and "the state the world holds" the same thing: both end up as
//! the same id, and a property the block does not have is an error rather than a silently ignored word.

use crate::error::StateError;
use crate::registry::BlockRegistry;
use crate::state::StateId;

/// Parse `minecraft:oak_log[axis=y]`, `oak_log`, or `minecraft:oak_log[axis=y,waterlogged=false]`.
pub fn parse_state(registry: &BlockRegistry, text: &str) -> Result<StateId, StateError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(StateError::Malformed {
            text: text.to_owned(),
            message: "empty".to_owned(),
        });
    }
    let (name, rest) = match trimmed.split_once('[') {
        Some((name, rest)) => (name.trim(), Some(rest)),
        None => (trimmed, None),
    };
    let mut properties: Vec<(String, String)> = Vec::new();
    if let Some(rest) = rest {
        let inner = rest
            .strip_suffix(']')
            .ok_or_else(|| StateError::Malformed {
                text: text.to_owned(),
                message: "no closing bracket".to_owned(),
            })?;
        for pair in inner.split(',') {
            let pair = pair.trim();
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').ok_or_else(|| StateError::Malformed {
                text: text.to_owned(),
                message: format!("{pair} is not key=value"),
            })?;
            properties.push((key.trim().to_owned(), value.trim().to_owned()));
        }
    }
    let borrowed: Vec<(&str, &str)> = properties
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    registry.id_of(name, &borrowed)
}

/// Write a state the way the game does: the name, then every property in name order.
pub fn format_state(registry: &BlockRegistry, id: StateId) -> Result<String, StateError> {
    let state = registry
        .state(id)
        .ok_or(StateError::UnknownState(id.raw()))?;
    let block = state.block();
    if block.properties().is_empty() {
        return Ok(block.name().to_owned());
    }
    let mut pairs: Vec<(&str, &str)> = state.values().collect();
    pairs.sort_unstable_by(|a, b| a.0.cmp(b.0));
    let body = pairs
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!("{}[{body}]", block.name()))
}
