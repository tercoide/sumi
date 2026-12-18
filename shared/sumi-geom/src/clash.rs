//! Huecos que faltan (el usuario, 2026-11-28): donde una instalación cruza hormigón y el modelo no tiene hueco para ella.
//! En un relevamiento de un edificio existente el agujero está en la realidad pero falta en el modelo; en un edificio
//! modelado desde planos hay que diseñarlo. Cada cruce pasa a ser una incidencia (BCF) fijada allí.
//!
//! Las mallas del hormigón ya tienen los huecos que corta el modelo (agujeros de losa para pozos, escaleras y
//! ascensores, aberturas de muros y muros de corte), así que un tendido que pasa por un hueco no encuentra ninguna de
//! sus caras: un cruce es un tendido que encuentra las caras de un elemento de hormigón. Los conductos eléctricos van
//! embebidos en losas y muros cuando se hormigonan, así que cuentan sólo contra las columnas.

use std::collections::HashMap;

use glam::DVec3;
use sumi_file::data::ElementData;
use sumi_file::Entity;

use crate::{Ctx, Item};

/// Holgura alrededor de lo que pasa (cada lado, m): valores típicos, para que el usuario los revise.
pub const CLEARANCE_PIPE: f64 = 0.025;
pub const CLEARANCE_LINE: f64 = 0.025;
pub const CLEARANCE_AIR: f64 = 0.05;
pub const CLEARANCE_CONDUIT: f64 = 0.02;
/// Los golpes sobre un mismo elemento más separados que esto a lo largo de un tendido son penetraciones distintas (m)
const PENETRATION_GAP: f64 = 0.8;

/// Lo que cruza: un tendido de instalación.
#[derive(Debug, Clone)]
pub struct Run {
    pub entity: usize,
    pub id: String,
    /// cañería, conducto, línea (climatización), conducto de aire, pozo
    pub kind: &'static str,
    /// Su sistema (fría, desagüe, fuerza, refrigerante, impulsión... el uso de un pozo)
    pub system: String,
    /// Su eje
    pub path: Vec<DVec3>,
    /// A lo ancho: ancho y alto de lo que tiene que pasar (m, sin la holgura)
    pub size: (f64, f64),
    pub clearance: f64,
    /// Sólo contra columnas (un conducto eléctrico, embebido en otros lados)
    pub columns_only: bool,
    /// La rotación de un pozo (grados, como la de los artefactos: su ancho a lo largo de (cos, -sin))
    pub rotation: f64,
}

/// Un cruce sin hueco.
#[derive(Debug, Clone)]
pub struct Crossing {
    /// La entidad del tendido y la del hormigón
    pub run: usize,
    pub concrete: usize,
    pub run_id: String,
    pub concrete_id: String,
    pub run_kind: &'static str,
    pub system: String,
    /// SLAB, BEAM, COLUMN, SHEARWALL, FOOTING, STRIPFOOTING, STAIR
    pub concrete_gender: String,
    /// El medio de por dónde atraviesa
    pub at: DVec3,
    /// La dirección del tendido allí
    pub dir: DVec3,
    /// El hueco que necesita (ancho, alto a lo ancho del tendido, m), con la holgura incluida
    pub void: (f64, f64),
    /// Cuánto del tendido está dentro del hormigón (m)
    pub length: f64,
}

/// Los tendidos de instalaciones de un modelo.
pub fn runs(ents: &[Entity]) -> Vec<Run> {
    let mut out = Vec::new();
    for (k, e) in ents.iter().enumerate() {
        let path: Vec<DVec3> = e.points().map(DVec3::from).collect();
        if path.len() < 2 {
            continue;
        }
        let run = |kind, system: &str, size, clearance, columns_only| Run {
            entity: k,
            id: e.id.clone(),
            kind,
            system: system.to_string(),
            path: path.clone(),
            size,
            clearance,
            columns_only,
            rotation: 0.0,
        };
        let mm = |d: f64, dflt: f64| (if d > 0.0 { d } else { dflt }) / 1000.0;
        match e.element() {
            Some(ElementData::Pipe(d)) => {
                let dia = mm(d.diameter, 20.0);
                out.push(run("pipe", &d.system, (dia, dia), CLEARANCE_PIPE, false));
            }
            Some(ElementData::Conduit(d)) => {
                let dia = mm(d.diameter, 20.0);
                let hvac = matches!(d.system.as_str(), "refrigerant" | "condensate" | "heating");
                if hvac {
                    out.push(run("line", &d.system, (dia, dia), CLEARANCE_LINE, false));
                } else {
                    out.push(run("conduit", &d.system, (dia, dia), CLEARANCE_CONDUIT, true));
                }
            }
            Some(ElementData::AirDuct(d)) => {
                let w = if d.width > 0.0 { d.width } else { 0.3 };
                let h = if d.shape == "round" { w } else if d.height > 0.0 { d.height } else { 0.2 };
                out.push(run("air duct", &d.system, (w, h), CLEARANCE_AIR, false));
            }
            Some(ElementData::Duct(d)) => {
                // un pozo: su caja desde su base hasta su tope
                out.push(Run { rotation: d.rotation, ..run("shaft", &d.usage, (d.width, d.depth), 0.0, false) });
            }
            _ => {}
        }
    }
    out
}

/// Elementos de hormigón: qué son, por entidad.
fn concrete(ctx: &Ctx, e: &Entity) -> bool {
    let is_concrete = |m: &str| ctx.materials.get(m).is_none_or(|m| m.category.eq_ignore_ascii_case("concrete"));
    match e.element() {
        Some(ElementData::Member(d)) => is_concrete(&d.material),
        Some(ElementData::Slab(d)) => is_concrete(&d.material),
        Some(ElementData::ShearWall(d)) => is_concrete(&d.material),
        Some(ElementData::Footing(d)) => is_concrete(&d.material),
        Some(ElementData::StripFooting(d)) => is_concrete(&d.material),
        Some(ElementData::Stair(_)) => true,
        _ => false,
    }
}

/// Líneas que representan la sección de un tendido a lo largo de un segmento: su eje, y para los grandes (conductos de aire,
/// pozos) sus cuatro aristas, así un hueco menor que el conducto igual se ve.
fn lines(r: &Run, a: DVec3, b: DVec3) -> Vec<(DVec3, DVec3)> {
    let mut v = vec![(a, b)];
    let (w, h) = r.size;
    if w.max(h) < 0.05 {
        return v;
    }
    let d = (b - a).normalize_or(DVec3::Y);
    // a lo ancho: horizontal y el otro
    let side = if d.y.abs() > 0.9 { DVec3::X } else { d.cross(DVec3::Y).normalize() };
    let up = side.cross(d).normalize();
    let (side, up) = if r.kind == "shaft" {
        // los lados de un pozo van a lo largo de su rotación (el rumbo de los artefactos)
        let (s, c) = r.rotation.to_radians().sin_cos();
        (DVec3::new(c, 0.0, -s), DVec3::new(s, 0.0, c))
    } else {
        (side, up)
    };
    // un pelo adentro de las aristas, así un hueco exactamente de su tamaño lo deja pasar
    let (hw, hh) = (w / 2.0 - 0.005, h / 2.0 - 0.005);
    for (x, y) in [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)] {
        let o = side * x + up * y;
        v.push((a + o, b + o));
    }
    v
}

/// Dónde un segmento encuentra triángulos: los parámetros (0..1) a lo largo de él.
fn hits(a: DVec3, b: DVec3, tris: &[crate::builder::Vertex]) -> Vec<f64> {
    let d = b - a;
    let mut out = Vec::new();
    for t in tris.chunks_exact(3) {
        let (p, q, r) = (crate::builder::to_d(t[0].pos), crate::builder::to_d(t[1].pos), crate::builder::to_d(t[2].pos));
        if let Some(s) = crate::ray_triangle(a, d, p, q, r) {
            if s > 1e-6 && s < 1.0 - 1e-6 {
                out.push(s);
            }
        }
    }
    out
}

/// Cada cruce de una instalación a través de hormigón sin hueco (`items` por entidad: `by_entity`).
pub fn check(ctx: &Ctx, ents: &[Entity], items: &[Item], by_entity: &[Option<usize>]) -> Vec<Crossing> {
    let concrete_items: Vec<&Item> = items.iter().filter(|i| !i.geo.tris.is_empty() && concrete(ctx, &ents[i.entity])).collect();
    // una grilla de celdas de 4 m en planta sobre el hormigón, para modelos grandes
    const CELL: f64 = 4.0;
    let cell = |x: f64| (x / CELL).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, it) in concrete_items.iter().enumerate() {
        for i in cell(it.lo.x)..=cell(it.hi.x) {
            for j in cell(it.lo.z)..=cell(it.hi.z) {
                grid.entry((i, j)).or_default().push(k);
            }
        }
    }
    let mut out: Vec<Crossing> = Vec::new();
    for r in runs(ents) {
        if by_entity.get(r.entity).copied().flatten().is_none() {
            continue;
        }
        // por elemento de hormigón: dónde a lo largo del tendido (m desde su inicio) encuentra sus caras
        let mut found: HashMap<usize, Vec<f64>> = HashMap::new();
        let reach = r.size.0.max(r.size.1) / 2.0 + 0.01;
        let mut along = 0.0;
        for seg in r.path.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let l = a.distance(b);
            if l < 1e-6 {
                continue;
            }
            let (lo, hi) = (a.min(b) - DVec3::splat(reach), a.max(b) + DVec3::splat(reach));
            let mut cands: Vec<usize> = Vec::new();
            for i in cell(lo.x)..=cell(hi.x) {
                for j in cell(lo.z)..=cell(hi.z) {
                    if let Some(v) = grid.get(&(i, j)) {
                        cands.extend(v);
                    }
                }
            }
            cands.sort_unstable();
            cands.dedup();
            for k in cands {
                let it = concrete_items[k];
                if it.entity == r.entity || it.hi.cmplt(lo).any() || it.lo.cmpgt(hi).any() {
                    continue;
                }
                if r.columns_only && it.gender != "COLUMN" {
                    continue;
                }
                let mut ts: Vec<f64> = Vec::new();
                for (p, q) in lines(&r, a, b) {
                    ts.extend(hits(p, q, &it.geo.tris));
                }
                if !ts.is_empty() {
                    found.entry(k).or_default().extend(ts.iter().map(|t| along + t * l));
                }
            }
            along += l;
        }
        // un punto a s m a lo largo del tendido, y su dirección allí
        let at = |s: f64| -> (DVec3, DVec3) {
            let mut left = s;
            for seg in r.path.windows(2) {
                let l = seg[0].distance(seg[1]);
                if l < 1e-6 {
                    continue;
                }
                if left <= l {
                    return (seg[0].lerp(seg[1], left / l), (seg[1] - seg[0]) / l);
                }
                left -= l;
            }
            let n = r.path.len();
            (r.path[n - 1], (r.path[n - 1] - r.path[n - 2]).normalize_or(DVec3::Y))
        };
        for (k, mut ss) in found {
            let it = concrete_items[k];
            ss.sort_by(f64::total_cmp);
            ss.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
            // los golpes cercanos entre sí a lo largo del tendido son una penetración (sus caras de entrada y salida, una arista por la que va);
            // más separados, otra (una cañería que baja por una losa y sube otra vez en otro lado)
            let mut pens: Vec<(f64, f64)> = Vec::new();
            for &x in &ss {
                match pens.last_mut() {
                    Some(p) if x - p.1 <= PENETRATION_GAP => p.1 = x,
                    _ => pens.push((x, x)),
                }
            }
            let c = 2.0 * r.clearance;
            for (s0, s1) in pens {
                let (p, dir) = at((s0 + s1) / 2.0);
                out.push(Crossing {
                    run: r.entity,
                    concrete: it.entity,
                    run_id: r.id.clone(),
                    concrete_id: it.id.clone(),
                    run_kind: r.kind,
                    system: r.system.clone(),
                    concrete_gender: it.gender.clone(),
                    at: p,
                    dir,
                    void: (r.size.0 + c, r.size.1 + c),
                    length: s1 - s0,
                });
            }
        }
    }
    out.sort_by(|a, b| (&a.concrete_id, &a.run_id).cmp(&(&b.concrete_id, &b.run_id)));
    out
}
