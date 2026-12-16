//! `e3d` – headless estru3D tool.
//!
//!   e3d info      <file>              summary + load warnings
//!   e3d roundtrip <file> <out>        read and save again (v6), like Gambas "Save"; <out> .struc3d-proj / -projz
//!                                     writes the new project format (also from .ce5 and .std)
//!   e3d dump      <file>              interpreted model (diff against Gambas Comparar.DumpModel)
//!   e3d calc      <file>              results (diff against Gambas Comparar.DumpResults)
//!   e3d report    <file> [-o out.html] [--csv dir]
//!                                     HTML report (model + results of every loaded state)
//!   e3d export    <file> -o out.stl|out.obj|out.glb
//!                                     solid model of the structure
//!
//! Options:
//!   --materials <lib>        materiales.estru3d-lib (default: built-in copy of data/)
//!   --state <n>              calc: only this load state (default: every loaded state 1..20)
//!   --solver band|gauss      calc: "4-Banda" (default) or "1-Gauss"
//!   --gambas-compat          reproduce the Gambas program, bugs included (reader and
//!                            solver). Default: fixed behaviour, see `e3d fixes`
//!   --compat-solver          calc: Gambas solver (bugs included) with the fixed reader,
//!                            e.g. to compare v5 files with the 2024 program, whose
//!                            reader worked but whose solver has the same bugs
//!   --no-renumber            calc: keep the file's node order (no Cuthill–McKee)
//!   --no-sections            calc: omit SECT records
//!   --file-units L,F         STAAD .std: units of the file's numbers (e.g. METER,KN), default what it declares
//!   --work-units l,f         STAAD .std: units of the model (metr|cent|inch|feet, kilo|tons|pndf|knwt)
//!
//!   e3d fixes                list the Gambas bugs corrected in the default mode

use e3d_core::{ce5, MaterialLibrary, Model};
use e3d_solver::{Options, SolverKind};
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "usage: e3d <info|roundtrip|dump|loads|check|calc|design|fem|solvers|report|export> <file> [out]\n  \
         [--materials <lib>] [--state <n>] [--solver band|gauss|sparse|pcg] [--original] [--max-gauss n] [--slabs archivo|hambly|mef] [--gambas-compat] [--compat-solver] [--no-sections]\n       e3d fixes"
    );
    ExitCode::from(2)
}

/// Removes `--name value` from args and returns the value.
fn take_opt(args: &mut Vec<String>, name: &str) -> Result<Option<String>, ()> {
    match args.iter().position(|a| a == name) {
        None => Ok(None),
        Some(i) => {
            let v = args.get(i + 1).cloned().ok_or(())?;
            args.drain(i..i + 2);
            Ok(Some(v))
        }
    }
}

fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    match args.iter().position(|a| a == name) {
        None => false,
        Some(i) => {
            args.remove(i);
            true
        }
    }
}

fn main() -> ExitCode {
    e3d_i18n::init_from_env();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let (Ok(mats), Ok(state), Ok(solver)) =
        (take_opt(&mut args, "--materials"), take_opt(&mut args, "--state"), take_opt(&mut args, "--solver"))
    else {
        return usage();
    };
    let no_sections = take_flag(&mut args, "--no-sections");
    let (Ok(report_out), Ok(csv_dir)) = (take_opt(&mut args, "-o"), take_opt(&mut args, "--csv")) else {
        return usage();
    };
    let compat = take_flag(&mut args, "--gambas-compat");
    let compat_solver = compat || take_flag(&mut args, "--compat-solver");
    let no_renumber = take_flag(&mut args, "--no-renumber");
    let with_original = take_flag(&mut args, "--original");
    let Ok(max_gauss) = take_opt(&mut args, "--max-gauss") else { return usage() };
    let Ok(slabs) = take_opt(&mut args, "--slabs") else { return usage() };
    // STAAD import: --file-units METER,KN (the file's numbers) and --work-units metr,knwt (the model's)
    let (Ok(file_units), Ok(work_units)) = (take_opt(&mut args, "--file-units"), take_opt(&mut args, "--work-units")) else { return usage() };
    if args.first().map(String::as_str) == Some("fixes") {
        println!("Gambas behaviours corrected unless --gambas-compat is given:");
        println!("  R1  reader: bar sections resolved after the whole file (name, key, first); every v5 bar got \"unitaria\"");
        println!("  R2  reader: old v6 shapes with a handle column are read correctly");
        for (id, d) in e3d_solver::FIXES {
            println!("  {id}  solver: {d}");
        }
        return ExitCode::SUCCESS;
    }
    let mode = if compat { ce5::ReadMode::GambasCompat } else { ce5::ReadMode::Fixed };

    let lib = match mats {
        None => MaterialLibrary::builtin(),
        Some(p) => match MaterialLibrary::load(&PathBuf::from(&p)) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("{p}: {e}");
                return ExitCode::FAILURE;
            }
        },
    };
    let (Some(cmd), Some(file)) = (args.first(), args.get(1)) else { return usage() };

    let path = PathBuf::from(file);
    let mut lib = lib;
    let mut input_project: Option<e3d_core::project::Project> = None;
    let loaded = if e3d_core::staad::is_staad_path(&path) {
        // STAAD input: imported in m / kN; the materials it needs join the library
        let mut o = e3d_core::staad::ImportOptions::default();
        if let Some(f) = &file_units {
            let (l, fo) = f.split_once(',').unwrap_or((f, "KN"));
            o.file_units = Some((l.to_uppercase(), fo.to_uppercase()));
        }
        if let Some(w) = &work_units {
            let (l, fo) = w.split_once(',').unwrap_or((w, "knwt"));
            o.work.length = l.into();
            o.work.force = fo.into();
        }
        e3d_core::staad::read_file_with(&path, &mut lib, &o).map_err(|e| e.to_string())
    } else if e3d_core::project::is_project_path(&path) {
        // a project brings its own materials
        e3d_core::project::load(&path).map_err(|e| e.to_string()).map(|(p, info)| {
            lib = p.library();
            let warnings = info.warnings.iter().map(|w| ce5::Warning { line: 0, message: w.clone() }).collect();
            let model = p.model.clone();
            input_project = Some(p);
            ce5::Loaded { model, warnings }
        })
    } else {
        ce5::read_file_with(&path, &lib, mode).map_err(|e| e.to_string())
    };
    let mut loaded = match loaded {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{file}: {e}");
            return ExitCode::FAILURE;
        }
    };
    // slab model for calc / report / design / solvers (the file is not changed)
    if let Some(s) = &slabs {
        let Some(kind) = e3d_core::fem::SlabModel::parse(s) else { return usage() };
        let (m, rep) = loaded.model.with_slab_model(kind);
        loaded.model = m;
        if kind == e3d_core::fem::SlabModel::Fem {
            let (p, t, mv, dr): (usize, usize, usize, usize) = rep.iter().fold((0, 0, 0, 0), |a, r| (a.0 + r.plates, a.1 + r.triangles, a.2 + r.loads_moved, a.3 + r.loads_dropped));
            eprintln!("slabs as finite elements: {p} plates ({t} triangles), {mv} slab bar loads put on the plates, {dr} not movable (temperature)");
        } else {
            eprintln!("slab model: {}", kind.name());
        }
    }

    match cmd.as_str() {
        "info" => {
            let m = &loaded.model;
            println!("file:        {file}");
            println!("format:      {:?}", m.version);
            println!("description: {}", m.description);
            println!("type:        {}", m.structure_type);
            println!("units:       {} {} {}", m.units.length, m.units.force, m.units.angle);
            println!("nodes:       {}", m.nodes.len());
            println!("bars:        {}", m.bars.len());
            println!("supports:    {}", m.count_supports());
            println!("sections:    {} (including \"unitaria\")", m.sections.len());
            println!("node loads:  {}", m.count_node_loads());
            println!("bar loads:   {}", m.count_bar_loads());
            println!("slabs/walls/beams/columns: {}/{}/{}/{}", m.slabs.len(), m.walls.len(), m.beams.len(), m.columns.len());
            for (i, s) in m.slabs.iter().enumerate().take(30) {
                let area = m.slab_area(s).map_or("?".to_string(), |a| format!("{a:.3}"));
                println!("  slab #{} '{}' corners {:?} d {} g {} p {} lightening {} area {area}", i + 1, s.name, s.nodes, s.d, s.g, s.p, s.lightening);
            }
            println!("warnings:    {}", loaded.warnings.len());
            for w in loaded.warnings.iter().take(20) {
                println!("  {w}");
            }
            if loaded.warnings.len() > 20 {
                println!("  ... {} more", loaded.warnings.len() - 20);
            }
        }
        "roundtrip" => {
            let Some(out) = args.get(2) else { return usage() };
            let out_path = PathBuf::from(out);
            let written = if e3d_core::project::is_project_path(&out_path) {
                // .struc3d-proj(z): the project's own materials, kept fields and all
                let mut p = input_project.take().unwrap_or_else(|| e3d_core::project::Project::from_model(loaded.model.clone(), &lib));
                p.model = loaded.model.clone();
                e3d_core::project::save(&out_path, &p).map_err(|e| e.to_string())
            } else {
                ce5::write_file(&out_path, &loaded.model).map_err(|e| e.to_string())
            };
            if let Err(e) = written {
                eprintln!("{out}: {e}");
                return ExitCode::FAILURE;
            }
        }
        "dump" => print!("{}", dump(&loaded.model, &lib)),
        "loads" => {
            // e3d loads <file> [-o out.ce5]: GenerarPesoPropio(1) + GenerarSobrecargas (2, 3)
            let mut m = loaded.model.clone();
            let f = e3d_core::units::UnitFactors::from_units(&m.units);
            let sw = m.generate_self_weight(&lib, &f, e3d_core::loads::STATE_SELF_WEIGHT, compat);
            let [d, l] = m.generate_slab_loads(e3d_core::loads::STATE_DEAD, e3d_core::loads::STATE_LIVE, compat);
            let force = &m.units.force;
            for (what, r) in [("self-weight", &sw), ("slab dead load g", &d), ("slab live load p", &l)] {
                print!("state {} {what:<17} removed {:>6}  added {:>6}  total {:>14.3} {force}", r.state, r.removed, r.added, r.total);
                match r.expected {
                    Some(e) if e != 0.0 => println!("  (g x area {:.3}, {:+.3}%)", e, 100.0 * (r.total - e) / e),
                    _ => println!(),
                }
                for w in &r.warnings {
                    println!("    ! {w}");
                }
            }
            if let Some(out) = &report_out {
                if let Err(e) = ce5::write_file(&PathBuf::from(out), &m) {
                    eprintln!("{out}: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        "export" => {
            let Some(out) = report_out.clone() else {
                eprintln!("export needs -o <file.stl|file.obj|file.glb>");
                return ExitCode::from(2);
            };
            let mesh = e3d_mesh::build(&loaded.model);
            let path = PathBuf::from(&out);
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let r = match ext.as_str() {
                "stl" => std::fs::write(&path, e3d_mesh::stl(&mesh)),
                "glb" => std::fs::write(&path, e3d_mesh::glb(&mesh)),
                "obj" => {
                    let mtl = path.with_extension("mtl");
                    let name = mtl.file_name().unwrap().to_string_lossy().into_owned();
                    let (o, m) = e3d_mesh::obj(&mesh, &name);
                    std::fs::write(&path, o).and_then(|_| std::fs::write(&mtl, m))
                }
                _ => {
                    eprintln!("unknown format '{ext}': use .stl, .obj or .glb");
                    return ExitCode::from(2);
                }
            };
            if let Err(e) = r {
                eprintln!("{out}: {e}");
                return ExitCode::FAILURE;
            }
            eprintln!("{out}: {} elements, {} triangles", mesh.groups.len(), mesh.triangle_count());
        }
        "report" => {
            let opts = if compat_solver { Options::gambas() } else { Options::default() };
            let prep = match e3d_solver::prepare(&loaded.model, &lib, &opts) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{file}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let states = match &state {
                Some(s) => vec![s.parse::<i32>().unwrap_or(1)],
                None => prep.loaded_states(),
            };
            let mut results = Vec::new();
            for (s, res) in states.iter().zip(e3d_solver::solve_all(&prep, &states, &opts)) {
                match res {
                    Ok(r) => results.push(r),
                    Err(e) => eprintln!("{file}: state {s}: {e}"),
                }
            }
            let mode = if compat {
                e3d_i18n::t("Gambas-compatible (bugs included)")
            } else if compat_solver {
                e3d_i18n::t("fixed reader, Gambas solver")
            } else {
                e3d_i18n::t("fixed (known Gambas bugs corrected)")
            };
            let design = if compat_solver {
                Vec::new()
            } else {
                match e3d_design::run(&loaded.model, &lib, &opts, &e3d_design::Settings::default()) {
                    Ok(d) => e3d_design::tables(&d, &loaded.model),
                    Err(e) => {
                        eprintln!("{file}: design: {e}");
                        Vec::new()
                    }
                }
            };
            let inp = e3d_report::Input { model: &loaded.model, lib: &lib, prep: &prep, results: results.iter().collect(), file: Some(file.clone()), mode: mode.into(), design };
            let out = report_out.clone().unwrap_or_else(|| format!("{}.html", file.trim_end_matches(".ce5")));
            if let Err(e) = std::fs::write(&out, e3d_report::html(&inp)) {
                eprintln!("{out}: {e}");
                return ExitCode::FAILURE;
            }
            eprintln!("report written to {out}");
            if let Some(dir) = &csv_dir {
                let _ = std::fs::create_dir_all(dir);
                for (name, content) in e3d_report::csv(&inp) {
                    if let Err(e) = std::fs::write(PathBuf::from(dir).join(&name), content) {
                        eprintln!("{dir}/{name}: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                eprintln!("CSV tables written to {dir}/");
            }
        }
        "check" => {
            // the calculation told step by step (what the program's Calculation window shows)
            let opts = Options::default();
            let mut log = e3d_solver::diag::precheck(&loaded.model, &lib, &opts);
            if !log.has_errors() {
                if let Ok(p) = e3d_solver::prepare(&loaded.model, &lib, &opts) {
                    let states = p.loaded_states();
                    let t0 = std::time::Instant::now();
                    let results: Vec<_> = states.iter().zip(e3d_solver::solve_all(&p, &states, &opts)).map(|(s, r)| (*s, r.map_err(|e| e.to_string()))).collect();
                    let list: Vec<_> = results.iter().map(|(s, r)| (*s, r.as_ref().map_err(|e| e.as_str()))).collect();
                    e3d_solver::diag::postcheck(&mut log, &loaded.model, &p, &list, t0.elapsed().as_secs_f64());
                }
            }
            for st in &log.steps {
                let icon = match st.level {
                    e3d_solver::diag::Level::Ok => "ok  ",
                    e3d_solver::diag::Level::Info => "info",
                    e3d_solver::diag::Level::Warn => "WARN",
                    e3d_solver::diag::Level::Error => "FAIL",
                };
                println!("[{icon}] {}", st.title);
                for l in &st.lines {
                    println!("       {l}");
                }
            }
            if log.has_errors() {
                return ExitCode::FAILURE;
            }
        }
        "calc" => {
            let mut opts = if compat_solver { Options::gambas() } else { Options::default() };
            if no_renumber {
                opts.renumber = false;
            }
            match solver.as_deref().map(SolverKind::parse) {
                None => {}
                Some(Some(k)) => opts.solver = k,
                Some(None) => return usage(),
            }
            if compat_solver && loaded.model.units != e3d_core::Units::default() {
                eprintln!(
                    "note: file units are {}/{}; as a freshly started Gambas, E/G are scaled for metr/kilo",
                    loaded.model.units.length, loaded.model.units.force
                );
            }
            let prep = match e3d_solver::prepare(&loaded.model, &lib, &opts) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{file}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            for w in &prep.warnings {
                eprintln!("warning: {w}");
            }
            let states = match state {
                Some(s) => match s.parse::<i32>() {
                    Ok(s) => vec![s],
                    Err(_) => return usage(),
                },
                None => prep.loaded_states(),
            };
            let mut out = String::new();
            let t0 = std::time::Instant::now();
            let all = e3d_solver::solve_all(&prep, &states, &opts);
            eprintln!("solved {} load states in {:.2} s", states.len(), t0.elapsed().as_secs_f64());
            for (s, res) in states.iter().copied().zip(all) {
                match res {
                    Ok(r) => {
                        if r.dropped_terms > 0 {
                            eprintln!(
                                "warning: state {s}: {} stiffness terms fell outside the band (width {}) and were dropped (Gambas behaviour)",
                                r.dropped_terms, r.bandwidth
                            );
                        }
                        results(&mut out, &loaded.model, &r, !no_sections);
                    }
                    Err(e) => {
                        eprintln!("{file}: state {s}: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            print!("{out}");
        }
        "design" => {
            // beam and slab design to CIRSOC 201, as text tables
            let t0 = std::time::Instant::now();
            let d = match e3d_design::run(&loaded.model, &lib, &Options::default(), &e3d_design::Settings::default()) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("{file}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            eprintln!("{} combinations, {} beam spans, {} slabs in {:.2} s", d.combos.len(), d.beams.len(), d.slabs.len(), t0.elapsed().as_secs_f64());
            for t in e3d_design::tables(&d, &loaded.model) {
                println!("\n== {}", t.title);
                println!("{}", t.headers.join(" | "));
                for r in &t.rows {
                    println!("{}", r.join(" | "));
                }
                if let Some(n) = &t.note {
                    println!("({n})");
                }
            }
        }
        "fem" => {
            // slabs as grillage against slabs as shell elements
            let c = match e3d_design::compare::compare(&loaded.model, &lib, &Options::default()) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{file}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            for t in e3d_design::compare::tables(&c) {
                println!("\n== {}", t.title);
                println!("{}", t.headers.join(" | "));
                for r in &t.rows {
                    println!("{}", r.join(" | "));
                }
                if let Some(n) = &t.note {
                    println!("({n})");
                }
            }
        }
        "solvers" => {
            let max_gauss: usize = max_gauss.as_deref().and_then(|v| v.parse().ok()).unwrap_or(5000);
            return compare_solvers(&loaded.model, &lib, state.as_deref(), max_gauss, with_original, file);
        }
        _ => return usage(),
    }
    ExitCode::SUCCESS
}

/// `e3d solvers`: the same model through every solver; times, memory and
/// differences against the sparse LDLᵀ solution.
fn compare_solvers(m: &Model, lib: &MaterialLibrary, state: Option<&str>, max_gauss: usize, with_original: bool, file: &str) -> ExitCode {
    use std::time::Instant;
    let base = Options::default();
    let prep = match e3d_solver::prepare(m, lib, &base) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{file}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let states = match state.map(str::parse::<i32>) {
        Some(Ok(s)) => vec![s],
        Some(Err(_)) => return usage(),
        None => prep.loaded_states(),
    };
    let n = prep.nodes.len() * prep.gr;
    println!("{file}");
    println!("{} nodes, {} bars, {n} equations, load states {:?}", prep.nodes.len(), prep.bars.len(), states);
    let mut runs: Vec<(String, Options)> = vec![
        ("sparse LDL (min. degree)".into(), Options { solver: SolverKind::SparseLdl, ..base.clone() }),
        ("band (Cuthill-McKee)".into(), Options { solver: SolverKind::Band, ..base.clone() }),
    ];
    if with_original {
        runs.push(("band (file order, as Gambas)".into(), Options { solver: SolverKind::Band, renumber: false, ..base.clone() }));
    }
    runs.push(("PCG (block Jacobi)".into(), Options { solver: SolverKind::Pcg, ..base.clone() }));
    if n <= max_gauss {
        runs.push(("full Gauss".into(), Options { solver: SolverKind::Gauss, renumber: false, ..base.clone() }));
    }
    println!(
        "{:<30} {:>9} {:>9} {:>10} {:>11} {:>11} {:>11} {:>9}  notes",
        "solver", "factor s", "solve s", "memory MB", "max Δd rel", "max ΔN,Q,M", "reactions", "residual"
    );
    let mut reference: Option<Vec<e3d_solver::StateResult>> = None;
    for (name, opts) in runs {
        let t0 = Instant::now();
        let f = match e3d_solver::factorize(&prep, &opts) {
            Ok(f) => f,
            Err(e) => {
                println!("{name:<30} failed: {e}");
                continue;
            }
        };
        let tf = t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let res: Result<Vec<_>, _> = states.iter().map(|&s| e3d_solver::solve_factored(&prep, &f, s, &opts)).collect();
        let ts = t1.elapsed().as_secs_f64();
        let res = match res {
            Ok(r) => r,
            Err(e) => {
                println!("{name:<30} failed: {e}");
                continue;
            }
        };
        let mb = f.stored_terms as f64 * 8.0 / 1e6;
        let resid = e3d_solver::residuals(&prep, &res).map_or("?".into(), |v| format!("{:.1e}", v.iter().fold(0.0f64, |a, b| a.max(*b))));
        let mut notes = String::new();
        if f.dropped_terms > 0 {
            notes += &format!("{} terms outside the band dropped; ", f.dropped_terms);
        }
        if let Some(worst) = res.iter().filter_map(|r| r.cg).max_by_key(|c| c.iterations) {
            notes += &format!("{} iterations, residual {:.1e}{}", worst.iterations, worst.residual, if worst.converged { "" } else { " NOT CONVERGED" });
        }
        let (dd, df, dr) = match &reference {
            None => {
                notes += "reference";
                ("-".to_string(), "-".to_string(), "-".to_string())
            }
            Some(r0) => {
                let (mut dd, mut df, mut dr) = (0.0f64, 0.0f64, 0.0f64);
                for (a, b) in r0.iter().zip(&res) {
                    let scale = |v: &mut dyn Iterator<Item = f64>| v.fold(0.0f64, |m, x| m.max(x.abs())).max(1e-300);
                    // displacements and rotations separately scaled
                    for k in 0..6 {
                        let s = scale(&mut a.displacements.iter().map(|d| d[k]));
                        for (x, y) in a.displacements.iter().zip(&b.displacements) {
                            dd = dd.max((x[k] - y[k]).abs() / s);
                        }
                    }
                    let fa: Vec<f64> = a.end_forces.iter().flat_map(|e| e.ni.iter().chain(e.nf.iter()).copied()).collect();
                    let fb: Vec<f64> = b.end_forces.iter().flat_map(|e| e.ni.iter().chain(e.nf.iter()).copied()).collect();
                    let s = scale(&mut fa.iter().copied());
                    df = df.max(fa.iter().zip(&fb).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) / s);
                    let ra: Vec<f64> = a.reactions.iter().flat_map(|r| r.1).collect();
                    let rb: Vec<f64> = b.reactions.iter().flat_map(|r| r.1).collect();
                    let s = scale(&mut ra.iter().copied());
                    dr = dr.max(ra.iter().zip(&rb).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) / s);
                }
                (format!("{dd:.1e}"), format!("{df:.1e}"), format!("{dr:.1e}"))
            }
        };
        println!("{name:<30} {tf:>9.3} {ts:>9.3} {mb:>10.1} {dd:>11} {df:>11} {dr:>11} {resid:>9}  {notes}");
        if reference.is_none() {
            reference = Some(res);
        }
    }
    if n > max_gauss {
        println!("full Gauss skipped: {n} equations need {:.0} MB (--max-gauss {max_gauss})", (n * n) as f64 * 8.0 / 1e6);
    }
    println!("differences relative to the largest value of each kind in the reference; residual = max over states of ‖f − K·x‖/‖f‖ (free equations)");
    println!("solve s = all load states incl. section forces (full Gauss eliminates again for each state)");
    ExitCode::SUCCESS
}

fn push(o: &mut String, parts: Vec<String>) {
    o.push_str(&parts.join("\t"));
    o.push('\n');
}

/// Canonical, line-oriented dump of the *interpreted* model (resolved
/// materials/sections included). Twin of Gambas `Comparar.DumpModel`.
fn dump(m: &Model, lib: &MaterialLibrary) -> String {
    use ce5::fmt_float as f;
    let mut o = String::new();
    for n in &m.nodes {
        push(&mut o, vec!["NODE".into(), n.handle.clone(), f(n.x), f(n.y), f(n.z)]);
        if let Some(s) = n.support {
            push(&mut o, vec!["SUPP".into(), n.handle.clone(), s.rx.to_string(), s.ry.to_string(), s.rz.to_string(), s.rmx.to_string(), s.rmy.to_string(), s.rmz.to_string()]);
        }
        for c in &n.loads {
            push(&mut o, vec!["NLOAD".into(), n.handle.clone(), c.state.to_string(), f(c.fx), f(c.fy), f(c.fz), f(c.mx), f(c.my), f(c.mz)]);
        }
    }
    for b in &m.bars {
        let mat = lib.resolve(&b.material);
        let sec = m.section(b.section);
        push(
            &mut o,
            vec![
                "BAR".into(),
                b.handle.clone(),
                b.ni.clone(),
                b.nf.clone(),
                b.releases.to_string(),
                mat.name.clone(),
                sec.map(|s| s.name.clone()).unwrap_or_default(),
                sec.map(|s| f(s.area)).unwrap_or_default(),
                sec.map(|s| f(s.ip)).unwrap_or_default(),
                sec.map(|s| f(s.iy)).unwrap_or_default(),
                sec.map(|s| f(s.iz)).unwrap_or_default(),
            ],
        );
        // values as Gambas holds them (Single)
        for c in b.loads.iter().filter(|c| c.state <= 10).map(|c| c.as_gambas_single()) {
            push(&mut o, vec!["BLOAD".into(), b.handle.clone(), c.state.to_string(), c.kind.to_string(), f(c.px), f(c.py), f(c.pz), f(c.a), f(c.b), f(c.c)]);
        }
    }
    o
}

/// Results of one load state. Twin of Gambas `Comparar.DumpResults`.
/// Numbers use Rust's shortest round-trip format (17 significant digits at
/// most) so nothing is lost; compare.py compares them numerically.
fn results(o: &mut String, m: &Model, r: &e3d_solver::StateResult, sections: bool) {
    let s = r.state.to_string();
    let f = |v: &f64| format!("{v:e}");
    for (n, d) in m.nodes.iter().zip(&r.displacements) {
        let mut p = vec!["DISP".into(), s.clone(), n.handle.clone()];
        p.extend(d.iter().map(f));
        push(o, p);
    }
    for (a, re) in &r.reactions {
        let mut p = vec!["REAC".into(), s.clone(), m.nodes[*a].handle.clone()];
        p.extend(re.iter().map(f));
        push(o, p);
    }
    for (b, ef) in m.bars.iter().zip(&r.end_forces) {
        let mut p = vec!["ENDF".into(), s.clone(), b.handle.clone()];
        p.extend(ef.ni.iter().chain(&ef.nf).map(f));
        push(o, p);
    }
    if sections {
        for (b, sec) in m.bars.iter().zip(&r.sections) {
            for (k, vals) in sec.iter().enumerate() {
                let mut p = vec!["SECT".into(), s.clone(), b.handle.clone(), (k + 1).to_string()];
                p.extend(vals.iter().map(f));
                push(o, p);
            }
        }
    }
}
