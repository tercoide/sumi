//! Los huecos de cada losa contra la firma que guardó Gambas (`SlabData.Ducts` = `Plumbing.HolesSign`: las esquinas de
//! sus conductos, conductos de aire, escaleras y ascensores, 4 decimales).

use std::path::PathBuf;

use glam::DVec3;
use sumi_file::ElementData;
use sumi_geom::Ctx;

#[test]
fn slab_holes_match_gambas() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check");
    // el hotel, y el proyecto base con conductos de aire que agregó Gambas (uno que cruza una losa)
    for f in [root.join("hotel016-v48.designer-proj"), root.join("air.designer-proj")] {
        if f.exists() {
            check(&f);
        }
    }
}

fn check(f: &std::path::Path) {
    let (p, _) = sumi_file::load(f).unwrap();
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
    eprintln!("{}: {n} slabs, {holes} holes, {} differ", f.display(), bad.len());
    for b in bad.iter().take(10) {
        eprintln!("  {b}");
    }
    assert!(bad.is_empty());
}

/// Los huecos que hacen en los muros que cruzan los conductos de aire que agregó Gambas (`AirDucts.WallHoles`), calculados a mano.
#[test]
fn air_duct_wall_holes() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/air.designer-proj");
    if !f.exists() {
        return;
    }
    let (p, _) = sumi_file::load(&f).unwrap();
    let m = p.model().unwrap();
    let ctx = Ctx::with_entities(&p, &m.entities);
    let mut found = std::collections::BTreeMap::new();
    for e in &m.entities {
        if e.entity != "WALL" {
            continue;
        }
        let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
        let h = ctx.holes.of_wall(pts[0], pts[1]);
        if !h.is_empty() {
            found.insert(e.id.clone(), h);
        }
    }
    // 40BD es el muro bajo 40C4 un piso más abajo: como en Gambas también recibe el hueco, pero sobre su cabeza (2,2 + 3
    // sobre su base), donde su grilla no tiene muro
    assert_eq!(found.keys().collect::<Vec<_>>(), ["40BD", "40C4", "40CB"]);
    assert!(found["40BD"][0].2 > 5.0);
    // 40C4, (4, 3, 0) a (0, 3, 0): el conducto de 0,3 x 0,2 en x = 2, 5,2 de alto, perpendicular a él
    let h = found["40C4"][0];
    let want = (1.84, 2.16, 2.09, 2.31);
    assert!((h.0 - want.0).abs() < 1e-9 && (h.1 - want.1).abs() < 1e-9 && (h.2 - want.2).abs() < 1e-9 && (h.3 - want.3).abs() < 1e-9, "{h:?}");
    // 40CB, (4, 3, 2,5) a (8, 3, 2,5): el conducto (5, 1,5) a (6, 3,5) cruza en x = 5,5, en sin = 2 / sqrt 5
    let h = found["40CB"][0];
    let hw = 0.15 / (2.0 / 5f64.sqrt()) + 0.01;
    assert!((h.0 - (1.5 - hw)).abs() < 1e-9 && (h.1 - (1.5 + hw)).abs() < 1e-9, "{h:?}");
}
