//! The reader against documents shaped like the game's, and against the failure modes that would make a
//! specification silently incomplete.

use std::collections::BTreeMap;

use ds_json::Value;
use ds_worldgen_vanilla::{
    DensityFunctions, Error, load_noise_definitions, load_noise_settings, summarise_resolved,
};

fn parse(text: &str) -> Value {
    ds_json::parse(text).expect("a valid document")
}

fn settings(router: &str) -> ds_worldgen_vanilla::NoiseSettings {
    let document = parse(&format!(
        r#"{{ "sea_level": 63, "noise": {{ "min_y": -64, "height": 384 }}, "noise_router": {router} }}"#
    ));
    let router = document
        .get("noise_router")
        .and_then(Value::as_object)
        .expect("router")
        .clone();
    ds_worldgen_vanilla::NoiseSettings {
        id: "test".to_owned(),
        sea_level: 63,
        min_y: -64,
        height: 384,
        router,
        document,
    }
}

fn functions(documents: &[(&str, &str)]) -> DensityFunctions {
    let mut map = BTreeMap::new();
    for (id, text) in documents {
        map.insert((*id).to_owned(), parse(text));
    }
    DensityFunctions::from_documents(map)
}

#[test]
fn a_reference_is_followed_and_counted_once_per_occurrence() {
    let functions = functions(&[(
        "minecraft:overworld/depth",
        r#"{ "type": "minecraft:add",
             "argument1": { "type": "minecraft:noise", "noise": "minecraft:offset" },
             "argument2": { "type": "minecraft:y_clamped_gradient", "from_y": -64, "to_y": 320 } }"#,
    )]);
    let settings = settings(r#"{ "depth": "minecraft:overworld/depth" }"#);
    let summary = summarise_resolved(&settings, &functions);
    assert_eq!(summary.outputs, 1);
    assert_eq!(summary.nodes, 3, "add, noise and gradient");
    assert_eq!(summary.functions_reached.len(), 1);
    assert_eq!(
        summary.noises,
        ["minecraft:offset".to_owned()].into_iter().collect()
    );
    assert!(summary.unresolved.is_empty());
}

#[test]
fn a_bare_name_is_a_builtin_rather_than_a_missing_file() {
    let settings = settings(
        r#"{ "depth": "y", "slide": { "type": "minecraft:add", "argument1": "interpolate_linear" } }"#,
    );
    let summary = summarise_resolved(&settings, &DensityFunctions::default());
    assert!(
        summary.unresolved.is_empty(),
        "a built-in is not an unresolved reference"
    );
    assert_eq!(summary.builtins.len(), 2);
}

#[test]
fn a_reference_the_pack_does_not_define_is_reported() {
    let settings = settings(r#"{ "depth": "minecraft:overworld/missing" }"#);
    let summary = summarise_resolved(&settings, &DensityFunctions::default());
    assert_eq!(
        summary.unresolved,
        ["minecraft:overworld/missing".to_owned()]
            .into_iter()
            .collect()
    );
}

#[test]
fn a_cycle_terminates() {
    let functions = functions(&[
        (
            "minecraft:a",
            r#"{ "type": "minecraft:add", "argument1": "minecraft:b", "argument2": 1 }"#,
        ),
        (
            "minecraft:b",
            r#"{ "type": "minecraft:mul", "argument1": "minecraft:a", "argument2": 1 }"#,
        ),
    ]);
    let settings = settings(r#"{ "depth": "minecraft:a" }"#);
    let summary = summarise_resolved(&settings, &functions);
    assert_eq!(
        summary.nodes, 2,
        "each node is counted once on the path that reaches it"
    );
}

#[test]
fn noise_definitions_are_read_in_both_the_new_and_the_old_shape() {
    let dir = std::env::temp_dir().join(format!("ds-noise-definitions-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary directory");
    std::fs::write(
        dir.join("modern.json"),
        r#"{ "base_octave": -9, "octave_count": 3, "base_amplitude": 0.9,
             "amplitude_modifiers": [1.0, 2.0, 3.0] }"#,
    )
    .expect("write");
    std::fs::write(
        dir.join("legacy.json"),
        r#"{ "firstOctave": -7, "amplitudes": [0.5, 0.25] }"#,
    )
    .expect("write");
    let definitions = load_noise_definitions(&dir).expect("definitions");
    assert_eq!(definitions.len(), 2);
    let modern = definitions
        .iter()
        .find(|entry| entry.id == "minecraft:modern")
        .expect("modern");
    assert_eq!(modern.base_octave, -9);
    assert_eq!(modern.octave_count, 3);
    assert_eq!(modern.base_amplitude, 0.9);
    assert_eq!(modern.amplitude_modifiers, vec![1.0, 2.0, 3.0]);
    let legacy = definitions
        .iter()
        .find(|entry| entry.id == "minecraft:legacy")
        .expect("legacy");
    assert_eq!(legacy.base_octave, -7);
    assert_eq!(legacy.octave_count, 2);
    assert_eq!(legacy.amplitude_modifiers, vec![0.5, 0.25]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_settings_file_without_a_router_is_an_error_rather_than_an_empty_router() {
    let dir = std::env::temp_dir().join(format!("ds-noise-settings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary directory");
    let path = dir.join("broken.json");
    std::fs::write(
        &path,
        r#"{ "sea_level": 63, "noise": { "min_y": -64, "height": 384 } }"#,
    )
    .expect("write");
    let error = load_noise_settings(&path).expect_err("a settings file with no router");
    assert!(matches!(error, Error::Missing("noise_router")));
    std::fs::remove_dir_all(&dir).ok();
}
