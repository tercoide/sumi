//! Lo que dibuja la pantalla: cada entidad como tiras de líneas en coordenadas del mundo con su color (el
//! `MakePolyLine` de Gambas), los INSERT y las cotas a través de sus bloques.
//!
//! Los colores se resuelven como en Gambas: 256 PorCapa toma el de la capa, 0 PorBloque el del INSERT, y una
//! entidad de la capa "0" dentro de un bloque toma la capa del INSERT. Las entidades en capas ocultas o congeladas
//! se omiten.
//!
//! Los textos se dibujan con las fuentes LFF (`text_layout`). Todavía no se dibujan: los marcadores de punto.

use std::f64::consts::TAU;

use glam::{DAffine2, DVec2};

use crate::lineweights;
use crate::entity::{Arc, HatchEdge, LwVertex, MLine, MLineVertex, Spline};
use crate::{color, text_layout, Drawing, Entity, EntityKind, Handle};

/// Un trazo: puntos conectados en coordenadas del mundo, su color, y la entidad del bloque mostrado de la que
/// viene (las partes de un INSERT pertenecen al INSERT).
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub points: Vec<DVec2>,
    pub rgb: [u8; 3],
    pub owner: Handle,
    /// Ancho de línea en mm (PorCapa / PorBloque / Por defecto ya resueltos)
    pub width: f64,
    /// La plumilla de su color en mm, usada en papel en lugar de `width`; 0 ninguna
    pub pen: f64,
}

/// Un área rellena como triángulos, su color y su entidad.
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    pub triangles: Vec<[DVec2; 3]>,
    pub rgb: [u8; 3],
    pub owner: Handle,
}

/// Todo lo que dibuja un bloque.
#[derive(Debug, Clone, Default)]
pub struct Shapes {
    pub strokes: Vec<Stroke>,
    pub fills: Vec<Fill>,
    /// POINT: un píxel cada uno, sea cual sea el zoom (Gambas los dibuja como puntos de GL)
    pub dots: Vec<Dot>,
    /// IMAGE: sus imágenes, dibujadas debajo de todo lo demás (Gambas las dibuja primero)
    pub pictures: Vec<Picture>,
}

/// La imagen de una IMAGE donde se dibuja: su archivo y sus esquinas, desde la inferior izquierda (el primer píxel
/// del archivo de su última fila) en sentido antihorario en el marco propio de la imagen.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub path: String,
    pub corners: [DVec2; 4],
    pub owner: Handle,
}

/// Una entidad POINT donde se dibuja.
#[derive(Debug, Clone, PartialEq)]
pub struct Dot {
    pub at: DVec2,
    pub rgb: [u8; 3],
    pub owner: Handle,
}

/// Paso angular de arcos y curvas: 64 segmentos por vuelta (la densidad de arcos de Gambas depende del largo; esto
/// basta para una primera vista y luego se refina con el zoom).
const STEP: f64 = TAU / 64.0;

/// Cuántos niveles se anidan los INSERT antes de rendirse (un bloque que se inserta a sí mismo).
const MAX_DEPTH: usize = 16;

/// Lo que dibujan las entidades de un bloque (normalmente el de una hoja), en coordenadas del mundo.
pub fn shapes(drw: &Drawing, block: &str) -> Shapes {
    shapes_hiding(drw, block, &[])
}

/// Lo que dibuja un bloque omitiendo además las capas nombradas en `hidden` (las capas congeladas de un viewport).
pub fn shapes_hiding(drw: &Drawing, block: &str, hidden: &[String]) -> Shapes {
    let mut out = Shapes::default();
    if let Some(b) = drw.blocks.get(block) {
        for e in b.entities.values() {
            let ctx = Ctx { transform: DAffine2::IDENTITY, color: 7, layer: "0", line_type: "CONTINUOUS", width: lineweights::default_width(), owner: e.handle, hidden };
            entity(drw, e, &ctx, 0, &mut out);
        }
    }
    out
}

/// Sólo los trazos.
pub fn strokes(drw: &Drawing, block: &str) -> Vec<Stroke> {
    shapes(drw, block).strokes
}

/// Lo que dibuja una entidad de una hoja omitiendo las capas de `hidden` (como `shapes_hiding`, para una entidad).
pub fn entity_shapes_hiding(drw: &Drawing, e: &Entity, hidden: &[String], out: &mut Shapes) {
    let ctx = Ctx { transform: DAffine2::IDENTITY, color: 7, layer: "0", line_type: "CONTINUOUS", width: lineweights::default_width(), owner: e.handle, hidden };
    entity(drw, e, &ctx, 0, out);
}

/// Lo que dibuja una entidad (una entidad en edición, mostrada antes de ponerla en el dibujo).
pub fn entity_shapes(drw: &Drawing, e: &Entity) -> Shapes {
    let mut out = Shapes::default();
    let ctx = Ctx { transform: DAffine2::IDENTITY, color: 7, layer: "0", line_type: "CONTINUOUS", width: lineweights::default_width(), owner: e.handle, hidden: &[] };
    entity(drw, e, &ctx, 0, &mut out);
    out
}

/// Lo que un INSERT pasa a las entidades de su bloque.
struct Ctx<'a> {
    transform: DAffine2,
    /// El índice de color del INSERT, para PorBloque
    color: i32,
    /// La capa del INSERT, para las entidades de la capa "0"
    layer: &'a str,
    /// El tipo de línea del INSERT, para BYBLOCK
    line_type: &'a str,
    /// El ancho del INSERT (centésimas de mm), para PorBloque
    width: i32,
    /// La entidad del bloque mostrado que se está dibujando
    owner: Handle,
    /// Capas omitidas además de las ocultas y congeladas
    hidden: &'a [String],
}

// Dibuja una entidad en `out`: resuelve su capa, color, ancho y tipo de línea, y según su género agrega trazos,
// rellenos, puntos o imágenes (un INSERT o una cota recurren a las entidades de su bloque).
fn entity(drw: &Drawing, e: &Entity, ctx: &Ctx, depth: usize, out: &mut Shapes) {
    if !e.visible {
        return;
    }
    // la capa efectiva: una entidad de la capa "0" dentro de un bloque toma la del INSERT; las capas ocultas se omiten
    let layer_name = if e.layer == "0" && depth > 0 { ctx.layer } else { e.layer.as_str() };
    let layer = drw.layers.get(layer_name);
    if layer.is_some_and(|l| !l.visible || l.frozen) || ctx.hidden.iter().any(|h| h.eq_ignore_ascii_case(layer_name)) {
        return;
    }
    // el color: PorCapa toma el de la capa, PorBloque el del INSERT
    let index = match e.color {
        256 => layer.map_or(7, |l| l.color),
        0 => ctx.color,
        c => c,
    };
    let rgb = color::rgb(index);
    // el ancho: el de la entidad, el de su capa (PorCapa) o el del INSERT (PorBloque); Por defecto es 0.25 mm
    let width_code = match e.line_width {
        lineweights::BY_LAYER => layer.map_or(lineweights::BY_DEFAULT, |l| l.line_width),
        lineweights::BY_BLOCK => ctx.width,
        w => w,
    };
    let width_code = if width_code < 0 { lineweights::default_width() } else { width_code };
    let width = width_code as f64 / 100.0;
    let pen = crate::plot_pens::pen(&drw.plot_pens, index);
    let owner = ctx.owner;
    let transform = ctx.transform;
    // `fill` agrega un relleno ya llevado al mundo por la transformación del INSERT
    let fill = |tris: Vec<[DVec2; 3]>, out: &mut Shapes| {
        if !tris.is_empty() {
            out.fills.push(Fill { triangles: tris.into_iter().map(|t| t.map(|p| transform.transform_point2(p))).collect(), rgb, owner });
        }
    };
    // el tipo de línea: el de la entidad, el de su capa (PORCAPA) o el del INSERT (PORBLOQUE)
    let line_type: &str = match e.line_type.to_ascii_uppercase().as_str() {
        "BYLAYER" | "" => layer.map_or("CONTINUOUS", |l| l.line_type.as_str()),
        "BYBLOCK" => ctx.line_type,
        _ => e.line_type.as_str(),
    };
    let dashes: Vec<f64> = drw
        .line_types
        .get(&line_type.to_ascii_uppercase())
        .map(|lt| lt.dashes.iter().map(|d| d * drw.settings.line_type_scale * e.line_type_scale).collect())
        .unwrap_or_default();
    // los textos y rellenos nunca van a trazos; `push` sí aplica el tipo de línea (`dashed`)
    let solid = |pts: Vec<DVec2>, out: &mut Shapes| {
        if pts.len() > 1 {
            out.strokes.push(Stroke { points: pts.into_iter().map(|p| transform.transform_point2(p)).collect(), rgb, owner, width, pen });
        }
    };
    let mut push = |pts: Vec<DVec2>| {
        for piece in dashed(pts, &dashes) {
            if piece.len() > 1 {
                out.strokes.push(Stroke { points: piece.into_iter().map(|p| transform.transform_point2(p)).collect(), rgb, owner, width, pen });
            }
        }
    };
    // cada género da sus trazos
    match &e.kind {
        EntityKind::Line(l) => push(vec![l.start.truncate(), l.end.truncate()]),
        EntityKind::Ray(r) => {
            let d = (r.through - r.base).truncate().normalize_or(DVec2::X);
            push(vec![r.base.truncate(), r.base.truncate() + d * 1e6]);
        }
        EntityKind::Circle(c) => push(arc_points(c.center.truncate(), c.radius, 0.0, TAU)),
        EntityKind::Arc(a) => push(arc(a)),
        EntityKind::Ellipse(el) => {
            let major = el.major_axis.truncate();
            let minor = DVec2::new(-major.y, major.x) * el.ratio;
            let (s, mut end) = (el.start_param, el.end_param);
            while end <= s {
                end += TAU;
            }
            let n = ((end - s) / STEP).ceil().max(4.0) as usize;
            push((0..=n).map(|i| {
                let t = s + (end - s) * i as f64 / n as f64;
                el.center.truncate() + major * t.cos() + minor * t.sin()
            }).collect());
        }
        EntityKind::LwPolyline(p) => push(bulged(&p.vertices, p.closed)),
        EntityKind::Polyline(p) => {
            if p.flags & (16 | 64) != 0 {
                // mallas: las posiciones de sus vértices como un alambre, aparte los registros de caras (se dibujarán como caras luego)
                let pts: Vec<DVec2> = p.vertices.iter().filter(|v| v.flags & 64 == 0 || v.flags & 128 == 0).map(|v| v.at.truncate()).collect();
                push(pts);
            } else {
                let verts: Vec<LwVertex> = p.vertices.iter().map(|v| LwVertex { at: v.at.truncate(), bulge: v.bulge, ..Default::default() }).collect();
                push(bulged(&verts, p.closed()));
            }
        }
        EntityKind::Spline(sp) => push(spline_points(sp)),
        EntityKind::Solid(s) => {
            // orden DXF: la 3.ª y la 4.ª esquina se cruzan; un SOLID va relleno
            let c = s.corners.map(|p| p.truncate());
            push(vec![c[0], c[1], c[3], c[2], c[0]]);
            let mut f = Shapes::default();
            fill(vec![[c[0], c[1], c[2]], [c[1], c[3], c[2]]], &mut f);
            out.fills.extend(f.fills);
        }
        EntityKind::Face3d(f) => {
            let c = f.corners.map(|p| p.truncate());
            push(vec![c[0], c[1], c[2], c[3], c[0]]);
        }
        EntityKind::Hatch(h) => {
            let loops: Vec<Vec<DVec2>> = h.loops.iter().map(|l| l.edges.iter().flat_map(hatch_edge).collect()).collect();
            if h.solid {
                let mut f = Shapes::default();
                fill(triangulate(&loops), &mut f);
                out.fills.extend(f.fills);
            } else {
                // las líneas del patrón; sin patrón (o demasiado denso para dibujarlo), el contorno
                let mut f = Shapes::default();
                match pattern_lines(&loops, &h.pattern_lines) {
                    Some(lines) => lines.into_iter().for_each(|l| solid(l, &mut f)),
                    None => loops.into_iter().for_each(|l| solid(l, &mut f)),
                }
                out.strokes.extend(f.strokes);
            }
        }
        EntityKind::MLine(m) => {
            for line in mline_lines(drw, m) {
                push(line);
            }
        }
        EntityKind::Image(img) => {
            let (o, u, v) = (img.at.truncate(), img.u.truncate() * img.width_px as f64, img.v.truncate() * img.height_px as f64);
            if !img.path.is_empty() {
                let t = |p: DVec2| ctx.transform.transform_point2(p);
                out.pictures.push(Picture { path: img.path.clone(), corners: [t(o), t(o + u), t(o + u + v), t(o + v)], owner: ctx.owner });
            }
            push(vec![o, o + u, o + u + v, o + v, o]);
        }
        EntityKind::Viewport(v) => {
            if v.id != 1 {
                push(vec![v.min, DVec2::new(v.max.x, v.min.y), v.max, DVec2::new(v.min.x, v.max.y), v.min]);
            }
        }
        // un INSERT: su bloque se dibuja una vez por cada celda (filas y columnas de un MINSERT)
        EntityKind::Insert(i) | EntityKind::Table(i) => {
            if depth >= MAX_DEPTH {
                return;
            }
            let Some(block) = drw.blocks.get(&i.block) else { return };
            let inner_layer = if e.layer == "0" && depth > 0 { ctx.layer } else { e.layer.as_str() };
            for row in 0..i.rows.max(1) {
                for col in 0..i.columns.max(1) {
                    let offset = DVec2::new(col as f64 * i.column_spacing, row as f64 * i.row_spacing);
                    let local = DAffine2::from_translation(i.at.truncate())
                        * DAffine2::from_angle(i.rotation)
                        * DAffine2::from_translation(offset)
                        * DAffine2::from_scale(i.scale.truncate())
                        * DAffine2::from_translation(-block.base.truncate());
                    let inner = Ctx { transform: ctx.transform * local, color: index, layer: inner_layer, line_type, width: width_code, owner: ctx.owner, hidden: ctx.hidden };
                    for be in block.entities.values() {
                        entity(drw, be, &inner, depth + 1, out);
                    }
                }
            }
            // sus ATTRIB están donde los pone el archivo, en el marco propio del INSERT
            let attribs = Ctx { transform: ctx.transform, color: index, layer: inner_layer, line_type, width: width_code, owner: ctx.owner, hidden: ctx.hidden };
            for a in &i.attribs {
                entity(drw, a, &attribs, depth + 1, out);
            }
        }
        EntityKind::Dimension(d) => {
            // su bloque ya está en coordenadas del mundo
            if let Some(block) = drw.blocks.get(&d.block) {
                let inner = Ctx { transform: ctx.transform, color: index, layer: layer_name, line_type, width: width_code, owner: ctx.owner, hidden: ctx.hidden };
                for be in block.entities.values() {
                    if depth < MAX_DEPTH {
                        entity(drw, be, &inner, depth + 1, out);
                    }
                }
            }
        }
        // sus líneas, flecha y texto, armados desde sus datos, como el bloque de una cota
        EntityKind::Leader(_) | EntityKind::MultiLeader(_) => {
            let inner = Ctx { transform: ctx.transform, color: index, layer: layer_name, line_type, width: width_code, owner: ctx.owner, hidden: ctx.hidden };
            for part in crate::dimension::leader_parts(drw, e) {
                entity(drw, &part, &inner, depth + 1, out);
            }
        }
        // un texto: trazos de LFF y letras rellenas de TTF
        EntityKind::MText(m) => {
            let mut f = Shapes::default();
            let text = text_layout::mtext_shapes(m, style_font(drw, &m.content.style));
            for s in text.strokes {
                solid(s, &mut f);
            }
            for letter in text.letters {
                fill(triangulate(&letter), &mut f);
            }
            out.strokes.extend(f.strokes);
            out.fills.extend(f.fills);
        }
        // un ATTDEF muestra su etiqueta donde está definido (en un bloque, se muestran los ATTRIB del INSERT)
        EntityKind::Attdef(a) if depth == 0 && a.flags & 1 == 0 => {
            let mut m = a.to_mtext();
            m.content.load(&a.tag, true);
            let mut f = Shapes::default();
            let text = text_layout::mtext_shapes(&m, style_font(drw, &m.content.style));
            for s in text.strokes {
                solid(s, &mut f);
            }
            for letter in text.letters {
                fill(triangulate(&letter), &mut f);
            }
            out.strokes.extend(f.strokes);
            out.fills.extend(f.fills);
        }
        EntityKind::Attrib(a) if a.flags & 1 == 0 => {
            let m = a.to_mtext();
            let mut f = Shapes::default();
            let text = text_layout::mtext_shapes(&m, style_font(drw, &m.content.style));
            for s in text.strokes {
                solid(s, &mut f);
            }
            for letter in text.letters {
                fill(triangulate(&letter), &mut f);
            }
            out.strokes.extend(f.strokes);
            out.fills.extend(f.fills);
        }
        EntityKind::Point(p) => out.dots.push(Dot { at: transform.transform_point2(p.at.truncate()), rgb, owner }),
        EntityKind::Attdef(_) | EntityKind::Attrib(_) => {}
    }
}

/// La fuente de un estilo de texto: el nombre de su archivo (una fuente LFF si hay una de ese nombre), si no romans.
pub fn style_font<'a>(drw: &'a Drawing, style: &str) -> &'a str {
    drw.text_styles
        .get(style)
        .or_else(|| drw.text_styles.get(&style.to_lowercase()))
        .map(|s| if s.font_file.is_empty() { s.font_name.as_str() } else { s.font_file.as_str() })
        .filter(|f| !f.is_empty())
        .unwrap_or("romans")
}

// Los puntos de un arco, con el final siempre después del inicio.
fn arc(a: &Arc) -> Vec<DVec2> {
    let mut end = a.end_angle;
    while end <= a.start_angle {
        end += TAU;
    }
    arc_points(a.center.truncate(), a.radius, a.start_angle, end)
}

/// Antihorario de `start` a `end` (radianes, end > start).
fn arc_points(center: DVec2, radius: f64, start: f64, end: f64) -> Vec<DVec2> {
    let n = ((end - start) / STEP).ceil().max(2.0) as usize;
    (0..=n)
        .map(|i| {
            let t = start + (end - start) * i as f64 / n as f64;
            center + DVec2::new(t.cos(), t.sin()) * radius
        })
        .collect()
}

/// Una polilínea con bulges: cada bulge es tan(¼ del ángulo del arco) de ese vértice al siguiente.
pub fn bulged(vertices: &[LwVertex], closed: bool) -> Vec<DVec2> {
    let n = vertices.len();
    let mut pts = Vec::with_capacity(n + 1);
    let segments = if closed { n } else { n.saturating_sub(1) };
    if let Some(v) = vertices.first() {
        pts.push(v.at);
    }
    for i in 0..segments {
        let (a, b) = (vertices[i], vertices[(i + 1) % n]);
        // un bulge de 0.001 o menos se dibuja recto (como el `cadLWPolyline.MakePolyLine` de Gambas)
        if a.bulge.abs() > crate::curves::MIN_BULGE {
            let (p, q) = (a.at, b.at);
            // el ángulo del arco, con signo (antihorario positivo), y el centro en la normal izquierda de la cuerda
            let sweep = 4.0 * a.bulge.atan();
            let chord = q - p;
            let len = chord.length();
            if len > 0.0 {
                let radius = len / (2.0 * (sweep / 2.0).sin().abs());
                let normal = DVec2::new(-chord.y, chord.x) / len;
                let center = (p + q) / 2.0 + normal * (len / 2.0) / (sweep / 2.0).tan();
                let start = (p - center).y.atan2((p - center).x);
                let steps = (sweep.abs() / STEP).ceil().max(2.0) as usize;
                for s in 1..steps {
                    let t = start + sweep * s as f64 / steps as f64;
                    pts.push(center + DVec2::new(t.cos(), t.sin()) * radius);
                }
            }
        }
        pts.push(b.at);
    }
    pts
}

/// Una curva NURBS por el algoritmo de de Boor, 16 puntos por tramo de nudos.
pub fn spline_points(sp: &Spline) -> Vec<DVec2> {
    let p = sp.degree.max(1) as usize;
    let cps: Vec<DVec2> = sp.control_points.iter().map(|c| c.truncate()).collect();
    let n = cps.len();
    let knots = &sp.knots;
    if n <= p || knots.len() != n + p + 1 {
        // sin curva válida: el polígono de control (o los puntos de ajuste)
        return if n > 1 { cps } else { sp.fit_points.iter().map(|c| c.truncate()).collect() };
    }
    let weights: Vec<f64> = if sp.weights.len() == n { sp.weights.clone() } else { vec![1.0; n] };
    let (t0, t1) = (knots[p], knots[n]);
    if t1 <= t0 {
        return cps;
    }
    let samples = (n - p) * 16;
    let mut pts = Vec::with_capacity(samples + 1);
    for s in 0..=samples {
        let t = t0 + (t1 - t0) * s as f64 / samples as f64;
        // el tramo: knots[k] <= t < knots[k + 1], p <= k < n
        let mut k = p;
        while k + 1 < n && knots[k + 1] <= t {
            k += 1;
        }
        // de Boor homogéneo (los pesos van como cuarta coordenada)
        let mut d: Vec<(DVec2, f64)> = (0..=p).map(|j| (cps[j + k - p] * weights[j + k - p], weights[j + k - p])).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let i = j + k - p;
                let denom = knots[i + p + 1 - r] - knots[i];
                let alpha = if denom == 0.0 { 0.0 } else { (t - knots[i]) / denom };
                d[j] = (d[j - 1].0 * (1.0 - alpha) + d[j].0 * alpha, d[j - 1].1 * (1.0 - alpha) + d[j].1 * alpha);
            }
        }
        let (q, w) = d[p];
        pts.push(if w != 0.0 { q / w } else { q });
    }
    pts
}

/// Un borde de contorno de achurado como puntos.
pub fn hatch_edge(edge: &HatchEdge) -> Vec<DVec2> {
    match edge {
        HatchEdge::Line { start, end } => vec![*start, *end],
        HatchEdge::Polyline { vertices, closed } => bulged(vertices, *closed),
        HatchEdge::Arc { center, radius, start_angle, end_angle, ccw } => {
            // un borde horario tiene sus ángulos espejados: su rango antihorario es −fin..−inicio
            let (s, e) = if *ccw { (*start_angle, *end_angle) } else { (-*end_angle, -*start_angle) };
            let mut e = e;
            while e <= s {
                e += TAU;
            }
            arc_points(*center, *radius, s, e)
        }
        HatchEdge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => {
            let (s, e) = if *ccw { (*start_angle, *end_angle) } else { (-*end_angle, -*start_angle) };
            let mut e = e;
            while e <= s {
                e += TAU;
            }
            let minor = DVec2::new(-major_axis.y, major_axis.x) * *ratio;
            let n = ((e - s) / STEP).ceil().max(4.0) as usize;
            (0..=n)
                .map(|i| {
                    let t = s + (e - s) * i as f64 / n as f64;
                    *center + *major_axis * t.cos() + minor * t.sin()
                })
                .collect()
        }
        HatchEdge::Spline(sp) => spline_points(sp),
    }
}

/// Las direcciones, ingletes y distancias de los elementos a lo largo de ellos en cada vértice de una MLINE, a partir
/// de sus puntos, los desplazamientos de su estilo, su justificación y su escala (el `cadMLine.MakePolyLine` de
/// Gambas): para las multilíneas nuevas y las leídas de un .gcd, que sólo tienen puntos.
pub fn mline_vertices(m: &MLine, drw: &Drawing) -> Vec<MLineVertex> {
    let offsets: Vec<f64> = match drw.mline_styles.get(&m.style) {
        Some(st) if !st.elements.is_empty() => st.elements.iter().map(|e| e.offset).collect(),
        _ => vec![0.5, -0.5],
    };
    let top = offsets.iter().cloned().fold(f64::MIN, f64::max);
    let bottom = offsets.iter().cloned().fold(f64::MAX, f64::min);
    let shift = match m.justification {
        0 => top,
        2 => bottom,
        _ => 0.0,
    };
    let pts: Vec<DVec2> = m.vertices.iter().map(|v| v.at.truncate()).collect();
    let closed = m.flags & 2 != 0;
    let n = pts.len();
    let seg = |i: usize| (pts[(i + 1) % n] - pts[i]).normalize_or(DVec2::X);
    (0..n)
        .map(|i| {
            let dir = if i + 1 < n || closed { seg(i) } else { seg(i - 1) };
            let normal = |d: DVec2| DVec2::new(-d.y, d.x);
            let prev = if i > 0 { Some(seg(i - 1)) } else if closed { Some(seg(n - 1)) } else { None };
            let miter = match prev {
                Some(p) if i + 1 < n || closed => (normal(p) + normal(dir)).normalize_or(normal(dir)),
                Some(p) => normal(p),
                None => normal(dir),
            };
            let lean = miter.dot(normal(dir)).abs().max(1e-9);
            let params = offsets.iter().map(|o| vec![(o - shift) * m.scale / lean]).collect();
            MLineVertex {
                at: m.vertices[i].at,
                direction: dir.extend(0.0),
                miter: miter.extend(0.0),
                element_params: params,
                fill_params: vec![vec![]; offsets.len()],
            }
        })
        .collect()
}

// Las líneas de una MLINE: una por elemento, pasando por cada vértice a lo largo de su inglete.
fn mline_lines(drw: &Drawing, m: &MLine) -> Vec<Vec<DVec2>> {
    let elements = m.vertices.first().map_or(0, |v| v.element_params.len());
    let closed = m.flags & 2 != 0;
    let mut out = Vec::new();
    if elements > 0 {
        for k in 0..elements {
            let mut pts: Vec<DVec2> = m
                .vertices
                .iter()
                .map(|v| v.at.truncate() + v.miter.truncate() * v.element_params.get(k).and_then(|p| p.first()).copied().unwrap_or(0.0))
                .collect();
            if closed && pts.len() > 1 {
                pts.push(pts[0]);
            }
            out.push(pts);
        }
    } else {
        // leída de un .gcd: sin parámetros, los desplazamientos del estilo a lo largo de las normales de los segmentos
        let offsets: Vec<f64> = drw.mline_styles.get(&m.style).map_or(vec![0.5, -0.5], |s| s.elements.iter().map(|e| e.offset).collect());
        let pts: Vec<DVec2> = m.vertices.iter().map(|v| v.at.truncate()).collect();
        for o in offsets {
            let line: Vec<DVec2> = (0..pts.len())
                .map(|i| {
                    let d = if i + 1 < pts.len() { pts[i + 1] - pts[i] } else { pts[i] - pts[i.saturating_sub(1)] };
                    let n = DVec2::new(-d.y, d.x).normalize_or(DVec2::Y);
                    pts[i] + n * o * m.scale
                })
                .collect();
            out.push(line);
        }
    }
    out
}

/// Una polilínea cortada por los trazos de un tipo de línea (> 0 se dibuja, < 0 hueco, 0 un punto), repitiéndose el
/// patrón desde su comienzo. Continua (sin trazos), o con tantos trazos que dibujarlos no tiene sentido: la polilínea
/// entera.
fn dashed(pts: Vec<DVec2>, dashes: &[f64]) -> Vec<Vec<DVec2>> {
    let period: f64 = dashes.iter().map(|d| d.abs()).sum();
    let length: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
    if dashes.is_empty() || period <= 0.0 || length / period > 20_000.0 {
        return vec![pts];
    }
    // un punto se dibuja como un trazo de este largo, relativo al período
    let dot = period * 0.01;
    let mut out = Vec::new();
    let mut current: Vec<DVec2> = Vec::new();
    let (mut k, mut left) = (0usize, dashes[0].abs().max(if dashes[0] == 0.0 { dot } else { 0.0 }));
    let drawing = |k: usize| dashes[k] >= 0.0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let seg = a.distance(b);
        if seg == 0.0 {
            continue;
        }
        let mut t = 0.0;
        while t < seg {
            let step = left.min(seg - t);
            let p0 = a + (b - a) * (t / seg);
            let p1 = a + (b - a) * ((t + step) / seg);
            if drawing(k) {
                if current.is_empty() {
                    current.push(p0);
                }
                current.push(p1);
            }
            t += step;
            left -= step;
            if left <= 1e-12 {
                if drawing(k) && current.len() > 1 {
                    out.push(std::mem::take(&mut current));
                }
                current.clear();
                k = (k + 1) % dashes.len();
                left = if dashes[k] == 0.0 { dot } else { dashes[k].abs() };
            }
        }
    }
    if current.len() > 1 {
        out.push(current);
    }
    out
}

/// Las líneas de un patrón de achurado dentro de sus contornos (par-impar): las líneas paralelas de cada familia por
/// su punto base, separadas un desplazamiento, cortadas por los contornos y con trazos desde el origen de cada línea.
/// El DXF guarda las familias ya escaladas y giradas. None cuando no hay patrón o dibujaría más de 20 000 líneas.
pub fn pattern_lines(loops: &[Vec<DVec2>], families: &[crate::entity::PatternLine]) -> Option<Vec<Vec<DVec2>>> {
    let edges: Vec<(DVec2, DVec2)> = loops
        .iter()
        .filter(|l| l.len() > 1)
        .flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])))
        .collect();
    let pts: Vec<DVec2> = loops.iter().flatten().copied().collect();
    if families.is_empty() || pts.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for f in families {
        let d = DVec2::new(f.angle.cos(), f.angle.sin());
        let n = DVec2::new(-d.y, d.x);
        let step = f.offset.dot(n);
        if step.abs() < 1e-12 {
            continue;
        }
        // qué líneas (k) cruzan los contornos: por la extensión de los contornos a través de las líneas
        let across = |p: DVec2| (p - f.base).dot(n) / step;
        let (lo, hi) = pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(across(*p)), hi.max(across(*p))));
        let (k0, k1) = (lo.floor() as i64, hi.ceil() as i64);
        if k1 - k0 > 20_000 || out.len() > 200_000 {
            return None;
        }
        let period: f64 = f.dashes.iter().map(|x| x.abs()).sum();
        for k in k0..=k1 {
            let origin = f.base + f.offset * k as f64;
            // dónde cruza la línea las aristas de los contornos, como distancias a lo largo de ella
            let mut ts: Vec<f64> = edges
                .iter()
                .filter_map(|(a, b)| {
                    let (sa, sb) = ((*a - origin).dot(n), (*b - origin).dot(n));
                    if (sa > 0.0) == (sb > 0.0) {
                        return None;
                    }
                    let p = *a + (*b - *a) * (sa / (sa - sb));
                    Some((p - origin).dot(d))
                })
                .collect();
            ts.sort_by(f64::total_cmp);
            for pair in ts.chunks(2) {
                let [t0, t1] = pair else { continue };
                if f.dashes.is_empty() || period <= 0.0 {
                    out.push(vec![origin + d * *t0, origin + d * *t1]);
                    continue;
                }
                if (t1 - t0) / period > 2_000.0 {
                    return None;
                }
                // los trazos desde el origen de la línea: se empieza en el lugar del patrón que corresponde a t0
                let mut t = t0 - t0.rem_euclid(period);
                'dashes: loop {
                    for dash in &f.dashes {
                        let len = dash.abs().max(if *dash == 0.0 { period * 0.01 } else { 0.0 });
                        let (a, b) = (t.max(*t0), (t + len).min(*t1));
                        if *dash >= 0.0 && b > a {
                            out.push(vec![origin + d * a, origin + d * b]);
                        }
                        t += len;
                        if t >= *t1 {
                            break 'dashes;
                        }
                    }
                }
            }
        }
    }
    Some(out)
}

/// Si un polígono cerrado se cruza a sí mismo: dos lados que no son vecinos se encuentran
/// (`IsPoligonSelfIntersecting`).
pub fn self_crossing(pts: &[DVec2]) -> bool {
    let n = pts.len();
    if n < 4 {
        return false;
    }
    let cross = |a: DVec2, b: DVec2| a.x * b.y - a.y * b.x;
    let meet = |p1: DVec2, p2: DVec2, q1: DVec2, q2: DVec2| {
        let (d1, d2) = (cross(p2 - p1, q1 - p1), cross(p2 - p1, q2 - p1));
        let (d3, d4) = (cross(q2 - q1, p1 - q1), cross(q2 - q1, p2 - q1));
        d1 * d2 < 0.0 && d3 * d4 < 0.0
    };
    for i in 0..n {
        for j in i + 2..n {
            // el último lado y el primero son vecinos
            if i == 0 && j == n - 1 {
                continue;
            }
            if meet(pts[i], pts[(i + 1) % n], pts[j], pts[(j + 1) % n]) {
                return true;
            }
        }
    }
    false
}

/// Los triángulos de un área limitada por contornos, por la regla par-impar: un contorno dentro de un número impar
/// de otros es un hueco del más pequeño que lo rodea.
pub fn triangulate(loops: &[Vec<DVec2>]) -> Vec<[DVec2; 3]> {
    let loops: Vec<&Vec<DVec2>> = loops.iter().filter(|l| l.len() >= 3).collect();
    let area = |l: &Vec<DVec2>| (0..l.len()).map(|i| l[i].perp_dot(l[(i + 1) % l.len()])).sum::<f64>().abs() / 2.0;
    let inside = |p: DVec2, l: &Vec<DVec2>| {
        let mut c = false;
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                c = !c;
            }
        }
        c
    };
    // la profundidad de cada contorno y el contorno más pequeño que lo rodea
    let n = loops.len();
    let mut parent = vec![None; n];
    let mut depth = vec![0; n];
    for i in 0..n {
        let probe = loops[i][0];
        for j in 0..n {
            if i != j && inside(probe, loops[j]) {
                depth[i] += 1;
                if parent[i].is_none_or(|p: usize| area(loops[j]) < area(loops[p])) {
                    parent[i] = Some(j);
                }
            }
        }
    }
    // cada contorno exterior (profundidad par) con sus huecos se triangula con earcut
    let mut out = Vec::new();
    for i in (0..n).filter(|&i| depth[i] % 2 == 0) {
        let mut coords: Vec<f64> = loops[i].iter().flat_map(|p| [p.x, p.y]).collect();
        let mut holes = Vec::new();
        for j in (0..n).filter(|&j| depth[j] % 2 == 1 && parent[j] == Some(i)) {
            holes.push(coords.len() / 2);
            coords.extend(loops[j].iter().flat_map(|p| [p.x, p.y]));
        }
        let Ok(idx) = earcutr::earcut(&coords, &holes, 2) else { continue };
        let pt = |k: usize| DVec2::new(coords[2 * k], coords[2 * k + 1]);
        out.extend(idx.chunks(3).map(|t| [pt(t[0]), pt(t[1]), pt(t[2])]));
    }
    out
}

/// La caja alrededor de los trazos: (mín, máx), o None cuando no hay nada.
pub fn bounds(strokes: &[Stroke]) -> Option<(DVec2, DVec2)> {
    let mut it = strokes.iter().flat_map(|s| s.points.iter()).filter(|p| p.is_finite() && p.abs().max_element() < 1e9);
    let first = *it.next()?;
    Some(it.fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashes_cut_a_line_and_go_round_corners() {
        // 2 se dibujan, 1 hueco, a lo largo de una L de 3 + 3
        let pts = vec![DVec2::ZERO, DVec2::new(3.0, 0.0), DVec2::new(3.0, 3.0)];
        let d = dashed(pts, &[2.0, -1.0]);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0], vec![DVec2::ZERO, DVec2::new(2.0, 0.0)]);
        // el segundo trazo dobla la esquina: de (3,0) a (3,2)
        assert_eq!(d[1], vec![DVec2::new(3.0, 0.0), DVec2::new(3.0, 2.0)]);
        // sin patrón: la polilínea entera
        assert_eq!(dashed(vec![DVec2::ZERO, DVec2::X], &[]).len(), 1);
    }

    #[test]
    fn pattern_lines_fill_inside_and_skip_holes() {
        let square = |c: f64, r: f64| vec![DVec2::new(c - r, c - r), DVec2::new(c + r, c - r), DVec2::new(c + r, c + r), DVec2::new(c - r, c + r)];
        let fam = crate::entity::PatternLine { angle: 0.0, base: DVec2::new(0.0, 0.5), offset: DVec2::new(0.0, 1.0), dashes: vec![] };
        let lines = pattern_lines(&[square(5.0, 5.0)], std::slice::from_ref(&fam)).unwrap();
        assert_eq!(lines.len(), 10);
        let total: f64 = lines.iter().map(|l| l[0].distance(l[1])).sum();
        assert!((total - 100.0).abs() < 1e-9);
        // un hueco de 2 × 2 en el medio quita 2 × 2 de largo
        let with_hole = pattern_lines(&[square(5.0, 5.0), square(5.0, 1.0)], &[fam]).unwrap();
        let total: f64 = with_hole.iter().map(|l| l[0].distance(l[1])).sum();
        assert!((total - 96.0).abs() < 1e-9, "{total}");
    }

    #[test]
    fn layers_hidden_by_a_viewport_and_points() {
        let mut d = Drawing::blank();
        let mut l = d.layers["0"].clone();
        l.name = "TEXT".into();
        d.layers.insert("TEXT".into(), l);
        let mk = |h: u64, layer: &str, kind: EntityKind| Entity {
            handle: Handle(h),
            layer: layer.into(),
            color: 256,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: glam::DVec3::Z,
            kind,
        };
        let model = d.sheets.iter().find(|s| s.is_model).unwrap().block.clone();
        let line = EntityKind::Line(crate::entity::Line { start: glam::DVec3::ZERO, end: glam::DVec3::X });
        let point = EntityKind::Point(crate::entity::Point { at: glam::DVec3::new(2.0, 3.0, 0.0), thickness: 1.0 });
        let b = d.blocks.get_mut(&model).unwrap();
        b.entities.insert(Handle(1), mk(1, "0", line));
        b.entities.insert(Handle(2), mk(2, "TEXT", point));
        let all = shapes(&d, &model);
        assert_eq!((all.strokes.len(), all.dots.len()), (1, 1));
        assert_eq!(all.dots[0].at, DVec2::new(2.0, 3.0));
        let some = shapes_hiding(&d, &model, &["text".to_string()]);
        assert_eq!((some.strokes.len(), some.dots.len()), (1, 0));
    }

    #[test]
    fn a_loop_inside_another_is_a_hole() {
        let square = |c: f64, r: f64| vec![DVec2::new(c - r, c - r), DVec2::new(c + r, c - r), DVec2::new(c + r, c + r), DVec2::new(c - r, c + r)];
        let tris = triangulate(&[square(0.0, 2.0), square(0.0, 1.0)]);
        let area: f64 = tris.iter().map(|t| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() / 2.0).sum();
        assert!((area - 12.0).abs() < 1e-9, "16 - 4 = {area}");
    }

    #[test]
    fn a_half_circle_bulge() {
        let v = [LwVertex { at: DVec2::ZERO, bulge: 1.0, ..Default::default() }, LwVertex { at: DVec2::new(2.0, 0.0), ..Default::default() }];
        let pts = bulged(&v, false);
        // antihorario de (0,0) a (2,0): pasando por (1,-1)
        let lowest = pts.iter().map(|p| p.y).fold(f64::MAX, f64::min);
        assert!((lowest + 1.0).abs() < 1e-3, "{lowest}");
        assert!(pts.iter().all(|p| (p.distance(DVec2::new(1.0, 0.0)) - 1.0).abs() < 1e-9));
    }

    #[test]
    fn a_clamped_spline_starts_and_ends_on_its_control_points() {
        let sp = Spline {
            degree: 2,
            flags: 0,
            knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            knot_tolerance: 0.0,
            control_points: vec![glam::DVec3::ZERO, glam::DVec3::new(1.0, 1.0, 0.0), glam::DVec3::new(2.0, 0.0, 0.0)],
            control_tolerance: 0.0,
            weights: vec![],
            fit_points: vec![],
            fit_tolerance: 0.0,
            start_tangent: None,
            end_tangent: None,
        };
        let pts = spline_points(&sp);
        assert_eq!(pts.first().copied(), Some(DVec2::ZERO));
        assert!(pts.last().unwrap().distance(DVec2::new(2.0, 0.0)) < 1e-12);
        // el punto medio de una Bézier cuadrática: (1, 0.5)
        assert!(pts[pts.len() / 2].distance(DVec2::new(1.0, 0.5)) < 1e-12);
    }
}

#[cfg(test)]
mod crossing_tests {
    use super::*;

    #[test]
    fn a_bow_tie_crosses_a_square_doesnt() {
        let sq = [DVec2::ZERO, DVec2::X, DVec2::ONE, DVec2::Y];
        let bow = [DVec2::ZERO, DVec2::X, DVec2::Y, DVec2::ONE];
        assert!(!self_crossing(&sq));
        assert!(self_crossing(&bow));
    }
}
