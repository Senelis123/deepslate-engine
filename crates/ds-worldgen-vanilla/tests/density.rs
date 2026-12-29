//! The interpreter for the nodes that need no noise.
//!
//! These are hand-computed values, not values from the game: they check that the interpreter implements the
//! formulas the format defines, which is a different claim from "matches vanilla terrain" and must not be
//! confused with it.

use std::collections::BTreeMap;

use ds_json::Value;
use ds_worldgen_vanilla::DensityFunctions;
use ds_worldgen_vanilla::density::{Context, EvalError, evaluate};

fn parse(text: &str) -> Value {
    ds_json::parse(text).expect("a valid document")
}

fn context(functions: &DensityFunctions, x: f64, y: f64, z: f64) -> Context<'_> {
    Context { x, y, z, functions }
}

fn evaluate_str(node: &str, x: f64, y: f64, z: f64) -> Result<f64, EvalError> {
    let functions = DensityFunctions::default();
    evaluate(&parse(node), &context(&functions, x, y, z))
}

#[test]
fn constants_and_the_builtin_y() {
    assert_eq!(evaluate_str("0.25", 0.0, 0.0, 0.0), Ok(0.25));
    assert_eq!(
        evaluate_str(
            r#"{ "type": "minecraft:constant", "argument": -3.5 }"#,
            0.0,
            0.0,
            0.0
        ),
        Ok(-3.5)
    );
    assert_eq!(evaluate_str(r#""y""#, 0.0, 64.0, 0.0), Ok(64.0));
}

#[test]
fn arithmetic_is_in_the_order_the_format_says() {
    let add = r#"{ "type": "minecraft:add", "argument1": 1.0, "argument2": 2.0 }"#;
    assert_eq!(evaluate_str(add, 0.0, 0.0, 0.0), Ok(3.0));
    let mul = r#"{ "type": "minecraft:mul", "argument1": 2.0, "argument2": -4.0 }"#;
    assert_eq!(evaluate_str(mul, 0.0, 0.0, 0.0), Ok(-8.0));
    let min = r#"{ "type": "minecraft:min", "argument1": 1.0, "argument2": -4.0 }"#;
    assert_eq!(evaluate_str(min, 0.0, 0.0, 0.0), Ok(-4.0));
    let max = r#"{ "type": "minecraft:max", "argument1": 1.0, "argument2": -4.0 }"#;
    assert_eq!(evaluate_str(max, 0.0, 0.0, 0.0), Ok(1.0));
}

#[test]
fn the_unary_shapes_follow_their_formulas() {
    let abs = r#"{ "type": "minecraft:abs", "argument": -2.5 }"#;
    assert_eq!(evaluate_str(abs, 0.0, 0.0, 0.0), Ok(2.5));
    let square = r#"{ "type": "minecraft:square", "argument": -3.0 }"#;
    assert_eq!(evaluate_str(square, 0.0, 0.0, 0.0), Ok(9.0));
    let cube = r#"{ "type": "minecraft:cube", "argument": -2.0 }"#;
    assert_eq!(evaluate_str(cube, 0.0, 0.0, 0.0), Ok(-8.0));
    // Negative values are halved, positive ones pass through.
    let half = r#"{ "type": "minecraft:half_negative", "argument": -3.0 }"#;
    assert_eq!(evaluate_str(half, 0.0, 0.0, 0.0), Ok(-1.5));
    let quarter = r#"{ "type": "minecraft:quarter_negative", "argument": 4.0 }"#;
    assert_eq!(evaluate_str(quarter, 0.0, 0.0, 0.0), Ok(4.0));
    // squeeze: v/2 - v^3/24, with the input clamped to [-1, 1] first.
    let squeeze = r#"{ "type": "minecraft:squeeze", "argument": 1.0 }"#;
    assert!((evaluate_str(squeeze, 0.0, 0.0, 0.0).unwrap() - (0.5 - 1.0 / 24.0)).abs() < 1e-12);
    let clamped = r#"{ "type": "minecraft:squeeze", "argument": 8.0 }"#;
    assert!((evaluate_str(clamped, 0.0, 0.0, 0.0).unwrap() - (0.5 - 1.0 / 24.0)).abs() < 1e-12);
}

#[test]
fn clamp_and_the_gradient() {
    let clamp = r#"{ "type": "minecraft:clamp", "input": 5.0, "min": -1.0, "max": 1.0 }"#;
    assert_eq!(evaluate_str(clamp, 0.0, 0.0, 0.0), Ok(1.0));
    let gradient = r#"{ "type": "minecraft:y_clamped_gradient",
        "from_y": -64, "to_y": 320, "from_value": 1.0, "to_value": -1.0 }"#;
    assert_eq!(evaluate_str(gradient, 0.0, -64.0, 0.0), Ok(1.0));
    assert_eq!(evaluate_str(gradient, 0.0, 320.0, 0.0), Ok(-1.0));
    assert_eq!(
        evaluate_str(gradient, 0.0, -100.0, 0.0),
        Ok(1.0),
        "below the bottom it holds"
    );
    // The midpoint of -64..320 is 128, where the value is zero.
    assert!((evaluate_str(gradient, 0.0, 128.0, 0.0).unwrap()).abs() < 1e-12);
}

#[test]
fn range_choice_picks_by_an_inclusive_minimum_and_an_exclusive_maximum() {
    let node = r#"{ "type": "minecraft:range_choice", "input": "y",
        "min_inclusive": 0.0, "max_exclusive": 64.0,
        "when_in_range": 10.0, "when_out_of_range": -10.0 }"#;
    assert_eq!(evaluate_str(node, 0.0, 0.0, 0.0), Ok(10.0));
    assert_eq!(evaluate_str(node, 0.0, 63.999, 0.0), Ok(10.0));
    assert_eq!(evaluate_str(node, 0.0, 64.0, 0.0), Ok(-10.0));
    assert_eq!(evaluate_str(node, 0.0, -1.0, 0.0), Ok(-10.0));
}

#[test]
fn a_reference_is_followed() {
    let mut documents = BTreeMap::new();
    documents.insert(
        "minecraft:overworld/depth".to_owned(),
        parse(r#"{ "type": "minecraft:add", "argument1": "y", "argument2": 0.5 }"#),
    );
    let functions = DensityFunctions::from_documents(documents);
    let node = parse(r#""minecraft:overworld/depth""#);
    let value = evaluate(&node, &context(&functions, 0.0, 10.0, 0.0)).expect("a value");
    assert_eq!(value, 10.5);
}

#[test]
fn what_is_not_implemented_is_named_rather_than_approximated() {
    // A noise leaf is the next piece of work; until it exists the interpreter must say so.
    let noise = r#"{ "type": "minecraft:noise", "noise": "minecraft:offset",
        "xz_scale": 1.0, "y_scale": 1.0 }"#;
    assert_eq!(
        evaluate_str(noise, 0.0, 0.0, 0.0),
        Err(EvalError::Unsupported("minecraft:noise".to_owned()))
    );
    let spline = r#"{ "type": "minecraft:spline", "spline": {} }"#;
    assert!(matches!(
        evaluate_str(spline, 0.0, 0.0, 0.0),
        Err(EvalError::Unsupported(_))
    ));
}

#[test]
fn a_missing_reference_is_an_error_not_a_zero() {
    let functions = DensityFunctions::default();
    let node = parse(r#""minecraft:overworld/nothing""#);
    assert_eq!(
        evaluate(&node, &context(&functions, 0.0, 0.0, 0.0)),
        Err(EvalError::Missing("minecraft:overworld/nothing".to_owned()))
    );
}
