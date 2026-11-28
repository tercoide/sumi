//! The open document: model, file, unsaved-changes flag, undo/redo.

use e3d_core::{ce5, MaterialLibrary, Model};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Consecutive edits closer than this form one undo step (e.g. dragging a
/// number field).
const COALESCE: Duration = Duration::from_millis(700);
const UNDO_LIMIT: usize = 100;

pub struct Doc {
    pub model: Model,
    pub path: Option<PathBuf>,
    pub warnings: Vec<ce5::Warning>,
    pub dirty: bool,
    /// The model changed since the last calculation.
    pub needs_calc: bool,
    /// Copy of the model after the last recorded edit (start of the next undo step).
    base: Model,
    undo: Vec<Model>,
    redo: Vec<Model>,
    last_edit: Option<Instant>,
}

impl Doc {
    pub fn new(model: Model) -> Doc {
        Doc {
            base: model.clone(),
            model,
            path: None,
            warnings: Vec::new(),
            dirty: false,
            needs_calc: true,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
        }
    }

    pub fn open(path: &Path, lib: &MaterialLibrary, mode: ce5::ReadMode) -> Result<Doc, ce5::Ce5Error> {
        let l = ce5::read_file_with(path, lib, mode)?;
        let mut d = Doc::new(l.model);
        d.path = Some(path.to_path_buf());
        d.warnings = l.warnings;
        Ok(d)
    }

    /// Writes the model (v6 format, as Gambas `grabar`).
    pub fn save_to(&mut self, path: &Path) -> std::io::Result<()> {
        self.model.refresh_totals();
        ce5::write_file(path, &self.model)?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(())
    }

    /// Call after every change to `model`.
    pub fn edited(&mut self) {
        let now = Instant::now();
        let new_step = self.last_edit.is_none_or(|t| now.duration_since(t) > COALESCE);
        if new_step {
            self.undo.push(std::mem::replace(&mut self.base, Model::default()));
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.base = self.model.clone();
        self.last_edit = Some(now);
        self.dirty = true;
        self.needs_calc = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.model, prev));
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.model, next));
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        self.base = self.model.clone();
        self.last_edit = None;
        self.dirty = true;
        self.needs_calc = true;
    }

    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "untitled".into());
        format!("{}{name} — estru3D", if self.dirty { "• " } else { "" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_and_coalescing() {
        let mut d = Doc::new(Model::default());
        d.model.add_node(0.0, 0.0, 0.0);
        d.edited();
        d.model.nodes[0].x = 1.0; // within COALESCE: same step
        d.edited();
        assert!(d.dirty);
        d.undo();
        assert!(d.model.nodes.is_empty());
        d.redo();
        assert_eq!(d.model.nodes[0].x, 1.0);
        assert!(!d.can_redo());
    }

    #[test]
    fn save_and_reopen() {
        let dir = std::env::temp_dir().join(format!("e3d-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.ce5");
        let mut d = Doc::new(Model::default());
        let a = d.model.add_node(0.0, 0.0, 0.0);
        let b = d.model.add_node(2.0, 0.0, 0.0);
        d.model.add_bar(&a, &b, "Acero_ADN420", None).unwrap();
        d.edited();
        d.save_to(&path).unwrap();
        assert!(!d.dirty);
        let lib = MaterialLibrary::builtin();
        let r = Doc::open(&path, &lib, ce5::ReadMode::Fixed).unwrap();
        assert_eq!(r.model.nodes.len(), 2);
        assert_eq!(r.model.bars[0].material, "Acero_ADN420");
        std::fs::remove_dir_all(dir).ok();
    }
}
