//! The starter textures, drawn with code (`ProceduralTextures`): a colour map (color.png, sRGB) and a normal map
//! (normal.png, OpenGL convention) made from a height map, both seamless (the noise is periodic over the image). One for
//! each look, with the names the factory materials and coats use (`Materials.Defaults`, `Coats.DefaultCoats`).
//! `make_missing` makes them in a texture library only where there isn't one with that name.

use std::path::Path;

use image::RgbImage;
use serde_json::json;

use crate::texture::{self, ExtValue, TexMap, Texture};

/// The names there are (Glass, the paints, Water and Fire have no maps: only their colour).
pub fn names() -> [&'static str; 19] {
    ["Concrete", "Brick", "Ceramic block", "Concrete block", "Wood", "Dark wood", "Plywood", "Plaster", "White plaster", "Steel", "Aluminum", "Granite", "Soil", "Ceramic tile", "Glass", "White paint", "Beige paint", "Water", "Fire"]
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Concrete,
    Brick,
    Ceramic,
    Block,
    Wood,
    DarkWood,
    Plywood,
    Plaster,
    WhitePlaster,
    Steel,
    Aluminum,
    Granite,
    Soil,
    Tile,
}

/// What a pattern leaves for a pixel.
#[derive(Default)]
struct Px {
    r: f64,
    g: f64,
    b: f64,
    h: f64,
}

fn hash(ix: i64, iy: i64, seed: i64) -> f64 {
    let mut h = (ix.wrapping_mul(374761393).wrapping_add(iy.wrapping_mul(668265263)).wrapping_add(seed.wrapping_mul(982451653))) & 0xFFFF_FFFF;
    h = ((h ^ (h >> 13)).wrapping_mul(1274126177)) & 0xFFFF_FFFF;
    h ^= h >> 16;
    (h & 0xFFFF) as f64 / 65535.0
}

/// Value noise, periodic: px x py cells.
fn noise(x: f64, y: f64, px: i64, py: i64, seed: i64) -> f64 {
    let (fl_x, fl_y) = (x.floor(), y.floor());
    let (mut fx, mut fy) = (x - fl_x, y - fl_y);
    fx = fx * fx * (3.0 - 2.0 * fx);
    fy = fy * fy * (3.0 - 2.0 * fy);
    let ix = (fl_x as i64).rem_euclid(px);
    let iy = (fl_y as i64).rem_euclid(py);
    let (ix1, iy1) = ((ix + 1) % px, (iy + 1) % py);
    let (a, b, c, d) = (hash(ix, iy, seed), hash(ix1, iy, seed), hash(ix, iy1, seed), hash(ix1, iy1, seed));
    let top = a + (b - a) * fx;
    top + ((c + (d - c) * fx) - top) * fy
}

/// Octaves summed (0 to 1) over the unit square, periodic: fx x fy cells the first.
fn fbm(u: f64, v: f64, mut fx: i64, mut fy: i64, octaves: i64, seed: i64) -> f64 {
    let (mut sum, mut amp, mut total) = (0.0, 0.5, 0.0);
    for i in 1..=octaves {
        sum += noise(u * fx as f64, v * fy as f64, fx, fy, seed + i * 17) * amp;
        total += amp;
        fx *= 2;
        fy *= 2;
        amp *= 0.5;
    }
    sum / total
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn c01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

fn frac(x: f64) -> f64 {
    x - x.floor()
}

fn concrete(u: f64, v: f64) -> Px {
    let n = fbm(u, v, 4, 4, 5, 1);
    let fine = fbm(u, v, 64, 64, 2, 2);
    let k = (0.86 + 0.28 * (n - 0.5) * 2.0 * 0.5) * (0.95 + 0.1 * fine);
    let mut p = Px { r: 0.63 * k, g: 0.63 * k, b: 0.6 * k, h: 0.3 * n + 0.2 * fine };
    let pore = noise(u * 128.0, v * 128.0, 128, 128, 3);
    if pore > 0.9 {
        p.r *= 0.7;
        p.g *= 0.7;
        p.b *= 0.7;
        p.h -= 0.6 * (pore - 0.9) * 10.0;
    }
    p
}

/// Running bond: nx pieces a row, ny rows; joints as a fraction of the piece; its colour with a variation per piece; the mortar.
#[allow(clippy::too_many_arguments)]
fn bond(u: f64, v: f64, nx: i64, ny: i64, ju: f64, jv: f64, c: [f64; 3], var: f64, m: [f64; 3], seed: i64) -> Px {
    let row = (v * ny as f64).floor() as i64;
    let fv = frac(v * ny as f64);
    let mut fu = u * nx as f64 + if row % 2 == 1 { 0.5 } else { 0.0 };
    let col = (fu.floor() as i64).rem_euclid(nx);
    fu = frac(fu);
    let n = fbm(u, v, 16, 16, 3, seed);
    if fu < ju / 2.0 || fu > 1.0 - ju / 2.0 || fv < jv / 2.0 || fv > 1.0 - jv / 2.0 {
        let k = 0.9 + 0.2 * n;
        return Px { r: m[0] * k, g: m[1] * k, b: m[2] * k, h: 0.1 * n };
    }
    let mut k = 1.0 + var * (hash(col, row, seed) - 0.5) * 2.0;
    k *= 0.88 + 0.24 * n;
    let edge = ((fu - ju / 2.0).min(1.0 - ju / 2.0 - fu) / ju).min((fv - jv / 2.0).min(1.0 - jv / 2.0 - fv) / jv);
    Px { r: c[0] * k, g: c[1] * k, b: c[2] * k, h: 0.6 + 0.4 * c01(edge * 2.0) + 0.15 * n }
}

fn tile(u: f64, v: f64) -> Px {
    let (mut fu, mut fv) = (u * 2.0, v * 2.0);
    let (ix, iy) = (fu.floor() as i64, fv.floor() as i64);
    fu = frac(fu);
    fv = frac(fv);
    let n = fbm(u, v, 32, 32, 2, 61);
    if fu < 0.005 || fu > 0.995 || fv < 0.005 || fv > 0.995 {
        return Px { r: 0.6 + 0.05 * n, g: 0.59 + 0.05 * n, b: 0.56 + 0.05 * n, h: 0.0 };
    }
    let k = 1.0 + 0.04 * (hash(ix, iy, 62) - 0.5) * 2.0 + 0.03 * (n - 0.5);
    let edge = ((fu - 0.005).min(0.995 - fu)).min((fv - 0.005).min(0.995 - fv)) / 0.02;
    Px { r: 0.9 * k, g: 0.88 * k, b: 0.84 * k, h: 0.7 + 0.3 * c01(edge) }
}

/// Grain along x; `boards` boards a metre (0 = one sheet: plywood).
fn wood(u: f64, v: f64, c1: [f64; 3], c2: [f64; 3], boards: i64, seed: i64) -> Px {
    let (mut k, mut board, mut fv) = (1.0, 0, 0.0);
    if boards > 0 {
        board = (v * boards as f64).floor() as i64;
        fv = frac(v * boards as f64);
        k = 0.9 + 0.2 * hash(board, 0, seed);
    }
    let warp = fbm(u, v, 2, 4, 3, seed);
    let ring = (2.0 * std::f64::consts::PI * (24.0 * v + 3.0 * warp + board as f64 * 0.37)).sin();
    let streak = fbm(u, v, 4, 128, 3, seed + 5);
    let t = c01(0.55 * (0.5 + 0.5 * ring).powi(3) + 0.45 * streak);
    let mut p = Px { r: mix(c1[0], c2[0], t) * k, g: mix(c1[1], c2[1], t) * k, b: mix(c1[2], c2[2], t) * k, h: 0.5 - 0.3 * t };
    if boards > 0 && (fv < 0.012 || fv > 0.988) {
        p.r *= 0.55;
        p.g *= 0.55;
        p.b *= 0.55;
        p.h = 0.0;
    }
    p
}

fn plaster(u: f64, v: f64, c: [f64; 3], var: f64) -> Px {
    let n = fbm(u, v, 6, 6, 4, 21);
    let fine = fbm(u, v, 48, 48, 3, 22);
    let k = 1.0 + var * (n - 0.5) * 2.0 - 0.03 * fine;
    Px { r: c[0] * k, g: c[1] * k, b: c[2] * k, h: 0.4 * n + 0.6 * fine }
}

/// Brushed metal: fine streaks along x.
fn brushed(u: f64, v: f64, c: [f64; 3]) -> Px {
    let streak = fbm(u, v, 2, 256, 3, 31);
    let n = fbm(u, v, 3, 3, 3, 32);
    let k = 0.9 + 0.14 * streak + 0.06 * n;
    Px { r: c[0] * k, g: c[1] * k, b: c[2] * k, h: streak }
}

/// Granite: black, white and pink specks on grey.
fn granite(u: f64, v: f64) -> Px {
    let n = fbm(u, v, 8, 8, 3, 41);
    let mut p = Px { r: 0.55 + 0.08 * n, g: 0.53 + 0.08 * n, b: 0.51 + 0.08 * n, h: 0.0 };
    let n1 = fbm(u, v, 48, 48, 2, 42);
    let n2 = fbm(u, v, 48, 48, 2, 43);
    let n3 = fbm(u, v, 32, 32, 2, 44);
    if n1 > 0.64 {
        (p.r, p.g, p.b) = (0.12, 0.12, 0.13);
    } else if n2 > 0.66 {
        (p.r, p.g, p.b) = (0.9, 0.89, 0.87);
    } else if n3 > 0.66 {
        (p.r, p.g, p.b) = (0.72, 0.56, 0.52);
    }
    p.h = 0.5 * n + 0.2 * n1;
    p
}

/// Rammed earth with small stones.
fn soil(u: f64, v: f64) -> Px {
    let n = fbm(u, v, 6, 6, 5, 51);
    let fine = fbm(u, v, 64, 64, 2, 52);
    let k = 0.75 + 0.5 * n;
    let f = 0.92 + 0.16 * fine;
    let mut p = Px { r: 0.46 * k * f, g: 0.36 * k * f, b: 0.25 * k * f, h: 0.5 * n + 0.2 * fine };
    let stone = noise(u * 40.0, v * 40.0, 40, 40, 53);
    if stone > 0.82 {
        p.r = 0.55 + 0.1 * fine;
        p.g = 0.52 + 0.1 * fine;
        p.b = 0.47 + 0.1 * fine;
        p.h += (stone - 0.82) * 8.0;
    }
    p
}

fn pixel(kind: Kind, u: f64, v: f64) -> Px {
    match kind {
        Kind::Concrete => concrete(u, v),
        // common brick: 24 x 5.5 cm with 1 cm joints (4 a metre, 16 courses)
        Kind::Brick => bond(u, v, 4, 16, 0.04, 0.16, [0.62, 0.3, 0.2], 0.12, [0.72, 0.7, 0.66], 3),
        // ceramic block: 33 x 20 cm (3 a metre, 5 courses)
        Kind::Ceramic => bond(u, v, 3, 5, 0.036, 0.06, [0.74, 0.42, 0.27], 0.08, [0.7, 0.68, 0.64], 5),
        // concrete block: 40 x 20 cm, the image covers 2 m (5 a row, 10 courses)
        Kind::Block => bond(u, v, 5, 10, 0.025, 0.05, [0.6, 0.6, 0.58], 0.05, [0.68, 0.67, 0.64], 7),
        Kind::Wood => wood(u, v, [0.8, 0.62, 0.42], [0.56, 0.38, 0.22], 8, 11),
        Kind::DarkWood => wood(u, v, [0.5, 0.3, 0.18], [0.3, 0.16, 0.09], 8, 13),
        Kind::Plywood => wood(u, v, [0.88, 0.76, 0.56], [0.74, 0.6, 0.4], 0, 17),
        Kind::Plaster => plaster(u, v, [0.83, 0.81, 0.77], 0.08),
        Kind::WhitePlaster => plaster(u, v, [0.94, 0.93, 0.91], 0.04),
        Kind::Steel => brushed(u, v, [0.56, 0.57, 0.6]),
        Kind::Aluminum => brushed(u, v, [0.82, 0.83, 0.85]),
        Kind::Granite => granite(u, v),
        Kind::Soil => soil(u, v),
        // ceramic tiles 30 x 30 cm with 3 mm joints, not staggered (the image covers 60 cm)
        Kind::Tile => tile(u, v),
    }
}

/// The colour image and the height map of a pattern, `n` pixels a side.
fn render(kind: Kind, n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut rgb = vec![0.0; n * n * 3];
    let mut h = vec![0.0; n * n];
    for y in 0..n {
        let v = (y as f64 + 0.5) / n as f64;
        for x in 0..n {
            let u = (x as f64 + 0.5) / n as f64;
            let p = pixel(kind, u, v);
            let i = (y * n + x) * 3;
            rgb[i] = c01(p.r);
            rgb[i + 1] = c01(p.g);
            rgb[i + 2] = c01(p.b);
            h[y * n + x] = p.h;
        }
    }
    (rgb, h)
}

fn to_image(rgb: &[f64], n: usize) -> RgbImage {
    RgbImage::from_fn(n as u32, n as u32, |x, y| {
        let i = (y as usize * n + x as usize) * 3;
        image::Rgb([(rgb[i] * 255.0).round() as u8, (rgb[i + 1] * 255.0).round() as u8, (rgb[i + 2] * 255.0).round() as u8])
    })
}

/// The normals of a height map that repeats (the edges look to the other side), OpenGL convention (green up: row 0 of
/// the image is the top).
fn normal_image(h: &[f64], n: usize, strength: f64) -> RgbImage {
    RgbImage::from_fn(n as u32, n as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let dx = (h[y * n + (x + 1) % n] - h[y * n + (x + n - 1) % n]) * 0.5 * strength;
        let dy = (h[((y + n - 1) % n) * n + x] - h[((y + 1) % n) * n + x]) * 0.5 * strength;
        let (nx, ny, nz) = (-dx, -dy, 1.0);
        let l = (nx * nx + ny * ny + nz * nz).sqrt();
        let b = |v: f64| ((v / l * 0.5 + 0.5) * 255.0).round() as u8;
        image::Rgb([b(nx), b(ny), b(nz)])
    })
}

fn map(file: &str, dir: &Path) -> TexMap {
    TexMap { file: file.into(), path: Some(dir.join(file)), ..TexMap::default() }
}

/// The texture `name` with its maps in `library`; why not, if it can't.
pub fn make(name: &str, library: &Path, size: usize) -> Result<Texture, String> {
    let mut t = Texture { name: name.into(), roughness: 0.8, metallic: 0.0, tile_size: 1.0, ..Texture::default() };
    let (mut kind, mut bump) = (None, 1.0);
    match name {
        "Concrete" => (kind, t.tile_size, t.roughness, bump) = (Some(Kind::Concrete), 2.0, 0.9, 1.5),
        "Brick" => (kind, t.roughness, bump) = (Some(Kind::Brick), 0.85, 4.0),
        "Ceramic block" => (kind, t.roughness, bump) = (Some(Kind::Ceramic), 0.8, 4.0),
        "Concrete block" => (kind, t.tile_size, t.roughness, bump) = (Some(Kind::Block), 2.0, 0.9, 4.0),
        "Wood" => (kind, t.roughness, bump) = (Some(Kind::Wood), 0.6, 1.5),
        "Dark wood" => (kind, t.roughness, bump) = (Some(Kind::DarkWood), 0.55, 1.5),
        "Plywood" => (kind, t.roughness) = (Some(Kind::Plywood), 0.65),
        "Plaster" => (kind, t.roughness, bump) = (Some(Kind::Plaster), 0.95, 0.8),
        "White plaster" => (kind, t.roughness, bump) = (Some(Kind::WhitePlaster), 0.9, 0.4),
        "Steel" => (kind, t.metallic, t.roughness, bump) = (Some(Kind::Steel), 1.0, 0.45, 0.3),
        "Aluminum" => (kind, t.metallic, t.roughness, bump) = (Some(Kind::Aluminum), 1.0, 0.35, 0.3),
        "Granite" => (kind, t.tile_size, t.roughness, bump) = (Some(Kind::Granite), 0.5, 0.3, 0.3),
        "Soil" => (kind, t.tile_size, t.roughness, bump) = (Some(Kind::Soil), 2.0, 0.95, 3.0),
        "Ceramic tile" => (kind, t.tile_size, t.roughness, bump) = (Some(Kind::Tile), 0.6, 0.2, 3.0),
        "White paint" => {
            t.base_color = vec![0.85, 0.85, 0.82, 1.0];
            t.roughness = 0.7;
        }
        "Beige paint" => {
            t.base_color = vec![0.72, 0.62, 0.45, 1.0];
            t.roughness = 0.7;
        }
        "Glass" => {
            t.base_color = vec![0.8, 0.9, 0.93, 0.25];
            t.alpha_mode = "BLEND".into();
            t.roughness = 0.05;
            t.double_sided = true;
        }
        "Water" => {
            // see-through and smooth; in a scene its surface moves (Effect)
            t.base_color = vec![0.08, 0.30, 0.36, 0.7];
            t.alpha_mode = "BLEND".into();
            t.roughness = 0.04;
            t.double_sided = true;
            t.effect = "WATER".into();
        }
        "Fire" => {
            // embers that glow; in a scene flames rise over what has it and light around (Effect)
            t.base_color = vec![0.05, 0.02, 0.01, 1.0];
            t.roughness = 0.9;
            t.emissive = vec![1.0, 0.38, 0.08];
            t.extensions.push(("KHR_materials_emissive_strength".into(), vec![("emissiveStrength".into(), ExtValue::Plain(json!(10)))]));
            t.effect = "FIRE".into();
        }
        _ => return Err("unknown".into()),
    }
    let dir = library.join(t.folder_name());
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create the folder {}: {e}", dir.display()))?;
    if let Some(k) = kind {
        let (rgb, h) = render(k, size);
        to_image(&rgb, size).save(dir.join("color.png")).map_err(|e| e.to_string())?;
        normal_image(&h, size, bump * size as f64 / 512.0).save(dir.join("normal.png")).map_err(|e| e.to_string())?;
        t.base_color_texture = Some(map("color.png", &dir));
        t.normal_texture = Some(map("normal.png", &dir));
    }
    t.save_to_library(library)?;
    Ok(t)
}

/// `MakeMissing`: makes in `library` the ones that aren't there, at `size` pixels (512 as Gambas); never touches a
/// folder that exists. The names made.
pub fn make_missing(library: &Path, size: usize) -> Vec<String> {
    let mut made = Vec::new();
    let _ = std::fs::create_dir_all(library);
    for name in names() {
        let t = Texture { name: name.into(), ..Texture::default() };
        let dir = library.join(t.folder_name());
        if dir.exists() || texture::file_in(&dir).is_some() {
            continue;
        }
        match make(name, library, size) {
            Ok(_) => made.push(name.to_string()),
            Err(e) => eprintln!("Procedural texture {name}: {e}"),
        }
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_patterns_repeat_without_a_seam_and_the_library_fills_once() {
        // periodic: the noise at u = 0 and u = 1 is the same
        for (fx, fy) in [(4, 4), (3, 7)] {
            assert!((fbm(0.0, 0.3, fx, fy, 3, 5) - fbm(1.0, 0.3, fx, fy, 3, 5)).abs() < 1e-9);
            assert!((fbm(0.2, 0.0, fx, fy, 3, 5) - fbm(0.2, 1.0, fx, fy, 3, 5)).abs() < 1e-9);
        }
        let base = std::env::temp_dir().join(format!("se-proc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // a small size for the test; the user's folder with a name of one of them is left alone
        let mine = Texture { name: "Wood".into(), ..Texture::default() };
        std::fs::create_dir_all(base.join(mine.folder_name())).unwrap();
        let made = make_missing(&base, 32);
        assert_eq!(made.len(), names().len() - 1);
        assert!(!made.contains(&"Wood".to_string()));
        let brick = Texture { name: "Brick".into(), ..Texture::default() };
        let img = image::open(base.join(brick.folder_name()).join("color.png")).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (32, 32));
        assert!(make_missing(&base, 32).is_empty(), "the second time there is nothing to make");
        let _ = std::fs::remove_dir_all(&base);
    }
}
