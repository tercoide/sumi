//! Archivos SVG como dibujos (el `SvgImport` de Gambas): la geometría de líneas, polilíneas, polígonos, rectángulos,
//! círculos, elipses y trayectos pasa a entidades en el Model; el texto, las imágenes, los rellenos, los degradados,
//! `<use>` y el `<style>` de CSS se dejan fuera. El SVG tiene Y hacia abajo: se invierte y el origen es la esquina
//! inferior izquierda del viewBox. Con unidades absolutas en width / height el resultado queda en mm, si no una unidad
//! de SVG es una unidad del dibujo.
//!
//! LINE para un segmento solo; LWPOLYLINE para segmentos rectos y arcos circulares (bulges); una SPLINE cúbica
//! (exacta) para trayectos con curvas de Bézier o arcos elípticos; CIRCLE, o ELLIPSE cuando la transformación lo deforma.

use std::f64::consts::{PI, TAU};
use std::path::Path;

use glam::{DVec2, DVec3};
use roxmltree::Node;
use s2d_core::entity::{Circle, Ellipse, Entity, EntityKind, Line, LwPolyline, LwVertex, Spline};
use s2d_core::{Drawing, Handle};

// Una matriz afín 2D [a, b, c, d, e, f] como en SVG.
type Matrix = [f64; 6];

/// Un segmento del trayecto en construcción, en coordenadas del dibujo.
#[derive(Clone)]
enum Seg {
    Line([f64; 2]),
    /// c1, c2, final
    Cubic([f64; 6]),
    /// Un arco circular: su final, su bulge, y las cúbicas que son el mismo arco (para una spline)
    Bulge { to: [f64; 2], bulge: f64, cubics: Vec<f64> },
}

// El importador: el dibujo que se arma, la transformación vigente, el color y el trayecto en curso.
struct Importer {
    drw: Drawing,
    m: Matrix,
    color: i32,
    start: Option<[f64; 2]>,
    segs: Vec<Seg>,
    closed: bool,
}

/// Lee un archivo SVG a un dibujo nuevo.
pub fn load(path: &Path) -> Result<Drawing, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    read(&text)
}

/// Lee texto SVG a un dibujo nuevo.
pub fn read(text: &str) -> Result<Drawing, String> {
    let doc = roxmltree::Document::parse_with_options(text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if tag(root) != "svg" {
        return Err("Not an SVG file".into());
    }
    let mut im = Importer { drw: Drawing::blank(), m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], color: 0, start: None, segs: Vec::new(), closed: false };
    let m = root_matrix(root);
    im.read_node(root, m, "", "black", true);
    Ok(im.drw)
}

// El nombre del elemento en minúsculas, y el valor de un atributo ("" si falta).
fn tag<'a>(n: Node<'a, '_>) -> String {
    n.tag_name().name().to_lowercase()
}

fn attr<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    n.attribute(name).unwrap_or("")
}

/// Una propiedad de estilo: primero `style="..."`, luego el atributo.
fn get_style(n: Node, prop: &str) -> String {
    for item in attr(n, "style").split(';') {
        if let Some((k, v)) = item.split_once(':') {
            if k.trim().to_lowercase() == prop {
                return v.trim().to_lowercase();
            }
        }
    }
    attr(n, prop).trim().to_lowercase()
}

// ------------------------------------------------------------------------------------------------ números

fn skip_separators(s: &[u8], pos: &mut usize) {
    while *pos < s.len() && matches!(s[*pos], b' ' | b',' | b'\t' | b'\n' | b'\r') {
        *pos += 1;
    }
}

/// Un número desde `pos`: [+-] dígitos [. dígitos] [e [+-] dígitos] ("1.5.5" son dos números).
fn next_number(s: &[u8], pos: &mut usize) -> Result<f64, ()> {
    skip_separators(s, pos);
    let start = *pos;
    if *pos < s.len() && matches!(s[*pos], b'+' | b'-') {
        *pos += 1;
    }
    let (mut dot, mut exp, mut digits) = (false, false, false);
    while *pos < s.len() {
        let c = s[*pos];
        if c.is_ascii_digit() {
            digits = true;
        } else if c == b'.' && !dot && !exp {
            dot = true;
        } else if (c == b'e' || c == b'E') && digits && !exp && s.get(*pos + 1).is_some_and(|n| n.is_ascii_digit() || *n == b'+' || *n == b'-') {
            exp = true;
            if matches!(s[*pos + 1], b'+' | b'-') {
                *pos += 1;
            }
        } else {
            break;
        }
        *pos += 1;
    }
    if !digits {
        return Err(());
    }
    std::str::from_utf8(&s[start..*pos]).ok().and_then(|t| t.parse().ok()).ok_or(())
}

/// Las banderas de un arco pueden venir pegadas: "a1 1 0 01 2 3".
fn next_flag(s: &[u8], pos: &mut usize) -> bool {
    skip_separators(s, pos);
    *pos += 1;
    s.get(*pos - 1) == Some(&b'1')
}

/// Los números de una lista "1,2 3e2 -4".
fn numbers(text: &str) -> Vec<f64> {
    let s = text.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    loop {
        skip_separators(s, &mut pos);
        if pos >= s.len() {
            break;
        }
        if !b"+-.0123456789".contains(&s[pos]) {
            pos += 1;
            continue;
        }
        let start = pos;
        match next_number(s, &mut pos) {
            Ok(f) => out.push(f),
            Err(()) => pos = start + 1,
        }
    }
    out
}

/// Una longitud en unidades de SVG (la unidad se ignora; % es 0).
fn length(text: &str) -> f64 {
    let t = text.trim();
    if t.is_empty() || t.ends_with('%') {
        return 0.0;
    }
    let mut pos = 0;
    next_number(t.as_bytes(), &mut pos).unwrap_or(0.0)
}

/// Una longitud con unidad absoluta, en mm (0 sin ella, o con %).
fn length_mm(text: &str) -> f64 {
    let t = text.trim().to_lowercase();
    let mut pos = 0;
    let Ok(f) = next_number(t.as_bytes(), &mut pos) else { return 0.0 };
    match t[pos..].trim() {
        "mm" => f,
        "cm" => f * 10.0,
        "in" => f * 25.4,
        "pt" => f * 25.4 / 72.0,
        "pc" => f * 25.4 / 6.0,
        "px" => f * 25.4 / 96.0,
        _ => 0.0,
    }
}

// ------------------------------------------------------------------------------------------------ matrices

/// A * B: B se aplica primero.
fn mul(a: Matrix, b: Matrix) -> Matrix {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

// Interpreta el atributo transform: matrix, translate, scale, rotate, skewX, skewY, en orden.
fn parse_transform(s: &str) -> Matrix {
    let mut m: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    for item in s.split(')') {
        let Some(i) = item.find('(') else { continue };
        let name = item[..i].replace(',', "").trim().to_lowercase();
        let mut n = numbers(&item[i + 1..]);
        match name.as_str() {
            "matrix" if n.len() == 6 => m = mul(m, [n[0], n[1], n[2], n[3], n[4], n[5]]),
            "translate" => {
                if n.len() == 1 {
                    n.push(0.0);
                }
                if n.len() >= 2 {
                    m = mul(m, [1.0, 0.0, 0.0, 1.0, n[0], n[1]]);
                }
            }
            "scale" => {
                if n.len() == 1 {
                    n.push(n[0]);
                }
                if n.len() >= 2 {
                    m = mul(m, [n[0], 0.0, 0.0, n[1], 0.0, 0.0]);
                }
            }
            "rotate" if !n.is_empty() => {
                let a = n[0].to_radians();
                if n.len() >= 3 {
                    m = mul(m, [1.0, 0.0, 0.0, 1.0, n[1], n[2]]);
                }
                m = mul(m, [a.cos(), a.sin(), -a.sin(), a.cos(), 0.0, 0.0]);
                if n.len() >= 3 {
                    m = mul(m, [1.0, 0.0, 0.0, 1.0, -n[1], -n[2]]);
                }
            }
            "skewx" if !n.is_empty() => m = mul(m, [1.0, 0.0, n[0].to_radians().tan(), 1.0, 0.0, 0.0]),
            "skewy" if !n.is_empty() => m = mul(m, [1.0, n[0].to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            _ => {}
        }
    }
    m
}

/// La primera transformación: viewBox, unidades y Y invertida.
fn root_matrix(root: Node) -> Matrix {
    let mut vb = numbers(attr(root, "viewBox"));
    let (w, h) = (length(attr(root, "width")), length(attr(root, "height")));
    let (mm_w, mm_h) = (length_mm(attr(root, "width")), length_mm(attr(root, "height")));
    if vb.len() < 4 {
        vb = vec![0.0, 0.0, w, h];
    }
    if vb[2] <= 0.0 || vb[3] <= 0.0 {
        vb = vec![0.0; 4];
    }
    let (mut sx, mut sy) = (1.0, 1.0);
    if mm_w > 0.0 && vb[2] > 0.0 {
        sx = mm_w / vb[2];
    }
    if mm_h > 0.0 && vb[3] > 0.0 {
        sy = mm_h / vb[3];
    }
    if mm_w > 0.0 && mm_h == 0.0 {
        sy = sx;
    }
    if mm_h > 0.0 && mm_w == 0.0 {
        sx = sy;
    }
    [sx, 0.0, 0.0, -sy, -sx * vb[0], sy * (vb[1] + vb[3])]
}

/// El color SVG como índice de color CAD (0: negro o no reconocido).
fn color_to_cad(text: &str) -> i32 {
    let c = text.trim().to_lowercase();
    let (r, g, b);
    if let Some(hex) = c.strip_prefix('#') {
        let hex: String = if hex.len() == 3 { hex.chars().flat_map(|x| [x, x]).collect() } else { hex.to_string() };
        if hex.len() != 6 {
            return 0;
        }
        let Ok(v) = u32::from_str_radix(&hex, 16) else { return 0 };
        (r, g, b) = ((v >> 16) as i32 & 255, (v >> 8) as i32 & 255, v as i32 & 255);
    } else if let Some(rest) = c.strip_prefix("rgb(") {
        let n = numbers(rest);
        if n.len() < 3 {
            return 0;
        }
        let k = if c.contains('%') { 2.55 } else { 1.0 };
        (r, g, b) = ((n[0] * k) as i32, (n[1] * k) as i32, (n[2] * k) as i32);
    } else {
        return match c.as_str() {
            "red" => 1,
            "yellow" => 2,
            "lime" | "green" => 3,
            "cyan" | "aqua" => 4,
            "blue" => 5,
            "magenta" | "fuchsia" => 6,
            "white" => 7,
            "gray" | "grey" => 8,
            "silver" | "lightgray" | "lightgrey" => 9,
            _ => 0,
        };
    }
    if r < 16 && g < 16 && b < 16 {
        return 0;
    }
    let mut best = (f64::MAX, 0);
    for i in 1..=255 {
        let p = s2d_core::color::rgb(i);
        let d = ((r - p[0] as i32).pow(2) + (g - p[1] as i32).pow(2) + (b - p[2] as i32).pow(2)) as f64;
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1
}

// Aplica la transformación vigente a un punto.
impl Importer {
    fn apply(&self, x: f64, y: f64) -> [f64; 2] {
        let m = &self.m;
        [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
    }

    // Recorre un nodo: los grupos recursivamente (heredando trazo, relleno y transformación) y las formas se leen.
    fn read_node(&mut self, n: Node, mut m: Matrix, stroke: &str, fill: &str, is_root: bool) {
        let t = tag(n);
        if get_style(n, "display") == "none" {
            return;
        }
        let mut stroke = stroke.to_string();
        let mut fill = fill.to_string();
        let s = get_style(n, "stroke");
        if !s.is_empty() {
            stroke = s;
        }
        let s = get_style(n, "fill");
        if !s.is_empty() {
            fill = s;
        }
        let tr = attr(n, "transform");
        if !tr.is_empty() {
            m = mul(m, parse_transform(tr));
        }
        match t.as_str() {
            "svg" | "g" | "a" | "switch" => {
                if t == "svg" && !is_root {
                    m = mul(m, [1.0, 0.0, 0.0, 1.0, length(attr(n, "x")), length(attr(n, "y"))]);
                }
                for c in n.children().filter(|c| c.is_element()) {
                    self.read_node(c, m, &stroke, &fill, false);
                }
            }
            "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" => {
                if get_style(n, "visibility") == "hidden" {
                    return;
                }
                self.color = if !stroke.is_empty() && stroke != "none" {
                    color_to_cad(&stroke)
                } else if fill != "none" {
                    color_to_cad(&fill)
                } else {
                    0
                };
                self.m = m;
                self.read_shape(n, &t);
            }
            _ => {}
        }
    }

    // Una forma básica se convierte en trayecto (línea, polilínea, rectángulo con esquinas redondeadas) o en elipse.
    fn read_shape(&mut self, n: Node, t: &str) {
        match t {
            "path" => self.parse_path(attr(n, "d")),
            "line" => {
                self.path_move(length(attr(n, "x1")), length(attr(n, "y1")));
                self.path_line(length(attr(n, "x2")), length(attr(n, "y2")));
                self.path_flush();
            }
            "polyline" | "polygon" => {
                let p = numbers(attr(n, "points"));
                if p.len() < 4 {
                    return;
                }
                self.path_move(p[0], p[1]);
                for k in (2..p.len() - 1).step_by(2) {
                    self.path_line(p[k], p[k + 1]);
                }
                if t == "polygon" {
                    self.path_close();
                }
                self.path_flush();
            }
            "rect" => {
                let (x, y, w, h) = (length(attr(n, "x")), length(attr(n, "y")), length(attr(n, "width")), length(attr(n, "height")));
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                let (srx, sry) = (attr(n, "rx"), attr(n, "ry"));
                let (mut rx, mut ry) = (length(srx), length(sry));
                if srx.is_empty() {
                    rx = ry;
                }
                if sry.is_empty() {
                    ry = rx;
                }
                rx = rx.max(0.0).min(w / 2.0);
                ry = ry.max(0.0).min(h / 2.0);
                if rx == 0.0 || ry == 0.0 {
                    self.path_move(x, y);
                    self.path_line(x + w, y);
                    self.path_line(x + w, y + h);
                    self.path_line(x, y + h);
                } else {
                    self.path_move(x + rx, y);
                    self.path_line(x + w - rx, y);
                    self.path_arc(x + w - rx, y, rx, ry, 0.0, false, true, x + w, y + ry);
                    self.path_line(x + w, y + h - ry);
                    self.path_arc(x + w, y + h - ry, rx, ry, 0.0, false, true, x + w - rx, y + h);
                    self.path_line(x + rx, y + h);
                    self.path_arc(x + rx, y + h, rx, ry, 0.0, false, true, x, y + h - ry);
                    self.path_line(x, y + ry);
                    self.path_arc(x, y + ry, rx, ry, 0.0, false, true, x + rx, y);
                }
                self.path_close();
                self.path_flush();
            }
            "circle" => {
                let r = length(attr(n, "r"));
                if r > 0.0 {
                    self.add_ellipse(length(attr(n, "cx")), length(attr(n, "cy")), r, r);
                }
            }
            "ellipse" => {
                let (rx, ry) = (length(attr(n, "rx")), length(attr(n, "ry")));
                if rx > 0.0 && ry > 0.0 {
                    self.add_ellipse(length(attr(n, "cx")), length(attr(n, "cy")), rx, ry);
                }
            }
            _ => {}
        }
    }

    // Agrega una entidad al Model con el color del trazo (PorCapa si no hay).
    fn add(&mut self, kind: EntityKind) {
        let handle = self.drw.new_handle();
        let e = Entity {
            handle,
            layer: "0".into(),
            color: if self.color != 0 { self.color } else { 256 },
            line_width: s2d_core::lineweights::BY_LAYER,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        };
        if let Some(b) = self.drw.blocks.get_mut("*Model_Space") {
            b.entities.insert(Handle(handle.0), e);
        }
    }

    /// Un círculo o elipse entero (centro y radios en coordenadas SVG).
    fn add_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64) {
        let p = self.apply(cx, cy);
        let (u, v) = ([self.m[0] * rx, self.m[1] * rx], [self.m[2] * ry, self.m[3] * ry]);
        let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
        if (lu - lv).abs() < 1e-9 * lu && (u[0] * v[0] + u[1] * v[1]).abs() < 1e-9 * (u[0] * u[0] + u[1] * u[1]) {
            self.add(EntityKind::Circle(Circle { center: DVec3::new(p[0], p[1], 0.0), radius: lu }));
            return;
        }
        // los ejes de la elipse imagen: p(t) = centro + u cos t + v sin t, el mayor en t0
        let t0 = 0.5 * (2.0 * (u[0] * v[0] + u[1] * v[1])).atan2((u[0] * u[0] + u[1] * u[1]) - (v[0] * v[0] + v[1] * v[1]));
        let mut mj = [u[0] * t0.cos() + v[0] * t0.sin(), u[1] * t0.cos() + v[1] * t0.sin()];
        let mut mn = [-u[0] * t0.sin() + v[0] * t0.cos(), -u[1] * t0.sin() + v[1] * t0.cos()];
        if mn[0].hypot(mn[1]) > mj[0].hypot(mj[1]) {
            std::mem::swap(&mut mj, &mut mn);
        }
        let major = mj[0].hypot(mj[1]);
        if major == 0.0 {
            return;
        }
        self.add(EntityKind::Ellipse(Ellipse { center: DVec3::new(p[0], p[1], 0.0), major_axis: DVec3::new(mj[0], mj[1], 0.0), ratio: mn[0].hypot(mn[1]) / major, start_param: 0.0, end_param: TAU }));
    }

    // -------------------------------------------------------------------------------------------- trayectos

    // El atributo `d` de un trayecto: un autómata de comandos M L H V C S Q T A Z (mayúscula absoluto, minúscula relativo).
    fn parse_path(&mut self, d: &str) {
        let s = d.as_bytes();
        let mut pos = 0usize;
        let (mut cmd, mut prev) = (0u8, 0u8);
        let (mut x, mut y, mut sx, mut sy) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let (mut c2x, mut c2y, mut qx, mut qy) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let mut open = false;
        let ok = (|| -> Result<(), ()> {
            loop {
                skip_separators(s, &mut pos);
                if pos >= s.len() {
                    break;
                }
                if b"MmLlHhVvCcSsQqTtAaZz".contains(&s[pos]) {
                    cmd = s[pos];
                    pos += 1;
                } else if cmd == 0 {
                    break;
                } else if cmd == b'M' {
                    cmd = b'L';
                } else if cmd == b'm' {
                    cmd = b'l';
                } else if cmd.to_ascii_uppercase() == b'Z' {
                    break;
                }
                let rel = cmd.is_ascii_lowercase();
                let up = cmd.to_ascii_uppercase();
                if !open && up != b'M' && up != b'Z' {
                    self.path_move(x, y);
                    sx = x;
                    sy = y;
                    open = true;
                }
                let off = |v: f64, base: f64| if rel { v + base } else { v };
                match up {
                    b'M' => {
                        let x1 = off(next_number(s, &mut pos)?, x);
                        let y1 = off(next_number(s, &mut pos)?, y);
                        self.path_flush();
                        self.path_move(x1, y1);
                        open = true;
                        (x, y, sx, sy) = (x1, y1, x1, y1);
                    }
                    b'L' | b'H' | b'V' => {
                        let (mut x1, mut y1) = (x, y);
                        match up {
                            b'L' => {
                                x1 = off(next_number(s, &mut pos)?, x);
                                y1 = off(next_number(s, &mut pos)?, y);
                            }
                            b'H' => x1 = off(next_number(s, &mut pos)?, x),
                            _ => y1 = off(next_number(s, &mut pos)?, y),
                        }
                        self.path_line(x1, y1);
                        (x, y) = (x1, y1);
                    }
                    b'C' | b'S' => {
                        let (x1, y1);
                        if up == b'C' {
                            x1 = off(next_number(s, &mut pos)?, x);
                            y1 = off(next_number(s, &mut pos)?, y);
                        } else if prev != 0 && b"CS".contains(&prev.to_ascii_uppercase()) {
                            x1 = 2.0 * x - c2x;
                            y1 = 2.0 * y - c2y;
                        } else {
                            (x1, y1) = (x, y);
                        }
                        let x2 = off(next_number(s, &mut pos)?, x);
                        let y2 = off(next_number(s, &mut pos)?, y);
                        let x3 = off(next_number(s, &mut pos)?, x);
                        let y3 = off(next_number(s, &mut pos)?, y);
                        self.path_cubic(x1, y1, x2, y2, x3, y3);
                        (c2x, c2y, x, y) = (x2, y2, x3, y3);
                    }
                    b'Q' | b'T' => {
                        let (x1, y1);
                        if up == b'Q' {
                            x1 = off(next_number(s, &mut pos)?, x);
                            y1 = off(next_number(s, &mut pos)?, y);
                        } else if prev != 0 && b"QT".contains(&prev.to_ascii_uppercase()) {
                            x1 = 2.0 * x - qx;
                            y1 = 2.0 * y - qy;
                        } else {
                            (x1, y1) = (x, y);
                        }
                        let x3 = off(next_number(s, &mut pos)?, x);
                        let y3 = off(next_number(s, &mut pos)?, y);
                        self.path_cubic(x + 2.0 / 3.0 * (x1 - x), y + 2.0 / 3.0 * (y1 - y), x3 + 2.0 / 3.0 * (x1 - x3), y3 + 2.0 / 3.0 * (y1 - y3), x3, y3);
                        (qx, qy, x, y) = (x1, y1, x3, y3);
                    }
                    b'A' => {
                        let rx = next_number(s, &mut pos)?;
                        let ry = next_number(s, &mut pos)?;
                        let phi = next_number(s, &mut pos)?;
                        let large = next_flag(s, &mut pos);
                        let sweep = next_flag(s, &mut pos);
                        let x3 = off(next_number(s, &mut pos)?, x);
                        let y3 = off(next_number(s, &mut pos)?, y);
                        self.path_arc(x, y, rx, ry, phi, large, sweep, x3, y3);
                        (x, y) = (x3, y3);
                    }
                    b'Z' => {
                        self.path_close();
                        self.path_flush();
                        open = false;
                        (x, y) = (sx, sy);
                    }
                    _ => break,
                }
                prev = cmd;
            }
            Ok(())
        })();
        // datos mal formados: se conserva lo leído
        let _ = ok;
        self.path_flush();
    }

    // Las operaciones de trayecto: mover (cierra el anterior), línea, cúbica y cierre.
    fn path_move(&mut self, x: f64, y: f64) {
        self.path_flush();
        self.start = Some(self.apply(x, y));
    }

    fn path_line(&mut self, x: f64, y: f64) {
        if self.start.is_none() {
            self.path_move(x, y);
        }
        let p = self.apply(x, y);
        self.segs.push(Seg::Line(p));
    }

    fn path_cubic(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) {
        if self.start.is_none() {
            return;
        }
        let (a, b, c) = (self.apply(x1, y1), self.apply(x2, y2), self.apply(x, y));
        self.segs.push(Seg::Cubic([a[0], a[1], b[0], b[1], c[0], c[1]]));
    }

    /// Un arco elíptico de SVG de (x0, y0) a (x, y) (notas de implementación de SVG F.6.5).
    #[allow(clippy::too_many_arguments)]
    fn path_arc(&mut self, x0: f64, y0: f64, mut rx: f64, mut ry: f64, phi_deg: f64, large: bool, sweep: bool, x: f64, y: f64) {
        if self.start.is_none() || (x0 == x && y0 == y) {
            return;
        }
        rx = rx.abs();
        ry = ry.abs();
        if rx == 0.0 || ry == 0.0 {
            self.path_line(x, y);
            return;
        }
        let phi = phi_deg.to_radians();
        let (cphi, sphi) = (phi.cos(), phi.sin());
        let x1p = cphi * (x0 - x) / 2.0 + sphi * (y0 - y) / 2.0;
        let y1p = -sphi * (x0 - x) / 2.0 + cphi * (y0 - y) / 2.0;
        let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
        if lambda > 1.0 {
            rx *= lambda.sqrt();
            ry *= lambda.sqrt();
        }
        let mut f = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p) / (rx * rx * y1p * y1p + ry * ry * x1p * x1p);
        if f < 0.0 {
            f = 0.0;
        }
        f = f.sqrt();
        if large == sweep {
            f = -f;
        }
        let cxp = f * rx * y1p / ry;
        let cyp = -f * ry * x1p / rx;
        let cx = cphi * cxp - sphi * cyp + (x0 + x) / 2.0;
        let cy = sphi * cxp + cphi * cyp + (y0 + y) / 2.0;
        let (ux, uy) = ((x1p - cxp) / rx, (y1p - cyp) / ry);
        let (vx, vy) = ((-x1p - cxp) / rx, (-y1p - cyp) / ry);
        let th1 = uy.atan2(ux);
        let mut dth = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        if !sweep && dth > 0.0 {
            dth -= TAU;
        }
        if sweep && dth < 0.0 {
            dth += TAU;
        }
        let n = ((dth.abs() / (PI / 2.0) - 1e-9).ceil() as usize).max(1);
        let ep = |im: &Importer, u: f64, v: f64| im.apply(cx + rx * cphi * u - ry * sphi * v, cy + rx * sphi * u + ry * cphi * v);
        let mut cubics: Vec<f64> = Vec::new();
        for i in 0..n {
            let t1 = th1 + dth * i as f64 / n as f64;
            let t2 = th1 + dth * (i + 1) as f64 / n as f64;
            let k = 4.0 / 3.0 * ((t2 - t1) / 4.0).tan();
            cubics.extend(ep(self, t1.cos() - k * t1.sin(), t1.sin() + k * t1.cos()));
            cubics.extend(ep(self, t2.cos() + k * t2.sin(), t2.sin() - k * t2.cos()));
            if i == n - 1 {
                cubics.extend(self.apply(x, y));
            } else {
                cubics.extend(ep(self, t2.cos(), t2.sin()));
            }
        }
        // un arco circular que la transformación mantiene circular va como bulge
        let m = &self.m;
        let det = m[0] * m[3] - m[1] * m[2];
        let (n1, n2) = (m[0] * m[0] + m[1] * m[1], m[2] * m[2] + m[3] * m[3]);
        let similarity = (n1 - n2).abs() <= 1e-9 * (n1 + n2) && (m[0] * m[2] + m[1] * m[3]).abs() <= 1e-9 * (n1 + n2);
        if (rx - ry).abs() <= 1e-9 * rx && similarity {
            let to = self.apply(x, y);
            let sgn = if det > 0.0 { 1.0 } else if det < 0.0 { -1.0 } else { 0.0 };
            self.segs.push(Seg::Bulge { to, bulge: (dth / 4.0).tan() * sgn, cubics });
        } else {
            for c in cubics.chunks(6) {
                self.segs.push(Seg::Cubic([c[0], c[1], c[2], c[3], c[4], c[5]]));
            }
        }
    }

    // El punto final de un segmento.
    fn end_point(s: &Seg) -> [f64; 2] {
        match s {
            Seg::Line(p) => *p,
            Seg::Cubic(c) => [c[4], c[5]],
            Seg::Bulge { to, .. } => *to,
        }
    }

    fn path_close(&mut self) {
        let (Some(start), Some(last)) = (self.start, self.segs.last()) else { return };
        let end = Self::end_point(last);
        let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (1.0 + a.abs());
        if !(same(end[0], start[0]) && same(end[1], start[1])) {
            self.segs.push(Seg::Line(start));
        }
        self.closed = true;
    }

    /// El subtrayecto acumulado se vuelve una entidad.
    fn path_flush(&mut self) {
        if let (Some(start), false) = (self.start, self.segs.is_empty()) {
            let curves = self.segs.iter().any(|s| matches!(s, Seg::Cubic(_)));
            if !curves && !self.closed && self.segs.len() == 1 && matches!(self.segs[0], Seg::Line(_)) {
                let end = Self::end_point(&self.segs[0]);
                self.add(EntityKind::Line(Line { start: DVec3::new(start[0], start[1], 0.0), end: DVec3::new(end[0], end[1], 0.0) }));
            } else if !curves {
                // el bulge de cada vértice es el del segmento que empieza en él
                let mut n = self.segs.len();
                if self.closed {
                    n -= 1;
                }
                let mut vertices = Vec::new();
                for i in 0..=n {
                    let at = if i == 0 { start } else { Self::end_point(&self.segs[i - 1]) };
                    let bulge = match self.segs.get(i) {
                        Some(Seg::Bulge { bulge, .. }) => *bulge,
                        _ => 0.0,
                    };
                    vertices.push(LwVertex { at: DVec2::new(at[0], at[1]), bulge, ..Default::default() });
                }
                self.add(EntityKind::LwPolyline(LwPolyline { vertices, closed: self.closed, elevation: 0.0, constant_width: 0.0 }));
            } else {
                // una SPLINE cúbica: cada segmento como una Bézier, los nudos con multiplicidad 3
                let mut ctrl = start.to_vec();
                for s in &self.segs {
                    match s {
                        Seg::Line(p) => {
                            let (x0, y0) = (ctrl[ctrl.len() - 2], ctrl[ctrl.len() - 1]);
                            ctrl.extend([x0 + (p[0] - x0) / 3.0, y0 + (p[1] - y0) / 3.0, x0 + (p[0] - x0) * 2.0 / 3.0, y0 + (p[1] - y0) * 2.0 / 3.0, p[0], p[1]]);
                        }
                        Seg::Cubic(c) => ctrl.extend(c),
                        Seg::Bulge { cubics, .. } => ctrl.extend(cubics),
                    }
                }
                self.add_spline(&ctrl);
            }
        }
        self.start = None;
        self.segs.clear();
        self.closed = false;
    }

    // Una spline cúbica con puntos de control encadenados de a 3 (nudos con multiplicidad 3, extremos fijos).
    fn add_spline(&mut self, ctrl: &[f64]) {
        let pts = ctrl.len() / 2;
        if pts < 4 {
            return;
        }
        let beziers = (pts - 1) / 3;
        let mut knots = vec![0.0; 4];
        for k in 1..beziers {
            knots.extend([k as f64; 3]);
        }
        knots.extend([beziers as f64; 4]);
        self.add(EntityKind::Spline(Spline {
            degree: 3,
            flags: 8,
            knots,
            knot_tolerance: 1e-7,
            control_points: ctrl.chunks(2).map(|c| DVec3::new(c[0], c[1], 0.0)).collect(),
            control_tolerance: 1e-7,
            weights: Vec::new(),
            fit_points: Vec::new(),
            fit_tolerance: 1e-6,
            start_tangent: None,
            end_tangent: None,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(d: &Drawing) -> Vec<EntityKind> {
        d.blocks["*Model_Space"].entities.values().map(|e| e.kind.clone()).collect()
    }

    #[test]
    fn shapes_become_entities_with_y_up_and_mm() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 100 50">
            <line x1="0" y1="0" x2="10" y2="0" stroke="red"/>
            <rect x="10" y="10" width="20" height="10"/>
            <circle cx="50" cy="25" r="5"/>
            <ellipse cx="80" cy="25" rx="10" ry="5"/>
            <path d="M0 50 L 10 40 A 5 5 0 0 1 20 40 Z"/>
            <path d="M0 0 C 10 0 20 10 30 10"/>
        </svg>"##;
        let d = read(svg).unwrap();
        let k = kinds(&d);
        assert_eq!(k.len(), 6);
        // la línea: Y invertida, el origen abajo a la izquierda, roja
        let EntityKind::Line(l) = &k[0] else { panic!() };
        assert_eq!((l.start.y, l.end.x), (50.0, 10.0));
        assert_eq!(d.blocks["*Model_Space"].entities.values().next().unwrap().color, 1);
        // el rectángulo: una polilínea cerrada de cuatro
        let EntityKind::LwPolyline(r) = &k[1] else { panic!() };
        assert!(r.closed && r.vertices.len() == 4);
        assert!(matches!(&k[2], EntityKind::Circle(c) if (c.radius - 5.0).abs() < 1e-9 && (c.center.y - 25.0).abs() < 1e-9));
        assert!(matches!(&k[3], EntityKind::Ellipse(e) if (e.ratio - 0.5).abs() < 1e-9));
        // el trayecto con un arco circular: una polilínea cerrada con un bulge (media circunferencia: tan(pi/4) = 1, espejado por la inversión)
        let EntityKind::LwPolyline(p) = &k[4] else { panic!() };
        assert!(p.closed && p.vertices.iter().any(|v| (v.bulge.abs() - 1.0).abs() < 1e-9));
        // la Bézier: una spline de una pieza
        let EntityKind::Spline(s) = &k[5] else { panic!() };
        assert_eq!((s.control_points.len(), s.knots.len()), (4, 8));
    }

    #[test]
    fn without_units_a_unit_is_a_unit_and_garbage_is_refused() {
        let d = read(r#"<svg viewBox="0 0 10 10"><polyline points="0,0 5,5 10,0"/></svg>"#).unwrap();
        assert!(matches!(&kinds(&d)[0], EntityKind::LwPolyline(p) if p.vertices.len() == 3 && p.vertices[0].at.y == 10.0));
        assert!(read("<html/>").is_err());
        // un trayecto mal formado conserva lo leído
        let d = read(r#"<svg><path d="M0 0 L 5 5 L x"/></svg>"#).unwrap();
        assert_eq!(kinds(&d).len(), 1);
    }

    #[test]
    fn a_deforming_transform_makes_a_circle_an_ellipse() {
        let d = read(r#"<svg><circle cx="0" cy="0" r="5" transform="scale(2 1)"/></svg>"#).unwrap();
        assert!(matches!(&kinds(&d)[0], EntityKind::Ellipse(e) if (e.ratio - 0.5).abs() < 1e-9));
    }
}
