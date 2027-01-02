//! The parser against the game's own answers.
//!
//! `fixtures/vanilla-26.4.1/command-oracle.tsv` is what the official server said about every line of
//! `tests/corpus.txt`: whether it parsed, and if not, the message it printed. The rows are produced by
//! `scripts/command-oracle.sh`, so the table is the game's output and not anyone's recollection of it.
//!
//! Three kinds of row, and the test treats them differently because they are different claims:
//!
//! - the game parsed it, so this crate must too;
//! - the game refused it with one of its parse messages, so this crate must refuse it with the same message;
//! - the game refused it after parsing, because the id it names is not in a registry or the component is
//!   malformed ("Can't find element ...", "Unknown block type ..."). Those are not parsing, and this crate
//!   has no registries to consult, so the requirement there is only that the line parses.
//!
//! The remaining disagreements are listed by the test when it runs, so the number has a reason attached:
//! argument types this crate has not implemented yet, and the game's generic message inside a redirect.
//!
//! The console's error display truncates a long input and always puts its marker at the end of what it
//! echoed, so the table carries the message but not the cursor. Cursor parity needs a different instrument,
//! namely a harness that drives the game's own dispatcher and reads the exception it throws. Until there is
//! one, this file does not claim it.

use std::path::PathBuf;

use ds_command::Tree;
use ds_command::dispatcher::ParseOutcome;
use ds_command::report::ReportTree;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/vanilla-26.4.1")
        .join(name)
}

fn tree() -> Tree {
    ReportTree::load(&fixture("commands.json")).expect("the command report loads")
}

/// The messages the game uses when a line fails to parse, as opposed to when it parses and then fails.
const PARSE_MESSAGES: &[&str] = &[
    "Unknown or incomplete command. See below for error",
    "Incorrect argument for command",
    "Expected whitespace to end one argument, but found trailing data",
    "Expected double",
    "Expected float",
    "Expected integer",
    "Expected long",
    "Expected boolean",
    "Unclosed quoted string",
    "Expected quote to start a string",
    "Invalid integer",
    "Invalid double",
    "Invalid float",
    "Invalid long",
    "Invalid boolean",
    "Integer must not be",
    "Double must not be",
    "Float must not be",
    "Long must not be",
    "Unknown game mode",
    "Unknown color",
    "Unknown selector type",
    "Unknown option",
    "Expected end of options",
    "Expected value for option",
    "Only one entity is allowed",
    "Only one player is allowed",
    "Only players may be affected",
    "Invalid name or UUID",
    "Expected a coordinate",
    "Expected a block position",
    "Cannot mix world and local coordinates",
    "Incomplete (expected",
    "Expected value or range of values",
    "Only whole numbers are allowed",
    "Min cannot be bigger than max",
    "The tick count must not be less than",
    "The tick count must be non-negative",
    "Invalid unit",
    "Invalid UUID",
    "Invalid ID",
    "Invalid hex color code",
    "Invalid value",
    "Unknown display slot",
    "Unknown swing animation type",
    "Invalid entity anchor position",
];

fn is_parse_message(message: &str) -> bool {
    PARSE_MESSAGES
        .iter()
        .any(|prefix| message.starts_with(prefix))
}

struct Row {
    input: String,
    verdict: String,
    message: String,
}

fn rows() -> Vec<Row> {
    let text = std::fs::read_to_string(fixture("command-oracle.tsv")).expect("the oracle table");
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let mut fields = line.split('\t');
            Row {
                input: fields.next().unwrap_or_default().to_owned(),
                verdict: fields.next().unwrap_or_default().to_owned(),
                message: fields.next().unwrap_or_default().to_owned(),
            }
        })
        .collect()
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh and scripts/command-oracle.sh"]
fn the_parser_answers_the_way_the_server_does() {
    let tree = tree();
    let rows = rows();
    assert!(
        rows.len() > 100,
        "the oracle table has {} rows, which is too few to mean anything",
        rows.len()
    );
    let mut agreed = 0;
    let mut disagreements: Vec<String> = Vec::new();
    for row in &rows {
        let ours = tree.parse(&row.input);
        let (our_verdict, our_message) = match &ours {
            ParseOutcome::Complete(_) => ("parsed", String::new()),
            ParseOutcome::Incomplete(_) => (
                "refused",
                "Unknown or incomplete command. See below for error".to_owned(),
            ),
            ParseOutcome::Error(error) => ("refused", error.message()),
        };
        let expected = if row.verdict == "ok" || !is_parse_message(&row.message) {
            ("parsed", String::new())
        } else {
            ("refused", row.message.clone())
        };
        if our_verdict == expected.0 && (our_verdict == "parsed" || our_message == expected.1) {
            agreed += 1;
        } else {
            disagreements.push(format!(
                "{:<44} the game: {:<20} ours: {}",
                row.input,
                if expected.0 == "parsed" {
                    "parsed".to_owned()
                } else {
                    expected.1.clone()
                },
                if our_verdict == "parsed" {
                    "parsed".to_owned()
                } else {
                    our_message
                }
            ));
        }
    }
    let share = f64::from(agreed) * 100.0 / (rows.len() as f64);
    println!("agreement: {agreed} of {} lines ({share:.1}%)", rows.len());
    for line in &disagreements {
        println!("  {line}");
    }
    // The floor is the measured figure rounded down. It moves up when a difference is fixed, never down.
    assert!(share >= 82.0, "agreement fell to {share:.1}%");
}
