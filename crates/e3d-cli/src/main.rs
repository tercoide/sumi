//! `e3d` – headless estru3D tool.
//!
//!   e3d info      <file>              summary + load warnings
//!   e3d roundtrip <file> <out>        read and save again (v6), like Gambas "Save"
//!   e3d dump      <file>              interpreted model (diff against Gambas Comparar.DumpModel)
//!   e3d calc      <file>              results (diff against Gambas Comparar.DumpResults)
//!   e3d report    <file> [-o out.html] [--csv dir]
//!                                     HTML report (model + results of every loaded state)
//!   e3d export    <file> -o out.stl|out.obj|out.glb
//!                                     solid model of the structure
//!
//! Options:
//!   --materials <lib>        materiales.estru3d-lib (default: copy in Librerias/)
//!   --state <n>              calc: only this load state (default: every loaded state 1..20)
//!   --solver band|gauss      calc: "4-Banda" (default) or "1-Gauss"
//!   --gambas-compat          reproduce the Gambas program, bugs included (reader and
//!                            solver). Default: fixed behaviour, see `e3d fixes`
//!   --compat-solver          calc: Gambas solver (bugs included) with the fixed reader,
//!                            e.g. to compare v5 files with the 2024 program, whose
//!                            reader worked but whose solver has the same bugs
//!   --no-renumber            calc: keep the file's node order (no Cuthill–McKee)
//!   --no-sections            calc: omit SECT records
//!
//!   e3d fixes                list the Gambas bugs corrected in the default mode

use e3d_core::{ce5, MaterialLibrary, Model};
use e3d_solver::{Options, SolverKind};
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "usage: e3d <info|roundtrip|dump|calc|report|export> <file> [out]\n  \
         [--materials <lib>] [--state <n>] [--solver band|gauss] [--gambas-compat] [--compat-solver] [--no-sections]\n       e3d fixes"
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

    let loaded = match ce5::read_file_with(&PathBuf::from(file), &lib, mode) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{file}: {e}");
            return ExitCode::FAILURE;
        }
    };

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
            if let Err(e) = ce5::write_file(&PathBuf::from(out), &loaded.model) {
                eprintln!("{out}: {e}");
                return ExitCode::FAILURE;
            }
        }
        "dump" => print!("{}", dump(&loaded.model, &lib)),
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
            let mode = if compat { "Gambas-compatible (bugs included)" } else if compat_solver { "fixed reader, Gambas solver" } else { "fixed (known Gambas bugs corrected, see `e3d fixes`)" };
            let inp = e3d_report::Input { model: &loaded.model, lib: &lib, prep: &prep, results: results.iter().collect(), file: Some(file.clone()), mode: mode.into() };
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
        "calc" => {
            let mut opts = if compat_solver { Options::gambas() } else { Options::default() };
            if no_renumber {
                opts.renumber = false;
            }
            match solver.as_deref() {
                None | Some("band") => {}
                Some("gauss") => opts.solver = SolverKind::Gauss,
                _ => return usage(),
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
        _ => return usage(),
    }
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
