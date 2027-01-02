//! One block property: its name, the values the game allows, and what kind of value they are.
//!
//! The values are kept in the order the report lists them, because that order is the state numbering:
//! the last property varies fastest, so the index of a value is part of how a state id is computed. The
//! kind is a separate classification - a `true`/`false` list is a boolean, a run of integers is an
//! integer property - and it is what lets a caller ask for a typed value without re-parsing a string.

use crate::error::RegistryError;

/// What kind of value a property holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyKind {
    /// `true` or `false`.
    Bool,
    /// An integer in a range, which in the game is always contiguous.
    Int {
        /// The smallest value.
        min: i32,
        /// The largest value.
        max: i32,
    },
    /// One of a fixed set of names.
    Enum,
}

/// One property and its values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    name: String,
    values: Vec<String>,
    kind: PropertyKind,
}

impl Property {
    /// A property from its name and the values the report lists, in report order.
    pub fn new(name: impl Into<String>, values: Vec<String>) -> Result<Self, RegistryError> {
        let name = name.into();
        if values.is_empty() {
            return Err(RegistryError::Shape {
                path: "blocks.json".to_owned(),
                message: format!("the property {name} has no values"),
            });
        }
        let kind = classify(&values);
        Ok(Self { name, values, kind })
    }

    /// The property's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The values, in the order the state numbering uses.
    #[must_use]
    pub fn values(&self) -> &[String] {
        &self.values
    }

    /// What kind of value the property holds.
    #[must_use]
    pub fn kind(&self) -> PropertyKind {
        self.kind
    }

    /// How many values the property allows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the property allows no values, which it never does.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The index of a value, which is the state's coordinate along this property.
    #[must_use]
    pub fn index_of(&self, value: &str) -> Option<u8> {
        self.values
            .iter()
            .position(|candidate| candidate == value)
            .map(|index| index as u8)
    }

    /// The value at an index.
    #[must_use]
    pub fn value_at(&self, index: u8) -> Option<&str> {
        self.values.get(usize::from(index)).map(String::as_str)
    }

    /// The value at an index read as a boolean.
    #[must_use]
    pub fn bool_at(&self, index: u8) -> Option<bool> {
        match self.value_at(index)? {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    /// The value at an index read as an integer.
    #[must_use]
    pub fn int_at(&self, index: u8) -> Option<i32> {
        self.value_at(index)?.parse().ok()
    }
}

/// Decide what kind of value a list of value strings is.
fn classify(values: &[String]) -> PropertyKind {
    let mut numbers = Vec::with_capacity(values.len());
    for value in values {
        match value.parse::<i32>() {
            Ok(number) => numbers.push(number),
            Err(_) => {
                return if values.len() == 2 && values[0] == "true" && values[1] == "false" {
                    PropertyKind::Bool
                } else {
                    PropertyKind::Enum
                };
            }
        }
    }
    let min = numbers.iter().copied().min().unwrap_or(0);
    let max = numbers.iter().copied().max().unwrap_or(0);
    PropertyKind::Int { min, max }
}

#[cfg(test)]
mod tests {
    use super::{Property, PropertyKind};

    fn values(list: &[&str]) -> Vec<String> {
        list.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn a_true_false_list_is_a_boolean() {
        let property = Property::new("snowy", values(&["true", "false"])).expect("a property");
        assert_eq!(property.kind(), PropertyKind::Bool);
        assert_eq!(property.index_of("true"), Some(0));
        assert_eq!(property.bool_at(1), Some(false));
    }

    #[test]
    fn a_run_of_integers_is_an_integer_property_with_its_range() {
        let property = Property::new("level", values(&["0", "1", "2", "3", "4", "5", "6", "7"]))
            .expect("a property");
        assert_eq!(property.kind(), PropertyKind::Int { min: 0, max: 7 });
        assert_eq!(property.int_at(5), Some(5));
    }

    #[test]
    fn names_are_an_enumeration() {
        let property = Property::new("axis", values(&["x", "y", "z"])).expect("a property");
        assert_eq!(property.kind(), PropertyKind::Enum);
        assert_eq!(property.index_of("y"), Some(1));
        assert_eq!(property.index_of("w"), None);
    }

    #[test]
    fn a_property_with_no_values_is_refused() {
        assert!(Property::new("level", Vec::new()).is_err());
    }
}
