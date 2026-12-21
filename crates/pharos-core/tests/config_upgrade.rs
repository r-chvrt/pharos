//! Upgrade guard: a config file written by Pharos 0.7.1 (the first public
//! release) must load in the current version without losing any setting.
//! The fixture sets every field to a non-default value, so a renamed, removed
//! or re-typed field shows up as a failure here instead of a silent reset.

use std::path::PathBuf;

use pharos_core::config::{load_config, save_config};
use pharos_core::models::AppConfig;
use serde_json::Value;

const FIXTURE_0_7_1: &str = include_str!("fixtures/config-0.7.1.json");

/// Every key and value of `expected` is present and equal in `actual`
/// (extra keys in `actual`, such as fields added later, are allowed).
fn assert_contains(expected: &Value, actual: &Value, path: &str) {
    match (expected, actual) {
        (Value::Object(want), Value::Object(got)) => {
            for (key, value) in want {
                let child = format!("{path}.{key}");
                let found = got
                    .get(key)
                    .unwrap_or_else(|| panic!("{child} disappeared after loading"));
                assert_contains(value, found, &child);
            }
        }
        (Value::Array(want), Value::Array(got)) => {
            assert_eq!(want.len(), got.len(), "{path}: list length changed");
            for (index, (w, g)) in want.iter().zip(got).enumerate() {
                assert_contains(w, g, &format!("{path}[{index}]"));
            }
        }
        _ => assert_eq!(expected, actual, "{path} changed after loading"),
    }
}

fn temp_config_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pharos-config-upgrade-{}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("config.json")
}

#[test]
fn fixture_sets_every_top_level_setting_away_from_its_default() {
    let fixture: Value = serde_json::from_str(FIXTURE_0_7_1).unwrap();
    let defaults = serde_json::to_value(AppConfig::default()).unwrap();
    for (key, default_value) in defaults.as_object().unwrap() {
        let value = fixture
            .get(key)
            .unwrap_or_else(|| panic!("fixture misses `{key}`: add it with a non-default value"));
        assert_ne!(
            value, default_value,
            "fixture keeps the default for `{key}`"
        );
    }
}

#[test]
fn config_from_0_7_1_loads_without_losing_settings() {
    let path = temp_config_path("load");
    std::fs::write(&path, FIXTURE_0_7_1).unwrap();

    let loaded = load_config(&path).expect("a 0.7.1 config must still parse");
    let fixture: Value = serde_json::from_str(FIXTURE_0_7_1).unwrap();
    assert_contains(&fixture, &serde_json::to_value(&loaded).unwrap(), "config");

    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn config_from_0_7_1_survives_a_save_and_reload() {
    let path = temp_config_path("roundtrip");
    std::fs::write(&path, FIXTURE_0_7_1).unwrap();

    let loaded = load_config(&path).unwrap();
    let saved = save_config(&path, &loaded).unwrap();
    let reloaded = load_config(&path).unwrap();
    assert_eq!(saved, loaded, "saving a 0.7.1 config must not normalise it");
    assert_eq!(
        reloaded, loaded,
        "a saved 0.7.1 config must reload identically"
    );

    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
