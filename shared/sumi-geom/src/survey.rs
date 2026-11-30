//! Survey points for the terrain (`Terrain.ParseCsv`, `ParseAsc`, `FromGrid`, `FromCurves`): each as x, elevation, z
//! (m, Y up, north toward -Z), the origin [E, N] subtracted.

use glam::DVec3;

/// A larger ESRI grid is taken skipping rows and columns alike
pub const MAX_GRID_POINTS: usize = 5000;

fn num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok()
}

/// Rows of points in a column order ENZ (the default), NEZ, PENZ or PNEZ (P: the point's number or name, skipped).
/// With ";" separating, the comma is decimal. Rows not understood (the titles) are skipped and counted.
pub fn parse_csv(text: &str, order: &str, e0: f64, n0: f64) -> Result<(Vec<DVec3>, usize), String> {
    let order = order.to_uppercase();
    if !["ENZ", "NEZ", "PENZ", "PNEZ"].contains(&order.as_str()) {
        return Err(format!("Unknown column order {order}: use ENZ, NEZ, PENZ or PNEZ"));
    }
    let semi = text.contains(';');
    let (mut out, mut skipped) = (Vec::new(), 0);
    for line in text.replace('\r', "").split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<String> = if semi {
            line.replace('\t', ";").replace(',', ".").split(';').map(String::from).collect()
        } else {
            line.replace('\t', ",").replace(' ', ",").split(',').filter(|s| !s.is_empty()).map(String::from).collect()
        };
        let start = if order.starts_with('P') { 1 } else { 0 };
        let nums: Vec<f64> = fields.iter().skip(start).filter_map(|s| num(s)).collect();
        if nums.len() < 3 {
            skipped += 1;
            continue;
        }
        let (e, n) = if order.contains("NEZ") { (nums[1], nums[0]) } else { (nums[0], nums[1]) };
        out.push(DVec3::new(e - e0, nums[2], -(n - n0)));
    }
    Ok((out, skipped))
}

/// An ESRI ASCII elevation grid (.asc: ncols, nrows, xllcorner or xllcenter, yllcorner or yllcenter, cellsize,
/// NODATA_value and the rows from north to south)
pub fn parse_asc(text: &str, e0: f64, n0: f64) -> Result<Vec<DVec3>, String> {
    let mut head = std::collections::HashMap::new();
    let mut vals = Vec::new();
    for line in text.replace('\r', "").split('\n') {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok.is_empty() {
            continue;
        }
        if tok.len() == 2 && num(tok[0]).is_none() {
            if let Some(v) = num(tok[1]) {
                head.insert(tok[0].to_lowercase(), v);
            }
            continue;
        }
        vals.extend(tok.iter().filter_map(|s| num(s)));
    }
    let (Some(&nc), Some(&nr), Some(&cs)) = (head.get("ncols"), head.get("nrows"), head.get("cellsize")) else {
        return Err("Not an ESRI ASCII grid: ncols, nrows and cellsize are missing".into());
    };
    let (nc, nr) = (nc as usize, nr as usize);
    let (mut x0, mut y0) = match (head.get("xllcenter"), head.get("yllcenter")) {
        (Some(&x), Some(&y)) => (x, y),
        _ => (head.get("xllcorner").copied().unwrap_or(0.0) + cs / 2.0, head.get("yllcorner").copied().unwrap_or(0.0) + cs / 2.0),
    };
    x0 -= e0;
    y0 -= n0;
    let no = head.get("nodata_value").copied();
    if vals.len() < nc * nr {
        return Err(format!("The grid has {} values, {nc} x {nr} expected", vals.len()));
    }
    let step = (((nc * nr) as f64 / MAX_GRID_POINTS as f64).sqrt().ceil() as usize).max(1);
    let mut out = Vec::new();
    for i in (0..nr).step_by(step) {
        for j in (0..nc).step_by(step) {
            let v = vals[i * nc + j];
            if no.is_some_and(|n| (v - n).abs() < 1e-9) {
                continue;
            }
            out.push(DVec3::new(x0 + j as f64 * cs, v, -(y0 + (nr - 1 - i) as f64 * cs)));
        }
    }
    Ok(out)
}

/// A grid given in the model: rows along +Z from the origin [x, z], each with its elevations along +X
pub fn from_grid(rows: &[Vec<f64>], x0: f64, z0: f64, spacing: f64) -> Result<Vec<DVec3>, String> {
    if spacing <= 0.0 {
        return Err("spacing must be over 0".into());
    }
    Ok(rows.iter().enumerate().flat_map(|(i, r)| r.iter().enumerate().map(move |(j, y)| DVec3::new(x0 + j as f64 * spacing, *y, z0 + i as f64 * spacing))).collect())
}

/// Points on contour lines (each a chain of points): their vertices and one every `every` m along each segment, at
/// each point's elevation or, if given, that one
pub fn from_curves(curves: &[Vec<DVec3>], elevation: Option<f64>, every: f64) -> Vec<DVec3> {
    let every = if every <= 0.0 { 1.0 } else { every };
    let mut out = Vec::new();
    for c in curves {
        for w in c.windows(2) {
            let (a, b) = (w[0], w[1]);
            let l = ((b.x - a.x).powi(2) + (b.z - a.z).powi(2)).sqrt();
            let n = ((l / every).ceil() as usize).max(1);
            for k in 0..n {
                let t = k as f64 / n as f64;
                out.push(DVec3::new(a.x + (b.x - a.x) * t, elevation.unwrap_or(a.y + (b.y - a.y) * t), a.z + (b.z - a.z) * t));
            }
        }
        if let Some(b) = c.last() {
            out.push(DVec3::new(b.x, elevation.unwrap_or(b.y), b.z));
        }
    }
    out
}
