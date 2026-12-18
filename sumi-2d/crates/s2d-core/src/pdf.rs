//! Una página impresa como archivo PDF: una página de líneas y triángulos rellenos, en color, con extremos y
//! uniones redondos como los imprime Gambas; el trozo de un viewport se recorta a él. Los comandos de dibujo van
//! comprimidos con zlib.

use std::fmt::Write as _;
use std::io::Write as _;

use glam::DVec2;

use crate::print::Page;

/// Puntos de PDF en un milímetro
const PT: f64 = 72.0 / 25.4;

// Un número en mm pasado a puntos, con tres decimales y sin ceros sobrantes.
fn n(x: f64) -> String {
    let s = format!("{:.3}", x * PT);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" { "0".into() } else { s.to_string() }
}

// Un color RGB como tres números entre 0 y 1.
fn rgb(c: [u8; 3]) -> String {
    let f = |v: u8| {
        let s = format!("{:.3}", v as f64 / 255.0);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let z = |s: String| if s.is_empty() { "0".to_string() } else { s };
    format!("{} {} {}", z(f(c[0])), z(f(c[1])), z(f(c[2])))
}

/// Una imagen para el PDF: su tamaño y sus píxeles RGB, la fila de arriba primero (grises al imprimir en grises).
fn picture(path: &str, color_style: i32) -> Option<(u32, u32, Vec<u8>)> {
    // las imágenes grandes se achican a 4096 de lado
    let img = image::open(path).ok()?;
    let img = if img.width().max(img.height()) > 4096 { img.thumbnail(4096, 4096) } else { img };
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    let mut data = rgb.into_raw();
    // en grises, cada píxel se reemplaza por su luminancia
    if color_style == 1 {
        for px in data.chunks_mut(3) {
            let y = (0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64).round() as u8;
            px.copy_from_slice(&[y, y, y]);
        }
    }
    Some((w, h, data))
}

/// Los comandos de dibujo de la página; `names` da el nombre de XObject de cada imagen.
fn content(page: &Page, names: &std::collections::HashMap<String, String>) -> String {
    // extremos y uniones redondos (`1 J 1 j`)
    let mut c = String::from("1 J 1 j\n");
    for g in &page.groups {
        // cada grupo (el Modelo o un viewport) va entre `q` y `Q`, con su recorte
        c.push_str("q\n");
        if let Some((a, b)) = g.clip {
            let (lo, hi) = (a.min(b), a.max(b));
            let _ = writeln!(c, "{} {} {} {} re W n", n(lo.x), n(lo.y), n(hi.x - lo.x), n(hi.y - lo.y));
        }
        // las imágenes primero: el cuadrado unidad puesto sobre las esquinas de la imagen
        for (path, k) in &g.pictures {
            let Some(name) = names.get(path) else { continue };
            let (u, v) = (k[1] - k[0], k[3] - k[0]);
            let _ = writeln!(c, "q {} {} {} {} {} {} cm /{name} Do Q", n(u.x), n(u.y), n(v.x), n(v.y), n(k[0].x), n(k[0].y));
        }
        // luego los rellenos (sólo se cambia el color cuando cambia) y encima los trazos
        let mut fill_color = String::new();
        for (tris, color) in &g.fills {
            let col = rgb(*color);
            if col != fill_color {
                let _ = writeln!(c, "{col} rg");
                fill_color = col;
            }
            for t in tris {
                let _ = writeln!(c, "{} {} m {} {} l {} {} l h f", n(t[0].x), n(t[0].y), n(t[1].x), n(t[1].y), n(t[2].x), n(t[2].y));
            }
        }
        let (mut color, mut width) = (String::new(), String::new());
        for s in &g.strokes {
            let Some(first) = s.points.first() else { continue };
            let col = rgb(s.rgb);
            if col != color {
                let _ = writeln!(c, "{col} RG");
                color = col;
            }
            let w = n(s.width);
            if w != width {
                let _ = writeln!(c, "{w} w");
                width = w;
            }
            let _ = write!(c, "{} {} m", n(first.x), n(first.y));
            for p in &s.points[1..] {
                let _ = write!(c, " {} {} l", n(p.x), n(p.y));
            }
            c.push_str(" S\n");
        }
        c.push_str("Q\n");
    }
    c
}

/// El archivo PDF de `page`.
pub fn write(page: &Page, title: &str) -> Vec<u8> {
    write_with(page, title, 2)
}

/// Como `write`, con las imágenes en `color_style` (0 negro, 1 grises, 2 color; sólo los grises las cambian).
pub fn write_with(page: &Page, title: &str, color_style: i32) -> Vec<u8> {
    let size = page.size.max(DVec2::ONE);
    // las imágenes, cada archivo una vez: objetos 6, 7...
    let mut names = std::collections::HashMap::new();
    let mut pictures = Vec::new();
    for g in &page.groups {
        for (path, _) in &g.pictures {
            if names.contains_key(path) {
                continue;
            }
            if let Some(p) = picture(path, color_style) {
                names.insert(path.clone(), format!("Im{}", pictures.len() + 1));
                pictures.push(p);
            }
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = z.write_all(content(page, &names).as_bytes());
    let stream = z.finish().unwrap_or_default();
    // el título como cadena de PDF: ( ) y \ con escape, sólo lo que cabe en Latin-1
    let title: String = title.chars().filter(|c| (*c as u32) < 256 && *c >= ' ').map(|c| if matches!(c, '(' | ')' | '\\') { format!("\\{c}") } else { c.to_string() }).collect();

    // los objetos van en orden fijo: 1 catálogo, 2 páginas, 3 página, 4 contenido, 5 información, 6.. imágenes
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    let mut object = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        let _ = write!(out, "{} 0 obj\n", offsets.len());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    object(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    object(&mut out, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let xobjects: String = (0..pictures.len()).map(|i| format!("/Im{} {} 0 R ", i + 1, i + 6)).collect();
    let resources = if pictures.is_empty() { "<< >>".to_string() } else { format!("<< /XObject << {xobjects}>> >>") };
    object(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents 4 0 R /Resources {resources} >>", n(size.x), n(size.y)).as_bytes());
    let mut body = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", stream.len()).into_bytes();
    body.extend_from_slice(&stream);
    body.extend_from_slice(b"\nendstream");
    object(&mut out, &body);
    object(&mut out, format!("<< /Title ({title}) /Producer (sumi-2d) >>").as_bytes());
    for (w, h, data) in &pictures {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        let _ = z.write_all(data);
        let packed = z.finish().unwrap_or_default();
        let mut body = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} /Filter /FlateDecode >>\nstream\n", packed.len()).into_bytes();
        body.extend_from_slice(&packed);
        body.extend_from_slice(b"\nendstream");
        object(&mut out, &body);
    }
    // la tabla xref con el desplazamiento de cada objeto, y el trailer
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for o in &offsets {
        let _ = write!(out, "{o:010} 00000 n \n");
    }
    let _ = write!(out, "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print::{Group, PageStroke};

    #[test]
    fn a_page_with_a_clipped_line() {
        let page = Page {
            size: DVec2::new(210.0, 297.0),
            groups: vec![Group {
                clip: Some((DVec2::new(10.0, 10.0), DVec2::new(100.0, 100.0))),
                fills: vec![(vec![[DVec2::ZERO, DVec2::X, DVec2::Y]], [255, 0, 0])],
                strokes: vec![PageStroke { points: vec![DVec2::ZERO, DVec2::new(25.4, 0.0)], rgb: [0, 0, 0], width: 0.35 }],
                pictures: vec![],
            }],
        };
        let c = content(&page, &Default::default());
        assert!(c.contains("re W n"));
        assert!(c.contains("0 0 m 72 0 l S"), "{c}");
        assert!(c.contains("1 0 0 rg"));
        let pdf = write(&page, "Test (1)");
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/MediaBox [0 0 595.276 841.89]"));
        assert!(text.contains("/Title (Test \\(1\\))"));
        // la xref apunta a los objetos (desplazamientos en bytes: se buscan en los bytes, no en el texto)
        let start: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(pdf[start..].starts_with(b"xref"));
        let entry = String::from_utf8_lossy(&pdf[start..]).lines().nth(3).unwrap()[..10].to_string();
        let first: usize = entry.parse().unwrap();
        assert!(pdf[first..].starts_with(b"1 0 obj"));
    }

    #[test]
    fn a_picture_is_embedded_on_its_corners() {
        let dir = std::env::temp_dir().join(format!("s2d-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.png");
        image::RgbImage::from_pixel(4, 2, image::Rgb([255, 0, 0])).save(&path).unwrap();
        let path = path.to_string_lossy().to_string();
        let corners = [DVec2::new(10.0, 10.0), DVec2::new(50.0, 10.0), DVec2::new(50.0, 30.0), DVec2::new(10.0, 30.0)];
        let page = Page { size: DVec2::new(100.0, 100.0), groups: vec![Group { pictures: vec![(path.clone(), corners)], ..Default::default() }] };
        let pdf = write(&page, "Pic");
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Subtype /Image /Width 4 /Height 2"));
        assert!(text.contains("/XObject << /Im1 6 0 R >>"));
        let mut names = std::collections::HashMap::new();
        names.insert(path, "Im1".to_string());
        assert!(content(&page, &names).contains("q 113.386 0 0 56.693 28.346 28.346 cm /Im1 Do Q"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
