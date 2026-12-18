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

/// Which floor levels count as storeys.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Floors {
    /// Every level where the model has a horizontal bar.
    All,
    /// The levels that hold a slab or a beam span: stair steps and landings that only hold columns are not storeys.
    Auto,
    /// Exactly these elevations (mm).
    List(Vec<f64>),
}

impl Default for Floors {
    fn default() -> Self {
        Floors::Auto
    }
}

/// What a level of the model holds, and whether it counts as a storey.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelInfo {
    /// Elevation (mm).
    pub y: f64,
    pub beams: usize,
    pub slabs: usize,
    pub columns: usize,
    pub floor: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub floors: Floors,
    pub steel: steel::Options2,
    pub columns: columns::Options3,
    /// Joints and columns can be left out: they are the slow part on a big model.
    pub do_joints: bool,
    pub do_columns: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { floors: Floors::default(), steel: Default::default(), columns: Default::default(), do_joints: true, do_columns: true }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Analysis {
    pub beams: Vec<BeamDetail>,
    pub slabs: Vec<SlabDetail>,
    pub columns: Vec<ColumnDetail>,
    pub joints: Option<Joints>,
    pub schedule: Schedule,
    /// Every floor level of the model with what it holds; the storeys of the schedule are those marked as floors.
    pub levels: Vec<LevelInfo>,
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
    let mm = bridge::unit_factors(m).0;
    let count = |f: &dyn Fn(usize) -> usize| -> Vec<usize> { (0..bridge::levels(m).len()).map(f).collect() };
    let (nb, ns, nc) = (
        count(&|k| a.beams.iter().filter(|x| x.storey == Some(k)).count()),
        count(&|k| a.slabs.iter().filter(|x| x.storey == Some(k)).count()),
        count(&|k| a.columns.iter().filter(|x| x.storey == Some(k)).count()),
    );
    a.levels = bridge::levels(m).into_iter().enumerate().map(|(k, y)| LevelInfo { y: y * mm, beams: nb[k], slabs: ns[k], columns: nc[k], floor: true }).collect();
    a.set_floors(&s.floors, c);
    a
}

impl Analysis {
    /// Chooses the storeys and builds the schedule again (no new calculation): an element on a level that is not a
    /// floor belongs to the floor above it (or the highest floor when it is above all of them).
    pub fn set_floors(&mut self, floors: &Floors, c: &CodeSet) {
        let n = self.levels.len();
        let mut flag: Vec<bool> = match floors {
            Floors::All => vec![true; n],
            Floors::Auto => self.levels.iter().map(|l| l.beams + l.slabs > 0).collect(),
            Floors::List(v) => self.levels.iter().map(|l| v.iter().any(|y| (y - l.y).abs() <= 1.5)).collect(),
        };
        if !flag.iter().any(|&f| f) {
            flag = vec![true; n];
        }
        for (l, f) in self.levels.iter_mut().zip(&flag) {
            l.floor = *f;
        }
        let floor_idx: Vec<usize> = (0..n).filter(|&k| flag[k]).collect();
        let map: Vec<usize> = (0..n).map(|k| floor_idx.iter().position(|&f| f >= k).unwrap_or(floor_idx.len().saturating_sub(1))).collect();
        self.schedule = schedule::build_with(c, &self.beams, &self.slabs, &self.columns, Some(&map));
        self.schedule.levels = floor_idx.iter().map(|&k| self.levels[k].y).collect();
    }
}
