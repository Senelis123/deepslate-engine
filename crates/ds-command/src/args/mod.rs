//! The argument types: what each one accepts, and what it hands to the command.
//!
//! An argument type is where a command stops being a word and becomes a value. The game has sixty of
//! them, and the tree's report names every one along with the parameters it was built with (`entity` knows
//! whether it wants players only and whether it wants one result; `integer` knows its bounds), so this
//! crate builds the same sixty from the same report rather than from a list written by hand.
//!
//! Types whose parsing belongs to another crate's codec (NBT, item stacks, block states, components) are
//! `Unsupported` here. That is not a silent hole: `Tree::argument_usage` counts the nodes behind each type
//! and the coverage test reports the share of the tree this crate can actually parse, so the number moves
//! only when a type is really implemented.

pub mod enums;
pub mod numbers;
pub mod positions;
pub mod ranges;
pub mod resources;
pub mod selector;
pub mod strings;
pub mod time;

use crate::error::SyntaxError;
use crate::reader::Reader;

/// A parsed argument value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// An `i32` from `integer`.
    Int(i32),
    /// An `i64` from `long`.
    Long(i64),
    /// An `f64` from `double`.
    Double(f64),
    /// An `f32` from `float`.
    Float(f32),
    /// `true` or `false`.
    Bool(bool),
    /// A word, a quoted string, a greedy string or a message.
    Str(String),
    /// A namespaced id, lower-cased and with its namespace filled in.
    ResourceLocation(String),
    /// An entity selector or a player name.
    Entity(selector::EntitySelector),
    /// A block position, with each axis knowing whether it was absolute.
    BlockPos(positions::BlockPos),
    /// A column position: two coordinates, no height.
    ColumnPos(positions::ColumnPos),
    /// A position with fractional coordinates.
    Vec3(positions::Vec3),
    /// A horizontal position.
    Vec2(positions::Vec2),
    /// A rotation in degrees.
    Rotation(positions::Rotation),
    /// A time in ticks, with the unit the player wrote already applied.
    Time(i64),
    /// A range of integers.
    IntRange(ranges::IntRange),
    /// A range of floats.
    FloatRange(ranges::FloatRange),
    /// A `#rrggbb` colour.
    HexColor(u32),
    /// A hyphenated UUID.
    Uuid(u128),
    /// One of a fixed set of words, such as `eyes` or `feet`.
    Word {
        argument: &'static str,
        value: &'static str,
    },
}

/// How a string argument is delimited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringKind {
    /// One unquoted word.
    Word,
    /// A quoted string, which may contain spaces.
    Quoted,
    /// Everything left on the line, quotes kept as they were typed.
    Greedy,
    /// A chat message: words, quoted runs and selectors, kept as text.
    Message,
}

/// One of the game's sixty argument types, with the parameters the report gave it.
#[derive(Debug, Clone, PartialEq)]
pub enum ArgumentType {
    Integer {
        min: i32,
        max: i32,
    },
    Long {
        min: i64,
        max: i64,
    },
    Double {
        min: f64,
        max: f64,
    },
    Float {
        min: f32,
        max: f32,
    },
    Bool,
    String(StringKind),
    ResourceLocation,
    /// A registry id. The syntax is parsed here; whether the id names something is an execution question.
    Resource {
        registry: String,
    },
    /// A registry id or a tag (`#namespace:path`).
    ResourceOrTag {
        registry: String,
    },
    Entity {
        players_only: bool,
        single: bool,
    },
    GameProfile,
    BlockPos,
    ColumnPos,
    Vec3 {
        auto_center: bool,
    },
    Vec2 {
        auto_center: bool,
    },
    Rotation,
    Time {
        min: i64,
    },
    IntRange,
    FloatRange,
    HexColor,
    Uuid,
    Swizzle,
    Anchor,
    Gamemode,
    Heightmap,
    Operation,
    ItemSlot,
    ScoreboardSlot,
    TeamColor,
    TemplateMirror,
    TemplateRotation,
    SwingAnimation,
    /// A registry id whose registry is not needed to parse it.
    RegistryId {
        registry: String,
    },
    /// A type whose parsing belongs to a codec this crate does not have yet.
    Unsupported {
        id: String,
    },
}

impl ArgumentType {
    /// The report's name for this type, which is also the key the coverage numbers are counted under.
    #[must_use]
    pub fn id(&self) -> String {
        let tail = match self {
            Self::Integer { .. } => "integer",
            Self::Long { .. } => "long",
            Self::Double { .. } => "double",
            Self::Float { .. } => "float",
            Self::Bool => "bool",
            Self::String(StringKind::Word) => "word",
            Self::String(StringKind::Quoted) => "quoted_string",
            Self::String(StringKind::Greedy) => "greedy_string",
            Self::String(StringKind::Message) => "message",
            Self::ResourceLocation => "resource_location",
            Self::Resource { .. } | Self::RegistryId { .. } => "resource",
            Self::ResourceOrTag { .. } => "resource_or_tag",
            Self::Entity { .. } => "entity",
            Self::GameProfile => "game_profile",
            Self::BlockPos => "block_pos",
            Self::ColumnPos => "column_pos",
            Self::Vec3 { .. } => "vec3",
            Self::Vec2 { .. } => "vec2",
            Self::Rotation => "rotation",
            Self::Time { .. } => "time",
            Self::IntRange => "int_range",
            Self::FloatRange => "float_range",
            Self::HexColor => "hex_color",
            Self::Uuid => "uuid",
            Self::Swizzle => "swizzle",
            Self::Anchor => "entity_anchor",
            Self::Gamemode => "gamemode",
            Self::Heightmap => "heightmap",
            Self::Operation => "operation",
            Self::ItemSlot => "item_slot",
            Self::ScoreboardSlot => "scoreboard_slot",
            Self::TeamColor => "team_color",
            Self::TemplateMirror => "template_mirror",
            Self::TemplateRotation => "template_rotation",
            Self::SwingAnimation => "swing_animation",
            Self::Unsupported { id } => return id.clone(),
        };
        format!("minecraft:{tail}")
    }

    /// The word the usage string shows for this argument. The game keeps the name each argument node was
    /// built with (`targets`, `item`, `pos`), which the report does not carry, so this is the type's own
    /// name; usage strings that need the game's names will read them from the tree once the server builds
    /// its nodes.
    #[must_use]
    pub fn name(&self) -> String {
        self.id()
            .split(':')
            .next_back()
            .unwrap_or("argument")
            .to_owned()
    }

    /// Whether this crate can parse this type.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        !matches!(self, Self::Unsupported { .. })
    }

    /// Parse one value of this type.
    ///
    /// # Errors
    /// The token at the reader's cursor is not one this type accepts.
    pub fn parse(&self, reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
        match self {
            Self::Integer { min, max } => numbers::parse_integer(reader, *min, *max),
            Self::Long { min, max } => numbers::parse_long(reader, *min, *max),
            Self::Double { min, max } => numbers::parse_double(reader, *min, *max),
            Self::Float { min, max } => numbers::parse_float(reader, *min, *max),
            Self::Bool => Ok(Value::Bool(reader.read_boolean()?)),
            Self::String(kind) => strings::parse_string(reader, *kind),
            Self::ResourceLocation => resources::parse_resource_location(reader),
            Self::Resource { registry } | Self::RegistryId { registry } => {
                let _ = registry;
                resources::parse_resource_location(reader)
            }
            Self::ResourceOrTag { registry } => {
                let _ = registry;
                resources::parse_resource_or_tag(reader)
            }
            Self::Entity {
                players_only,
                single,
            } => selector::parse_entity(reader, *players_only, *single),
            Self::GameProfile => selector::parse_game_profile(reader),
            Self::BlockPos => positions::parse_block_pos(reader),
            Self::ColumnPos => positions::parse_column_pos(reader),
            Self::Vec3 { auto_center } => positions::parse_vec3(reader, *auto_center),
            Self::Vec2 { auto_center } => positions::parse_vec2(reader, *auto_center),
            Self::Rotation => positions::parse_rotation(reader),
            Self::Time { min } => time::parse_time(reader, *min),
            Self::IntRange => ranges::parse_int_range(reader),
            Self::FloatRange => ranges::parse_float_range(reader),
            Self::HexColor => resources::parse_hex_color(reader),
            Self::Uuid => resources::parse_uuid(reader),
            Self::Swizzle => enums::parse_swizzle(reader),
            Self::Anchor => enums::parse_word(
                reader,
                "entity_anchor",
                &[("eyes", "eyes"), ("feet", "feet")],
            ),
            Self::Gamemode => enums::parse_gamemode(reader),
            Self::Heightmap => enums::parse_heightmap(reader),
            Self::Operation => enums::parse_operation(reader),
            Self::ItemSlot => enums::parse_item_slot(reader),
            Self::ScoreboardSlot => enums::parse_scoreboard_slot(reader),
            Self::TeamColor => enums::parse_team_color(reader),
            Self::TemplateMirror => enums::parse_word(
                reader,
                "template_mirror",
                &[
                    ("none", "none"),
                    ("left_right", "left_right"),
                    ("front_back", "front_back"),
                ],
            ),
            Self::TemplateRotation => enums::parse_word(
                reader,
                "template_rotation",
                &[
                    ("none", "none"),
                    ("clockwise_90", "clockwise_90"),
                    ("180", "180"),
                    ("counterclockwise_90", "counterclockwise_90"),
                ],
            ),
            Self::SwingAnimation => enums::parse_word(
                reader,
                "swing_animation",
                &[("none", "none"), ("whack", "whack"), ("roll", "roll")],
            ),
            Self::Unsupported { id } => Err(reader.error(crate::error::ErrorKind::Argument(
                format!("the {id} argument type is not implemented yet"),
            ))),
        }
    }

    /// The completions this type offers for the token being typed. Only the fixed sets can be answered
    /// without the world; the rest need a server, and say so by returning nothing.
    #[must_use]
    pub fn suggest(&self, remaining: &str) -> Vec<String> {
        let words: &[&str] = match self {
            Self::Bool => &["true", "false"],
            Self::Anchor => &["eyes", "feet"],
            Self::Gamemode => &["survival", "creative", "adventure", "spectator"],
            Self::Heightmap => &[
                "world_surface",
                "motion_blocking",
                "motion_blocking_no_leaves",
                "ocean_floor",
            ],
            Self::Operation => &[
                "=", "<", ">", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "><", "<>",
            ],
            Self::TemplateMirror => &["none", "left_right", "front_back"],
            Self::TemplateRotation => &["none", "clockwise_90", "180", "counterclockwise_90"],
            Self::SwingAnimation => &["none", "whack", "roll"],
            Self::TeamColor => &[
                "black",
                "dark_blue",
                "dark_green",
                "dark_aqua",
                "dark_red",
                "dark_purple",
                "gold",
                "gray",
                "dark_gray",
                "blue",
                "green",
                "aqua",
                "red",
                "light_purple",
                "yellow",
                "white",
                "reset",
            ],
            _ => return Vec::new(),
        };
        words
            .iter()
            .filter(|word| word.starts_with(remaining))
            .map(|word| (*word).to_owned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_answers_with_the_report_name_it_was_built_from() {
        assert_eq!(ArgumentType::Bool.id(), "minecraft:bool");
        assert_eq!(
            ArgumentType::String(StringKind::Word).id(),
            "minecraft:word"
        );
        assert_eq!(
            ArgumentType::String(StringKind::Greedy).id(),
            "minecraft:greedy_string"
        );
        assert_eq!(
            ArgumentType::Entity {
                players_only: true,
                single: false
            }
            .id(),
            "minecraft:entity"
        );
    }

    #[test]
    fn an_unsupported_type_says_which_one_it_is() {
        let argument = ArgumentType::Unsupported {
            id: "minecraft:nbt_path".to_owned(),
        };
        assert!(!argument.is_supported());
        assert_eq!(argument.id(), "minecraft:nbt_path");
        let mut reader = Reader::new("foo");
        let error = argument.parse(&mut reader).unwrap_err();
        assert!(error.message().contains("nbt_path"));
    }

    #[test]
    fn suggestions_are_filtered_by_what_is_typed() {
        assert_eq!(
            ArgumentType::Gamemode.suggest("c"),
            vec!["creative".to_owned()]
        );
        assert_eq!(
            ArgumentType::Integer { min: 0, max: 1 }.suggest(""),
            [] as [std::string::String; 0]
        );
    }
}
