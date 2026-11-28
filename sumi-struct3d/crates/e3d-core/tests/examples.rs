//! Loads every sample file shipped with the Gambas program (copied to `Examples/`) and checks that
//! write -> read reproduces the same model.

use e3d_core::{ce5, MaterialLibrary};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sample_files() -> Vec<PathBuf> {
    let root = repo_root();
    let mut files = Vec::new();
    for dir in [root.clone(), root.join("Examples")] {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
            if ext == "ce5" || ext == "estru3d-struct" {
                files.push(p);
            }
        }
    }
    files.sort();
    assert!(!files.is_empty(), "no sample files found");
    files
}

#[test]
fn all_samples_load_and_round_trip() {
    let lib = MaterialLibrary::builtin();
    for (path, mode) in sample_files().into_iter().flat_map(|p| [(p.clone(), ce5::ReadMode::Fixed), (p, ce5::ReadMode::GambasCompat)]) {
        let loaded = ce5::read_file_with(&path, &lib, mode).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let m1 = loaded.model;
        assert!(!m1.nodes.is_empty(), "{}: no nodes", path.display());

        let text = ce5::write(&m1);
        let m2 = ce5::read_with(&text, &lib, mode).unwrap().model;
        assert_same_model(&m1, &m2, &path.display().to_string());
    }
}

/// Write -> read is not an identity in Gambas either: the reloaded model
/// starts with its own "unitaria" section and appends every saved shape
/// (including the saved "unitaria"), so section indices shift by one. We
/// compare what each bar actually resolves to instead of indices.
fn assert_same_model(m1: &e3d_core::Model, m2: &e3d_core::Model, name: &str) {
    let strip = |m: &e3d_core::Model| {
        let mut m = m.clone();
        m.version = e3d_core::FormatVersion::V6;
        for b in &mut m.bars {
            // grabar drops bar loads with state > 10 (combinations),
            // e.g. state 100 in "tren de dos vigas".
            b.loads.retain(|c| c.state <= 10);
            b.section = None;
        }
        for v in &mut m.beams {
            v.section = None;
            v.section_text.clear();
        }
        for c in &mut m.columns {
            c.section = None;
            c.section_text.clear();
        }
        m.sections.clear();
        m
    };
    assert_eq!(strip(m1), strip(m2), "{name}: round trip differs");

    // saved shapes = every section of m1, appended after m2's own "unitaria"
    let props = |s: &e3d_core::Section| (s.name.clone(), s.kind.clone(), s.area, s.ip, s.iy, s.iz);
    let s1: Vec<_> = m1.sections.iter().map(props).collect();
    let s2: Vec<_> = m2.sections.iter().skip(1).map(props).collect();
    assert_eq!(s1, s2, "{name}: sections differ");

    for (b1, b2) in m1.bars.iter().zip(&m2.bars) {
        let p1 = m1.section(b1.section).map(props);
        let p2 = m2.section(b2.section).map(props);
        assert_eq!(p1, p2, "{name}: bar {} resolves to a different section", b1.handle);
    }
}

#[test]
fn tutorial_portico_contents() {
    let lib = MaterialLibrary::builtin();
    let m = ce5::read_file(&repo_root().join("Examples/tutorial 2 - portico simple.ce5"), &lib).unwrap().model;
    assert_eq!(m.description, "test de portico");
    assert_eq!(m.nodes.len(), 4);
    assert_eq!(m.bars.len(), 3);
    assert_eq!(m.count_supports(), 2);
    assert_eq!(m.count_node_loads(), 2);
    assert_eq!(m.count_bar_loads(), 1);
    assert_eq!(m.units.force, "tons");
    assert_eq!(m.bars[0].material, "Hard_Wood"); // "3" resolved by handle
    assert_eq!(m.sections[0].name, "unitaria"); // from Model._New
    assert_eq!(m.sections[1].area, 0.08); // "0,08" with comma decimal
    // fixed: bar section "1" is the collection key of the first file shape
    assert!(m.bars.iter().all(|b| b.section == Some(1)));

    // Gambas: shapes come after bars, so every v5 bar falls back to "unitaria"
    let path = repo_root().join("Examples/tutorial 2 - portico simple.ce5");
    let g = ce5::read_file_with(&path, &lib, ce5::ReadMode::GambasCompat).unwrap().model;
    assert!(g.bars.iter().all(|b| b.section == Some(0)));
}
