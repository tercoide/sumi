//! `.struc3d-proj` against the `.ce5` samples (phase 1 of docs/FORMAT-struc3d-proj.md): every sample is
//! saved as a project, read back, and must give the same model and the same results as the `.ce5`,
//! using the project's own materials (not the library).

use e3d_core::project::{self, Project};
use e3d_core::{ce5, MaterialLibrary};
use e3d_solver::{prepare, solve_all, Options};
use std::path::PathBuf;

fn samples() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Examples");
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("ce5" | "estru3d-struct")))
        .collect();
    v.sort();
    assert!(!v.is_empty());
    v
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-12)
}

#[test]
fn every_sample_survives_the_project_format() {
    let lib = MaterialLibrary::builtin();
    for path in samples() {
        let name = path.display().to_string();
        let mut m = ce5::read_file(&path, &lib).unwrap_or_else(|e| panic!("{name}: {e}")).model;
        m.refresh_totals();
        let p = Project::from_model(m.clone(), &lib);

        // plain and gzip, through bytes
        let text = project::to_string(&p);
        let (q, info) = project::load_bytes(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(info.warnings.is_empty(), "{name}: {:?}", info.warnings);
        assert!(ce5::write(&m) == ce5::write(&q.model), "{name}: the model changed");
        assert_eq!(project::to_string(&q), text, "{name}: not stable");

        // the project's materials alone are enough
        let plib = q.library();
        for b in &q.model.bars {
            assert!(plib.has_exact(&b.material) || b.material.is_empty(), "{name}: bar {} material {:?} not in the file", b.handle, b.material);
        }

        // same results (or the same error) with the library and with the project's materials
        let opts = Options::default();
        let (a, b) = (prepare(&m, &lib, &opts), prepare(&q.model, &plib, &opts));
        match (a, b) {
            (Ok(pa), Ok(pb)) => {
                let states = pa.loaded_states();
                assert_eq!(states, pb.loaded_states(), "{name}");
                let (ra, rb) = (solve_all(&pa, &states, &opts), solve_all(&pb, &states, &opts));
                for ((s, x), y) in states.iter().zip(ra).zip(rb) {
                    match (x, y) {
                        (Ok(x), Ok(y)) => {
                            for (dx, dy) in x.displacements.iter().zip(&y.displacements) {
                                for k in 0..6 {
                                    assert!(close(dx[k], dy[k]), "{name} state {s}: displacement {} != {}", dx[k], dy[k]);
                                }
                            }
                        }
                        (Err(x), Err(y)) => assert_eq!(x.to_string(), y.to_string(), "{name}"),
                        _ => panic!("{name} state {s}: one solved, the other did not"),
                    }
                }
            }
            (Err(x), Err(y)) => assert_eq!(x.to_string(), y.to_string(), "{name}"),
            _ => panic!("{name}: prepare differs"),
        }
    }
}

#[test]
fn gzip_file_of_every_sample() {
    let lib = MaterialLibrary::builtin();
    let dir = std::env::temp_dir().join(format!("e3d-proj-all-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (n, path) in samples().into_iter().enumerate() {
        let mut m = ce5::read_file(&path, &lib).unwrap().model;
        m.refresh_totals();
        let out = dir.join(format!("{n}.struc3d-projz"));
        project::save(&out, &Project::from_model(m.clone(), &lib)).unwrap();
        let (q, info) = project::load(&out).unwrap();
        assert!(info.gzip);
        assert!(ce5::write(&m) == ce5::write(&q.model), "{}", path.display());
    }
    std::fs::remove_dir_all(&dir).ok();
}
