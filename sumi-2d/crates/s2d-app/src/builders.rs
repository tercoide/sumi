//! Las entidades que Gambas construye con `cadEntityBuilder` y que las otras herramientas no dibujan: cada
//! `NewParameter`, por los nombres de paso de sumi-2d. Un paso toma un clic, o un punto escrito como x,y o @dx,dy; Esc
//! cancela.
//! - Rayo (`cadRay`): su inicio, luego un punto por donde pasa; más rayos desde el mismo inicio hasta Enter.
//! - Spline (`cadSPLine`): sus puntos de control (sujeta los extremos, uniforme, cúbica desde que tiene cuatro; con
//!   menos, del grado que permiten, así que se ve como curva desde el tercero). C cierra (tres puntos como mínimo: el
//!   último es el primero), U deshace el último punto, Enter termina (dos puntos como mínimo).
//! - Sólido (`cadSolid`): cuatro esquinas en el orden en zigzag del DXF (1, 2, luego 3 bajo 1 y 4 bajo 2); Enter en la
//!   cuarta hace un triángulo. Sin área no se hace.
//! - Cara 3D (`cad3DFACE`): sus esquinas alrededor; I hace invisible la arista desde la esquina siguiente; Enter en la
//!   cuarta hace un triángulo, antes cancela.
//! - Multilínea (`cadMLine`): sus vértices; J cambia la justificación (arriba, cero, abajo), S y un número la escala
//!   (S20), C cierra (tres puntos), U deshace, Enter termina. Para empezar, el estilo, escala y justificación actuales
//!   del dibujo.
//! - Directriz (`cadLeader`): desde la flecha, sus vértices; S la hace curva o recta, U deshace, Enter termina los
//!   puntos; luego su texto (Enter: ninguno), un MTEXT tras un gancho horizontal, del estilo de cota actual.
//! - Directriz múltiple (`cadMULTILEADER`): como la directriz; el texto cuelga de un quiebre del lado hacia donde va el
//!   último segmento.
//! - Definición de atributo (`cadAttdef`): el punto de inserción, el ángulo, la etiqueta (en mayúsculas, sin
//!   espacios), el aviso (Enter: la etiqueta), el valor por omisión (puede estar vacío).
//! - Texto 3D (`cadText`): el inicio, el ángulo, la altura (Enter: la última), el texto. Se dibuja como el TEXT plano
//!   con que sumi-2d lee el de GambasCAD (sin espesor).
//! - Vista (`cadViewport`), en una hoja de papel: dos esquinas en el papel, luego se muestra el Modelo para marcar la
//!   ventana que muestra (Enter: todo el dibujo); luego de vuelta al papel.
//! - Seleccionar con polilínea (`cadSelection`, `SelectTypePoly`): las esquinas del polígono; Enter selecciona lo que
//!   queda entero adentro (C: lo que toca también).

use glam::{DVec2, DVec3};
use s2d_core::dimension;
use s2d_core::entity::{Attribute, DimensionKind, DxfText, Face3d, LeaderBranch, MLine, MText, MultiLeader, Ray, Solid, Spline, Viewport};
use s2d_core::entity::Leader;
use s2d_core::text::RichText;
use s2d_core::{Entity, EntityKind, Handle};

use crate::doc::Doc;
use crate::i18n::{tf, tr};
use crate::tools::{parse_point, Input, Job, Tool};

/// Las herramientas que se construyen aquí
pub fn builds(tool: Tool) -> bool {
    use Tool::*;
    matches!(tool, Ray | Spline | Solid | Face3d | MLine | Leader | MultiLeader | Attdef | Text3d | Viewport | SelectPoly)
}

/// El paso con que empieza una herramienta
pub fn first_step(tool: Tool) -> &'static str {
    match tool {
        Tool::Attdef => "insert",
        Tool::Text3d => "start",
        Tool::Viewport => "paper1",
        _ => "first",
    }
}

/// Texto 3D: la altura del último (`cadText.LastHeight`), 0 hasta que hay uno
static LAST_HEIGHT: std::sync::Mutex<f64> = std::sync::Mutex::new(0.0);

/// Lo que se construye, además de los puntos del trabajo.
#[derive(Debug, Clone, Default)]
pub struct Build {
    /// Directriz, directriz múltiple: curva
    pub curved: bool,
    /// Cara 3D: las aristas invisibles hasta ahora, y si la próxima lo es
    pub invisible: i32,
    pub next_invisible: bool,
    /// Multilínea
    pub justification: i32,
    pub scale: f64,
    /// Attdef, texto 3D: grados
    pub angle: f64,
    pub height: f64,
    pub tag: String,
    pub prompt: String,
    /// Vista: sus esquinas en el papel y la hoja donde va, una vez dadas
    pub paper: Option<(DVec2, DVec2, usize)>,
    /// Seleccionar con polilínea: lo que la toca también
    pub crossing: bool,
}

impl Build {
    pub fn new(tool: Tool, doc: Option<&Doc>) -> Build {
        let st = doc.map(|d| &d.drawing.settings);
        let mut b = Build { scale: 1.0, ..Default::default() };
        if tool == Tool::MLine {
            if let Some(st) = st {
                b.scale = if st.mline_scale > 0.0 { st.mline_scale } else { 1.0 };
                b.justification = st.mline_justification.clamp(0, 2);
            }
        }
        if matches!(tool, Tool::Attdef | Tool::Text3d) {
            let last = LAST_HEIGHT.lock().map_or(0.0, |h| *h);
            let current = st.map_or(2.5, |s| s.text_height);
            b.height = if tool == Tool::Text3d && last > 0.0 { last } else if current > 0.0 { current } else { 2.5 };
        }
        b
    }
}

fn at(p: DVec2) -> DVec3 {
    p.extend(0.0)
}

/// El `UniformKnots` de Gambas: sujeta los extremos, uniforme (p + 1 ceros, los interiores parejos, p + 1 unos); ninguno si n <= p
fn uniform_knots(n: usize, p: usize) -> Vec<f64> {
    if n <= p {
        return vec![];
    }
    let mut k = vec![0.0; p + 1];
    let inner = n - p;
    k.extend((1..inner).map(|i| i as f64 / inner as f64));
    k.extend(std::iter::repeat_n(1.0, p + 1));
    k
}

/// Una spline por estos puntos de control, de grado 3 o el máximo que permiten
pub fn spline(points: &[DVec2]) -> Option<Spline> {
    if points.len() < 2 {
        return None;
    }
    let p = (points.len() - 1).min(3);
    Some(Spline {
        degree: p as i32,
        flags: 8,
        knots: uniform_knots(points.len(), p),
        knot_tolerance: 1e-10,
        control_points: points.iter().map(|q| at(*q)).collect(),
        control_tolerance: 1e-10,
        weights: vec![],
        fit_points: vec![],
        fit_tolerance: 1e-10,
        start_tangent: None,
        end_tangent: None,
    })
}

/// El estilo de multilínea para las nuevas: el actual del dibujo, si no su primero, si no Standard
fn mline_style(doc: &Doc) -> String {
    let want = &doc.drawing.settings.mline_style;
    let styles = &doc.drawing.mline_styles;
    styles
        .keys()
        .find(|k| k.eq_ignore_ascii_case(want))
        .or_else(|| styles.keys().next())
        .cloned()
        .unwrap_or_else(|| "Standard".into())
}

/// Una multilínea por estos puntos, con sus ingletes
pub(crate) fn mline(doc: &Doc, points: &[DVec2], b: &Build, closed: bool) -> Option<MLine> {
    if points.len() < 2 {
        return None;
    }
    let mut m = MLine { style: mline_style(doc), scale: b.scale, justification: b.justification, flags: 1 | if closed { 2 } else { 0 }, vertices: vec![] };
    m.vertices = points
        .iter()
        .map(|p| s2d_core::entity::MLineVertex { at: at(*p), direction: DVec3::ZERO, miter: DVec3::ZERO, element_params: vec![], fill_params: vec![] })
        .collect();
    m.vertices = s2d_core::geometry::mline_vertices(&m, &doc.drawing);
    Some(m)
}

/// El nombre del estilo de cota actual
pub(crate) fn dim_style(doc: &Doc) -> String {
    let st = &doc.drawing.settings.current_dim_style;
    if !st.is_empty() && doc.drawing.dim_styles.contains_key(st) {
        st.clone()
    } else {
        doc.drawing.dim_styles.keys().next().cloned().unwrap_or("standard".into())
    }
}

/// El tamaño de flecha, altura de texto, separación y estilo de texto del estilo de cota actual, escalados
fn dim_sizes(doc: &Doc) -> (f64, f64, f64, String) {
    let d = dimension::new_dimension(DimensionKind::Linear, &dim_style(doc));
    let st = dimension::style_of(&doc.drawing, &d);
    let k = if st.dimscale > 0.0 { st.dimscale } else { 1.0 };
    (st.dimasz * k, st.dimtxt * k, st.dimgap * k, st.dimtxsty.clone())
}

/// Un texto de una línea simple para una directriz, en `p`, colgando de su medio izquierdo (o derecho)
fn leader_text(doc: &Doc, p: DVec2, text: &str, height: f64, style: &str, right: bool) -> MText {
    let mut content = RichText { height: if height > 0.0 { height } else { 2.5 }, rotation: 0.0, style: if style.is_empty() { "standard".into() } else { style.to_lowercase() }, ..RichText::new() };
    content.set_attachment(if right { 4 } else { 6 });
    content.load(text, true);
    let _ = doc;
    MText { at: at(p), content }
}

/// El lado hacia donde va el último segmento: 1 derecha, -1 izquierda
fn side(points: &[DVec2]) -> f64 {
    match points {
        [.., a, b] if b.x < a.x => -1.0,
        _ => 1.0,
    }
}

/// Una directriz por los puntos (aún sin texto)
fn leader(doc: &Doc, points: &[DVec2], curved: bool) -> Option<Leader> {
    (points.len() >= 2).then(|| Leader {
        points: points.iter().map(|p| at(*p)).collect(),
        style: dim_style(doc),
        arrow: true,
        spline: curved,
        creation: 3,
        hook_direction: if side(points) > 0.0 { 1 } else { 0 },
        hook: 0,
        text_height: 0.0,
        text_width: 0.0,
        annotation: Handle(0),
    })
}

/// Una directriz múltiple con su flecha en el primer punto y su texto (quizá vacío) tras un quiebre desde el último
pub(crate) fn multileader(doc: &Doc, points: &[DVec2], curved: bool, text: &str) -> Option<MultiLeader> {
    let (last, line) = points.split_last()?;
    if line.is_empty() {
        return None;
    }
    let (arrow, height, gap, _) = dim_sizes(doc);
    let s = side(points);
    let dogleg = arrow * 2.0;
    Some(MultiLeader {
        style: "Standard".into(),
        text_at: at(*last + DVec2::new(s * (dogleg + gap), 0.0)),
        text: text.to_string(),
        text_height: height,
        text_attachment: if s > 0.0 { 4 } else { 6 },
        text_direction: DVec2::X,
        arrow_size: arrow,
        landing_gap: gap,
        dogleg_length: dogleg,
        scale: 1.0,
        has_dogleg: true,
        has_landing: true,
        leader_type: if curved { 2 } else { 1 },
        branches: vec![LeaderBranch { connection: at(*last), dogleg_direction: DVec2::new(s, 0.0), dogleg_length: dogleg, lines: vec![line.iter().map(|p| at(*p)).collect()] }],
    })
}

/// Cuatro esquinas a partir de las dadas, la última repetida (un triángulo tiene su cuarta como su tercera)
fn corners(points: &[DVec2]) -> Option<[DVec3; 4]> {
    let last = *points.last()?;
    let c = |i: usize| at(points.get(i).copied().unwrap_or(last));
    Some([c(0), c(1), c(2), c(3)])
}

/// El doble del área del contorno de un sólido (1-2-4-3)
fn solid_area(c: &[DVec3; 4]) -> f64 {
    let ring = [c[0], c[1], c[3], c[2]];
    (0..4).map(|i| ring[i].truncate().perp_dot(ring[(i + 1) % 4].truncate())).sum::<f64>().abs()
}

/// La ventana del Modelo que ajusta al rectángulo de la vista, centrada: su escala y desplazamiento (`FitWindow`)
fn fit_window(lo: DVec2, hi: DVec2, a: DVec2, b: DVec2) -> Option<(f64, DVec2)> {
    let (w, h) = ((b.x - a.x).abs(), (b.y - a.y).abs());
    if !(w > 0.0 && h > 0.0 && w < 1e90 && h < 1e90) {
        return None;
    }
    let scale = ((hi.x - lo.x) / w).min((hi.y - lo.y) / h);
    Some((scale, (lo + hi) / 2.0 - (a + b) / 2.0 * scale))
}

impl Job {
    // El trabajo en curso lleva un `Build` (la construcción en marcha): se usa siempre que la herramienta es de este módulo.
    fn build(&self) -> &Build {
        self.build.as_ref().expect("a builder's job has its Build")
    }

    /// El punto que toma un paso: con clic o escrito (x,y, @dx,dy, @d<a; None: Enter, una palabra o un número)
    fn point_given(&self, input: &Input, mouse: Option<DVec2>) -> Result<Option<DVec2>, String> {
        match input {
            Input::Point(p) => Ok(Some(*p)),
            Input::Text(t) if t.contains([',', '@', '<']) => {
                parse_point(t, self.points.last().copied(), mouse).map(Some)
            }
            _ => Ok(None),
        }
    }

    // Una entrada de un constructor: según el paso, toma un punto, una opción (C, U, J, S, I) o un texto, y avanza al próximo paso.
    pub(crate) fn build_input(&mut self, doc: &mut Doc, input: Input, mouse: Option<DVec2>) -> Result<(), String> {
        if matches!(input, Input::Picked { .. }) {
            return Ok(());
        }
        let text = match &input {
            Input::Text(t) => t.trim().to_string(),
            _ => String::new(),
        };
        let word = text.to_uppercase();
        let enter = matches!(&input, Input::Text(t) if t.trim().is_empty());
        let point = self.point_given(&input, mouse)?;
        // un punto nuevo que es el último otra vez no agrega nada (dos clics en el mismo lugar)
        let fresh = |pts: &[DVec2], p: DVec2| pts.last().is_none_or(|q| q.distance(p) > 1e-9);

        match self.tool {
            Tool::Ray => match (self.step, point) {
                ("first", Some(p)) => {
                    self.points = vec![p];
                    self.step = "through";
                }
                ("through", Some(p)) if p != self.points[0] => {
                    add(doc, "Ray", EntityKind::Ray(Ray { base: at(self.points[0]), through: at(p) }));
                }
                (_, None) if enter => self.step = "done",
                _ => {}
            },
            Tool::Spline | Tool::MLine | Tool::Leader | Tool::MultiLeader | Tool::SelectPoly if self.step != "text" => {
                if let Some(p) = point {
                    if fresh(&self.points, p) {
                        self.points.push(p);
                        self.step = "next";
                    }
                    return Ok(());
                }
                let n = self.points.len();
                match word.as_str() {
                    "U" | "_UNDO" => {
                        self.points.pop();
                        if self.points.is_empty() {
                            self.step = "first";
                        }
                    }
                    "C" | "_CLOSE" if self.tool == Tool::SelectPoly => self.build.as_mut().unwrap().crossing ^= true,
                    "C" | "_CLOSE" if matches!(self.tool, Tool::Spline | Tool::MLine) => {
                        if n < 3 {
                            return Err(tr("Closing needs at least three points"));
                        }
                        self.finish_line(doc, true);
                    }
                    "S" | "_SPLINE" if matches!(self.tool, Tool::Leader | Tool::MultiLeader) => {
                        let b = self.build.as_mut().unwrap();
                        b.curved = !b.curved;
                    }
                    "J" | "_JUST" if self.tool == Tool::MLine => {
                        let b = self.build.as_mut().unwrap();
                        b.justification = (b.justification + 1) % 3;
                    }
                    w if self.tool == Tool::MLine && w.starts_with('S') => {
                        let f: f64 = w[1..].trim().replace(',', ".").parse().map_err(|_| tr("Bad input: S and the scale, as S20"))?;
                        if f <= 0.0 {
                            return Err(tr("Bad input: S and the scale, as S20"));
                        }
                        self.build.as_mut().unwrap().scale = f;
                    }
                    "" | "E" | "_END" => {
                        let least = if self.tool == Tool::SelectPoly { 3 } else { 2 };
                        if n == 0 {
                            self.step = "done";
                        } else if n < least {
                            return Err(if least == 3 { tr("A polygon needs at least three points") } else { tr("At least two points are needed") });
                        } else if matches!(self.tool, Tool::Leader | Tool::MultiLeader) {
                            self.step = "text";
                        } else if self.tool == Tool::SelectPoly {
                            let block = doc.sheet_block();
                            let mut got = doc.pick_polygon(&block, &self.points, self.build().crossing);
                            got.retain(|h| doc.selectable(h));
                            doc.selection = got;
                            self.info = Some(tf("Selected {0} entities", &[&doc.selection.len()]));
                            self.step = "done";
                        } else {
                            self.finish_line(doc, false);
                        }
                    }
                    _ => return Err(tr("Bad input")),
                }
            }
            Tool::Leader | Tool::MultiLeader => {
                // el texto: Enter, ninguno
                if !matches!(input, Input::Text(_)) {
                    return Ok(());
                }
                let raw = match &input {
                    Input::Text(t) => t.trim().to_string(),
                    _ => unreachable!(),
                };
                if self.tool == Tool::MultiLeader {
                    if let Some(m) = multileader(doc, &self.points, self.build().curved, &raw) {
                        add(doc, "Multileader", EntityKind::MultiLeader(m));
                    }
                } else {
                    let added = leader_entities(doc, &self.points, self.build().curved, &raw);
                    if !added.is_empty() {
                        doc.edit("Leader", vec![], vec![], added);
                    }
                }
                self.step = "done";
            }
            Tool::Solid | Tool::Face3d => {
                let k = self.points.len();
                let face = self.tool == Tool::Face3d;
                if face && word == "I" {
                    self.build.as_mut().unwrap().next_invisible = true;
                    return Ok(());
                }
                if let Some(p) = point {
                    if face && self.build().next_invisible {
                        let b = self.build.as_mut().unwrap();
                        b.invisible |= 1 << k;
                        b.next_invisible = false;
                    }
                    self.points.push(p);
                } else if enter {
                    if k < 3 {
                        self.step = "done";
                        return Ok(());
                    }
                    // un triángulo: la cuarta esquina es la tercera; la arista de cierre es 3-1 (bit 2 para ambas)
                    let p = self.points[2];
                    if face && self.build().invisible & 4 != 0 {
                        self.build.as_mut().unwrap().invisible |= 8;
                    }
                    self.points.push(p);
                } else {
                    return Err(tr("Bad input"));
                }
                self.step = ["first", "second", "third", "fourth", "done"][self.points.len().min(4)];
                if self.points.len() == 4 {
                    let c = corners(&self.points).unwrap();
                    if face {
                        add(doc, "3D face", EntityKind::Face3d(Face3d { corners: c, invisible_edges: self.build().invisible }));
                    } else if solid_area(&c) <= 1e-12 {
                        self.step = "done";
                        return Err(tr("The solid has no area"));
                    } else {
                        add(doc, "Solid", EntityKind::Solid(Solid { corners: c }));
                    }
                    self.step = "done";
                }
            }
            Tool::Attdef | Tool::Text3d => self.text_steps(doc, input, &text, point)?,
            Tool::Viewport => self.viewport_steps(doc, point, enter)?,
            _ => {}
        }
        Ok(())
    }

    /// Termina una spline o multilínea
    fn finish_line(&mut self, doc: &mut Doc, closed: bool) {
        let mut pts = self.points.clone();
        match self.tool {
            Tool::Spline => {
                if closed {
                    pts.push(pts[0]);
                }
                if let Some(s) = spline(&pts) {
                    add(doc, "Spline", EntityKind::Spline(s));
                }
            }
            Tool::MLine => {
                if let Some(m) = mline(doc, &pts, self.build(), closed) {
                    add(doc, "Multiline", EntityKind::MLine(m));
                }
            }
            _ => {}
        }
        self.step = "done";
    }

    /// Definición de atributo y texto 3D
    fn text_steps(&mut self, doc: &mut Doc, input: Input, text: &str, point: Option<DVec2>) -> Result<(), String> {
        let enter = text.is_empty() && matches!(input, Input::Text(_));
        let number = || text.replace(',', ".").parse::<f64>().map_err(|_| tr("Bad input: a number"));
        let base = self.points.first().copied().unwrap_or_default();
        match self.step {
            "insert" | "start" => {
                if let Some(p) = point {
                    self.points = vec![p];
                    self.step = "angle";
                }
            }
            "angle" => {
                let a = match (point, enter) {
                    (Some(p), _) => {
                        let d = p - base;
                        if d.length() == 0.0 { 0.0 } else { d.y.atan2(d.x).to_degrees() }
                    }
                    (None, true) => 0.0,
                    _ => number()?,
                };
                self.build.as_mut().unwrap().angle = a;
                self.step = if self.tool == Tool::Attdef { "tag" } else { "height" };
            }
            "height" => {
                let h = match (point, enter) {
                    (Some(p), _) => p.distance(base),
                    (None, true) => self.build().height,
                    _ => number()?,
                };
                if h <= 0.0 {
                    return Err(tr("The height must be more than 0"));
                }
                self.build.as_mut().unwrap().height = h;
                self.step = "text";
            }
            "tag" => {
                let tag = text.to_uppercase().replace(' ', "_");
                if tag.is_empty() {
                    return Err(tr("The tag can't be empty"));
                }
                self.build.as_mut().unwrap().tag = tag;
                self.step = "prompt";
            }
            "prompt" => {
                let b = self.build.as_mut().unwrap();
                b.prompt = if text.is_empty() { b.tag.clone() } else { text.to_string() };
                self.step = "value";
            }
            "value" | "text" => {
                let b = self.build().clone();
                let style = doc.drawing.settings.current_text_style.clone();
                let style = if style.is_empty() { "standard".to_string() } else { style };
                if self.tool == Tool::Attdef {
                    let a = Attribute {
                        at: at(base),
                        align_at: None,
                        text: text.replace('\n', " "),
                        style,
                        height: b.height,
                        rotation: b.angle.to_radians(),
                        width_factor: 1.0,
                        oblique: 0.0,
                        h_justify: 0,
                        v_justify: 0,
                        generation_flags: 0,
                        tag: b.tag,
                        prompt: b.prompt,
                        flags: 0,
                    };
                    add(doc, "Attribute definition", EntityKind::Attdef(a));
                } else {
                    let t = if text.is_empty() { "Text" } else { text };
                    let m = MText::from_dxf_text(&DxfText { at: at(base), align_at: None, text: t, height: b.height, rotation: b.angle.to_radians(), style: &style, width_factor: 1.0, oblique: 0.0, h_justify: 0, v_justify: 0 });
                    if let Ok(mut h) = LAST_HEIGHT.lock() {
                        *h = b.height;
                    }
                    add(doc, "Text", EntityKind::MText(m));
                }
                self.step = "done";
            }
            _ => {}
        }
        Ok(())
    }

    /// Vista: las esquinas del papel, luego la ventana del Modelo
    fn viewport_steps(&mut self, doc: &mut Doc, point: Option<DVec2>, enter: bool) -> Result<(), String> {
        match (self.step, point) {
            ("paper1" | "paper2", _) if !doc.is_paper() => {
                self.step = "done";
                return Err(tr("Viewports go on a paper sheet"));
            }
            ("paper1", Some(p)) => {
                self.points = vec![p];
                self.step = "paper2";
            }
            ("paper2", Some(p)) => {
                let a = self.points[0];
                if a.x == p.x || a.y == p.y {
                    return Err(tr("The viewport has no area"));
                }
                self.build.as_mut().unwrap().paper = Some((a.min(p), a.max(p), doc.sheet));
                // ahora su ventana, en el Modelo
                if let Some(m) = doc.drawing.sheets.iter().position(|s| s.is_model) {
                    doc.sheet = m;
                }
                self.points.clear();
                self.step = "model1";
            }
            ("model1", Some(p)) => {
                self.points = vec![p];
                self.step = "model2";
            }
            ("model2", Some(p)) => {
                let a = self.points[0];
                self.end_viewport(doc, Some((a, p)))?;
            }
            ("model1" | "model2", None) if enter => {
                // todo el dibujo
                let block = doc.model_block();
                let all = doc.bounds(&block);
                self.end_viewport(doc, all)?;
            }
            (_, None) if enter => self.step = "done",
            _ => {}
        }
        Ok(())
    }

    // Crea la vista con su ventana del Modelo (None: todo el dibujo) y vuelve al papel.
    fn end_viewport(&mut self, doc: &mut Doc, window: Option<(DVec2, DVec2)>) -> Result<(), String> {
        let Some((lo, hi, sheet)) = self.build().paper else { return Ok(()) };
        let Some((scale, pan)) = window.and_then(|(a, b)| fit_window(lo, hi, a, b)) else {
            return Err(tr("The window has no area"));
        };
        doc.sheet = sheet;
        let block = doc.sheet_block();
        // los ids siguen a los de la hoja (1 es el papel mismo)
        let id = doc
            .drawing
            .blocks
            .get(&block)
            .map_or(1, |b| b.entities.values().filter_map(|e| if let EntityKind::Viewport(v) = &e.kind { Some(v.id) } else { None }).max().unwrap_or(1))
            .max(1)
            + 1;
        let v = Viewport { id, min: lo, max: hi, pan, scale, status: 1, flags: 0, frozen_layers: vec![] };
        add(doc, "Viewport", EntityKind::Viewport(v));
        self.step = "done";
        Ok(())
    }

    /// Cancelado: una vista cuya ventana se estaba marcando vuelve a su papel
    pub(crate) fn build_abandon(&mut self, doc: &mut Doc) {
        if let (Tool::Viewport, Some(Build { paper: Some((_, _, sheet)), .. })) = (self.tool, &self.build) {
            if *sheet < doc.drawing.sheets.len() {
                doc.sheet = *sheet;
            }
        }
    }

    /// Lo que haría con el mouse en `m` (se muestra mientras se dibuja)
    pub fn build_preview(&self, doc: &Doc, m: DVec2) -> Vec<Entity> {
        let Some(b) = self.build.as_ref() else { return vec![] };
        let mut pts = self.points.clone();
        let wants_more = !matches!(self.step, "text" | "angle" | "height" | "tag" | "prompt" | "value" | "done");
        if wants_more && !pts.is_empty() {
            pts.push(m);
        }
        let kind = match self.tool {
            Tool::Ray if pts.len() == 2 => Some(EntityKind::Ray(Ray { base: at(pts[0]), through: at(pts[1]) })),
            Tool::Spline => spline(&pts).map(EntityKind::Spline),
            Tool::MLine => mline(doc, &pts, b, false).map(EntityKind::MLine),
            Tool::Leader => leader(doc, &pts, b.curved).map(EntityKind::Leader),
            Tool::MultiLeader => multileader(doc, &pts, b.curved, "").map(EntityKind::MultiLeader),
            // un sólido por su contorno (su relleno ocultaría lo que se dibuja debajo)
            Tool::Solid if pts.len() >= 2 => corners(&pts).and_then(|c| crate::tools::polyline(&[c[0], c[1], c[3], c[2], c[0]].map(|q| q.truncate()))),
            Tool::Face3d if pts.len() >= 2 => corners(&pts).map(|c| EntityKind::Face3d(Face3d { corners: c, invisible_edges: b.invisible })),
            Tool::SelectPoly | Tool::Viewport if pts.len() >= 2 => {
                let ring: Vec<DVec2> = if self.tool == Tool::Viewport {
                    let (a, c) = (pts[0], pts[1]);
                    vec![a, DVec2::new(c.x, a.y), c, DVec2::new(a.x, c.y), a]
                } else {
                    pts.iter().copied().chain(std::iter::once(pts[0])).collect()
                };
                crate::tools::polyline(&ring)
            }
            Tool::Attdef | Tool::Text3d if self.step == "angle" || self.step == "height" => crate::tools::polyline(&[pts[0], m]),
            _ => None,
        };
        kind.map(|k| crate::tools::new_entity(Handle(0), "0", doc.is_paper(), k)).into_iter().collect()
    }

    /// El aviso de un constructor
    pub fn build_prompt(&self) -> String {
        let Some(b) = self.build.as_ref() else { return String::new() };
        let just = [tr("top"), tr("zero"), tr("bottom")];
        match (self.tool, self.step) {
            (Tool::Ray, "first") => tr("Ray: start point"),
            (Tool::Ray, _) => tr("Ray: a point it goes through (Enter ends)"),
            (Tool::Spline, "first") => tr("Spline: first point"),
            (Tool::Spline, _) => tr("Spline: next point (Enter ends, C closes, U undo)"),
            (Tool::MLine, "first") => tf("Multiline: first point (J justification: {0}, S scale: {1})", &[&just[b.justification as usize], &b.scale]),
            (Tool::MLine, _) => tf("Multiline: next point (Enter ends, C closes, U undo, J justification: {0}, S scale: {1})", &[&just[b.justification as usize], &b.scale]),
            (Tool::Leader | Tool::MultiLeader, "first") => tf("{0}: the arrow's point", &[&tr(self.tool.name())]),
            (Tool::Leader | Tool::MultiLeader, "text") => tr("Leader text (Enter: no text)"),
            (Tool::Leader | Tool::MultiLeader, _) => tf("{0}: next point (Enter ends, S {1}, U undo)", &[&tr(self.tool.name()), &if b.curved { tr("straight") } else { tr("curved") }]),
            (Tool::Solid, "first") => tr("Solid: first corner"),
            (Tool::Solid, "second") => tr("Solid: second corner"),
            (Tool::Solid, "third") => tr("Solid: third corner (under the first)"),
            (Tool::Solid, _) => tr("Solid: fourth corner (Enter: a triangle)"),
            (Tool::Face3d, "first") => tr("3D face: first corner (I: the next edge invisible)"),
            (Tool::Face3d, "fourth") => tr("3D face: fourth corner, Enter for a triangle (I: the next edge invisible)"),
            (Tool::Face3d, _) if b.next_invisible => tr("3D face: next corner (the edge from it invisible)"),
            (Tool::Face3d, _) => tr("3D face: next corner (I: the next edge invisible)"),
            (Tool::Attdef, "insert") => tr("Attribute definition: insertion point"),
            (Tool::Text3d, "start") => tr("3D text: start point"),
            (Tool::Attdef | Tool::Text3d, "angle") => tf("{0}: angle, or a point [0]", &[&tr(self.tool.name())]),
            (Tool::Text3d, "height") => tf("3D text: height [{0}]", &[&b.height]),
            (Tool::Text3d, _) => tr("3D text: the text"),
            (Tool::Attdef, "tag") => tr("Attribute definition: tag"),
            (Tool::Attdef, "prompt") => tf("Attribute definition: prompt [{0}]", &[&b.tag]),
            (Tool::Attdef, _) => tr("Attribute definition: default value"),
            (Tool::Viewport, "paper1") => tr("Viewport: first corner on the paper"),
            (Tool::Viewport, "paper2") => tr("Viewport: other corner of the viewport"),
            (Tool::Viewport, "model1") => tr("Window to show: first corner in the Model (Enter: all the drawing)"),
            (Tool::Viewport, _) => tr("Window to show: other corner"),
            (Tool::SelectPoly, "first") => tr("Select with polyline: first point"),
            (Tool::SelectPoly, _) if b.crossing => tr("Select with polyline: next point (Enter selects what it touches; C: only what is inside; U undo)"),
            (Tool::SelectPoly, _) => tr("Select with polyline: next point (Enter selects what is inside; C: also what it touches; U undo)"),
            _ => tr(self.tool.name()),
        }
    }

    /// Pasos de un constructor que sólo toman texto escrito
    pub(crate) fn build_typed_only(&self) -> bool {
        self.build.is_some() && matches!(self.step, "text" | "tag" | "prompt" | "value")
    }
}

/// Una directriz por los puntos y, con un texto, el gancho y su MTEXT (el texto primero): las entidades a agregar.
/// None si necesita más puntos.
pub(crate) fn leader_entities(doc: &mut Doc, points: &[DVec2], curved: bool, raw: &str) -> Vec<Entity> {
    let Some(mut l) = leader(doc, points, curved) else { return vec![] };
    let mut added = vec![];
    if !raw.is_empty() {
        let (hook, height, gap, style) = dim_sizes(doc);
        let (prev, last) = (points[points.len() - 2], points[points.len() - 1]);
        let s = side(points);
        // el gancho: un segmento horizontal, salvo que el último ya lo sea
        let mut end = last;
        if (last.y - prev.y).abs() > 1e-9 {
            end = last + DVec2::new(s * hook, 0.0);
            l.points.push(at(end));
            l.hook = 1;
        }
        let t = leader_text(doc, end + DVec2::new(s * gap, 0.0), raw, height, &style, s > 0.0);
        let th = doc.drawing.new_handle();
        let te = doc.new_entity(th, EntityKind::MText(t));
        let shapes = s2d_core::geometry::entity_shapes(&doc.drawing, &te);
        let width = s2d_core::geometry::bounds(&shapes.strokes).map_or(0.0, |(a, b)| b.x - a.x);
        l.annotation = th;
        l.creation = 0;
        l.text_height = height;
        l.text_width = width.max(0.0);
        added.push(te);
    }
    let h = doc.drawing.new_handle();
    added.push(doc.new_entity(h, EntityKind::Leader(l)));
    added
}

// Agrega una entidad a la hoja que se muestra como un comando con el nombre dado.
fn add(doc: &mut Doc, name: &str, kind: EntityKind) {
    let h = doc.drawing.new_handle();
    let e = doc.new_entity(h, kind);
    doc.add_entity(name, e);
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2d_core::Drawing;

    fn doc() -> Doc {
        Doc::new(Drawing::blank(), None)
    }

    fn run(doc: &mut Doc, tool: Tool, inputs: &[&str]) -> Job {
        let mut job = Job::start(tool, Some(doc));
        for i in inputs {
            let input = if i.contains(',') && !i.starts_with('S') { Input::Point(parse_point(i, None, None).unwrap()) } else { Input::Text(i.to_string()) };
            job.input(doc, input, None, 1.0).unwrap();
        }
        job
    }

    fn added(doc: &Doc) -> Vec<Entity> {
        doc.drawing.blocks[&doc.sheet_block()].entities.values().cloned().collect()
    }

    #[test]
    fn knots_as_gambas() {
        assert_eq!(uniform_knots(5, 3), vec![0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0]);
        assert!(uniform_knots(3, 3).is_empty());
        let s = spline(&[DVec2::ZERO, DVec2::X, DVec2::ONE]).unwrap();
        assert_eq!((s.degree, s.knots.len()), (2, 6));
    }

    #[test]
    fn a_spline_closed_and_undone() {
        let mut d = doc();
        let job = run(&mut d, Tool::Spline, &["0,0", "1,0", "1,0", "9,9", "U", "1,1", "C"]);
        assert!(job.done());
        let EntityKind::Spline(s) = &added(&d)[0].kind else { panic!() };
        // el clic repetido y el punto deshecho no están; cerrada: el primero otra vez al final
        assert_eq!(s.control_points.iter().map(|p| p.truncate()).collect::<Vec<_>>(), vec![DVec2::ZERO, DVec2::X, DVec2::ONE, DVec2::ZERO]);
        assert_eq!(s.degree, 3);
    }

    #[test]
    fn rays_from_one_start() {
        let mut d = doc();
        run(&mut d, Tool::Ray, &["0,0", "1,0", "0,1", ""]);
        let e = added(&d);
        assert_eq!(e.len(), 2);
        assert!(matches!(&e[1].kind, EntityKind::Ray(r) if r.base == DVec3::ZERO && r.through == DVec3::Y));
    }

    #[test]
    fn a_leader_with_its_text() {
        let mut d = doc();
        run(&mut d, Tool::Leader, &["0,0", "10,10", "", "Note"]);
        let e = added(&d);
        assert_eq!(e.len(), 2);
        let (EntityKind::MText(t), EntityKind::Leader(l)) = (&e[0].kind, &e[1].kind) else { panic!("{e:?}") };
        assert_eq!(l.annotation, e[0].handle);
        // el gancho, a la derecha
        assert_eq!(l.points.len(), 3);
        assert!(l.points[2].y == 10.0 && l.points[2].x > 10.0 && t.at.x > l.points[2].x);
        assert_eq!(t.content.plain(), "Note");
        // sin texto, sólo la directriz
        let mut d = doc();
        run(&mut d, Tool::Leader, &["0,0", "-10,10", "S", "", ""]);
        assert!(matches!(&added(&d)[..], [Entity { kind: EntityKind::Leader(l), .. }] if l.spline && l.points.len() == 2 && l.annotation == Handle(0)));
    }

    #[test]
    fn a_multileader_to_the_left() {
        let mut d = doc();
        run(&mut d, Tool::MultiLeader, &["0,0", "-10,10", "", "Left"]);
        let EntityKind::MultiLeader(m) = &added(&d)[0].kind else { panic!() };
        assert_eq!(m.branches[0].lines, vec![vec![DVec3::ZERO]]);
        assert_eq!(m.branches[0].connection, DVec3::new(-10.0, 10.0, 0.0));
        assert!(m.text_at.x < -10.0 && m.text_attachment == 6 && m.text == "Left");
    }

    #[test]
    fn solids_faces_and_triangles() {
        let mut d = doc();
        run(&mut d, Tool::Solid, &["0,0", "1,0", "0,1", "1,1"]);
        run(&mut d, Tool::Face3d, &["0,0", "I", "1,0", "1,1", ""]);
        let e = added(&d);
        assert!(matches!(&e[0].kind, EntityKind::Solid(s) if s.corners[3] == DVec3::new(1.0, 1.0, 0.0)));
        // un triángulo: la cuarta es la tercera; la segunda arista invisible
        assert!(matches!(&e[1].kind, EntityKind::Face3d(f) if f.corners[3] == f.corners[2] && f.invisible_edges == 2));
        // en línea: sin área
        let mut j = Job::start(Tool::Solid, Some(&d));
        for p in ["0,0", "1,0", "2,0"] {
            j.input(&mut d, Input::Point(parse_point(p, None, None).unwrap()), None, 1.0).unwrap();
        }
        assert!(j.input(&mut d, Input::Point(DVec2::new(3.0, 0.0)), None, 1.0).is_err());
        assert_eq!(added(&d).len(), 2);
    }

    #[test]
    fn a_multiline_with_scale_and_justification() {
        let mut d = doc();
        run(&mut d, Tool::MLine, &["S2", "J", "0,0", "10,0", "10,10", "C"]);
        let EntityKind::MLine(m) = &added(&d)[0].kind else { panic!() };
        assert_eq!((m.scale, m.justification, m.flags), (2.0, 1, 3));
        assert_eq!(m.vertices.len(), 3);
        // justificación cero, escala 2: en la esquina (10, 0) los elementos se encuentran en (9, 1) y (11, -1)
        let v = &m.vertices[1];
        let ends: Vec<DVec2> = v.element_params.iter().map(|p| (v.at + v.miter * p[0]).truncate()).collect();
        assert!(ends.iter().any(|e| e.distance(DVec2::new(9.0, 1.0)) < 1e-9) && ends.iter().any(|e| e.distance(DVec2::new(11.0, -1.0)) < 1e-9), "{ends:?}");
    }

    #[test]
    fn attribute_definitions_and_texts() {
        let mut d = doc();
        run(&mut d, Tool::Attdef, &["1,2", "90", "part number", "", "A-1"]);
        let EntityKind::Attdef(a) = &added(&d)[0].kind else { panic!() };
        assert_eq!((a.tag.as_str(), a.prompt.as_str(), a.text.as_str()), ("PART_NUMBER", "PART_NUMBER", "A-1"));
        assert!((a.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        run(&mut d, Tool::Text3d, &["0,0", "", "5", "Hello"]);
        let EntityKind::MText(t) = &added(&d)[1].kind else { panic!() };
        assert_eq!((t.content.height, t.content.plain().as_str()), (5.0, "Hello"));
        // el siguiente empieza con esa altura
        assert_eq!(Job::start(Tool::Text3d, Some(&d)).build.unwrap().height, 5.0);
    }

    #[test]
    fn a_viewport_on_paper() {
        let mut d = doc();
        let mut j = Job::start(Tool::Viewport, Some(&d));
        assert!(j.input(&mut d, Input::Point(DVec2::ZERO), None, 1.0).is_err());
        let i = s2d_core::sheets::new_sheet(&mut d.drawing, "Plan", 420.0, 297.0);
        d.sheet = i;
        let mut j = Job::start(Tool::Viewport, Some(&d));
        for p in [DVec2::new(10.0, 10.0), DVec2::new(110.0, 60.0)] {
            j.input(&mut d, Input::Point(p), None, 1.0).unwrap();
        }
        // marcando la ventana en el Modelo
        assert!(!d.is_paper());
        for p in [DVec2::ZERO, DVec2::new(1000.0, 1000.0)] {
            j.input(&mut d, Input::Point(p), None, 1.0).unwrap();
        }
        assert!(j.done() && d.sheet == i);
        let EntityKind::Viewport(v) = &added(&d)[0].kind else { panic!() };
        assert_eq!((v.id, v.min, v.max, v.scale), (2, DVec2::new(10.0, 10.0), DVec2::new(110.0, 60.0), 0.05));
        // su centro muestra el de la ventana
        assert_eq!(DVec2::new(500.0, 500.0) * v.scale + v.pan, DVec2::new(60.0, 35.0));
    }

    #[test]
    fn select_with_a_polygon() {
        let mut d = doc();
        run(&mut d, Tool::Ray, &["0,0", "1,0", ""]);
        add(&mut d, "Line", EntityKind::Line(s2d_core::entity::Line { start: DVec3::new(1.0, 1.0, 0.0), end: DVec3::new(2.0, 1.0, 0.0) }));
        let job = run(&mut d, Tool::SelectPoly, &["0,0", "3,0", "3,3", "0,3", ""]);
        assert_eq!(d.selection.len(), 1);
        assert!(job.info.is_some());
        run(&mut d, Tool::SelectPoly, &["0,-1", "3,-1", "3,3", "0,3", "C", ""]);
        assert_eq!(d.selection.len(), 2);
    }

    #[test]
    fn each_one_saved_and_read_again() {
        let mut d = doc();
        run(&mut d, Tool::Ray, &["0,0", "1,1", ""]);
        run(&mut d, Tool::Spline, &["0,0", "5,5", "10,0", "15,5", ""]);
        run(&mut d, Tool::Solid, &["0,0", "1,0", "0,1", "1,1"]);
        run(&mut d, Tool::Face3d, &["0,0", "1,0", "1,1", "0,1"]);
        run(&mut d, Tool::MLine, &["0,0", "10,0", "10,10", ""]);
        run(&mut d, Tool::Leader, &["0,0", "10,10", "", "Note"]);
        run(&mut d, Tool::MultiLeader, &["0,0", "-10,10", "", "Left"]);
        run(&mut d, Tool::Attdef, &["1,2", "0", "tag", "", "v"]);
        run(&mut d, Tool::Text3d, &["0,0", "", "5", "Hello"]);
        let i = s2d_core::sheets::new_sheet(&mut d.drawing, "Plan", 420.0, 297.0);
        d.sheet = i;
        run(&mut d, Tool::Viewport, &["10,10", "110,60", "0,0", "100,100"]);
        let back = s2d_dxf::read_dxf_bytes(s2d_dxf::dxf_string(&d.drawing).as_bytes()).unwrap().drawing;
        let genders = |drw: &s2d_core::Drawing| {
            // (no la vista propia del papel, que el archivo da a la hoja)
            let mut g: Vec<&str> = drw
                .sheets
                .iter()
                .flat_map(|s| drw.blocks[&s.block].entities.values())
                .filter(|e| !matches!(&e.kind, EntityKind::Viewport(v) if v.id == 1))
                .map(|e| e.kind.gender())
                .collect();
            g.sort();
            g
        };
        assert_eq!(genders(&back), genders(&d.drawing));
        let leader = back.blocks[&back.sheets[0].block].entities.values().find_map(|e| if let EntityKind::Leader(l) = &e.kind { Some(l.clone()) } else { None }).unwrap();
        assert!(back.blocks[&back.sheets[0].block].entities.contains_key(&leader.annotation), "the leader's text");
    }
}
