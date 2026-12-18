//! `dims` – sumi-dims from the command line.
//!
//!   dims codes                          the country code sets
//!   dims code <id>                      one code set as JSON (to make your own)
//!   dims rebar <file> [--code ar|<file.json>]
//!                                       rebar of every beam span of a sumi-struct3d project (.struc3d-proj, .ce5)
//!   dims joints <file> [--grade A325] [--e mm] [--fc MPa] [--no-moment] [--code ar]
//!                                       shear tab at each steel beam end and base plate at each column on a support
//!   dims dxf <file> -o out.dxf [--no-moment] [--code ar]
//!                                       beams' rebar and the joints, drawn 1:1 in mm, for sumi-2d or any CAD
//!   dims tab <Vu kN> [--web mm] [--grade A325] [--e mm] [--code ar]
//!                                       single-plate shear connection for an end reaction

use dims_core::{bridge, joints, rebar::BeamDetail, CodeSet};
use e3d_core::{ce5, MaterialLibrary};
use e3d_solver::Options;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: dims codes | code <id> | dxf <file> -o out.dxf | joints <file> [--grade g] [--e mm] [--fc MPa] [--no-moment] | rebar <file> [--code id|file.json] | columns <file> [--fc MPa] | schedule <file> [-o marks.csv] | tab <Vu kN> [--web mm] [--grade A325] [--e mm] [--code id]");
    ExitCode::from(2)
}

fn take_opt(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    let v = args.get(i + 1).cloned()?;
    args.drain(i..i + 2);
    Some(v)
}

fn code_of(arg: Option<String>) -> Result<CodeSet, String> {
    let a = arg.unwrap_or_else(|| "ar".into());
    if Path::new(&a).is_file() {
        return CodeSet::from_json(&std::fs::read_to_string(&a).map_err(|e| format!("{a}: {e}"))?).map_err(|e| format!("{a}: {e}"));
    }
    CodeSet::by_id(&a).ok_or_else(|| format!("no code set '{a}' (see `dims codes`)"))
}

fn bars(b: &Option<dims_core::rebar::Bars>) -> String {
    b.as_ref().map(|x| x.label()).filter(|s| !s.is_empty()).unwrap_or_else(|| "-".into())
}

fn print_column(d: &dims_core::columns::ColumnDetail) {
    let n = d.bars.len();
    println!(
        "{} ({}-{}): {:.0} x {:.0} mm, f'c {:.0}, lu {:.0} mm: {n} Ø{:.0} ({:.0} mm², {:.2} %), ties Ø{:.0} c/{:.0}{}",
        d.bar, d.nodes.0, d.nodes.1, d.dy, d.dz, d.fc, d.lu, d.db, d.ast, 100.0 * d.rho, d.ties.db, d.ties.s,
        if d.ties.cross_y + d.ties.cross_z > 0 { format!(" + {} cross-tie(s) in y, {} in z", d.ties.cross_y, d.ties.cross_z) } else { String::new() }
    );
    println!(
        "  Pu {:.0} kN, Mz {:.1} / My {:.1} kN·m magnified (δ {:.2} / {:.2}{}), demand/capacity {:.2} ({})",
        d.pu / 1e3, d.mz / 1e6, d.my / 1e6, d.delta_z, d.delta_y, if d.slender { ", slender" } else { "" }, d.ratio, d.combo
    );
    println!("  lap: compression {:.0} mm, tension (class B) {:.0} mm", d.lap_compression, d.lap_tension);
    for n in &d.notes {
        println!("  ! {n}");
    }
}

fn print_slab(s: &dims_core::rebar::SlabDetail) {
    let lab = |b: &Option<dims_core::rebar::SlabBars>| b.map(|b| b.label()).unwrap_or_else(|| "-".into());
    println!("{}: slab {:.0} x {:.0} mm, h {:.0} mm, f'c {:.0}", s.name, s.x.span, s.z.span, s.h, s.fc);
    for (n, d) in [("x", &s.x), ("z", &s.z)] {
        println!(
            "  {n}: bottom {}; top {} past the face {:.0} mm / {} {:.0} mm; Vu/phiVc {:.2}",
            lab(&d.bottom), lab(&d.top_i), d.ext_i, lab(&d.top_f), d.ext_f, d.shear_ratio
        );
    }
    println!("  top bars: ld {:.0} mm, with a hook {:.0} mm", s.ld_top, s.ldh);
    for n in &s.notes {
        println!("  ! {n}");
    }
}

fn print_beam(d: &BeamDetail) {
    println!("{} span {}: {:.0} x {:.0}, L {:.0} mm", d.beam, d.span, d.b, d.h, d.length);
    println!("  bottom {}  (anchor {:.0} mm into each support)", bars(&d.bottom), d.bottom_anchor);
    println!("  top start {} (past the face {:.0} mm)   top end {} (past the face {:.0} mm)", bars(&d.top_i), d.top_len_i, bars(&d.top_f), d.top_len_f);
    println!(
        "  stirrups: start {} for {:.0} mm, middle {}, end {} for {:.0} mm",
        d.stirrup_i.label(),
        d.zone_i,
        d.stirrup_mid.label(),
        d.stirrup_f.label(),
        d.zone_f
    );
    for n in &d.notes {
        println!("  ! {n}");
    }
}

fn load(file: &str) -> Result<(e3d_core::Model, MaterialLibrary), String> {
    let path = PathBuf::from(file);
    let mut lib = MaterialLibrary::builtin();
    if e3d_core::staad::is_staad_path(&path) {
        let l = e3d_core::staad::read_file(&path, &mut lib).map_err(|e| format!("{file}: {e}"))?;
        Ok((l.model, lib))
    } else if e3d_core::project::is_project_path(&path) {
        let (p, _) = e3d_core::project::load(&path).map_err(|e| format!("{file}: {e}"))?;
        let lib = p.library();
        Ok((p.model, lib))
    } else {
        let l = ce5::read_file_with(&path, &lib, ce5::ReadMode::Fixed).map_err(|e| format!("{file}: {e}"))?;
        Ok((l.model, lib))
    }
}

fn print_joints(j: &dims_core::steel::Joints) {
    for t in &j.tabs {
        println!(
            "{} {} (node {}, {}) to {}: Vu {:.1} kN, Nu {:.1} kN [{}]",
            t.beam, t.end, t.node, t.profile, t.supports.join("+"), t.demand.vu / 1e3, t.demand.nu / 1e3, t.demand.combo
        );
        match (&t.result, &t.moment) {
            (Some(Ok(s)), _) => println!(
                "  shear tab: {} x M{} {}, pitch {:.0}, edge {:.0}; plate {:.0} x {:.0} x {:.0} mm; fillet {:.0} mm both sides; governs: {} {:.2}",
                s.n, s.d, s.grade, s.pitch, s.edge, s.plate_t, s.plate_h, s.plate_w, s.weld_leg, s.governing().0, s.governing().1
            ),
            (_, Some(Ok(p))) => {
                println!(
                    "  moment end plate {}: {} x M{} {} ({} in tension, {} in shear); plate {:.0} x {:.0} x {:.0} mm, gauge {:.0}, bolt lines {:.0} mm from the flange{}; Ff {:.0} kN",
                    p.kind.label(), p.bolts(), p.d, p.grade, p.kind_tension(), p.shear_bolts, p.plate_t, p.plate_w, p.plate_h, p.gauge, p.pf,
                    if p.kind == dims_core::joints::Plate::Stiffened8 { format!(", rows {:.0} apart", p.pitch) } else { String::new() },
                    p.ff / 1e3
                );
                if let Some(s) = &p.stiffener {
                    println!("  stiffener: triangular {:.0} mm thick, {:.0} high x {:.0} long, on the tension flange", s.t, s.h, s.l);
                }
                println!(
                    "  welds: flange {}, web fillet {:.0} mm; governs: {} {:.2}",
                    p.flange_weld.map(|l| format!("fillet {l:.0} mm both faces")).unwrap_or_else(|| "full penetration".into()),
                    p.web_weld,
                    p.governing().0,
                    p.governing().1
                );
                for (n, r) in p.column_checks.iter().filter(|x| x.1 > 1.0) {
                    println!("  column: {n} {r:.2}");
                }
                if let Some(f) = &p.column_fix {
                    if let Some((t, w)) = f.continuity {
                        println!("  column fix: continuity plates {t:.0} mm x {w:.0} mm wide, a pair at each beam flange");
                    }
                    if let Some(d) = f.doubler {
                        println!("  column fix: web doubler plate(s) {d:.0} mm thick in total");
                    }
                }
                for n in &p.notes {
                    println!("  ! {n}");
                }
            }
            (Some(Err(e)), _) | (_, Some(Err(e))) => println!("  ! {e}"),
            _ => {}
        }
        for n in &t.notes {
            println!("  ! {n}");
        }
    }
    for b in &j.bases {
        println!(
            "base of {} at node {} ({}): Pu {:.1} kN, min {:.1} kN, Vu {:.1} kN [{}]",
            b.column, b.node, b.profile, b.demand.nu / 1e3, b.p_min / 1e3, b.demand.vu / 1e3, b.demand.combo
        );
        match &b.result {
            Ok(p) => {
                println!("  plate {:.0} x {:.0} x {:.0} mm; φPp {:.0} kN; friction {:.1} kN", p.n, p.b, p.t, p.phi_pp / 1e3, p.friction / 1e3);
                for n in &p.notes {
                    println!("  ! {n}");
                }
            }
            Err(e) => println!("  ! {e}"),
        }
        for n in &b.notes {
            println!("  ! {n}");
        }
    }
    for n in &j.notes {
        println!("! {n}");
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let code = take_opt(&mut args, "--code");
    let web = take_opt(&mut args, "--web");
    let grade = take_opt(&mut args, "--grade");
    let ecc = take_opt(&mut args, "--e");
    let fc = take_opt(&mut args, "--fc");
    let out = take_opt(&mut args, "-o");
    let no_moment = match args.iter().position(|a| a == "--no-moment") {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    };
    let Some(cmd) = args.first().cloned() else { return usage() };
    match cmd.as_str() {
        "codes" => {
            for c in CodeSet::builtin() {
                println!("{:<4} {} — {}", c.id, c.country, c.name);
            }
        }
        "code" => match args.get(1).and_then(|i| CodeSet::by_id(i)) {
            Some(c) => println!("{}", c.to_json()),
            None => return usage(),
        },
        "rebar" => {
            let Some(file) = args.get(1) else { return usage() };
            let c = match code_of(code) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let st = e3d_design::Settings { fy: c.fy, cover_beam: c.cover_beam + 10.0 + 8.0, ..Default::default() };
            let design = match e3d_design::run(&model, &lib, &Options::default(), &st) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("{file}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            println!("{} — {}", c.country, c.name);
            let details = bridge::detail_beams(&c, &design, &model);
            if details.is_empty() {
                println!("no rectangular beam spans in {file}");
            }
            for d in &details {
                print_beam(d);
            }
            for s in bridge::detail_slabs(&c, &design, &model) {
                print_slab(&s);
            }
            if let Ok(cols) = dims_core::columns::design(&model, &lib, &c, &Default::default()) {
                for d in &cols.columns {
                    print_column(d);
                }
            }
        }
        "schedule" => {
            let Some(file) = args.get(1) else { return usage() };
            let c = match code_of(code) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let st = e3d_design::Settings { fy: c.fy, cover_beam: c.cover_beam + 10.0 + 8.0, ..Default::default() };
            let (beams, slabs) = match e3d_design::run(&model, &lib, &Options::default(), &st) {
                Ok(d) => (bridge::detail_beams(&c, &d, &model), bridge::detail_slabs(&c, &d, &model)),
                Err(_) => (vec![], vec![]),
            };
            let columns = dims_core::columns::design(&model, &lib, &c, &Default::default()).map(|c| c.columns).unwrap_or_default();
            let s = dims_core::schedule::build(&c, &beams, &slabs, &columns);
            if let Some(path) = &out {
                if let Err(e) = std::fs::write(path, s.csv()) {
                    eprintln!("{path}: {e}");
                    return ExitCode::FAILURE;
                }
                println!("{path}: {} marks, {} lines", s.marks.len(), s.lines.len());
            } else {
                println!("{:>4} {:>10} {:>5} {:>8} {:>6} {:>9} {:>9}", "mark", "shape", "Ø", "length", "n", "total m", "kg");
                for k in &s.marks {
                    println!("{:>4} {:>10} {:>5.0} {:>8.0} {:>6} {:>9.1} {:>9.1}", k.mark, k.shape.name(), k.db, k.length, k.n, k.n as f64 * k.length / 1000.0, k.weight());
                }
            }
            println!("\nby diameter:");
            for (d, l, w) in s.by_diameter() {
                println!("  Ø{d:<4} {l:>9.1} m {w:>9.1} kg");
            }
            println!("  total {:>19.1} kg", s.total_weight());
        }
        "dxf" => {
            let Some(file) = args.get(1) else { return usage() };
            let Some(out) = out else { return usage() };
            let c = match code_of(code) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let st = e3d_design::Settings { fy: c.fy, cover_beam: c.cover_beam + 10.0 + 8.0, ..Default::default() };
            let (beams, slabs) = match e3d_design::run(&model, &lib, &Options::default(), &st) {
                Ok(d) => (bridge::detail_beams(&c, &d, &model), bridge::detail_slabs(&c, &d, &model)),
                Err(_) => (vec![], vec![]),
            };
            let columns = dims_core::columns::design(&model, &lib, &c, &Default::default()).map(|c| c.columns).unwrap_or_default();
            let mut o = dims_core::steel::Options2::default();
            o.moment = !no_moment;
            let joints = dims_core::steel::design(&model, &lib, &c, &o).ok();
            let sheet = dims_core::draw::sheet(&c, &beams, &slabs, &columns, joints.as_ref());
            if let Err(e) = std::fs::write(&out, sheet.finish()) {
                eprintln!("{out}: {e}");
                return ExitCode::FAILURE;
            }
            println!("{out}: {} entities, {} beam spans, {} slabs, {} columns, {} joints, {} bases", sheet.entity_count(), beams.len(), slabs.len(), columns.len(), joints.as_ref().map_or(0, |j| j.tabs.len()), joints.as_ref().map_or(0, |j| j.bases.len()));
        }
        "columns" => {
            let Some(file) = args.get(1) else { return usage() };
            let c = match code_of(code) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut o = dims_core::columns::Options3::default();
            if let Some(f) = fc.and_then(|v| v.parse().ok()) {
                o.fc_default = f;
            }
            match dims_core::columns::design(&model, &lib, &c, &o) {
                Ok(cols) => {
                    for d in &cols.columns {
                        print_column(d);
                    }
                    for n in &cols.notes {
                        println!("! {n}");
                    }
                    if cols.columns.is_empty() && cols.notes.is_empty() {
                        println!("no rectangular concrete columns");
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        "joints" => {
            let Some(file) = args.get(1) else { return usage() };
            let c = match code_of(code) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut o = dims_core::steel::Options2::default();
            o.moment = !no_moment;
            if let Some(g) = grade {
                o.grade = g;
            }
            if let Some(e) = ecc.and_then(|v| v.parse().ok()) {
                o.e = e;
            }
            if let Some(f) = fc.and_then(|v| v.parse().ok()) {
                o.pedestal_fc = f;
            }
            println!("{} — {}", c.country, c.name);
            match dims_core::steel::design(&model, &lib, &c, &o) {
                Ok(j) => print_joints(&j),
                Err(e) => {
                    eprintln!("{file}: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        "tab" => {
            let Some(vu) = args.get(1).and_then(|v| v.parse::<f64>().ok()) else { return usage() };
            let c = match code_of(code) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let t_web = web.and_then(|w| w.parse().ok()).unwrap_or(8.0);
            let e = ecc.and_then(|w| w.parse().ok()).unwrap_or(50.0);
            let h_beam = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(300.0);
            let inp = joints::TabInput { vu: vu * 1000.0, nu: 0.0, t_web, h_beam, e };
            match joints::shear_tab(&c, &inp, grade.as_deref().unwrap_or("A325")) {
                Ok(t) => {
                    println!(
                        "{} x M{} {}, pitch {:.0}, edge {:.0}; plate {:.0} x {:.0} mm; fillet {:.0} mm both sides (governing ratio {:.2})",
                        t.n, t.d, t.grade, t.pitch, t.edge, t.plate_t, t.plate_h, t.weld_leg, t.governing().1
                    );
                    println!("  bolt: demand {:.1} kN of {:.1} kN", t.bolt_demand / 1000.0, t.bolt_capacity / 1000.0);
                    for n in &t.notes {
                        println!("  ! {n}");
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        _ => return usage(),
    }
    ExitCode::SUCCESS
}
