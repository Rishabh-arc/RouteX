use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
}

/// Reads one fixture file without the `.json` extension and checks its envelope.
pub fn fixture(dir: &str, name: &str) -> Value {
    let path = fixture_root().join(dir).join(format!("{name}.json"));
    let text =
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let value: Value =
        serde_json::from_str(&text).unwrap_or_else(|err| panic!("parse {}: {err}", path.display()));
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
    value
}
