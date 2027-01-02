//! The arguments whose values are one of a fixed set of words.
//!
//! These are the cheapest arguments in the tree and the ones players hit most often, because they are what
//! a mistyped word runs into: `survival`, `sidebar`, `clockwise_90`. Each one is a word matched exactly, so
//! the only work is the lookup and the error that lists what was allowed.

use crate::args::Value;
use crate::error::{ErrorKind, SyntaxError};
use crate::reader::Reader;

/// Read one word from `allowed`, which pairs the text the player types with the value it stands for.
///
/// # Errors
/// The word is not one of the allowed ones.
pub fn parse_word(
    reader: &mut Reader<'_>,
    argument: &'static str,
    allowed: &[(&'static str, &'static str)],
) -> Result<Value, SyntaxError> {
    let start = reader.cursor();
    let text = reader.read_unquoted_string();
    for (word, value) in allowed {
        if text == *word {
            return Ok(Value::Word { argument, value });
        }
    }
    let mut error = reader.error(ErrorKind::Argument(format!(
        "{} '{text}'",
        match argument {
            "gamemode" => "Unknown game mode",
            "team_color" => "Unknown color",
            "entity_anchor" => "Invalid entity anchor position",
            "swing_animation" => "Unknown swing animation type",
            _ => "Invalid value",
        }
    )));
    error = error.with_cursor(start);
    Err(error)
}

/// `minecraft:gamemode`.
///
/// # Errors
/// The word is not one of the four game modes.
pub fn parse_gamemode(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    parse_word(
        reader,
        "gamemode",
        &[
            ("survival", "survival"),
            ("creative", "creative"),
            ("adventure", "adventure"),
            ("spectator", "spectator"),
        ],
    )
}

/// `minecraft:heightmap`.
///
/// # Errors
/// The word is not one of the four heightmaps.
pub fn parse_heightmap(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    parse_word(
        reader,
        "heightmap",
        &[
            ("world_surface", "world_surface"),
            ("motion_blocking", "motion_blocking"),
            ("motion_blocking_no_leaves", "motion_blocking_no_leaves"),
            ("ocean_floor", "ocean_floor"),
        ],
    )
}

/// `minecraft:operation`: the scoreboard operator between two scores.
///
/// # Errors
/// The word is not one of the twelve operators.
pub fn parse_operation(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    // The operator's characters are none of them allowed in a word, so the argument scans its own set
    // before it looks the operator up.
    let start = reader.cursor();
    while let Some(character) = reader.peek() {
        if !matches!(character, '<' | '>' | '=') {
            break;
        }
        reader.skip();
    }
    let text = &reader.input()[start..reader.cursor()];
    parse_operation_symbol(reader, text, start)
}

fn parse_operation_symbol(
    reader: &Reader<'_>,
    text: &str,
    start: usize,
) -> Result<Value, SyntaxError> {
    for (symbol, value) in [
        ("=", "="),
        ("<", "<"),
        (">", ">"),
        ("<=", "<="),
        (">=", ">="),
        ("+=", "+="),
        ("-=", "-="),
        ("*=", "*="),
        ("/=", "/="),
        ("%=", "%="),
        ("><", "><"),
        ("<>", "<>"),
    ] {
        if text == symbol {
            return Ok(Value::Word {
                argument: "operation",
                value,
            });
        }
    }
    let mut error = reader.error(ErrorKind::Argument(format!("Invalid operation '{text}'")));
    error = error.with_cursor(start);
    Err(error)
}

#[allow(dead_code)]
fn unused_operation_list() -> &'static [(&'static str, &'static str)] {
    &[
        ("=", "="),
        ("<", "<"),
        (">", ">"),
        ("<=", "<="),
        (">=", ">="),
        ("+=", "+="),
        ("-=", "-="),
        ("*=", "*="),
        ("/=", "/="),
        ("%=", "%="),
        ("><", "><"),
        ("<>", "<>"),
    ]
}

/// `minecraft:team_color`.
///
/// # Errors
/// The word is not one of the sixteen colours or `reset`.
pub fn parse_team_color(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    parse_word(
        reader,
        "team_color",
        &[
            ("black", "black"),
            ("dark_blue", "dark_blue"),
            ("dark_green", "dark_green"),
            ("dark_aqua", "dark_aqua"),
            ("dark_red", "dark_red"),
            ("dark_purple", "dark_purple"),
            ("gold", "gold"),
            ("gray", "gray"),
            ("dark_gray", "dark_gray"),
            ("blue", "blue"),
            ("green", "green"),
            ("aqua", "aqua"),
            ("red", "red"),
            ("light_purple", "light_purple"),
            ("yellow", "yellow"),
            ("white", "white"),
            ("reset", "reset"),
        ],
    )
}

/// `minecraft:swizzle`: one to three of `x`, `y` and `z`, each at most once.
///
/// # Errors
/// The word is empty, has a character that is not an axis, or repeats one.
pub fn parse_swizzle(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let start = reader.cursor();
    let text = reader.read_unquoted_string();
    let invalid = text.is_empty()
        || text.len() > 3
        || text
            .chars()
            .any(|character| !matches!(character, 'x'..='z'))
        || text
            .chars()
            .enumerate()
            .any(|(index, character)| text[..index].contains(character));
    if invalid {
        let mut error = reader.error(ErrorKind::Argument(format!("Invalid swizzle '{text}'")));
        error = error.with_cursor(start);
        return Err(error);
    }
    // The set of axes is what the command needs; the order is kept because `xyz` and `zyx` mean different
    // things to a rotation.
    let value: &'static str = match text {
        "x" => "x",
        "y" => "y",
        "z" => "z",
        "xy" => "xy",
        "xz" => "xz",
        "yx" => "yx",
        "yz" => "yz",
        "zx" => "zx",
        "zy" => "zy",
        "xyz" => "xyz",
        "xzy" => "xzy",
        "yxz" => "yxz",
        "yzx" => "yzx",
        "zxy" => "zxy",
        "zyx" => "zyx",
        _ => unreachable!("the checks above leave only the permutations of x, y and z"),
    };
    Ok(Value::Word {
        argument: "swizzle",
        value,
    })
}

/// `minecraft:item_slot`: a slot name, some of which take an index.
///
/// # Errors
/// The word is not a slot name, or its index is outside the range the slot has.
pub fn parse_item_slot(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    const SLOTS: &[(&str, u8)] = &[
        ("weapon", 0),
        ("weapon.mainhand", 0),
        ("weapon.offhand", 0),
        ("armor.head", 0),
        ("armor.chest", 0),
        ("armor.legs", 0),
        ("armor.feet", 0),
        ("horse.saddle", 0),
        ("horse.armor", 0),
        ("horse.0", 14),
        ("villager.0", 7),
        ("player.cursor", 0),
        ("player.crafting.0", 8),
        ("enderchest.0", 26),
        ("hotbar.0", 8),
        ("inventory.0", 26),
        ("container.0", 53),
    ];
    let start = reader.cursor();
    let text = reader.read_unquoted_string();
    for (name, highest) in SLOTS {
        let (prefix, index) = match name.strip_suffix('0') {
            Some(prefix) => (prefix, true),
            None => (*name, false),
        };
        if !index {
            if text == *name {
                return Ok(Value::Str(text.to_owned()));
            }
            continue;
        }
        let Some(rest) = text.strip_prefix(prefix) else {
            continue;
        };
        if let Ok(value) = rest.parse::<u8>()
            && value <= *highest
        {
            return Ok(Value::Str(text.to_owned()));
        }
    }
    let mut error = reader.error(ErrorKind::Argument(format!("Invalid value '{text}'")));
    error = error.with_cursor(start);
    Err(error)
}

/// `minecraft:scoreboard_slot`: `list`, `sidebar`, `below_name`, or `sidebar.team.<name>`.
///
/// # Errors
/// The word is none of those, or `sidebar.team.` is followed by nothing.
pub fn parse_scoreboard_slot(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let start = reader.cursor();
    let text = reader.read_unquoted_string();
    let valid = matches!(text, "list" | "sidebar" | "below_name")
        || text
            .strip_prefix("sidebar.team.")
            .is_some_and(|team| !team.is_empty());
    if !valid {
        let mut error = reader.error(ErrorKind::Argument(format!(
            "Unknown display slot '{text}'"
        )));
        error = error.with_cursor(start);
        return Err(error);
    }
    Ok(Value::Str(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_mode_is_matched_exactly() {
        let mut reader = Reader::new("creative");
        assert_eq!(
            parse_gamemode(&mut reader).unwrap(),
            Value::Word {
                argument: "gamemode",
                value: "creative"
            }
        );
        let mut reader = Reader::new("Creative");
        assert!(parse_gamemode(&mut reader).is_err());
    }

    #[test]
    fn an_operation_is_its_own_symbol() {
        let mut reader = Reader::new("<=");
        assert_eq!(
            parse_operation(&mut reader).unwrap(),
            Value::Word {
                argument: "operation",
                value: "<="
            }
        );
    }

    #[test]
    fn a_swizzle_may_not_repeat_an_axis() {
        let mut reader = Reader::new("xyx");
        assert!(parse_swizzle(&mut reader).is_err());
        let mut reader = Reader::new("zyx");
        assert!(parse_swizzle(&mut reader).is_ok());
    }

    #[test]
    fn a_container_slot_is_checked_against_its_range() {
        let mut reader = Reader::new("container.53");
        assert!(parse_item_slot(&mut reader).is_ok());
        let mut reader = Reader::new("container.54");
        assert!(parse_item_slot(&mut reader).is_err());
        let mut reader = Reader::new("armor.head");
        assert!(parse_item_slot(&mut reader).is_ok());
    }

    #[test]
    fn a_sidebar_slot_may_name_a_team() {
        let mut reader = Reader::new("sidebar.team.red");
        assert!(parse_scoreboard_slot(&mut reader).is_ok());
        let mut reader = Reader::new("sidebar.team.");
        assert!(parse_scoreboard_slot(&mut reader).is_err());
    }
}
