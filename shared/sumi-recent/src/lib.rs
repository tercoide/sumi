//! The files opened lately (Gambas' `FilesLastOpen1` to `FilesLastOpen10` of `config.json`), the last first.
//! Each program says its configuration folder; the file is read each time, because two windows of the same
//! program add to the same list, and what else `config.json` holds is kept.

use serde_json::{Map, Value};
use std::path::Path;

/// The most files the list keeps.
pub const RECENT_FILES: usize = 10;

/// The files opened lately, the last first.
pub fn recent_files(config_dir: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(config_dir.join("config.json")).unwrap_or_default();
    recent_from_json(&serde_json::from_str(&text).unwrap_or(Value::Null))
}

pub fn recent_from_json(v: &Value) -> Vec<String> {
    (1..=RECENT_FILES).filter_map(|i| v.get(format!("FilesLastOpen{i}")).and_then(Value::as_str)).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// The list with `path` first: moved there if it was in it, else added, the oldest dropped (`AddFilesOpen`).
pub fn with_recent(mut list: Vec<String>, path: &str) -> Vec<String> {
    list.retain(|p| p != path);
    list.insert(0, path.to_string());
    list.truncate(RECENT_FILES);
    list
}

/// Puts `path` first in the recent files, keeping the rest of `config.json`.
pub fn add_recent(config_dir: &Path, path: &str) -> Result<(), String> {
    set_recent(config_dir, &with_recent(recent_files(config_dir), path))
}

/// Writes the list (a temporary file renamed, so a crash does not leave `config.json` cut).
pub fn set_recent(config_dir: &Path, list: &[String]) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let path = config_dir.join("config.json");
    let mut map = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Map<String, Value>>(&t).ok()).unwrap_or_default();
    for i in 1..=RECENT_FILES {
        map.insert(format!("FilesLastOpen{i}"), Value::String(list.get(i - 1).cloned().unwrap_or_default()));
    }
    let text = serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())?;
    let tmp = config_dir.join("config.json.part");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// The name shown for a file in a menu: the file's own name.
pub fn display_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sumi-recent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn last_first_without_repeats_and_ten_at_most() {
        let l = recent_from_json(&json!({"FilesLastOpen1": "a", "FilesLastOpen2": "", "FilesLastOpen3": "b"}));
        assert_eq!(l, ["a", "b"]);
        assert_eq!(with_recent(l.clone(), "b"), ["b", "a"]);
        let many: Vec<String> = (0..RECENT_FILES).map(|i| i.to_string()).collect();
        let l = with_recent(many, "new");
        assert_eq!((l.len(), l[0].as_str(), l[RECENT_FILES - 1].as_str()), (RECENT_FILES, "new", "8"));
    }

    #[test]
    fn it_is_kept_in_config_json_with_the_rest() {
        let d = tmp("keep");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("config.json"), r#"{"TextureFolders": ["/x"], "FilesLastOpen1": "old"}"#).unwrap();
        add_recent(&d, "/a/b.ce5").unwrap();
        add_recent(&d, "/a/c.ce5").unwrap();
        add_recent(&d, "/a/b.ce5").unwrap();
        assert_eq!(recent_files(&d), ["/a/b.ce5", "/a/c.ce5", "old"]);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(d.join("config.json")).unwrap()).unwrap();
        assert_eq!(v["TextureFolders"][0], "/x", "the other settings stay");
        assert!(!d.join("config.json.part").exists());
        assert_eq!(display_name("/a/b.ce5"), "b.ce5");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_or_broken_file_gives_an_empty_list() {
        let d = tmp("none");
        assert!(recent_files(&d).is_empty());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("config.json"), "{not json").unwrap();
        assert!(recent_files(&d).is_empty());
        add_recent(&d, "/z").unwrap(); // a broken config.json is replaced
        assert_eq!(recent_files(&d), ["/z"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
