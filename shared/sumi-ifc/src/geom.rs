//! Geometría IFC como mallas de polígonos: ubicaciones, curvas, perfiles y los sólidos hechos con ellos.
//!
//! Todo está en los ejes propios del archivo (Z arriba) y su unidad de longitud; la importación lo escala y lo gira a lo de sumi.
//! Lo que se lee: ubicaciones locales; polilíneas, curvas compuestas, recortadas, polilíneas indexadas, círculos y elipses;
//! perfiles rectángulo, círculo, I, L, T, U, C, hueco, arbitrario (con vacíos), derivado y compuesto; sólidos de área
//! extruida, breps facetados, modelos de superficie por caparazón y por caras, conjuntos de caras triangulados y poligonales
//! (la teselación de IFC4 e IFC4.3), discos barridos, áreas revueltas, ítems mapeados, y resultados booleanos (su
//! primer operando: el corte no se hace).

use std::cell::RefCell;
use std::collections::HashMap;

use glam::{DMat4, DVec2, DVec3};

use crate::step::{Ent, File, V};

/// Una cara plana: su lazo exterior y sus huecos (ya triangulada cuando tenía huecos).
pub type Face = Vec<DVec3>;

#[derive(Debug, Default, Clone)]
pub struct Mesh {
    pub faces: Vec<Face>,
    /// El color de cada cara, cuando el archivo da estilo a su ítem (RGB 0..1, alfa)
    pub colours: Vec<Option<[f32; 4]>>,
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }
    pub fn points(&self) -> impl Iterator<Item = DVec3> + '_ {
        self.faces.iter().flatten().copied()
    }
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let mut it = self.points();
        let p = it.next()?;
        Some(it.fold((p, p), |(a, b), q| (a.min(q), b.max(q))))
    }
    pub fn transform(&mut self, m: &DMat4) {
        for f in &mut self.faces {
            for p in f.iter_mut() {
                *p = m.transform_point3(*p);
            }
        }
    }
    pub fn append(&mut self, mut o: Mesh) {
        self.faces.append(&mut o.faces);
        self.colours.append(&mut o.colours);
    }
    /// El color que tienen la mayoría de sus caras.
    pub fn main_colour(&self) -> Option<[f32; 4]> {
        let mut count: Vec<([f32; 4], usize)> = Vec::new();
        for c in self.colours.iter().flatten() {
            match count.iter_mut().find(|(k, _)| k == c) {
                Some(e) => e.1 += 1,
                None => count.push((*c, 1)),
            }
        }
        count.into_iter().max_by_key(|e| e.1).map(|e| e.0)
    }
}

/// Un perfil: regiones, cada una un lazo exterior y sus huecos, en el plano del perfil.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub regions: Vec<(Vec<DVec2>, Vec<Vec<DVec2>>)>,
    /// De qué puede estar hecha la sección de un miembro: rect (b, h), círculo (d), I (b, h, tw, tf)...
    pub shape: Option<Shape>,
    /// El nombre propio del perfil (`IPE200`, `W10X49`...), cuando el archivo da uno
    pub name: Option<String>,
    /// Una forma medida hallada con el contorno girado 90 grados: su ancho corre a lo largo de la y del perfil
    pub turned: bool,
    /// Su forma se midió desde un contorno dibujado (su ancho a lo largo de la x del perfil, o la y cuando está girado), no se dio
    pub measured: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Rect { b: f64, h: f64 },
    Circle { d: f64 },
    I { b: f64, h: f64, tw: f64, tf: f64 },
}

/// El cuerpo de un elemento: su malla, y cuando es una extrusión, esa extrusión (en el marco del elemento).
#[derive(Debug, Clone, Default)]
pub struct Body {
    pub mesh: Mesh,
    pub extrusion: Option<Extrusion>,
}

#[derive(Debug, Clone)]
pub struct Extrusion {
    pub profile: Profile,
    /// El plano del perfil: x e y en él, z = su normal; en el marco del elemento.
    pub frame: DMat4,
    /// El vector de extrusión, en el marco del elemento.
    pub dir: DVec3,
}

pub struct Geom<'a> {
    pub f: &'a File,
    /// Radianes en una de las unidades de ángulo plano del archivo
    pub angle: f64,
    /// Id de ítem -> su color (`IfcStyledItem`)
    pub styles: HashMap<u32, [f32; 4]>,
    placements: RefCell<HashMap<u32, DMat4>>,
    /// Lo que no se leyó: tipo de entidad -> cuántas veces
    pub skipped: RefCell<HashMap<String, usize>>,
}

const ARC_STEP: f64 = std::f64::consts::PI / 12.0;

impl<'a> Geom<'a> {
    pub fn new(f: &'a File, angle: f64) -> Self {
        let mut g = Geom {
            f,
            angle,
            styles: HashMap::new(),
            placements: RefCell::new(HashMap::new()),
            skipped: RefCell::new(HashMap::new()),
        };
        g.read_styles();
        g
    }

    fn skip(&self, ty: &str) {
        *self.skipped.borrow_mut().entry(ty.to_string()).or_default() += 1;
    }

    // ------------------------------------------------------------------ estilos

    fn read_styles(&mut self) {
        let f = self.f;
        for e in f.ents.values() {
            if e.ty != "IFCSTYLEDITEM" {
                continue;
            }
            let Some(item) = e.a(0).as_ref() else { continue };
            if let Some(c) = self.style_colour(e.a(1)) {
                self.styles.insert(item, c);
            }
        }
    }

    /// El color de una lista de estilos (IFC2x3: asignaciones de estilo de presentación; IFC4: estilos de superficie).
    pub fn style_colour(&self, v: &V) -> Option<[f32; 4]> {
        for r in v.refs() {
            let e = self.f.get(r)?;
            let c = match e.ty.as_str() {
                "IFCPRESENTATIONSTYLEASSIGNMENT" => self.style_colour(e.a(0)),
                "IFCSURFACESTYLE" => e.a(2).refs().iter().find_map(|&s| self.surface_colour(s)),
                _ => None,
            };
            if c.is_some() {
                return c;
            }
        }
        None
    }

    fn surface_colour(&self, id: u32) -> Option<[f32; 4]> {
        let e = self.f.get(id)?;
        match e.ty.as_str() {
            "IFCSURFACESTYLESHADING" | "IFCSURFACESTYLERENDERING" => {
                let c = self.f.at(e.a(0))?;
                let (r, g, b) = (c.a(1).as_f64()?, c.a(2).as_f64()?, c.a(3).as_f64()?);
                let t = e.a(1).as_f64().unwrap_or(0.0);
                Some([r as f32, g as f32, b as f32, (1.0 - t).clamp(0.05, 1.0) as f32])
            }
            _ => None,
        }
    }

    // ------------------------------------------------------------------ puntos y ubicaciones

    pub fn point(&self, v: &V) -> Option<DVec3> {
        let e = self.f.at(v)?;
        let c = e.a(0).floats();
        Some(DVec3::new(
            *c.first()?,
            c.get(1).copied().unwrap_or(0.0),
            c.get(2).copied().unwrap_or(0.0),
        ))
    }

    fn direction(&self, v: &V) -> Option<DVec3> {
        let e = self.f.at(v)?;
        let c = e.a(0).floats();
        DVec3::new(
            *c.first()?,
            c.get(1).copied().unwrap_or(0.0),
            c.get(2).copied().unwrap_or(0.0),
        )
        .try_normalize()
    }

    /// `IfcAxis2Placement3D` / `2D`: su marco.
    pub fn axis2(&self, v: &V) -> DMat4 {
        let Some(e) = self.f.at(v) else {
            return DMat4::IDENTITY;
        };
        let o = self.point(e.a(0)).unwrap_or(DVec3::ZERO);
        match e.ty.as_str() {
            "IFCAXIS2PLACEMENT3D" => {
                let z = self.direction(e.a(1)).unwrap_or(DVec3::Z);
                let r = self.direction(e.a(2)).unwrap_or(DVec3::X);
                frame(o, z, r)
            }
            "IFCAXIS2PLACEMENT2D" => {
                let r = self.direction(e.a(1)).unwrap_or(DVec3::X);
                frame(o, DVec3::Z, r)
            }
            _ => DMat4::IDENTITY,
        }
    }

    /// `IfcLocalPlacement`: toda la cadena hasta el mundo.
    pub fn placement(&self, id: Option<u32>) -> DMat4 {
        let Some(id) = id else { return DMat4::IDENTITY };
        if let Some(m) = self.placements.borrow().get(&id) {
            return *m;
        }
        let m = match self.f.get(id) {
            Some(e) if e.ty == "IFCLOCALPLACEMENT" => {
                // un ciclo no puede dar vueltas: la entrada se fija antes de subir
                self.placements.borrow_mut().insert(id, DMat4::IDENTITY);
                self.placement(e.a(0).as_ref()) * self.axis2(e.a(1))
            }
            _ => DMat4::IDENTITY,
        };
        self.placements.borrow_mut().insert(id, m);
        m
    }

    /// `IfcCartesianTransformationOperator2D/3D` (y sus formas no uniformes).
    fn operator(&self, v: &V) -> DMat4 {
        let Some(e) = self.f.at(v) else {
            return DMat4::IDENTITY;
        };
        let three = e.ty.contains("3D");
        let x = self.direction(e.a(0)).unwrap_or(DVec3::X);
        let o = self.point(e.a(2)).unwrap_or(DVec3::ZERO);
        let s = e.a(3).as_f64().unwrap_or(1.0);
        let z = if three { self.direction(e.a(4)).unwrap_or(DVec3::Z) } else { DVec3::Z };
        let (s2, s3) = if e.ty.contains("NONUNIFORM") {
            let s2 = e.a(if three { 5 } else { 4 }).as_f64().unwrap_or(s);
            (s2, if three { e.a(6).as_f64().unwrap_or(s) } else { 1.0 })
        } else {
            (s, if three { s } else { 1.0 })
        };
        frame(o, z, x) * DMat4::from_scale(DVec3::new(s, s2, s3))
    }

    // ------------------------------------------------------------------ curvas

    /// Una curva como puntos (z = 0 para las 2D).
    pub fn curve(&self, v: &V) -> Vec<DVec3> {
        let Some(e) = self.f.at(v) else { return vec![] };
        match e.ty.as_str() {
            "IFCPOLYLINE" => e.a(0).as_list().iter().filter_map(|p| self.point(p)).collect(),
            "IFCCOMPOSITECURVE" | "IFCCOMPOSITECURVEONSURFACE" => {
                let mut out: Vec<DVec3> = Vec::new();
                for s in e.a(0).refs() {
                    let Some(seg) = self.f.get(s) else { continue };
                    // IfcCompositeCurveSegment(Transition, SameSense, ParentCurve)
                    let mut pts = self.curve(seg.a(2));
                    if seg.a(1).as_enum() == Some("F") {
                        pts.reverse();
                    }
                    join(&mut out, pts);
                }
                out
            }
            "IFCTRIMMEDCURVE" => self.trimmed(e),
            "IFCINDEXEDPOLYCURVE" => self.indexed_poly_curve(e),
            "IFCCIRCLE" | "IFCELLIPSE" => {
                let n = 24;
                let mut pts: Vec<DVec3> =
                    (0..n).map(|i| self.conic_at(e, i as f64 * std::f64::consts::TAU / n as f64)).collect();
                pts.push(pts[0]);
                pts
            }
            "IFCLINE" => {
                let p = self.point(e.a(0)).unwrap_or(DVec3::ZERO);
                vec![p, p + self.vector(e.a(1))]
            }
            ty => {
                self.skip(ty);
                vec![]
            }
        }
    }

    fn vector(&self, v: &V) -> DVec3 {
        let Some(e) = self.f.at(v) else { return DVec3::X };
        self.direction(e.a(0)).unwrap_or(DVec3::X) * e.a(1).as_f64().unwrap_or(1.0)
    }

    fn conic_at(&self, e: &Ent, t: f64) -> DVec3 {
        let m = self.axis2(e.a(0));
        let (rx, ry) = if e.ty == "IFCELLIPSE" {
            (e.a(1).as_f64().unwrap_or(1.0), e.a(2).as_f64().unwrap_or(1.0))
        } else {
            let r = e.a(1).as_f64().unwrap_or(1.0);
            (r, r)
        };
        m.transform_point3(DVec3::new(rx * t.cos(), ry * t.sin(), 0.0))
    }

    /// El parámetro de un punto sobre una cónica.
    fn conic_param(&self, e: &Ent, p: DVec3) -> f64 {
        let q = self.axis2(e.a(0)).inverse().transform_point3(p);
        let (rx, ry) = if e.ty == "IFCELLIPSE" {
            (e.a(1).as_f64().unwrap_or(1.0), e.a(2).as_f64().unwrap_or(1.0))
        } else {
            (1.0, 1.0)
        };
        (q.y / ry).atan2(q.x / rx)
    }

    fn trimmed(&self, e: &Ent) -> Vec<DVec3> {
        let Some(basis) = self.f.at(e.a(0)) else { return vec![] };
        let sense = e.a(3).as_enum() != Some("F");
        // cada recorte: un punto, un parámetro, o ambos (el archivo dice cuál preferir: aquí sirven los dos)
        let trim = |v: &V| -> (Option<DVec3>, Option<f64>) {
            let mut pt = None;
            let mut par = None;
            for x in v.as_list() {
                match x {
                    V::Ref(_) => pt = self.point(x),
                    V::Typed(_, b) => par = b.as_f64(),
                    _ => par = par.or(x.as_f64()),
                }
            }
            (pt, par)
        };
        let (p1, t1) = trim(e.a(1));
        let (p2, t2) = trim(e.a(2));
        match basis.ty.as_str() {
            "IFCLINE" => {
                let o = self.point(basis.a(0)).unwrap_or(DVec3::ZERO);
                let d = self.vector(basis.a(1));
                let at = |p: Option<DVec3>, t: Option<f64>| p.or(t.map(|t| o + d * t));
                match (at(p1, t1), at(p2, t2)) {
                    (Some(a), Some(b)) => {
                        if sense {
                            vec![a, b]
                        } else {
                            vec![b, a]
                        }
                    }
                    _ => vec![],
                }
            }
            "IFCCIRCLE" | "IFCELLIPSE" => {
                let par = |p: Option<DVec3>, t: Option<f64>| match (p, t) {
                    (Some(p), _) => Some(self.conic_param(basis, p)),
                    (None, Some(t)) => Some(t * self.angle),
                    _ => None,
                };
                let (Some(a), Some(b)) = (par(p1, t1), par(p2, t2)) else { return vec![] };
                let mut sweep = b - a;
                if sense {
                    while sweep <= 1e-9 {
                        sweep += std::f64::consts::TAU;
                    }
                } else {
                    while sweep >= -1e-9 {
                        sweep -= std::f64::consts::TAU;
                    }
                }
                let n = ((sweep.abs() / ARC_STEP).ceil() as usize).max(2);
                let mut pts: Vec<DVec3> = (0..=n).map(|i| self.conic_at(basis, a + sweep * i as f64 / n as f64)).collect();
                // los extremos exactamente en los puntos de recorte
                if let (Some(p), Some(q)) = (p1, p2) {
                    pts[0] = p;
                    pts[n] = q;
                }
                pts
            }
            _ => self.curve(e.a(0)),
        }
    }

    fn point_list(&self, v: &V) -> Vec<DVec3> {
        let Some(e) = self.f.at(v) else { return vec![] };
        e.a(0)
            .as_list()
            .iter()
            .map(|c| {
                let c = c.floats();
                DVec3::new(
                    c.first().copied().unwrap_or(0.0),
                    c.get(1).copied().unwrap_or(0.0),
                    c.get(2).copied().unwrap_or(0.0),
                )
            })
            .collect()
    }

    fn indexed_poly_curve(&self, e: &Ent) -> Vec<DVec3> {
        let pts = self.point_list(e.a(0));
        let at = |i: i64| pts.get((i - 1).max(0) as usize).copied();
        if e.a(1).is_null() {
            return pts;
        }
        let mut out: Vec<DVec3> = Vec::new();
        for s in e.a(1).as_list() {
            let V::Typed(ty, idx) = s else { continue };
            let idx: Vec<i64> = match idx.as_ref() {
                V::List(l) => l.iter().filter_map(V::as_i64).collect(),
                v => v.as_i64().into_iter().collect(),
            };
            let seg: Vec<DVec3> = if ty == "IFCARCINDEX" && idx.len() == 3 {
                match (at(idx[0]), at(idx[1]), at(idx[2])) {
                    (Some(a), Some(b), Some(c)) => arc3(a, b, c),
                    _ => vec![],
                }
            } else {
                idx.iter().filter_map(|&i| at(i)).collect()
            };
            join(&mut out, seg);
        }
        out
    }

    // ------------------------------------------------------------------ perfiles

    pub fn profile(&self, v: &V) -> Profile {
        let Some(e) = self.f.at(v) else { return Profile::default() };
        let num = |i: usize| e.a(i).as_f64().unwrap_or(0.0);
        let place = |mut p: Profile, at: &V| {
            if !at.is_null() {
                let m = self.axis2(at);
                for (o, hs) in &mut p.regions {
                    for q in o.iter_mut().chain(hs.iter_mut().flatten()) {
                        *q = m.transform_point3(q.extend(0.0)).truncate();
                    }
                }
            }
            p
        };
        let rect = |w: f64, h: f64| {
            vec![
                DVec2::new(-w / 2.0, -h / 2.0),
                DVec2::new(w / 2.0, -h / 2.0),
                DVec2::new(w / 2.0, h / 2.0),
                DVec2::new(-w / 2.0, h / 2.0),
            ]
        };
        let circle = |r: f64| -> Vec<DVec2> {
            (0..24).map(|i| {
                let t = i as f64 * std::f64::consts::TAU / 24.0;
                DVec2::new(r * t.cos(), r * t.sin())
            })
            .collect()
        };
        let poly = |pts: &[(f64, f64)]| pts.iter().map(|&(x, y)| DVec2::new(x, y)).collect::<Vec<_>>();
        let pname = e.a(1).as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let simple = |outer: Vec<DVec2>, holes: Vec<Vec<DVec2>>, shape: Option<Shape>| Profile {
            regions: vec![(outer, holes)],
            shape,
            name: pname.clone(),
            turned: false,
            measured: false,
        };
        match e.ty.as_str() {
            "IFCRECTANGLEPROFILEDEF" => {
                let (b, h) = (num(3), num(4));
                place(simple(rect(b, h), vec![], Some(Shape::Rect { b, h })), e.a(2))
            }
            "IFCROUNDEDRECTANGLEPROFILEDEF" => place(simple(rect(num(3), num(4)), vec![], None), e.a(2)),
            "IFCRECTANGLEHOLLOWPROFILEDEF" => {
                let (b, h, t) = (num(3), num(4), num(5));
                place(simple(rect(b, h), vec![rect(b - 2.0 * t, h - 2.0 * t)], None), e.a(2))
            }
            "IFCCIRCLEPROFILEDEF" => {
                let r = num(3);
                place(simple(circle(r), vec![], Some(Shape::Circle { d: 2.0 * r })), e.a(2))
            }
            "IFCCIRCLEHOLLOWPROFILEDEF" => {
                let (r, t) = (num(3), num(4));
                place(simple(circle(r), vec![circle(r - t)], None), e.a(2))
            }
            "IFCELLIPSEPROFILEDEF" => {
                let (a, b) = (num(3), num(4));
                let pts = (0..24)
                    .map(|i| {
                        let t = i as f64 * std::f64::consts::TAU / 24.0;
                        DVec2::new(a * t.cos(), b * t.sin())
                    })
                    .collect();
                place(simple(pts, vec![], None), e.a(2))
            }
            "IFCISHAPEPROFILEDEF" | "IFCASYMMETRICISHAPEPROFILEDEF" => {
                let (b, h, tw, tf) = (num(3), num(4), num(5), num(6));
                let (x, y, w) = (b / 2.0, h / 2.0, tw / 2.0);
                let o = poly(&[
                    (-x, -y), (x, -y), (x, -y + tf), (w, -y + tf), (w, y - tf), (x, y - tf), (x, y),
                    (-x, y), (-x, y - tf), (-w, y - tf), (-w, -y + tf), (-x, -y + tf),
                ]);
                place(simple(o, vec![], Some(Shape::I { b, h, tw, tf })), e.a(2))
            }
            "IFCLSHAPEPROFILEDEF" => {
                let (d, w, t) = (num(3), e.a(4).as_f64().unwrap_or(num(3)), num(5));
                let (x, y) = (w / 2.0, d / 2.0);
                let o = poly(&[(-x, -y), (x, -y), (x, -y + t), (-x + t, -y + t), (-x + t, y), (-x, y)]);
                place(simple(o, vec![], None), e.a(2))
            }
            "IFCTSHAPEPROFILEDEF" => {
                let (d, fw, tw, tf) = (num(3), num(4), num(5), num(6));
                let (x, y, w) = (fw / 2.0, d / 2.0, tw / 2.0);
                let o = poly(&[(-w, -y), (w, -y), (w, y - tf), (x, y - tf), (x, y), (-x, y), (-x, y - tf), (-w, y - tf)]);
                place(simple(o, vec![], None), e.a(2))
            }
            "IFCUSHAPEPROFILEDEF" => {
                let (d, fw, tw, tf) = (num(3), num(4), num(5), num(6));
                let (x, y) = (fw / 2.0, d / 2.0);
                let o = poly(&[(-x, -y), (x, -y), (x, -y + tf), (-x + tw, -y + tf), (-x + tw, y - tf), (x, y - tf), (x, y), (-x, y)]);
                place(simple(o, vec![], None), e.a(2))
            }
            "IFCCSHAPEPROFILEDEF" => {
                let (d, w, t, g) = (num(3), num(4), num(5), num(6));
                let (x, y) = (w / 2.0, d / 2.0);
                let o = poly(&[
                    (-x, -y), (x, -y), (x, -y + g), (x - t, -y + g), (x - t, -y + t), (-x + t, -y + t),
                    (-x + t, y - t), (x - t, y - t), (x - t, y - g), (x, y - g), (x, y), (-x, y),
                ]);
                place(simple(o, vec![], None), e.a(2))
            }
            "IFCZSHAPEPROFILEDEF" => {
                let (d, fw, tw, tf) = (num(3), num(4), num(5), num(6));
                let (y, w) = (d / 2.0, tw / 2.0);
                let o = poly(&[
                    (-w - fw + tw, -y), (w, -y), (w, y - tf), (w + fw - tw, y - tf), (w + fw - tw, y), (-w, y),
                    (-w, -y + tf), (-w - fw + tw, -y + tf),
                ]);
                place(simple(o, vec![], None), e.a(2))
            }
            "IFCARBITRARYCLOSEDPROFILEDEF" | "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
                let outer = flat(self.curve(e.a(2)));
                let holes = if e.ty == "IFCARBITRARYPROFILEDEFWITHVOIDS" {
                    e.a(3).as_list().iter().map(|c| flat(self.curve(c))).filter(|h| h.len() >= 3).collect()
                } else {
                    vec![]
                };
                if outer.len() < 3 {
                    return Profile::default();
                }
                let found = if holes.is_empty() {
                    measure(&outer).map(|s| (s, false)).or_else(|| {
                        let turned: Vec<DVec2> = outer.iter().map(|q| DVec2::new(q.y, -q.x)).collect();
                        measure(&turned).map(|s| (s, true))
                    })
                } else {
                    None
                };
                let mut p = simple(outer, holes, found.as_ref().map(|f| f.0.clone()));
                p.turned = found.as_ref().is_some_and(|f| f.1);
                p.measured = found.is_some();
                p
            }
            "IFCDERIVEDPROFILEDEF" => {
                let mut p = self.profile(e.a(2));
                let m = self.operator(e.a(3));
                for (o, hs) in &mut p.regions {
                    for q in o.iter_mut().chain(hs.iter_mut().flatten()) {
                        *q = m.transform_point3(q.extend(0.0)).truncate();
                    }
                }
                p.shape = None;
                p
            }
            "IFCCOMPOSITEPROFILEDEF" => Profile {
                regions: e.a(2).as_list().iter().flat_map(|p| self.profile(p).regions).collect(),
                shape: None,
                name: None,
                turned: false,
                measured: false,
            },
            ty => {
                self.skip(ty);
                Profile::default()
            }
        }
    }

    // ------------------------------------------------------------------ sólidos y superficies

    /// Un ítem de representación como malla, en el marco de la representación.
    pub fn item(&self, id: u32) -> Mesh {
        let Some(e) = self.f.get(id) else { return Mesh::default() };
        let mut m = match e.ty.as_str() {
            "IFCEXTRUDEDAREASOLID" | "IFCEXTRUDEDAREASOLIDTAPERED" => {
                let x = self.extrusion(e);
                extrude(&x.profile, &x.frame, x.dir)
            }
            "IFCFACETEDBREP" | "IFCFACETEDBREPWITHVOIDS" | "IFCADVANCEDBREP" => self.shell(e.a(0)),
            "IFCCLOSEDSHELL" | "IFCOPENSHELL" | "IFCCONNECTEDFACESET" => self.shell(&V::Ref(id)),
            "IFCSHELLBASEDSURFACEMODEL" | "IFCFACEBASEDSURFACEMODEL" => {
                let mut m = Mesh::default();
                for s in e.a(0).as_list() {
                    m.append(self.shell(s));
                }
                m
            }
            "IFCTRIANGULATEDFACESET" | "IFCTRIANGULATEDIRREGULARNETWORK" => self.triangulated(e),
            "IFCPOLYGONALFACESET" => self.polygonal(e),
            "IFCMAPPEDITEM" => {
                let Some(src) = self.f.at(e.a(0)) else { return Mesh::default() };
                let t = self.operator(e.a(1)) * self.axis2(src.a(0));
                let mut m = self.representation(src.a(1).as_ref());
                m.transform(&t);
                // el estilo propio del ítem mapeado es para las caras que no tienen
                if let Some(c) = self.styles.get(&id) {
                    for k in m.colours.iter_mut().filter(|k| k.is_none()) {
                        *k = Some(*c);
                    }
                }
                return m;
            }
            "IFCBOOLEANRESULT" | "IFCBOOLEANCLIPPINGRESULT" => {
                // una unión toma ambos; una diferencia con un semiespacio corta por su plano
                let mut m = self.operand(e.a(1));
                match e.a(0).as_enum() {
                    Some("UNION") => m.append(self.operand(e.a(2))),
                    Some("DIFFERENCE") => m = self.subtract(m, e.a(2)),
                    _ => self.skip("boolean intersection (not made)"),
                }
                m
            }
            "IFCSWEPTDISKSOLID" | "IFCSWEPTDISKSOLIDPOLYGONAL" => {
                let path = self.curve(e.a(0));
                tube(&path, e.a(1).as_f64().unwrap_or(0.01))
            }
            "IFCREVOLVEDAREASOLID" => self.revolved(e),
            "IFCBLOCK" => {
                let (x, y, z) = (e.a(1).as_f64().unwrap_or(0.0), e.a(2).as_f64().unwrap_or(0.0), e.a(3).as_f64().unwrap_or(0.0));
                let p = Profile {
                    regions: vec![(vec![DVec2::ZERO, DVec2::new(x, 0.0), DVec2::new(x, y), DVec2::new(0.0, y)], vec![])],
                    shape: None,
                    name: None,
                    turned: false,
                    measured: false,
                };
                extrude(&p, &self.axis2(e.a(0)), DVec3::Z * z)
            }
            ty => {
                self.skip(ty);
                Mesh::default()
            }
        };
        if let Some(c) = self.styles.get(&id) {
            m.colours = vec![Some(*c); m.faces.len()];
        }
        m
    }

    /// Una malla menos un semiespacio (`IfcHalfSpaceSolid`, y los acotados cuyo límite abarca toda la malla, como los recortes
    /// bajo techos de Revit): cortada por su plano, el corte cerrado. Otros sólidos no se quitan.
    fn subtract(&self, m: Mesh, v: &V) -> Mesh {
        let Some(h) = self.f.at(v) else { return m };
        if m.is_empty() {
            return m;
        }
        if !h.ty.contains("HALFSPACE") {
            self.skip("boolean difference with a solid (not made)");
            return m;
        }
        let Some(plane) = self.f.at(h.a(0)).filter(|p| p.ty == "IFCPLANE") else {
            self.skip("half space on a surface that isn't a plane");
            return m;
        };
        let pf = self.axis2(plane.a(0));
        let (o, n) = (pf.w_axis.truncate(), pf.z_axis.truncate());
        // AgreementFlag verdadero: la normal apunta lejos del material del semiespacio, que se va
        let side = if h.a(1).as_enum() == Some("F") { -1 } else { 1 };
        if h.ty == "IFCPOLYGONALBOUNDEDHALFSPACE" {
            // el semiespacio sólo está dentro de su límite (un prisma a lo largo de la z del límite)
            let bf = self.axis2(h.a(2));
            let inv = bf.inverse();
            let mut poly: Vec<DVec2> = self.curve(h.a(3)).into_iter().map(|p| p.truncate()).collect();
            if poly.len() > 1 && poly[0].distance(poly[poly.len() - 1]) < 1e-9 {
                poly.pop();
            }
            let (lo, hi) = m.bounds().unwrap_or_default();
            let tol = (hi - lo).length() * 1e-4;
            if poly.len() < 3 {
                return m;
            }
            let all_in = m.points().all(|p| {
                let q = inv.transform_point3(p).truncate();
                inside(&poly, q) || near_edge(&poly, q) < tol
            });
            if !all_in {
                // lo que queda: el lado conservado por el plano, y del otro lado lo que queda fuera del prisma
                // (cada lado de un límite convexo toma a su vez lo que está más allá)
                if !convex(&poly) {
                    self.skip("bounded half space cut, boundary not convex (not made)");
                    return m;
                }
                if signed_area(&poly) < 0.0 {
                    poly.reverse();
                }
                let mut out = plane_cut(&m, o, n, side);
                let mut rest = plane_cut(&m, o, n, -side);
                for i in 0..poly.len() {
                    if rest.is_empty() {
                        break;
                    }
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    let d = b - a;
                    let po = bf.transform_point3(a.extend(0.0));
                    let pn = bf.transform_vector3(DVec3::new(d.y, -d.x, 0.0));
                    out.append(plane_cut(&rest, po, pn, 1));
                    rest = plane_cut(&rest, po, pn, -1);
                }
                return out;
            }
        }
        plane_cut(&m, o, n, side)
    }

    fn operand(&self, v: &V) -> Mesh {
        match self.f.at(v) {
            Some(e) if e.ty.contains("HALFSPACE") => Mesh::default(),
            Some(_) => self.item(v.as_ref().unwrap_or(0)),
            None => Mesh::default(),
        }
    }
}

/// Una malla cortada por un plano, conservando el lado al que apunta la normal (lado 1) o el otro (-1), el corte cerrado.
fn plane_cut(m: &Mesh, o: DVec3, n: DVec3, side: i32) -> Mesh {
    if m.is_empty() {
        return Mesh::default();
    }
    let Some(pl) = sumi_geom::meshcut::Plane::new(o, n, side) else { return m.clone() };
    let tag = |c: &Option<[f32; 4]>| -> (String, String) {
        (c.map(|c| format!("{},{},{},{}", c[0], c[1], c[2], c[3])).unwrap_or_default(), String::new())
    };
    let looks: Vec<(String, String)> = m.colours.iter().map(tag).collect();
    let cap = tag(&m.main_colour());
    let (faces, looks, _open) = sumi_geom::meshcut::cut_mesh(&pl, &m.faces, &looks, &cap);
    let colours = looks
        .iter()
        .map(|(c, _)| {
            let v: Vec<f32> = c.split(',').filter_map(|x| x.parse().ok()).collect();
            (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
        })
        .collect();
    Mesh { faces, colours }
}

impl Geom<'_> {
    /// Un sólido de área extruida: su perfil, plano y vector, en el marco del ítem (`Position` aplicada).
    pub fn extrusion(&self, e: &Ent) -> Extrusion {
        let frame = self.axis2(e.a(1));
        let dir = frame.transform_vector3(self.direction(e.a(2)).unwrap_or(DVec3::Z) * e.a(3).as_f64().unwrap_or(0.0));
        Extrusion {
            profile: self.profile(e.a(0)),
            frame,
            dir,
        }
    }

    fn shell(&self, v: &V) -> Mesh {
        let mut m = Mesh::default();
        let Some(sh) = self.f.at(v) else { return m };
        for fr in sh.a(0).refs() {
            let Some(face) = self.f.get(fr) else { continue };
            // IfcFace(Bounds): el límite exterior, si no el primero; los otros son huecos
            let mut outer: Option<Vec<DVec3>> = None;
            let mut holes = Vec::new();
            for b in face.a(0).refs() {
                let Some(bound) = self.f.get(b) else { continue };
                let Some(lp) = self.f.at(bound.a(0)) else { continue };
                let mut pts: Vec<DVec3> = match lp.ty.as_str() {
                    "IFCPOLYLOOP" => lp.a(0).as_list().iter().filter_map(|p| self.point(p)).collect(),
                    "IFCEDGELOOP" => vec![],
                    _ => vec![],
                };
                if bound.a(1).as_enum() == Some("F") {
                    pts.reverse();
                }
                if pts.len() < 3 {
                    continue;
                }
                if bound.ty == "IFCFACEOUTERBOUND" && outer.is_none() {
                    outer = Some(pts);
                } else {
                    holes.push(pts);
                }
            }
            if outer.is_none() && !holes.is_empty() {
                outer = Some(holes.remove(0));
            }
            if let Some(o) = outer {
                add_face(&mut m, o, holes);
            }
        }
        m.colours = vec![None; m.faces.len()];
        m
    }

    fn triangulated(&self, e: &Ent) -> Mesh {
        let pts = self.point_list(e.a(0));
        // IfcTriangulatedFaceSet(Coordinates, Normals, Closed, CoordIndex, PnIndex)
        let pn: Vec<i64> = e.a(4).as_list().iter().filter_map(V::as_i64).collect();
        let at = |i: i64| -> Option<DVec3> {
            let i = if pn.is_empty() { i } else { *pn.get((i - 1).max(0) as usize)? };
            pts.get((i - 1).max(0) as usize).copied()
        };
        let mut m = Mesh::default();
        for t in e.a(3).as_list() {
            let ix: Vec<i64> = t.as_list().iter().filter_map(V::as_i64).collect();
            let f: Vec<DVec3> = ix.iter().filter_map(|&i| at(i)).collect();
            if f.len() == 3 {
                m.faces.push(f);
            }
        }
        m.colours = vec![None; m.faces.len()];
        m
    }

    fn polygonal(&self, e: &Ent) -> Mesh {
        let pts = self.point_list(e.a(0));
        // IfcPolygonalFaceSet(Coordinates, Closed, Faces, PnIndex)
        let pn: Vec<i64> = e.a(3).as_list().iter().filter_map(V::as_i64).collect();
        let at = |i: i64| -> Option<DVec3> {
            let i = if pn.is_empty() { i } else { *pn.get((i - 1).max(0) as usize)? };
            pts.get((i - 1).max(0) as usize).copied()
        };
        let lp = |v: &V| -> Vec<DVec3> { v.as_list().iter().filter_map(V::as_i64).filter_map(&at).collect() };
        let mut m = Mesh::default();
        for fr in e.a(2).refs() {
            let Some(f) = self.f.get(fr) else { continue };
            let outer = lp(f.a(0));
            let holes: Vec<Vec<DVec3>> = if f.ty == "IFCINDEXEDPOLYGONALFACEWITHVOIDS" {
                f.a(1).as_list().iter().map(lp).filter(|h| h.len() >= 3).collect()
            } else {
                vec![]
            };
            if outer.len() >= 3 {
                add_face(&mut m, outer, holes);
            }
        }
        m.colours = vec![None; m.faces.len()];
        m
    }

    fn revolved(&self, e: &Ent) -> Mesh {
        // IfcRevolvedAreaSolid(SweptArea, Position, Axis, Angle): los contornos girados sobre el eje
        let p = self.profile(e.a(0));
        let frame = self.axis2(e.a(1));
        let Some(ax) = self.f.at(e.a(2)) else { return Mesh::default() };
        let o = self.point(ax.a(0)).unwrap_or(DVec3::ZERO);
        let d = self.direction(ax.a(1)).unwrap_or(DVec3::Z);
        let angle = e.a(3).as_f64().unwrap_or(0.0) * self.angle;
        let n = ((angle.abs() / ARC_STEP).ceil() as usize).max(2);
        let mut m = Mesh::default();
        for (outer, holes) in &p.regions {
            for lp in std::iter::once(outer).chain(holes) {
                let rings: Vec<Vec<DVec3>> = (0..=n)
                    .map(|k| {
                        let r = glam::DQuat::from_axis_angle(d, angle * k as f64 / n as f64);
                        lp.iter().map(|q| frame.transform_point3(o + r * (q.extend(0.0) - o))).collect()
                    })
                    .collect();
                for w in rings.windows(2) {
                    for i in 0..lp.len() {
                        let j = (i + 1) % lp.len();
                        m.faces.push(vec![w[0][i], w[0][j], w[1][j], w[1][i]]);
                    }
                }
            }
        }
        m.colours = vec![None; m.faces.len()];
        m
    }

    /// Los ítems de una representación como una sola malla.
    pub fn representation(&self, id: Option<u32>) -> Mesh {
        let mut m = Mesh::default();
        let Some(r) = id.and_then(|i| self.f.get(i)) else { return m };
        for it in r.a(3).refs() {
            m.append(self.item(it));
        }
        m
    }

    /// El cuerpo de un producto: su representación "Body" (o la primera que es sólido o superficie), en el mundo.
    pub fn body(&self, product: &Ent) -> Body {
        let place = self.placement(product.a(5).as_ref());
        let Some(rep) = body_rep(self.f, product) else { return Body::default() };
        let items = self.f.get(rep).map(|r| r.a(3).refs()).unwrap_or_default();
        // una extrusión (directamente o por un recorte) se conserva como tal
        let extrusion = (items.len() == 1)
            .then(|| self.single_extrusion(items[0]))
            .flatten()
            .map(|mut x| {
                x.frame = place * x.frame;
                x.dir = place.transform_vector3(x.dir);
                x
            });
        let mut mesh = self.representation(Some(rep));
        mesh.transform(&place);
        Body { mesh, extrusion }
    }

    fn single_extrusion(&self, id: u32) -> Option<Extrusion> {
        let e = self.f.get(id)?;
        match e.ty.as_str() {
            "IFCEXTRUDEDAREASOLID" => Some(self.extrusion(e)),
            "IFCBOOLEANCLIPPINGRESULT" | "IFCBOOLEANRESULT" => self.single_extrusion(e.a(1).as_ref()?),
            _ => None,
        }
    }

    /// La curva "Axis" de un producto, en el mundo.
    pub fn axis(&self, product: &Ent) -> Vec<DVec3> {
        let place = self.placement(product.a(5).as_ref());
        let Some(shape) = self.f.at(product.a(6)) else { return vec![] };
        for r in shape.a(2).refs() {
            let Some(rep) = self.f.get(r) else { continue };
            if rep.a(1).as_str().is_some_and(|s| s.eq_ignore_ascii_case("Axis")) {
                if let Some(it) = rep.a(3).as_list().first() {
                    return self.curve(it).into_iter().map(|p| place.transform_point3(p)).collect();
                }
            }
        }
        vec![]
    }
}

/// La representación desde la cual construir un producto: "Body", si no "Facetation", si no cualquier sólida o de superficie.
fn body_rep(f: &File, product: &Ent) -> Option<u32> {
    let shape = f.at(product.a(6))?;
    let reps: Vec<(u32, &Ent)> = shape.a(2).refs().into_iter().filter_map(|r| Some((r, f.get(r)?))).collect();
    let id = |e: &Ent| e.a(1).as_str().unwrap_or("").to_ascii_lowercase();
    let kind = |e: &Ent| e.a(2).as_str().unwrap_or("").to_ascii_lowercase();
    reps.iter()
        .find(|(_, e)| id(e) == "body")
        .or_else(|| reps.iter().find(|(_, e)| id(e) == "facetation"))
        .or_else(|| {
            reps.iter().find(|(_, e)| {
                matches!(
                    kind(e).as_str(),
                    "sweptsolid" | "brep" | "advancedbrep" | "csg" | "clipping" | "surfacemodel" | "tessellation"
                        | "mappedrepresentation" | "advancedsweptsolid"
                ) && !matches!(id(e).as_str(), "axis" | "box" | "footprint" | "annotation" | "profile")
            })
        })
        .map(|(r, _)| *r)
}

/// Qué es un contorno dibujado, medido: un rectángulo, un círculo o una I perpendiculares a los ejes del perfil, centrados en el
/// origen (Revit escribe sus perfiles de acero como contornos con sus acuerdos).
pub fn measure(p: &[DVec2]) -> Option<Shape> {
    // respecto de su propio medio (la línea del miembro se toma de su cuerpo)
    let (lo, hi) = p.iter().fold((p[0], p[0]), |(a, b), q| (a.min(*q), b.max(*q)));
    let c = (lo + hi) / 2.0;
    let p: Vec<DVec2> = p.iter().map(|q| *q - c).collect();
    let p = p.as_slice();
    let (lo, hi) = (lo - c, hi - c);
    let (b, h) = (hi.x - lo.x, hi.y - lo.y);
    let c = DVec2::ZERO;
    if b <= 0.0 || h <= 0.0 {
        return None;
    }
    let area = (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>().abs() / 2.0;
    if (area - b * h).abs() < 0.005 * b * h && p.len() <= 8 {
        return Some(Shape::Rect { b, h });
    }
    if (b - h).abs() < 0.01 * b && (area - std::f64::consts::PI * b * b / 4.0).abs() < 0.03 * area && p.len() >= 12 {
        return Some(Shape::Circle { d: b });
    }
    // una I: su alma por el medio, sus alas cerca de las puntas
    let cut_y = |y: f64| -> Vec<f64> {
        let mut xs: Vec<f64> = (0..p.len())
            .filter_map(|i| {
                let (a, q) = (p[i], p[(i + 1) % p.len()]);
                ((a.y - y) * (q.y - y) < 0.0).then(|| a.x + (q.x - a.x) * (y - a.y) / (q.y - a.y))
            })
            .collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    let cut_x = |x: f64| -> Vec<f64> {
        let mut ys: Vec<f64> = (0..p.len())
            .filter_map(|i| {
                let (a, q) = (p[i], p[(i + 1) % p.len()]);
                ((a.x - x) * (q.x - x) < 0.0).then(|| a.y + (q.y - a.y) * (x - a.x) / (q.x - a.x))
            })
            .collect();
        ys.sort_by(f64::total_cmp);
        ys
    };
    let web = cut_y(c.y + h * 1e-4);
    let tip = cut_x(lo.x + b * 0.02);
    if web.len() == 2 && tip.len() == 4 {
        let tw = web[1] - web[0];
        let tf = ((tip[1] - tip[0]) + (tip[3] - tip[2])) / 2.0;
        let ideal = 2.0 * b * tf + (h - 2.0 * tf) * tw;
        if tw < b * 0.8 && tf < h * 0.4 && (area - ideal).abs() < 0.1 * area {
            return Some(Shape::I { b, h, tw, tf });
        }
    }
    None
}

fn signed_area(p: &[DVec2]) -> f64 {
    (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}

fn convex(p: &[DVec2]) -> bool {
    let mut sign = 0.0;
    for i in 0..p.len() {
        let (a, b, c) = (p[i], p[(i + 1) % p.len()], p[(i + 2) % p.len()]);
        let z = (b - a).perp_dot(c - b);
        if z.abs() < 1e-12 {
            continue;
        }
        if sign == 0.0 {
            sign = z.signum();
        } else if z.signum() != sign {
            return false;
        }
    }
    true
}

/// Par-impar: p dentro del polígono.
fn inside(poly: &[DVec2], p: DVec2) -> bool {
    let mut c = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            c = !c;
        }
    }
    c
}

/// A qué distancia está p de las aristas del polígono.
fn near_edge(poly: &[DVec2], p: DVec2) -> f64 {
    (0..poly.len())
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let d = b - a;
            let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            p.distance(a + d * t)
        })
        .fold(f64::MAX, f64::min)
}

/// Un marco desde su origen, z y x (x hecha perpendicular a z; y = z x x).
pub fn frame(o: DVec3, z: DVec3, x: DVec3) -> DMat4 {
    let z = z.try_normalize().unwrap_or(DVec3::Z);
    let mut x = (x - z * x.dot(z)).try_normalize().unwrap_or(DVec3::ZERO);
    if x == DVec3::ZERO {
        x = z.any_orthonormal_vector();
    }
    let y = z.cross(x);
    DMat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), o.extend(1.0))
}

fn flat(pts: Vec<DVec3>) -> Vec<DVec2> {
    let mut v: Vec<DVec2> = pts.into_iter().map(|p| p.truncate()).collect();
    v.dedup_by(|a, b| a.distance(*b) < 1e-9);
    if v.len() > 1 && v[0].distance(v[v.len() - 1]) < 1e-9 {
        v.pop();
    }
    v
}

/// Agrega b a una curva, sin repetir la unión.
fn join(out: &mut Vec<DVec3>, b: Vec<DVec3>) {
    let mut it = b.into_iter();
    if let (Some(last), Some(first)) = (out.last().copied(), it.next()) {
        if last.distance(first) > 1e-9 {
            out.push(first);
        }
    } else if let Some(first) = it.next() {
        out.push(first);
    }
    out.extend(it);
}

/// El arco de a por b hasta c, como puntos.
fn arc3(a: DVec3, b: DVec3, c: DVec3) -> Vec<DVec3> {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    if n.length_squared() < 1e-18 {
        return vec![a, c];
    }
    let centre = a + (ac.length_squared() * n.cross(ab) + ab.length_squared() * ac.cross(n)) / (2.0 * n.length_squared());
    let r = (a - centre).length();
    let u = (a - centre) / r;
    let v = n.normalize().cross(u);
    let ang = |p: DVec3| {
        let d = p - centre;
        let t = d.dot(v).atan2(d.dot(u));
        if t < 0.0 { t + std::f64::consts::TAU } else { t }
    };
    let sweep = ang(c);
    let k = ((sweep / ARC_STEP).ceil() as usize).max(2);
    let mut pts: Vec<DVec3> =
        (0..=k).map(|i| {
            let t = sweep * i as f64 / k as f64;
            centre + (u * t.cos() + v * t.sin()) * r
        })
        .collect();
    pts[k] = c;
    pts
}

/// Una cara plana con huecos: se conserva como un polígono cuando no los tiene, si no triangulada.
fn add_face(m: &mut Mesh, outer: Vec<DVec3>, holes: Vec<Vec<DVec3>>) {
    if holes.is_empty() {
        m.faces.push(outer);
        return;
    }
    let n = sumi_geom::builder::newell(&outer);
    let Some(n) = n.try_normalize() else { return };
    let (u, v) = sumi_geom::builder::plane_axes(n);
    let o = outer[0];
    let to2 = |p: &DVec3| DVec2::new((*p - o).dot(u), (*p - o).dot(v));
    let o2: Vec<DVec2> = outer.iter().map(to2).collect();
    let h2: Vec<Vec<DVec2>> = holes.iter().map(|h| h.iter().map(to2).collect()).collect();
    let (pts, tris) = sumi_geom::builder::triangulate(&o2, &h2);
    for [a, b, c] in tris {
        let back = |q: DVec2| o + u * q.x + v * q.y;
        m.faces.push(vec![back(pts[a]), back(pts[b]), back(pts[c])]);
    }
}

/// Una extrusión como caras: ambos extremos y los lados.
pub fn extrude(p: &Profile, frame: &DMat4, dir: DVec3) -> Mesh {
    let mut m = Mesh::default();
    for (outer, holes) in &p.regions {
        if outer.len() < 3 {
            continue;
        }
        let w = |q: &DVec2| frame.transform_point3(q.extend(0.0));
        let bottom: Vec<DVec3> = outer.iter().map(w).collect();
        let hb: Vec<Vec<DVec3>> = holes.iter().map(|h| h.iter().map(w).collect()).collect();
        let top: Vec<DVec3> = bottom.iter().map(|q| *q + dir).collect();
        let ht: Vec<Vec<DVec3>> = hb.iter().map(|h| h.iter().map(|q| *q + dir).collect()).collect();
        add_face(&mut m, bottom.iter().rev().copied().collect(), hb.iter().map(|h| h.iter().rev().copied().collect()).collect());
        add_face(&mut m, top.clone(), ht.clone());
        for (lo, hi) in std::iter::once((&bottom, &top)).chain(hb.iter().zip(ht.iter())) {
            for i in 0..lo.len() {
                let j = (i + 1) % lo.len();
                m.faces.push(vec![lo[i], lo[j], hi[j], hi[i]]);
            }
        }
    }
    m.colours = vec![None; m.faces.len()];
    m
}

/// Una barra redonda a lo largo de un camino (ocho lados).
fn tube(path: &[DVec3], r: f64) -> Mesh {
    let mut m = Mesh::default();
    for w in path.windows(2) {
        let d = w[1] - w[0];
        let Some(t) = d.try_normalize() else { continue };
        let a = t.any_orthonormal_vector();
        let b = t.cross(a);
        let ring = |c: DVec3| -> Vec<DVec3> {
            (0..8).map(|k| {
                let ang = k as f64 * std::f64::consts::TAU / 8.0;
                c + (a * ang.cos() + b * ang.sin()) * r
            })
            .collect()
        };
        let (r0, r1) = (ring(w[0]), ring(w[1]));
        for k in 0..8 {
            let j = (k + 1) % 8;
            m.faces.push(vec![r0[k], r0[j], r1[j], r1[k]]);
        }
    }
    m.colours = vec![None; m.faces.len()];
    m
}

/// `m` menos el sólido `cutter` cuando es convexo (una caja, un prisma): cada cara se corta por los planos de las caras del
/// cortador y lo que queda adentro se descarta. Un cortador no convexo, o abierto, deja `m` como estaba.
pub fn subtract_convex(m: Mesh, cutter: &Mesh) -> Mesh {
    // los planos del cortador, normales hacia afuera (desde el centro de sus puntos)
    let pts: Vec<DVec3> = cutter.points().collect();
    if pts.len() < 4 {
        return m;
    }
    let centre = pts.iter().copied().sum::<DVec3>() / pts.len() as f64;
    let size = pts.iter().map(|p| (*p - centre).length()).fold(0.0, f64::max);
    let eps = size * 1e-6;
    let mut planes: Vec<(DVec3, f64)> = Vec::new();
    for f in &cutter.faces {
        if f.len() < 3 {
            continue;
        }
        let n = (f[1] - f[0]).cross(f[2] - f[0]);
        let Some(mut n) = n.try_normalize() else { continue };
        let mut d = n.dot(f[0]);
        if n.dot(centre) > d {
            n = -n;
            d = -d;
        }
        if !planes.iter().any(|(pn, pd)| pn.dot(n) > 1.0 - 1e-9 && (pd - d).abs() < eps) {
            planes.push((n, d));
        }
    }
    // convexo: todo punto del cortador está detrás de todo plano
    if planes.len() < 4 || planes.iter().any(|(n, d)| pts.iter().any(|p| n.dot(*p) > d + eps)) {
        return m;
    }
    let mut out = Mesh::default();
    for (i, f) in m.faces.into_iter().enumerate() {
        let colour = m.colours.get(i).copied().flatten();
        let mut rest = f.clone();
        let mut pieces: Vec<Face> = Vec::new();
        for (n, d) in &planes {
            if rest.len() < 3 {
                break;
            }
            let (outside, inside) = split_polygon(&rest, *n, *d);
            if outside.len() >= 3 {
                pieces.push(outside);
            }
            rest = inside;
        }
        // nada lo cortó: queda entero
        let cut = rest.len() >= 3;
        if !cut && pieces.len() == 1 && pieces[0].len() == f.len() {
            pieces = vec![f];
        } else if !cut && pieces.is_empty() {
            pieces = vec![f];
        }
        for p in pieces {
            out.faces.push(p);
            out.colours.push(colour);
        }
    }
    out
}

/// Un polígono cortado por el plano n.p = d: (la parte delante de él, la parte detrás).
fn split_polygon(poly: &[DVec3], n: DVec3, d: f64) -> (Vec<DVec3>, Vec<DVec3>) {
    let (mut front, mut back) = (Vec::new(), Vec::new());
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (da, db) = (n.dot(a) - d, n.dot(b) - d);
        if da >= 0.0 {
            front.push(a);
        }
        if da <= 0.0 {
            back.push(a);
        }
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            let p = a + (b - a) * (da / (da - db));
            front.push(p);
            back.push(p);
        }
    }
    (front, back)
}

#[cfg(test)]
mod void_tests {
    use super::*;

    fn quad(a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]) -> Face {
        [a, b, c, d].iter().map(|p| DVec3::from_array(*p)).collect()
    }

    fn area(f: &Face) -> f64 {
        (1..f.len() - 1).map(|i| (f[i] - f[0]).cross(f[i + 1] - f[0]).length() / 2.0).sum()
    }

    #[test]
    fn a_box_leaves_a_hole() {
        // una lámina de muro de 4 x 3 en el plano y = 0, una caja de 1 x 1 que la atraviesa
        let wall = Mesh { faces: vec![quad([0., 0., 0.], [4., 0., 0.], [4., 0., 3.], [0., 0., 3.])], colours: vec![None] };
        let (lo, hi) = (DVec3::new(1.0, -0.1, 1.0), DVec3::new(2.0, 0.1, 2.0));
        let p = |x: bool, y: bool, z: bool| DVec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z });
        let mut cutter = Mesh::default();
        for (a, b, c, d) in [
            (p(false, false, false), p(true, false, false), p(true, false, true), p(false, false, true)),
            (p(false, true, false), p(true, true, false), p(true, true, true), p(false, true, true)),
            (p(false, false, false), p(false, true, false), p(false, true, true), p(false, false, true)),
            (p(true, false, false), p(true, true, false), p(true, true, true), p(true, false, true)),
            (p(false, false, false), p(true, false, false), p(true, true, false), p(false, true, false)),
            (p(false, false, true), p(true, false, true), p(true, true, true), p(false, true, true)),
        ] {
            cutter.faces.push(vec![a, b, c, d]);
            cutter.colours.push(None);
        }
        let cut = subtract_convex(wall, &cutter);
        let total: f64 = cut.faces.iter().map(area).sum();
        assert!((total - 11.0).abs() < 1e-9, "{total}");
        assert_eq!(cut.faces.len(), cut.colours.len());
    }
}
