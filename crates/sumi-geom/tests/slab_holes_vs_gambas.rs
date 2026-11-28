//! Each slab's holes against the signature Gambas saved (`SlabData.Ducts` = `Plumbing.HolesSign`: the corners of
//! its ducts, air ducts, stairs and lifts, 4 decimals).

use std::path::PathBuf;

use glam::DVec3;
use sumi_file::ElementData;
use sumi_geom::Ctx;

#[test]
fn slab_holes_match_gambas() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj");
    if !f.exists() {
        return;
    }
    let (p, _) = sumi_file::load(&f).unwrap();
    let m = p.model().unwrap();
    let ctx = Ctx::with_entities(&p, &m.entities);
    let (mut n, mut holes, mut bad) = (0, 0, Vec::new());
    for e in &m.entities {
        let Some(ElementData::Slab(d)) = e.element() else { continue };
        if !e.visible {
            continue;
        }
        let quad: Vec<DVec3> = e.points().map(DVec3::from).collect();
        n += 1;
        let theirs: Vec<f64> = d.ducts.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let mine: Vec<f64> = ctx
            .holes
            .of_slab_by_kind(&quad)
            .into_iter()
            .flat_map(|(_, hs)| hs)
            .inspect(|_| holes += 1)
            .flat_map(|h| h.into_iter().flat_map(|p| [p.x, p.y]))
            .collect();
        let same = mine.len() == theirs.len() && mine.iter().zip(&theirs).all(|(a, b)| (a - b).abs() < 2e-4);
        if !same {
            bad.push(format!("{}: {} / {} numbers", e.id, mine.len(), theirs.len()));
        }
    }
    eprintln!("{n} slabs, {holes} holes, {} differ", bad.len());
    for b in bad.iter().take(10) {
        eprintln!("  {b}");
    }
    assert!(bad.is_empty());
}
