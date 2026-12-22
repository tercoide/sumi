//! Los archivos abiertos últimamente (`FilesLastOpen1` a `FilesLastOpen10` del `config.json` de Gambas), el último primero.
//! Cada programa dice su carpeta de configuración; el archivo se lee cada vez, porque dos ventanas del mismo programa
//! agregan a la misma lista, y lo demás que tiene `config.json` se conserva.

use serde_json::{Map, Value};
use std::path::Path;

/// La ruta absoluta y resuelta de `path` (o `path` si no existe). En Windows `canonicalize` da `\\\\?\\C:\\...`, que no
/// se debe guardar ni mostrar: se quita el prefijo (y `\\\\?\\UNC\\srv\\x` vuelve a `\\\\srv\\x`).
pub fn canonical(path: &Path) -> std::path::PathBuf {
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    strip_verbatim(&full)
}

fn strip_verbatim(p: &Path) -> std::path::PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        std::path::PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        std::path::PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

/// Lo más que guarda la lista.
pub const RECENT_FILES: usize = 10;

/// Los archivos abiertos últimamente, el último primero.
pub fn recent_files(config_dir: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(config_dir.join("config.json")).unwrap_or_default();
    recent_from_json(&serde_json::from_str(&text).unwrap_or(Value::Null))
}

// La lista desde un JSON ya leído: las claves FilesLastOpen1.. en orden, sin las vacías.
pub fn recent_from_json(v: &Value) -> Vec<String> {
    (1..=RECENT_FILES).filter_map(|i| v.get(format!("FilesLastOpen{i}")).and_then(Value::as_str)).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// La lista con `path` primero: movido allí si ya estaba, si no agregado, descartando el más viejo (`AddFilesOpen`).
pub fn with_recent(mut list: Vec<String>, path: &str) -> Vec<String> {
    list.retain(|p| p != path);
    list.insert(0, path.to_string());
    list.truncate(RECENT_FILES);
    list
}

/// Pone `path` primero entre los archivos recientes, conservando el resto de `config.json`.
pub fn add_recent(config_dir: &Path, path: &str) -> Result<(), String> {
    set_recent(config_dir, &with_recent(recent_files(config_dir), path))
}

/// Escribe la lista (un archivo temporal que se renombra, para que un fallo no deje `config.json` cortado).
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

/// El nombre que se muestra de un archivo en un menú: el nombre propio del archivo.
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
    fn verbatim_prefix_is_dropped() {
        assert_eq!(strip_verbatim(Path::new(r"\\?\C:\a\b.ce5")), Path::new(r"C:\a\b.ce5"));
        assert_eq!(strip_verbatim(Path::new(r"\\?\UNC\srv\x\b.ce5")), Path::new(r"\\srv\x\b.ce5"));
        assert_eq!(strip_verbatim(Path::new("/a/b.ce5")), Path::new("/a/b.ce5"));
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
