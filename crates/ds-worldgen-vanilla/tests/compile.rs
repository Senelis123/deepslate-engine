//! The compiled tree must agree with the interpreter, node for node: a faster evaluator that computes
//! something else is worse than the slow one.

use std::collections::BTreeMap;

use ds_json::Value;
use ds_worldgen_vanilla::DensityFunctions;
use ds_worldgen_vanilla::compile::{compile, eval};
use ds_worldgen_vanilla::density::{Context, evaluate};
use ds_worldgen_vanilla::{NoiseDefinition, NoiseSet};

fn parse(text: &str) -> Value {
    ds_json::parse(text).expect("a valid document")
}

fn fields() -> NoiseSet {
    NoiseSet::from_definitions(
        11,
        &[
            NoiseDefinition {
                id: "minecraft:offset".to_owned(),
                base_octave: -3,
                base_amplitude: 1.0,
                octave_count: 2,
                amplitude_modifiers: vec![1.0, 0.5],
            },
            NoiseDefinition {
                id: "minecraft:shift".to_owned(),
                base_octave: -2,
                base_amplitude: 1.0,
                octave_count: 1,
                amplitude_modifiers: vec![1.0],
            },
        ],
    )
}

fn compare(document: &str) {
    let functions = DensityFunctions::default();
    let noises = fields();
    let node = parse(document);
    let compiled = compile(&node, &functions, &noises).expect("compiles");
    for x in [-3.5_f64, 0.0, 1.5, 16.0] {
        for y in [-64.0_f64, 0.0, 63.5] {
            for z in [-7.0_f64, 0.0, 3.25] {
                let interpreted = evaluate(
                    &node,
                    &Context {
                        x,
                        y,
                        z,
                        functions: &functions,
                        noises: Some(&noises),
                    },
                )
                .expect("evaluates");
                let compiled_value = eval(&compiled, x, y, z, &noises);
                assert!(
                    (interpreted - compiled_value).abs() < 1e-12,
                    "at {x},{y},{z}: interpreted {interpreted}, compiled {compiled_value}"
                );
            }
        }
    }
}

#[test]
fn arithmetic_agrees_with_the_interpreter() {
    compare(
        r#"{ "type": "minecraft:add", "left": { "type": "minecraft:mul", "left": "y", "right": 2.0 },
        "right": { "type": "minecraft:sub", "left": "x", "right": "z" } }"#,
    );
    compare(
        r#"{ "type": "minecraft:clamp", "input": { "type": "minecraft:square", "input": "y" },
        "min": -10.0, "max": 10.0 }"#,
    );
    compare(
        r#"{ "type": "minecraft:squeeze", "input": { "type": "minecraft:gradient", "axis": "y",
        "from_coordinate": -64, "to_coordinate": 320, "from_value": 1.0, "to_value": -1.0 } }"#,
    );
}

#[test]
fn control_flow_agrees_with_the_interpreter() {
    compare(
        r#"{ "type": "minecraft:range_choice", "input": "y", "min_inclusive": 0.0, "max_exclusive": 64.0,
        "when_in_range": 1.0, "when_out_of_range": -1.0 }"#,
    );
    compare(
        r#"{ "type": "minecraft:interval_select", "input": "y", "thresholds": [0.0, 64.0],
        "functions": [1.0, 2.0, 3.0] }"#,
    );
    compare(
        r#"{ "type": "minecraft:slice", "axis": "y", "coordinate": 0.0,
        "input": { "type": "minecraft:add", "left": "x", "right": 5.0 } }"#,
    );
    compare(r#"{ "type": "minecraft:upscale", "x": 2, "y": 0, "z": 2, "input": "y" }"#);
}

#[test]
fn noise_and_splines_agree_with_the_interpreter() {
    compare(
        r#"{ "type": "minecraft:noise", "noise": "minecraft:offset",
        "shift_x": { "type": "minecraft:shift_a", "noise": "minecraft:shift" },
        "shift_z": { "type": "minecraft:shift_b", "noise": "minecraft:shift" },
        "xz_scale": 0.25, "y_scale": 0.125 }"#,
    );
    compare(
        r#"{ "type": "minecraft:spline", "spline": { "coordinate": "y",
        "points": [
            { "location": -64.0, "derivative": 0.1, "value": 0.0 },
            { "location": 0.0, "derivative": 0.0, "value": { "type": "minecraft:noise",
                "noise": "minecraft:offset", "shift_x": 0.0, "shift_z": 0.0,
                "xz_scale": 1.0, "y_scale": 1.0 } },
            { "location": 320.0, "derivative": -0.1, "value": 1.0 }
        ] } }"#,
    );
}

#[test]
fn a_reference_is_resolved_at_compile_time() {
    let mut documents = BTreeMap::new();
    documents.insert(
        "minecraft:overworld/depth".to_owned(),
        parse(r#"{ "type": "minecraft:add", "left": "y", "right": 0.5 }"#),
    );
    let functions = DensityFunctions::from_documents(documents);
    let noises = fields();
    let node = parse(r#""minecraft:overworld/depth""#);
    let compiled = compile(&node, &functions, &noises).expect("compiles");
    assert_eq!(eval(&compiled, 0.0, 10.0, 0.0, &noises), 10.5);
}

#[test]
fn an_unknown_node_is_refused_when_compiling_rather_than_halfway_down_a_column() {
    let functions = DensityFunctions::default();
    let noises = fields();
    let node = parse(r#"{ "type": "minecraft:old_blended_noise", "xz_scale": 0.25 }"#);
    assert!(compile(&node, &functions, &noises).is_err());
}
