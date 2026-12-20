//! The design as sumi-struct3d's model (`e3d_core::Model`), written as a `.struc3d-proj`.
//!
//! Units of the file: metres, kgf (what the Estru3D libraries use). The design's materials are MPa and kg/m3, and
//! the slab loads `G`, `P` are taken as kgf/m2. What goes across:
//! * columns and beams as bars (split at the nodes on their axis), with their section's properties computed from its
//!   outline and their material; releases at the ends;
//! * NODE restraints and footings (fixed, their spring `K` is not carried: the solver has no support springs yet);
//! * slabs as plate regions (holes from ducts, stairs and lifts), loaded with self weight (state 1), `G` (state 2)
//!   and `P` (state 3); the bars' self weight in state 1.
//! Not carried: walls, shear walls, stairs as plates, strip footings (said in the report).

use e3d_core::loads::STATE_SELF_WEIGHT;
use e3d_core::materials::{Material, MaterialLibrary};
use e3d_core::model::{Bar, Model, Node, PlateLoad, Section, Support, Units};
use e3d_core::project::Project as E3dProject;
use e3d_core::regions::Region;
use e3d_core::units::UnitFactors;
use glam::DVec3;
use std::collections::HashMap;
use std::path::Path;
use sumi_file::data::ElementData;
use sumi_file::Project;

/// kgf/cm2 in one MPa
const MPA_TO_KGF_CM2: f64 = 10.19716;
const TOL: f64 = 1e-4;

#[derive(Debug, Default, Clone)]
pub struct Report {
    pub nodes: usize,
    pub bars: usize,
    pub supports: usize,
    pub slabs: usize,
    pub plates: usize,
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
    /// Sections the members name that the design does not have: the export is refused rather than invent a size.
    pub missing_sections: Vec<String>,
    /// Members with no section or no material, and materials they name that the design does not have.
    pub missing_other: Vec<String>,
}

impl Report {
    pub fn summary(&self) -> String {
        format!(
            "{} nodes, {} bars, {} supports, {} slabs as {} plates{}",
            self.nodes,
            self.bars,
            self.supports,
            self.slabs,
            self.plates,
            if self.skipped.is_empty() { String::new() } else { format!("; not carried: {}", self.skipped.join(", ")) }
        )
    }
}

fn key(p: DVec3) -> (i64, i64, i64) {
    let r = |v: f64| (v / TOL).round() as i64;
    (r(p.x), r(p.y), r(p.z))
}

/// Area, inertias about the centroid and a torsion constant of an outline (m). As in estru3D, the strong inertia of a
/// beam (bending in the vertical plane, local y) is `iz` = ∫y² dA and `iy` = ∫x² dA is the weak one.
fn properties(outline: &[glam::DVec2], name: &str) -> Section {
    let n = outline.len();
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (outline[i], outline[(i + 1) % n]);
        let c = p.x * q.y - q.x * p.y;
        a += c;
        cx += (p.x + q.x) * c;
        cy += (p.y + q.y) * c;
    }
    let sign = if a < 0.0 { -1.0 } else { 1.0 };
    a = a / 2.0 * sign;
    if a < 1e-12 {
        return Section { name: name.into(), ..Section::unitaria() };
    }
    cx = cx * sign / (6.0 * a);
    cy = cy * sign / (6.0 * a);
    let (mut ixx, mut iyy) = (0.0, 0.0);
    for i in 0..n {
        let (p, q) = (outline[i] - glam::DVec2::new(cx, cy), outline[(i + 1) % n] - glam::DVec2::new(cx, cy));
        let c = p.x * q.y - q.x * p.y;
        ixx += (p.y * p.y + p.y * q.y + q.y * q.y) * c;
        iyy += (p.x * p.x + p.x * q.x + q.x * q.x) * c;
    }
    let (ixx, iyy) = ((ixx / 12.0 * sign).abs(), (iyy / 12.0 * sign).abs());
    let (xmax, ymax) = outline.iter().fold((1e-9f64, 1e-9f64), |m, p| (m.0.max((p.x - cx).abs()), m.1.max((p.y - cy).abs())));
    // Saint-Venant's approximation for a compact section: J = A^4 / (40 Ip)
    let j = a.powi(4) / (40.0 * (ixx + iyy));
    let (bmin, bmax) = outline.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.x), m.1.max(p.x)));
    let (hmin, hmax) = outline.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.y), m.1.max(p.y)));
    // a rectangle is exported as one, so the dimensioning programs recognise it
    let rect = ((bmax - bmin) * (hmax - hmin) - a).abs() <= 1e-6 * a;
    Section {
        handle: String::new(),
        name: name.into(),
        kind: if rect { "G-Rectangular" } else { "General" }.into(),
        area: a,
        ip: j,
        iy: iyy,
        iz: ixx,
        wp: 0.0,
        wy: iyy / xmax,
        wz: ixx / ymax,
        a: bmax - bmin,
        b: hmax - hmin,
        ..Default::default()
    }
}

fn library(p: &Project) -> MaterialLibrary {
    let mut materials: Vec<Material> = Vec::new();
    for m in &p.materials {
        let name = m.name.replace(' ', "_");
        if name.is_empty() || materials.iter().any(|x| x.name == name) {
            continue;
        }
        let e = m.e * MPA_TO_KGF_CM2;
        let g = if m.g > 0.0 { m.g * MPA_TO_KGF_CM2 } else { e / 2.4 };
        materials.push(Material { handle: materials.len().to_string(), name, e, g, yield_stress: m.strength * MPA_TO_KGF_CM2, density: m.density });
    }
    MaterialLibrary { materials }
}

/// An IFC slab that came as a MESH (`ifc.class` SLAB): its top face, split into convex pieces (Hertel-Mehlhorn over
/// the triangles of its level top), and its thickness (top to bottom). None if it has no level top.
fn mesh_slab(e: &sumi_file::Entity) -> Result<(Vec<Vec<[f64; 2]>>, f64, f64), String> {
    use glam::DVec2;
    let faces = e.extra.get("faces").and_then(|v| v.as_array()).ok_or("no faces")?;
    let mut flat: Vec<Vec<DVec3>> = Vec::new(); // horizontal faces
    let (mut ymin, mut ymax) = (f64::MAX, f64::MIN);
    for f in faces {
        let v: Vec<f64> = f.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
        let poly: Vec<DVec3> = v.chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect();
        for q in &poly {
            ymin = ymin.min(q.y);
            ymax = ymax.max(q.y);
        }
        if poly.len() < 3 {
            continue;
        }
        let mut n = DVec3::ZERO;
        for i in 0..poly.len() {
            n += poly[i].cross(poly[(i + 1) % poly.len()]);
        }
        if n.length() > 1e-12 && n.normalize().y.abs() > 0.99 && poly.iter().all(|q| (q.y - poly[0].y).abs() < 1e-3) {
            flat.push(poly);
        }
    }
    if flat.is_empty() {
        return Err("no horizontal face".into());
    }
    let top = flat.iter().map(|f| f[0].y).fold(f64::MIN, f64::max);
    let bottom = flat.iter().map(|f| f[0].y).fold(f64::MAX, f64::min);
    let t = (top - if bottom < top - 1e-3 { bottom } else { ymin }).max(0.0);
    // triangles of the top, ccw in plan, on shared vertex ids
    let mut ids: HashMap<(i64, i64), usize> = HashMap::new();
    let mut verts: Vec<[f64; 2]> = Vec::new();
    fn id(ids: &mut HashMap<(i64, i64), usize>, verts: &mut Vec<[f64; 2]>, q: DVec3) -> usize {
        let k = ((q.x / TOL).round() as i64, (q.z / TOL).round() as i64);
        *ids.entry(k).or_insert_with(|| {
            verts.push([q.x, q.z]);
            verts.len() - 1
        })
    }
    let mut tris: Vec<Vec<usize>> = Vec::new();
    for f in flat.iter().filter(|f| (f[0].y - top).abs() < 1e-3) {
        let plan: Vec<DVec2> = f.iter().map(|q| DVec2::new(q.x, q.z)).collect();
        let tri_idx: Vec<[usize; 3]> = if f.len() == 3 { vec![[0, 1, 2]] } else { sumi_geom::builder::ear_clip(&plan) };
        for [a, b, c] in tri_idx {
            let (ia, ib, ic) = (id(&mut ids, &mut verts, f[a]), id(&mut ids, &mut verts, f[b]), id(&mut ids, &mut verts, f[c]));
            if ia == ib || ib == ic || ia == ic {
                continue;
            }
            let (pa, pb, pc) = (DVec2::from(verts[ia]), DVec2::from(verts[ib]), DVec2::from(verts[ic]));
            let cr = (pb - pa).perp_dot(pc - pa);
            if cr.abs() < 1e-9 {
                continue;
            }
            tris.push(if cr > 0.0 { vec![ia, ib, ic] } else { vec![ia, ic, ib] });
        }
    }
    if tris.is_empty() {
        return Err("its top has no area".into());
    }
    let cross = |a: usize, b: usize, c: usize| {
        let (pa, pb, pc) = (DVec2::from(verts[a]), DVec2::from(verts[b]), DVec2::from(verts[c]));
        (pb - pa).perp_dot(pc - pb)
    };
    // merge neighbours while the union stays convex
    loop {
        let mut merged = None;
        'find: for i in 0..tris.len() {
            for j in i + 1..tris.len() {
                let (a, b) = (&tris[i], &tris[j]);
                for k in 0..a.len() {
                    let (u, v) = (a[k], a[(k + 1) % a.len()]);
                    let Some(m) = (0..b.len()).find(|&m| b[m] == v && b[(m + 1) % b.len()] == u) else { continue };
                    let mut ring: Vec<usize> = (1..=a.len()).map(|x| a[(k + x) % a.len()]).collect(); // v ... u
                    ring.extend((2..b.len()).map(|x| b[(m + x) % b.len()])); // after u, up to before v
                    // drop collinear vertices, then every turn must be left
                    let mut changed = true;
                    while changed && ring.len() > 3 {
                        changed = false;
                        for x in 0..ring.len() {
                            let n = ring.len();
                            if cross(ring[(x + n - 1) % n], ring[x], ring[(x + 1) % n]).abs() < 1e-9 {
                                ring.remove(x);
                                changed = true;
                                break;
                            }
                        }
                    }
                    let n = ring.len();
                    if (0..n).all(|x| cross(ring[x], ring[(x + 1) % n], ring[(x + 2) % n]) > -1e-9) {
                        merged = Some((i, j, ring));
                        break 'find;
                    }
                }
            }
        }
        match merged {
            Some((i, j, ring)) => {
                tris.remove(j);
                tris[i] = ring;
            }
            None => break,
        }
    }
    Ok((tris.iter().map(|r| r.iter().map(|&i| verts[i]).collect()).collect(), top, t))
}

/// The design's structure as an estru3D model.
pub fn build(p: &Project, entities: &[sumi_file::Entity]) -> (Model, MaterialLibrary, Report) {
    let mut rep = Report::default();
    let mut lib = library(p);
    if lib.materials.is_empty() {
        lib.materials.push(Material { handle: "0".into(), name: "H21".into(), e: 2.1e5, g: 0.9e5, yield_stress: 210.0, density: 2400.0 });
        rep.missing_other.push("the design has no materials".into());
    }
    let fallback = lib.materials[0].name.clone();
    let mat_name = |name: &str, rep: &mut Report| -> String {
        let n = name.replace(' ', "_");
        if lib.materials.iter().any(|m| m.name == n) {
            n
        } else {
            let w = if name.is_empty() { "a member has no material".to_string() } else { format!("material {name} is not in the design") };
            if !rep.missing_other.contains(&w) {
                rep.missing_other.push(w);
            }
            fallback.clone()
        }
    };
    let ctx = sumi_geom::Ctx::new(p);

    let mut model = Model::default();
    model.units = Units { length: "metr".into(), force: "kilo".into(), angle: "rads".into() };
    model.state_names[2] = "Uso".into();
    model.sections.clear();

    // nodes: every end of a member, every NODE, every footing, every slab corner
    let mut index: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut node = |model: &mut Model, p: DVec3| -> usize {
        *index.entry(key(p)).or_insert_with(|| {
            model.nodes.push(Node { handle: format!("{:X}", model.nodes.len() + 1), x: p.x, y: p.y, z: p.z, ..Default::default() });
            model.nodes.len() - 1
        })
    };
    let pts_of = |e: &sumi_file::Entity| -> Vec<DVec3> { e.points().map(DVec3::from).collect() };

    struct M {
        a: DVec3,
        b: DVec3,
        d: sumi_file::data::MemberData,
        column: bool,
    }
    let mut members: Vec<M> = Vec::new();
    for e in entities {
        let pts = pts_of(e);
        match e.element() {
            Some(ElementData::Member(d)) if pts.len() >= 2 && pts[0].distance(pts[1]) > TOL => {
                node(&mut model, pts[0]);
                node(&mut model, pts[1]);
                members.push(M { a: pts[0], b: pts[1], d, column: e.entity == "COLUMN" });
            }
            Some(ElementData::Node(d)) if !pts.is_empty() => {
                let n = node(&mut model, pts[0]);
                let r = d.restraints();
                if r.iter().any(|&x| x != 0) {
                    let f = |i: usize| (r[i] != 0) as i32;
                    model.nodes[n].support = Some(Support { rx: f(0), ry: f(1), rz: f(2), rmx: f(3), rmy: f(4), rmz: f(5) });
                }
            }
            Some(ElementData::Footing(d)) if !pts.is_empty() => {
                let n = node(&mut model, pts[0]);
                model.nodes[n].support = Some(Support { rx: 1, ry: 1, rz: 1, rmx: 1, rmy: 1, rmz: 1 });
                if d.k > 0.0 {
                    let w = "footing springs (soil stiffness) are not carried: the footing is a fixed support".to_string();
                    if !rep.warnings.contains(&w) {
                        rep.warnings.push(w);
                    }
                }
            }
            Some(ElementData::Slab(_)) if pts.len() >= 4 => pts[..4].iter().for_each(|&c| {
                node(&mut model, c);
            }),
            Some(ElementData::Wall(_)) => rep.skipped.push("walls".into()),
            Some(ElementData::ShearWall(_)) => rep.skipped.push("shear walls".into()),
            Some(ElementData::StripFooting(_)) => rep.skipped.push("strip footings".into()),
            Some(ElementData::Stair(_)) => rep.skipped.push("stairs".into()),
            _ => {}
        }
    }
    rep.skipped.sort();
    rep.skipped.dedup();

    // bars, split at the nodes on their axis
    let mut sections: HashMap<String, usize> = HashMap::new();
    let all: Vec<(DVec3, usize)> = model.nodes.iter().enumerate().map(|(i, n)| (DVec3::new(n.x, n.y, n.z), i)).collect();
    for m in &members {
        let len = m.a.distance(m.b);
        let dir = (m.b - m.a) / len;
        let mut on: Vec<(f64, usize)> = all
            .iter()
            .filter_map(|&(q, i)| {
                let t = (q - m.a).dot(dir);
                (t > -TOL && t < len + TOL && (q - m.a - dir * t).length() < 2.0 * TOL).then_some((t, i))
            })
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        let sec_name = if m.d.section.is_empty() { "unitaria".to_string() } else { m.d.section.clone() };
        if !sections.contains_key(&sec_name) && !m.d.section.is_empty() && !ctx.sections.contains_key(sec_name.as_str()) && !rep.missing_sections.contains(&sec_name) {
            rep.missing_sections.push(sec_name.clone());
        }
        if !sections.contains_key(&sec_name) && m.d.section.is_empty() {
            let w = "a member has no section".to_string();
            if !rep.missing_other.contains(&w) {
                rep.missing_other.push(w);
            }
        }
        let si = *sections.entry(sec_name.clone()).or_insert_with(|| {
            let mut s = if m.d.section.is_empty() { Section::unitaria() } else { properties(&sumi_geom::elements::section_outline(&ctx, &sec_name), &sec_name) };
            s.handle = model.sections.len().to_string();
            model.sections.push(s);
            model.sections.len() - 1
        });
        let material = mat_name(&m.d.material, &mut rep);
        let (ri, rj) = (m.d.release_i != 0, m.d.release_j != 0);
        let last = on.len().saturating_sub(2);
        for (k, w) in on.windows(2).enumerate() {
            let releases = match (k == 0 && ri, k == last && rj) {
                (true, true) => 4,
                (true, false) => 1,
                (false, true) => 2,
                _ => 0,
            };
            model.bars.push(Bar {
                handle: format!("{:X}", model.bars.len() + 1),
                ni: model.nodes[w[0].1].handle.clone(),
                nf: model.nodes[w[1].1].handle.clone(),
                material: material.clone(),
                section: Some(si),
                releases,
                kind: if m.column { 1 } else { 2 }, // e3d bar kinds: 1 column, 2 beam (0 is generic)
                inverted: m.d.flip != 0,
                ..Default::default()
            });
        }
    }
    if model.sections.is_empty() {
        model.sections.push(Section::unitaria());
    }

    // slabs as regions
    let holes = &ctx.holes;
    let mut regions: Vec<Region> = Vec::new();
    for e in entities {
        let (Some(ElementData::Slab(d)), pts) = (e.element(), pts_of(e)) else { continue };
        if pts.len() < 4 {
            continue;
        }
        let quad = &pts[..4];
        let t = if d.thickness > 0.0 { d.thickness } else { 0.12 };
        let material = mat_name(&d.material, &mut rep);
        let density = lib.materials.iter().find(|m| m.name == material).map(|m| m.density).unwrap_or(2400.0);
        let light = if d.lightened > 0.0 && d.lightened <= 1.0 { d.lightened } else { 1.0 };
        let mut loads = vec![PlateLoad { qy: -t * density * light, state: 1, ..Default::default() }];
        if d.g != 0.0 {
            loads.push(PlateLoad { qy: -d.g, state: 2, ..Default::default() });
        }
        if d.p != 0.0 {
            loads.push(PlateLoad { qy: -d.p, state: 3, ..Default::default() });
        }
        let y = quad[0].y;
        regions.push(Region {
            handle: e.id.clone(),
            outline: quad.iter().map(|q| [q.x, q.y, q.z]).collect(),
            holes: holes.of_slab_calc(quad).into_iter().map(|h| h.iter().map(|c| [c.x, y, c.y]).collect()).collect(),
            thickness: t,
            material,
            loads,
            spacing: if d.grid > 0.0 { d.grid } else { 0.5 },
        });
    }
    // IFC slabs that came as meshes: their top as convex regions
    for e in entities.iter().filter(|e| e.entity == "MESH" && e.extra.get("ifc").and_then(|i| i["class"].as_str()) == Some("SLAB")) {
        let name = e.extra.get("ifc").and_then(|i| i["name"].as_str()).filter(|n| !n.is_empty()).unwrap_or(&e.id).to_string();
        match mesh_slab(e) {
            Ok((pieces, y, t)) => {
                let t = if t > 0.01 { t } else { 0.12 };
                let material = mat_name("", &mut rep);
                let density = lib.materials.iter().find(|m| m.name == material).map(|m| m.density).unwrap_or(2400.0);
                rep.warnings.push(format!("IFC slab {name}: {} piece(s), {:.0} mm thick, material {material}, self weight only (no G or P)", pieces.len(), t * 1000.0));
                for (k, r) in pieces.iter().enumerate() {
                    regions.push(Region {
                        handle: format!("{}.{k}", e.id),
                        outline: r.iter().map(|q| [q[0], y, q[1]]).collect(),
                        holes: Vec::new(),
                        thickness: t,
                        material: material.clone(),
                        loads: vec![PlateLoad { qy: -t * density, state: 1, ..Default::default() }],
                        spacing: 0.5,
                    });
                }
            }
            Err(why) => rep.warnings.push(format!("IFC slab {name} not carried: {why}")),
        }
    }
    rep.slabs = regions.len();
    for r in model.mesh_regions(&regions) {
        rep.plates += r.plates;
        if !r.skipped.is_empty() {
            rep.warnings.push(format!("slab {}: {}", r.handle, r.skipped));
        }
    }

    // the bars' self weight (state 1); the plates carry their own
    model.generate_self_weight(&lib, &UnitFactors::from_units(&model.units), STATE_SELF_WEIGHT, false);
    model.refresh_totals();
    rep.nodes = model.nodes.len();
    rep.bars = model.bars.len();
    rep.supports = model.count_supports();
    (model, lib, rep)
}

/// Writes the design's structure as `path` (`.struc3d-proj`, or `.struc3d-projz` gzipped).
pub fn export(p: &Project, entities: &[sumi_file::Entity], path: &Path, description: &str) -> Result<Report, String> {
    let (mut model, lib, rep) = build(p, entities);
    if model.bars.is_empty() && model.plates.is_empty() {
        return Err("the design has no columns, beams or slabs".into());
    }
    if !rep.missing_sections.is_empty() || !rep.missing_other.is_empty() {
        let mut why = rep.missing_other.clone();
        if !rep.missing_sections.is_empty() {
            why.push(format!("sections that the design does not have: {}", rep.missing_sections.join(", ")));
        }
        return Err(format!("nothing is exported, a default would be a different structure: {}", why.join("; ")));
    }
    model.description = description.to_string();
    let mut proj = E3dProject::from_model(model, &lib);
    proj.info.insert("source".into(), format!("sumi-designer:{description}").into());
    e3d_core::project::save(path, &proj).map_err(|e| e.to_string())?;
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_project_exports_and_reopens() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shared/testdata/base.designer-proj");
        let Ok((p, _)) = sumi_file::io::load(&src) else { return };
        let ents = &p.models[p.model().map(|_| 0).unwrap_or(0)].entities;
        let out = std::env::temp_dir().join("sumi-struct-export-test.struc3d-proj");
        let rep = export(&p, ents, &out, "base").expect("export");
        eprintln!("{}", rep.summary());
        assert!(rep.bars > 0 && rep.nodes > 0);
        let (back, info) = e3d_core::project::load(&out).expect("reopen");
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        assert_eq!(back.model.bars.len(), rep.bars);
        assert_eq!(back.model.plates.len(), rep.plates);
        // every bar's nodes exist and its material is in the project
        let lib = back.library();
        for b in &back.model.bars {
            assert!(back.model.node(&b.ni).is_some() && back.model.node(&b.nf).is_some());
            assert!(lib.materials.iter().any(|m| m.name == b.material));
        }
        let _ = std::fs::remove_file(out);
    }
}

#[cfg(test)]
mod ifc_tests {
    use super::*;

    #[test]
    fn ifc_mesh_slabs_become_regions() {
        let src = std::path::Path::new("/home/martin/Descargas/tincho/1/estructura.ifc");
        let Ok(bytes) = std::fs::read(src) else { return };
        let (p, _) = sumi_ifc::import(&bytes).expect("import");
        let ents = &p.models[0].entities;
        let (model, _, rep) = build(&p, ents);
        eprintln!("{}\n{:#?}", rep.summary(), rep.warnings);
        assert!(rep.plates > 0, "slab meshes gave no plates");
        // slab_16 is 96 m2 (and has a notch): the plates cover it
        let area: f64 = model.plates.iter().map(|pl| {
            let q: Vec<_> = pl.nodes.iter().filter_map(|h| model.node(h)).collect();
            let n = q.len();
            (0..n).map(|i| q[i].x * q[(i + 1) % n].z - q[(i + 1) % n].x * q[i].z).sum::<f64>().abs() / 2.0
        }).sum();
        eprintln!("plate area {area}");
        assert!(area > 150.0 && area < 200.0, "{area}"); // two slabs of 96 m2
    }
}

#[cfg(test)]
mod footing_tests {
    #[test]
    fn footings_sit_under_columns() {
        let Ok(bytes) = std::fs::read("/home/martin/Descargas/tincho/1/estructura.ifc") else { return };
        let (p, r) = sumi_ifc::import(&bytes).expect("import");
        assert_eq!(r.footings, 15);
        assert_eq!(r.columns, 45, "30 columns and 15 shafts");
        let (model, _, _) = super::build(&p, &p.models[0].entities);
        let loose = model.nodes.iter().filter(|n| n.support.is_some() && !model.bars.iter().any(|b| b.ni == n.handle || b.nf == n.handle)).count();
        assert_eq!(loose, 0, "supports with no bar");
    }
}
