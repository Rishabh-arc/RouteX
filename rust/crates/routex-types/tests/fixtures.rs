use std::fs;
use std::path::{Path, PathBuf};

use routex_types::fixture::{fixture, fixture_root};
use serde_json::Value;

fn collect_json(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|err| panic!("read {}: {err}", dir.display())) {
        let path = entry.expect("fixture entry").path();
        if path.is_dir() {
            collect_json(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "json") {
            files.push(path);
        }
    }
}

#[test]
fn every_fixture_has_input_and_expected() {
    let root = fixture_root();
    let mut files = Vec::new();
    collect_json(&root, &mut files);
    files.sort();
    assert!(!files.is_empty(), "no fixtures under {}", root.display());
    for path in files {
        let text = fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&text)
            .unwrap_or_else(|err| panic!("{} is not JSON: {err}", path.display()));
        assert!(value.is_object(), "{} is not a JSON object", path.display());
        assert!(
            value.get("input").is_some(),
            "{} has no input",
            path.display()
        );
        assert!(
            value.get("expected").is_some(),
            "{} has no expected",
            path.display()
        );
    }
}

#[test]
fn loader_reads_a_fixture_by_directory_and_name() {
    let value = fixture("lines", "empty_input");
    assert_eq!(value["input"], serde_json::json!([]));
    assert_eq!(value["expected"], serde_json::json!([]));
    assert_eq!(value["operation"], "normalize_lines");
}
