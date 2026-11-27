//! `e3d` – headless estru3D tool.
//!
//!   e3d info      <file>              summary + load warnings
//!   e3d roundtrip <file> <out>        read and save again (v6), like Gambas "Save"
//!   e3d dump      <file>              interpreted model (diff against Gambas Comparar.DumpModel)
//!   e3d calc      <file>              results (diff against Gambas Comparar.DumpResults)
//!
//! Options:
//!   --materials <lib>        materiales.estru3d-lib (default: copy in Librerias/)
//!   --state <n>              calc: only this load state (default: every loaded state 1..20)
//!   --solver band|gauss      calc: "4-Banda" (default) or "1-Gauss"
//!   --gambas-compat          reproduce the Gambas program, bugs included (reader and
//!                            solver). Default: fixed behaviour, see `e3d fixes`
//!   --no-sections            calc: omit SECT records
//!
//!   e3d fixes                list the Gambas bugs corrected in the default mode

use e3d_core::{ce5, MaterialLibrary, Model};
use e3d_solver::{Options, SolverKind};
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "usage: e3d <info|roundtrip|dump|calc> <file> [out]\n  \
         [--materials <lib>] [--state <n>] [--solver band|gauss] [--gambas-compat] [--no-sections]\n       e3d fixes"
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
    let compat = take_flag(&mut args, "--gambas-compat");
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
        "calc" => {
            let mut opts = if compat { Options::gambas() } else { Options::default() };
            match solver.as_deref() {
                None | Some("band") => {}
                Some("gauss") => opts.solver = SolverKind::Gauss,
                _ => return usage(),
            }
            if compat && loaded.model.units != e3d_core::Units::default() {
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
            for s in states {
                match e3d_solver::solve(&prep, s, &opts) {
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
        for c in b.loads.iter().filter(|c| c.state <= 10) {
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
