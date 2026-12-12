use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn registry() -> PathBuf {
    root().join("registry/standards/data_dictionary")
}

fn subset_bytes() -> Vec<u8> {
    fs::read(registry().join("data-dictionary-2.1-subset.json")).unwrap()
}

#[test]
fn subset_header_names_the_pinned_source() {
    let subset: Value = serde_json::from_slice(&subset_bytes()).unwrap();
    assert_eq!(
        subset["header"]["commit"],
        "34687f05059ca8a19134f83b5285fe2123fc95ad"
    );
    assert_eq!(
        subset["header"]["sha256"],
        "ff2ba0eea7c1812edec5f360afb643b4a8dfcfcf9c3b6ca2c0fbf675df2b2559"
    );
    assert_eq!(
        subset["header"]["source_url"],
        "https://raw.githubusercontent.com/RESOStandards/transport/34687f05059ca8a19134f83b5285fe2123fc95ad/references/dd/json/dd-2.1.json"
    );
}

#[test]
fn every_routed_field_and_lookup_is_in_the_subset() {
    let subset: Value = serde_json::from_slice(&subset_bytes()).unwrap();
    let routing: toml::Value =
        toml::from_str(&fs::read_to_string(registry().join("routing.toml")).unwrap()).unwrap();
    for section in ["route", "not_a_fact", "not_stored"] {
        for rule in routing[section].as_array().unwrap() {
            let name = rule["data_dictionary_field"].as_str().unwrap();
            let resource = rule
                .get("resource")
                .and_then(toml::Value::as_str)
                .unwrap_or("Property");
            let field = subset["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|field| field["resource"] == resource && field["name"] == name)
                .unwrap_or_else(|| panic!("Missing {resource}.{name}"));
            if let Some(lookup) = field["lookup"].as_str() {
                assert!(subset["lookups"][lookup]["values"].is_array(), "{lookup}");
            }
        }
    }
    for section in ["refused_value", "excluded_value"] {
        for rule in routing[section].as_array().unwrap() {
            let lookup = rule["lookup"].as_str().unwrap();
            let key = rule["key"].as_str().unwrap();
            assert!(
                subset["lookups"][lookup]["values"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|value| value["snake_key"] == key),
                "{lookup}.{key}"
            );
        }
    }
}

#[test]
#[ignore = "requires network access"]
fn regeneration_is_stable() {
    let committed = subset_bytes();
    for _ in 0..2 {
        assert!(
            Command::new(env!("CARGO_BIN_EXE_xtask"))
                .arg("gen-standards")
                .current_dir(root())
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(subset_bytes(), committed);
    }
}
