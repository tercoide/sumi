//! Armar el bloque de una DIMENSION: sus líneas, marcadores y texto a partir de sus puntos y de su estilo de cota (el
//! `cadDimension` de Gambas y el `MakeBlock` de cada tipo: `cadDIMENSION_LINEAR.MakeLinear`,
//! `cadDIMENSION_RADIUS.MakeRadial`, `cadDIMENSION_ANG3PT.MakeAngular`, `cadDIMENSION_ORDINATE.MakeBlock`).
//!
//! Los puntos son los del DXF (`points[k]` es el código 10 + k): lineal y alineada 13, 14 los puntos medidos, 10 en
//! la línea de cota; radio 10 el centro, 15 en la curva; diámetro 15 y 10 opuestos en la curva; angular y longitud
//! de arco 15 el vértice, 13 y 14 en los lados, 10 por dónde va el arco; ordenada 10 el origen, 13 el punto, 14 el
//! extremo de la guía; el 11 es siempre el centro del texto. El bloque está en coordenadas del mundo. Al armarlo
//! también se fijan la medida, el centro del texto (11) y, en las lineales, el 10 en el extremo de la línea de
//! extensión 2, como los tiene el DXF.
//! LARGE_RADIAL_DIMENSION no se arma (conserva el bloque de su archivo; Gambas tampoco tiene herramienta para ella).

use glam::{DVec2, DVec3};
use std::f64::consts::{PI, TAU};

use crate::drawing::Block;
use crate::entity::{Arc, Circle, Dimension, DimensionKind, Insert, Line, MText, Solid};
use crate::tables::DimStyle;
use crate::text::RichText;
use crate::{geometry, text_layout, Drawing, Entity, EntityKind, Handle};

/// Qué color y ancho de estilo toma una parte.
#[derive(Clone, Copy)]
enum Part {
    DimLine,
    ExtLine,
    Text,
}

/// El estilo de una cota: su DIMSTYLE con las sobrescrituras propias de la cota.
pub fn style_of(drw: &Drawing, d: &Dimension) -> DimStyle {
    let mut st = drw.dim_styles.get(&d.style).or_else(|| drw.dim_styles.get(&d.style.to_lowercase())).cloned().unwrap_or_else(|| DimStyle { name: "standard".into(), ..Default::default() });
    for (name, value) in &d.overrides {
        st.set_text(name, value);
    }
    st
}

/// Una cota nueva de este tipo y estilo, con todos sus puntos en el origen.
pub fn new_dimension(kind: DimensionKind, style: &str) -> Dimension {
    Dimension {
        kind,
        style: style.to_string(),
        block: String::new(),
        keep_file_block: false,
        points: [DVec3::ZERO; 8],
        rotation: 0.0,
        oblique: 0.0,
        measure: 0.0,
        text_rotation: 0.0,
        horizontal_direction: 0.0,
        leader_length: 0.0,
        arc_start: 0.0,
        arc_end: 0.0,
        jog_angle: 0.0,
        attachment: 5,
        text_override: String::new(),
        user_text_position: false,
        ordinate_x: false,
        overrides: vec![],
    }
}

/// Cuántas cotas, en cualquier bloque, usan el estilo.
pub fn style_users(drw: &Drawing, style: &str) -> usize {
    drw.blocks.values().flat_map(|b| b.entities.values()).filter(|e| matches!(&e.kind, EntityKind::Dimension(d) if d.style == style)).count()
}

/// Si este tipo se puede armar aquí.
pub fn can_build(d: &Dimension) -> bool {
    d.kind != DimensionKind::LargeRadial
}

/// Las partes de la cota `e` (aún sin handles), y la cota con su medida y su punto de texto fijados. None para lo que
/// no se arma.
pub fn build(drw: &Drawing, e: &Entity) -> Option<(Dimension, Vec<Entity>)> {
    let EntityKind::Dimension(d) = &e.kind else { return None };
    if !can_build(d) {
        return None;
    }
    let mut b = Builder { drw, st: style_of(drw, d), d: d.clone(), layer: e.layer.clone(), z: d.points[0].z, parts: Vec::new() };
    let p = |k: usize| d.points[k].truncate();
    match d.kind {
        DimensionKind::Linear => b.linear(d.rotation),
        DimensionKind::Aligned => {
            let v = p(4) - p(3);
            b.linear(v.y.atan2(v.x));
        }
        DimensionKind::Radius => b.radial(p(0), p(5), false),
        DimensionKind::Diameter => b.radial((p(0) + p(5)) / 2.0, p(5), true),
        DimensionKind::Angular3Point => b.angular(false),
        DimensionKind::Arc => b.angular(true),
        DimensionKind::Ordinate => b.ordinate(),
        DimensionKind::LargeRadial => return None,
    }
    Some((b.d, b.parts))
}

/// Arma la cota en un bloque anónimo nuevo (`*D<n>`), al que luego da nombre; devuelve el bloque que se agrega con
/// ella. None (y `e` sin cambios) para lo que no se arma.
pub fn new_block(drw: &mut Drawing, e: &mut Entity) -> Option<Block> {
    let (mut d, parts) = build(drw, e)?;
    let mut block = Block { name: drw.anonymous_name("*D"), flags: 1, layer: e.layer.clone(), explodable: true, ..Default::default() };
    block.handle = drw.new_handle();
    block.record = drw.new_handle();
    for mut p in parts {
        p.handle = drw.new_handle();
        p.paper_space = e.paper_space;
        block.entities.insert(p.handle, p);
    }
    d.block = block.name.clone();
    d.keep_file_block = false;
    e.kind = EntityKind::Dimension(d);
    Some(block)
}

/// Tramos rectos con que se dibuja la curva de una guía, entre dos de sus puntos (`CurveSteps`).
const CURVE_STEPS: usize = 12;

/// El trayecto de una guía: sus puntos, o una curva por ellos (Catmull-Rom, como el `PathPoints` de Gambas).
fn leader_path(points: &[DVec3], curved: bool) -> Vec<DVec2> {
    let p: Vec<DVec2> = points.iter().map(|q| q.truncate()).collect();
    let n = p.len();
    if !curved || n < 3 {
        return p;
    }
    let mut out = vec![p[0]];
    for i in 0..n - 1 {
        let (p0, p1, p2, p3) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(n - 1)]);
        for j in 1..=CURVE_STEPS {
            let t = j as f64 / CURVE_STEPS as f64;
            let (t2, t3) = (t * t, t * t * t);
            out.push(0.5 * (2.0 * p1 + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3));
        }
    }
    out
}

/// Con qué se dibuja una LEADER o MULTILEADER, como entidades en coordenadas del mundo (el `MakePolyLine` de
/// `cadLeader` y `cadMULTILEADER` de Gambas): las líneas de su trayecto, la flecha en su primer punto y, en una
/// MULTILEADER, el descanso (dogleg) y el texto. Los colores y anchos son PorBloque: toman los de la guía.
pub fn leader_parts(drw: &Drawing, e: &Entity) -> Vec<Entity> {
    let (style_name, curved) = match &e.kind {
        EntityKind::Leader(l) => (l.style.clone(), l.spline),
        EntityKind::MultiLeader(_) => (String::new(), false),
        _ => return vec![],
    };
    let d = new_dimension(DimensionKind::Linear, &style_name);
    let mut st = style_of(drw, &d);
    // las partes toman el color y el ancho de la guía
    st.dimclrd = 0;
    st.dimclrt = 0;
    st.dimlwd = crate::lineweights::BY_BLOCK;
    let mut b = Builder { drw, st, d, layer: e.layer.clone(), z: 0.0, parts: Vec::new() };
    match &e.kind {
        EntityKind::Leader(l) => {
            b.z = l.points.first().map_or(0.0, |p| p.z);
            let path = leader_path(&l.points, curved);
            b.poly(&path);
            if l.arrow && path.len() >= 2 {
                let marker = DimStyle::normalize_marker(&b.st.dimldrblk);
                b.marker(&marker, path[0], ang(path[0] - path[1]));
            }
        }
        EntityKind::MultiLeader(m) => {
            b.st.dimasz = m.arrow_size;
            b.st.dimscale = 1.0;
            b.st.dimtsz = 0.0;
            for br in &m.branches {
                b.z = br.connection.z;
                for line in &br.lines {
                    let mut pts = line.clone();
                    pts.push(br.connection);
                    let path = leader_path(&pts, m.leader_type == 2);
                    // tipo de guía 0: líneas invisibles
                    if m.leader_type != 0 && path.len() >= 2 {
                        b.poly(&path);
                        if m.arrow_size > 0.0 {
                            b.marker("", path[0], ang(path[0] - path[1]));
                        }
                    }
                }
                if m.has_dogleg && m.has_landing && br.dogleg_length > 0.0 {
                    let c = br.connection.truncate();
                    b.line(c, c + br.dogleg_direction * br.dogleg_length, Part::DimLine);
                }
            }
            if !m.text.is_empty() {
                let mut content = RichText { height: m.text_height, rotation: ang(m.text_direction), style: "standard".into(), ..RichText::new() };
                content.set_attachment(m.text_attachment.clamp(1, 9));
                content.load(&m.text, false);
                b.add(EntityKind::MText(MText { at: m.text_at, content }), Part::Text);
            }
        }
        _ => {}
    }
    b.parts
}

// El armador: lleva el estilo, la cota que se construye y las partes (entidades) que va produciendo.
struct Builder<'a> {
    drw: &'a Drawing,
    st: DimStyle,
    d: Dimension,
    layer: String,
    z: f64,
    parts: Vec<Entity>,
}

/// atan2 como el `Ang(x, y)` de Gambas.
fn ang(v: DVec2) -> f64 {
    v.y.atan2(v.x)
}

impl Builder<'_> {
    // La escala global de las cotas (DIMSCALE; si no es positiva, 1).
    fn scale(&self) -> f64 {
        if self.st.dimscale <= 0.0 { 1.0 } else { self.st.dimscale }
    }

    // El punto `k` de la cota en 2D, y su asignación.
    fn pt(&self, k: usize) -> DVec2 {
        self.d.points[k].truncate()
    }

    fn set_pt(&mut self, k: usize, p: DVec2) {
        self.d.points[k].x = p.x;
        self.d.points[k].y = p.y;
    }

    // Un punto 2D a la elevación de la cota.
    fn at(&self, p: DVec2) -> DVec3 {
        p.extend(self.z)
    }

    // ---------------------------------------------------------------- partes

    // Agrega una parte con el color y ancho que el estilo da a su clase.
    fn add(&mut self, kind: EntityKind, part: Part) {
        let (color, line_width) = match part {
            Part::DimLine => (self.st.dimclrd, self.st.dimlwd),
            Part::ExtLine => (self.st.dimclre, self.st.dimlwe),
            Part::Text => (self.st.dimclrt, crate::lineweights::BY_BLOCK),
        };
        self.parts.push(Entity {
            handle: Handle(0),
            layer: self.layer.clone(),
            color,
            line_width,
            line_type: "CONTINUOUS".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        });
    }

    // Una línea (no se agrega si sus extremos coinciden).
    fn line(&mut self, a: DVec2, b: DVec2, part: Part) {
        if a != b {
            self.add(EntityKind::Line(Line { start: self.at(a), end: self.at(b) }), part);
        }
    }

    /// Un triángulo o cuadrilátero relleno, con sus esquinas en orden alrededor.
    fn solid(&mut self, pts: &[DVec2]) {
        let c = |i: usize| self.at(pts[i.min(pts.len() - 1)]);
        // orden DXF: la 3.ª y la 4.ª esquina se cruzan
        let corners = if pts.len() >= 4 { [c(0), c(1), c(3), c(2)] } else { [c(0), c(1), c(2), c(2)] };
        self.add(EntityKind::Solid(Solid { corners }), Part::DimLine);
    }

    /// Antihorario, ángulos en grados.
    fn arc(&mut self, c: DVec2, r: f64, start: f64, mut end: f64) {
        if r <= 0.0 {
            return;
        }
        while end <= start {
            end += 360.0;
        }
        self.add(EntityKind::Arc(Arc { center: self.at(c), radius: r, start_angle: start.to_radians(), end_angle: end.to_radians() }), Part::DimLine);
    }

    // Un círculo.
    fn circle(&mut self, c: DVec2, r: f64) {
        if r > 0.0 {
            self.add(EntityKind::Circle(Circle { center: self.at(c), radius: r }), Part::DimLine);
        }
    }

    /// Un círculo relleno, con triángulos.
    fn disc(&mut self, c: DVec2, r: f64) {
        if r <= 0.0 {
            return;
        }
        for i in 0..12 {
            let (a0, a1) = (TAU * i as f64 / 12.0, TAU * (i + 1) as f64 / 12.0);
            self.solid(&[c, c + r * DVec2::from_angle(a0), c + r * DVec2::from_angle(a1)]);
        }
    }

    /// El texto centrado (anclaje 5) en `at`, girado `angle` radianes.
    fn text(&mut self, s: &str, at: DVec2, angle: f64) {
        if s.is_empty() {
            return;
        }
        let mut content = RichText { height: self.text_height(), rotation: angle, style: self.st.dimtxsty.to_lowercase(), ..RichText::new() };
        content.set_attachment(5);
        content.load(s, false);
        self.add(EntityKind::MText(MText { at: self.at(at), content }), Part::Text);
    }

    /// Una línea de extensión desde el punto medido `p` hasta `d` en la línea de cota.
    fn ext_line(&mut self, p: DVec2, d: DVec2) {
        let len = p.distance(d);
        let (exo, exe) = (self.st.dimexo * self.scale(), self.st.dimexe * self.scale());
        if len == 0.0 || len <= exo {
            return;
        }
        let v = (d - p) / len;
        self.line(p + v * exo, d + v * exe, Part::ExtLine);
    }

    /// El marcador del extremo 1 o 2 (`DimStyle.Marker`).
    fn marker_name(&self, end: i32) -> String {
        self.st.marker(end)
    }

    /// Un marcador con su punta en `at`, apuntando a `dir` (radianes).
    fn marker(&mut self, name: &str, at: DVec2, dir: f64) {
        let upper = name.to_uppercase();
        if upper == "_NONE" {
            return;
        }
        let s = if self.st.dimtsz > 0.0 { self.st.dimtsz } else { self.st.dimasz } * self.scale();
        if s <= 0.0 {
            return;
        }
        // `local` pasa puntos del marco del marcador (punta en el origen, apuntando a -X, tamaño 1) al dibujo
        let local = |pts: &[f64]| -> Vec<DVec2> { pts.chunks(2).map(|q| at + DVec2::from_angle(dir).rotate(DVec2::new(q[0], q[1])) * s).collect() };
        let arrow = [0.0, 0.0, -1.0, 1.0 / 6.0, -1.0, -1.0 / 6.0];
        match upper.as_str() {
            "" | "_CLOSEDFILLED" => self.solid(&local(&arrow)),
            "_CLOSEDBLANK" | "_CLOSED" => self.poly(&local(&[0.0, 0.0, -1.0, 1.0 / 6.0, -1.0, -1.0 / 6.0, 0.0, 0.0])),
            "_OPEN" => self.poly(&local(&[-1.0, 1.0 / 6.0, 0.0, 0.0, -1.0, -1.0 / 6.0])),
            "_OPEN30" => {
                let t = 15f64.to_radians().tan();
                self.poly(&local(&[-1.0, t, 0.0, 0.0, -1.0, -t]))
            }
            "_OPEN90" => self.poly(&local(&[-0.5, 0.5, 0.0, 0.0, -0.5, -0.5])),
            "_OBLIQUE" => self.poly(&local(&[-0.5, -0.5, 0.5, 0.5])),
            "_ARCHTICK" => {
                let w = 0.05;
                self.solid(&local(&[-0.5 + w, -0.5 - w, 0.5 + w, 0.5 - w, 0.5 - w, 0.5 + w, -0.5 - w, -0.5 + w]))
            }
            "_DOT" => self.disc(at, s / 4.0),
            "_DOTSMALL" => self.disc(at, s / 16.0),
            "_DOTBLANK" => self.circle(at, s / 4.0),
            "_ORIGIN" => self.circle(at, s / 2.0),
            "_BOXFILLED" => self.solid(&local(&[-0.25, -0.25, 0.25, -0.25, 0.25, 0.25, -0.25, 0.25])),
            "_BOXBLANK" => self.poly(&local(&[-0.25, -0.25, 0.25, -0.25, 0.25, 0.25, -0.25, 0.25, -0.25, -0.25])),
            "_INTEGRAL" => {
                // una S suave cruzando la línea
                let pts: Vec<f64> = (0..=8).flat_map(|i| [0.12 * (TAU * i as f64 / 8.0).sin(), -0.5 + i as f64 / 8.0]).collect();
                self.poly(&local(&pts))
            }
            // un bloque del usuario
            _ if self.drw.blocks.contains_key(name) => {
                let insert = Insert {
                    block: name.to_string(),
                    at: self.at(at),
                    scale: DVec3::splat(s),
                    rotation: dir,
                    attribs: vec![],
                    columns: 1,
                    rows: 1,
                    column_spacing: 0.0,
                    row_spacing: 0.0,
                };
                self.add(EntityKind::Insert(insert), Part::DimLine);
            }
            _ => self.solid(&local(&arrow)),
        }
    }

    // Una polilínea con las líneas de cota.
    fn poly(&mut self, pts: &[DVec2]) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], Part::DimLine);
        }
    }

    // ---------------------------------------------------------------- texto

    fn text_height(&self) -> f64 {
        self.st.dimtxt * self.scale()
    }

    /// Qué tan ancho es el texto a la altura de texto de la cota, en la fuente de su estilo.
    fn text_width(&self, s: &str) -> f64 {
        if s.is_empty() {
            return 0.0;
        }
        let mut content = RichText { height: self.text_height(), style: self.st.dimtxsty.to_lowercase(), ..RichText::new() };
        content.load(s, false);
        let m = MText { at: DVec3::ZERO, content };
        let shapes = text_layout::mtext_shapes(&m, geometry::style_font(self.drw, &m.content.style));
        let xs: Vec<f64> = shapes.strokes.iter().flatten().chain(shapes.letters.iter().flatten().flatten()).map(|p| p.x).collect();
        let (lo, hi) = xs.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
        if hi < lo { 0.0 } else { hi - lo }
    }

    /// El texto de una medida lineal: factor, redondeo, decimales, prefijo y sufijo, sobrescritura.
    fn linear_text(&self, value: f64, prefix: &str) -> String {
        let st = &self.st;
        let mut v = value * st.dimlfac;
        if st.dimrnd > 0.0 {
            v = (v / st.dimrnd).round() * st.dimrnd;
        }
        // DIMLUNIT 6, "como el escritorio": un punto aquí
        let sep = if st.dimlunit == 6 { '.' as i32 } else { st.dimdsep };
        let mut s = format!("{prefix}{}", format_number(v, st.dimdec, st.dimzin, sep));
        if st.dimpost.contains("<>") {
            s = st.dimpost.replace("<>", &s);
        } else {
            s.push_str(&st.dimpost);
        }
        self.apply_override(s)
    }

    /// El texto de un ángulo, en grados.
    fn angular_text(&self, degrees: f64) -> String {
        let st = &self.st;
        // DIMAZIN: 1 ceros iniciales, 2 finales (4 y 8 en las lineales)
        let zin = if st.dimazin & 1 != 0 { 4 } else { 0 } + if st.dimazin & 2 != 0 { 8 } else { 0 };
        self.apply_override(format!("{}°", format_number(degrees, st.dimadec, zin, st.dimdsep)))
    }

    // Aplica el texto escrito por el usuario: "" la medida, " " sin texto, otro con "<>" por la medida.
    fn apply_override(&self, measure: String) -> String {
        match self.d.text_override.as_str() {
            "" => measure,
            " " => String::new(),
            o => o.replace("<>", &measure),
        }
    }

    // ---------------------------------------------------------------- línea de cota

    /// La línea de cota recta entre `p1` y `p2` (sobre las líneas de extensión), sus marcadores y el texto. `out`
    /// apunta alejándose de los puntos medidos (para DIMTAD = 2); cero: la izquierda de la línea. Devuelve el centro
    /// del texto.
    fn dim_line(&mut self, p1: DVec2, p2: DVec2, text: &str, out: DVec2) -> DVec2 {
        let st = self.st.clone();
        let s = self.scale();
        let asz = st.dimasz * s;
        let th = self.text_height();
        let gap = st.dimgap * s;
        let tw = self.text_width(text);
        let len = p1.distance(p2);
        let u = if len > 0.0 { (p2 - p1) / len } else { DVec2::X };
        let out = if out == DVec2::ZERO { u.perp() } else { out };
        let (mk1, mk2) = (self.marker_name(1), self.marker_name(2));
        let tick = is_tick(&mk1) || is_tick(&mk2);

        // qué cabe entre las líneas de extensión
        let mut arrows_out = !tick && len < asz * 2.2;
        let mut text_out = st.dimtix == 0 && len < tw + gap * 2.0 + if tick || arrows_out { 0.0 } else { asz * 2.0 };
        if st.dimatfit == 0 && (text_out || arrows_out) && !tick {
            text_out = true;
            arrows_out = true;
        }

        // el ángulo del texto
        let inside = !text_out;
        let mut ta = readable_angle(ang(u));
        if (inside && st.dimtih == 1) || (!inside && st.dimtoh == 1) {
            ta = 0.0;
        }
        let up = DVec2::new(-ta.sin(), ta.cos());
        let tc = if self.d.user_text_position {
            self.pt(1)
        } else {
            // a lo largo de la línea
            let t = if text_out {
                len + tw / 2.0 + gap + if arrows_out { asz * 2.0 } else { asz }
            } else if st.dimjust == 1 {
                tw / 2.0 + gap + if tick { 0.0 } else { asz }
            } else if st.dimjust == 2 {
                len - tw / 2.0 - gap - if tick { 0.0 } else { asz }
            } else {
                len / 2.0
            };
            let c = p1 + u * t;
            // y encima de ella
            match st.dimtad {
                0 => c + up * st.dimtvp * th,
                2 => c + out * (th / 2.0 + gap),
                4 => c - up * (th / 2.0 + gap),
                _ => c + up * (th / 2.0 + gap),
            }
        };

        // dónde está el texto respecto de la línea
        let t = (tc - p1).dot(u);
        let dist = (tc - p1).perp_dot(u).abs();
        let on_line = !text.is_empty() && dist < th / 2.0 + gap / 2.0;
        // la mitad del texto, medida a lo largo de la línea
        let rel = ta - ang(u);
        let hw = (rel.cos().abs() * tw + rel.sin().abs() * th) / 2.0 + gap;

        // los trozos de la línea, como distancias a lo largo de ella
        let dle = if tick { st.dimdle * s } else { 0.0 };
        let mut segs: Vec<[f64; 2]> = Vec::new();
        if arrows_out {
            segs.push([-asz * 2.0, 0.0]);
            segs.push([len, len + asz * 2.0]);
            if st.dimtofl != 0 {
                segs.push([0.0, len]);
            }
        } else {
            segs.push([-dle, len + dle]);
        }
        // un texto afuera, junto a la línea: la línea sigue hasta él
        if !text.is_empty() && dist < th + gap * 2.0 {
            if t > len {
                segs.push(if on_line { [len, t - hw] } else { [len, t + hw - gap] });
            } else if t < 0.0 {
                segs.push(if on_line { [t + hw, 0.0] } else { [t - hw + gap, 0.0] });
            }
        }
        // el hueco del texto y las mitades suprimidas
        if on_line {
            segs = cut_segments(&segs, t - hw, t + hw);
        }
        let mid = len / 2.0;
        if st.dimsd1 != 0 {
            segs = cut_segments(&segs, -1e10, mid);
        }
        if st.dimsd2 != 0 {
            segs = cut_segments(&segs, mid, 1e10);
        }
        for [a, b] in segs {
            self.line(p1 + u * a, p1 + u * b, Part::DimLine);
        }

        // marcadores
        if !(arrows_out && st.dimsoxd == 1) {
            if st.dimsd1 == 0 {
                self.marker(&mk1, p1, if arrows_out { ang(u) } else { ang(-u) });
            }
            if st.dimsd2 == 0 {
                self.marker(&mk2, p2, if arrows_out { ang(-u) } else { ang(u) });
            }
        }
        self.text(text, tc, ta);
        tc
    }

    /// Un texto con una guía desde `p`, para radios, diámetros y textos movidos (`AddLeaderText`).
    fn leader_text(&mut self, p: DVec2, text: &str, tc: DVec2, inside: bool) {
        let st = self.st.clone();
        let th = self.text_height();
        let tw = self.text_width(text);
        let gap = st.dimgap * self.scale();
        let mut ta = 0.0;
        if (inside && st.dimtih == 0) || (!inside && st.dimtoh == 0) {
            ta = readable_angle(ang(tc - p));
        }
        if st.dimtad == 0 {
            // la guía llega al borde del texto
            let side = tc.distance(p);
            if side > tw / 2.0 + gap {
                let a = tc - (tc - p) / side * (tw / 2.0 + gap);
                self.line(p, a, Part::DimLine);
            }
        } else {
            // la guía va bajo el texto y lo subraya
            let dir = DVec2::from_angle(ta);
            let a = tc + DVec2::new(ta.sin(), -ta.cos()) * (th / 2.0 + gap);
            let side = if (a - p).dot(dir) > 0.0 { -1.0 } else { 1.0 };
            self.line(p, a + side * dir * tw / 2.0, Part::DimLine);
            self.line(a - dir * tw / 2.0, a + dir * tw / 2.0, Part::DimLine);
        }
        self.text(text, tc, ta);
    }

    /// La marca de centro de radios y diámetros (DIMCEN; negativa: también líneas de centro).
    fn center_mark(&mut self, c: DVec2, r: f64) {
        let m = self.st.dimcen * self.scale();
        if m == 0.0 {
            return;
        }
        let a = m.abs();
        self.line(c - DVec2::X * a, c + DVec2::X * a, Part::DimLine);
        self.line(c - DVec2::Y * a, c + DVec2::Y * a, Part::DimLine);
        if m < 0.0 {
            for d in [DVec2::X, -DVec2::X, DVec2::Y, -DVec2::Y] {
                self.line(c + d * 2.0 * a, c + d * (r + a), Part::DimLine);
            }
        }
    }

    // ---------------------------------------------------------------- tipos

    /// Lineal y alineada: la línea de cota por 10 en `angle` (`MakeLinear`).
    fn linear(&mut self, angle: f64) {
        let u = DVec2::from_angle(angle);
        let (p0, p3, p4) = (self.pt(0), self.pt(3), self.pt(4));
        // los puntos medidos sobre la línea de cota
        let (t1, t2) = ((p3 - p0).dot(u), (p4 - p0).dot(u));
        let (d1, d2) = (p0 + u * t1, p0 + u * t2);
        let measure = (t2 - t1).abs();
        self.d.measure = measure * self.st.dimlfac;
        // de qué lado de los puntos medidos está la línea
        let mut v = u.perp();
        if (p0 - p3).dot(v) < 0.0 {
            v = -v;
        }
        if self.st.dimse1 == 0 {
            self.ext_line(p3, d1);
        }
        if self.st.dimse2 == 0 {
            self.ext_line(p4, d2);
        }
        let text = self.linear_text(measure, "");
        let tc = self.dim_line(d1, d2, &text, v);
        // como lo tiene el DXF, el 10 en el extremo de la línea de extensión 2
        self.set_pt(0, d2);
        self.set_pt(1, tc);
    }

    /// Radio (desde el centro `c`) y diámetro (a través de él) hasta `p` en la curva (`MakeRadial`).
    fn radial(&mut self, c: DVec2, p: DVec2, diameter: bool) {
        let st = self.st.clone();
        let r = c.distance(p);
        let u = if r > 0.0 { (p - c) / r } else { DVec2::X };
        let text = if diameter {
            self.d.measure = r * 2.0 * st.dimlfac;
            self.linear_text(r * 2.0, "Ø")
        } else {
            self.d.measure = r * st.dimlfac;
            self.linear_text(r, "R")
        };
        let th = self.text_height();
        let tw = self.text_width(&text);
        let gap = st.dimgap * self.scale();
        let asz = st.dimasz * self.scale();
        let (inside, mut tc) = if self.d.user_text_position {
            let tc = self.pt(1);
            (tc.distance(c) < r, tc)
        } else {
            let mut inside = if diameter { r * 2.0 > tw + asz * 4.0 + gap * 2.0 } else { r > tw + asz * 2.0 + gap * 2.0 };
            if st.dimtix != 0 {
                inside = true;
            }
            if inside {
                let t = if diameter { 0.0 } else { r / 2.0 };
                let ta = if st.dimtih != 0 { 0.0 } else { readable_angle(ang(u)) };
                let mut tc = c + u * t;
                if st.dimtad != 0 {
                    let sign = if st.dimtad == 4 { -1.0 } else { 1.0 };
                    tc += DVec2::new(-ta.sin(), ta.cos()) * (th / 2.0 + gap) * sign;
                }
                (true, tc)
            } else {
                (false, p + u * (asz * 2.0 + gap + tw / 2.0))
            }
        };
        if inside {
            // la línea con el texto donde está (el `AddDimLineAt` de Gambas); un radio no tiene marcador en el centro
            let user = self.d.user_text_position;
            self.set_pt(1, tc);
            self.d.user_text_position = true;
            tc = if diameter {
                self.dim_line(c - u * r, p, &text, DVec2::ZERO)
            } else {
                let keep = (self.st.dimsah, self.st.dimblk1.clone(), self.st.dimblk2.clone());
                self.st.dimblk2 = self.marker_name(2);
                self.st.dimblk1 = "_NONE".into();
                self.st.dimsah = 1;
                let tc = self.dim_line(c, p, &text, DVec2::ZERO);
                (self.st.dimsah, self.st.dimblk1, self.st.dimblk2) = keep;
                tc
            };
            self.d.user_text_position = user;
        } else {
            let mk = self.marker_name(2);
            self.marker(&mk, p, ang(-u));
            self.leader_text(p, &text, tc, false);
            self.center_mark(c, r);
        }
        self.set_pt(1, tc);
    }

    /// Ángulos y longitudes de arco: el arco centrado en el vértice 15 por 10 (`MakeAngular`).
    fn angular(&mut self, arc_length: bool) {
        let st = self.st.clone();
        let v = self.pt(5);
        let r = self.pt(0).distance(v);
        if r == 0.0 {
            return;
        }
        let a1 = ang(self.pt(3) - v);
        let a2 = ang(self.pt(4) - v);
        let loc = ang(self.pt(0) - v);
        // el lado del ángulo en que está el arco
        let (start, end) = if angle_in_sweep(loc, a1, a2) { (a1, a2) } else { (a2, a1) };
        let sweep = (end - start).rem_euclid(TAU);
        let r1 = self.pt(3).distance(v);
        let text = if arc_length {
            self.d.measure = sweep * r1 * st.dimlfac;
            self.d.arc_start = start;
            self.d.arc_end = end;
            self.linear_text(sweep * r1, "L=")
        } else {
            self.d.measure = sweep.to_degrees();
            self.angular_text(sweep.to_degrees())
        };
        let th = self.text_height();
        let tw = self.text_width(&text);
        let gap = st.dimgap * self.scale();
        let asz = st.dimasz * self.scale();
        let tick = is_tick(&self.marker_name(1)) || is_tick(&self.marker_name(2));
        // líneas de extensión, en los lados
        if st.dimse1 == 0 {
            self.radial_ext(v, a1, self.pt(3).distance(v), r);
        }
        if st.dimse2 == 0 {
            self.radial_ext(v, a2, self.pt(4).distance(v), r);
        }
        let arrows_out = !tick && sweep * r < asz * 2.2;
        // el texto
        let am = start + sweep / 2.0;
        let (tc, mut ta) = if self.d.user_text_position {
            let tc = self.pt(1);
            (tc, readable_angle(ang(tc - v) - PI / 2.0))
        } else {
            let ra = match st.dimtad {
                1 | 2 => r + th / 2.0 + gap,
                4 => r - th / 2.0 - gap,
                _ => r,
            };
            (v + ra * DVec2::from_angle(am), readable_angle(am - PI / 2.0))
        };
        if st.dimtih != 0 {
            ta = 0.0;
        }
        // un texto sobre el arco lo corta
        let on_arc = (tc.distance(v) - r).abs() < th / 2.0 + gap / 2.0 && angle_in_sweep(ang(tc - v), start, end);
        if on_arc && !text.is_empty() {
            let half = (tw / 2.0 + gap) / r;
            let rel = (ang(tc - v) - start).rem_euclid(TAU);
            if rel - half > 0.0 {
                self.arc(v, r, start.to_degrees(), (start + rel - half).to_degrees());
            }
            if rel + half < sweep {
                self.arc(v, r, (start + rel + half).to_degrees(), (start + sweep).to_degrees());
            }
        } else if sweep > 0.0 {
            self.arc(v, r, start.to_degrees(), (start + sweep).to_degrees());
        }
        // marcadores, tangentes al arco
        let (m1, m2) = (self.marker_name(1), self.marker_name(2));
        let (ps, pe) = (v + r * DVec2::from_angle(start), v + r * DVec2::from_angle(end));
        if arrows_out {
            self.marker(&m1, ps, start + PI / 2.0);
            self.marker(&m2, pe, end - PI / 2.0);
            let da = (asz * 2.0 / r).to_degrees();
            self.arc(v, r, start.to_degrees() - da, start.to_degrees());
            self.arc(v, r, end.to_degrees(), end.to_degrees() + da);
        } else {
            self.marker(&m1, ps, start - PI / 2.0);
            self.marker(&m2, pe, end + PI / 2.0);
        }
        self.text(&text, tc, ta);
        self.set_pt(1, tc);
    }

    /// La línea de extensión de un lado: del punto medido hasta el arco.
    fn radial_ext(&mut self, v: DVec2, angle: f64, r_point: f64, r_arc: f64) {
        let (exo, exe) = (self.st.dimexo * self.scale(), self.st.dimexe * self.scale());
        let d = DVec2::from_angle(angle);
        if r_arc > r_point + exo {
            self.line(v + (r_point + exo) * d, v + (r_arc + exe) * d, Part::ExtLine);
        } else if r_arc < r_point - exo {
            self.line(v + (r_point - exo) * d, v + (r_arc - exe) * d, Part::ExtLine);
        }
    }

    /// Ordenada: X (una guía vertical) o Y de 13 desde el origen 10, la guía hasta 14.
    fn ordinate(&mut self) {
        let st = self.st.clone();
        let (p0, p3, p4) = (self.pt(0), self.pt(3), self.pt(4));
        let x = self.d.ordinate_x;
        let value = if x { p3.x - p0.x } else { p3.y - p0.y };
        self.d.measure = value.abs() * st.dimlfac;
        let text = self.linear_text(value.abs(), "");
        let exo = st.dimexo * self.scale();
        let k = st.dimasz * self.scale();
        let tw = self.text_width(&text);
        let gap = st.dimgap * self.scale();
        // a: a lo largo de la guía, b: a través de ella; se trabaja en los ejes propios de la guía y luego se devuelve
        let along = |p: DVec2| if x { p.y } else { p.x };
        let across = |p: DVec2| if x { p.x } else { p.y };
        let put = |a: f64, b: f64| if x { DVec2::new(b, a) } else { DVec2::new(a, b) };
        let mut sgn = (along(p4) - along(p3)).signum();
        if along(p4) == along(p3) {
            sgn = 1.0;
        }
        let a = along(p3) + sgn * exo;
        if (across(p4) - across(p3)).abs() < 1e-9 {
            self.line(put(a, across(p3)), p4, Part::ExtLine);
        } else {
            // con un quiebre
            let mut b = along(p4) - sgn * k * 2.0;
            if (b - a) * sgn < 0.0 {
                b = a;
            }
            self.line(put(a, across(p3)), put(b, across(p3)), Part::ExtLine);
            self.line(put(b, across(p3)), put(along(p4) - sgn * k, across(p4)), Part::ExtLine);
            self.line(put(along(p4) - sgn * k, across(p4)), p4, Part::ExtLine);
        }
        let mut ta = if x { PI / 2.0 } else { 0.0 };
        let mut tc = put(along(p4) + sgn * (tw / 2.0 + gap), across(p4));
        if self.d.user_text_position {
            tc = self.pt(1);
        }
        if st.dimtoh != 0 {
            ta = 0.0;
        }
        self.text(&text, tc, ta);
        self.set_pt(1, tc);
    }
}

/// Las marcas oblicuas hacen que la línea de cota siga DIMDLE más allá de las líneas de extensión.
fn is_tick(name: &str) -> bool {
    matches!(name.to_uppercase().as_str(), "_OBLIQUE" | "_ARCHTICK" | "_INTEGRAL")
}

/// Un número con los decimales del estilo y la supresión de ceros (DIMZIN 4: el cero inicial, 8: los finales), el
/// separador decimal un código de carácter (0: un punto). No depende del idioma del sistema.
pub fn format_number(value: f64, decimals: i32, zero_suppress: i32, separator: i32) -> String {
    let dec = decimals.clamp(0, 8) as u32;
    let pow = 10u64.pow(dec);
    let n = (value.abs() * pow as f64 + 0.5) as u64;
    let negative = value < 0.0 && n != 0;
    let mut int = (n / pow).to_string();
    let mut frac = if dec > 0 { format!("{:0width$}", n % pow, width = dec as usize) } else { String::new() };
    if zero_suppress & 8 != 0 {
        while frac.ends_with('0') {
            frac.pop();
        }
    }
    if zero_suppress & 4 != 0 && int == "0" && !frac.is_empty() {
        int.clear();
    }
    let sep = if separator > 0 { char::from_u32(separator as u32).unwrap_or('.') } else { '.' };
    if !frac.is_empty() {
        int = format!("{int}{sep}{frac}");
    }
    if int.is_empty() {
        int = "0".into();
    }
    if negative { format!("-{int}") } else { int }
}

/// Un ángulo de texto que se lee bien: -90° a 90° (radianes).
fn readable_angle(a: f64) -> f64 {
    let mut a = a % TAU;
    if a < 0.0 {
        a += TAU;
    }
    if a > PI / 2.0 + 0.0001 && a <= 3.0 * PI / 2.0 + 0.0001 {
        a -= PI;
    }
    if a > 3.0 * PI / 2.0 {
        a -= TAU;
    }
    a
}

/// Quita [t0, t1] de los trozos.
fn cut_segments(segs: &[[f64; 2]], t0: f64, t1: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for s in segs {
        let (a, b) = (s[0].min(s[1]), s[0].max(s[1]));
        if b <= t0 || a >= t1 {
            out.push([a, b]);
        } else {
            if a < t0 {
                out.push([a, t0]);
            }
            if b > t1 {
                out.push([t1, b]);
            }
        }
    }
    out
}

/// Si `a` está en el barrido antihorario de `a0` a `a1`.
fn angle_in_sweep(a: f64, a0: f64, a1: f64) -> bool {
    (a - a0).rem_euclid(TAU) <= (a1 - a0).rem_euclid(TAU)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dim(kind: DimensionKind, pts: &[(usize, (f64, f64))]) -> Entity {
        let mut points = [DVec3::ZERO; 8];
        for (k, (x, y)) in pts {
            points[*k] = DVec3::new(*x, *y, 0.0);
        }
        let d = Dimension {
            kind,
            style: "standard".into(),
            block: String::new(),
            keep_file_block: false,
            points,
            rotation: 0.0,
            oblique: 0.0,
            measure: 0.0,
            text_rotation: 0.0,
            horizontal_direction: 0.0,
            leader_length: 0.0,
            arc_start: 0.0,
            arc_end: 0.0,
            jog_angle: 0.0,
            attachment: 5,
            text_override: String::new(),
            user_text_position: false,
            ordinate_x: false,
            overrides: vec![],
        };
        Entity {
            handle: Handle(1),
            layer: "0".into(),
            color: 256,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind: EntityKind::Dimension(d),
        }
    }

    fn texts(parts: &[Entity]) -> Vec<String> {
        parts.iter().filter_map(|p| if let EntityKind::MText(m) = &p.kind { Some(m.content.plain()) } else { None }).collect()
    }

    #[test]
    fn numbers_as_the_style_says() {
        assert_eq!(format_number(12.5, 4, 0, 46), "12.5000");
        assert_eq!(format_number(12.5, 4, 8, 44), "12,5");
        assert_eq!(format_number(0.25, 2, 4, 0), ".25");
        assert_eq!(format_number(-0.001, 2, 0, 0), "0.00");
        assert_eq!(format_number(3.0, 2, 8, 0), "3");
    }

    #[test]
    fn a_linear_dimension() {
        let mut drw = Drawing::blank();
        // horizontal, de 30 de largo, la línea 10 arriba
        let mut e = dim(DimensionKind::Linear, &[(3, (0.0, 0.0)), (4, (30.0, 5.0)), (0, (12.0, 15.0))]);
        let block = new_block(&mut drw, &mut e).unwrap();
        let EntityKind::Dimension(d) = &e.kind else { panic!() };
        assert!(d.block.starts_with("*D") && !d.keep_file_block);
        assert!((d.measure - 30.0).abs() < 1e-12);
        assert_eq!(d.points[0].truncate(), DVec2::new(30.0, 15.0));
        let parts: Vec<Entity> = block.entities.values().cloned().collect();
        assert_eq!(texts(&parts), ["30"]);
        // dos líneas de extensión, la línea en dos (¿el texto la corta? no: está encima), dos flechas rellenas
        let lines = parts.iter().filter(|p| matches!(p.kind, EntityKind::Line(_))).count();
        let solids = parts.iter().filter(|p| matches!(p.kind, EntityKind::Solid(_))).count();
        assert_eq!((lines, solids), (3, 2));
        // el texto sobre el medio de la línea
        assert!((d.points[1].x - 15.0).abs() < 1e-9 && d.points[1].y > 15.0);
    }

    #[test]
    fn radius_angle_and_ordinate() {
        let drw = Drawing::blank();
        let e = dim(DimensionKind::Radius, &[(0, (0.0, 0.0)), (5, (20.0, 0.0))]);
        let (d, parts) = build(&drw, &e).unwrap();
        assert_eq!(texts(&parts), ["R20"]);
        assert!((d.measure - 20.0).abs() < 1e-12);
        let e = dim(DimensionKind::Angular3Point, &[(5, (0.0, 0.0)), (3, (10.0, 0.0)), (4, (0.0, 10.0)), (0, (7.0, 7.0))]);
        let (d, parts) = build(&drw, &e).unwrap();
        assert!((d.measure - 90.0).abs() < 1e-9);
        assert_eq!(texts(&parts), ["90°"]);
        let e = dim(DimensionKind::Diameter, &[(5, (10.0, 0.0)), (0, (-10.0, 0.0))]);
        assert_eq!(texts(&build(&drw, &e).unwrap().1), ["Ø20"]);
        let mut e = dim(DimensionKind::Ordinate, &[(0, (0.0, 0.0)), (3, (12.0, 3.0)), (4, (12.0, 20.0))]);
        if let EntityKind::Dimension(d) = &mut e.kind {
            d.ordinate_x = true;
        }
        let (d, parts) = build(&drw, &e).unwrap();
        assert!((d.measure - 12.0).abs() < 1e-12);
        assert_eq!(texts(&parts), ["12"]);
    }
}
