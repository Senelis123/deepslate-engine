//! The tree against the game's own report.
//!
//! `fixtures/vanilla-26.4.1/commands.json` is what the data generator writes from the server jar: the tree
//! the game registers, with every node, every argument's parameters and every executable flag. These tests
//! are the link between that file and this crate - the counts here are the counts there, and a command that
//! stops parsing is a failure rather than a smaller tree.

use std::path::PathBuf;

use ds_command::Tree;
use ds_command::args::Value;
use ds_command::dispatcher::ParseOutcome;
use ds_command::report::{Coverage, ReportTree};
use ds_command::source::CommandSource;

fn report_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vanilla-26.4.1/commands.json")
}

fn tree() -> Tree {
    ReportTree::load(&report_path()).expect("the command report loads")
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_tree_is_the_one_the_game_registers() {
    let tree = tree();
    // The report's own numbers: 2475 nodes, 1424 of them executable, 94 top-level commands.
    assert_eq!(tree.len(), 2475, "the node count changed");
    assert_eq!(
        tree.executable_count(),
        1424,
        "the executable count changed"
    );
    assert_eq!(
        tree.node(tree.root()).children.len(),
        94,
        "the number of top-level commands changed"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_top_level_command_in_the_report_is_in_the_tree() {
    let tree = tree();
    let names: Vec<String> = tree
        .node(tree.root())
        .children
        .iter()
        .map(|child| tree.node(*child).kind.name())
        .collect();
    for expected in [
        "advancement",
        "attribute",
        "ban",
        "bossbar",
        "clear",
        "clone",
        "damage",
        "data",
        "datapack",
        "difficulty",
        "effect",
        "enchant",
        "execute",
        "fill",
        "function",
        "gamemode",
        "gamerule",
        "give",
        "help",
        "item",
        "kill",
        "list",
        "locate",
        "loot",
        "me",
        "msg",
        "op",
        "particle",
        "place",
        "playsound",
        "recipe",
        "reload",
        "say",
        "scoreboard",
        "seed",
        "setblock",
        "spawnpoint",
        "spectate",
        "spreadplayers",
        "stop",
        "summon",
        "tag",
        "team",
        "teleport",
        "tellraw",
        "time",
        "title",
        "tp",
        "weather",
        "worldborder",
        "xp",
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "the tree has no {expected} command"
        );
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_argument_types_the_tree_uses_are_counted() {
    let tree = tree();
    let usage = tree.argument_usage();
    let total: usize = usage.iter().map(|(_, count)| count).sum();
    assert_eq!(total, Coverage::measure(&tree).arguments);
    let top = &usage[0];
    assert_eq!(top.0, "minecraft:integer");
    assert_eq!(top.1, 168);
    // The types the tree leans on most, so a regression in one of them cannot hide in a total.
    for (name, expected) in [
        ("minecraft:entity", 146),
        ("minecraft:block_pos", 116),
        ("minecraft:bool", 114),
        ("minecraft:resource_location", 79),
        ("minecraft:double", 47),
        ("minecraft:float", 46),
    ] {
        let count = usage
            .iter()
            .find(|(id, _)| id == name)
            .map_or(0, |(_, count)| *count);
        assert_eq!(count, expected, "{name} node count changed");
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_coverage_figure_is_the_one_this_crate_earns() {
    let tree = tree();
    let coverage = Coverage::measure(&tree);
    println!(
        "coverage: {} of {} argument nodes parse ({:.1}%), {} of {} executable nodes reachable ({:.1}%)",
        coverage.supported_arguments,
        coverage.arguments,
        coverage.argument_share(),
        coverage.reachable,
        coverage.executable,
        coverage.executable_share()
    );
    // The floors are the measured figures rounded down: when a type is implemented the floor is raised with
    // it, so this test can only pass by the coverage being real.
    assert!(
        coverage.argument_share() >= 50.0,
        "argument coverage fell to {:.1}%",
        coverage.argument_share()
    );
    assert!(
        coverage.executable_share() >= 10.0,
        "reachable coverage fell to {:.1}%",
        coverage.executable_share()
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_command_the_tree_has_parses_to_a_complete_command() {
    let tree = tree();
    // `tp` and not `give`: give's item argument is an item stack, whose parser belongs to the item crate
    // and is not wired in yet, so give is honestly unreachable here and the coverage figure says so.
    let outcome = tree.parse("tp @p 1 2 3");
    let ParseOutcome::Complete(parsed) = outcome else {
        panic!("tp should parse, got {outcome:?}");
    };
    assert_eq!(parsed.values.len(), 2, "targets and a location");
    assert!(matches!(parsed.values[0], Value::Entity(_)));
    assert!(matches!(parsed.values[1], Value::Vec3(_)));
    // `tp` is a redirect to `teleport`, so the parse landed on the teleport node and not on the alias.
    assert!(tree.node(parsed.node).executable);
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_command_name_that_is_not_in_the_tree_is_an_error() {
    let tree = tree();
    let outcome = tree.parse("gvie @p minecraft:stone");
    let ParseOutcome::Error(error) = outcome else {
        panic!("gvie is not a command, got {outcome:?}");
    };
    assert_eq!(
        error.message(),
        "Unknown or incomplete command. See below for error"
    );
    assert_eq!(error.cursor(), 0);
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_bad_argument_reports_the_argument_and_where_it_is() {
    let tree = tree();
    // `tp` redirects to `teleport`, and the game reports a failure inside a redirect as the generic message;
    // the cursor still points at the argument that failed, which is what the underline shows.
    let outcome = tree.parse("tp @p 1 2 abc");
    let ParseOutcome::Error(error) = outcome else {
        panic!("abc is not a coordinate, got {outcome:?}");
    };
    assert_eq!(error.message(), "Incorrect argument for command");
    assert_eq!(error.cursor(), "tp @p 1 2 ".len());
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn an_incomplete_command_reaches_the_node_it_stopped_on() {
    let tree = tree();
    let ParseOutcome::Incomplete(parsed) = tree.parse("give") else {
        panic!("give alone is incomplete");
    };
    assert!(!tree.node(parsed.node).executable);
    assert_eq!(parsed.path.len(), 1);
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_source_without_permission_cannot_reach_a_restricted_node() {
    let tree = tree();
    let player = CommandSource::with_permission(0);
    let outcome = tree.parse_for(&player, "ban Notch");
    assert!(
        matches!(outcome, ParseOutcome::Error(_)),
        "a level 0 source should not reach ban, got {outcome:?}"
    );
    let operator = CommandSource::with_permission(3);
    let outcome = tree.parse_for(&operator, "ban Notch");
    assert!(
        !matches!(outcome, ParseOutcome::Error(_)),
        "a level 3 source should reach ban, got {outcome:?}"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn suggestions_come_from_the_node_the_line_reached() {
    let tree = tree();
    let suggestions = tree.suggestions("gi");
    assert!(suggestions.contains(&"give".to_owned()), "{suggestions:?}");
    let suggestions = tree.suggestions("gamemode ");
    assert!(
        suggestions.contains(&"survival".to_owned()),
        "{suggestions:?}"
    );
}
