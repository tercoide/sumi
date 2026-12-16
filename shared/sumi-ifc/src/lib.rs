//! IFC import: a `.ifc` file (IFC4.3, IFC4 or IFC2x3, from Revit, ArchiCAD, Allplan, Tekla, SketchUp...) as a
//! sumi-designer project.
//!
//! What the file means is kept where sumi has it: storeys become levels; walls become WALLs (their line, height and
//! a wall type of their thickness and material) with their doors, windows and holes as the wall's openings; flat
//! slabs whose outline is square-cornered become SLABs (one per rectangle) with their nodes; straight columns and
//! beams of a rectangle, circle or I profile become COLUMNs and BEAMs with a section. Everything else (and whatever
//! of those doesn't fit) comes in as a MESH of its faces, on a part named after its class, in its colour.
//!
//! Each element is measured from its body as built (the mesh), not from the parameters it was made with, so the
//! same reading works whether the file has extrusions (Design Transfer View, IFC2x3 Coordination View) or only
//! triangles (IFC4 / IFC4.3 Reference View).

pub mod export;
pub mod geom;
pub mod step;

use std::collections::{BTreeMap, HashMap, HashSet};

use glam::{DMat4, DVec2, DVec3};
use serde_json::{json, Map, Value};
use sumi_file::data::{EntityData, ElementData, FootingData, MemberData, NodeData, ShearWallData, SlabData, WallData};
use sumi_file::model::{Level, Material, Section, WallType};
use sumi_file::{Entity, Project};

use geom::{Geom, Mesh, Shape};
use step::{Ent, File, V};

pub use step::Error;

/// What the import made and what it left out.
#[derive(Debug, Default, Clone)]
pub struct Report {
    pub schema: String,
    /// The program that wrote the file
    pub origin: String,
    /// Metres per unit of the file
    pub unit: f64,
    pub storeys: usize,
    pub walls: usize,
    /// Walls that are structure: marked SHEAR, sumi's own, or load-bearing concrete
    pub shear_walls: usize,
    pub openings: usize,
    pub slabs: usize,
    pub columns: usize,
    pub beams: usize,
    pub footings: usize,
    /// Curved walls, made of straight ones along their chords
    pub curved: usize,
    pub rooms: usize,
    pub meshes: usize,
    /// Elements by class that came in as meshes
    pub meshed: BTreeMap<String, usize>,
    /// What the geometry reader didn't know (entity type -> how many)
    pub skipped: BTreeMap<String, usize>,
    /// The (x, y) of the file moved to sumi's origin, when the model was far from it
    pub moved: Option<(f64, f64)>,
    pub notes: Vec<String>,
    /// A file sumi-designer wrote: the project rebuilt from what it keeps in it, these elements as they were
    pub restored: Option<usize>,
}

impl Report {
    /// One line per fact, in English (the program translates its own summary).
    pub fn lines(&self) -> Vec<String> {
        let mut v = vec![
            format!("{} from {}", self.schema, if self.origin.is_empty() { "?" } else { &self.origin }),
            format!(
                "{} storeys, {} walls with {} openings, {} shear walls, {} slabs, {} columns, {} beams, {} footings, {} rooms, {} meshes",
                self.storeys, self.walls, self.openings, self.shear_walls, self.slabs, self.columns, self.beams, self.footings, self.rooms, self.meshes
            ),
        ];
        if let Some(n) = self.restored {
            v.push(format!("a sumi-designer file: the project rebuilt as it was, {n} elements from their own data"));
        }
        if self.curved > 0 {
            v.push(format!("{} curved walls as straight ones along their chords", self.curved));
        }
        if !self.meshed.is_empty() {
            let m: Vec<String> = self.meshed.iter().map(|(k, n)| format!("{k} {n}")).collect();
            v.push(format!("as meshes: {}", m.join(", ")));
        }
        if let Some((x, y)) = self.moved {
            v.push(format!("moved by ({:.1}, {:.1}) m to the origin", -x, -y));
        }
        if !self.skipped.is_empty() {
            let m: Vec<String> = self.skipped.iter().map(|(k, n)| format!("{k} {n}")).collect();
            v.push(format!("not read: {}", m.join(", ")));
        }
        v.extend(self.notes.iter().cloned());
        v
    }
}

/// Reads an IFC file into a new project.
pub fn import(bytes: &[u8]) -> Result<(Project, Report), Error> {
    let f = step::parse(bytes)?;
    Ok(Importer::new(&f).run())
}

// ------------------------------------------------------------------ the importer

/// The types that are places, not things: never built.
const SPATIAL: &[&str] = &[
    "IFCPROJECT", "IFCBUILDING", "IFCBUILDINGSTOREY", "IFCSPACE", "IFCSPATIALZONE", "IFCZONE",
    "IFCOPENINGELEMENT", "IFCOPENINGSTANDARDCASE", "IFCVOIDINGFEATURE", "IFCANNOTATION", "IFCGRID",
    "IFCVIRTUALELEMENT", "IFCFACILITY", "IFCFACILITYPART", "IFCBRIDGE", "IFCROAD", "IFCRAILWAY", "IFCMARINEFACILITY",
    "IFCALIGNMENT", "IFCREFERENT", "IFCEXTERNALSPATIALELEMENT", "IFCSTRUCTURALANALYSISMODEL",
];

const WALLS: &[&str] = &["IFCWALL", "IFCWALLSTANDARDCASE", "IFCWALLELEMENTEDCASE"];
const SLABS: &[&str] = &["IFCSLAB", "IFCSLABSTANDARDCASE", "IFCSLABELEMENTEDCASE"];
const COLUMNS: &[&str] = &["IFCCOLUMN", "IFCCOLUMNSTANDARDCASE"];
const BEAMS: &[&str] = &["IFCBEAM", "IFCBEAMSTANDARDCASE"];
const FOOTINGS: &[&str] = &["IFCFOOTING"];
const MEMBERS: &[&str] = &["IFCMEMBER", "IFCMEMBERSTANDARDCASE"];

struct Importer<'a> {
    f: &'a File,
    g: Geom<'a>,
    /// metres per file unit
    s: f64,
    /// moved to the origin (file metres, x and y)
    shift: DVec2,
    /// element -> its storey (contained in it, or through what it is part of)
    contained: HashMap<u32, u32>,
    /// part -> whole (`IfcRelAggregates`)
    whole: HashMap<u32, u32>,
    has_parts: HashSet<u32>,
    /// element -> its material select; element -> its type object
    material_of: HashMap<u32, u32>,
    type_of: HashMap<u32, u32>,
    /// wall -> its openings; opening -> what fills it
    voids: HashMap<u32, Vec<u32>>,
    /// element -> its property sets (`IfcRelDefinesByProperties`)
    psets: HashMap<u32, Vec<u32>>,
    /// The file is sumi-designer's: its project's tables came with it, its elements are rebuilt from their sets
    own: bool,
    fills: HashMap<u32, u32>,
    /// fillings already made a wall's opening
    done: HashSet<u32>,

    p: Project,
    r: Report,
    entities: Vec<Entity>,
    next: i64,
    /// storey -> its level's name; levels' elevations
    level_of: HashMap<u32, String>,
    levels: Vec<(f64, String)>,
    nodes: HashMap<(i64, i64, i64), String>,
    opening_keys: HashMap<(String, String, i64, i64), String>,
    wall_keys: HashMap<String, String>,
    /// IFC wall -> the WALLs made from it
    wall_lines: HashMap<u32, Vec<WallLine>>,
    /// Materials whose colour the file gives (the others take their first element's)
    coloured: HashSet<String>,
}

impl<'a> Importer<'a> {
    fn new(f: &'a File) -> Self {
        let (s, angle) = units(f);
        let mut im = Importer {
            f,
            g: Geom::new(f, angle),
            s,
            shift: DVec2::ZERO,
            contained: HashMap::new(),
            whole: HashMap::new(),
            has_parts: HashSet::new(),
            material_of: HashMap::new(),
            type_of: HashMap::new(),
            voids: HashMap::new(),
            psets: HashMap::new(),
            own: false,
            fills: HashMap::new(),
            done: HashSet::new(),
            p: Project {
                format: sumi_file::FILE_FORMAT.into(),
                version: sumi_file::FILE_VERSION,
                ..Default::default()
            },
            r: Report {
                schema: f.schema.clone(),
                origin: f
                    .ents
                    .values()
                    .find(|e| e.ty == "IFCAPPLICATION")
                    .and_then(|a| text(a.a(2)))
                    .unwrap_or_else(|| f.origin.clone()),
                unit: s,
                ..Default::default()
            },
            entities: Vec::new(),
            next: 0x4100,
            level_of: HashMap::new(),
            levels: Vec::new(),
            nodes: HashMap::new(),
            opening_keys: HashMap::new(),
            wall_keys: HashMap::new(),
            wall_lines: HashMap::new(),
            coloured: HashSet::new(),
        };
        im.relations();
        im
    }

    fn id(&mut self) -> String {
        self.next += 1;
        format!("{:X}", self.next)
    }

    fn relations(&mut self) {
        for e in self.f.ents.values() {
            match e.ty.as_str() {
                "IFCRELCONTAINEDINSPATIALSTRUCTURE" => {
                    if let Some(st) = e.a(5).as_ref() {
                        for x in e.a(4).refs() {
                            self.contained.insert(x, st);
                        }
                    }
                }
                "IFCRELAGGREGATES" | "IFCRELNESTS" => {
                    if let Some(w) = e.a(4).as_ref() {
                        let parts = e.a(5).refs();
                        if !parts.is_empty() {
                            self.has_parts.insert(w);
                        }
                        for x in parts {
                            self.whole.insert(x, w);
                        }
                    }
                }
                "IFCRELASSOCIATESMATERIAL" => {
                    if let Some(m) = e.a(5).as_ref() {
                        for x in e.a(4).refs() {
                            self.material_of.insert(x, m);
                        }
                    }
                }
                "IFCRELDEFINESBYTYPE" => {
                    if let Some(t) = e.a(5).as_ref() {
                        for x in e.a(4).refs() {
                            self.type_of.insert(x, t);
                        }
                    }
                }
                "IFCRELDEFINESBYPROPERTIES" => {
                    if let Some(d) = e.a(5).as_ref() {
                        for x in e.a(4).refs() {
                            self.psets.entry(x).or_default().push(d);
                        }
                    }
                }
                "IFCRELVOIDSELEMENT" => {
                    if let (Some(w), Some(o)) = (e.a(4).as_ref(), e.a(5).as_ref()) {
                        self.voids.entry(w).or_default().push(o);
                    }
                }
                "IFCRELFILLSELEMENT" => {
                    if let (Some(o), Some(x)) = (e.a(4).as_ref(), e.a(5).as_ref()) {
                        self.fills.insert(o, x);
                    }
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------------ coordinates

    /// A point of the file (its units, Z up) in sumi's (metres, Y up, north -Z), moved to the origin.
    fn to_sumi(&self, p: DVec3) -> DVec3 {
        let q = p * self.s;
        DVec3::new(q.x - self.shift.x, q.z, -(q.y - self.shift.y))
    }

    /// A point in metres (Z up) in sumi's.
    fn to_sumi_m(&self, p: DVec3) -> DVec3 {
        self.to_sumi(p / self.s)
    }

    /// A mesh in metres (still Z up).
    fn metres(&self, mut m: Mesh) -> Mesh {
        m.transform(&DMat4::from_scale(DVec3::splat(self.s)));
        m
    }

    fn products(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .f
            .ents
            .iter()
            .filter(|(_, e)| {
                e.ty.starts_with("IFC")
                    && !SPATIAL.contains(&e.ty.as_str())
                    && self.f.at(e.a(6)).is_some_and(|r| r.ty == "IFCPRODUCTDEFINITIONSHAPE")
            })
            .map(|(id, _)| *id)
            .collect();
        v.sort_unstable();
        v
    }

    /// Far from the origin (georeferenced coordinates): the products' places' middle goes to it.
    fn find_shift(&mut self, products: &[u32]) {
        let mut xs: Vec<f64> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        for &id in products {
            let Some(e) = self.f.get(id) else { continue };
            let t = self.g.placement(e.a(5).as_ref()).w_axis.truncate() * self.s;
            xs.push(t.x);
            ys.push(t.y);
        }
        if xs.is_empty() {
            return;
        }
        xs.sort_by(f64::total_cmp);
        ys.sort_by(f64::total_cmp);
        let mid = DVec2::new(xs[xs.len() / 2], ys[ys.len() / 2]);
        if mid.length() > 1000.0 {
            self.shift = DVec2::new(mid.x.round(), mid.y.round());
            self.r.moved = Some((self.shift.x, self.shift.y));
        }
    }

    // ------------------------------------------------------------------ storeys

    fn storeys(&mut self) {
        let mut found: Vec<(f64, String, u32)> = Vec::new();
        for (&id, e) in &self.f.ents {
            if e.ty != "IFCBUILDINGSTOREY" {
                continue;
            }
            let z = self.g.placement(e.a(5).as_ref()).w_axis.z * self.s;
            let name = text(e.a(2)).or_else(|| text(e.a(7))).unwrap_or_else(|| format!("Level {:.2}", z));
            found.push((z, name, id));
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        self.r.storeys = found.len();
        if found.is_empty() {
            found.push((0.0, "Level 0".into(), 0));
        }
        let mut names: HashSet<String> = HashSet::new();
        for (z, name, id) in found {
            // two storeys at one height are one level
            if let Some(last) = self.levels.last() {
                if (last.0 - z).abs() < 0.001 {
                    let n = last.1.clone();
                    self.level_of.insert(id, n);
                    continue;
                }
            }
            let mut n = name.clone();
            let mut k = 2;
            while !names.insert(n.clone()) {
                n = format!("{name} ({k})");
                k += 1;
            }
            self.level_of.insert(id, n.clone());
            self.levels.push((z, n));
        }
        let lv: Vec<(f64, String)> = if self.own { Vec::new() } else { self.levels.clone() };
        for (i, (z, n)) in lv.iter().enumerate() {
            let height = if i == 0 { 1.0 } else { z - lv[i - 1].0 };
            let id = self.id();
            self.p.levels.push(Level {
                id,
                name: n.clone(),
                elevation: round(*z),
                height: round(height),
                extra: Map::new(),
            });
        }
    }

    /// The level an element is on: its storey's, else the highest at or under its base.
    fn level(&self, id: u32, base: f64) -> String {
        let mut x = id;
        for _ in 0..16 {
            if let Some(st) = self.contained.get(&x) {
                if let Some(n) = self.level_of.get(st) {
                    return n.clone();
                }
            }
            match self.whole.get(&x) {
                Some(&w) => x = w,
                None => break,
            }
        }
        self.levels
            .iter()
            .rev()
            .find(|(z, _)| *z <= base + 0.01)
            .or(self.levels.first())
            .map(|l| l.1.clone())
            .unwrap_or_default()
    }

    /// The name of the level at that height exactly, "" if none is.
    fn level_at(&self, y: f64) -> String {
        self.levels.iter().find(|(z, _)| (z - y).abs() < 0.001).map(|l| l.1.clone()).unwrap_or_default()
    }

    // ------------------------------------------------------------------ names and materials

    /// An element's type: its type object's name, else its ObjectType; Revit's "Family:Type:id" as its type.
    fn type_name(&self, id: u32, e: &Ent) -> Option<String> {
        self.type_of
            .get(&id)
            .and_then(|t| self.f.get(*t))
            .and_then(|t| text(t.a(2)))
            .or_else(|| text(e.a(4)))
            .map(|n| short_type(&n))
    }

    /// The material of an element (its own, else its type's): the name of the thickest layer's, or the first.
    fn material(&mut self, id: u32) -> Option<String> {
        let sel = self.material_of.get(&id).or_else(|| self.type_of.get(&id).and_then(|t| self.material_of.get(t)))?;
        let m = self.material_entity(*sel, 0)?;
        let name = text(self.f.get(m)?.a(0))?;
        self.add_material(&name, m);
        Some(name)
    }

    /// The `IfcMaterial` a material select comes to.
    fn material_entity(&self, id: u32, depth: usize) -> Option<u32> {
        if depth > 6 {
            return None;
        }
        let e = self.f.get(id)?;
        let next = |v: &V| v.as_ref().and_then(|r| self.material_entity(r, depth + 1));
        match e.ty.as_str() {
            "IFCMATERIAL" => Some(id),
            "IFCMATERIALLAYERSETUSAGE" | "IFCMATERIALPROFILESETUSAGE" | "IFCMATERIALPROFILESETUSAGETAPERING" => next(e.a(0)),
            "IFCMATERIALLAYERSET" => {
                let mut layers: Vec<(f64, u32)> = e
                    .a(0)
                    .refs()
                    .into_iter()
                    .filter_map(|l| {
                        let l = self.f.get(l)?;
                        Some((l.a(1).as_f64().unwrap_or(0.0), l.a(0).as_ref()?))
                    })
                    .collect();
                layers.sort_by(|a, b| b.0.total_cmp(&a.0));
                layers.first().and_then(|l| self.material_entity(l.1, depth + 1))
            }
            "IFCMATERIALLAYER" | "IFCMATERIALLAYERWITHOFFSETS" => next(e.a(0)),
            "IFCMATERIALLIST" => e.a(0).refs().first().and_then(|&m| self.material_entity(m, depth + 1)),
            "IFCMATERIALCONSTITUENTSET" => {
                e.a(2).refs().first().and_then(|&c| self.material_entity(c, depth + 1))
            }
            "IFCMATERIALCONSTITUENT" => next(e.a(2)),
            "IFCMATERIALPROFILESET" => e.a(2).refs().first().and_then(|&c| self.material_entity(c, depth + 1)),
            "IFCMATERIALPROFILE" | "IFCMATERIALPROFILEWITHOFFSETS" => next(e.a(2)),
            _ => None,
        }
    }

    fn material_colour(&self, mat: u32) -> Option<[f32; 4]> {
        for e in self.f.ents.values() {
            if e.ty == "IFCMATERIALDEFINITIONREPRESENTATION" && e.a(3).as_ref() == Some(mat) {
                for r in e.a(2).refs() {
                    for it in self.f.get(r)?.a(3).refs() {
                        if let Some(c) = self.f.get(it).and_then(|s| self.g.style_colour(s.a(1))) {
                            return Some(c);
                        }
                    }
                }
            }
        }
        None
    }

    /// The entities made since `from` take the body's colour when it isn't their material's (two roofs of one
    /// material, coloured apart).
    fn own_colour(&mut self, from: usize, material: &str, mesh: &Mesh) {
        let Some(c) = mesh.main_colour().map(rgb_int) else { return };
        if self.p.materials.iter().any(|m| m.name == material && m.colour == c) {
            return;
        }
        for x in &mut self.entities[from..] {
            if x.entity != "NODE" {
                x.extra.insert("rgb".into(), c.into());
            }
        }
    }

    /// A material the file gives no colour takes this one (its first element's), once.
    fn colour_material(&mut self, name: &str, mesh: &Mesh) {
        if name.is_empty() || self.coloured.contains(name) {
            return;
        }
        if let (Some(c), Some(m)) = (mesh.main_colour(), self.p.materials.iter_mut().find(|m| m.name == name)) {
            m.colour = rgb_int(c);
            self.coloured.insert(name.to_string());
        }
    }

    fn add_material(&mut self, name: &str, ifc: u32) {
        if self.p.materials.iter().any(|m| m.name == name) {
            return;
        }
        let low = name.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|x| low.contains(x));
        // what the name says it is: enough for its weight and, for concrete and steel, a calculation
        let (cat, density, e, g, strength, colour) = if has(&["concrete", "hormig", "beton", "béton", "cement"]) {
            ("concrete", 2400.0, 26500.0, 11000.0, 21.0, 0xA8A8A0)
        } else if has(&["steel", "acero", "metal", "iron", "hierro", "stahl"]) {
            ("metal", 7850.0, 210000.0, 81000.0, 235.0, 0x70757A)
        } else if has(&["wood", "timber", "madera", "pine", "pino", "oak", "holz", "plywood"]) {
            ("wood", 500.0, 10000.0, 600.0, 0.0, 0xB08850)
        } else if has(&["brick", "ladrillo", "masonry", "mampost", "block", "bloque", "cmu"]) {
            ("masonry", 1800.0, 0.0, 0.0, 0.0, 0xB86048)
        } else if has(&["glass", "vidrio", "glazing", "glas"]) {
            ("glass", 2500.0, 0.0, 0.0, 0.0, 0x9EC6DA)
        } else if has(&["gypsum", "plaster", "yeso", "drywall", "durlock"]) {
            ("other", 900.0, 0.0, 0.0, 0.0, 0xE8E4DC)
        } else {
            ("other", 0.0, 0.0, 0.0, 0.0, 0x80_8080)
        };
        let own = self.material_colour(ifc).map(rgb_int);
        if own.is_some() {
            self.coloured.insert(name.to_string());
        }
        let colour = own.unwrap_or(colour);
        let id = self.id();
        self.p.materials.push(Material {
            id,
            name: name.to_string(),
            category: cat.into(),
            density,
            e,
            g,
            strength,
            texture: String::new(),
            colour,
            extra: Map::new(),
        });
    }

    // ------------------------------------------------------------------ the run

    fn run(mut self) -> (Project, Report) {
        let products = self.products();
        // sumi-designer's own file: its tables and what went as no IFC element, as they were
        if let Some((tables, rest)) = self.sumi_tables() {
            self.p = tables;
            for m in &mut self.p.models {
                m.entities.clear();
            }
            self.entities = rest;
            self.own = true;
            self.next = self.next.max(self.highest_id());
            self.r.restored = Some(0);
        } else {
            self.find_shift(&products);
        }
        self.storeys();
        // fillings go after the walls (those that the walls took aren't built again)
        let (mut first, mut later): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
        for id in products {
            let fill = self.f.get(id).is_some_and(|e| e.ty.starts_with("IFCDOOR") || e.ty.starts_with("IFCWINDOW"));
            if fill { later.push(id) } else { first.push(id) }
        }
        for id in first.into_iter().chain(later) {
            self.product(id);
        }
        if self.own {
            self.r.rooms = self.p.rooms.len();
        } else {
            self.rooms();
        }
        if self.r.storeys == 0 {
            self.r.notes.push("the file has no storeys: everything is on one level".into());
        }
        let skipped: Vec<(String, usize)> = self.g.skipped.borrow().iter().map(|(k, v)| (k.clone(), *v)).collect();
        for (k, v) in skipped {
            self.r.skipped.insert(k.trim_start_matches("IFC").to_lowercase(), v);
        }
        let mut model = sumi_file::Model {
            id: "4001".into(),
            name: "Model1".into(),
            ..Default::default()
        };
        model.entities = std::mem::take(&mut self.entities);
        match self.p.models.iter_mut().find(|m| !m.is_auxiliar).filter(|_| self.own) {
            Some(m) => m.entities = model.entities,
            None => self.p.models.push(model),
        }
        let seed = self.p.drawing.get("HandSeed").and_then(Value::as_i64).unwrap_or(0).max(self.next + 1);
        self.p.drawing.insert("HandSeed".into(), seed.into());
        if !self.own {
            if let Some(t) = self.p.wall_types.first() {
                self.p.current.wall_type = t.name.clone();
            }
        }
        (self.p, self.r)
    }

    fn product(&mut self, id: u32) {
        if self.done.contains(&id) {
            return;
        }
        let f = self.f;
        let Some(e) = f.get(id) else { return };
        if self.own {
            // a slab's floor: sumi draws it again from the slab's floor type
            if self.prop(id, "sumi-designer", "Entity").and_then(V::as_str) == Some("FLOORFINISH") {
                return;
            }
            if self.restore(id, e) {
                return;
            }
        }
        let body = self.g.body(e);
        if body.mesh.is_empty() {
            return;
        }
        // a whole whose parts have bodies is built from them
        if self.has_parts.contains(&id) && self.parts_have_bodies(id) {
            return;
        }
        let ty = e.ty.as_str();
        let first = self.entities.len();
        self.product_as(id, e, body);
        // what sumi exported goes back on its own part (the Parts panel's storey > discipline > part)
        if let Some(part) = self.prop(id, "sumi-designer", "Part").and_then(V::as_str).map(String::from) {
            for x in &mut self.entities[first..] {
                if x.entity != "NODE" {
                    x.layer = part.clone();
                }
            }
        }
        let _ = ty;
    }

    fn product_as(&mut self, id: u32, e: &Ent, body: geom::Body) {
        let ty = e.ty.as_str();
        let made = if WALLS.contains(&ty) && self.is_shear(id, e) {
            self.shear_wall(id, e, &body) || self.wall(id, e, &body)
        } else if WALLS.contains(&ty) {
            self.wall(id, e, &body)
        } else if SLABS.contains(&ty) {
            self.slab(id, e, &body)
        } else if COLUMNS.contains(&ty) || BEAMS.contains(&ty) {
            self.member(id, e, &body, COLUMNS.contains(&ty))
        } else if FOOTINGS.contains(&ty) {
            self.footing(id, e, &body)
        } else if MEMBERS.contains(&ty) && self.framing(id, e) {
            // a rafter, a post, a brace: upright, a column; else a beam
            let dir = body.extrusion.as_ref().map(|x| x.dir).or_else(|| self.prism(e, &body.mesh).map(|x| x.dir));
            let up = dir.is_some_and(|d| d.normalize_or_zero().z.abs() > 0.9999);
            self.member(id, e, &body, up)
        } else {
            false
        };
        if !made {
            // what the file voids (IfcRelVoidsElement) is cut from the mesh: its windows and doors show
            let mesh = self.cut_voids(id, body.mesh);
            self.mesh(id, e, mesh);
        }
    }

    /// `mesh` less its openings (IfcRelVoidsElement): each opening's body, when it is a convex solid (a box), is cut
    /// out of the faces. The reveals are not drawn.
    fn cut_voids(&mut self, id: u32, mut mesh: Mesh) -> Mesh {
        for o in self.voids.get(&id).cloned().unwrap_or_default() {
            let Some(oe) = self.f.get(o) else { continue };
            let om = self.g.body(oe).mesh;
            mesh = geom::subtract_convex(mesh, &om);
        }
        mesh
    }

    /// A member that is framing (not a curtain wall's mullion or plate): it can be a beam or a column.
    fn framing(&self, id: u32, e: &Ent) -> bool {
        if matches!(e.a(8).as_enum(), Some("MULLION" | "PLATE")) {
            return false;
        }
        let mut x = id;
        for _ in 0..8 {
            match self.whole.get(&x) {
                Some(&w) => {
                    if self.f.get(w).is_some_and(|we| we.ty.starts_with("IFCCURTAINWALL")) {
                        return false;
                    }
                    x = w;
                }
                None => break,
            }
        }
        true
    }

    fn parts_have_bodies(&self, id: u32) -> bool {
        self.whole
            .iter()
            .filter(|(_, w)| **w == id)
            .any(|(p, _)| self.f.get(*p).is_some_and(|pe| self.f.at(pe.a(6)).is_some()))
    }

    fn base_entity(&self, gender: &str, layer: &str, id: String, pts: &[DVec3], e: &Ent) -> Entity {
        let mut x = Entity {
            entity: gender.into(),
            id,
            layer: layer.into(),
            linetype: "CONTINUOUS".into(),
            color: 0,
            linewidth: 1,
            visible: true,
            pts: pts.iter().flat_map(|p| [round(p.x), round(p.y), round(p.z)]).collect(),
            ..Default::default()
        };
        let mut info = Map::new();
        info.insert("class".into(), e.ty.trim_start_matches("IFC").into());
        if let Some(g) = text(e.a(0)) {
            info.insert("guid".into(), g.into());
        }
        if let Some(n) = text(e.a(2)) {
            info.insert("name".into(), n.into());
        }
        x.extra.insert("ifc".into(), Value::Object(info));
        x
    }

    fn node(&mut self, p: DVec3, level: &str, e: &Ent) -> String {
        let key = ((p.x * 1000.0).round() as i64, (p.y * 1000.0).round() as i64, (p.z * 1000.0).round() as i64);
        if let Some(n) = self.nodes.get(&key) {
            return n.clone();
        }
        let id = self.id();
        let mut n = self.base_entity("NODE", "Structure/Nodes", id.clone(), &[p], e);
        n.extra.remove("ifc");
        n.set_element(&ElementData::Node(NodeData {
            level: level.to_string(),
            ..Default::default()
        }));
        self.entities.push(n);
        self.nodes.insert(key, id.clone());
        id
    }

    // ------------------------------------------------------------------ walls

    fn wall(&mut self, id: u32, e: &Ent, body: &geom::Body) -> bool {
        let mesh = self.metres(body.mesh.clone());
        let pts: Vec<DVec3> = mesh.points().collect();
        let axis: Vec<DVec3> = self.g.axis(e).into_iter().map(|p| p * self.s).collect();
        let straight_axis = axis.len() >= 2 && {
            let (a, b) = (axis[0].truncate(), axis[axis.len() - 1].truncate());
            let d = (b - a).normalize_or_zero();
            d != DVec2::ZERO && axis.iter().all(|p| (p.truncate() - a).perp_dot(d).abs() < 0.005)
        };
        if axis.len() >= 3 && !straight_axis {
            return self.curved_wall(id, e, &pts, &axis);
        }
        // which way it runs: its axis, else the way its footprint is thinnest
        let u = if straight_axis {
            (axis[axis.len() - 1].truncate() - axis[0].truncate()).normalize()
        } else {
            let place = self.g.placement(e.a(5).as_ref());
            let mut cands = vec![place.x_axis.truncate().truncate()];
            if let Some(x) = &body.extrusion {
                cands.push(x.frame.x_axis.truncate().truncate());
            }
            cands.extend(horizontal_edges(&mesh));
            match thinnest(&pts, &cands) {
                Some(u) => u,
                None => return false,
            }
        };
        let n = DVec2::new(-u.y, u.x);
        let (mut s0, mut s1, mut t0, mut t1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        let (mut z0, mut z1) = (f64::MAX, f64::MIN);
        for p in &pts {
            let q = p.truncate();
            s0 = s0.min(q.dot(u));
            s1 = s1.max(q.dot(u));
            t0 = t0.min(q.dot(n));
            t1 = t1.max(q.dot(n));
            z0 = z0.min(p.z);
            z1 = z1.max(p.z);
        }
        let thick = t1 - t0;
        if !(0.01..=1.5).contains(&thick) || s1 - s0 < 0.05 || z1 - z0 < 0.05 || s1 - s0 < thick * 0.5 {
            return false;
        }
        // its ends: the axis' (to the middle of the walls it meets, as sumi joins them), else the body's
        let (sa, sb) = if straight_axis {
            let a = axis[0].truncate().dot(u);
            let b = axis[axis.len() - 1].truncate().dot(u);
            (a.min(b), a.max(b))
        } else {
            (s0, s1)
        };
        let spec = self.wall_spec(id, e, thick, u, true);
        if let Some(t) = self.p.wall_types.iter().find(|t| t.name == spec.type_name) {
            let m = t.material.clone();
            self.colour_material(&m, &body.mesh);
        }
        // the type it takes has its sides the other way: the wall goes from its end to its start
        let (u, n, sa, sb, t0, t1, offset) =
            if spec.flip { (-u, -n, -sb, -sa, -t1, -t0, -spec.offset) } else { (u, n, sa, sb, t0, t1, spec.offset) };
        // sumi's line is on the core's middle: with the finishes on its sides, off the body's middle
        let tc = (t0 + t1) / 2.0 + offset;
        let at = |s: f64| (u * s + n * tc).extend(z0);
        let (a, b) = (at(sa), at(sb));
        let len = sb - sa;
        let openings = self.wall_openings(id, &|om: &Mesh, me: &mut Self, fill| me.opening(om, u, sa, len, z0, z1 - z0, fill));
        let head = wall_head(&pts, u, sa, z0, z1);
        let sid = self.emit_wall(e, a, b, z1 - z0, &spec, openings);
        if let (Some(h), Some(w)) = (head, self.entities.last_mut()) {
            w.extra.insert("head".into(), json!(h.iter().map(|p| [round(p.0), round(p.1)]).collect::<Vec<_>>()));
        }
        self.wall_lines.entry(id).or_default().push(WallLine { id: sid, a: a.truncate(), b: b.truncate(), thick, z0, z1 });
        true
    }

    /// The project's tables and the entities that went as no IFC element, when sumi-designer wrote the file.
    fn sumi_tables(&self) -> Option<(Project, Vec<Entity>)> {
        let (&project, _) = self.f.ents.iter().find(|(_, e)| e.ty == "IFCPROJECT")?;
        let m = self.pset_map(project, "sumi-designer");
        let tables: Project = serde_json::from_str(m.get("Tables")?.as_str()?).ok()?;
        let rest: Vec<Entity> =
            m.get("Entities").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
        Some((tables, rest))
    }

    /// The highest handle the project and its elements use (the new ones go after it).
    fn highest_id(&self) -> i64 {
        fn walk(v: &Value, best: &mut i64) {
            match v {
                Value::Object(m) => {
                    for (k, x) in m {
                        if k == "id" {
                            if let Some(n) = x.as_str().and_then(|s| i64::from_str_radix(s.split(['~', ':']).next().unwrap_or(""), 16).ok()) {
                                *best = (*best).max(n);
                            }
                        }
                        walk(x, best);
                    }
                }
                Value::Array(a) => a.iter().for_each(|x| walk(x, best)),
                _ => {}
            }
        }
        let mut best = 0;
        walk(&serde_json::to_value(&self.p).unwrap_or(Value::Null), &mut best);
        for e in &self.entities {
            if let Ok(n) = i64::from_str_radix(e.id.split(['~', ':']).next().unwrap_or(""), 16) {
                best = best.max(n);
            }
        }
        for e in self.f.ents.values() {
            if e.ty == "IFCPROPERTYSINGLEVALUE" && e.a(0).as_str() == Some("Id") {
                if let Some(n) = e.a(2).as_str().and_then(|s| i64::from_str_radix(s.split(['~', ':']).next().unwrap_or(""), 16).ok()) {
                    best = best.max(n);
                }
            }
        }
        best
    }

    /// An element sumi-designer exported, rebuilt as it was from its set: its type, id, part, points, data and
    /// the rest it had. Its doors and windows are its openings again.
    fn restore(&mut self, id: u32, e: &Ent) -> bool {
        let own = self.pset_map(id, "sumi-designer");
        let Some(gender) = own.get("Entity").and_then(Value::as_str).map(String::from) else { return false };
        if gender == "MESH" {
            return false;
        }
        let Some(pts) = own.get("Points").and_then(Value::as_str).and_then(|s| serde_json::from_str::<Vec<f64>>(s).ok()) else {
            return false;
        };
        let text_of = |k: &str| own.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let mut x = Entity {
            entity: gender.clone(),
            id: text_of("Id"),
            layer: text_of("Part"),
            linetype: "CONTINUOUS".into(),
            linewidth: 1,
            visible: true,
            pts,
            ..Default::default()
        };
        if let Some(Value::Object(m)) = own.get("Extra").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok()) {
            x.extra.extend(m);
        }
        if let Some(Value::Object(m)) = own.get("Props").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok()) {
            x.props = Some(m);
        }
        // its GlobalId, so that exporting it again keeps it
        if let Some(g) = text(e.a(0)) {
            x.extra.insert("ifc".into(), json!({"guid": g}));
        }
        if let Some(d) = ElementData::from_json(&gender, &own) {
            match &d {
                ElementData::Wall(w) => {
                    self.r.walls += 1;
                    self.r.openings += w.openings.split('|').filter(|o| !o.is_empty() && *o != "none").count();
                }
                ElementData::ShearWall(_) => self.r.shear_walls += 1,
                ElementData::Slab(_) => self.r.slabs += 1,
                ElementData::Member(_) if gender == "COLUMN" => self.r.columns += 1,
                ElementData::Member(_) => self.r.beams += 1,
                _ => {}
            }
            x.set_element(&d);
        }
        for o in self.voids.get(&id).cloned().unwrap_or_default() {
            if let Some(f) = self.fills.get(&o) {
                self.done.insert(*f);
            }
        }
        self.entities.push(x);
        if let Some(n) = &mut self.r.restored {
            *n += 1;
        }
        true
    }

    /// An element's property (`set` its property set's name), as the file has it.
    fn prop(&self, id: u32, set: &str, name: &str) -> Option<&V> {
        for &d in self.psets.get(&id)? {
            let Some(ps) = self.f.get(d).filter(|x| x.ty == "IFCPROPERTYSET" && x.a(2).as_str() == Some(set)) else { continue };
            for p in ps.a(4).refs() {
                let Some(pv) = self.f.get(p) else { continue };
                if pv.a(0).as_str() == Some(name) {
                    return Some(pv.a(2));
                }
            }
        }
        None
    }

    /// A set's properties as sumi data (texts and numbers), for what sumi wrote itself.
    fn pset_map(&self, id: u32, set: &str) -> Map<String, Value> {
        let mut m = Map::new();
        for &d in self.psets.get(&id).into_iter().flatten() {
            let Some(ps) = self.f.get(d).filter(|x| x.ty == "IFCPROPERTYSET" && x.a(2).as_str() == Some(set)) else { continue };
            for p in ps.a(4).refs() {
                let Some(pv) = self.f.get(p) else { continue };
                let Some(name) = pv.a(0).as_str() else { continue };
                let v = pv.a(2);
                let val = match v {
                    V::Typed(t, b) if t == "IFCLABEL" || t == "IFCTEXT" || t == "IFCIDENTIFIER" => b.as_str().map(Value::from),
                    V::Typed(_, b) => b.as_f64().map(sumi_file::data::number),
                    _ => None,
                };
                if let Some(val) = val {
                    m.insert(name.to_string(), val);
                }
            }
        }
        m
    }

    /// A wall that is structure: marked SHEAR, sumi's own shear wall, or load-bearing and of concrete.
    fn is_shear(&mut self, id: u32, e: &Ent) -> bool {
        if e.a(8).as_enum() == Some("SHEAR") {
            return true;
        }
        if self.prop(id, "sumi-designer", "Entity").and_then(V::as_str) == Some("SHEARWALL") {
            return true;
        }
        let bearing = matches!(self.prop(id, "Pset_WallCommon", "LoadBearing"), Some(V::Typed(_, b)) if b.as_enum() == Some("T"));
        bearing && self.material(id).is_some_and(|m| self.p.materials.iter().any(|x| x.name == m && x.category == "concrete"))
    }

    /// A shear wall: a concrete plate on its base line from its bottom to its top (sumi's points: the base's two
    /// ends, then the top's over them), its data from sumi's own set when it has one.
    fn shear_wall(&mut self, id: u32, e: &Ent, body: &geom::Body) -> bool {
        let mesh = self.metres(body.mesh.clone());
        let pts: Vec<DVec3> = mesh.points().collect();
        let place = self.g.placement(e.a(5).as_ref());
        let mut cands = vec![place.x_axis.truncate().truncate()];
        cands.extend(horizontal_edges(&mesh));
        let Some(u) = thinnest(&pts, &cands) else { return false };
        let n = DVec2::new(-u.y, u.x);
        let (mut s0, mut s1, mut t0, mut t1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in &pts {
            let q = p.truncate();
            s0 = s0.min(q.dot(u));
            s1 = s1.max(q.dot(u));
            t0 = t0.min(q.dot(n));
            t1 = t1.max(q.dot(n));
            z0 = z0.min(p.z);
            z1 = z1.max(p.z);
        }
        let thick = t1 - t0;
        if !(0.01..=2.0).contains(&thick) || s1 - s0 < 0.05 || z1 - z0 < 0.05 {
            return false;
        }
        let tc = (t0 + t1) / 2.0;
        let at = |s: f64, z: f64| self.to_sumi_m((u * s + n * tc).extend(z));
        let corners = [at(s0, z0), at(s1, z0), at(s1, z1), at(s0, z1)];
        let own = self.pset_map(id, "sumi-designer");
        let mut d = if own.is_empty() { ShearWallData::default() } else { ShearWallData::from_json(&own) };
        d.thickness = round(thick);
        d.height = round(z1 - z0);
        d.length = round(s1 - s0);
        if d.material.is_empty() || own.get("Material").is_none() {
            d.material = self.material(id).unwrap_or_else(|| "H21".into());
            if d.material == "H21" && !self.p.materials.iter().any(|m| m.name == "H21") {
                self.add_material("H21", 0);
            }
        }
        if own.get("Level").is_none() {
            d.level = self.level(id, z0);
        }
        self.colour_material(&d.material, &body.mesh);
        let eid = self.id();
        let mut x = self.base_entity("SHEARWALL", "Structure/Shear walls", eid.clone(), &corners, e);
        x.set_element(&ElementData::ShearWall(d));
        self.entities.push(x);
        self.r.shear_walls += 1;
        let (a, b) = ((u * s0 + n * tc), (u * s1 + n * tc));
        self.wall_lines.entry(id).or_default().push(WallLine { id: eid, a, b, thick, z0, z1 });
        true
    }

    /// A wall whose axis is an arc (or any curve): straight walls along its chords, 10 degrees or less each, on the
    /// circle through the axis' ends and middle; each opening on the chord its middle is on.
    fn curved_wall(&mut self, id: u32, e: &Ent, pts: &[DVec3], axis: &[DVec3]) -> bool {
        let (p0, pm, p1) = (axis[0].truncate(), axis[axis.len() / 2].truncate(), axis[axis.len() - 1].truncate());
        let Some(c) = circle_centre(p0, pm, p1) else { return false };
        let ang = |p: DVec2| (p - c).y.atan2((p - c).x);
        // the sweep from the start to the end through the middle
        let (a0, am, a1) = (ang(p0), ang(pm), ang(p1));
        let norm = |x: f64| x.rem_euclid(std::f64::consts::TAU);
        let ccw = norm(am - a0) < norm(a1 - a0);
        let sweep = if ccw { norm(a1 - a0) } else { -norm(a0 - a1) };
        if sweep.abs() < 1e-3 {
            return false;
        }
        let (mut r0, mut r1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in pts {
            let r = (p.truncate() - c).length();
            r0 = r0.min(r);
            r1 = r1.max(r);
            z0 = z0.min(p.z);
            z1 = z1.max(p.z);
        }
        let thick = r1 - r0;
        if !(0.01..=1.5).contains(&thick) || z1 - z0 < 0.05 {
            return false;
        }
        let k = ((sweep.abs() / 10f64.to_radians() - 1e-6).ceil() as usize).max(1);
        let at_angle = |t: f64, r: f64| c + DVec2::new(t.cos(), t.sin()) * r;
        // the chord's direction at the start, for the finishes' sides
        let u0 = (at_angle(a0 + sweep / k as f64, 1.0) - at_angle(a0, 1.0)).normalize();
        let spec = self.wall_spec(id, e, thick, u0, false);
        // sumi's line: the core's middle; on the inside of the curve, n points to the centre when ccw
        let rc = (r0 + r1) / 2.0 - if ccw { spec.offset } else { -spec.offset };
        // each opening's middle angle, from the start
        let mut ops: Vec<(f64, u32)> = Vec::new();
        for o in self.voids.get(&id).cloned().unwrap_or_default() {
            let Some(oe) = self.f.get(o) else { continue };
            let om = self.metres(self.g.body(oe).mesh);
            let Some((lo, hi)) = om.bounds() else { continue };
            let t = norm((ang(((lo + hi) / 2.0).truncate()) - a0) * sweep.signum()) * sweep.signum();
            ops.push((t, o));
        }
        for i in 0..k {
            let (ta, tb) = (a0 + sweep * i as f64 / k as f64, a0 + sweep * (i + 1) as f64 / k as f64);
            let (a2, b2) = (at_angle(ta, rc), at_angle(tb, rc));
            let u = (b2 - a2).normalize();
            let sa = a2.dot(u);
            let len = (b2 - a2).length();
            let (lo, hi) = (sweep * i as f64 / k as f64, sweep * (i + 1) as f64 / k as f64);
            let mine: Vec<u32> = ops
                .iter()
                .filter(|(t, _)| {
                    let (l, h) = if lo < hi { (lo, hi) } else { (hi, lo) };
                    *t >= l - 1e-9 && *t < h + 1e-9
                })
                .map(|x| x.1)
                .collect();
            let mut list: Vec<(f64, String)> = Vec::new();
            for o in mine {
                let Some(oe) = self.f.get(o) else { continue };
                let om = self.metres(self.g.body(oe).mesh);
                let fill = self.fills.get(&o).copied();
                if let Some(x) = self.opening(&om, u, sa, len, z0, z1 - z0, fill) {
                    if let Some(f) = fill {
                        self.done.insert(f);
                    }
                    list.push(x);
                }
            }
            list.sort_by(|x, y| x.0.total_cmp(&y.0));
            self.r.openings += list.len();
            let openings = list.into_iter().map(|x| x.1).collect::<Vec<_>>().join("|");
            let (a, b) = (a2.extend(z0), b2.extend(z0));
            let sid = self.emit_wall(e, a, b, z1 - z0, &spec, openings);
            self.wall_lines.entry(id).or_default().push(WallLine { id: sid, a: a2, b: b2, thick, z0, z1 });
        }
        self.r.curved += 1;
        true
    }

    /// A wall's openings ("type;from;sill|..." in order along it), measured by `one`.
    #[allow(clippy::type_complexity)]
    fn wall_openings(&mut self, id: u32, one: &dyn Fn(&Mesh, &mut Self, Option<u32>) -> Option<(f64, String)>) -> String {
        let mut list: Vec<(f64, String)> = Vec::new();
        for o in self.voids.get(&id).cloned().unwrap_or_default() {
            let Some(oe) = self.f.get(o) else { continue };
            let om = self.metres(self.g.body(oe).mesh);
            let fill = self.fills.get(&o).copied();
            if let Some(x) = one(&om, self, fill) {
                if let Some(f) = fill {
                    self.done.insert(f);
                }
                list.push(x);
            }
        }
        list.sort_by(|x, y| x.0.total_cmp(&y.0));
        self.r.openings += list.len();
        list.into_iter().map(|x| x.1).collect::<Vec<_>>().join("|")
    }

    /// A WALL from a to b (file metres, Z up, at its base), its height, type and openings; its id.
    fn emit_wall(&mut self, e: &Ent, a: DVec3, b: DVec3, height: f64, spec: &WallSpec, openings: String) -> String {
        let (pa, pb) = (self.to_sumi_m(a), self.to_sumi_m(b));
        let eid = self.id();
        let mut w = self.base_entity("WALL", spec.layer, eid.clone(), &[pa, pb], e);
        w.set_element(&ElementData::Wall(WallData {
            type_name: spec.type_name.clone(),
            openings,
            height: round(height),
            ..Default::default()
        }));
        self.entities.push(w);
        self.r.walls += 1;
        eid
    }

    /// A wall's type (its core, and its other layers as the finishes of its two sides when the file has them and
    /// they make up its thickness), its part, and how far the core's middle is from the body's (along n = u turned
    /// left, in the file's plan).
    fn wall_spec(&mut self, id: u32, e: &Ent, thick: f64, u: DVec2, can_flip: bool) -> WallSpec {
        let tname = self.type_name(id, e).unwrap_or_else(|| "Wall".into());
        let layers = self.layers(id).filter(|l| l.len() > 1 && (l.iter().map(|x| x.1).sum::<f64>() - thick).abs() < 0.006);
        let (core_mat, core_t, side_a, side_b, offset) = match &layers {
            Some(l) => {
                let k = core_layer(l);
                // the way the layers go (first at the far side from it): IfcMaterialLayerSetUsage's
                let d = self.layer_direction(id, e);
                // sumi's side A is to the right of the line (-n here)
                let a_dir = DVec2::new(u.y, -u.x);
                let before: Vec<(String, f64)> = l[..k].iter().rev().cloned().collect();
                let after: Vec<(String, f64)> = l[k + 1..].to_vec();
                let (a, b) = if d.dot(a_dir) > 0.0 { (after, before) } else { (before, after) };
                let ta: f64 = a.iter().map(|x| x.1).sum();
                let tb: f64 = b.iter().map(|x| x.1).sum();
                // the core's middle, from the body's, along A: (tb - ta) / 2; along n: the other way
                (l[k].0.clone(), l[k].1, a, b, -(tb - ta) / 2.0)
            }
            None => (self.material(id).unwrap_or_default(), thick, vec![], vec![], 0.0),
        };
        let kind = wall_kind(&format!("{tname} {core_mat}"));
        let fa = self.finish(&side_a);
        let fb = self.finish(&side_b);
        let mm = (core_t * 1000.0).round() as i64;
        let key = format!("{tname}|{mm}|{fa}|{fb}|{core_mat}");
        let layer = match kind {
            "blocks" => "Walling/Blocks",
            "steelframe" | "panels" => "Walling/Frames",
            _ => "Walling/Bricks",
        };
        let mirrored = format!("{tname}|{mm}|{fb}|{fa}|{core_mat}");
        if can_flip && fa != fb && !self.wall_keys.contains_key(&key) {
            if let Some(n) = self.wall_keys.get(&mirrored) {
                return WallSpec { type_name: n.clone(), layer, offset, flip: true };
            }
        }
        let type_name = match self.wall_keys.get(&key) {
            Some(n) => n.clone(),
            None => {
                let mut n = clean(&tname);
                if self.p.wall_types.iter().any(|t| t.name == n) {
                    n = format!("{n} {}", (thick * 1000.0).round() as i64);
                }
                let mut k = 2;
                let base = n.clone();
                while self.p.wall_types.iter().any(|t| t.name == n) {
                    n = format!("{base} ({k})");
                    k += 1;
                }
                let id = self.id();
                self.p.wall_types.push(WallType {
                    id,
                    name: n.clone(),
                    kind: kind.into(),
                    material: core_mat.clone(),
                    thickness: mm as f64 / 1000.0,
                    finish_a: fa,
                    finish_b: fb,
                    extra: Map::new(),
                });
                self.wall_keys.insert(key, n.clone());
                n
            }
        };
        WallSpec { type_name, layer, offset, flip: false }
    }

    /// An element's material layers (material, thickness in metres), in the file's order.
    fn layers(&mut self, id: u32) -> Option<Vec<(String, f64)>> {
        let sel = *self.material_of.get(&id).or_else(|| self.type_of.get(&id).and_then(|t| self.material_of.get(t)))?;
        let mut e = self.f.get(sel)?;
        if e.ty == "IFCMATERIALLAYERSETUSAGE" {
            e = self.f.at(e.a(0))?;
        }
        if e.ty != "IFCMATERIALLAYERSET" {
            return None;
        }
        let mut out = Vec::new();
        for l in e.a(0).refs() {
            let l = self.f.get(l)?;
            let t = l.a(1).as_f64()? * self.s;
            let name = match l.a(0).as_ref() {
                Some(m) => {
                    let n = text(self.f.get(m)?.a(0)).unwrap_or_else(|| "Material".into());
                    self.add_material(&n, m);
                    n
                }
                None => "Air".to_string(),
            };
            if t > 0.0 {
                out.push((name, t));
            }
        }
        Some(out)
    }

    /// The way an element's layers are laid (in plan): its usage's direction and sense, else its placement's y.
    fn layer_direction(&self, id: u32, e: &Ent) -> DVec2 {
        let place = self.g.placement(e.a(5).as_ref());
        let usage = self.material_of.get(&id).and_then(|m| self.f.get(*m)).filter(|u| u.ty == "IFCMATERIALLAYERSETUSAGE");
        let (axis, sense) = match usage {
            Some(u) => (u.a(1).as_enum().unwrap_or("AXIS2"), if u.a(2).as_enum() == Some("NEGATIVE") { -1.0 } else { 1.0 }),
            None => ("AXIS2", 1.0),
        };
        let v = match axis {
            "AXIS1" => place.x_axis,
            "AXIS3" => place.z_axis,
            _ => place.y_axis,
        };
        v.truncate().truncate().normalize_or_zero() * sense
    }

    /// A finish of these layers (from the core outward), made with its coats when new; its name ("" for none).
    fn finish(&mut self, layers: &[(String, f64)]) -> String {
        if layers.is_empty() {
            return String::new();
        }
        let mut coats = Vec::new();
        for (m, t) in layers {
            let mm = (t * 1000.0).round() as i64;
            let name = clean(&format!("{m} {mm} mm"));
            if !self.p.coats.iter().any(|c| c.get("Name").and_then(Value::as_str) == Some(name.as_str())) {
                let id = self.id();
                let mut c = json!({"id": id, "Name": name, "Thickness": round(*t), "Material": m});
                let kind = coat_kind(m);
                if !kind.is_empty() {
                    c["Kind"] = json!(kind);
                }
                self.p.coats.push(c);
            }
            coats.push(name);
        }
        let name = coats.join(" + ");
        if !self.p.finishes.iter().any(|f| f.name == name) {
            let id = self.id();
            self.p.finishes.push(sumi_file::model::Finish { id, name: name.clone(), layers: coats, extra: Map::new() });
        }
        name
    }

    /// One opening of a wall: (from its start, "type;from;sill"), its type made when new.
    #[allow(clippy::too_many_arguments)]
    fn opening(&mut self, m: &Mesh, u: DVec2, sa: f64, len: f64, z0: f64, wall_h: f64, fill: Option<u32>) -> Option<(f64, String)> {
        let (mut a, mut b, mut lo, mut hi) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in m.points() {
            let s = p.truncate().dot(u) - sa;
            a = a.min(s);
            b = b.max(s);
            lo = lo.min(p.z - z0);
            hi = hi.max(p.z - z0);
        }
        let (a, b) = (a.max(0.0), b.min(len));
        let (lo, hi) = (lo.max(0.0), hi.min(wall_h));
        if b - a < 0.05 || hi - lo < 0.05 {
            return None;
        }
        let (w, h) = (b - a, hi - lo);
        let (kind, name) = match fill.and_then(|x| Some((x, self.f.get(x)?))) {
            Some((x, fe)) => {
                let kind = if fe.ty.starts_with("IFCDOOR") { "door" } else { "window" };
                let fallback = if kind == "door" { "Door" } else { "Window" };
                (kind, self.type_name(x, fe).unwrap_or_else(|| fallback.into()))
            }
            None => ("hole", "Hole".to_string()),
        };
        let wmm = (w * 1000.0).round() as i64;
        let hmm = (h * 1000.0).round() as i64;
        let key = (kind.to_string(), name.clone(), wmm, hmm);
        let tname = match self.opening_keys.get(&key) {
            Some(n) => n.clone(),
            None => {
                let base = clean(&name);
                let mut n = base.clone();
                let mut k = 2;
                while self.p.opening_types.iter().any(|t| t.get("Name").and_then(Value::as_str) == Some(n.as_str())) {
                    n = format!("{base} {wmm}x{hmm}");
                    if k > 2 {
                        n = format!("{base} {wmm}x{hmm} ({k})");
                    }
                    k += 1;
                }
                let id = self.id();
                let mut o = json!({"id": id, "Name": n, "Kind": kind, "Width": round(w), "Height": round(h), "Sill": round(lo)});
                if kind == "window" {
                    o["UValue"] = json!(5.8);
                    o["Mass"] = json!(25);
                } else if kind == "door" {
                    o["UValue"] = json!(2.5);
                    o["Mass"] = json!(30);
                }
                self.p.opening_types.push(o);
                self.opening_keys.insert(key, n.clone());
                n
            }
        };
        Some((a, format!("{tname};{};{}", fmt(a), fmt(lo))))
    }

    // ------------------------------------------------------------------ slabs

    fn slab(&mut self, id: u32, e: &Ent, body: &geom::Body) -> bool {
        let Some(sh) = self.slab_outline(body) else { return false };
        if !(0.01..=3.0).contains(&sh.thick) {
            return false;
        }
        // its openings (a stair's hole, a notch in its edge): each one's outline seen along the slab's normal
        let mut cuts: Vec<Vec<DVec2>> = Vec::new();
        let inv = sh.frame.inverse();
        for o in self.voids.get(&id).cloned().unwrap_or_default() {
            let Some(oe) = self.f.get(o) else { continue };
            let om = self.metres(self.g.body(oe).mesh);
            let caps: Vec<Vec<DVec3>> = om
                .faces
                .iter()
                .filter(|f| {
                    let n = inv.transform_vector3(sumi_geom::builder::newell(f)).normalize_or_zero();
                    n.z > 0.99
                })
                .map(|f| f.iter().map(|p| inv.transform_point3(*p).truncate().extend(0.0)).collect())
                .collect();
            let refs: Vec<&Vec<DVec3>> = caps.iter().collect();
            for h in border(&refs) {
                // only what overlaps the slab
                if h.len() >= 3 && (h.iter().any(|q| in_region(&sh.loops, *q)) || sh.loops.iter().flatten().any(|q| in_region(std::slice::from_ref(&h), *q))) {
                    cuts.push(h);
                    self.r.openings += 1;
                }
            }
        }
        let Some(quads) = pieces_less(&sh.loops, &cuts) else { return false };
        if quads.is_empty() || quads.len() > 200 {
            return false;
        }
        let mut material = self.material(id).unwrap_or_else(|| "H21".into());
        if material == "H21" && !self.p.materials.iter().any(|m| m.name == "H21") {
            self.add_material("H21", 0);
        }
        // its layers: the thickest is the slab, those over and under it its floor type's finishes
        let (mut thick, mut top, mut floor_type) = (sh.thick, sh.top, String::new());
        if let Some(l) = self.layers(id).filter(|l| l.len() > 1 && (l.iter().map(|x| x.1).sum::<f64>() - sh.thick).abs() < 0.006) {
            let k = core_layer(&l);
            // the layers go from the extrusion's base the way it goes (Revit: from the top down), the other way when
            // the usage says NEGATIVE; with no extrusion, up its placement's z
            let usage = self.material_of.get(&id).and_then(|m| self.f.get(*m)).filter(|u| u.ty == "IFCMATERIALLAYERSETUSAGE");
            let neg = usage.is_some_and(|u| u.a(2).as_enum() == Some("NEGATIVE"));
            let along = match &body.extrusion {
                Some(x) => x.dir.z >= 0.0,
                None => self.g.placement(e.a(5).as_ref()).z_axis.z >= 0.0,
            };
            let up = along != neg;
            let under: Vec<(String, f64)> = l[..k].iter().rev().cloned().collect();
            let over: Vec<(String, f64)> = l[k + 1..].to_vec();
            let (over, under) = if up { (over, under) } else { (under, over) };
            let over_t: f64 = over.iter().map(|x| x.1).sum();
            material = l[k].0.clone();
            thick = l[k].1;
            top = sh.top - over_t;
            let ft = self.finish(&over);
            let fb = self.finish(&under);
            let name = clean(&self.type_name(id, e).unwrap_or_else(|| "Floor".into()));
            floor_type = match self.p.floor_types.iter().find(|f| {
                f.get("FinishTop").and_then(Value::as_str).unwrap_or("") == ft
                    && f.get("FinishBottom").and_then(Value::as_str).unwrap_or("") == fb
            }) {
                Some(f) => f.get("Name").and_then(Value::as_str).unwrap_or("").to_string(),
                None => {
                    let mut n = name.clone();
                    let mut k = 2;
                    while self.p.floor_types.iter().any(|f| f.get("Name").and_then(Value::as_str) == Some(n.as_str())) {
                        n = format!("{name} ({k})");
                        k += 1;
                    }
                    let id = self.id();
                    self.p.floor_types.push(json!({"id": id, "Name": n, "FinishTop": ft, "FinishBottom": fb}));
                    n
                }
            };
        }
        let sh = SlabShape { top, thick, ..sh };
        self.colour_material(&material, &body.mesh);
        // level: flat, its storey's for every node; sloped, only the nodes that lie on a level have one
        let flat = sh.frame.z_axis.z > 0.9999;
        let low = quads
            .iter()
            .flatten()
            .map(|q| sh.frame.transform_point3(q.extend(sh.top)).z)
            .fold(f64::MAX, f64::min);
        let level = self.level(id, low);
        let first = self.entities.len();
        for quad in quads {
            let corners: Vec<DVec3> = quad.iter().map(|q| self.to_sumi_m(sh.frame.transform_point3(q.extend(sh.top)))).collect();
            let nodes: Vec<String> = corners
                .iter()
                .map(|c| {
                    let l = if flat { level.clone() } else { self.level_at(c.y) };
                    self.node(*c, &l, e)
                })
                .collect();
            let eid = self.id();
            let mut x = self.base_entity("SLAB", "Structure/Slabs", eid, &corners, e);
            x.set_element(&ElementData::Slab(SlabData {
                material: material.clone(),
                node1: nodes[0].clone(),
                node2: nodes[1].clone(),
                node3: nodes[2].clone(),
                node4: nodes[3].clone(),
                thickness: round(sh.thick),
                floor_type: floor_type.clone(),
                ..Default::default()
            }));
            self.entities.push(x);
            self.r.slabs += 1;
        }
        self.own_colour(first, &material, &body.mesh);
        true
    }

    /// A slab's plane, outline and thickness: from its extrusion when it is square to its profile, else from its
    /// mesh when that lies between two parallel planes (the top's faces' border). Flat or sloped (a roof), not
    /// steeper than 78 degrees.
    fn slab_outline(&self, body: &geom::Body) -> Option<SlabShape> {
        if let Some(x) = &body.extrusion {
            let f = &x.frame;
            let nz = f.z_axis.truncate().normalize();
            let d = x.dir * self.s;
            let len = d.length();
            // square to its profile, or slanted (ArchiCAD's roofs: the outline in the slope, raised plumb)
            if len <= 0.0 || (d.dot(nz) / len).abs() < 0.5 || nz.z.abs() < 0.2 {
                return None;
            }
            // the profile's plane in metres: the top is the face higher up
            let frame = geom::frame(f.w_axis.truncate() * self.s, nz, f.x_axis.truncate());
            let dz = d.dot(nz);
            let top = if dz * nz.z > 0.0 { dz } else { 0.0 };
            // the far face is the outline moved by the slant: the top's outline, when it is the top
            let slant = if dz * nz.z > 0.0 {
                let inv = frame.inverse().transform_vector3(d);
                DVec2::new(inv.x, inv.y) / self.s
            } else {
                DVec2::ZERO
            };
            let len = dz.abs();
            let frame = if nz.z < 0.0 {
                // its normal up: the outline seen from above (y turned)
                let flip = DMat4::from_scale(DVec3::new(1.0, -1.0, -1.0));
                let mut loops = Vec::new();
                for (o, hs) in &x.profile.regions {
                    for l in std::iter::once(o).chain(hs) {
                        loops.push(l.iter().map(|q| DVec2::new((q.x + slant.x) * self.s, -(q.y + slant.y) * self.s)).collect());
                    }
                }
                return Some(SlabShape { frame: frame * flip, loops, top: -top, thick: len });
            } else {
                frame
            };
            let mut loops = Vec::new();
            for (o, hs) in &x.profile.regions {
                for l in std::iter::once(o).chain(hs) {
                    loops.push(l.iter().map(|q| (*q + slant) * self.s).collect());
                }
            }
            return Some(SlabShape { frame, loops, top, thick: len });
        }
        let m = self.metres(body.mesh.clone());
        // the plane of its largest face, up
        let big = m.faces.iter().max_by(|a, b| {
            sumi_geom::builder::newell(a).length().total_cmp(&sumi_geom::builder::newell(b).length())
        })?;
        let mut n = sumi_geom::builder::newell(big).try_normalize()?;
        if n.z < 0.0 {
            n = -n;
        }
        if n.z < 0.2 {
            return None;
        }
        let x = DVec3::Z.cross(n).try_normalize().map(|y| y.cross(n)).unwrap_or(DVec3::X);
        let frame = geom::frame(DVec3::ZERO, n, -x);
        let inv = frame.inverse();
        let local: Vec<Vec<DVec3>> = m.faces.iter().map(|f| f.iter().map(|p| inv.transform_point3(*p)).collect()).collect();
        let (lo, hi) = local
            .iter()
            .flatten()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.z), b.max(p.z)));
        if local.iter().flatten().any(|p| (p.z - lo).abs() > 0.002 && (p.z - hi).abs() > 0.002) {
            return None; // not between two planes
        }
        let top: Vec<&Vec<DVec3>> = local.iter().filter(|f| f.iter().all(|p| (p.z - hi).abs() <= 0.002)).collect();
        let loops = border(&top);
        (!loops.is_empty()).then_some(SlabShape { frame, loops, top: hi, thick: hi - lo })
    }

    // ------------------------------------------------------------------ columns and beams

    fn member(&mut self, id: u32, e: &Ent, body: &geom::Body, column: bool) -> bool {
        // an extrusion, else a prism found in its mesh (IFC4's Reference View has only triangles)
        let found;
        let x = match &body.extrusion {
            Some(x) => x,
            None => match self.prism(e, &body.mesh) {
                Some(p) => {
                    found = p;
                    &found
                }
                None => return false,
            },
        };
        let Some(shape) = x.profile.shape.clone() else { return false };
        let d = x.dir.normalize_or_zero();
        let m = self.metres(body.mesh.clone());
        let Some((lo, hi)) = m.bounds() else { return false };
        // the profile's width direction (its first edge, or its x when it was measured), in world
        let Some((outer, _)) = x.profile.regions.first() else { return false };
        if outer.len() < 2 {
            return false;
        }
        let edge = if x.profile.turned {
            DVec2::Y
        } else if x.profile.measured {
            DVec2::X
        } else {
            outer[1] - outer[0]
        };
        let bdir = x.frame.transform_vector3(edge.extend(0.0)).normalize_or_zero();
        let material = self.material(id).unwrap_or_default();
        let (a, b, rotation) = if column {
            if d.z.abs() < 0.9999 {
                return false;
            }
            let c = ((lo + hi) / 2.0).truncate();
            // sumi's section x runs along (sin r, 0, cos r): turned from the profile's width
            let w = self.to_sumi(bdir) - self.to_sumi(DVec3::ZERO);
            let r = w.x.atan2(w.z).to_degrees();
            (c.extend(lo.z), c.extend(hi.z), round_to(r, 0.01))
        } else {
            // level or sloped, not upright
            if d.z.abs() > 0.97 {
                return false;
            }
            let u = d;
            let n = DVec3::Z.cross(u).normalize();
            let w = u.cross(n);
            let (mut s0, mut s1, mut t0, mut t1, mut h1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN, f64::MIN);
            for p in m.points() {
                s0 = s0.min(p.dot(u));
                s1 = s1.max(p.dot(u));
                t0 = t0.min(p.dot(n));
                t1 = t1.max(p.dot(n));
                h1 = h1.max(p.dot(w));
            }
            let tc = (t0 + t1) / 2.0;
            // turned as sumi turns a member (`member_axes`): its section's x from its width
            let (a, b) = (u * s0 + n * tc + w * h1, u * s1 + n * tc + w * h1);
            let xs = (self.to_sumi_m(b) - self.to_sumi_m(a)).normalize();
            let dd = (xs.x * xs.x + xs.z * xs.z).sqrt();
            let z0 = DVec3::new(-xs.z / dd, 0.0, xs.x / dd);
            let y0 = z0.cross(xs);
            let bs = self.to_sumi(bdir) - self.to_sumi(DVec3::ZERO);
            let mut r = (-bs.dot(y0)).atan2(bs.dot(z0)).to_degrees();
            // its sections are symmetric: half a turn is none
            if r > 90.0 + 1e-6 {
                r -= 180.0;
            } else if r <= -90.0 + 1e-6 {
                r += 180.0;
            }
            // hanging: the nodes on its top
            (a, b, round_to(r, 0.01))
        };
        self.colour_material(&material, &body.mesh);
        let tname = self.type_name(id, e);
        let section = self.section(&shape, x.profile.name.as_deref().or(tname.as_deref()), column);
        let (pa, pb) = (self.to_sumi_m(a), self.to_sumi_m(b));
        let (la, lb) = (self.level_at(pa.y), self.level_at(pb.y));
        let na = self.node(pa, &la, e);
        let nb = self.node(pb, &lb, e);
        let eid = self.id();
        let (gender, layer) = if column { ("COLUMN", "Structure/Columns") } else { ("BEAM", "Structure/Beams") };
        let mut me = self.base_entity(gender, layer, eid, &[pa, pb], e);
        me.set_element(&ElementData::Member(MemberData {
            section,
            material: material.clone(),
            node_i: na,
            node_j: nb,
            rotation,
            hang: i64::from(!column),
            ..Default::default()
        }));
        self.entities.push(me);
        let n = self.entities.len() - 1;
        let m = material.clone();
        self.own_colour(n, &m, &body.mesh);
        if column {
            self.r.columns += 1;
        } else {
            self.r.beams += 1;
        }
        true
    }

    /// A footing whose body is a level rectangular slab (a pedestal on top is allowed): sumi's FOOTING, hung from its
    /// node (on its top, under the column); a shaft (fuste) on it becomes a COLUMN from that node up to the column's base, its `b` along x, `l` along z, and `h` the slab's thickness.
    /// A body that is not axis-aligned in plan stays a mesh.
    fn footing(&mut self, id: u32, e: &Ent, body: &geom::Body) -> bool {
        let m = self.metres(body.mesh.clone());
        let pts: Vec<DVec3> = m.points().map(|p| self.to_sumi_m(p)).collect();
        if pts.len() < 8 {
            return false;
        }
        let (lo, hi) = pts.iter().fold((DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
        let at = |y: f64| pts.iter().filter(move |p| (p.y - y).abs() < 1e-3);
        let ext = |y: f64| at(y).fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x), a.2.min(p.z), a.3.max(p.z)));
        let base = ext(lo.y);
        let same = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| (a.0 - b.0).abs() < 2e-3 && (a.1 - b.1).abs() < 2e-3 && (a.2 - b.2).abs() < 2e-3 && (a.3 - b.3).abs() < 2e-3;
        // the bottom must be a rectangle: its four corners are all there
        let corners = [(base.0, base.2), (base.1, base.2), (base.1, base.3), (base.0, base.3)];
        if !corners.iter().all(|c| at(lo.y).any(|p| (p.x - c.0).abs() < 2e-3 && (p.z - c.1).abs() < 2e-3)) || at(lo.y).any(|p| ![base.0, base.1].iter().any(|x| (p.x - x).abs() < 2e-3) || ![base.2, base.3].iter().any(|z| (p.z - z).abs() < 2e-3)) {
            return false;
        }
        // the first level above the bottom with the same plan is the slab's top; none: the body is the slab
        let mut levels: Vec<f64> = pts.iter().map(|p| p.y).filter(|y| *y > lo.y + 1e-3).collect();
        levels.sort_by(f64::total_cmp);
        levels.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let top = levels.iter().copied().find(|&y| same(ext(y), base)).unwrap_or(hi.y);
        let h = top - lo.y;
        let (b, l) = (base.1 - base.0, base.3 - base.2);
        if h < 0.02 || b < 0.05 || l < 0.05 {
            return false;
        }
        let centre = DVec3::new((base.0 + base.1) / 2.0, top, (base.2 + base.3) / 2.0);
        // the shaft (fuste) on top: its plan and its top
        let up: Vec<&DVec3> = pts.iter().filter(|p| p.y > top + 1e-3).collect();
        let shaft = (up.len() >= 4).then(|| {
            let (x0, x1) = up.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
            let (z0, z1) = up.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.z), a.1.max(p.z)));
            let y1 = up.iter().fold(f64::MIN, |a, p| a.max(p.y));
            (DVec3::new((x0 + x1) / 2.0, top, (z0 + z1) / 2.0), x1 - x0, z1 - z0, y1)
        });
        // under a column: the node of the column's base over the slab (a shaft may stop short of it: up to half a
        // metre), else the shaft's top or the slab's centre
        let near = self
            .nodes
            .iter()
            .filter_map(|(k, n)| {
                let p = DVec3::new(k.0 as f64, k.1 as f64, k.2 as f64) / 1000.0;
                (p.x >= base.0 - 1e-3 && p.x <= base.1 + 1e-3 && p.z >= base.2 - 1e-3 && p.z <= base.3 + 1e-3 && p.y >= top - 0.05 && p.y <= hi.y + 0.5)
                    .then(|| (DVec3::new(p.x - centre.x, 0.0, p.z - centre.z).length() + (p.y - top) * 1e-3, p, n.clone()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let material = self.material(id).unwrap_or_default();
        let (np, nid, depth) = match (&shaft, near) {
            // the footing's node on its top under the column; the shaft rises from it to the column's base
            (Some((c, sx, sz, y1)), near) => {
                let (top_p, up_p, up_id) = match near {
                    Some((_, p, n)) => (DVec3::new(p.x, top, p.z), p, Some(n)),
                    None => (*c, DVec3::new(c.x, *y1, c.z), None),
                };
                let lv = self.level_at(top_p.y);
                let nid = self.node(top_p, &lv, e);
                let lu = self.level_at(up_p.y);
                let uid = up_id.unwrap_or_else(|| self.node(up_p, &lu, e));
                if up_p.y - top_p.y > 0.02 && *sx > 0.02 && *sz > 0.02 {
                    let section = self.section(&Shape::Rect { b: *sz, h: *sx }, None, true);
                    let sid = self.id();
                    let mut me = self.base_entity("COLUMN", "Structure/Columns", sid, &[top_p, up_p], e);
                    me.set_element(&ElementData::Member(MemberData { section, material: material.clone(), node_i: nid.clone(), node_j: uid, ..Default::default() }));
                    self.entities.push(me);
                    self.r.columns += 1;
                }
                (top_p, nid, 0.0)
            }
            (None, Some((_, p, n))) => (p, n, (p.y - top).max(0.0)),
            (None, None) => {
                let lv = self.level_at(centre.y);
                (centre, self.node(centre, &lv, e), 0.0)
            }
        };
        self.colour_material(&material, &body.mesh);
        let mut d = FootingData { node: nid, b: round(b), l: round(l), h: round(h), dx: round(centre.x - np.x), dz: round(centre.z - np.z), depth: round(depth), ..Default::default() };
        if !material.is_empty() {
            d.material = material.clone();
        }
        let eid = self.id();
        let mut fe = self.base_entity("FOOTING", "Structure/Foundation", eid, &[np], e);
        fe.set_element(&ElementData::Footing(d));
        self.entities.push(fe);
        let n = self.entities.len() - 1;
        self.own_colour(n, &material, &body.mesh);
        self.r.footings += 1;
        true
    }

    /// A member's mesh as an extrusion when it is a prism: the axis most of its faces' area runs along (its
    /// sides), the others its two ends (cut square or not: a rafter's plumb cuts), its section the end seen along
    /// the axis, a shape a section can be (in the file's units, as the file's extrusions).
    fn prism(&self, e: &Ent, m: &Mesh) -> Option<geom::Extrusion> {
        let place = self.g.placement(e.a(5).as_ref());
        let mut cands: Vec<DVec3> = vec![place.z_axis.truncate(), place.x_axis.truncate()];
        let mut edges: Vec<(f64, DVec3)> = m
            .faces
            .iter()
            .flat_map(|f| (0..f.len()).map(move |i| f[(i + 1) % f.len()] - f[i]))
            .filter_map(|d| Some((d.length(), d.try_normalize()?)))
            .collect();
        edges.sort_by(|a, b| b.0.total_cmp(&a.0));
        cands.extend(edges.into_iter().take(12).map(|x| x.1));
        let normals: Vec<(DVec3, f64)> = m
            .faces
            .iter()
            .map(|f| {
                let n = sumi_geom::builder::newell(f);
                (n.normalize_or_zero(), n.length() / 2.0)
            })
            .collect();
        let total: f64 = normals.iter().map(|x| x.1).sum();
        // the axis: the most side area; sides along it, ends clearly across it, on both sides
        let mut best: Option<(f64, DVec3)> = None;
        for a in cands {
            let Some(a) = a.try_normalize() else { continue };
            let side: f64 = normals.iter().filter(|(n, _)| n.dot(a).abs() < 0.02).map(|x| x.1).sum();
            let ends = normals.iter().filter(|(n, ar)| n.dot(a).abs() >= 0.02 && *ar > 0.0);
            let (mut plus, mut minus, mut grazing) = (false, false, false);
            for (n, _) in ends {
                let c = n.dot(a);
                grazing |= c.abs() < 0.3;
                if c > 0.0 { plus = true } else { minus = true }
            }
            if !plus || !minus || grazing || side < total * 0.5 {
                continue;
            }
            if best.is_none_or(|b| side > b.0 + total * 1e-6) {
                best = Some((side, a));
            }
        }
        let (_, a) = best?;
        let (s0, s1) = m.points().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.dot(a)), hi.max(p.dot(a))));
        let len = s1 - s0;
        // the far end's faces seen along the axis: the section
        let x0 = if a.z.abs() > 0.97 { place.x_axis.truncate() } else { DVec3::Z.cross(a) };
        let f0 = geom::frame(a * s1, a, x0);
        let inv = f0.inverse();
        let end: Vec<Vec<DVec3>> = m
            .faces
            .iter()
            .zip(&normals)
            .filter(|(_, (n, _))| n.dot(a) >= 0.3)
            .map(|(f, _)| f.iter().map(|p| inv.transform_point3(*p).truncate().extend(0.0)).collect())
            .collect();
        let refs: Vec<&Vec<DVec3>> = end.iter().collect();
        // joined finely: the outline is measured to the tenth of a mm
        let loops = border_tol(&refs, 0.002 / self.s * 0.01);
        if loops.len() != 1 {
            return None;
        }
        let outline = &loops[0];
        let longest = (0..outline.len())
            .map(|i| outline[(i + 1) % outline.len()] - outline[i])
            .max_by(|p, q| p.length().total_cmp(&q.length()))?
            .try_normalize()?;
        // a beam's section read level (its width across, its depth up), else (tilted, a column) along its longest side
        let tries: Vec<DVec2> = if a.z.abs() > 0.97 { vec![longest] } else { vec![DVec2::X, longest] };
        let (ex, local, shape, turned) = tries.into_iter().find_map(|ex| {
            let rot = |q: DVec2| DVec2::new(q.dot(ex), -q.perp_dot(ex));
            let local: Vec<DVec2> = outline.iter().map(|q| rot(*q)).collect();
            let (shape, turned) = geom::measure(&local).map(|s| (s, false)).or_else(|| {
                geom::measure(&local.iter().map(|q| DVec2::new(q.y, -q.x)).collect::<Vec<_>>()).map(|s| (s, true))
            })?;
            Some((ex, local, shape, turned))
        })?;
        // the profile's frame: x along that side, at the far end, the extrusion back to the near one
        let frame = geom::frame(a * s1, a, f0.transform_vector3(ex.extend(0.0)));
        Some(geom::Extrusion {
            profile: geom::Profile { regions: vec![(local, vec![])], shape: Some(shape), name: None, turned, measured: true },
            frame,
            dir: -a * len,
        })
    }

    fn section(&mut self, shape: &Shape, name: Option<&str>, column: bool) -> String {
        let s = self.s;
        let cm = |v: f64| {
            let c = v * s * 100.0;
            if (c - c.round()).abs() < 0.05 { format!("{}", c.round()) } else { format!("{c:.1}") }
        };
        let (n, sh, b, h, tw, tf) = match shape {
            Shape::Rect { b, h } => (format!("{}{}x{}", if column { "R" } else { "V" }, cm(*b), cm(*h)), "rect", *b, *h, 0.0, 0.0),
            Shape::Circle { d } => (format!("D{}", cm(*d)), "circle", *d, *d, 0.0, 0.0),
            Shape::I { b, h, tw, tf } => {
                let n = name.map(clean).unwrap_or_else(|| format!("I{}x{}", cm(*h), cm(*b)));
                (n, "I", *b, *h, *tw, *tf)
            }
        };
        let (b, h, tw, tf) = (round(b * s), round(h * s), round(tw * s), round(tf * s));
        let mut name = n.clone();
        let mut k = 2;
        loop {
            match self.p.sections.iter().find(|x| x.name == name) {
                Some(x) if x.shape == sh && x.b == b && x.h == h && x.tw == tw && x.tf == tf => return name,
                Some(_) => {
                    name = format!("{n} ({k})");
                    k += 1;
                }
                None => break,
            }
        }
        let id = self.id();
        self.p.sections.push(Section {
            id,
            name: name.clone(),
            shape: sh.into(),
            b,
            h,
            tw,
            tf,
            extra: Map::new(),
        });
        name
    }

    // ------------------------------------------------------------------ rooms

    /// Each space (`IfcSpace`) as a room: its name, its use from its name, and as its members the walls around it
    /// (its space boundaries, else the walls along its outline).
    fn rooms(&mut self) {
        let mut bounds: HashMap<u32, Vec<u32>> = HashMap::new();
        for e in self.f.ents.values() {
            if e.ty.starts_with("IFCRELSPACEBOUNDARY") {
                if let (Some(sp), Some(el)) = (e.a(4).as_ref(), e.a(5).as_ref()) {
                    bounds.entry(sp).or_default().push(el);
                }
            }
        }
        let mut spaces: Vec<u32> = self.f.ents.iter().filter(|(_, e)| e.ty == "IFCSPACE").map(|(id, _)| *id).collect();
        spaces.sort_unstable();
        let lines: Vec<WallLine> = self.wall_lines.values().flatten().cloned().collect();
        let mut without = 0;
        for sp in spaces {
            let Some(e) = self.f.get(sp) else { continue };
            let body = self.g.body(e);
            let m = self.metres(body.mesh.clone());
            let Some((lo, hi)) = m.bounds() else { continue };
            let mut members: Vec<String> = Vec::new();
            for el in bounds.get(&sp).into_iter().flatten() {
                for w in self.wall_lines.get(el).into_iter().flatten() {
                    // a wall of several storeys bounds the space where it overlaps it
                    if w.z1 > lo.z + 0.3 && w.z0 < hi.z - 0.3 && !members.contains(&w.id) {
                        members.push(w.id.clone());
                    }
                }
            }
            if members.is_empty() {
                // its outline in plan: from its body (two planes), else its box
                let loops: Vec<Vec<DVec2>> = match self.slab_outline(&body) {
                    Some(sh) => sh
                        .loops
                        .iter()
                        .map(|l| l.iter().map(|q| sh.frame.transform_point3(q.extend(sh.top)).truncate()).collect())
                        .collect(),
                    None => vec![vec![lo.truncate(), DVec2::new(hi.x, lo.y), hi.truncate(), DVec2::new(lo.x, hi.y)]],
                };
                for w in &lines {
                    if w.z1 > lo.z + 0.3 && w.z0 < hi.z - 0.3 && along_outline(w, &loops) && !members.contains(&w.id) {
                        members.push(w.id.clone());
                    }
                }
            }
            if members.is_empty() {
                without += 1;
                continue;
            }
            let long = text(e.a(7));
            let short = text(e.a(2));
            let base = match (&long, &short) {
                (Some(l), _) => l.clone(),
                (None, Some(s)) => s.clone(),
                _ => "Room".to_string(),
            };
            let mut name = base.clone();
            if self.p.rooms.iter().any(|r| r.name == name) {
                name = match &short {
                    Some(s) if long.is_some() && s != &base => format!("{base} {s}"),
                    _ => base.clone(),
                };
                let mut k = 2;
                let b2 = name.clone();
                while self.p.rooms.iter().any(|r| r.name == name) {
                    name = format!("{b2} ({k})");
                    k += 1;
                }
            }
            let id = self.id();
            // its label at its middle (sumi would put it in the middle of its walls, which may be the building's)
            let c = self.to_sumi_m(((lo + hi) / 2.0).truncate().extend(lo.z));
            let mut extra = Map::new();
            extra.insert("Label".into(), json!([round(c.x), round(c.y), round(c.z)]));
            self.p.rooms.push(sumi_file::model::Room {
                id,
                name,
                usage: room_use(&format!("{} {}", long.unwrap_or_default(), short.unwrap_or_default())).into(),
                area: String::new(),
                members,
                extra,
            });
            self.r.rooms += 1;
        }
        if without > 0 {
            self.r.notes.push(format!("{without} spaces with no walls around them: not made rooms"));
        }
    }

    // ------------------------------------------------------------------ meshes

    fn mesh(&mut self, id: u32, e: &Ent, mesh: Mesh) {
        let class = e.ty.trim_start_matches("IFC").to_string();
        let colour = mesh.main_colour().or_else(|| {
            let sel = self.material_of.get(&id).or_else(|| self.type_of.get(&id).and_then(|t| self.material_of.get(t)))?;
            let m = self.material_entity(*sel, 0)?;
            self.material_colour(m)
        });
        let faces: Vec<Value> = mesh
            .faces
            .iter()
            .filter(|f| f.len() >= 3)
            .map(|f| Value::from(f.iter().flat_map(|p| {
                let q = self.to_sumi(*p);
                [round(q.x), round(q.y), round(q.z)]
            }).collect::<Vec<f64>>()))
            .collect();
        if faces.is_empty() {
            return;
        }
        let lo = mesh
            .points()
            .map(|p| self.to_sumi(p))
            .fold(DVec3::splat(f64::MAX), DVec3::min);
        let eid = self.id();
        let mut x = self.base_entity("MESH", layer_for(&e.ty), eid, &[lo], e);
        x.extra.insert("faces".into(), Value::Array(faces));
        if let Some(c) = colour {
            x.extra.insert("rgb".into(), rgb_int(c).into());
            if c[3] < 0.99 {
                x.extra.insert("alpha".into(), round_to(c[3] as f64, 0.01).into());
            }
        }
        self.entities.push(x);
        self.r.meshes += 1;
        *self.r.meshed.entry(class.to_lowercase()).or_default() += 1;
    }
}

// ------------------------------------------------------------------ units

/// Metres per length unit and radians per plane angle unit (`IfcProject.UnitsInContext`).
fn units(f: &File) -> (f64, f64) {
    let mut length = 1.0;
    let mut angle = 1.0;
    let Some(project) = f.ents.values().find(|e| e.ty == "IFCPROJECT") else { return (length, angle) };
    let Some(ua) = f.at(project.a(8)) else { return (length, angle) };
    for u in ua.a(0).refs() {
        let Some(e) = f.get(u) else { continue };
        match e.a(1).as_enum() {
            Some("LENGTHUNIT") => length = unit_factor(f, e, 0),
            Some("PLANEANGLEUNIT") => angle = unit_factor(f, e, 0),
            _ => {}
        }
    }
    (length, angle)
}

fn unit_factor(f: &File, e: &Ent, depth: usize) -> f64 {
    if depth > 4 {
        return 1.0;
    }
    match e.ty.as_str() {
        "IFCSIUNIT" => match e.a(2).as_enum() {
            Some("MILLI") => 0.001,
            Some("CENTI") => 0.01,
            Some("DECI") => 0.1,
            Some("KILO") => 1000.0,
            _ => 1.0,
        },
        "IFCCONVERSIONBASEDUNIT" | "IFCCONVERSIONBASEDUNITWITHOFFSET" => {
            let Some(m) = f.at(e.a(3)) else { return 1.0 };
            let v = m.a(0).as_f64().unwrap_or(1.0);
            let base = f.at(m.a(1)).map(|b| unit_factor(f, b, depth + 1)).unwrap_or(1.0);
            v * base
        }
        _ => 1.0,
    }
}

// ------------------------------------------------------------------ helpers

fn text(v: &V) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// "Basic Wall:Exterior - Brick on Block:130892" -> "Exterior - Brick on Block" (Revit's family, type, id).
fn short_type(n: &str) -> String {
    let mut parts: Vec<&str> = n.split(':').map(str::trim).filter(|p| !p.is_empty()).collect();
    while parts.len() > 1 && parts.last().is_some_and(|p| p.chars().all(|c| c.is_ascii_digit())) {
        parts.pop();
    }
    parts.dedup();
    match parts.as_slice() {
        [] => n.trim().to_string(),
        [one] => one.to_string(),
        [.., last] => last.to_string(),
    }
}

/// A name fit for sumi's lists (`;` and `|` separate openings).
fn clean(s: &str) -> String {
    s.replace([';', '|'], ",").trim().to_string()
}

fn round(v: f64) -> f64 {
    round_to(v, 0.0001)
}

fn round_to(v: f64, step: f64) -> f64 {
    let r = (v / step).round() * step;
    // no -0 and no 0.30000000000000004
    let r = (r * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

fn fmt(v: f64) -> String {
    let r = round_to(v, 0.001);
    let s = format!("{r:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.to_string() }
}

fn rgb_int(c: [f32; 4]) -> i64 {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as i64;
    (b(c[0]) << 16) | (b(c[1]) << 8) | b(c[2])
}

fn wall_kind(s: &str) -> &'static str {
    let l = s.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| l.contains(x));
    if has(&["block", "bloque", "cmu", "hormigón celular", "aac"]) {
        "blocks"
    } else if has(&["stud", "gypsum", "drywall", "durlock", "steel frame", "steelframe", "plasterboard", "partition", "tabique"]) {
        "steelframe"
    } else if has(&["panel", "curtain", "glass", "vidrio"]) {
        "panels"
    } else {
        "bricks"
    }
}

fn layer_for(ty: &str) -> &'static str {
    let t = ty.trim_start_matches("IFC");
    match t {
        _ if t.starts_with("WALL") => "Walling/Imported",
        _ if t.starts_with("SLAB") => "Structure/Slabs",
        _ if t.starts_with("COLUMN") => "Structure/Columns",
        _ if t.starts_with("BEAM") => "Structure/Beams",
        "FOOTING" | "PILE" | "DEEPFOUNDATION" | "CAISSONFOUNDATION" => "Structure/Foundation",
        _ if t.starts_with("DOOR") => "Architecture/Doors",
        _ if t.starts_with("WINDOW") => "Architecture/Windows",
        "STAIR" | "STAIRFLIGHT" => "Architecture/Stairs",
        "RAMP" | "RAMPFLIGHT" => "Architecture/Ramps",
        "RAILING" => "Architecture/Railings",
        "ROOF" => "Architecture/Roofs",
        "COVERING" => "Architecture/Coverings",
        "CURTAINWALL" | "PLATE" | "PLATESTANDARDCASE" => "Architecture/Curtain walls",
        "MEMBER" | "MEMBERSTANDARDCASE" => "Architecture/Members",
        "FURNISHINGELEMENT" | "FURNITURE" | "SYSTEMFURNITUREELEMENT" => "Architecture/Furniture",
        "CHIMNEY" | "SHADINGDEVICE" | "BUILDINGELEMENTPART" | "ELEMENTASSEMBLY" => "Architecture/Other",
        "SITE" | "GEOGRAPHICELEMENT" | "CIVILELEMENT" | "EARTHWORKSFILL" | "EARTHWORKSCUT" => "Site/Imported",
        "TRANSPORTELEMENT" => "Structure/Lifts",
        _ if t.starts_with("FLOW")
            || t.starts_with("DISTRIBUTION")
            || t.contains("TERMINAL")
            || t.contains("SEGMENT")
            || t.contains("FITTING")
            || t.starts_with("PIPE")
            || t.starts_with("DUCT")
            || t.contains("FIXTURE")
            || t.contains("APPLIANCE") =>
        {
            "Installations/Imported"
        }
        _ => "Imported/Other",
    }
}

/// The directions of a mesh's longest horizontal edges (in plan), as candidates for the way it runs.
fn horizontal_edges(m: &Mesh) -> Vec<DVec2> {
    let mut v: Vec<(f64, DVec2)> = Vec::new();
    for f in &m.faces {
        for i in 0..f.len() {
            let (a, b) = (f[i], f[(i + 1) % f.len()]);
            if (a.z - b.z).abs() < 1e-6 {
                let d = (b - a).truncate();
                let l = d.length();
                if l > 1e-6 {
                    v.push((l, d / l));
                }
            }
        }
    }
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.into_iter().take(24).map(|x| x.1).collect()
}

/// Of the directions, the one along which the points' footprint is longest and thinnest (least area of the box
/// around them, ties to the longest).
fn thinnest(pts: &[DVec3], cands: &[DVec2]) -> Option<DVec2> {
    let mut best: Option<(f64, DVec2)> = None;
    for c in cands {
        let Some(u) = c.try_normalize() else { continue };
        let n = DVec2::new(-u.y, u.x);
        let (mut s0, mut s1, mut t0, mut t1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in pts {
            let q = p.truncate();
            s0 = s0.min(q.dot(u));
            s1 = s1.max(q.dot(u));
            t0 = t0.min(q.dot(n));
            t1 = t1.max(q.dot(n));
        }
        let (len, th) = (s1 - s0, t1 - t0);
        // along its length, not across it
        let (u, area) = if th > len { (n, len * th) } else { (u, len * th) };
        if best.is_none_or(|b| area < b.0 - 1e-9) {
            best = Some((area, u));
        }
    }
    best.map(|b| b.1)
}

/// A point in plan, in mm.
type Mm = (i64, i64);

/// The border of a set of faces in one plane (edges that only one of them has), as closed loops in plan.
fn border(faces: &[&Vec<DVec3>]) -> Vec<Vec<DVec2>> {
    border_tol(faces, 0.001)
}

/// The same, points joined within `tol` (in the faces' units).
fn border_tol(faces: &[&Vec<DVec3>], tol: f64) -> Vec<Vec<DVec2>> {
    let key = |p: DVec3| ((p.x / tol).round() as i64, (p.y / tol).round() as i64);
    // each edge (either way) -> how many faces have it, and its way in the first
    let mut count: HashMap<(Mm, Mm), (usize, Mm, Mm)> = HashMap::new();
    for f in faces {
        for i in 0..f.len() {
            let (a, b) = (key(f[i]), key(f[(i + 1) % f.len()]));
            if a == b {
                continue;
            }
            let k = if a < b { (a, b) } else { (b, a) };
            let e = count.entry(k).or_insert((0, a, b));
            e.0 += 1;
        }
    }
    let mut next: HashMap<Mm, Vec<Mm>> = HashMap::new();
    for (_, (n, a, b)) in count {
        if n == 1 {
            next.entry(a).or_default().push(b);
        }
    }
    let mut loops = Vec::new();
    while let Some(&start) = next.keys().next() {
        let mut lp = vec![start];
        let mut at = start;
        while let Some(list) = next.get_mut(&at) {
            let Some(to) = list.pop() else { break };
            if list.is_empty() {
                next.remove(&at);
            }
            if to == start {
                break;
            }
            lp.push(to);
            at = to;
            if lp.len() > 100_000 {
                break;
            }
        }
        if lp.len() >= 3 {
            loops.push(simplify(lp.iter().map(|&(x, y)| DVec2::new(x as f64, y as f64) * tol).collect()));
        }
    }
    loops
}

/// Without the points that lie on a straight run.
fn simplify(mut p: Vec<DVec2>) -> Vec<DVec2> {
    let mut changed = true;
    while changed && p.len() > 3 {
        changed = false;
        for i in 0..p.len() {
            let (a, b, c) = (p[(i + p.len() - 1) % p.len()], p[i], p[(i + 1) % p.len()]);
            if (b - a).perp_dot(c - b).abs() < 1e-7 || a.distance(b) < 1e-6 {
                p.remove(i);
                changed = true;
                break;
            }
        }
    }
    p
}

/// A wall's head when it isn't level (a gable, a wall under a sloped roof): the upper hull of its body's points,
/// (along it from its start, height over its base); None when it is level.
fn wall_head(pts: &[DVec3], u: DVec2, sa: f64, z0: f64, z1: f64) -> Option<Vec<(f64, f64)>> {
    let mut q: Vec<(f64, f64)> = pts.iter().map(|p| (p.truncate().dot(u) - sa, p.z - z0)).collect();
    q.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)));
    // the highest at each place along
    q.dedup_by(|b, a| (b.0 - a.0).abs() < 0.001);
    let mut hull: Vec<(f64, f64)> = Vec::new();
    for p in q {
        while hull.len() >= 2 {
            let (a, b) = (hull[hull.len() - 2], hull[hull.len() - 1]);
            // b goes when it isn't above the line from a to p
            if (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= -1e-9 {
                hull.pop();
            } else {
                break;
            }
        }
        hull.push(p);
    }
    let top = z1 - z0;
    if hull.len() < 2 || hull.iter().all(|p| p.1 > top - 0.02) {
        return None;
    }
    Some(hull)
}

/// p inside the region of these loops (even-odd: holes are out).
fn in_region(loops: &[Vec<DVec2>], p: DVec2) -> bool {
    let mut c = false;
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
                c = !c;
            }
        }
    }
    c
}

/// What a wall's pieces share: its type, its part, and its core's middle off the body's (along n).
struct WallSpec {
    type_name: String,
    layer: &'static str,
    offset: f64,
    /// The type is one already made with its sides the other way: the wall goes the other way to take it
    flip: bool,
}

/// A WALL made from an IFC wall, in the file's plan (metres): for the rooms.
#[derive(Debug, Clone)]
struct WallLine {
    id: String,
    a: DVec2,
    b: DVec2,
    thick: f64,
    z0: f64,
    z1: f64,
}

/// A wall runs along an edge of the outline: parallel to it, its line within half its thickness and 15 cm of it,
/// side by side for 30 cm or more (or half the edge).
fn along_outline(w: &WallLine, loops: &[Vec<DVec2>]) -> bool {
    let Some(u) = (w.b - w.a).try_normalize() else { return false };
    for l in loops {
        for i in 0..l.len() {
            let (p, q) = (l[i], l[(i + 1) % l.len()]);
            let Some(d) = (q - p).try_normalize() else { continue };
            if u.perp_dot(d).abs() > 0.09 {
                continue;
            }
            if (p - w.a).perp_dot(u).abs() > w.thick / 2.0 + 0.15 {
                continue;
            }
            let (s0, s1) = (w.a.dot(d).min(w.b.dot(d)), w.a.dot(d).max(w.b.dot(d)));
            let (e0, e1) = (p.dot(d).min(q.dot(d)), p.dot(d).max(q.dot(d)));
            let overlap = s1.min(e1) - s0.max(e0);
            if overlap >= 0.3_f64.min((e1 - e0) * 0.5) {
                return true;
            }
        }
    }
    false
}

/// The core of a set of layers: the thickest that isn't air (the first of the thickest).
fn core_layer(l: &[(String, f64)]) -> usize {
    let air = |n: &str| {
        let n = n.to_lowercase();
        n == "air" || n.contains("air space") || n.contains("air gap") || n.contains("cámara de aire") || n.contains("camara de aire")
    };
    (0..l.len())
        .filter(|&i| !air(&l[i].0))
        .fold(None, |best: Option<usize>, i| match best {
            Some(b) if l[i].1 <= l[b].1 + 1e-9 => Some(b),
            _ => Some(i),
        })
        .unwrap_or(0)
}

/// A coat's kind from its material's name (what sumi's floors and walls look at), "" when none fits.
fn coat_kind(m: &str) -> &'static str {
    let l = m.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| l.contains(x));
    if has(&["insulation", "aislaci", "aislante", "eps", "xps", "mineral wool", "lana", "rigid", "polystyren", "poliestiren"]) {
        "insulation"
    } else if has(&["membrane", "membrana", "felt", "barrier", "barrera", "vapour", "vapor", "waterproof", "bitum", "asfalt"]) {
        "membrane"
    } else if has(&["screed", "carpeta", "contrapiso", "leveling", "levelling"]) {
        "screed"
    } else if has(&["tile", "cerámic", "ceramic", "porcelan", "baldosa", "mosaic"]) {
        "tiles"
    } else if has(&["board", "placa", "panel", "sheathing"]) {
        ""
    } else if has(&["plaster", "render", "revoque", "yeso", "enlucido", "stucco"]) {
        "render"
    } else if has(&["paint", "pintura", "latex"]) {
        "paint"
    } else {
        ""
    }
}

/// A room's use, from its name (English and Spanish): one of sumi's uses.
fn room_use(name: &str) -> &'static str {
    let l = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| l.contains(x));
    if has(&["bed", "dorm", "habitaci", "suite"]) {
        "bedroom"
    } else if has(&["living", "lounge", "estar", "family", "salón", "salon", "great room"]) {
        "living"
    } else if has(&["dining", "comedor"]) {
        "dining"
    } else if has(&["kitchen", "cocina", "pantry", "kitchenette"]) {
        "kitchen"
    } else if has(&["bath", "baño", "bano", "shower", "ensuite"]) {
        "bathroom"
    } else if has(&["toilet", "wc", "toilette", "lavatory", "aseo", "toil"]) {
        "toilet"
    } else if has(&["laundry", "lavadero", "lavander", "utility"]) {
        "laundry"
    } else if has(&["office", "oficina", "study", "estudio", "despacho", "work"]) {
        "office"
    } else if has(&["meeting", "conference", "reuni", "sala de"]) {
        "meeting"
    } else if has(&["corridor", "hall", "pasillo", "circul", "lobby", "foyer", "entry", "entrance", "vest", "palier"]) {
        if has(&["corridor", "pasillo", "circul"]) { "corridor" } else { "hall" }
    } else if has(&["stair", "escaler"]) {
        "stairs"
    } else if has(&["garage", "cochera", "parking", "garaje"]) {
        "garage"
    } else if has(&["storage", "store", "closet", "deposito", "depósito", "baulera", "trastero"]) {
        "storage"
    } else if has(&["balcon", "balcón"]) {
        "balcony"
    } else if has(&["terrace", "terraza", "patio", "deck"]) {
        "terrace"
    } else if has(&["shop", "local", "retail", "store front"]) {
        "shop"
    } else if has(&["plant", "mechanical", "electrical", "máquinas", "maquinas", "server"]) {
        "plant"
    } else {
        "other"
    }
}

/// The centre of the circle through three points.
fn circle_centre(a: DVec2, b: DVec2, c: DVec2) -> Option<DVec2> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < 1e-12 {
        return None;
    }
    let (a2, b2, c2) = (a.length_squared(), b.length_squared(), c.length_squared());
    Some(DVec2::new(
        (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d,
        (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d,
    ))
}

/// A slab's plane (metres, z its normal up), its outline and holes in that plane, the height of its top face in it
/// and its thickness.
struct SlabShape {
    frame: DMat4,
    loops: Vec<Vec<DVec2>>,
    top: f64,
    thick: f64,
}

/// An outline with its holes as four-cornered pieces (corners in order; a triangle's last two the same). Strips
/// between each x where it turns (x along its longest edge): in each, between two edges, a trapezoid, run on into the
/// next strips while its two edges go on straight. A square-cornered outline gives rectangles.
/// Less what `cuts` cover (each a closed outline: a slab's openings, inside it or across its edge).
fn pieces_less(loops: &[Vec<DVec2>], cuts: &[Vec<DVec2>]) -> Option<Vec<[DVec2; 4]>> {
    const TOL: f64 = 0.001;
    let loops: Vec<Vec<DVec2>> = loops.iter().map(|l| simplify(l.clone())).filter(|l| l.len() >= 3).collect();
    let cuts: Vec<Vec<DVec2>> = cuts.iter().map(|l| simplify(l.clone())).filter(|l| l.len() >= 3).collect();
    let longest = loops
        .iter()
        .flat_map(|l| (0..l.len()).map(move |i| l[(i + 1) % l.len()] - l[i]))
        .max_by(|a, b| a.length().total_cmp(&b.length()))?;
    let u = longest.try_normalize()?;
    let v = DVec2::new(-u.y, u.x);
    let to = |p: DVec2| DVec2::new(p.dot(u), p.dot(v));
    let back = |q: DVec2| u * q.x + v * q.y;
    // the edges that aren't across (x0 < x1), and which outline they are of: 0 the slab's, k the k-th cut's
    let mut edges: Vec<(DVec2, DVec2)> = Vec::new();
    let mut group: Vec<usize> = Vec::new();
    let mut xs: Vec<f64> = Vec::new();
    for (g, l) in loops.iter().map(|l| (0, l)).chain(cuts.iter().enumerate().map(|(k, l)| (k + 1, l))) {
        let l: Vec<DVec2> = l.iter().map(|p| to(*p)).collect();
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (b.x - a.x).abs() > TOL {
                edges.push(if a.x < b.x { (a, b) } else { (b, a) });
                group.push(g);
            }
            xs.push(a.x);
        }
    }
    // where a cut's edge crosses the slab's: a strip ends there too
    for i in 0..edges.len() {
        for j in i + 1..edges.len() {
            if (group[i] == 0) == (group[j] == 0) {
                continue;
            }
            let ((a, b), (c, d)) = (edges[i], edges[j]);
            let (r, q) = (b - a, d - c);
            let den = r.perp_dot(q);
            if den.abs() < 1e-12 {
                continue;
            }
            let t = (c - a).perp_dot(q) / den;
            let w = (c - a).perp_dot(r) / den;
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&w) {
                xs.push(a.x + r.x * t);
            }
        }
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < TOL);
    let y_at = |e: usize, x: f64| {
        let (a, b) = edges[e];
        a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x)
    };
    // f on the line of e
    let along = |e: usize, f: usize| {
        let (a, b) = edges[f];
        (y_at(e, a.x) - a.y).abs() < TOL && (y_at(e, b.x) - b.y).abs() < TOL
    };
    let mut out: Vec<[DVec2; 4]> = Vec::new();
    let close = |x0: f64, x1: f64, lo: usize, hi: usize, out: &mut Vec<[DVec2; 4]>| {
        if x1 - x0 > TOL {
            out.push([
                back(DVec2::new(x0, y_at(lo, x0))),
                back(DVec2::new(x1, y_at(lo, x1))),
                back(DVec2::new(x1, y_at(hi, x1))),
                back(DVec2::new(x0, y_at(hi, x0))),
            ]);
        }
    };
    // pieces still open: (from x, its lower edge, its upper edge)
    let mut open: Vec<(f64, usize, usize)> = Vec::new();
    for w in xs.windows(2) {
        let (x0, x1) = (w[0], w[1]);
        let xm = (x0 + x1) / 2.0;
        // each outline's spans across the strip (even-odd): (y from, its edge, y to, its edge)
        let spans_of = |g: usize| -> Vec<(f64, usize, f64, usize)> {
            let mut cross: Vec<(f64, usize)> = (0..edges.len())
                .filter(|&e| group[e] == g && edges[e].0.x < xm && edges[e].1.x > xm)
                .map(|e| (y_at(e, xm), e))
                .collect();
            cross.sort_by(|a, b| a.0.total_cmp(&b.0));
            cross.as_chunks::<2>().0.iter().map(|c| (c[0].0, c[0].1, c[1].0, c[1].1)).collect()
        };
        // the slab's, less each cut's
        let mut keep = spans_of(0);
        for k in 1..=cuts.len() {
            for c in spans_of(k) {
                let mut next = Vec::new();
                for o in keep {
                    if c.2 <= o.0 + TOL || c.0 >= o.2 - TOL {
                        next.push(o);
                        continue;
                    }
                    if c.0 > o.0 + TOL {
                        next.push((o.0, o.1, c.0, c.1));
                    }
                    if c.2 < o.2 - TOL {
                        next.push((c.2, c.3, o.2, o.3));
                    }
                }
                keep = next;
            }
        }
        let spans: Vec<(usize, usize)> = keep.iter().filter(|c| c.2 - c.0 > TOL).map(|c| (c.1, c.3)).collect();
        let mut still = Vec::new();
        let mut taken = vec![false; spans.len()];
        for o in open.drain(..) {
            match spans.iter().enumerate().position(|(k, s)| !taken[k] && along(o.1, s.0) && along(o.2, s.1)) {
                Some(k) => {
                    taken[k] = true;
                    still.push(o);
                }
                None => close(o.0, x0, o.1, o.2, &mut out),
            }
        }
        for (k, s) in spans.iter().enumerate() {
            if !taken[k] {
                still.push((x0, s.0, s.1));
            }
        }
        open = still;
    }
    if let Some(&x1) = xs.last() {
        for o in open {
            close(o.0, x1, o.1, o.2, &mut out);
        }
    }
    Some(join_pieces(out))
}

/// Two pieces side by side (one's right side the other's left) that make one convex four-cornered piece are one.
fn join_pieces(mut v: Vec<[DVec2; 4]>) -> Vec<[DVec2; 4]> {
    const TOL: f64 = 0.001;
    let same = |a: DVec2, b: DVec2| a.distance(b) < TOL;
    let straight = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - b).abs() < TOL * (c - a).length().max(1.0);
    let convex = |q: &[DVec2; 4]| {
        let z: Vec<f64> = (0..4).map(|i| (q[(i + 1) % 4] - q[i]).perp_dot(q[(i + 2) % 4] - q[(i + 1) % 4])).collect();
        z.iter().all(|&x| x >= -1e-9) || z.iter().all(|&x| x <= 1e-9)
    };
    let mut changed = true;
    while changed {
        changed = false;
        'outer: for i in 0..v.len() {
            for j in 0..v.len() {
                if i == j {
                    continue;
                }
                let (a, b) = (v[i], v[j]);
                if same(a[1], b[0]) && same(a[2], b[3]) {
                    // their outline together, without the points on a straight run (or repeated)
                    let mut u: Vec<DVec2> = vec![a[0], a[1], b[1], b[2], a[2], a[3]];
                    let mut k = 0;
                    while k < u.len() && u.len() > 3 {
                        let n = u.len();
                        let (p, q, r) = (u[(k + n - 1) % n], u[k], u[(k + 1) % n]);
                        if same(p, q) || straight(p, q, r) {
                            u.remove(k);
                            k = 0;
                        } else {
                            k += 1;
                        }
                    }
                    if u.len() != 4 {
                        continue;
                    }
                    let q = [u[0], u[1], u[2], u[3]];
                    if convex(&q) {
                        v[i] = q;
                        v.remove(j);
                        changed = true;
                        break 'outer;
                    }
                }
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_shape_with_hole_in_rectangles() {
        let p = |x: f64, y: f64| DVec2::new(x, y);
        let area = |r: &[[DVec2; 4]]| -> f64 {
            r.iter()
                .map(|q| (0..4).map(|i| q[i].perp_dot(q[(i + 1) % 4])).sum::<f64>().abs() / 2.0)
                .sum()
        };
        // an L, 4 x 4 less its top right 2 x 2, with a 1 x 1 hole: rectangles
        let outer = vec![p(0.0, 0.0), p(4.0, 0.0), p(4.0, 2.0), p(2.0, 2.0), p(2.0, 4.0), p(0.0, 4.0)];
        let hole = vec![p(0.5, 0.5), p(1.5, 0.5), p(1.5, 1.5), p(0.5, 1.5)];
        let r = pieces_less(&[outer, hole], &[]).unwrap();
        assert!((area(&r) - 11.0).abs() < 1e-6, "{}", area(&r));
        assert!(r.iter().all(|q| ((q[1] - q[0]).dot(q[3] - q[0])).abs() < 1e-9), "square corners");
        // a slanted edge: a trapezoid, whole
        let r = pieces_less(&[vec![p(0.0, 0.0), p(4.0, 0.0), p(3.0, 2.0), p(0.0, 2.0)]], &[]).unwrap();
        assert_eq!(r.len(), 1);
        assert!((area(&r) - 7.0).abs() < 1e-6);
        // less a notch across its edge and a hole: 16 - 1 (half of the 1 x 2 notch) - 1
        let sq = vec![p(0.0, 0.0), p(4.0, 0.0), p(4.0, 4.0), p(0.0, 4.0)];
        let notch = vec![p(3.0, 1.0), p(5.0, 1.0), p(5.0, 2.0), p(3.0, 2.0)];
        let hole = vec![p(1.0, 1.0), p(2.0, 1.0), p(2.0, 2.0), p(1.0, 2.0)];
        let r = pieces_less(std::slice::from_ref(&sq), &[notch, hole]).unwrap();
        assert!((area(&r) - 14.0).abs() < 1e-6, "{}", area(&r));
        // a round hole across a corner (a quarter of it out of the slab)
        let round: Vec<DVec2> = (0..24).map(|i| {
            let t = i as f64 * std::f64::consts::TAU / 24.0;
            p(4.0 + t.cos(), 4.0 + t.sin())
        }).collect();
        let r = pieces_less(&[sq], std::slice::from_ref(&round)).unwrap();
        let quarter: f64 = (0..24).map(|i| round[i].perp_dot(round[(i + 1) % 24])).sum::<f64>().abs() / 8.0;
        assert!((area(&r) - (16.0 - quarter)).abs() < 1e-6, "{}", area(&r));
        // a hexagon: its area in a few pieces
        let hex: Vec<DVec2> = (0..6).map(|i| {
            let t = i as f64 * std::f64::consts::TAU / 6.0 + 0.3;
            p(t.cos() * 2.0, t.sin() * 2.0)
        }).collect();
        let r = pieces_less(&[hex], &[]).unwrap();
        assert!((area(&r) - 6.0 * 3f64.sqrt()).abs() < 1e-6, "{}", area(&r));
        assert!(r.len() <= 4);
    }

    #[test]
    fn gable_head() {
        // a gable 10 m long, 0.5 m at its ends, 3 m at its middle, 0.2 thick: its outline over its base
        let mut pts = Vec::new();
        for y in [0.0, 0.2] {
            for (x, z) in [(0.0, 0.0), (10.0, 0.0), (10.0, 0.5), (5.0, 3.0), (0.0, 0.5)] {
                pts.push(DVec3::new(x, y, z));
            }
        }
        let h = wall_head(&pts, DVec2::X, 0.0, 0.0, 3.0).unwrap();
        assert_eq!(h, vec![(0.0, 0.5), (5.0, 3.0), (10.0, 0.5)]);
        // a level one has none
        let flat: Vec<DVec3> = pts.iter().map(|p| DVec3::new(p.x, p.y, p.z.min(0.5))).collect();
        assert!(wall_head(&flat, DVec2::X, 0.0, 0.0, 0.5).is_none());
    }

    #[test]
    fn units_and_rounding() {
        assert_eq!(fmt(1.2000001), "1.2");
        assert_eq!(fmt(-0.0001), "0");
        assert_eq!(rgb_int([1.0, 0.5, 0.0, 1.0]), 0xFF8000);
        assert_eq!(short_type("Basic Wall:Exterior - Brick on Block:130892"), "Exterior - Brick on Block");
        assert_eq!(short_type("M_W-Wide Flange:W310X60:W310X60:207325"), "W310X60");
        assert_eq!(short_type("Wall"), "Wall");
    }
}
