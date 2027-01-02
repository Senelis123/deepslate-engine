//! The entity selector.
//!
//! `@e[type=minecraft:zombie,distance=..10,sort=nearest,limit=1]` is one argument and about fifteen little
//! arguments inside it. The parser's job is the outer layer: recognise the selector kind, split the filter
//! list on commas that are not inside braces, keep each filter's key, negation and value, and reject the
//! things the game rejects - an unknown selector letter, an unknown filter, a filter with no value. What
//! the filters *mean* is a world question and is answered at execution.

use crate::args::Value;
use crate::error::{ErrorKind, SyntaxError};
use crate::reader::Reader;

/// Which selector was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectorKind {
    /// `@a`: every player.
    AllPlayers,
    /// `@p`: the nearest player.
    NearestPlayer,
    /// `@r`: a random player.
    RandomPlayer,
    /// `@s`: the source's own entity.
    SelfEntity,
    /// `@e`: every entity.
    AllEntities,
    /// `@n`: the nearest entity.
    NearestEntity,
    /// A player name.
    Name,
    /// A player UUID.
    Uuid,
}

/// One filter inside a selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectorFilter {
    /// The filter's name, as typed.
    pub key: String,
    /// Whether the filter was negated with `!`.
    pub negated: bool,
    /// The value, as typed, without quotes if it was quoted.
    pub value: String,
}

/// A parsed entity selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntitySelector {
    /// Which selector it is.
    pub kind: SelectorKind,
    /// The text as the player wrote it, kept for logging and for messages.
    pub text: String,
    /// The filters inside the brackets, in the order written.
    pub filters: Vec<SelectorFilter>,
}

impl EntitySelector {
    /// Whether the selector can only ever name a player.
    #[must_use]
    pub fn is_player_only(&self) -> bool {
        matches!(
            self.kind,
            SelectorKind::AllPlayers
                | SelectorKind::NearestPlayer
                | SelectorKind::RandomPlayer
                | SelectorKind::Name
                | SelectorKind::Uuid
        )
    }

    /// The `limit` filter, if one was written.
    #[must_use]
    pub fn limit(&self) -> Option<i64> {
        self.filters
            .iter()
            .find(|filter| filter.key == "limit" && !filter.negated)
            .and_then(|filter| filter.value.parse().ok())
    }
}

/// The filters the game's selector parser knows. Anything else is an error rather than a filter the server
/// silently ignores, because a filter that does nothing is worse than one that fails.
const KNOWN_FILTERS: &[&str] = &[
    "name",
    "distance",
    "level",
    "x",
    "y",
    "z",
    "dx",
    "dy",
    "dz",
    "tag",
    "team",
    "limit",
    "sort",
    "gamemode",
    "type",
    "nbt",
    "advancements",
    "scores",
    "predicate",
];

/// `minecraft:entity`.
///
/// # Errors
/// The selector letter is unknown, a filter is unknown or has no value, or a filter list does not close.
pub fn parse_entity(
    reader: &mut Reader<'_>,
    players_only: bool,
    single: bool,
) -> Result<Value, SyntaxError> {
    let selector = parse_selector(reader)?;
    if single {
        if let Some(limit) = selector.limit()
            && limit != 1
        {
            return Err(reader.error(ErrorKind::Argument(
                "Entity selector argument must be a single entity".to_owned(),
            )));
        }
        if matches!(
            selector.kind,
            SelectorKind::AllPlayers | SelectorKind::AllEntities
        ) && selector.limit() != Some(1)
        {
            return Err(reader.error(ErrorKind::Argument(
                "Entity selector argument must be a single entity".to_owned(),
            )));
        }
    }
    if players_only && !selector.is_player_only() {
        return Err(reader.error(ErrorKind::Argument(
            "Entity selector argument must be a player".to_owned(),
        )));
    }
    Ok(Value::Entity(selector))
}

/// `minecraft:game_profile`: the same selector syntax, restricted to players.
///
/// # Errors
/// The selector names something that cannot be a player.
pub fn parse_game_profile(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    parse_entity(reader, true, false)
}

/// Parse one selector or name.
fn parse_selector(reader: &mut Reader<'_>) -> Result<EntitySelector, SyntaxError> {
    let start = reader.cursor();
    if reader.peek() != Some('@') {
        let text = reader.read_unquoted_string().to_owned();
        let kind = if super::resources::parse_uuid_text(&text).is_some() {
            SelectorKind::Uuid
        } else {
            SelectorKind::Name
        };
        if text.is_empty() {
            return Err(reader.error(ErrorKind::Argument(
                "Invalid entity name or UUID".to_owned(),
            )));
        }
        return Ok(EntitySelector {
            kind,
            text,
            filters: Vec::new(),
        });
    }
    reader.skip();
    let letter = reader.peek();
    let kind = match letter {
        Some('a') => SelectorKind::AllPlayers,
        Some('p') => SelectorKind::NearestPlayer,
        Some('r') => SelectorKind::RandomPlayer,
        Some('s') => SelectorKind::SelfEntity,
        Some('e') => SelectorKind::AllEntities,
        Some('n') => SelectorKind::NearestEntity,
        other => {
            let mut error = reader.error(ErrorKind::Argument(match other {
                Some(character) => format!("Unknown selector type '{character}'"),
                None => "Expected selector type".to_owned(),
            }));
            error = error.with_cursor(start);
            return Err(error);
        }
    };
    reader.skip();
    let mut filters = Vec::new();
    if reader.peek() == Some('[') {
        reader.skip();
        loop {
            reader.skip_whitespace();
            if reader.peek() == Some(']') {
                reader.skip();
                break;
            }
            let filter = parse_filter(reader)?;
            filters.push(filter);
            reader.skip_whitespace();
            match reader.peek() {
                Some(',') => reader.skip(),
                Some(']') => {
                    reader.skip();
                    break;
                }
                _ => {
                    return Err(reader.error(ErrorKind::ExpectedSymbol("',' or ']'".to_owned())));
                }
            }
        }
    }
    let text = reader.input()[start..reader.cursor()].to_owned();
    Ok(EntitySelector {
        kind,
        text,
        filters,
    })
}

/// One `key=value` filter, with its optional `!`.
fn parse_filter(reader: &mut Reader<'_>) -> Result<SelectorFilter, SyntaxError> {
    let start = reader.cursor();
    let key = reader.read_unquoted_string().to_owned();
    if !KNOWN_FILTERS.contains(&key.as_str()) {
        let mut error = reader.error(ErrorKind::Argument(format!(
            "Unknown selector argument '{key}'"
        )));
        error = error.with_cursor(start);
        return Err(error);
    }
    if reader.peek() != Some('=') {
        return Err(reader.error(ErrorKind::ExpectedSymbol("'='".to_owned())));
    }
    reader.skip();
    let mut negated = false;
    if reader.peek() == Some('!') {
        negated = true;
        reader.skip();
    }
    let value = if matches!(reader.peek(), Some('"' | '\'')) {
        reader.read_quoted_string()?
    } else {
        read_filter_value(reader)
    };
    if value.is_empty() {
        return Err(reader.error(ErrorKind::Argument(format!(
            "Expected value for option '{key}'"
        ))));
    }
    if key == "limit" && value.parse::<i64>().is_err() {
        return Err(reader.error(ErrorKind::Argument(format!("Invalid integer '{value}'"))));
    }
    if key == "sort"
        && !matches!(
            value.as_str(),
            "nearest" | "furthest" | "random" | "arbitrary"
        )
    {
        return Err(reader.error(ErrorKind::Argument(format!(
            "Invalid or unknown sort type '{value}'"
        ))));
    }
    Ok(SelectorFilter {
        key,
        negated,
        value,
    })
}

/// A filter value runs to the next comma or closing bracket that is not inside braces or brackets, which is
/// what lets `nbt={a:{b:1}}` and `scores={x=1,y=2}` sit inside a filter list without their commas ending
/// the filter.
fn read_filter_value(reader: &mut Reader<'_>) -> String {
    let mut depth: i32 = 0;
    let mut value = String::new();
    while let Some(character) = reader.peek() {
        match character {
            '{' | '[' => depth += 1,
            '}' | ']' => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            ',' if depth == 0 => break,
            _ => {}
        }
        value.push(character);
        reader.skip();
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selector(text: &str) -> EntitySelector {
        let mut reader = Reader::new(text);
        match parse_entity(&mut reader, false, false).unwrap() {
            Value::Entity(selector) => selector,
            _ => panic!("an entity selector"),
        }
    }

    #[test]
    fn the_six_selectors_are_recognised() {
        for (text, kind) in [
            ("@a", SelectorKind::AllPlayers),
            ("@p", SelectorKind::NearestPlayer),
            ("@r", SelectorKind::RandomPlayer),
            ("@s", SelectorKind::SelfEntity),
            ("@e", SelectorKind::AllEntities),
            ("@n", SelectorKind::NearestEntity),
        ] {
            assert_eq!(selector(text).kind, kind);
        }
    }

    #[test]
    fn a_name_is_a_selector_too() {
        assert_eq!(selector("Notch").kind, SelectorKind::Name);
        assert_eq!(
            selector("069a79f4-44e9-4726-a5be-fca90e38aaf5").kind,
            SelectorKind::Uuid
        );
    }

    #[test]
    fn filters_keep_their_key_negation_and_value() {
        let selector = selector("@e[type=!minecraft:zombie,distance=..10,sort=nearest,limit=1]");
        assert_eq!(selector.filters.len(), 4);
        assert_eq!(selector.filters[0].key, "type");
        assert!(selector.filters[0].negated);
        assert_eq!(selector.filters[1].value, "..10");
        assert_eq!(selector.limit(), Some(1));
    }

    #[test]
    fn a_brace_inside_a_filter_does_not_end_it() {
        let selector = selector("@e[nbt={a:1,b:2},tag=x]");
        assert_eq!(selector.filters.len(), 2);
        assert_eq!(selector.filters[0].value, "{a:1,b:2}");
    }

    #[test]
    fn an_unknown_selector_letter_or_filter_is_an_error() {
        let mut reader = Reader::new("@q");
        assert!(parse_entity(&mut reader, false, false).is_err());
        let mut reader = Reader::new("@e[nonsense=1]");
        assert!(parse_entity(&mut reader, false, false).is_err());
    }

    #[test]
    fn a_single_entity_argument_rejects_a_selector_that_can_return_many() {
        let mut reader = Reader::new("@a");
        assert!(parse_entity(&mut reader, true, true).is_err());
        let mut reader = Reader::new("@a[limit=1]");
        assert!(parse_entity(&mut reader, true, true).is_ok());
    }

    #[test]
    fn a_players_only_argument_rejects_an_entity_selector() {
        let mut reader = Reader::new("@e[type=zombie]");
        assert!(parse_entity(&mut reader, true, false).is_err());
    }
}
