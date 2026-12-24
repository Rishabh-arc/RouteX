use std::collections::HashSet;

use routex_types::apps::{Pins, normalize_pins};
use routex_types::fixture::fixture;
use routex_types::lines::{LEGACY_KEYS, Line, migrate_settings, normalize_lines};
use routex_types::shares::shares_from_weights;
use serde_json::{Map, Value, json};

fn from_fixture(dir: &str, name: &str) -> Value {
    fixture(dir, name)
}

#[test]
fn empty_input_matches_go() {
    let doc = from_fixture("lines", "empty_input");
    let lines = normalize_lines(Some(&doc["input"]));
    assert_eq!(serde_json::to_value(lines).unwrap(), doc["expected"]);
}

#[test]
fn malformed_entries_match_go() {
    let doc = from_fixture("lines", "malformed_entries");
    let lines = normalize_lines(Some(&doc["input"]));
    assert_eq!(serde_json::to_value(lines).unwrap(), doc["expected"]);
}

#[test]
fn legacy_keys_match_go() {
    let doc = from_fixture("lines", "legacy_keys");
    let mut values: Map<String, Value> = doc["input"]["values"].as_object().unwrap().clone();
    let ids: Vec<String> = doc["input"]["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_string())
        .collect();
    let mut next = 0usize;
    let migration = migrate_settings(&mut values, || {
        let id = ids[next % ids.len()].clone();
        next += 1;
        id
    })
    .expect("legacy fixture migrates");
    assert_eq!(
        serde_json::to_value(&migration).unwrap(),
        doc["expected"]["migration"]
    );
    let migrated_lines = serde_json::to_value(&migration.lines).unwrap();
    let lines = normalize_lines(Some(&migrated_lines));
    assert_eq!(
        serde_json::to_value(lines).unwrap(),
        doc["expected"]["lines"]
    );
    assert!(
        values
            .keys()
            .all(|key| !LEGACY_KEYS.contains(&key.as_str()))
    );
}

#[test]
fn migration_leaves_current_lines_alone() {
    let mut values = json!({"lines": [{"id": "a1", "alias": "Ethernet"}], "mainAlias": "Old"})
        .as_object()
        .unwrap()
        .clone();
    let result = migrate_settings(&mut values, || "b2".to_string());
    assert!(result.is_none());
    assert!(values.contains_key("lines"));
    assert!(!values.contains_key("mainAlias"));
}

fn line(id: &str, weight: f64) -> Line {
    Line {
        id: id.to_string(),
        alias: id.to_string(),
        guid: None,
        label: id.to_string(),
        kind: None,
        metered: false,
        strict: false,
        cap: None,
        weight,
        vpn: false,
        only_chosen: None,
        fallback: None,
        proxy: None,
        addresses: Vec::new(),
        extra: Map::new(),
    }
}

#[test]
fn shares_use_equal_twentieths_and_weighted_totals() {
    let lines = vec![line("a", 3.0), line("b", 1.0)];
    let shares = shares_from_weights(&lines, &Map::new());
    assert_eq!(shares.len(), 2);
    assert_eq!(shares[0].id, "a");
    assert_eq!(shares[0].value, 0.75);
    assert_eq!(shares[1].id, "b");
    assert_eq!(shares[1].value, 0.25);
}

#[test]
fn shares_use_remainders_and_index_key_order() {
    let lines = vec![line("10", 1.0), line("2", 1.0), line("a", 1.0)];
    let shares = shares_from_weights(&lines, &Map::new());
    let ids: Vec<&str> = shares.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, vec!["2", "10", "a"]);
    let values: Vec<f64> = shares.iter().map(|s| s.value).collect();
    assert_eq!(values, vec![0.35, 0.35, 0.3]);
}

#[test]
fn shares_prefer_explicit_weights_and_clamp_negative_values() {
    let lines = vec![line("a", 1.0), line("b", 1.0)];
    let mut weights = Map::new();
    weights.insert("a".to_string(), json!(4));
    weights.insert("b".to_string(), json!(-10));
    let shares = shares_from_weights(&lines, &weights);
    assert_eq!(shares[0].value, 0.95);
    assert_eq!(shares[1].value, 0.05);
}

#[test]
fn pins_are_ordered_and_filtered_by_known_lines() {
    let doc = json!({"z": "a", "2": "b", "10": "missing", "": "a", "bad": "missing"});
    let ids: HashSet<String> = ["a", "b"].into_iter().map(str::to_string).collect();
    let pins = normalize_pins(Some(&doc), &ids);
    let got: Vec<(&str, &str)> = pins
        .iter()
        .map(|p| (p.path.as_str(), p.line_id.as_str()))
        .collect();
    assert_eq!(got, vec![("2", "b"), ("z", "a")]);
}

#[test]
fn pins_replace_in_place_and_serialize_as_an_object() {
    let mut pins = Pins::new();
    pins.set("C:\\A.exe", "a1");
    pins.set("C:\\B.exe", "b2");
    pins.set("C:\\A.exe", "c3");
    let value = serde_json::to_value(&pins).unwrap();
    assert_eq!(value, json!({"C:\\A.exe": "c3", "C:\\B.exe": "b2"}));
}

#[test]
fn invalid_pin_objects_are_dropped() {
    let doc = json!({"C:\\A.exe": 3});
    let ids: HashSet<String> = ["a1".to_string()].into_iter().collect();
    assert!(normalize_pins(Some(&doc), &ids).is_empty());
}
