//! Report the shape of a worldgen data pack.
//!
//! Usage: cargo run -q -p ds-worldgen-vanilla --example summarise -- <pack>/data/minecraft/worldgen

use std::path::PathBuf;

use ds_worldgen_vanilla::{
    DensityFunctions, load_noise_definitions, load_noise_settings, summarise_resolved,
};

fn main() {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: summarise <pack>/data/minecraft/worldgen");
        return;
    };
    let root = PathBuf::from(root);
    let definitions = load_noise_definitions(&root.join("noise")).expect("noise definitions");
    println!("noise definitions: {}", definitions.len());
    let mut octaves = 0_usize;
    for definition in &definitions {
        octaves += definition.amplitudes.len();
        // The amplitude values are the game's data rather than a fact about its structure, so this report
        // gives the octave count and the starting octave and leaves the constants in the pack.
        println!(
            "  {}: first_octave {} octaves {}",
            definition.id,
            definition.first_octave,
            definition.amplitudes.len()
        );
    }
    println!("total octaves: {octaves}");

    let functions =
        DensityFunctions::load(&root.join("density_function")).expect("density functions");
    println!("density functions defined: {}", functions.len());

    let settings_dir = root.join("noise_settings");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&settings_dir)
        .expect("noise settings directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|extension| extension.to_str()) == Some("json"))
        .collect();
    paths.sort();
    for path in paths {
        let settings = load_noise_settings(&path).expect("noise settings");
        let summary = summarise_resolved(&settings, &functions);
        println!(
            "{}: min_y {} height {} sea_level {} outputs {} nodes {} deepest {} noises {}",
            settings.id,
            settings.min_y,
            settings.height,
            settings.sea_level,
            summary.outputs,
            summary.nodes,
            summary.deepest,
            summary.noises.len()
        );
        println!("    functions reached: {}", summary.functions_reached.len());
        if !summary.unresolved.is_empty() {
            println!(
                "    UNRESOLVED: {}",
                summary
                    .unresolved
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        for (kind, count) in &summary.node_types {
            println!("    {kind}: {count}");
        }
        println!(
            "    uses: {}",
            summary
                .noises
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
        let mut outputs: Vec<&String> = settings.router.keys().collect();
        outputs.sort();
        println!(
            "    router outputs: {}",
            outputs
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}
