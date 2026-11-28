//! Each wall's limits (under, over, start, end) as Gambas saved them, against `walls::analyze`. Runs on the
//! Gambas-saved projects found (the base project, `target/gambas-check/*.designer-proj`, `SUMI_TEST_FILES`).

use std::path::PathBuf;

use glam::DVec3;
use sumi_file::ElementData;
use sumi_geom::{walls, Ctx};

fn files() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(h) = std::env::var_os("HOME") {
        v.push(PathBuf::from(&h).join(".config/sumi-designer/base/base.designer-proj"));
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check");
    v.push(root.join("hotel016-v48.designer-proj"));
    if let Some(s) = std::env::var_os("SUMI_TEST_FILES") {
        v.extend(std::env::split_paths(&s));
    }
    v.into_iter().filter(|p| p.exists()).collect()
}

fn set(s: &str) -> Vec<String> {
    let mut v: Vec<String> = s.split(',').filter(|x| !x.is_empty()).map(String::from).collect();
    v.sort();
    v
}

#[test]
fn wall_limits_match_gambas() {
    for f in files() {
        let (p, _) = sumi_file::load(&f).unwrap();
        let m = p.model().unwrap();
        let ctx = Ctx::with_entities(&p, &m.entities);
        let (mut n, mut lifted, mut bad) = (0, 0, Vec::new());
        for e in &m.entities {
            let Some(ElementData::Wall(d)) = e.element() else { continue };
            // only walls Gambas analysed (with a saved signature)
            if d.sign.is_empty() || !e.visible {
                continue;
            }
            let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
            if pts.len() < 2 {
                continue;
            }
            n += 1;
            let a = walls::analyze(&ctx, &e.id, pts[0], pts[1], &d);
            let mut under = a.under.clone();
            under.sort();
            let mut over = a.over.clone();
            over.sort();
            // an end exactly at the other wall's face + tolerance: Gambas' float parsing can put it an ulp outside
            let borderline = |mine: &str, theirs: &str, end: DVec3| {
                let other = if mine.is_empty() { theirs } else { mine };
                let Some(o) = m.entities.iter().find(|x| x.id == other) else { return false };
                let Some(ElementData::Wall(od)) = o.element() else { return false };
                let op: Vec<DVec3> = o.points().map(DVec3::from).collect();
                let Some(t) = ctx.wall_types.iter().find(|t| t.name == od.type_name) else { return false };
                let u = (op[1] - op[0]).with_y(0.0).normalize();
                let dist = ((end - op[0]).with_y(0.0).cross(u)).length();
                (dist - (t.thickness / 2.0 + walls::TOL)).abs() < 1e-9
            };
            let ends_ok = (a.start == d.start || borderline(&a.start, &d.start, pts[0]))
                && (a.end == d.end_at || borderline(&a.end, &d.end_at, pts[1]));
            // the pieces, as the signature keeps them (5 decimals), unless an end is borderline
            let theirs: Vec<f64> = d.sign.split('/').next().unwrap_or("").strip_suffix(d.openings.as_str()).unwrap_or("").split(';')
                .filter_map(|x| x.parse().ok()).collect();
            let mine: Vec<f64> = a.pieces.iter().flat_map(|p| [p.0, p.1, p.2]).collect();
            let pieces_ok = (a.start != d.start || a.end != d.end_at)
                || (mine.len() == theirs.len() && mine.iter().zip(&theirs).all(|(x, y)| (x - y).abs() < 2e-5));
            if !pieces_ok {
                bad.push(format!("{}: pieces {mine:?} / {theirs:?}", e.id));
                continue;
            }
            // the lift, after the openings in the signature
            let their_lift: f64 = d.sign.split('/').nth(1).and_then(|x| x.parse().ok()).unwrap_or(0.0);
            let my_lift = walls::lift(&ctx, &d, &a);
            if (my_lift - their_lift).abs() > 1e-5 {
                bad.push(format!("{}: lift {my_lift} / {their_lift}", e.id));
                continue;
            }
            if my_lift > 0.0 {
                lifted += 1;
            }
            if under != set(&d.under) || over != set(&d.over) || !ends_ok {
                bad.push(format!(
                    "{}: under {:?}/{:?} over {:?}/{:?} start {:?}/{:?} end {:?}/{:?}",
                    e.id, under, set(&d.under), over, set(&d.over), a.start, d.start, a.end, d.end_at
                ));
            }
        }
        eprintln!("{}: {n} walls ({lifted} on a subfloor), {} differ", f.display(), bad.len());
        for b in bad.iter().take(10) {
            eprintln!("  {b}");
        }
        assert!(bad.is_empty(), "{}", f.display());
    }
}
