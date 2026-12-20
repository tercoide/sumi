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

use dims_core::{bridge, joints, CodeSet};
use dims_i18n::{t as tl, tr};
use e3d_core::MaterialLibrary;
use e3d_solver::Options;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: dims codes | code <id> | (a .dims-proj can be given where a model <file> is) | dxf <file> -o out.dxf | joints <file> [--grade g] [--e mm] [--fc MPa] [--no-moment] | rebar <file> [--code id|file.json] | columns <file> [--fc MPa] | rules <file> beams|slabs|columns [--item N] | levels <file> [--floors all|auto|3.05,6.10,..] | schedule <file> [--by-storey] [--floors ...] [-o marks.csv] | revise <file.dims-proj> [-m comment] | history <file.dims-proj> | project <model> -o file.dims-proj [--code id] [--grade g] [--e mm] [--fc MPa] [--no-moment] | tab <Vu kN> [--web mm] [--grade A325] [--e mm] [--code id]");
    ExitCode::from(2)
}

fn take_opt(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    let v = args.get(i + 1).cloned()?;
    args.drain(i..i + 2);
    Some(v)
}

/// The project given as the file of the command, if any: its code set and options are the defaults.
static PROJECT: std::sync::OnceLock<dims_core::project::Project> = std::sync::OnceLock::new();

/// `--floors all|auto|3.05,6.10,...` (metres).
fn floors_of(arg: &str) -> Result<dims_core::analysis::Floors, String> {
    use dims_core::analysis::Floors;
    match arg.to_lowercase().as_str() {
        "all" => Ok(Floors::All),
        "auto" => Ok(Floors::Auto),
        list => list.split(',').map(|v| v.trim().parse::<f64>().map(|m| m * 1000.0).map_err(|_| tr!("--floors: '{}' is not a number of metres", v))).collect::<Result<Vec<_>, _>>().map(Floors::List),
    }
}

fn base() -> dims_core::analysis::Settings {
    PROJECT.get().map(|p| p.settings.clone()).unwrap_or_default()
}

fn code_of(arg: Option<String>) -> Result<CodeSet, String> {
    if arg.is_none() {
        if let Some(p) = PROJECT.get() {
            return p.code();
        }
    }
    let a = arg.unwrap_or_else(|| "ar".into());
    if Path::new(&a).is_file() {
        return CodeSet::from_json(&std::fs::read_to_string(&a).map_err(|e| format!("{a}: {e}"))?).map_err(|e| format!("{a}: {e}"));
    }
    CodeSet::by_id(&a).ok_or_else(|| format!("no code set '{a}' (see `dims codes`)"))
}

fn load(file: &str) -> Result<(e3d_core::Model, MaterialLibrary), String> {
    dims_core::analysis::open(&PathBuf::from(file)).map(|o| {
        print_lines(dims_core::check::lines(&o.model));
        (o.model, o.lib)
    })
}

fn print_header(c: &CodeSet) {
    print_lines(dims_core::report::header(c));
    println!();
}

fn print_notes(a: &dims_core::analysis::Analysis) {
    for n in &a.notes {
        println!("! {n}");
    }
    print_lines(a.skipped.clone());
}

fn print_lines(v: Vec<String>) {
    for l in v {
        println!("{l}");
    }
}

fn print_joints(j: &dims_core::steel::Joints) {
    for t in &j.tabs {
        for l in dims_core::report::tab_lines(t) {
            println!("{l}");
        }
    }
    for b in &j.bases {
        for l in dims_core::report::base_lines(b) {
            println!("{l}");
        }
    }
    for n in &j.notes {
        println!("! {n}");
    }
}

fn main() -> ExitCode {
    dims_i18n::init_from_env();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let code = take_opt(&mut args, "--code");
    let web = take_opt(&mut args, "--web");
    let grade = take_opt(&mut args, "--grade");
    let ecc = take_opt(&mut args, "--e");
    let fc = take_opt(&mut args, "--fc");
    let out = take_opt(&mut args, "-o");
    let comment = take_opt(&mut args, "-m");
    let floors = take_opt(&mut args, "--floors");
    let by_storey = match args.iter().position(|a| a == "--by-storey") {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    };
    let no_moment = match args.iter().position(|a| a == "--no-moment") {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    };
    let Some(cmd) = args.first().cloned() else { return usage() };
    if let Some(f) = args.get(1).filter(|f| dims_core::project::is_project_path(Path::new(f))) {
        match dims_core::project::Project::load(Path::new(f)) {
            Ok(p) => {
                let _ = PROJECT.set(p);
            }
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        }
    }
    match cmd.as_str() {
        "rules" => {
            // the dimensioning rules of every item of a type as a form: dims rules <file> beams|slabs|columns [--item N]
            let (Some(file), Some(kind)) = (args.get(1), args.get(2)) else { return usage() };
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
            let mut st = base();
            st.do_joints = false;
            let a = dims_core::analysis::analyze(&model, &lib, &c, &st);
            print_notes(&a);
            let forms: Vec<dims_core::rules::Form> = match kind.as_str() {
                "beams" => a.beams.iter().map(|b| dims_core::rules::beam(&c, &a.cases, b)).collect(),
                "slabs" => a.slabs.iter().map(|s| dims_core::rules::slab(&c, s)).collect(),
                "columns" => a.columns.iter().map(|k| dims_core::rules::column(&c, k)).collect(),
                _ => return usage(),
            };
            let item = take_opt(&mut args, "--item").and_then(|v| v.parse::<usize>().ok());
            print_header(&c);
            for (i, f) in forms.iter().enumerate().filter(|(i, _)| item.is_none_or(|n| n == *i + 1)) {
                println!("== {} {} ==", i + 1, f.title);
                for r in &f.rules {
                    let mark = match r.verdict {
                        dims_core::rules::Verdict::Ok => "ok  ",
                        dims_core::rules::Verdict::Near => "near",
                        dims_core::rules::Verdict::Fail => "FAIL",
                        dims_core::rules::Verdict::Info => "info",
                    };
                    println!("[{mark}] {} — {}\n        {}\n        {}", r.clause, r.title, r.formula, r.values);
                }
                println!();
            }
        }
        "levels" => {
            let Some(file) = args.get(1) else { return usage() };
            let c = match code_of(code) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            print_header(&c);
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut st = base();
            st.do_joints = false;
            st.do_columns = true;
            if let Some(f) = &floors {
                match floors_of(f) {
                    Ok(f) => st.floors = f,
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            let a = dims_core::analysis::analyze(&model, &lib, &c, &st);
            print_notes(&a);
            println!("{:>5} {:>9} {:>7} {:>7} {:>9}  {}", tl("level"), "y (m)", tl("beams"), tl("slabs"), tl("columns"), tl("storey"));
            for (k, l) in a.levels.iter().enumerate() {
                println!("{:>5} {:>9.2} {:>7} {:>7} {:>9}  {}", k, l.y / 1000.0, l.beams, l.slabs, l.columns, if l.floor { "*" } else { "" });
            }
        }
        "revise" | "history" => {
            let Some(file) = args.get(1).filter(|f| dims_core::project::is_project_path(Path::new(f))) else {
                eprintln!("{}", tl("revisions are kept in a .dims-proj: make one with `dims project <model> -o file.dims-proj`"));
                return ExitCode::FAILURE;
            };
            let path = Path::new(file);
            let mut p = match dims_core::project::Project::load(path) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            if let Ok(c) = p.code() {
                print_header(&c);
            }
            if cmd == "revise" {
                match dims_core::revision::record(&mut p, path, comment.as_deref().unwrap_or("")) {
                    Ok(Some(r)) => match p.save(path) {
                        Ok(()) => println!("{}", tr!("revision {} recorded: {} items, {} kg of steel, {} not dimensioned", r.number, r.items.len(), format!("{:.1}", r.steel_kg), r.not_dimensioned)),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::FAILURE;
                        }
                    },
                    Ok(None) => println!("{}", tl("nothing changed since the last revision: not recorded")),
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            if p.revisions.is_empty() {
                println!("{}", tl("no revisions yet: `dims revise <file.dims-proj> -m \"comment\"` records one"));
            }
            print_lines(dims_core::revision::lines(&p.revisions));
        }
        "project" => {
            let (Some(model), Some(path)) = (args.get(1), out.as_ref()) else { return usage() };
            let c = match code_of(code) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            print_header(&c);
            let mut st = base();
            if let Some(g) = grade {
                st.steel.grade = g;
            }
            if let Some(e) = ecc.and_then(|v| v.parse().ok()) {
                st.steel.e = e;
            }
            if let Some(f) = fc.and_then(|v| v.parse().ok()) {
                st.steel.pedestal_fc = f;
                st.columns.fc_default = f;
            }
            if no_moment {
                st.steel.moment = false;
            }
            if let Some(f) = &floors {
                match floors_of(f) {
                    Ok(f) => st.floors = f,
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            if let Err(e) = dims_core::analysis::load(Path::new(model)) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            let p = dims_core::project::Project::new(Path::new(path), Path::new(model), &c, &st);
            if let Err(e) = p.save(Path::new(path)) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            println!("{}", tr!("{}: model {}, code set {}", path, p.model, c.id));
        }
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
            print_header(&c);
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
            print_lines(dims_core::check::skipped_lines(&design, &details, &bridge::detail_slabs(&c, &design, &model)));
            if details.is_empty() {
                println!("{}", tr!("no rectangular beam spans in {}", file));
            }
            for d in &details {
                print_lines(dims_core::report::beam_lines(d));
            }
            for s in bridge::detail_slabs(&c, &design, &model) {
                print_lines(dims_core::report::slab_lines(&s));
            }
            if let Ok(cols) = dims_core::columns::design(&model, &lib, &c, &base().columns) {
                for d in &cols.columns {
                    print_lines(dims_core::report::column_lines(d));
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
            print_header(&c);
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut st = base();
            st.do_joints = false; // joints are not in the schedule
            if let Some(f) = &floors {
                match floors_of(f) {
                    Ok(f) => st.floors = f,
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            let a = dims_core::analysis::analyze(&model, &lib, &c, &st);
            print_notes(&a);
            let s = a.schedule;
            if let Some(path) = &out {
                if let Err(e) = std::fs::write(path, s.csv()) {
                    eprintln!("{path}: {e}");
                    return ExitCode::FAILURE;
                }
                println!("{}", tr!("{}: {} marks, {} lines", path, s.marks.len(), s.lines.len()));
            } else if !by_storey {
                println!("{:>5} {:>10} {:>5} {:>8} {:>6} {:>9} {:>9}", tl("mark"), tl("shape"), "Ø", tl("length"), tl("n"), tl("total m"), "kg");
                for k in &s.marks {
                    println!("{:>5} {:>10} {:>5.0} {:>8.0} {:>6} {:>9.1} {:>9.1}", k.mark, k.shape.name(), k.db, k.length, k.n, k.n as f64 * k.length / 1000.0, k.weight());
                }
            }
            if by_storey {
                for st in s.storeys() {
                    println!("\n== {} — {:.0} kg ==", s.storey_name(st), s.storey_weight(st));
                    println!("{:>5} {:>10} {:>5} {:>8} {:>6} {:>9} {:>9}", tl("mark"), tl("shape"), "Ø", tl("length"), tl("n"), tl("total m"), "kg");
                    for (k, n) in s.storey_rows(st) {
                        println!("{:>5} {:>10} {:>5.0} {:>8.0} {:>6} {:>9.1} {:>9.1}", k.mark, k.shape.name(), k.db, k.length, n, n as f64 * k.length / 1000.0, n as f64 * k.length / 1000.0 * dims_core::schedule::Mark::kg_per_m(k.db));
                    }
                    for (d, l, w) in s.storey_by_diameter(st) {
                        println!("  Ø{d:<4} {l:>9.1} m {w:>9.1} kg");
                    }
                }
            }
            println!("\n{}", tl("by diameter:"));
            for (d, l, w) in s.by_diameter() {
                println!("  Ø{d:<4} {l:>9.1} m {w:>9.1} kg");
            }
            println!("  {} {:>19.1} kg", tl("total"), s.total_weight());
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
            print_header(&c);
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let st = e3d_design::Settings { fy: c.fy, cover_beam: c.cover_beam + 10.0 + 8.0, ..Default::default() };
            let (beams, slabs) = match e3d_design::run(&model, &lib, &Options::default(), &st) {
                Ok(d) => {
                    let (b, sl) = (bridge::detail_beams(&c, &d, &model), bridge::detail_slabs(&c, &d, &model));
                    print_lines(dims_core::check::skipped_lines(&d, &b, &sl));
                    (b, sl)
                }
                Err(e) => {
                    eprintln!("{}", tr!("reinforced concrete design: {}", e));
                    (vec![], vec![])
                }
            };
            let columns = dims_core::columns::design(&model, &lib, &c, &base().columns).map(|c| c.columns).unwrap_or_default();
            let mut o = base().steel;
            if no_moment {
                o.moment = false;
            }
            let joints = dims_core::steel::design(&model, &lib, &c, &o).ok();
            let sheet = dims_core::draw::sheet(&c, &beams, &slabs, &columns, joints.as_ref());
            if let Err(e) = std::fs::write(&out, sheet.finish()) {
                eprintln!("{out}: {e}");
                return ExitCode::FAILURE;
            }
            println!(
                "{}",
                tr!("{}: {} entities, {} beam spans, {} slabs, {} columns, {} joints, {} bases", out, sheet.entity_count(), beams.len(), slabs.len(), columns.len(), joints.as_ref().map_or(0, |j| j.tabs.len()), joints.as_ref().map_or(0, |j| j.bases.len()))
            );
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
            print_header(&c);
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut o = base().columns;
            if let Some(f) = fc.and_then(|v| v.parse().ok()) {
                o.fc_default = f;
            }
            match dims_core::columns::design(&model, &lib, &c, &o) {
                Ok(cols) => {
                    for d in &cols.columns {
                        print_lines(dims_core::report::column_lines(d));
                    }
                    for n in &cols.notes {
                        println!("! {n}");
                    }
                    if cols.columns.is_empty() && cols.notes.is_empty() {
                        println!("{}", tl("no rectangular concrete columns"));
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
            print_header(&c);
            let (model, lib) = match load(file) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut o = base().steel;
            if no_moment {
                o.moment = false;
            }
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
            print_header(&c);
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

