//! `sumi info <project>`: lo que tiene un proyecto.
//! `sumi convert <in> <out>`: lee cualquier archivo de proyecto y lo escribe según la extensión del archivo de salida
//! (.designer-proj, .designer-projz, o un .designer-projx con los mapas de textura y archivos de malla que usa, que se
//! buscan junto a la entrada y en las bibliotecas de `SUMI_CONFIG` o ~/.config/sumi-designer/config.json).
//! `sumi import-ifc <in.ifc> <out>`: un archivo IFC (IFC4.3, IFC4, IFC2x3) como proyecto, y lo que entró.
//! `sumi export-ifc <project> <out.ifc> [--ifc4x3]`: un proyecto como archivo IFC4 (IFC4.3 con `--ifc4x3`).

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

// El punto de entrada: elige la orden por el primer argumento y devuelve un código de salida distinto de cero si falla.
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
        ["import-ifc", a, b] => import_ifc(Path::new(a), Path::new(b)),
        ["export-ifc", a, b] => export_ifc(Path::new(a), Path::new(b), sumi_ifc::export::Schema::Ifc4),
        ["export-ifc", a, b, "--ifc4x3"] => export_ifc(Path::new(a), Path::new(b), sumi_ifc::export::Schema::Ifc4x3),
        _ => {
            eprintln!("use: sumi info <project> | sumi convert <in> <out> | sumi import-ifc <in.ifc> <out> | sumi export-ifc <project> <out.ifc> [--ifc4x3]");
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

// `info`: muestra qué tiene el proyecto (conteos por tipo de entidad y recursos).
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

// `import-ifc`: lee un IFC y escribe el proyecto, informando lo que entró.
fn import_ifc(a: &Path, b: &Path) -> sumi_file::Result<()> {
    let t = std::time::Instant::now();
    let bytes = std::fs::read(a)?;
    let (p, report) = sumi_ifc::import(&bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    sumi_file::save(b, &p)?;
    for l in report.lines() {
        println!("{l}");
    }
    println!("{} -> {} in {:.2} s", a.display(), b.display(), t.elapsed().as_secs_f64());
    Ok(())
}

// `export-ifc`: escribe el proyecto como IFC4 (o IFC4.3 con `--ifc4x3`).
fn export_ifc(a: &Path, b: &Path, schema: sumi_ifc::export::Schema) -> sumi_file::Result<()> {
    let t = std::time::Instant::now();
    let (p, _) = sumi_file::load(a)?;
    let name = b.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (text, x) = sumi_ifc::export::export(&p, &name, schema);
    std::fs::write(b, text)?;
    println!(
        "{} storeys, {} walls with {} openings, {} slabs, {} columns and beams, {} spaces, {} others",
        x.storeys, x.walls, x.openings, x.slabs, x.members, x.spaces, x.others
    );
    println!("{} -> {} in {:.2} s", a.display(), b.display(), t.elapsed().as_secs_f64());
    Ok(())
}

// `convert`: lee cualquier proyecto y lo escribe según la extensión de salida.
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
