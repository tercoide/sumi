//! `sumi info <project>`: what a project holds.
//! `sumi convert <in> <out>`: reads any project file and writes it by the out file's extension
//! (.designer-proj, .designer-projz, or a .designer-projx with the texture maps and mesh files it uses, found next to
//! the input and in the libraries of `SUMI_CONFIG` or ~/.config/sumi-designer/config.json).

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["info", f] => info(Path::new(f)),
        ["convert", a, b] => convert(Path::new(a), Path::new(b)),
        _ => {
            eprintln!("use: sumi info <project> | sumi convert <in> <out>");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn info(path: &Path) -> sumi_file::Result<()> {
    let t = std::time::Instant::now();
    let (p, info) = sumi_file::load(path)?;
    println!(
        "{}: {:?}, format {:?}, version {}{}",
        path.display(),
        info.kind,
        p.format,
        info.version,
        if info.is_newer() {
            " (newer than this program)"
        } else {
            ""
        }
    );
    println!("read in {:.2} s", t.elapsed().as_secs_f64());
    println!(
        "levels {}, floors {}, sections {}, materials {}, wall types {}, rooms {}, textures {}, assets {}, scenes {}",
        p.levels.len(), p.floors.len(), p.sections.len(), p.materials.len(), p.wall_types.len(), p.rooms.len(),
        p.textures.len(), p.assets.len(), p.scenes.len()
    );
    for m in &p.models {
        let mut count: BTreeMap<&str, usize> = BTreeMap::new();
        for e in &m.entities {
            *count.entry(e.entity.as_str()).or_default() += 1;
        }
        println!(
            "Model {:?}{}: {} entities",
            m.name,
            if m.is_auxiliar { " (auxiliary)" } else { "" },
            m.entities.len()
        );
        for (g, n) in count {
            println!("  {g:<14} {n}");
        }
    }
    Ok(())
}

fn convert(a: &Path, b: &Path) -> sumi_file::Result<()> {
    let (p, _) = sumi_file::load(a)?;
    if sumi_file::Kind::of(b) == sumi_file::Kind::Pack {
        let config = std::env::var_os("SUMI_CONFIG")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config/sumi-designer/config.json"))
            })
            .unwrap_or_default();
        let places = sumi_file::pack::Places::from_config(&config);
        let files: Vec<_> = sumi_file::pack::files(&p, a.parent(), &places).into_iter().collect();
        sumi_file::io::save_pack(b, &p, &files)?;
    } else {
        sumi_file::save(b, &p)?;
    }
    println!("{} -> {}", a.display(), b.display());
    Ok(())
}
