//! The open document: model, file, unsaved-changes flag, undo/redo.

use e3d_core::project::{self, Project};
use e3d_i18n::{t as tr, tf};
use e3d_core::{ce5, Material, MaterialLibrary, Model};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Consecutive edits closer than this form one undo step (e.g. dragging a
/// number field).
const COALESCE: Duration = Duration::from_millis(700);
const UNDO_LIMIT: usize = 100;

/// What an undo step restores: the model and the project's materials.
#[derive(Clone, Default)]
pub struct Snap {
    pub model: Model,
    pub materials: Vec<Material>,
}

pub struct Doc {
    pub model: Model,
    /// The project's own materials (library units: kilo/cm2, kg/m3). Bars, plates, slabs and walls name
    /// them; the file keeps them (`.struc3d-proj`).
    pub materials: Vec<Material>,
    /// What a `.struc3d-proj` carried that the program does not use (written back on save).
    kept: Option<Project>,
    pub path: Option<PathBuf>,
    pub warnings: Vec<ce5::Warning>,
    pub dirty: bool,
    /// The model changed since the last calculation.
    pub needs_calc: bool,
    /// Copy of the model after the last recorded edit (start of the next undo step).
    base: Snap,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last_edit: Option<Instant>,
}

impl Doc {
    #[cfg(test)]
    pub fn new(model: Model) -> Doc {
        Doc::with_materials(model, Vec::new())
    }

    pub fn with_materials(model: Model, materials: Vec<Material>) -> Doc {
        Doc {
            base: Snap { model: model.clone(), materials: materials.clone() },
            model,
            materials,
            kept: None,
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
        // the materials the file names are copied out of the library into the project
        let p = Project::from_model(l.model, lib);
        let mut d = Doc::with_materials(p.model, p.materials);
        d.path = Some(path.to_path_buf());
        d.warnings = l.warnings;
        Ok(d)
    }

    /// Imports a STAAD `.std` file. The document has no path (Save asks for
    /// a `.ce5`) and counts as modified.
    ///
    /// The global library is not touched: the importer works on a copy and the materials the file needs
    /// go into the new project.
    pub fn import_staad(path: &Path, lib: &MaterialLibrary, opts: &e3d_core::staad::ImportOptions) -> Result<Doc, e3d_core::staad::StaadError> {
        let mut work = lib.clone();
        let l = e3d_core::staad::read_file_with(path, &mut work, opts)?;
        let p = Project::from_model(l.model, &work);
        let mut d = Doc::with_materials(p.model, p.materials);
        d.warnings = l.warnings;
        d.dirty = true;
        Ok(d)
    }

    /// Opens a `.struc3d-proj` / `.struc3d-projz`: the materials come from the file.
    pub fn open_project(path: &Path) -> Result<Doc, project::ProjectError> {
        let (p, info) = project::load(path)?;
        let mut d = Doc::with_materials(p.model.clone(), p.materials.clone());
        d.warnings = info.warnings.iter().map(|w| ce5::Warning { line: 0, message: w.clone() }).collect();
        d.kept = Some(p);
        d.path = Some(path.to_path_buf());
        Ok(d)
    }

    /// The materials as a library, for the calculation and the pickers (never empty).
    pub fn library(&self) -> MaterialLibrary {
        let mut materials = self.materials.clone();
        if materials.is_empty() {
            materials.push(Material { handle: "0".into(), name: "Unitario".into(), e: 1.0, g: 1.0, yield_stress: 1.0, density: 1.0 });
        }
        MaterialLibrary { materials }
    }

    /// The names of the materials a `.ce5` could not carry: not in `lib` or with other values.
    pub fn materials_outside(&self, lib: &MaterialLibrary) -> Vec<String> {
        let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-12);
        self.materials
            .iter()
            .filter(|m| !lib.materials.iter().any(|l| l.name == m.name && same(l.e, m.e) && same(l.g, m.g) && same(l.density, m.density)))
            .map(|m| m.name.clone())
            .collect()
    }

    /// Writes the project: `.struc3d-proj[z]` with its materials, or `.ce5` (v6, as Gambas `grabar`), which
    /// stores only the materials' names.
    pub fn save_to(&mut self, path: &Path) -> std::io::Result<()> {
        self.model.refresh_totals();
        if project::is_project_path(path) {
            let mut p = self.kept.clone().unwrap_or_else(|| Project::from_model(Model::default(), &MaterialLibrary { materials: Vec::new() }));
            p.model = self.model.clone();
            p.materials = self.materials.clone();
            project::save(path, &p).map_err(|e| std::io::Error::other(e.to_string()))?;
            self.kept = Some(p);
        } else {
            ce5::write_file(path, &self.model)?;
        }
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(())
    }

    /// What a `.ce5` cannot carry of this project: shown before an export, so nothing is lost silently.
    pub fn ce5_losses(&self, lib: &MaterialLibrary) -> Vec<String> {
        let mut v = Vec::new();
        if !self.model.plates.is_empty() {
            v.push(tf("{0} plates: a .ce5 does not store plates", &[&self.model.plates.len()]));
        }
        let n = self.model.n_cases();
        if n > e3d_core::NUM_STATES {
            v.push(tf("{0} load cases: a .ce5 keeps the first 10 (loads of the others and their combinations are lost)", &[&n]));
        }
        let out = self.materials_outside(lib);
        if !out.is_empty() {
            v.push(tf("Materials not in the library, read back as Unitario: {0}", &[&out.join(", ")]));
        }
        // a .ce5 refers to a bar's section by its name
        let mut dup: Vec<&str> = Vec::new();
        for (i, a) in self.model.sections.iter().enumerate() {
            if self.model.sections[..i].iter().any(|b| b.name == a.name) && !dup.contains(&a.name.as_str()) {
                dup.push(&a.name);
            }
        }
        if !dup.is_empty() {
            v.push(tf("Sections with the same name (bars may read the wrong one): {0}", &[&dup.join(", ")]));
        }
        if self.kept.as_ref().is_some_and(|p| !p.extra.is_empty() || !p.item_extra.is_empty()) {
            v.push(tr("Data of the project that this version does not use").to_string());
        }
        v
    }

    /// Writes a `.ce5` for the Gambas program. The project's path and unsaved state do not change.
    pub fn export_ce5(&mut self, path: &Path) -> std::io::Result<()> {
        self.model.refresh_totals();
        ce5::write_file(path, &self.model)
    }

    fn snap(&self) -> Snap {
        Snap { model: self.model.clone(), materials: self.materials.clone() }
    }

    fn restore(&mut self, s: Snap) -> Snap {
        Snap { model: std::mem::replace(&mut self.model, s.model), materials: std::mem::replace(&mut self.materials, s.materials) }
    }

    /// Call after every change to `model`.
    pub fn edited(&mut self) {
        let now = Instant::now();
        let new_step = self.last_edit.is_none_or(|t| now.duration_since(t) > COALESCE);
        if new_step {
            self.undo.push(std::mem::take(&mut self.base));
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.base = self.snap();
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
            let cur = self.restore(prev);
            self.redo.push(cur);
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let cur = self.restore(next);
            self.undo.push(cur);
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        self.base = self.snap();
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

    const STD: &str = "STAAD SPACE\nUNIT METER KN\nJOINT COORDINATES\n1 0 0 0; 2 4 0 0;\nMEMBER INCIDENCES\n1 1 2;\nDEFINE MATERIAL START\nISOTROPIC HORMIGON\nE 2.35e7\nPOISSON 0.2\nDENSITY 25\nEND DEFINE MATERIAL\nMEMBER PROPERTY\n1 PRIS YD 0.3 ZD 0.2\nCONSTANTS\nMATERIAL HORMIGON ALL\nSUPPORTS\n1 FIXED\nLOAD 1\nMEMBER LOAD\n1 UNI GY -10\n";

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("e3d-app-mat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn staad_import_leaves_the_library_alone_and_the_project_keeps_its_material() {
        let std = tmp("a.std");
        std::fs::write(&std, STD).unwrap();
        let lib = MaterialLibrary::builtin();
        let before = lib.clone();
        let mut d = Doc::import_staad(&std, &lib, &e3d_core::staad::ImportOptions::default()).unwrap();
        assert_eq!(lib, before, "the global library changed");
        assert!(d.materials.iter().any(|m| m.name == "HORMIGON"));
        assert_eq!(d.library().resolve("HORMIGON").name, "HORMIGON");
        assert_eq!(d.materials_outside(&lib), vec!["HORMIGON".to_string()]);

        // saved as a project and reopened: the material is still there, with the same values
        let out = tmp("a.struc3d-proj");
        d.save_to(&out).unwrap();
        let q = Doc::open_project(&out).unwrap();
        let (a, b) = (d.materials.iter().find(|m| m.name == "HORMIGON").unwrap(), q.materials.iter().find(|m| m.name == "HORMIGON").unwrap());
        assert!((a.e - b.e).abs() < 1e-6 * a.e && (a.density - b.density).abs() < 1e-6 * a.density);
        assert_eq!(q.model.bars[0].material, "HORMIGON");
        assert!(!q.dirty);
    }

    #[test]
    fn undo_restores_materials() {
        let mut d = Doc::with_materials(Model::default(), Vec::new());
        d.materials.push(Material { handle: "0".into(), name: "X".into(), e: 5.0, g: 2.0, yield_stress: 1.0, density: 1.0 });
        d.edited();
        d.materials[0].e = 7.0;
        std::thread::sleep(COALESCE + Duration::from_millis(50)); // a new undo step
        d.edited();
        d.undo();
        assert_eq!(d.materials[0].e, 5.0);
        d.redo();
        assert_eq!(d.materials[0].e, 7.0);
    }

    #[test]
    fn opening_a_ce5_copies_the_materials_it_uses() {
        let lib = MaterialLibrary::builtin();
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Examples/test.ce5");
        let d = Doc::open(&p, &lib, ce5::ReadMode::Fixed).unwrap();
        for b in &d.model.bars {
            assert!(d.materials.iter().any(|m| m.name == b.material), "bar {} material {}", b.handle, b.material);
        }
        assert!(d.materials_outside(&lib).is_empty());
    }

    #[test]
    fn ce5_export_lists_what_it_loses_and_leaves_the_project_alone() {
        let lib = MaterialLibrary::builtin();
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Examples/test.ce5");
        let mut d = Doc::open(&p, &lib, ce5::ReadMode::Fixed).unwrap();
        assert!(d.ce5_losses(&lib).is_empty(), "a plain .ce5 loses nothing");

        d.materials.push(Material { handle: "9".into(), name: "HORMIGON".into(), e: 239_627.0, g: 99_000.0, yield_stress: 1.0, density: 2549.0 });
        let first = d.model.sections[0].clone();
        d.model.sections.push(first); // same name twice
        let n: Vec<String> = d.model.nodes.iter().take(3).map(|x| x.handle.clone()).collect();
        d.model.plates.push(e3d_core::Plate { handle: "P1".into(), nodes: [n[0].clone(), n[1].clone(), n[2].clone(), n[2].clone()], thickness: 0.1, material: "HORMIGON".into(), ..Default::default() });
        let losses = d.ce5_losses(&lib);
        assert_eq!(losses.len(), 3, "{losses:?}");
        assert!(losses.iter().any(|l| l.contains("HORMIGON")));

        let out = tmp("exported.ce5");
        d.dirty = false;
        d.export_ce5(&out).unwrap();
        assert!(out.exists());
        assert!(!d.dirty);
        assert_eq!(d.path.as_deref(), Some(p.as_path()), "exporting must not move the project");
    }
}
