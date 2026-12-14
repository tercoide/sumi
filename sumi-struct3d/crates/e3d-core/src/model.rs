//! In-memory structural model. Mirrors `Clases/*.class` and `model.class` of the
//! Gambas program. Each field documents its Gambas name so both code bases can be
//! compared side by side.
//!
//! Node references are text handles, as in Gambas. Material and section
//! references are stored *already resolved* by the reader with the same rules
//! Gambas applies on load (Gambas keeps object references; we keep the
//! material name and the section index). See `ce5.rs` for the rules.

/// Number of load states (`estados`) handled by estru3D.
pub const NUM_STATES: usize = 10;
/// Upper limit of load cases (the combination matrix is square).
pub const MAX_CASES: usize = 200;

/// `unidadesSTRUCT` (names only; factors live in [`crate::units`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Units {
    /// `long_nombre`: metr, cent, inch, feet
    pub length: String,
    /// `peso_nombre`: kilo, tons, pndf, knwt
    pub force: String,
    /// `ang_nombre`: rads, grad
    pub angle: String,
}

impl Default for Units {
    fn default() -> Self {
        Units { length: "metr".into(), force: "kilo".into(), angle: "rads".into() }
    }
}

/// `ClsApoyo` – nodal restraint (only the part stored in the file).
/// Values are 0 = free, 1 = fixed (Gambas declares them `Integer`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Support {
    pub rx: i32,
    pub ry: i32,
    pub rz: i32,
    pub rmx: i32,
    pub rmy: i32,
    pub rmz: i32,
}

/// `ClsCargaNudo`
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NodeLoad {
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
    pub mx: f64,
    pub my: f64,
    pub mz: f64,
    /// `Estado` (1..=10, >10 are generated combinations)
    pub state: i32,
}

/// `ClsNudo`
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub handle: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// `apoyo` (Null in Gambas when the node is free)
    pub support: Option<Support>,
    pub loads: Vec<NodeLoad>,
}

/// `ClsCargaBarra`.
///
/// NOTE: Gambas stores `px..c` as `Single` (f32) and `tipo`/`e` as `Byte`.
/// We keep f64 here; [`BarLoad::as_gambas_single`] reproduces the f32 rounding
/// for bit-comparable calculations.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BarLoad {
    /// `tipo`: 1 = point, 2 = uniform, ... (see clc.GenVecAccBar)
    pub kind: i32,
    pub px: f64,
    pub py: f64,
    pub pz: f64,
    pub a: f64,
    pub b: f64,
    pub c: f64,
    /// `e`: load state
    pub state: i32,
}

impl BarLoad {
    /// Values rounded through f32, as the Gambas `Single` fields hold them.
    pub fn as_gambas_single(&self) -> BarLoad {
        let r = |v: f64| v as f32 as f64;
        BarLoad { px: r(self.px), py: r(self.py), pz: r(self.pz), a: r(self.a), b: r(self.b), c: r(self.c), ..*self }
    }
}

/// `ClsBarra`
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bar {
    pub handle: String,
    /// `ni` – start node handle
    pub ni: String,
    /// `nF` – end node handle
    pub nf: String,
    /// Resolved material name (key in [`crate::materials::MaterialLibrary`]).
    pub material: String,
    /// Index into [`Model::sections`]; `None` only if the model has no sections.
    pub section: Option<usize>,
    /// `restriccion`: 0 none, 1 hinge i, 2 hinge f, 4 both, 5 tensor, ...
    pub releases: i32,
    /// `grupo`
    pub group: String,
    /// `Sector`
    pub sector: i32,
    /// `tipo`: column, beam, slab...
    pub kind: i32,
    /// `Invertida`
    pub inverted: bool,
    /// `Eje`
    pub axis: i32,
    /// `PosX`
    pub pos_x: i32,
    /// `PosZ` (labelled "PosY" in the file header)
    pub pos_z: i32,
    pub loads: Vec<BarLoad>,
}

/// `ClsSeccion`
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Section {
    /// Gambas assigns `CStr(secciones.Count)` on load: "0", "1", ...
    pub handle: String,
    /// `nombre`
    pub name: String,
    /// `tipo` (e.g. "G-Rectangular")
    pub kind: String,
    pub area: f64,
    /// `Ip` (polar / torsional inertia)
    pub ip: f64,
    pub iy: f64,
    pub iz: f64,
    pub wp: f64,
    pub wy: f64,
    pub wz: f64,
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

/// `ClsLosa` (file part)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Slab {
    pub name: String,
    pub number: i32,
    pub handle: String,
    /// `piso`
    pub floor: i32,
    pub sector: i32,
    pub nodes: [String; 4],
    /// `d` thickness
    pub d: f64,
    pub material: String,
    pub g: f64,
    pub p: f64,
    /// `alivianado` 1.0 = solid ... 0.1 = 90% lightened
    pub lightening: f64,
    pub dx_grid: f64,
    pub dz_grid: f64,
    pub nx_grid: f64,
    pub nz_grid: f64,
}

/// `ClsTabique` (file part)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wall {
    pub name: String,
    pub number: i32,
    pub handle: String,
    pub floor: i32,
    pub sector: i32,
    pub nodes: [String; 4],
    pub d: f64,
    pub material: String,
    pub g: f64,
    pub p: f64,
}

/// `ClsViga` (file part)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Beam {
    pub name: String,
    pub number: i32,
    pub handle: String,
    pub floor: i32,
    pub sector: i32,
    pub node1: String,
    pub node2: String,
    /// `seccionTxt` as written in the file
    pub section_text: String,
    /// Resolved section (index into [`Model::sections`]).
    pub section: Option<usize>,
    pub g: f64,
}

/// `ClsColumna` (file part)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Column {
    pub name: String,
    pub number: i32,
    pub handle: String,
    pub floor: i32,
    pub sector: i32,
    pub node1: String,
    pub node2: String,
    /// `seccionTxt` as written in the file
    pub section_text: String,
    /// Resolved section (index into [`Model::sections`]).
    pub section: Option<usize>,
}

/// Moving-load (train) data: `trenCargas`, `trenDistancia`, `camino`, `envolventes`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Train {
    /// (`trenCargas`, `trenDistancia`)
    pub loads: Vec<(f64, f64)>,
    /// `camino` – bar indices of the path
    pub path: Vec<i32>,
    /// `envolventes.repartida`
    pub distributed: f64,
    /// `envolventes.paso_puntuales`
    pub step: f64,
}

/// Area load on a plate: force per unit area in global axes (gravity is
/// `qy < 0`), like the global uniform bar load (type 22).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlateLoad {
    pub qx: f64,
    pub qy: f64,
    pub qz: f64,
    pub state: i32,
}

/// 4-node shell element (MITC4), not in Gambas. Nodes in perimeter order;
/// a repeated last node makes a triangle.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plate {
    pub handle: String,
    pub nodes: [String; 4],
    pub thickness: f64,
    pub material: String,
    /// Handle of the slab it models ("" if none).
    pub slab: String,
    pub loads: Vec<PlateLoad>,
}

/// File format version, from the magic line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatVersion {
    /// "Estructural-5.0": no handles, everything numbered by order.
    V5,
    /// "Estructural-6.0": explicit handles.
    V6,
}

/// `Model` + `datos` of the Gambas program.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub version: FormatVersion,
    /// `datos.descripcion`
    pub description: String,
    /// `datos.tipo` (structure type: plane frame, space frame, ...)
    pub structure_type: i32,
    /// `datos.TotalGrupos`
    pub total_groups: i32,
    /// `datos.totalSectores`
    pub total_sectors: i32,
    /// `datos.totalcargasnudo` (as read; informational)
    pub total_node_loads: i32,
    /// `datos.totalcargasbarra` (as read; informational)
    pub total_bar_loads: i32,
    /// `datos.totalcargasplacas`
    pub total_plate_loads: i32,
    pub units: Units,
    /// `estados_nombre[1..10]` (index 0 here = state 1)
    /// More than 10 are allowed (see [`Model::n_cases`]).
    pub state_names: Vec<String>,
    /// `combinacion[1..10, 1..10]` (0-based here)
    /// Square: row r is the state `n_cases() + 1 + r`.
    pub combinations: Vec<Vec<f64>>,
    pub nodes: Vec<Node>,
    pub bars: Vec<Bar>,
    pub sections: Vec<Section>,
    pub slabs: Vec<Slab>,
    pub walls: Vec<Wall>,
    pub beams: Vec<Beam>,
    pub columns: Vec<Column>,
    pub train: Train,
    /// Not in Gambas: 4-node shell elements (slabs as finite elements).
    /// Not written to .ce5 yet.
    pub plates: Vec<Plate>,
}

/// Name/key of the section every new Gambas `Model` starts with (`Model._New`).
pub const DEFAULT_SECTION: &str = "unitaria";

impl Section {
    /// The "unitaria" section created by `Model._New` (area = I = W = 1).
    /// Its collection key is its name; we store that key in `handle`.
    pub fn unitaria() -> Section {
        Section {
            handle: DEFAULT_SECTION.into(),
            name: DEFAULT_SECTION.into(),
            area: 1.0,
            ip: 1.0,
            iy: 1.0,
            iz: 1.0,
            wp: 1.0,
            wy: 1.0,
            wz: 1.0,
            ..Default::default()
        }
    }
}

impl Model {
    /// Number of load cases (states 1..=n). Gambas has 10; here it can grow. Combination row `r`
    /// is the state `n + 1 + r`, generated by the solver, never stored in a load.
    pub fn n_cases(&self) -> usize {
        self.state_names.len()
    }

    /// True for the generated states (combinations), `n+1 ..= 2n`.
    pub fn is_combination_state(&self, s: i32) -> bool {
        let n = self.n_cases() as i32;
        s > n && s <= 2 * n
    }

    /// Changes the number of load cases (at least 10, the minimum of the Gambas format); new cases are
    /// named `EstadoN` and the combination matrix stays square. Shrinking drops the factors of the
    /// cases that go away, and only down to the last case that has loads.
    pub fn set_case_count(&mut self, n: usize) {
        let n = n.min(MAX_CASES);
        let used = self
            .nodes
            .iter()
            .flat_map(|x| x.loads.iter().map(|c| c.state))
            .chain(self.bars.iter().flat_map(|x| x.loads.iter().map(|c| c.state)))
            .chain(self.plates.iter().flat_map(|x| x.loads.iter().map(|c| c.state)))
            .filter(|&s| s > 0 && !self.is_combination_state(s))
            .max()
            .unwrap_or(0) as usize;
        let n = n.max(NUM_STATES).max(used);
        while self.state_names.len() < n {
            self.state_names.push(format!("Estado{}", self.state_names.len() + 1));
        }
        self.state_names.truncate(n);
        for row in &mut self.combinations {
            row.resize(n, 0.0);
        }
        self.combinations.resize(n, vec![0.0; n]);
    }
}

/// State of a freshly created Gambas `Model` (`Model._New`), i.e. what exists
/// *before* a file is read into it:
/// * one section "unitaria", which is therefore the "first section" used as
///   fallback for unmatched bar sections;
/// * structure type 4 (space frame), units metr/kilo/rads;
/// * default state names.
impl Default for Model {
    fn default() -> Self {
        let mut state_names: Vec<String> = vec![String::new(); NUM_STATES];
        state_names[0] = "Peso propio".into();
        state_names[1] = "Permanente".into();
        state_names[2] = "Accidental".into();
        for (o, name) in state_names.iter_mut().enumerate().skip(3) {
            *name = format!("Estado{}", o + 1);
        }
        Model {
            version: FormatVersion::V6,
            description: String::new(),
            structure_type: 4,
            total_groups: 0,
            total_sectors: 0,
            total_node_loads: 0,
            total_bar_loads: 0,
            total_plate_loads: 0,
            units: Units::default(),
            state_names,
            combinations: vec![vec![0.0; NUM_STATES]; NUM_STATES],
            nodes: Vec::new(),
            bars: Vec::new(),
            sections: vec![Section::unitaria()],
            slabs: Vec::new(),
            walls: Vec::new(),
            beams: Vec::new(),
            columns: Vec::new(),
            train: Train::default(),
            plates: Vec::new(),
        }
    }
}

impl Model {
    pub fn node(&self, handle: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.handle == handle)
    }

    pub fn node_index(&self, handle: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.handle == handle)
    }

    pub fn bar(&self, handle: &str) -> Option<&Bar> {
        self.bars.iter().find(|b| b.handle == handle)
    }

    /// Section of a bar, beam or column.
    pub fn section(&self, idx: Option<usize>) -> Option<&Section> {
        idx.and_then(|i| self.sections.get(i))
    }

    /// Bar length (`e3d.longitud`).
    pub fn bar_length(&self, bar: &Bar) -> Option<f64> {
        let a = self.node(&bar.ni)?;
        let b = self.node(&bar.nf)?;
        Some(((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt())
    }

    pub fn count_node_loads(&self) -> usize {
        self.nodes.iter().map(|n| n.loads.len()).sum()
    }

    pub fn count_bar_loads(&self) -> usize {
        self.bars.iter().map(|b| b.loads.len()).sum()
    }

    pub fn count_supports(&self) -> usize {
        self.nodes.iter().filter(|n| n.support.is_some()).count()
    }
}
