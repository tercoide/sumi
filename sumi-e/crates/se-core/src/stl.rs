//! STL for 3D printing (`StlExport`). Each entity with triangles is a piece, cleaned (`sumi_geom::trimesh`). Pieces that
//! overlap or touch are left as they are: the slicer joins them. A piece that isn't closed is reported.
//!
//! The file is in millimetres with Z up: (x, y, z) of sumi-e (metres, Y up) -> (x, -z, y) x 1000 / scale. `overlap`
//! grows each piece that many mm per side so pieces that only touch overlap. `flip` turns it upside down. It lies on the
//! bed: centred in X and Y, its lowest point at Z = 0.

use glam::DVec3;
use sumi_geom::trimesh;

/// What the export did.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub pieces: usize,
    pub triangles: usize,
    /// Ids without triangles.
    pub skipped: Vec<String>,
    /// Ids of pieces that aren't closed.
    pub open: Vec<String>,
    /// Ids of pieces smaller than `min_size` mm in some direction.
    pub thin: Vec<String>,
    /// The smallest dimension of any piece, mm.
    pub smallest: f64,
    /// The size, mm.
    pub size: [f64; 3],
}

/// The scale from text: "20", "1:20" or "1/20" -> 20; 0 if it isn't one (`ParseScale`).
pub fn parse_scale(text: &str) -> f64 {
    let t = text.trim().replace(',', ".");
    let at = t.find(':').or_else(|| t.find('/'));
    match at {
        Some(i) => match (t[..i].trim().parse::<f64>(), t[i + 1..].trim().parse::<f64>()) {
            (Ok(a), Ok(b)) if a != 0.0 => b / a,
            _ => 0.0,
        },
        None => t.parse().unwrap_or(0.0),
    }
}

fn bounds(tris: &[[DVec3; 3]]) -> (DVec3, DVec3) {
    let mut lo = DVec3::splat(1e300);
    let mut hi = DVec3::splat(-1e300);
    for p in tris.iter().flatten() {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    (lo, hi)
}

/// The binary STL of the pieces (id, triangles in metres, Y up) and its report.
pub fn export(pieces: &[(String, Vec<[DVec3; 3]>)], scale: f64, flip: bool, overlap: f64, min_size: f64) -> Result<(Vec<u8>, Report), String> {
    if scale <= 0.0 {
        return Err("The scale must be > 0 (20 = 1:20)".into());
    }
    let k = 1000.0 / scale;
    let mut r = Report { smallest: 1e300, ..Default::default() };
    let mut all: Vec<[DVec3; 3]> = Vec::new();
    for (id, tris) in pieces {
        if tris.is_empty() {
            r.skipped.push(id.clone());
            continue;
        }
        let c = trimesh::clean(tris);
        if c.tris.is_empty() {
            r.skipped.push(id.clone());
            continue;
        }
        if !c.closed {
            r.open.push(id.clone());
        }
        let mut piece: Vec<[DVec3; 3]> = c
            .tris
            .iter()
            .map(|t| {
                t.map(|p| {
                    let (x, mut y, mut z) = (p.x * k, -p.z * k, p.y * k);
                    if flip {
                        y = -y;
                        z = -z;
                    }
                    DVec3::new(x, y, z)
                })
            })
            .collect();
        let (lo, hi) = bounds(&piece);
        let d = hi - lo;
        let small = d.x.min(d.y).min(d.z);
        r.smallest = r.smallest.min(small);
        if small < min_size {
            r.thin.push(id.clone());
        }
        if overlap > 0.0 {
            let c = (lo + hi) / 2.0;
            let s = DVec3::new(
                if d.x > 1e-6 { (d.x + 2.0 * overlap) / d.x } else { 1.0 },
                if d.y > 1e-6 { (d.y + 2.0 * overlap) / d.y } else { 1.0 },
                if d.z > 1e-6 { (d.z + 2.0 * overlap) / d.z } else { 1.0 },
            );
            for p in piece.iter_mut().flatten() {
                *p = c + (*p - c) * s;
            }
        }
        all.extend(piece);
        r.pieces += 1;
    }
    if r.pieces == 0 {
        return Err("Nothing to print: no solids among the entities (lines, dimensions and flat 2D entities have no volume)".into());
    }
    let (lo, hi) = bounds(&all);
    let shift = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z);
    for p in all.iter_mut().flatten() {
        *p -= shift;
    }
    r.triangles = all.len();
    let round = |x: f64| (x * 100.0).round() / 100.0;
    r.smallest = round(r.smallest);
    let d = hi - lo;
    r.size = [round(d.x), round(d.y), round(d.z)];

    let mut out = Vec::with_capacity(84 + 50 * all.len());
    let mut header = [0u8; 80];
    let text = format!("sumi-e, mm, 1:{scale}");
    header[..text.len().min(80)].copy_from_slice(&text.as_bytes()[..text.len().min(80)]);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(all.len() as u32).to_le_bytes());
    for t in &all {
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        for v in std::iter::once(n).chain(t.iter().copied()) {
            for c in [v.x, v.y, v.z] {
                out.extend_from_slice(&(c as f32).to_le_bytes());
            }
        }
        out.extend_from_slice(&[0, 0]);
    }
    Ok((out, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(lo: f64, hi: f64) -> Vec<[DVec3; 3]> {
        let p = |x: bool, y: bool, z: bool| DVec3::new(if x { hi } else { lo }, if y { hi } else { lo }, if z { hi } else { lo });
        let q = |a, b, c, d| vec![[a, b, c], [a, c, d]];
        let mut t = Vec::new();
        t.extend(q(p(false, false, false), p(false, true, false), p(true, true, false), p(true, false, false)));
        t.extend(q(p(false, false, true), p(true, false, true), p(true, true, true), p(false, true, true)));
        t.extend(q(p(false, false, false), p(true, false, false), p(true, false, true), p(false, false, true)));
        t.extend(q(p(false, true, false), p(false, true, true), p(true, true, true), p(true, true, false)));
        t.extend(q(p(false, false, false), p(false, false, true), p(false, true, true), p(false, true, false)));
        t.extend(q(p(true, false, false), p(true, true, false), p(true, true, true), p(true, false, true)));
        t
    }

    #[test]
    fn scales_parse() {
        assert_eq!((parse_scale("1:20"), parse_scale("50"), parse_scale("1/5"), parse_scale("x")), (20.0, 50.0, 5.0, 0.0));
    }

    #[test]
    fn a_metre_cube_at_one_to_twenty_is_50_mm_on_the_bed() {
        let pieces = vec![("A".to_string(), cube(2.0, 3.0)), ("L".to_string(), vec![])];
        let (bytes, r) = export(&pieces, 20.0, false, 0.0, 0.8).unwrap();
        assert_eq!((r.pieces, r.triangles, r.skipped.clone(), r.open.len()), (1, 12, vec!["L".to_string()], 0));
        assert_eq!(r.size, [50.0, 50.0, 50.0]);
        assert_eq!(bytes.len(), 84 + 50 * 12);
        // the lowest point is at z = 0, centred in X
        let f = |o: usize| f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
        let zs: Vec<f32> = (0..12).flat_map(|t| (0..3).map(move |v| 84 + t * 50 + 12 + v * 12 + 8)).map(|o| f(o)).collect();
        assert!(zs.iter().cloned().fold(f32::MAX, f32::min).abs() < 1e-4);
        let (_, thin) = export(&pieces, 1000.0, false, 0.0, 5.0).map(|(b, r)| (b, r.thin)).unwrap();
        assert_eq!(thin, vec!["A".to_string()]);
        assert!(export(&pieces, 0.0, false, 0.0, 0.8).is_err());
    }
}
