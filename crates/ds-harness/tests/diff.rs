use ds_harness::{KnownDifference, Observation, diff, parse_known_differences};

fn obs(path: &str, value: &str) -> Observation {
    Observation::new(path, value)
}

#[test]
fn identical_observations_pass() {
    let reference = vec![obs("block/0/0/0", "minecraft:stone"), obs("tick", "42")];
    let ours = reference.clone();
    let report = diff(&reference, &ours, &[]);
    assert!(report.passes());
    assert_eq!(report.compared, 2);
    assert_eq!(report.matched, 2);
    assert_eq!(report.documented.len(), 0);
}

#[test]
fn an_undocumented_difference_fails_the_run() {
    let reference = vec![obs("block/0/0/0", "minecraft:stone")];
    let ours = vec![obs("block/0/0/0", "minecraft:dirt")];
    let report = diff(&reference, &ours, &[]);
    assert!(!report.passes());
    assert_eq!(report.undocumented.len(), 1);
    assert_eq!(report.undocumented[0].reference, "minecraft:stone");
    assert_eq!(report.undocumented[0].ours, "minecraft:dirt");
    assert!(report.summary().contains("1 undocumented"));
}

#[test]
fn a_documented_difference_does_not_fail_the_run() {
    let reference = vec![obs("chunk/0/0/hash", "aaa")];
    let ours = vec![obs("chunk/0/0/hash", "bbb")];
    let known = vec![KnownDifference {
        path: "chunk/0/0/hash".to_owned(),
        reason: "chunk section order differs, compared by block identity instead".to_owned(),
    }];
    let report = diff(&reference, &ours, &known);
    assert!(report.passes());
    assert_eq!(report.documented.len(), 1);
    assert_eq!(report.stale.len(), 0);
}

#[test]
fn a_stale_exemption_is_reported() {
    let reference = vec![obs("a", "1")];
    let ours = vec![obs("a", "1")];
    let known = vec![KnownDifference {
        path: "a".to_owned(),
        reason: "was broken once".to_owned(),
    }];
    let report = diff(&reference, &ours, &known);
    assert!(report.passes());
    assert_eq!(report.stale, vec!["a".to_owned()]);
}

#[test]
fn a_missing_or_extra_path_is_a_difference() {
    let reference = vec![obs("present", "1"), obs("gone", "2")];
    let ours = vec![obs("present", "1"), obs("invented", "3")];
    let report = diff(&reference, &ours, &[]);
    assert!(!report.passes());
    let paths: Vec<&str> = report
        .undocumented
        .iter()
        .map(|m| m.path.as_str())
        .collect();
    assert_eq!(paths, vec!["gone", "invented"]);
    assert_eq!(report.undocumented[0].ours, "<missing>");
    assert_eq!(report.undocumented[1].reference, "<missing>");
}

#[test]
fn known_differences_must_be_well_formed() {
    let parsed = parse_known_differences(r#"[{"path":"a","reason":"because"}]"#).expect("valid");
    assert_eq!(parsed.len(), 1);
    assert!(parse_known_differences(r#"[{"path":"a"}]"#).is_err());
    assert!(parse_known_differences(r#"[{"path":"a","reason":"  "}]"#).is_err());
    assert!(parse_known_differences("{}").is_err());
    assert!(parse_known_differences("not json").is_err());
}
