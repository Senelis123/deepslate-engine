//! What a recipe slot accepts: one item, a tag, or a list of either.
//!
//! A recipe that asks for planks asks for the tag, not for each plank, so matching an ingredient means
//! asking the item tags - which is why a tag that changes in the game's data changes what every recipe
//! accepts without a line of code moving.

use ds_tag::TagSet;

use crate::error::ItemError;

/// One thing a recipe slot accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ingredient {
    /// Exactly this item.
    Item(String),
    /// Any item in this tag.
    Tag(String),
    /// Any of these.
    OneOf(Vec<Ingredient>),
}

impl Ingredient {
    /// Parse an ingredient as the recipe data writes it: a name, `#tag`, or a list of those.
    pub fn parse(value: &serde_json::Value) -> Result<Self, ItemError> {
        match value {
            serde_json::Value::String(text) => Ok(match text.strip_prefix('#') {
                Some(tag) => Ingredient::Tag(tag.to_owned()),
                None => Ingredient::Item(text.clone()),
            }),
            serde_json::Value::Array(list) => {
                let mut ingredients = Vec::with_capacity(list.len());
                for entry in list {
                    ingredients.push(Self::parse(entry)?);
                }
                Ok(Ingredient::OneOf(ingredients))
            }
            other => Err(ItemError::Shape {
                path: "recipe".to_owned(),
                message: format!("an ingredient that is neither a name nor a list: {other}"),
            }),
        }
    }

    /// Whether an item satisfies the ingredient.
    #[must_use]
    pub fn matches(&self, item: &str, tags: &TagSet) -> bool {
        match self {
            Ingredient::Item(name) => name == item,
            Ingredient::Tag(tag) => tags.contains(tag, item),
            Ingredient::OneOf(list) => list.iter().any(|entry| entry.matches(item, tags)),
        }
    }

    /// Every tag the ingredient asks about, so a caller can check the tags exist.
    #[must_use]
    pub fn tags(&self) -> Vec<&str> {
        match self {
            Ingredient::Item(_) => Vec::new(),
            Ingredient::Tag(tag) => vec![tag.as_str()],
            Ingredient::OneOf(list) => list.iter().flat_map(Ingredient::tags).collect(),
        }
    }

    /// Every item the ingredient names outright, which excludes what a tag may bring in.
    #[must_use]
    pub fn items(&self) -> Vec<&str> {
        match self {
            Ingredient::Item(name) => vec![name.as_str()],
            Ingredient::Tag(_) => Vec::new(),
            Ingredient::OneOf(list) => list.iter().flat_map(Ingredient::items).collect(),
        }
    }
}
