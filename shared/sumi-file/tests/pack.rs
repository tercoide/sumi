//! Un paquete lleva los mismos archivos que Gambas pone en él (`target/gambas-check/base.designer-projx`, el proyecto base
//! guardado como paquete por Gambas), y se abre de nuevo con ellos.

use std::io::Read;
use std::path::{Path, PathBuf};

fn entries(p: &Path) -> Vec<String> {
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(p).unwrap()));
    let mut v: Vec<String> = ar
        .entries()
        .unwrap()
        .map(|e| {
            let mut e = e.unwrap();
            let mut sink = Vec::new();
            e.read_to_end(&mut sink).unwrap();
            e.path().unwrap().to_string_lossy().replace('\\', "/")
        })
        .filter(|n| n.contains('/'))
        .collect();
    v.sort();
    v
}

#[test]
fn package_files_as_gambas() {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
    let base = home.join(".config/sumi-designer/base/base.designer-proj");
    let gambas = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/base.designer-projx");
    if !base.exists() || !gambas.exists() {
        return;
    }
    let places = sumi_file::pack::Places::from_config(&home.join(".config/sumi-designer/config.json"));
    let (p, _) = sumi_file::load(&base).unwrap();
    let files: Vec<(String, PathBuf)> = sumi_file::pack::files(&p, base.parent(), &places).into_iter().collect();
    let out = std::env::temp_dir().join(format!("sumi-pack-test-{}.designer-projx", std::process::id()));
    sumi_file::io::save_pack(&out, &p, &files).unwrap();
    let ours = entries(&out);
    assert_eq!(ours, entries(&gambas));
    // y se abre: el proyecto y sus mapas en la carpeta de trabajo
    let dir = std::env::temp_dir().join(format!("sumi-pack-test-{}", std::process::id()));
    let inner = sumi_file::io::unpack(&out, &dir).unwrap();
    let (q, _) = sumi_file::load(&inner).unwrap();
    assert_eq!(q.entity_count(), p.entity_count());
    for f in &ours {
        assert!(dir.join(f).is_file(), "{f}");
    }
    // sólo los archivos que escribió esta prueba
    for f in &ours {
        let _ = std::fs::remove_file(dir.join(f));
    }
    let _ = std::fs::remove_file(&inner);
    let _ = std::fs::remove_file(&out);
}
