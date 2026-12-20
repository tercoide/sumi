//! dims-audit <model> [--code ar] [--floors ...] [-o report.txt]: runs sumi-dims on the model and audits what it produced.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |name: &str| -> Option<String> {
        let i = args.iter().position(|a| a == name)?;
        args.remove(i);
        (i < args.len()).then(|| args.remove(i))
    };
    let code = take("--code").unwrap_or_else(|| "ar".into());
    let out = take("-o");
    let Some(file) = args.first() else {
        eprintln!("usage: dims-audit <model or .dims-proj> [--code ar] [-o report.txt]\nexit status: 0 coherent, 1 failures, 2 error");
        return ExitCode::from(2);
    };
    let Some(c) = dims_core::code::CodeSet::by_id(&code) else {
        eprintln!("no code set '{code}'");
        return ExitCode::from(2);
    };
    let path = std::path::PathBuf::from(file);
    let (model, lib, c, settings) = if dims_core::project::is_project_path(&path) {
        match dims_core::project::Project::load(&path) {
            Ok(p) => {
                let cs = p.code().unwrap_or(c);
                match dims_core::analysis::open(&p.model_path(&path)) {
                    Ok(o) => (o.model, o.lib, cs, p.settings.clone()),
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::from(2);
                    }
                }
            }
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        }
    } else {
        match dims_core::analysis::open(&path) {
            Ok(o) => (o.model, o.lib, c, Default::default()),
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        }
    };
    let mut st: dims_core::analysis::Settings = settings;
    st.do_joints = false;
    let a = dims_core::analysis::analyze(&model, &lib, &c, &st);
    let r = dims_audit::audit(&a, &c);
    let text = r.text();
    match out {
        Some(p) => {
            if let Err(e) = std::fs::write(&p, &text) {
                eprintln!("{p}: {e}");
                return ExitCode::from(2);
            }
            println!("{}", text.lines().take(r.header.len() + 2).collect::<Vec<_>>().join("\n"));
        }
        None => print!("{text}"),
    }
    if r.count(dims_audit::Severity::Fail) > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
