//! Reports: the model data and the results of every calculated load state,
//! as one HTML page (open in a browser, print or save as PDF from there) or
//! as CSV tables. Replaces the Gambas `FormListados` "Listado Simple".

use e3d_core::{MaterialLibrary, Model};
use e3d_i18n::{t as tr, tf};
use e3d_solver::{Prepared, StateResult, StructureType};
use std::fmt::Write as _;

/// One table of the report (shared by HTML and CSV).
#[derive(Debug, Clone)]
pub struct Table {
    /// File name for CSV (without extension).
    pub id: String,
    pub title: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Text shown under the table (HTML only).
    pub note: Option<String>,
}

pub struct Input<'a> {
    pub model: &'a Model,
    pub lib: &'a MaterialLibrary,
    pub prep: &'a Prepared,
    /// Results to report, usually every loaded state.
    pub results: Vec<&'a StateResult>,
    pub file: Option<String>,
    /// Calculation mode shown in the header.
    pub mode: String,
    /// Beam and slab design tables (e3d-design), shown after the model.
    pub design: Vec<Table>,
}

fn units(m: &Model) -> (&'static str, &'static str) {
    let l = match m.units.length.to_lowercase().as_str() {
        "cent" => "cm",
        "inch" => "in",
        "feet" => "ft",
        _ => "m",
    };
    let f = match m.units.force.to_lowercase().as_str() {
        "tons" => "t",
        "knwt" => "kN",
        "pndf" => "lb",
        _ => "kg",
    };
    (l, f)
}

/// Fixed decimals, "0" for exact zero, scientific when it would show as 0.
fn num(v: f64, decimals: usize) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let s = format!("{v:.decimals$}");
    if s.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') {
        format!("{v:.3e}")
    } else {
        s
    }
}

/// Up to 6 significant digits; scientific outside 1e-4..1e6.
fn sig(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if (1e-4..1e6).contains(&a) {
        let decimals = (5 - a.log10().floor() as i32).max(0) as usize;
        let s = format!("{v:.decimals$}");
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    } else {
        format!("{v:.5e}")
    }
}

/// Indices (into the 6 components) that a structure type uses.
fn dof_idx(kind: StructureType) -> &'static [usize] {
    match kind {
        StructureType::PlaneTruss => &[0, 1],
        StructureType::SpaceTruss => &[0, 1, 2],
        StructureType::PlaneFrame => &[0, 1, 5],
        StructureType::SpaceFrame => &[0, 1, 2, 3, 4, 5],
    }
}

fn force_idx(kind: StructureType) -> &'static [usize] {
    match kind {
        StructureType::PlaneTruss | StructureType::SpaceTruss => &[0],
        StructureType::PlaneFrame => &[0, 1, 5],
        StructureType::SpaceFrame => &[0, 1, 2, 3, 4, 5],
    }
}

const DOF: [&str; 6] = ["dx", "dy", "dz", "rx", "ry", "rz"];
const REAC: [&str; 6] = ["Rx", "Ry", "Rz", "Mx", "My", "Mz"];
const FORCE: [&str; 6] = ["N", "Qy", "Qz", "T", "My", "Mz"];

fn kind_name(k: StructureType) -> &'static str {
    match k {
        StructureType::PlaneTruss => tr("plane truss"),
        StructureType::SpaceTruss => tr("space truss"),
        StructureType::PlaneFrame => tr("plane frame"),
        StructureType::SpaceFrame => tr("space frame"),
    }
}

pub fn state_name(m: &Model, s: i32) -> String {
    let n = m.n_cases() as i32;
    if (1..=n).contains(&s) {
        format!("{s} {}", m.state_names[(s - 1) as usize])
    } else if m.is_combination_state(s) {
        let row = (s - n - 1) as usize;
        let terms: Vec<String> = (0..m.n_cases())
            .filter(|&e| m.combinations[row][e] != 0.0)
            .map(|e| format!("{} × {}", m.combinations[row][e], m.state_names[e]))
            .collect();
        tf("{0} combination {1} = {2}", &[&s, &(s - n), &terms.join(" + ")])
    } else {
        s.to_string()
    }
}

/// Model tables: nodes, bars, sections, loads, combinations.
pub fn model_tables(inp: &Input) -> Vec<Table> {
    let m = inp.model;
    let (lu, fu) = units(m);
    let mut out = Vec::new();

    out.push(Table {
        id: "nodes".into(),
        title: tr("Nodes").into(),
        headers: vec![tr("Node").into(), format!("X [{lu}]"), format!("Y [{lu}]"), format!("Z [{lu}]"), tr("Restrained").into()],
        rows: m
            .nodes
            .iter()
            .map(|n| {
                let sup = n
                    .support
                    .map(|s| {
                        let v: Vec<&str> = [(s.rx, "dx"), (s.ry, "dy"), (s.rz, "dz"), (s.rmx, "rx"), (s.rmy, "ry"), (s.rmz, "rz")].iter().filter(|(r, _)| *r != 0).map(|(_, n)| *n).collect();
                        v.join(" ")
                    })
                    .unwrap_or_default();
                vec![n.handle.clone(), num(n.x, 3), num(n.y, 3), num(n.z, 3), sup]
            })
            .collect(),
        note: None,
    });

    out.push(Table {
        id: "bars".into(),
        title: tr("Bars").into(),
        headers: vec![tr("Bar").into(), tr("Start").into(), tr("End").into(), format!("L [{lu}]"), tr("Material").into(), format!("E [{fu}/{lu}²]"), tr("Section").into(), tr("Ends").into()],
        rows: inp
            .prep
            .bars
            .iter()
            .zip(&m.bars)
            .map(|(pb, b)| {
                let ends = match b.releases {
                    0 => "+---+",
                    1 => "o---+",
                    2 => "+---o",
                    3 => "o---o",
                    4 => "<--->",
                    _ => "?",
                };
                vec![b.handle.clone(), b.ni.clone(), b.nf.clone(), num(pb.l, 3), b.material.clone(), num(pb.e, 0), m.section(b.section).map(|s| s.name.clone()).unwrap_or_default(), ends.into()]
            })
            .collect(),
        note: None,
    });

    let used: Vec<usize> = (0..m.sections.len()).filter(|k| m.bars.iter().any(|b| b.section == Some(*k))).collect();
    out.push(Table {
        id: "sections".into(),
        title: tr("Sections (used)").into(),
        headers: [tr("Section"), tr("Type"), tr("Area"), "Ip", "Iy", "Iz"].iter().map(|s| s.to_string()).collect(),
        rows: used
            .iter()
            .map(|&k| {
                let s = &m.sections[k];
                vec![s.name.clone(), s.kind.clone(), sig(s.area), sig(s.ip), sig(s.iy), sig(s.iz)]
            })
            .collect(),
        note: Some(tf("Section properties in {0} (area {0}², inertia {0}⁴).", &[&lu])),
    });

    let mut nl = Vec::new();
    for s in 1..=m.n_cases() as i32 {
        for n in &m.nodes {
            for c in n.loads.iter().filter(|c| c.state == s) {
                nl.push(vec![s.to_string(), n.handle.clone(), num(c.fx, 3), num(c.fy, 3), num(c.fz, 3), num(c.mx, 3), num(c.my, 3), num(c.mz, 3)]);
            }
        }
    }
    out.push(Table {
        id: "node_loads".into(),
        title: tr("Node loads").into(),
        headers: vec![tr("State").into(), tr("Node").into(), format!("Fx [{fu}]"), format!("Fy [{fu}]"), format!("Fz [{fu}]"), format!("Mx [{fu}{lu}]"), format!("My [{fu}{lu}]"), format!("Mz [{fu}{lu}]")],
        rows: nl,
        note: None,
    });

    let mut bl = Vec::new();
    for s in 1..=m.n_cases() as i32 {
        for b in &m.bars {
            for c in b.loads.iter().filter(|c| c.state == s) {
                let kind = match c.kind % 20 {
                    1 => tr("point"),
                    2 => tr("uniform"),
                    3 => "partial",
                    4 => tr("temperature"),
                    5 => tr("triangular"),
                    6 => "triangular inv.",
                    _ => tr("(ignored)"),
                };
                let axes = if c.kind > 20 { tr("global") } else { tr("local") };
                bl.push(vec![s.to_string(), b.handle.clone(), if kind.starts_with('(') { format!("{} {kind}", c.kind) } else { format!("{} {kind}, {axes}", c.kind) }, num(c.px, 3), num(c.py, 3), num(c.pz, 3), num(c.a, 3), num(c.b, 3), num(c.c, 3)]);
            }
        }
    }
    out.push(Table {
        id: "bar_loads".into(),
        title: tr("Bar loads").into(),
        headers: [tr("State"), tr("Bar"), tr("Type"), "Px", "Py", "Pz", "a", "b", "c"].iter().map(|s| s.to_string()).collect(),
        rows: bl,
        note: Some(tf("Point loads in {0}, distributed loads in {0}/{1}; a, b in {1}.", &[&fu, &lu])),
    });

    let comb: Vec<Vec<String>> = (m.n_cases() as i32 + 1..=2 * m.n_cases() as i32).filter(|&s| m.combinations[(s as usize) - m.n_cases() - 1].iter().any(|f| *f != 0.0)).map(|s| vec![s.to_string(), state_name(m, s)]).collect();
    if !comb.is_empty() {
        out.push(Table { id: "combinations".into(), title: tr("Combinations").into(), headers: vec!["State".into(), "Definition".into()], rows: comb, note: None });
    }
    out
}

/// Result tables of one load state.
pub fn result_tables(inp: &Input, r: &StateResult) -> Vec<Table> {
    let m = inp.model;
    let p = inp.prep;
    let (lu, fu) = units(m);
    let s = r.state;
    let di = dof_idx(p.kind);
    let fi = force_idx(p.kind);
    let unit_of = |k: usize, force: bool| -> String {
        if force {
            if k < 3 { fu.to_string() } else { format!("{fu}{lu}") }
        } else if k < 3 {
            lu.to_string()
        } else {
            "rad".into()
        }
    };
    let mut out = Vec::new();

    let mut h = vec![tr("Node").to_string()];
    h.extend(di.iter().map(|&k| format!("{} [{}]", DOF[k], unit_of(k, false))));
    out.push(Table {
        id: format!("s{s}_displacements"),
        title: tr("Displacements").into(),
        headers: h,
        rows: m.nodes.iter().zip(&r.displacements).map(|(n, d)| std::iter::once(n.handle.clone()).chain(di.iter().map(|&k| num(d[k], 6))).collect()).collect(),
        note: None,
    });

    let mut h = vec![tr("Node").to_string()];
    h.extend(di.iter().map(|&k| format!("{} [{}]", REAC[k], unit_of(k, true))));
    out.push(Table {
        id: format!("s{s}_reactions"),
        title: tr("Reactions").into(),
        headers: h,
        rows: r.reactions.iter().map(|(a, f)| std::iter::once(m.nodes[*a].handle.clone()).chain(di.iter().map(|&k| num(f[k], 3))).collect()).collect(),
        note: None,
    });

    // equilibrium: applied loads + reactions = 0
    let applied = e3d_solver::applied_resultant(p, s);
    let reac: [f64; 3] = [0, 1, 2].map(|k| r.reactions.iter().map(|(_, f)| f[k]).sum());
    let comps: Vec<usize> = di.iter().copied().filter(|&k| k < 3).collect();
    let scale = comps.iter().map(|&k| applied[k].abs().max(reac[k].abs())).fold(0.0, f64::max);
    out.push(Table {
        id: format!("s{s}_equilibrium"),
        title: tr("Equilibrium (forces)").into(),
        headers: vec!["".into(), tr("Applied loads").into(), tr("Reactions").into(), tr("Sum").into()],
        rows: comps
            .iter()
            .map(|&k| {
                let sum = applied[k] + reac[k];
                let flag = if scale > 0.0 && sum.abs() > 1e-6 * scale { "  ⚠" } else { "" };
                vec![format!("Σ{} [{fu}]", ["Fx", "Fy", "Fz"][k]), num(applied[k], 3), num(reac[k], 3), format!("{}{flag}", num(sum, 3))]
            })
            .collect(),
        note: Some(tr("Sum of the applied loads (node loads and the resultant of every bar load) plus the reactions; it should be 0. Temperature loads have no resultant.").into()),
    });

    let mut h = vec![tr("Bar").to_string()];
    for end in [tr("start"), tr("end")] {
        h.extend(fi.iter().map(|&k| format!("{} {end} [{}]", FORCE[k], unit_of(k, true))));
    }
    out.push(Table {
        id: format!("s{s}_end_forces"),
        title: tr("Bar end forces (local axes)").into(),
        headers: h,
        rows: m.bars.iter().zip(&r.end_forces).map(|(b, ef)| std::iter::once(b.handle.clone()).chain(fi.iter().map(|&k| num(ef.ni[k], 3))).chain(fi.iter().map(|&k| num(ef.nf[k], 3))).collect()).collect(),
        note: None,
    });

    let mut h = vec![tr("Bar").to_string()];
    for &k in fi {
        h.push(format!("max {} [{}]", FORCE[k], unit_of(k, true)));
        h.push(tf("at x [{0}]", &[&lu]));
        h.push(format!("min {}", FORCE[k]));
        h.push(tf("at x [{0}]", &[&lu]));
    }
    let rows = (0..m.bars.len())
        .map(|i| {
            let mut row = vec![m.bars[i].handle.clone()];
            for &k in fi {
                let (pos, neg) = e3d_solver::section_extremes(p, r, i, k, 400);
                for e in [pos, neg] {
                    match e {
                        Some((x, v)) => {
                            row.push(num(v, 3));
                            row.push(num(x, 3));
                        }
                        None => {
                            row.push("-".into());
                            row.push("".into());
                        }
                    }
                }
            }
            row
        })
        .collect();
    out.push(Table {
        id: format!("s{s}_extremes"),
        title: tr("Largest positive and negative section forces").into(),
        headers: h,
        rows,
        note: Some(tr("x measured from the start node of the bar.").into()),
    });
    if !p.plates.is_empty() && r.plates.len() == p.plates.len() {
        let f = |v: f64| format!("{v:.4}");
        out.push(Table {
            id: format!("s{s}_plates"),
            title: tr("Plates: forces per unit width at the element centre").into(),
            headers: vec![tr("Plate").into(), tr("Nodes").into(), "mx".into(), "my".into(), "mxy".into(), "qx".into(), "qy".into()],
            rows: p
                .plates
                .iter()
                .zip(&r.plates)
                .map(|(q, v)| {
                    let mut nodes: Vec<&str> = q.nodes.iter().map(|&n| p.nodes[n].handle.as_str()).collect();
                    nodes.dedup();
                    let mut row = vec![q.handle.clone(), nodes.join(" ")];
                    row.extend(v.iter().map(|&x| f(x)));
                    row
                })
                .collect(),
            note: Some(tf("Local axes of each element: x along its side from its 1st to its 2nd node. Moments ({0}·{1}/{1}) positive with the bottom in tension.", &[&fu, &lu])),
        });
    }
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn html_table(o: &mut String, t: &Table) {
    let _ = write!(o, "<h3>{}</h3>", esc(&t.title));
    if t.rows.is_empty() {
        let _ = write!(o, "<p class=note>{}</p>", tr("None."));
        return;
    }
    o.push_str("<table><thead><tr>");
    for h in &t.headers {
        let _ = write!(o, "<th>{}</th>", esc(h));
    }
    o.push_str("</tr></thead><tbody>");
    for r in &t.rows {
        o.push_str("<tr>");
        for (i, c) in r.iter().enumerate() {
            let class = if i == 0 { "" } else if c.parse::<f64>().is_ok() || c.ends_with('⚠') { " class=n" } else { "" };
            let warn = if c.ends_with('⚠') { " style=\"color:#b00\"" } else { "" };
            let _ = write!(o, "<td{class}{warn}>{}</td>", esc(c));
        }
        o.push_str("</tr>");
    }
    o.push_str("</tbody></table>");
    if let Some(n) = &t.note {
        let _ = write!(o, "<p class=note>{}</p>", esc(n));
    }
}

/// The whole report as a self-contained HTML page.
pub fn html(inp: &Input) -> String {
    let m = inp.model;
    let (lu, fu) = units(m);
    let mut o = String::new();
    o.push_str(
        "<!doctype html><html><head><meta charset=utf-8><title>estru3D report</title><style>\
body{font-family:system-ui,sans-serif;font-size:12px;margin:24px;color:#111}\
h1{font-size:20px;margin:0 0 4px}h2{font-size:16px;margin:28px 0 6px;border-bottom:2px solid #333;page-break-before:auto}\
h3{font-size:13px;margin:16px 0 4px}table{border-collapse:collapse;margin:2px 0}\
th,td{border:1px solid #bbb;padding:2px 6px}th{background:#eee;font-weight:600}td.n{text-align:right;font-variant-numeric:tabular-nums}\
.note{color:#555;font-size:11px;margin:2px 0}.head td{border:none;padding:1px 12px 1px 0}\
@media print{h2.state{page-break-before:always}body{margin:0}}</style></head><body>",
    );
    let _ = write!(o, "<h1>{}</h1><table class=head>", tr("estru3D — calculation report"));
    let rows = [
        (tr("File"), inp.file.clone().unwrap_or_else(|| tr("(not saved)").into())),
        (tr("Description"), m.description.clone()),
        (tr("Structure"), kind_name(inp.prep.kind).into()),
        (tr("Units"), tf("length {0}, force {1} ({2})", &[&lu, &fu, &format!("{} {} {}", m.units.length, m.units.force, m.units.angle)])),
        (tr("Nodes / bars"), format!("{} / {}", m.nodes.len(), m.bars.len())),
        (tr("Calculation"), inp.mode.clone()),
    ];
    for (k, v) in rows {
        let _ = write!(o, "<tr><td><b>{}</b></td><td>{}</td></tr>", esc(k), esc(&v));
    }
    o.push_str("</table>");

    let _ = write!(o, "<h2>{}</h2>", tr("Model"));
    for t in model_tables(inp) {
        html_table(&mut o, &t);
    }
    if !inp.design.is_empty() {
        let _ = write!(o, "<h2>{}</h2>", tr("Design (CIRSOC 201)"));
        for t in &inp.design {
            html_table(&mut o, t);
        }
    }
    for r in &inp.results {
        let _ = write!(o, "<h2 class=state>{}</h2>", esc(&tf("Results — load state {0}", &[&state_name(m, r.state)])));
        for t in result_tables(inp, r) {
            html_table(&mut o, &t);
        }
    }
    let _ = write!(o, "<p class=note>{}</p></body></html>", tr("Generated by estru3D (Rust port). Bar end forces and section forces in the local axes of each bar."));
    o
}

/// A standalone HTML page with some tables (e.g. a comparison).
pub fn tables_html(title: &str, file: Option<String>, tables: &[Table]) -> String {
    let mut o = String::new();
    o.push_str(
        "<!doctype html><html><head><meta charset=utf-8><title>estru3D</title><style>\
body{font-family:system-ui,sans-serif;font-size:12px;margin:24px;color:#111}\
h1{font-size:20px;margin:0 0 4px}h3{font-size:13px;margin:16px 0 4px}table{border-collapse:collapse;margin:2px 0}\
th,td{border:1px solid #bbb;padding:2px 6px}th{background:#eee;font-weight:600}td.n{text-align:right;font-variant-numeric:tabular-nums}\
.note{color:#555;font-size:11px;margin:2px 0}</style></head><body>",
    );
    let _ = write!(o, "<h1>{}</h1>", esc(title));
    if let Some(f) = file {
        let _ = write!(o, "<p class=note>{}</p>", esc(&f));
    }
    for t in tables {
        html_table(&mut o, t);
    }
    o.push_str("</body></html>");
    o
}

/// Every table as CSV: (file name, contents). Comma separated, '.' decimal.
pub fn csv(inp: &Input) -> Vec<(String, String)> {
    let mut tables = model_tables(inp);
    tables.extend(inp.design.iter().cloned());
    for r in &inp.results {
        tables.extend(result_tables(inp, r));
    }
    tables
        .into_iter()
        .map(|t| {
            let line = |cells: &[String]| cells.iter().map(|c| if c.contains([',', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.trim_end_matches("  ⚠").to_string() }).collect::<Vec<_>>().join(",");
            let mut s = line(&t.headers);
            s.push('\n');
            for r in &t.rows {
                s.push_str(&line(r));
                s.push('\n');
            }
            (format!("{}.csv", t.id), s)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use e3d_core::ce5;

    fn example(name: &str) -> (Model, MaterialLibrary) {
        let lib = MaterialLibrary::builtin();
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Examples").join(name);
        (ce5::read_file(&p, &lib).unwrap().model, lib)
    }

    #[test]
    fn report_has_tables_and_equilibrium() {
        let (m, lib) = example("Puente sobre autopista.ce5");
        let opts = e3d_solver::Options::default();
        let p = e3d_solver::prepare(&m, &lib, &opts).unwrap();
        let rs: Vec<StateResult> = p.loaded_states().into_iter().map(|s| e3d_solver::solve(&p, s, &opts).unwrap()).collect();
        let inp = Input { model: &m, lib: &lib, prep: &p, results: rs.iter().collect(), file: Some("x.ce5".into()), mode: "fixed".into(), design: Vec::new() };
        e3d_i18n::set(e3d_i18n::Lang::Es);
        let es = html(&inp);
        assert!(es.contains("Desplazamientos") && es.contains("Reacciones") && es.contains("Equilibrio"));
        e3d_i18n::set(e3d_i18n::Lang::En);
        let h = html(&inp);
        assert!(h.contains("Displacements") && h.contains("Reactions") && h.contains("Equilibrium"));
        // fixed mode: no equilibrium warning
        assert!(!h.contains('⚠'), "equilibrium flagged");
        // the reactions shown in the drawing
        assert!(h.contains("130.58"));
        let files = csv(&inp);
        assert!(files.iter().any(|(n, _)| n == "s1_reactions.csv"));
    }
}
