//! Read every surface rule file in a data pack and say what it found.
//!
//! The point is not the numbers: it is that a pack with a rule or a condition this code cannot read fails here,
//! loudly, rather than at generation time.

use std::path::{Path, PathBuf};

use ds_worldgen_vanilla::surface::{Rule, RuleRef, Rules, Test, insert};

fn walk(dir: &Path, root: &Path, rules: &mut Rules) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(&path, root, rules)?;
            continue;
        }
        if path.extension().and_then(std::ffi::OsStr::to_str) != Some("json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let value = ds_json::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let id = format!(
            "minecraft:{}",
            relative
                .with_extension("")
                .display()
                .to_string()
                .replace('\\', "/")
        );
        insert(rules, &id, &value).map_err(|e| format!("{id}: {e}"))?;
    }
    Ok(())
}

fn count_rule(rule: &Rule, counts: &mut std::collections::BTreeMap<String, usize>) {
    match rule {
        Rule::Sequence(items) => {
            *counts.entry("sequence".to_owned()).or_default() += 1;
            for item in items {
                count_ref(item, counts);
            }
        }
        Rule::Condition { test, then_run } => {
            *counts.entry("condition".to_owned()).or_default() += 1;
            count_test(test, counts);
            count_ref(then_run, counts);
        }
        Rule::Block(_) => {
            *counts.entry("block".to_owned()).or_default() += 1;
        }
        Rule::OreVein => {
            *counts.entry("ore_vein_rule".to_owned()).or_default() += 1;
        }
        Rule::Bandlands => {
            *counts.entry("bandlands_rule".to_owned()).or_default() += 1;
        }
    }
}

fn count_ref(item: &RuleRef, counts: &mut std::collections::BTreeMap<String, usize>) {
    if let RuleRef::Inline(rule) = item {
        count_rule(rule, counts);
    }
}

fn count_test(test: &Test, counts: &mut std::collections::BTreeMap<String, usize>) {
    let name = match test {
        Test::Named(_) => "named",
        Test::Biome(_) => "biome",
        Test::NoiseThreshold { .. } => "noise_threshold",
        Test::YAbove { .. } => "y_above",
        Test::StoneDepth { .. } => "stone_depth",
        Test::Water { .. } => "water",
        Test::Not(inner) => {
            count_test(inner, counts);
            "not"
        }
        Test::Hole => "hole",
        Test::Steep => "steep",
        Test::VerticalGradient { .. } => "vertical_gradient",
        Test::AbovePreliminarySurface => "above_preliminary_surface",
        Test::Bandlands => "bandlands",
        Test::OreVein => "ore_vein",
    };
    *counts.entry(name.to_owned()).or_default() += 1;
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert_eq!(args.len(), 1, "usage: surface-summary <material_rule dir>");
    let root = PathBuf::from(&args[0]);
    let mut rules = Rules::new();
    walk(&root, &root, &mut rules).expect("the pack reads");
    let mut counts = std::collections::BTreeMap::new();
    for rule in rules.values() {
        count_rule(rule, &mut counts);
    }
    println!("{} named rules", rules.len());
    for (name, count) in counts {
        println!("{count:5}  {name}");
    }
}
