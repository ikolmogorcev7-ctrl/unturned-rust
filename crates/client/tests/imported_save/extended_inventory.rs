//! Both the CLI and dashboard exercise the same temporary catalog.
//! No changes are made to the supplied profile or to the installed game.
use native_host::save::read_bounded;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let new = dst.join(entry.file_name());
        if kind.is_dir() {
            copy_dir(&entry.path(), &new)
        } else {
            assert!(kind.is_file(), "unexpected non-regular file in fixture");
            fs::copy(entry.path(), new).unwrap();
        }
    }
}

pub(super) fn value(path: &Path) -> Value {
    serde_json::from_slice(&read_bounded(path, 64 << 20).unwrap()).unwrap()
}

fn add_entry(items: &mut Value) {
    let key = "/definition/id";
    const EXTRA: u16 = 61089;
    let entries = items.as_array_mut().unwrap();
    assert!(
        entries
            .iter()
            .all(|i| i.pointer(key) != Some(&json!(EXTRA)))
    );
    let mut entry = entries
        .iter()
        .find(|i| i.pointer(key) == Some(&json!(69)))
        .unwrap()
        .clone();
    *entry.pointer_mut(key).unwrap() = json!(EXTRA);
    if let Some(name) = entry.get_mut("name") {
        *name = json!("Catalog extension fixture");
        entry["art_source"] = json!(69);
    }
    entries.push(entry);
}

pub(super) fn extend(profile: &Path, temp: &Path) -> PathBuf {
    let new = temp.join("extended");
    copy_dir(&profile.join("inventory"), &new);
    let path = new.join("inventory.json");
    let mut inv = value(&path);
    add_entry(&mut inv["catalog"]);
    let rules = new.join("rules.json");
    let mut doc = value(&rules);
    add_entry(&mut doc["catalog"]);
    fs::write(&rules, serde_json::to_vec(&doc).unwrap()).unwrap();
    inv["rules_sha256"] = json!(native_assets::source::sha256(&fs::read(&rules).unwrap()));
    fs::write(&path, serde_json::to_vec(&inv).unwrap()).unwrap();
    path
}
