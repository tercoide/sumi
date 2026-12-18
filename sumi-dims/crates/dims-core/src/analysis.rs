//! The whole pipeline in one call: load a sumi-struct3d model, solve it and detail beams, slabs, columns and joints.

use dims_i18n::tr;
use crate::bridge;
use crate::code::CodeSet;
use crate::columns::{self, ColumnDetail};
use crate::rebar::{BeamDetail, SlabDetail};
use crate::schedule::{self, Schedule};
use crate::steel::{self, Joints};
use e3d_core::{ce5, MaterialLibrary, Model};
use std::path::Path;

/// A model opened from a model file or through a `.dims-proj`.
pub struct Opened {
    pub model: Model,
    pub lib: MaterialLibrary,
    /// The project and the path it was read from, when the file given was one.
    pub project: Option<(crate::project::Project, std::path::PathBuf)>,
}

/// Opens a model file, or a `.dims-proj` and the model it names.
pub fn open(path: &Path) -> Result<Opened, String> {
    if crate::project::is_project_path(path) {
        let p = crate::project::Project::load(path)?;
        let (model, lib) = load(&p.model_path(path))?;
        Ok(Opened { model, lib, project: Some((p, path.to_path_buf())) })
    } else {
        let (model, lib) = load(path)?;
        Ok(Opened { model, lib, project: None })
    }
}

/// Reads a `.std`, `.struc3d-proj` or `.ce5` file.
pub fn load(path: &Path) -> Result<(Model, MaterialLibrary), String> {
    let name = path.display();
    let mut lib = MaterialLibrary::builtin();
    if e3d_core::staad::is_staad_path(path) {
        let l = e3d_core::staad::read_file(path, &mut lib).map_err(|e| tr!("{}: {}", name, e))?;
        Ok((l.model, lib))
    } else if e3d_core::project::is_project_path(path) {
        let (p, _) = e3d_core::project::load(path).map_err(|e| tr!("{}: {}", name, e))?;
        let lib = p.library();
        Ok((p.model, lib))
    } else {
        let l = ce5::read_file_with(path, &lib, ce5::ReadMode::Fixed).map_err(|e| tr!("{}: {}", name, e))?;
        Ok((l.model, lib))
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub steel: steel::Options2,
    pub columns: columns::Options3,
    /// Joints and columns can be left out: they are the slow part on a big model.
    pub do_joints: bool,
    pub do_columns: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { steel: Default::default(), columns: Default::default(), do_joints: true, do_columns: true }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Analysis {
    pub beams: Vec<BeamDetail>,
    pub slabs: Vec<SlabDetail>,
    pub columns: Vec<ColumnDetail>,
    pub joints: Option<Joints>,
    pub schedule: Schedule,
    /// What could not be done or deserves a look (an analysis that failed, columns not designed).
    pub notes: Vec<String>,
}

pub fn analyze(m: &Model, lib: &MaterialLibrary, c: &CodeSet, s: &Settings) -> Analysis {
    let mut a = Analysis::default();
    // the design's bar centroid: cover to the stirrups + stirrup + half a main bar
    let st = e3d_design::Settings { fy: c.fy, cover_beam: c.cover_beam + 10.0 + 8.0, ..Default::default() };
    match e3d_design::run(m, lib, &e3d_solver::Options::default(), &st) {
        Ok(d) => {
            a.beams = bridge::detail_beams(c, &d, m);
            a.slabs = bridge::detail_slabs(c, &d, m);
        }
        Err(e) => a.notes.push(tr!("reinforced concrete design: {}", e)),
    }
    if s.do_columns {
        match columns::design(m, lib, c, &s.columns) {
            Ok(cols) => {
                a.columns = cols.columns;
                a.notes.extend(cols.notes);
            }
            Err(e) => a.notes.push(tr!("columns: {}", e)),
        }
    }
    if s.do_joints {
        match steel::design(m, lib, c, &s.steel) {
            Ok(j) => {
                a.notes.extend(j.notes.iter().cloned());
                a.joints = Some(j);
            }
            Err(e) => a.notes.push(tr!("joints: {}", e)),
        }
    }
    a.schedule = schedule::build(c, &a.beams, &a.slabs, &a.columns);
    let mm = bridge::unit_factors(m).0;
    a.schedule.levels = bridge::levels(m).into_iter().map(|y| y * mm).collect();
    a
}
