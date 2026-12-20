//! The `.dims-proj` file: which sumi-struct3d model a project is about, the code set and the options used. The results
//! are not stored: they are calculated again from the model when the project is opened.
//!
//! Plain JSON, versioned. The model is referenced by a path relative to the project file when it can be (so a folder
//! with both moves as one); a custom code set is embedded, a built-in one is named by its id. Keys this version does not
//! know are kept when the file is saved again.

use crate::analysis::Settings;
use crate::code::CodeSet;
use dims_i18n::tr;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

pub const EXTENSION: &str = "dims-proj";
pub const FORMAT: &str = "sumi-dims";
/// The newest version this program understands.
pub const VERSION: u32 = 1;

pub fn is_project_path(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub format: String,
    pub version: u32,
    /// Path of the model, relative to the project file when possible.
    pub model: String,
    /// Id of a built-in code set; empty when `code_set` is given.
    #[serde(default)]
    pub code: String,
    /// A custom code set, embedded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_set: Option<CodeSet>,
    #[serde(default)]
    pub settings: Settings,
    /// One record per dimensioning the user asked to keep, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revisions: Vec<crate::revision::Revision>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// `to` as seen from the directory `from` (both made absolute against the current directory); `to` itself when they
/// share no root.
fn relative(from: &Path, to: &Path) -> PathBuf {
    let abs = |p: &Path| if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf()) };
    let (from, to) = (abs(from), abs(to));
    let clean = |p: &PathBuf| -> Vec<std::ffi::OsString> { p.components().filter(|c| !matches!(c, Component::CurDir)).map(|c| c.as_os_str().to_os_string()).collect() };
    let (a, b) = (clean(&from), clean(&to));
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        return to;
    }
    let mut out = PathBuf::new();
    for _ in common..a.len() {
        out.push("..");
    }
    for c in &b[common..] {
        out.push(c);
    }
    out
}

impl Project {
    /// A project for `model`, to be saved at `project_path`.
    pub fn new(project_path: &Path, model: &Path, code: &CodeSet, settings: &Settings) -> Project {
        let dir = project_path.parent().unwrap_or(Path::new("."));
        let builtin = CodeSet::by_id(&code.id).is_some_and(|b| &b == code);
        Project {
            format: FORMAT.into(),
            version: VERSION,
            model: relative(dir, model).to_string_lossy().replace('\\', "/"),
            code: if builtin { code.id.clone() } else { String::new() },
            code_set: if builtin { None } else { Some(code.clone()) },
            settings: settings.clone(),
            revisions: Vec::new(),
            extra: Default::default(),
        }
    }

    pub fn code(&self) -> Result<CodeSet, String> {
        match &self.code_set {
            Some(c) => Ok(c.clone()),
            None => CodeSet::by_id(&self.code).ok_or_else(|| tr!("no code set '{}'", self.code)),
        }
    }

    /// Where the model is, given where the project file is.
    pub fn model_path(&self, project_path: &Path) -> PathBuf {
        let m = PathBuf::from(&self.model);
        if m.is_absolute() {
            m
        } else {
            project_path.parent().unwrap_or(Path::new(".")).join(m)
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default() + "\n"
    }

    pub fn from_json(s: &str) -> Result<Project, String> {
        let p: Project = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if p.format != FORMAT {
            return Err(tr!("not a sumi-dims project (format '{}')", p.format));
        }
        if p.version > VERSION {
            return Err(tr!("the project is version {}, this program reads up to {}", p.version, VERSION));
        }
        Ok(p)
    }

    pub fn load(path: &Path) -> Result<Project, String> {
        let s = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Project::from_json(&s).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.to_json()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths() {
        assert_eq!(relative(Path::new("/a/b"), Path::new("/a/b/m.std")), PathBuf::from("m.std"));
        assert_eq!(relative(Path::new("/a/b"), Path::new("/a/c/m.std")), PathBuf::from("../c/m.std"));
        assert_eq!(relative(Path::new("/a/b/c"), Path::new("/a/m.std")), PathBuf::from("../../m.std"));
    }

    #[test]
    fn round_trip_and_resolution() {
        let c = CodeSet::argentina();
        let mut s = Settings::default();
        s.steel.grade = "A490".into();
        s.columns.beta_d = 0.4;
        s.do_joints = false;
        let p = Project::new(Path::new("/work/obra/obra.dims-proj"), Path::new("/work/modelos/edificio.struc3d-proj"), &c, &s);
        assert_eq!(p.model, "../modelos/edificio.struc3d-proj");
        assert_eq!(p.code, "ar");
        assert!(p.code_set.is_none());
        let back = Project::from_json(&p.to_json()).unwrap();
        assert_eq!(back.settings.steel.grade, "A490");
        assert_eq!(back.settings.columns.beta_d, 0.4);
        assert!(!back.settings.do_joints);
        assert_eq!(back.code().unwrap(), c);
        assert_eq!(back.model_path(Path::new("/work/obra/obra.dims-proj")), PathBuf::from("/work/obra/../modelos/edificio.struc3d-proj"));
    }

    #[test]
    fn custom_code_is_embedded_and_unknown_keys_survive() {
        let mut c = CodeSet::argentina();
        c.id = "oficina".into();
        c.fy = 500.0;
        let p = Project::new(Path::new("/w/p.dims-proj"), Path::new("/w/m.std"), &c, &Settings::default());
        assert!(p.code.is_empty() && p.code_set.is_some());
        assert_eq!(p.model, "m.std");
        // an edited built-in (same id, other numbers) is custom too
        let mut e = CodeSet::argentina();
        e.fy = 500.0;
        assert!(Project::new(Path::new("/w/p.dims-proj"), Path::new("/w/m.std"), &e, &Settings::default()).code_set.is_some());
        let json = p.to_json().replacen("{", "{\n  \"future\": [1, 2],", 1);
        let back = Project::from_json(&json).unwrap();
        assert_eq!(back.code().unwrap().fy, 500.0);
        assert!(back.to_json().contains("\"future\""));
    }

    #[test]
    fn refuses_foreign_and_newer_files() {
        assert!(Project::from_json("{\"format\":\"other\",\"version\":1,\"model\":\"m\"}").is_err());
        assert!(Project::from_json("{\"format\":\"sumi-dims\",\"version\":99,\"model\":\"m\"}").is_err());
        // missing optional parts take their defaults
        let p = Project::from_json("{\"format\":\"sumi-dims\",\"version\":1,\"model\":\"m\",\"code\":\"ar\"}").unwrap();
        assert!(p.settings.do_columns && p.code().is_ok());
    }
}
