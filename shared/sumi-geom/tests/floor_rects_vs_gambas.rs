//! Lo que corta los pisos sobre las losas (muros, conductos, escaleras, pozos de ascensor) contra la firma de cada losa como
//! la guardó Gambas (`FloorLayers.Signature`: ... / luego `;marca x z x z x z x z` por rectángulo a la altura de la losa, 5 decimales).

use std::path::PathBuf;

use glam::DVec3;
use sumi_file::ElementData;
use sumi_geom::Ctx;

#[test]
fn floor_rects_match_gambas() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj");
    if !f.exists() {
        return;
    }
    let (p, _) = sumi_file::load(&f).unwrap();
    let m = p.model().unwrap();
    let ctx = Ctx::with_entities(&p, &m.entities);
    let (mut n, mut rects, mut bad) = (0, 0, Vec::new());
    for e in &m.entities {
        let Some(ElementData::Slab(d)) = e.element() else { continue };
        if d.sign.is_empty() || !e.visible {
            continue;
        }
        n += 1;
        let tail = &d.sign[d.sign.rfind('/').unwrap() + 1..];
        let theirs: Vec<Vec<f64>> = tail
            .split(';')
            .skip(1)
            .map(|g| g.split_whitespace().filter_map(|x| x.parse().ok()).collect())
            .collect();
        let y = DVec3::from(e.points().next().unwrap()).y;
        let mine: Vec<Vec<f64>> = ctx
            .floor_rects
            .at(y)
            .map(|r| std::iter::once(r.1 as f64).chain(r.2.iter().flat_map(|p| [p.x, p.y])).collect())
            .collect();
        rects += mine.len();
        let same = mine.len() == theirs.len()
            && mine.iter().zip(&theirs).all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-5));
        if !same {
            let first = mine.iter().zip(&theirs).position(|(a, b)| a.len() != b.len() || a.iter().zip(b).any(|(x, y)| (x - y).abs() >= 2e-5));
            bad.push(format!("{}: {} / {} rects, first different {:?}: {:?} / {:?}", e.id, mine.len(), theirs.len(), first,
                first.map(|k| &mine[k]), first.map(|k| &theirs[k])));
        }
    }
    eprintln!("{n} slabs with floors, {rects} rects, {} differ", bad.len());
    for b in bad.iter().take(5) {
        eprintln!("  {b}");
    }
    assert!(bad.is_empty());
}
