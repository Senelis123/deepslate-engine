//! One block state: a name, and the properties that make it more than a name.
//!
//! Almost every block this generator places is a bare name - stone, deepslate, an ore - and for those the
//! property map is empty and costs nothing but the empty map itself. A few blocks are not: grass is `snowy` or
//! not, dripstone carries a tip direction and a thickness, a log has an axis. The comparison against the game
//! reads names always and properties only for the blocks a stage claims to model, so carrying the properties
//! here is what lets a stage model one without changing what every other block is compared by.

use std::collections::BTreeMap;

/// A block name and its properties, sorted by key.
#[derive(Debug, Clone, PartialEq, Eq, Default, PartialOrd, Ord)]
pub struct BlockState {
    name: String,
    properties: BTreeMap<String, String>,
}

impl BlockState {
    /// A block with no properties, which is almost every block.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            properties: BTreeMap::new(),
        }
    }

    /// The same block with one more property.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.properties.insert(key.into(), value.into());
        self
    }

    /// The block's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The block's properties.
    #[must_use]
    pub fn properties(&self) -> &BTreeMap<String, String> {
        &self.properties
    }

    /// The block's name, taking the state apart.
    #[must_use]
    pub fn into_name(self) -> String {
        self.name
    }
}

impl From<&str> for BlockState {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for BlockState {
    fn from(name: String) -> Self {
        Self {
            name,
            properties: BTreeMap::new(),
        }
    }
}

impl From<BlockState> for String {
    fn from(state: BlockState) -> Self {
        state.name
    }
}

#[cfg(test)]
mod tests {
    use super::BlockState;

    #[test]
    fn a_name_is_a_state_with_no_properties() {
        let state = BlockState::from("minecraft:stone");
        assert_eq!(state.name(), "minecraft:stone");
        assert!(state.properties().is_empty());
    }

    #[test]
    fn properties_are_kept_and_compared() {
        let snowy = BlockState::new("minecraft:grass_block").with("snowy", "true");
        let plain = BlockState::new("minecraft:grass_block").with("snowy", "false");
        assert_eq!(snowy.name(), plain.name());
        assert_ne!(snowy, plain);
        assert_eq!(
            snowy.properties().get("snowy").map(String::as_str),
            Some("true")
        );
    }

    #[test]
    fn a_state_turns_back_into_its_name() {
        let state = BlockState::new("minecraft:pointed_dripstone").with("thickness", "tip");
        assert_eq!(state.into_name(), "minecraft:pointed_dripstone");
    }
}
