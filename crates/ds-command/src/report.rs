//! Building the tree from the game's own report.
//!
//! The data generator writes `reports/commands.json`, which is the tree the server actually registers: every
//! literal, every argument with the parameters it was built with, every node marked executable, and the
//! permission each node asks for. Nothing in this file decides what a command is; it only reads that file
//! into the tree. A command the game has and this file does not is a command that cannot exist, and a
//! parameter that disagrees is a test failure rather than a difference of opinion.

use std::path::Path;

use serde_json::Value as Json;

use crate::args::{ArgumentType, StringKind};
use crate::node::{NodeKind, Permission, Suggestion, Tree};

/// Why the report could not be turned into a tree.
#[derive(Debug)]
pub enum ReportError {
    /// The file could not be read.
    Io(std::io::Error),
    /// The file is not JSON.
    Json(serde_json::Error),
    /// The JSON is not the shape the report has.
    Shape(String),
}

impl std::fmt::Display for ReportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "reading the report: {error}"),
            Self::Json(error) => write!(formatter, "parsing the report: {error}"),
            Self::Shape(reason) => write!(formatter, "the report is not a command tree: {reason}"),
        }
    }
}

impl std::error::Error for ReportError {}

/// The report, loaded as a tree.
#[derive(Debug)]
pub struct ReportTree;

impl ReportTree {
    /// Read the report at `path` and build the tree.
    ///
    /// # Errors
    /// The file cannot be read, is not JSON, or is not the command tree the game writes.
    pub fn load(path: &Path) -> Result<Tree, ReportError> {
        let text = std::fs::read_to_string(path).map_err(ReportError::Io)?;
        let json: Json = serde_json::from_str(&text).map_err(ReportError::Json)?;
        Self::from_json(&json)
    }

    /// Build the tree from an already-parsed report.
    ///
    /// # Errors
    /// The root is not a root node, or a child is neither a literal nor an argument.
    pub fn from_json(json: &Json) -> Result<Tree, ReportError> {
        if json.get("type").and_then(Json::as_str) != Some("root") {
            return Err(ReportError::Shape("the top node is not a root".to_owned()));
        }
        let mut tree = Tree::new();
        let root = tree.root();
        let mut redirects: Vec<(usize, Vec<String>)> = Vec::new();
        add_children(&mut tree, root, json, &mut redirects)?;
        resolve_redirects(&mut tree, &redirects)?;
        restore_run_redirect(&mut tree);
        Ok(tree)
    }
}

fn add_children(
    tree: &mut Tree,
    parent: usize,
    json: &Json,
    redirects: &mut Vec<(usize, Vec<String>)>,
) -> Result<(), ReportError> {
    let Some(children) = json.get("children").and_then(Json::as_object) else {
        return Ok(());
    };
    for (name, child) in children {
        let id = match child.get("type").and_then(Json::as_str) {
            Some("literal") => tree.add_literal(parent, name.clone()),
            Some("argument") => {
                let report = child
                    .get("argument")
                    .ok_or_else(|| ReportError::Shape(format!("argument {name} has no type")))?;
                tree.add_argument(parent, argument_from(report)?)
            }
            other => {
                return Err(ReportError::Shape(format!(
                    "{name} is a {} node, which a child cannot be",
                    other.unwrap_or("nameless")
                )));
            }
        };
        let node = tree.node_mut(id);
        node.executable = child
            .get("executable")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        node.permission = permission_from(child.get("permissions"));
        node.suggestion = suggestion_from(child.get("custom_suggestion"));
        if let Some(path) = child.get("redirect").and_then(Json::as_array) {
            let path: Vec<String> = path
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect();
            redirects.push((id, path));
        }
        add_children(tree, id, child, redirects)?;
    }
    Ok(())
}

/// Turn the report's redirect paths into edges. A redirect is how the game gives one command two names -
/// `tp` is `teleport` - so the alias parses its own name and then hands the rest of the line to the target
/// node, which is why an alias has no children of its own.
fn resolve_redirects(
    tree: &mut Tree,
    redirects: &[(usize, Vec<String>)],
) -> Result<(), ReportError> {
    for (node, path) in redirects {
        let mut current = tree.root();
        for step in path {
            let found = tree.node(current).children.iter().copied().find(
                |child| matches!(&tree.node(*child).kind, NodeKind::Literal(text) if text == step),
            );
            match found {
                Some(next) => current = next,
                None => {
                    return Err(ReportError::Shape(format!(
                        "a redirect points at {path:?}, which is not in the tree"
                    )));
                }
            }
        }
        tree.node_mut(*node).redirect = Some(current);
    }
    Ok(())
}

/// The report does not carry the redirect on `execute ... run`: in the game that node hands the rest of the
/// line back to the dispatcher's root, which is how `execute as @p run say hi` parses. The corpus proves the
/// edge exists - the game parses those lines and a tree without it cannot - so the loader restores it.
fn restore_run_redirect(tree: &mut Tree) {
    let mut node = tree.root();
    for step in ["execute", "run"] {
        let found = tree.node(node).children.iter().copied().find(
            |child| matches!(&tree.node(*child).kind, NodeKind::Literal(text) if text == step),
        );
        match found {
            Some(next) => node = next,
            None => return,
        }
    }
    let run = tree.node(node);
    if run.children.is_empty() && run.redirect.is_none() && !run.executable {
        tree.node_mut(node).redirect = Some(tree.root());
    }
}

fn permission_from(json: Option<&Json>) -> Permission {
    let Some(json) = json else {
        return Permission::Always;
    };
    let level = json
        .get("permission")
        .and_then(|permission| permission.get("level"))
        .and_then(Json::as_str);
    match level {
        Some("gamemasters") => Permission::Gamemasters,
        Some("admins") => Permission::Admins,
        Some("owners") => Permission::Owners,
        _ => Permission::Always,
    }
}

fn suggestion_from(json: Option<&Json>) -> Suggestion {
    let Some(json) = json else {
        return Suggestion::None;
    };
    match json.get("type").and_then(Json::as_str) {
        Some("minecraft:ask_server") => Suggestion::AskServer,
        Some("minecraft:literal") => {
            let values = json
                .get("values")
                .and_then(Json::as_array)
                .map_or_default(|values| {
                    values
                        .iter()
                        .filter_map(Json::as_str)
                        .map(str::to_owned)
                        .collect()
                });
            Suggestion::Literals(values)
        }
        _ => Suggestion::None,
    }
}

fn argument_from(report: &Json) -> Result<ArgumentType, ReportError> {
    let id = report
        .get("type")
        .and_then(Json::as_str)
        .ok_or_else(|| ReportError::Shape("an argument has no type id".to_owned()))?;
    let number = |key: &str| report.get(key).and_then(Json::as_f64);
    let flag = |key: &str| report.get(key).and_then(Json::as_bool).unwrap_or(false);
    let text = |key: &str| {
        report
            .get(key)
            .and_then(Json::as_str)
            .map_or_default(str::to_owned)
    };
    let argument = match id {
        "minecraft:integer" => ArgumentType::Integer {
            #[allow(clippy::cast_possible_truncation)]
            min: number("min").map_or(i32::MIN, |value| value as i32),
            #[allow(clippy::cast_possible_truncation)]
            max: number("max").map_or(i32::MAX, |value| value as i32),
        },
        "minecraft:long" => ArgumentType::Long {
            #[allow(clippy::cast_possible_truncation)]
            min: number("min").map_or(i64::MIN, |value| value as i64),
            #[allow(clippy::cast_possible_truncation)]
            max: number("max").map_or(i64::MAX, |value| value as i64),
        },
        "minecraft:double" => ArgumentType::Double {
            min: number("min").unwrap_or(f64::MIN),
            max: number("max").unwrap_or(f64::MAX),
        },
        "minecraft:float" => ArgumentType::Float {
            #[allow(clippy::cast_possible_truncation)]
            min: number("min").map_or(f32::MIN, |value| value as f32),
            #[allow(clippy::cast_possible_truncation)]
            max: number("max").map_or(f32::MAX, |value| value as f32),
        },
        "minecraft:bool" => ArgumentType::Bool,
        "minecraft:word" => ArgumentType::String(StringKind::Word),
        "minecraft:quoted_string" => ArgumentType::String(StringKind::Quoted),
        "minecraft:greedy_string" => ArgumentType::String(StringKind::Greedy),
        "minecraft:message" => ArgumentType::String(StringKind::Message),
        "minecraft:resource_location" => ArgumentType::ResourceLocation,
        "minecraft:resource" => ArgumentType::Resource {
            registry: text("registry"),
        },
        "minecraft:resource_or_tag" => ArgumentType::ResourceOrTag {
            registry: text("registry"),
        },
        "minecraft:entity" => ArgumentType::Entity {
            players_only: flag("players_only"),
            single: flag("single_result"),
        },
        "minecraft:game_profile" => ArgumentType::GameProfile,
        "minecraft:block_pos" => ArgumentType::BlockPos,
        "minecraft:column_pos" => ArgumentType::ColumnPos,
        "minecraft:vec3" => ArgumentType::Vec3 {
            auto_center: flag("auto_center"),
        },
        "minecraft:vec2" => ArgumentType::Vec2 {
            auto_center: flag("auto_center"),
        },
        "minecraft:rotation" => ArgumentType::Rotation,
        "minecraft:time" => ArgumentType::Time {
            min: number("min").map_or(0, |value| value as i64),
        },
        "minecraft:int_range" => ArgumentType::IntRange,
        "minecraft:float_range" => ArgumentType::FloatRange,
        "minecraft:hex_color" => ArgumentType::HexColor,
        "minecraft:uuid" => ArgumentType::Uuid,
        "minecraft:swizzle" => ArgumentType::Swizzle,
        "minecraft:entity_anchor" => ArgumentType::Anchor,
        "minecraft:gamemode" => ArgumentType::Gamemode,
        "minecraft:heightmap" => ArgumentType::Heightmap,
        "minecraft:operation" => ArgumentType::Operation,
        "minecraft:item_slot" => ArgumentType::ItemSlot,
        "minecraft:scoreboard_slot" => ArgumentType::ScoreboardSlot,
        "minecraft:team_color" => ArgumentType::TeamColor,
        "minecraft:template_mirror" => ArgumentType::TemplateMirror,
        "minecraft:template_rotation" => ArgumentType::TemplateRotation,
        "minecraft:swing_animation" => ArgumentType::SwingAnimation,
        "minecraft:dimension"
        | "minecraft:objective"
        | "minecraft:team"
        | "minecraft:function"
        | "minecraft:loot_table"
        | "minecraft:feature"
        | "minecraft:dialog" => ArgumentType::RegistryId {
            registry: text("registry"),
        },
        other => ArgumentType::Unsupported {
            id: other.to_owned(),
        },
    };
    Ok(argument)
}

/// What share of the game's tree this crate can parse, which is the number that moves when an argument type
/// is implemented and the one a release note has to quote.
///
/// Two figures, because they answer different questions. The argument share says how much of the tree's
/// argument surface is understood. The reachable share says how many of the game's executable nodes a player
/// could actually get to, which is the honest one: a command is only usable if every argument on its path
/// parses, so `give` is unreachable while `minecraft:item_stack` is not implemented even though the entity
/// and integer arguments beside it are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    /// Nodes in the tree.
    pub nodes: usize,
    /// Nodes the game marks executable.
    pub executable: usize,
    /// Executable nodes whose whole path parses.
    pub reachable: usize,
    /// Argument nodes whose type this crate parses.
    pub supported_arguments: usize,
    /// Argument nodes in total.
    pub arguments: usize,
}

impl Coverage {
    /// Measure a tree.
    #[must_use]
    pub fn measure(tree: &Tree) -> Self {
        let mut coverage = Self {
            nodes: tree.len(),
            executable: tree.executable_count(),
            reachable: 0,
            supported_arguments: 0,
            arguments: 0,
        };
        for node in tree.nodes() {
            if let NodeKind::Argument(argument) = &node.kind {
                coverage.arguments += 1;
                if argument.is_supported() {
                    coverage.supported_arguments += 1;
                }
            }
        }
        coverage.reachable = count_reachable(tree, tree.root());
        coverage
    }

    /// The share of argument nodes that parse, in percent.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn argument_share(&self) -> f64 {
        if self.arguments == 0 {
            return 100.0;
        }
        (self.supported_arguments as f64) * 100.0 / (self.arguments as f64)
    }

    /// The share of executable nodes a player could reach, in percent.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn executable_share(&self) -> f64 {
        if self.executable == 0 {
            return 100.0;
        }
        (self.reachable as f64) * 100.0 / (self.executable as f64)
    }
}

/// How many executable nodes can be reached without crossing an argument type this crate cannot parse.
fn count_reachable(tree: &Tree, node: usize) -> usize {
    let mut count = usize::from(tree.node(node).executable);
    for child in &tree.node(node).children {
        if let NodeKind::Argument(argument) = &tree.node(*child).kind
            && !argument.is_supported()
        {
            continue;
        }
        count += count_reachable(tree, *child);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_report_becomes_a_tree_with_the_same_shape() {
        let json: Json = serde_json::from_str(
            r#"{
                "type": "root",
                "children": {
                    "give": {
                        "type": "literal",
                        "children": {
                            "targets": {
                                "type": "argument",
                                "argument": {"type": "minecraft:entity", "players_only": true, "single_result": false},
                                "executable": true,
                                "permissions": {"type": "minecraft:require", "permission": {"type": "minecraft:command_level", "level": "gamemasters"}}
                            }
                        }
                    }
                }
            }"#,
        )
        .unwrap();
        let tree = ReportTree::from_json(&json).unwrap();
        assert_eq!(tree.len(), 3);
        assert_eq!(tree.executable_count(), 1);
        let literal = tree.node(tree.root()).children[0];
        assert_eq!(
            tree.node(literal).kind,
            NodeKind::Literal("give".to_owned())
        );
        let argument = tree.node(literal).children[0];
        assert_eq!(tree.node(argument).permission, Permission::Gamemasters);
        assert_eq!(
            tree.node(argument).kind,
            NodeKind::Argument(ArgumentType::Entity {
                players_only: true,
                single: false
            })
        );
    }

    #[test]
    fn the_bounds_a_report_carries_are_kept() {
        let json: Json = serde_json::from_str(
            r#"{"type":"root","children":{"x":{"type":"argument","argument":{"type":"minecraft:integer","min":0,"max":100}}}}"#,
        )
        .unwrap();
        let tree = ReportTree::from_json(&json).unwrap();
        let root = tree.root();
        let child = tree.node(root).children[0];
        assert_eq!(
            tree.node(child).kind,
            NodeKind::Argument(ArgumentType::Integer { min: 0, max: 100 })
        );
    }

    #[test]
    fn a_node_that_is_not_a_root_is_refused() {
        let json: Json = serde_json::from_str(r#"{"type":"literal"}"#).unwrap();
        assert!(ReportTree::from_json(&json).is_err());
    }

    #[test]
    fn coverage_counts_what_parses_and_what_does_not() {
        let json: Json = serde_json::from_str(
            r#"{"type":"root","children":{
                "a":{"type":"argument","argument":{"type":"minecraft:integer"}},
                "b":{"type":"argument","argument":{"type":"minecraft:nbt_path"}}
            }}"#,
        )
        .unwrap();
        let tree = ReportTree::from_json(&json).unwrap();
        let coverage = Coverage::measure(&tree);
        assert_eq!(coverage.arguments, 2);
        assert_eq!(coverage.supported_arguments, 1);
        assert!((coverage.argument_share() - 50.0).abs() < f64::EPSILON);
        assert_eq!(coverage.reachable, 0, "neither argument node is executable");
    }
}
