//! Un constructor por clase de entidad.

use sumi_file::drawing::Drawing;
use glam::{DVec2, DVec3};
use sumi_file::data::*;
use sumi_file::{ElementData, Entity};

use crate::builder::{darker, ear_clip, rgb, to_d, to_f, Geo};
use crate::Ctx;

const EDGE: [f32; 4] = [0.12, 0.12, 0.12, 1.0];

/// Las entidades 2D: referencias para las plantas, ocultas en 3D (`designer.Is2D`).
pub fn is_reference(gender: &str) -> bool {
    matches!(
        gender,
        "LINE"
            | "CIRCLE"
            | "ARC"
            | "ELLIPSE"
            | "SPLINE"
            | "POLYLINE"
            | "LWPOLYLINE"
            | "RECTANGLE"
            | "POLYGON"
            | "POINT"
            | "TEXT"
    ) || gender.contains("DIMENSION")
}

pub fn build(ctx: &Ctx, e: &Entity) -> Geo {
    let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
    let mut g = Geo {
        tex: ctx.entity_tex(e),
        ..Default::default()
    };
    match e.element() {
        Some(ElementData::Member(d)) => member(ctx, &mut g, e, &pts, &d),
        Some(ElementData::Slab(d)) => slab(ctx, &mut g, &pts, &d, own_colour(e)),
        Some(ElementData::Wall(d)) => wall(ctx, &mut g, &e.id, &pts, &d, &wall_head(e)),
        Some(ElementData::Node(d)) => node(&mut g, &pts, &d),
        Some(ElementData::Footing(d)) => footing(ctx, &mut g, &pts, &d),
        Some(ElementData::ShearWall(d)) => shear_wall(ctx, &mut g, &pts, &d),
        Some(ElementData::StripFooting(d)) => strip_footing(ctx, &mut g, &pts, &d),
        Some(ElementData::Stair(d)) => stair(ctx, &mut g, &pts, &d),
        Some(ElementData::PlumbFix(d)) => match ctx.fixture_model(e, &d.kind) {
            Some((m, scale)) if !pts.is_empty() => crate::fixtures::model(&mut g, pts[0], &d, &m, scale),
            _ => plumb_fix(&mut g, &pts, &d),
        },
        Some(ElementData::ElecBox(d)) => elec_box(&mut g, &pts, &d),
        Some(ElementData::Duct(d)) => duct(&mut g, &pts, &d),
        Some(ElementData::Pipe(d)) => g.round_tube(&pts, mm(d.diameter, 20.0) / 2.0, pipe_colour(&d.system)),
        Some(ElementData::Conduit(d)) => g.round_tube(&pts, mm(d.diameter, 20.0) / 2.0, conduit_colour(&d.system)),
        Some(ElementData::AirDuct(d)) => {
            let w = if d.width > 0.0 { d.width } else { 0.3 };
            if d.shape == "round" {
                g.round_tube(&pts, w / 2.0, [0.72, 0.78, 0.82, 1.0]);
                return g;
            }
            let h = if d.shape == "round" {
                w
            } else if d.height > 0.0 {
                d.height
            } else {
                0.2
            };
            g.tube(&pts, w, h, [0.72, 0.78, 0.82, 1.0])
        }
        Some(ElementData::Lift(d)) => lift(ctx, &mut g, &pts, &d),
        Some(ElementData::Terrain(_)) => terrain(&mut g, &pts),
        None => drawing(ctx, &mut g, e, &pts),
    }
    g
}

fn mm(d: f64, default: f64) -> f64 {
    (if d > 0.0 { d } else { default }) / 1000.0
}

fn pipe_colour(system: &str) -> [f32; 4] {
    match system {
        "hot" => [0.85, 0.2, 0.15, 1.0],
        "drain" => [0.55, 0.38, 0.22, 1.0],
        _ => [0.2, 0.4, 0.9, 1.0],
    }
}

/// Conductos por sistema (`LowCurrent.ColorOf` y las líneas de climatización).
pub fn conduit_colour(system: &str) -> [f32; 4] {
    match system {
        "power" | "" => [0.95, 0.75, 0.1, 1.0],
        "refrigerant" => [0.75, 0.45, 0.2, 1.0],
        "condensate" => [0.5, 0.7, 0.9, 1.0],
        "heating" => [0.9, 0.3, 0.2, 1.0],
        "alarm" => [0.85, 0.2, 0.2, 1.0],
        "fire" => [0.95, 0.35, 0.1, 1.0],
        "cctv" => [0.5, 0.3, 0.8, 1.0],
        "data" => [0.2, 0.6, 0.85, 1.0],
        "tv" => [0.3, 0.7, 0.4, 1.0],
        _ => [0.55, 0.55, 0.6, 1.0],
    }
}

// ------------------------------------------------------------------ estructura

/// Los ejes de miembro de Estru3D (`BIMEntityBase.MemberAxes`): x a lo largo, y arriba en el plano vertical, z = x × y,
/// girados por la rotación alrededor de x.
pub fn member_axes(a: DVec3, b: DVec3, rotation: f64) -> Option<[DVec3; 3]> {
    let x = (b - a).try_normalize()?;
    let d = (x.x * x.x + x.z * x.z).sqrt();
    let (y0, z0) = if d < 1e-9 {
        (if x.y > 0.0 { DVec3::NEG_X } else { DVec3::X }, DVec3::Z)
    } else {
        let z0 = DVec3::new(-x.z / d, 0.0, x.x / d);
        (z0.cross(x), z0)
    };
    let (s, c) = rotation.to_radians().sin_cos();
    Some([x, y0 * c + z0 * s, z0 * c - y0 * s])
}

/// El contorno de la sección centrado en su centroide (`Section.RawContours`, `Update`): sólo el contorno exterior.
pub fn section_outline(ctx: &Ctx, name: &str) -> Vec<DVec2> {
    match ctx.sections.get(name) {
        Some(s) => outline_of(s),
        None => rect(0.3, 0.3),
    }
}

/// El contorno de una sección centrado en su centroide, la tenga o no el diseño (el catálogo de perfiles).
pub fn outline_of(s: &sumi_file::model::Section) -> Vec<DVec2> {
    let (b, h, tw, tf) = (s.b, s.h, s.tw, s.tf);
    let (b2, h2, w2) = (b / 2.0, h / 2.0, tw / 2.0);
    let raw: Vec<DVec2> = match s.shape.as_str() {
        "circle" | "CHS" => circle(b2.max(0.01)),
        "I" => pairs(&[
            -b2,
            -h2,
            b2,
            -h2,
            b2,
            -h2 + tf,
            w2,
            -h2 + tf,
            w2,
            h2 - tf,
            b2,
            h2 - tf,
            b2,
            h2,
            -b2,
            h2,
            -b2,
            h2 - tf,
            -w2,
            h2 - tf,
            -w2,
            -h2 + tf,
            -b2,
            -h2 + tf,
        ]),
        "T" => pairs(&[
            -w2,
            -h2,
            w2,
            -h2,
            w2,
            h2 - tf,
            b2,
            h2 - tf,
            b2,
            h2,
            -b2,
            h2,
            -b2,
            h2 - tf,
            -w2,
            h2 - tf,
        ]),
        "L" => pairs(&[0.0, 0.0, b, 0.0, b, tw, tw, tw, tw, h, 0.0, h]),
        "C" => pairs(&[
            0.0,
            0.0,
            b,
            0.0,
            b,
            tf,
            tw,
            tf,
            tw,
            h - tf,
            b,
            h - tf,
            b,
            h,
            0.0,
            h,
        ]),
        "poly" => {
            let f: Vec<f64> = s
                .extra
                .get("Points")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_f64()).collect())
                .unwrap_or_default();
            pairs(&f)
        }
        _ => rect(b.max(0.01), h.max(0.01)),
    };
    if raw.len() < 3 {
        return rect(0.3, 0.3);
    }
    // centroide (Green)
    let (mut a, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for i in 0..raw.len() {
        let (p, q) = (raw[i], raw[(i + 1) % raw.len()]);
        let c = p.perp_dot(q);
        a += c / 2.0;
        sx += (p.x + q.x) * c / 6.0;
        sy += (p.y + q.y) * c / 6.0;
    }
    if a.abs() < 1e-12 {
        return raw;
    }
    let cen = DVec2::new(sx / a, sy / a);
    raw.into_iter().map(|p| p - cen).collect()
}

fn pairs(f: &[f64]) -> Vec<DVec2> {
    f.chunks_exact(2).map(|c| DVec2::new(c[0], c[1])).collect()
}

fn rect(w: f64, h: f64) -> Vec<DVec2> {
    vec![
        DVec2::new(-w / 2.0, -h / 2.0),
        DVec2::new(w / 2.0, -h / 2.0),
        DVec2::new(w / 2.0, h / 2.0),
        DVec2::new(-w / 2.0, h / 2.0),
    ]
}

fn circle(r: f64) -> Vec<DVec2> {
    let n = 24;
    (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            DVec2::new(r * t.cos(), r * t.sin())
        })
        .collect()
}

fn member(ctx: &Ctx, g: &mut Geo, e: &Entity, pts: &[DVec3], d: &MemberData) {
    if pts.len() < 2 {
        return;
    }
    let (a, b) = (pts[0], pts[1]);
    let Some([_, y, z]) = member_axes(a, b, d.rotation) else {
        return;
    };
    let mut outline = section_outline(ctx, &d.section);
    if d.flip != 0 {
        outline.iter_mut().for_each(|p| p.x = -p.x);
        outline.reverse();
    }
    // una viga colgante tiene su tope en los nodos (cadBeam.SectionShift)
    let shift = if e.entity == "BEAM" && d.hang != 0 {
        -outline.iter().map(|p| p.y).fold(f64::MIN, f64::max)
    } else {
        0.0
    };
    let base: Vec<DVec3> = outline
        .iter()
        .map(|p| a + z * p.x + y * (p.y + shift))
        .collect();
    // su color propio (importado), si no el de su material propio (una sección es sólo geometría)
    let colour = match own_colour(e) {
        Some(c) => c,
        None if d.material.is_empty() => [0.7, 0.7, 0.7, 1.0],
        None => ctx.material_colour(&d.material),
    };
    let colour = if e.entity == "BEAM" {
        tint(colour, 0.95)
    } else {
        colour
    };
    g.prism(&base, b - a, colour, Some(EDGE));
}

fn tint(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

/// El color propio de un elemento (`"rgb"`: uno importado con color aparte de su material).
fn own_colour(e: &Entity) -> Option<[f32; 4]> {
    e.extra.get("rgb").and_then(|v| v.as_i64()).map(rgb)
}

fn slab(ctx: &Ctx, g: &mut Geo, pts: &[DVec3], d: &SlabData, own: Option<[f32; 4]>) {
    if pts.len() < 4 {
        return;
    }
    let quad = &pts[..4];
    // cadSlab.Normal: arriba (o hacia +Z en una vertical)
    let mut n = (quad[2] - quad[0]).cross(quad[3] - quad[1]).normalize_or_zero();
    if n == DVec3::ZERO {
        return;
    }
    if n.y < -1e-9 || (n.y.abs() <= 1e-9 && n.z < 0.0) {
        n = -n;
    }
    let t = if d.thickness > 0.0 { d.thickness } else { 0.001 };
    // colgante: la cara superior en los nodos; si no, centrada en ellos
    let off = if d.hang != 0 { -t } else { -t / 2.0 };
    let colour = own.unwrap_or_else(|| ctx.material_colour(&d.material));
    let holes = ctx.holes.of_slab(quad);
    if !holes.is_empty() {
        let y0 = quad[0].y + off;
        let outer: Vec<DVec2> = quad.iter().map(|p| DVec2::new(p.x, p.z)).collect();
        g.plate(&outer, &holes, y0, y0 + t, colour, EDGE);
    } else {
        let base: Vec<DVec3> = quad.iter().map(|p| *p + n * off).collect();
        g.prism(&base, n * t, colour, Some(EDGE));
    }
    crate::floors::add(ctx, g, quad, n, d, off + t, off);
}

fn node(g: &mut Geo, pts: &[DVec3], d: &NodeData) {
    let Some(&p) = pts.first() else { return };
    let s = 0.1;
    let o = p - DVec3::splat(s / 2.0);
    let fixed = d.restraints().iter().any(|&r| r != 0);
    let c = if fixed {
        [0.9, 0.3, 0.2, 1.0]
    } else {
        [0.95, 0.85, 0.2, 1.0]
    };
    g.boxed(o, DVec3::X * s, DVec3::Z * s, DVec3::Y * s, c, Some(EDGE));
}

fn footing(ctx: &Ctx, g: &mut Geo, pts: &[DVec3], d: &FootingData) {
    let Some(&p) = pts.first() else { return };
    let (s, c) = d.rotation.to_radians().sin_cos();
    let ux = DVec3::new(c, 0.0, -s);
    let uz = DVec3::new(s, 0.0, c);
    let centre = p + ux * d.dx + uz * d.dz;
    let o = centre - ux * (d.b / 2.0) - uz * (d.l / 2.0) - DVec3::Y * (d.h + d.depth);
    g.boxed(
        o,
        ux * d.b,
        uz * d.l,
        DVec3::Y * d.h,
        ctx.material_colour(&d.material),
        Some(EDGE),
    );
}

/// Un muro de corte (`cadShearWall.BuildGeometry`): una placa de hormigón sobre su línea base `P[0]`-`P[1]`, desde su base
/// (`P[0].y`) hasta su tope (`P[2].y`), sus aberturas muescas donde tocan la base o la cabeza, si no huecos.
fn shear_wall(ctx: &Ctx, g: &mut Geo, pts: &[DVec3], d: &ShearWallData) {
    if pts.len() < 4 {
        return;
    }
    let l = DVec2::new(pts[1].x - pts[0].x, pts[1].z - pts[0].z).length();
    let (y0, y1) = (pts[0].y, pts[2].y);
    let t = d.thickness;
    if l <= 0.0 || y1 <= y0 {
        return;
    }
    let (ux, uz) = ((pts[1].x - pts[0].x) / l, (pts[1].z - pts[0].z) / l);
    // ShearWalls.LevelOf / StoreyBase: los antepechos se miden desde la base de su piso
    let level = ctx
        .levels
        .iter()
        .position(|lv| lv.name == d.level && !d.level.is_empty())
        .or_else(|| ctx.levels.iter().position(|lv| (lv.elevation - pts[0].y).abs() < 0.01))
        .or_else(|| ctx.levels.iter().position(|lv| lv.elevation > pts[0].y - 0.01));
    let base = level.map(|i| ctx.level_base(i)).unwrap_or(pts[0].y + d.below);
    let holes: Vec<[f64; 4]> = d
        .openings
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "none")
        .filter_map(|s| {
            let v: Vec<f64> = s.split(';').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
            (v.len() >= 4).then(|| [v[0], base + v[1], v[0] + v[2], base + v[1] + v[3]])
        })
        .collect();
    // Exterior: las muescas en la base, de izquierda a derecha, y en la cabeza, de derecha a izquierda
    let mut bottom: Vec<&[f64; 4]> = holes.iter().filter(|h| h[1] <= y0 + 1e-6 && h[3] < y1 - 1e-6).collect();
    let mut top: Vec<&[f64; 4]> = holes.iter().filter(|h| h[3] >= y1 - 1e-6 && h[1] > y0 + 1e-6).collect();
    bottom.sort_by(|a, b| a[0].total_cmp(&b[0]));
    top.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let p = DVec2::new;
    let mut outer = vec![p(0.0, y0)];
    for h in &bottom {
        outer.extend([p(h[0].max(0.0), y0), p(h[0].max(0.0), h[3]), p(h[2].min(l), h[3]), p(h[2].min(l), y0)]);
    }
    outer.extend([p(l, y0), p(l, y1)]);
    for h in top.iter().rev() {
        outer.extend([p(h[2].min(l), y1), p(h[2].min(l), h[1]), p(h[0].max(0.0), h[1]), p(h[0].max(0.0), y1)]);
    }
    outer.push(p(0.0, y1));
    outer.dedup_by(|a, b| a.distance(*b) < 1e-9);
    let mut contours = vec![outer];
    for h in &holes {
        if h[1] <= y0 + 1e-6 || h[3] >= y1 - 1e-6 {
            continue;
        }
        contours.push(vec![p(h[0], h[1]), p(h[2], h[1]), p(h[2], h[3]), p(h[0], h[3])]);
    }
    // u a lo largo, v arriba: u x v es la normal (-uz, 0, ux); de -t/2 a t/2
    let o = DVec3::new(pts[0].x + uz * t / 2.0, 0.0, pts[0].z - ux * t / 2.0);
    g.extrude(
        &contours,
        o,
        DVec3::new(ux, 0.0, uz),
        DVec3::Y,
        DVec3::new(-uz * t, 0.0, ux * t),
        ctx.material_colour(&d.material),
        EDGE,
    );
}

fn strip_footing(ctx: &Ctx, g: &mut Geo, pts: &[DVec3], d: &StripFootingData) {
    if pts.len() < 2 {
        return;
    }
    let (a, b) = (pts[0], pts[1]);
    let Some(u) = DVec3::new(b.x - a.x, 0.0, b.z - a.z).try_normalize() else {
        return;
    };
    let n = DVec3::new(-u.z, 0.0, u.x);
    let o = a - n * (d.b / 2.0) - DVec3::Y * d.h;
    g.boxed(
        o,
        b - a,
        n * d.b,
        DVec3::Y * d.h,
        ctx.material_colour(&d.material),
        Some(EDGE),
    );
}

// ------------------------------------------------------------------ muros

/// De qué está hecho un muro a lo ancho, del lado B (-n) al lado A (+n): (espesor, color) por capa, y el espesor de las
/// capas del lado B (el núcleo está centrado en la línea).
type Layer = (f64, [f32; 4], u32);

fn wall_layers(ctx: &Ctx, d: &WallData) -> (Vec<Layer>, f64, f64) {
    let Some(t) = ctx.wall_types.iter().find(|t| t.name == d.type_name) else {
        return (vec![(0.15, [0.8, 0.5, 0.4, 1.0], 0)], 0.0, 0.15);
    };
    let side = |finish: &str| -> Vec<Layer> {
        ctx.finishes
            .get(finish)
            .map(|f| {
                f.layers
                    .iter()
                    .filter_map(|c| ctx.coats.get(c).map(|&(th, col)| (th, col, ctx.coat_tex(c))))
                    .filter(|(th, _, _)| *th > 0.0)
                    .collect()
            })
            .unwrap_or_default()
    };
    // las capas del lado B van del núcleo hacia afuera: invertidas, corren desde la cara lejana hacia adentro
    let b: Vec<Layer> = side(&t.finish_b).into_iter().rev().collect();
    let b_side: f64 = b.iter().map(|l| l.0).sum();
    let core = t.thickness.max(0.01);
    let mut out = b;
    out.push((core, core_colour(ctx, &t.material, &t.kind), ctx.material_tex(&t.material)));
    out.extend(side(&t.finish_a));
    (out, b_side, core)
}

fn core_colour(ctx: &Ctx, material: &str, kind: &str) -> [f32; 4] {
    if let Some(m) = ctx.materials.get(material) {
        if m.colour != 0x80_8080 {
            return rgb(m.colour);
        }
    }
    match kind {
        "bricks" => [0.72, 0.38, 0.28, 1.0],
        "blocks" => [0.62, 0.62, 0.6, 1.0],
        "frame" | "steelframe" => [0.8, 0.8, 0.85, 1.0],
        _ => [0.78, 0.7, 0.62, 1.0],
    }
}

/// `Walls.ParseOpenings`: "tipo;desde el inicio;antepecho|..." -> (desde, ancho, antepecho, alto).
fn wall_openings(ctx: &Ctx, s: &str) -> Vec<(f64, f64, f64, f64)> {
    if s.is_empty() || s == "none" {
        return vec![];
    }
    s.split('|')
        .filter_map(|o| {
            let f: Vec<&str> = o.split(';').collect();
            let (w, h, sill) = *ctx.openings.get(*f.first()?)?;
            let from: f64 = f.get(1)?.trim().parse().ok()?;
            let sill = f.get(2).and_then(|x| x.trim().parse().ok()).unwrap_or(sill);
            Some((from, w, sill, h))
        })
        .collect()
}

/// Los marcos y vidrios de las aberturas de un muro (sólo dibujo: Gambas todavía no dibuja ninguno). Una ventana: un marco
/// alrededor del hueco en el medio del núcleo, un vidrio en él; una puerta: su marco.
fn opening_frames(ctx: &Ctx, g: &mut Geo, d: &WallData, at: &dyn Fn(f64, f64, f64) -> DVec3, core: f64, len: f64) {
    if d.openings.is_empty() || d.openings == "none" {
        return;
    }
    let tex = g.tex;
    g.tex = 0;
    for o in d.openings.split('|') {
        let f: Vec<&str> = o.split(';').collect();
        let Some(ty) = f.first() else { continue };
        let Some(&(w, h, sill)) = ctx.openings.get(*ty) else { continue };
        let Some(from) = f.get(1).and_then(|x| x.trim().parse::<f64>().ok()) else { continue };
        let sill = f.get(2).and_then(|x| x.trim().parse().ok()).unwrap_or(sill);
        // una que ya no cabe en su muro (acortado) no se dibuja colgando fuera de él
        if from < -1e-6 || from + w > len + 1e-6 {
            continue;
        }
        let (kind, colour) = ctx.opening_looks.get(*ty).cloned().unwrap_or(("window".into(), [0.78, 0.79, 0.8, 1.0]));
        // un hueco (un paso, un nicho): el vacío del muro, nada en él
        if kind == "hole" {
            continue;
        }
        let (s0, s1, y0, y1) = (from, from + w, sill, sill + h);
        let fw = 0.05_f64.min(w / 4.0); // the frame's width
        let depth = (core * 0.6).clamp(0.04, 0.12);
        let (n0, n1) = (-depth / 2.0, depth / 2.0);
        // una caja desde (sa, ya) hasta (sb, yb) a lo ancho de n0..n1
        let bar = |g: &mut Geo, sa: f64, sb: f64, ya: f64, yb: f64| {
            let o = at(sa, ya, n0);
            g.boxed(o, at(sb, ya, n0) - o, at(sa, ya, n1) - o, at(sa, yb, n0) - o, colour, Some(darker(colour)));
        };
        bar(g, s0, s1, y1 - fw, y1); // head
        bar(g, s0, s0 + fw, y0, y1 - fw); // jambs
        bar(g, s1 - fw, s1, y0, y1 - fw);
        if kind == "door" {
            // la hoja, entreabierta (30 grados hacia el lado A), con bisagra en la jamba inicial, con su manija
            let o0 = at(0.0, 0.0, 0.0);
            let (u, n) = ((at(1.0, 0.0, 0.0) - o0).normalize(), (at(0.0, 0.0, 1.0) - o0).normalize());
            let (sa, ca) = 30f64.to_radians().sin_cos();
            let (lw, lh, lt) = ((s1 - s0) - 2.0 * fw, (y1 - y0) - fw - 0.01, 0.04);
            if lw > 0.1 && lh > 0.3 {
                let along = u * ca + n * sa;
                let across = -u * sa + n * ca;
                let hinge = at(s0 + fw, y0 + 0.01, 0.0) - across * (lt / 2.0);
                let leaf = [colour[0] * 1.08, colour[1] * 1.08, colour[2] * 1.08, 1.0].map(|c| c.min(1.0));
                g.boxed(hinge, along * lw, across * lt, DVec3::Y * lh, leaf, Some(darker(leaf)));
                let chrome = [0.75, 0.77, 0.8, 1.0];
                for side in [-1.0, 1.0] {
                    let hb = hinge + along * (lw - 0.09) + across * (lt / 2.0 + side * (lt / 2.0 + 0.025)) + DVec3::Y * (1.0 - y0.min(0.0));
                    g.boxed(hb - along * 0.06 - across * 0.01, along * 0.12, across * 0.02, DVec3::Y * 0.02, chrome, None);
                }
            }
        }
        if kind != "door" {
            bar(g, s0 + fw, s1 - fw, y0, y0 + fw); // sill
            // el vidrio: transparente (alfa < 1 va en el paso transparente)
            let glass = [0.62, 0.78, 0.86, 0.28];
            let (a, b, c, e) = (at(s0 + fw, y0 + fw, 0.0), at(s1 - fw, y0 + fw, 0.0), at(s1 - fw, y1 - fw, 0.0), at(s0 + fw, y1 - fw, 0.0));
            g.quad(a, b, c, e, glass);
        }
    }
    g.tex = tex;
}

/// La cabeza de un muro como se dibuja (`"head"`: un hastial importado, un muro bajo un techo inclinado): puntos (a lo largo
/// desde su inicio, altura sobre su base); vacío para un muro cuya cabeza es horizontal.
pub fn wall_head(e: &Entity) -> Vec<(f64, f64)> {
    e.extra
        .get("head")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let p = p.as_array()?;
                    Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?))
                })
                .collect::<Vec<_>>()
        })
        .filter(|v| v.len() >= 2)
        .unwrap_or_default()
}

fn wall(ctx: &Ctx, g: &mut Geo, id: &str, pts: &[DVec3], d: &WallData, head: &[(f64, f64)]) {
    if pts.len() < 2 {
        return;
    }
    let (a, b) = (pts[0], pts[1]);
    let flat = DVec3::new(b.x - a.x, 0.0, b.z - a.z);
    let len = flat.length();
    if len < 1e-6 {
        return;
    }
    let u = flat / len;
    let n = DVec3::new(-u.z, 0.0, u.x);
    let analysis = crate::walls::analyze(ctx, id, a, b, d);
    let pieces = analysis.pieces.clone();
    if pieces.is_empty() {
        return;
    }
    let holes: Vec<(f64, f64, f64, f64)> = wall_openings(ctx, &d.openings)
        .into_iter()
        .map(|(from, w, sill, h)| (from, from + w, sill, sill + h))
        .chain(ctx.holes.of_wall(a, b))
        .collect();
    // un muro que no es de mampostería se apoya en el contrapiso de las losas bajo él (FloorLayers.WallLift)
    let lift = crate::walls::lift(ctx, d, &analysis);
    let grid = crate::walls::Grid::build(&pieces, &holes, lift);
    let (layers, b_side, core_t) = wall_layers(ctx, d);
    let total: f64 = layers.iter().map(|l| l.0).sum();
    let start_n = -core_t / 2.0 - b_side;
    let at = |s: f64, y: f64, off: f64| a + u * s + n * off + DVec3::Y * y;
    let (t0, l0) = (g.tris.len(), g.lines.len());
    let mut off = start_n;
    let mut bands = Vec::new();
    for (t, colour, tex) in &layers {
        g.tex = *tex;
        wall_layer(g, &grid, &at, off, off + t, *colour);
        bands.push((off, off + t, *colour, *tex));
        off += t;
    }
    wall_edges(g, &grid, &at, start_n, start_n + total);
    if !head.is_empty() {
        cut_under_head(g, t0, l0, &at, head, &pieces, &bands);
    }
    g.own_tris = Some(g.tris.len());
    opening_frames(ctx, g, d, &at, core_t, len);
}

/// Un muro cortado bajo su cabeza: sus triángulos y aristas de `t0` / `l0` conservados bajo la recta por los puntos de la
/// cabeza (sus primeros y últimos tramos siguen más allá de ellos), y el corte cerrado, cada capa (`bands`: desde, hasta a lo
/// ancho, color, textura) en la suya, donde el muro subía por encima.
fn cut_under_head(
    g: &mut Geo,
    t0: usize,
    l0: usize,
    at: &dyn Fn(f64, f64, f64) -> DVec3,
    head: &[(f64, f64)],
    pieces: &[(f64, f64, f64)],
    bands: &[(f64, f64, [f32; 4], u32)],
) {
    let o = at(0.0, 0.0, 0.0);
    let u = (at(1.0, 0.0, 0.0) - o).normalize();
    let s_of = |p: DVec3| (p - o).dot(u);
    let y_of = |p: DVec3| p.y - o.y;
    // cada tramo: desde, hasta a lo largo, y su recta y = h + k (s - s0)
    let runs: Vec<(f64, f64, f64, f64, f64)> = head
        .windows(2)
        .enumerate()
        .filter(|(_, w)| (w[1].0 - w[0].0).abs() > 1e-9)
        .map(|(i, w)| {
            let k = (w[1].1 - w[0].1) / (w[1].0 - w[0].0);
            let lo = if i == 0 { f64::NEG_INFINITY } else { w[0].0 };
            let hi = if i + 2 == head.len() { f64::INFINITY } else { w[1].0 };
            (lo, hi, w[0].0, w[0].1, k)
        })
        .collect();
    if runs.is_empty() {
        return;
    }
    // un polígono de vértices que se conservan donde f <= 0
    fn clip(poly: Vec<crate::Vertex>, f: &dyn Fn(DVec3) -> f64) -> Vec<crate::Vertex> {
        let mut out = Vec::new();
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let (fp, fq) = (f(to_d(p.pos)), f(to_d(q.pos)));
            if fp <= 0.0 {
                out.push(p);
            }
            if (fp <= 0.0) != (fq <= 0.0) {
                let t = fp / (fp - fq);
                let mut v = p;
                v.pos = to_f(to_d(p.pos) + (to_d(q.pos) - to_d(p.pos)) * t);
                out.push(v);
            }
        }
        out
    }
    let tris: Vec<crate::Vertex> = g.tris.split_off(t0);
    let lines: Vec<crate::Vertex> = g.lines.split_off(l0);
    for t in tris.as_chunks::<3>().0 {
        for &(lo, hi, s0, h0, k) in &runs {
            let mut p = t.to_vec();
            p = clip(p, &|q| lo - s_of(q));
            p = clip(p, &|q| s_of(q) - hi);
            p = clip(p, &|q| y_of(q) - (h0 + k * (s_of(q) - s0)) - 1e-9);
            for i in 1..p.len().saturating_sub(1) {
                g.tris.extend([p[0], p[i], p[i + 1]]);
            }
        }
    }
    for l in lines.as_chunks::<2>().0 {
        for &(lo, hi, s0, h0, k) in &runs {
            let f = |q: DVec3| [lo - s_of(q), s_of(q) - hi, y_of(q) - (h0 + k * (s_of(q) - s0)) - 1e-9];
            let (a, b) = (to_d(l[0].pos), to_d(l[1].pos));
            let (fa, fb) = (f(a), f(b));
            // la parte del segmento donde los tres son <= 0
            let (mut t_lo, mut t_hi) = (0.0f64, 1.0f64);
            for i in 0..3 {
                let (x, y) = (fa[i], fb[i]);
                if x > 0.0 && y > 0.0 {
                    t_lo = 1.0;
                    t_hi = 0.0;
                } else if x > 0.0 {
                    t_lo = t_lo.max(x / (x - y));
                } else if y > 0.0 {
                    t_hi = t_hi.min(x / (x - y));
                }
            }
            if t_hi - t_lo > 1e-9 {
                let (mut va, mut vb) = (l[0], l[1]);
                va.pos = to_f(a + (b - a) * t_lo);
                vb.pos = to_f(a + (b - a) * t_hi);
                g.lines.extend([va, vb]);
            }
        }
    }
    // el tope del corte, donde el muro subía por encima de la cabeza
    let (n0, n1) = (bands.first().map(|b| b.0).unwrap_or(0.0), bands.last().map(|b| b.1).unwrap_or(0.0));
    let tex = g.tex;
    for &(from, to, h) in pieces {
        for &(lo, hi, s0, h0, k) in &runs {
            let (mut a, mut b) = (from.max(lo), to.min(hi));
            if b - a <= 1e-6 {
                continue;
            }
            // donde la cabeza está bajo el tope de la pieza: y(s) < h
            let y = |s: f64| h0 + k * (s - s0);
            if k.abs() > 1e-12 {
                let cross = s0 + (h - h0) / k;
                if k > 0.0 { b = b.min(cross) } else { a = a.max(cross) }
            } else if h0 >= h {
                continue;
            }
            if b - a <= 1e-6 || y(a) >= h && y(b) >= h {
                continue;
            }
            for &(lo_n, hi_n, colour, t) in bands {
                g.tex = t;
                g.quad(at(a, y(a), lo_n), at(a, y(a), hi_n), at(b, y(b), hi_n), at(b, y(b), lo_n), colour);
            }
            g.tex = tex;
            for off in [n0, n1] {
                g.line(at(a, y(a), off), at(b, y(b), off), EDGE);
            }
        }
    }
}

/// Una capa de `lo` a `hi` a lo ancho (`cadWall.AddLayer`): las dos caras de cada celda sólida, y sus lados donde el muro
/// no sigue.
fn wall_layer(
    g: &mut Geo,
    grid: &crate::walls::Grid,
    at: &dyn Fn(f64, f64, f64) -> DVec3,
    lo: f64,
    hi: f64,
    c: [f32; 4],
) {
    let solid = |i: usize, j: usize, di: isize, dj: isize| grid.is_solid(i as isize + di, j as isize + dj);
    for j in 0..grid.ny() {
        let (y0, y1) = (grid.y[j], grid.y[j + 1]);
        for i in 0..grid.ns() {
            if !solid(i, j, 0, 0) {
                continue;
            }
            let (s0, s1) = (grid.s[i], grid.s[i + 1]);
            g.quad(at(s0, y0, hi), at(s1, y0, hi), at(s1, y1, hi), at(s0, y1, hi), c);
            g.quad(at(s1, y0, lo), at(s0, y0, lo), at(s0, y1, lo), at(s1, y1, lo), c);
            if !solid(i, j, -1, 0) {
                g.quad(at(s0, y0, lo), at(s0, y0, hi), at(s0, y1, hi), at(s0, y1, lo), c);
            }
            if !solid(i, j, 1, 0) {
                g.quad(at(s1, y0, lo), at(s1, y1, lo), at(s1, y1, hi), at(s1, y0, hi), c);
            }
            if !solid(i, j, 0, -1) {
                g.quad(at(s0, y0, lo), at(s1, y0, lo), at(s1, y0, hi), at(s0, y0, hi), c);
            }
            if !solid(i, j, 0, 1) {
                g.quad(at(s0, y1, lo), at(s0, y1, hi), at(s1, y1, hi), at(s1, y1, lo), c);
            }
        }
    }
}

/// El contorno del muro en ambas caras y a lo ancho en sus esquinas (una vez para todo el espesor).
fn wall_edges(
    g: &mut Geo,
    grid: &crate::walls::Grid,
    at: &dyn Fn(f64, f64, f64) -> DVec3,
    lo: f64,
    hi: f64,
) {
    let sol = |i: usize, j: usize, di: isize, dj: isize| grid.is_solid(i as isize + di, j as isize + dj);
    for j in 0..grid.ny() {
        let (y0, y1) = (grid.y[j], grid.y[j + 1]);
        for i in 0..grid.ns() {
            if !sol(i, j, 0, 0) {
                continue;
            }
            let (s0, s1) = (grid.s[i], grid.s[i + 1]);
            for f in [lo, hi] {
                if !sol(i, j, -1, 0) {
                    g.line(at(s0, y0, f), at(s0, y1, f), EDGE);
                }
                if !sol(i, j, 1, 0) {
                    g.line(at(s1, y0, f), at(s1, y1, f), EDGE);
                }
                if !sol(i, j, 0, -1) {
                    g.line(at(s0, y0, f), at(s1, y0, f), EDGE);
                }
                if !sol(i, j, 0, 1) {
                    g.line(at(s0, y1, f), at(s1, y1, f), EDGE);
                }
            }
        }
    }
    for j in 0..=grid.ny() {
        for i in 0..=grid.ns() {
            let q = |di: isize, dj: isize| grid.is_solid(i as isize + di, j as isize + dj);
            let n = [q(-1, -1), q(0, -1), q(-1, 0), q(0, 0)]
                .iter()
                .filter(|b| **b)
                .count();
            if n == 1 || n == 3 || (n == 2 && q(-1, -1) == q(0, 0)) {
                g.line(at(grid.s[i], grid.y[j], lo), at(grid.s[i], grid.y[j], hi), EDGE);
            }
        }
    }
}

// ------------------------------------------------------------------ escaleras

fn stair(ctx: &Ctx, g: &mut Geo, pts: &[DVec3], d: &StairData) {
    let Some(&p0) = pts.first() else { return };
    let colour = ctx.material_colour(&d.material);
    // como la construye Gambas; la simplificada de abajo sólo sin altura
    if crate::stairs::build(g, p0, d, colour) {
        return;
    }
    let height = if d.height > 0.0 { d.height } else { 2.8 };
    let n = if d.count > 0 {
        d.count
    } else if d.risers > 0 {
        d.risers
    } else {
        (height / 0.175).round() as i64
    }
    .max(2) as usize;
    let r = height / n as f64;
    let tread = if d.tread > 0.0 {
        d.tread
    } else {
        0.63 - 2.0 * r
    };
    let w = if d.width > 0.0 { d.width } else { 1.2 };
    let waist = if d.waist > 0.0 { d.waist } else { 0.15 };
    let (s, c) = d.rotation.to_radians().sin_cos();
    let fwd = DVec3::new(s, 0.0, c);
    let left = DVec3::new(c, 0.0, -s);
    let side = if d.turn == "left" { left } else { -left };
    let step = |g: &mut Geo, o: DVec3, dir: DVec3, across: DVec3, k: usize| {
        let y0 = o.y + k as f64 * r;
        let corner = DVec3::new(o.x, y0 - waist, o.z) + dir * (k as f64 * tread);
        g.boxed(
            corner,
            dir * tread,
            across * w,
            DVec3::Y * (r + waist),
            colour,
            Some(darker(colour)),
        );
    };
    // el pie es el medio de la primera contrahuella
    let start = p0 - side * (w / 2.0);
    match d.shape.as_str() {
        "U" | "L" => {
            let n1 = n / 2;
            for k in 0..n1 {
                step(g, start, fwd, side, k);
            }
            let land_y = p0.y + n1 as f64 * r;
            let land_o = DVec3::new(start.x, land_y, start.z) + fwd * (n1 as f64 * tread);
            let gap = d.gap.max(0.0);
            if d.shape == "U" {
                // el descanso a lo ancho de ambos tramos, el segundo tramo de vuelta junto al primero
                let land_len = if d.landing > 0.0 { d.landing } else { w };
                g.boxed(
                    land_o - DVec3::Y * waist,
                    fwd * land_len,
                    side * (2.0 * w + gap),
                    DVec3::Y * waist,
                    colour,
                    Some(darker(colour)),
                );
                let o2 = land_o + side * (w + gap);
                for k in 0..(n - n1) {
                    // yendo hacia atrás: la caja de cada escalón empieza en su borde lejano
                    step(g, o2 - fwd * tread, -fwd, side, k);
                }
            } else {
                g.boxed(
                    land_o - DVec3::Y * waist,
                    fwd * w,
                    side * w,
                    DVec3::Y * waist,
                    colour,
                    Some(darker(colour)),
                );
                let o2 = land_o + side * w;
                for k in 0..(n - n1) {
                    step(g, o2, side, fwd, k);
                }
            }
        }
        "spiral" => {
            let radius = if d.radius > 0.0 { d.radius } else { 0.2 };
            let sweep = if d.sweep > 0.0 { d.sweep } else { 360.0 };
            let da = sweep.to_radians() / n as f64;
            for k in 0..n {
                let a0 = k as f64 * da;
                let a1 = a0 + da;
                let pt = |ang: f64, rr: f64| p0 + (fwd * ang.cos() + side * ang.sin()) * rr;
                let y0 = p0.y + k as f64 * r - waist;
                let quad: Vec<DVec3> = [
                    pt(a0, radius),
                    pt(a0, radius + w),
                    pt(a1, radius + w),
                    pt(a1, radius),
                ]
                .iter()
                .map(|q| DVec3::new(q.x, y0, q.z))
                .collect();
                g.prism(&quad, DVec3::Y * (r + waist), colour, Some(darker(colour)));
            }
        }
        _ => {
            for k in 0..n {
                step(g, start, fwd, side, k);
            }
        }
    }
}

// ------------------------------------------------------------------ instalaciones

/// `Plumbing.Heading`: la rotación 0 mira a +Z, 90 a +X.
fn heading(rotation: f64) -> (DVec3, DVec3) {
    let (s, c) = rotation.to_radians().sin_cos();
    let f = DVec3::new(s, 0.0, c);
    (f, DVec3::new(c, 0.0, -s))
}

fn plumb_fix(g: &mut Geo, pts: &[DVec3], d: &PlumbFixData) {
    if let Some(&p) = pts.first() {
        crate::fixtures::build(g, p, d);
    }
}

fn pos_or(v: f64, d: f64) -> f64 {
    if v > 0.0 {
        v
    } else {
        d
    }
}

/// `Electrical.KindValues` / `LowCurrent.KindValues`: ancho, alto, profundidad.
fn box_size(kind: &str) -> (f64, f64, f64) {
    match kind {
        "special" | "switch" | "control" | "button" => (0.055, 0.10, 0.05),
        "single" | "junction" | "pass" | "actuator" | "callpoint" | "camera" => (0.10, 0.10, 0.05),
        "light" => (0.09, 0.09, 0.04),
        "secondary" | "storey" => (0.30, 0.40, 0.12),
        "main" => (0.40, 0.50, 0.12),
        "meter" => (0.35, 0.50, 0.20),
        "panel" | "controller" => (0.30, 0.30, 0.10),
        "rack" => (0.55, 0.50, 0.12),
        "recorder" | "amplifier" => (0.40, 0.30, 0.12),
        "smoke" | "heat" => (0.11, 0.11, 0.05),
        "accesspoint" | "speaker" | "siren" | "splitter" => (0.18, 0.18, 0.06),
        _ => (0.055, 0.10, 0.05),
    }
}

fn elec_box(g: &mut Geo, pts: &[DVec3], d: &ElecBoxData) {
    let Some(&p) = pts.first() else { return };
    let (w0, t0, d0) = box_size(&d.kind);
    let (w, t, dp) = (pos_or(d.width, w0), pos_or(d.tall, t0), pos_or(d.depth, d0));
    let system = if d.system.is_empty() { "power" } else { d.system.as_str() };
    let sys = conduit_colour(system);
    // lo que se ve: una placa blanca para las cajas chicas de fuerza, una puerta gris para los tableros, el color del sistema para el resto
    let small = matches!(d.kind.as_str(), "outlet" | "special" | "single" | "switch" | "junction" | "light");
    let face = if system == "power" && small {
        [0.96, 0.96, 0.95, 1.0]
    } else if system == "power" {
        [0.78, 0.79, 0.80, 1.0]
    } else {
        sys
    };
    let dark = [0.12, 0.12, 0.13, 1.0];
    if d.side == "bottom" || d.side == "top" {
        // sobre una losa: bajo el cielorraso (una luz: un artefacto redondo y su bombilla) o en el piso
        let down = d.side == "bottom";
        let y = if down { -1.0 } else { 1.0 };
        if d.kind == "light" {
            let r = w.max(0.09) * 1.3;
            g.round_tube(&[p, p + DVec3::Y * (y * 0.04)], r, face);
            g.ball(p + DVec3::Y * (y * 0.07), 0.045, [1.0, 0.97, 0.85, 1.0]);
            return;
        }
        let o = p - DVec3::new(w / 2.0, 0.0, w / 2.0);
        g.boxed(o, DVec3::X * w, DVec3::Z * w, DVec3::Y * (y * dp.min(0.05)), face, Some(sys));
        return;
    }
    let (f, side) = heading(d.rotation);
    // la caja misma está en el muro: lo que se ve es su placa en la cara, un poco mayor
    let (pw, pt, pd) = if small { (w + 0.025, t + 0.025, 0.008) } else { (w, t, dp.min(0.04)) };
    let o = p - side * (pw / 2.0) - DVec3::Y * (pt / 2.0);
    g.boxed(o, side * pw, f * pd, DVec3::Y * pt, face, Some(sys));
    // su cara (local: x a lo ancho, y arriba, al frente de la placa)
    let at = |x: f64, y: f64| p + side * x + DVec3::Y * y + f * (pd + 0.001);
    let rect = |g: &mut Geo, x0: f64, x1: f64, y0: f64, y1: f64, c: [f32; 4]| g.quad(at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1), c);
    match d.kind.as_str() {
        "outlet" | "special" | "single" => {
            // dos clavijas redondas y la tierra (IRAM argentino: tres clavijas planas en una Y; dibujado como tres puntos)
            for (x, y) in [(-0.009, 0.006), (0.009, 0.006), (0.0, -0.01)] {
                rect(g, x - 0.0025, x + 0.0025, y - 0.004, y + 0.004, dark);
            }
            if d.kind != "outlet" {
                rect(g, -pw / 2.0 + 0.004, pw / 2.0 - 0.004, pt / 2.0 - 0.01, pt / 2.0 - 0.006, sys);
            }
        }
        "switch" => {
            rect(g, -0.014, 0.014, -0.022, 0.022, [0.88, 0.88, 0.87, 1.0]);
            g.line(at(-0.014, 0.0), at(0.014, 0.0), [0.6, 0.6, 0.6, 1.0]);
        }
        "main" | "secondary" | "storey" | "meter" => {
            // una puerta con su manija; un medidor, su ventana
            g.polyline(&[at(-pw / 2.0 + 0.015, -pt / 2.0 + 0.015), at(pw / 2.0 - 0.015, -pt / 2.0 + 0.015), at(pw / 2.0 - 0.015, pt / 2.0 - 0.015), at(-pw / 2.0 + 0.015, pt / 2.0 - 0.015)], true, [0.45, 0.46, 0.48, 1.0]);
            rect(g, pw / 2.0 - 0.05, pw / 2.0 - 0.035, -0.03, 0.03, dark);
            if d.kind == "meter" {
                rect(g, -0.08, 0.08, 0.04, 0.14, [0.55, 0.68, 0.75, 1.0]);
            }
        }
        _ => {}
    }
}

fn duct(g: &mut Geo, pts: &[DVec3], d: &DuctData) {
    if pts.len() < 2 {
        return;
    }
    let (f, side) = heading(d.rotation);
    let o = pts[0] - side * (d.width / 2.0) - f * (d.depth / 2.0);
    let colour = match d.usage.as_str() {
        "cables" => [0.95, 0.75, 0.1, 1.0],
        "air" => [0.4, 0.75, 0.85, 1.0],
        _ => [0.25, 0.45, 0.9, 1.0],
    };
    g.box_edges(o, side * d.width, f * d.depth, pts[1] - pts[0], colour);
}

fn lift(ctx: &Ctx, g: &mut Geo, pts: &[DVec3], d: &LiftData) {
    let Some(&p) = pts.first() else { return };
    let top = ctx
        .level_named(&d.top)
        .map(|l| l.elevation)
        .or_else(|| ctx.levels.last().map(|l| l.elevation))
        .unwrap_or(p.y + 3.0);
    let (f, side) = heading(d.rotation);
    let o = p - side * (d.car_width / 2.0) - f * (d.car_depth / 2.0);
    g.box_edges(
        o,
        side * d.car_width,
        f * d.car_depth,
        DVec3::Y * (top - p.y).max(1.0),
        [0.3, 0.3, 0.35, 1.0],
    );
    g.boxed(
        o,
        side * d.car_width,
        f * d.car_depth,
        DVec3::Y * 2.2,
        [0.7, 0.72, 0.75, 1.0],
        Some(EDGE),
    );
}

fn terrain(g: &mut Geo, pts: &[DVec3]) {
    if pts.len() < 3 {
        return;
    }
    let coords: Vec<delaunator::Point> = pts
        .iter()
        .map(|p| delaunator::Point { x: p.x, y: p.z })
        .collect();
    let t = delaunator::triangulate(&coords);
    let colour = [0.55, 0.62, 0.38, 1.0];
    for tri in t.triangles.chunks_exact(3) {
        let (a, b, c) = (pts[tri[0]], pts[tri[1]], pts[tri[2]]);
        // hacia arriba
        if (b - a).cross(c - a).y >= 0.0 {
            g.tri(a, b, c, colour);
        } else {
            g.tri(a, c, b, colour);
        }
    }
    for k in (0..t.halfedges.len())
        .filter(|&k| t.halfedges[k] == delaunator::EMPTY || k < t.halfedges[k])
    {
        let a = t.triangles[k];
        let b = t.triangles[if k % 3 == 2 { k - 2 } else { k + 1 }];
        g.line(pts[a], pts[b], [0.4, 0.45, 0.28, 1.0]);
    }
}

// ------------------------------------------------------------------ entidades de dibujo

fn drawing(ctx: &Ctx, g: &mut Geo, e: &Entity, pts: &[DVec3]) {
    let colour = if e.color > 0 && e.color < 256 {
        [0.85, 0.85, 0.85, 1.0]
    } else {
        [0.75, 0.75, 0.78, 1.0]
    };
    match e.entity.as_str() {
        "POINT" => {
            if let Some(&p) = pts.first() {
                let k = 0.08;
                for d in [DVec3::X, DVec3::Y, DVec3::Z] {
                    g.line(p - d * k, p + d * k, colour);
                }
            }
        }
        "LINE" | "RAY" => {
            if pts.len() >= 2 {
                g.line(pts[0], pts[1], colour)
            }
        }
        "POLYLINE" | "LWPOLYLINE" | "POLYGON" | "RECTANGLE" | "SPLINE" => {
            // un rectángulo siempre es cerrado (`cadPolyline.ClosedOf`)
            let closed = e.entity == "RECTANGLE" || matches!(e.drawing(), Some(Drawing::Polyline { closed: true }));
            g.polyline(pts, closed, colour)
        }
        "CIRCLE" => {
            if let Some(&c) = pts.first() {
                let Some(Drawing::Circle { radius: r }) = e.drawing() else { return };
                let n = e
                    .extrusion
                    .map(DVec3::from)
                    .unwrap_or(DVec3::Y)
                    .normalize_or(DVec3::Y);
                let (u, v) = crate::builder::plane_axes(n);
                let ring: Vec<DVec3> = (0..48)
                    .map(|i| {
                        let t = std::f64::consts::TAU * i as f64 / 48.0;
                        c + (u * t.cos() + v * t.sin()) * r
                    })
                    .collect();
                g.polyline(&ring, true, colour);
            }
        }
        "DIMENSION_RADIUS" | "DIMENSION_DIAMETER" => {
            if let Some((a, b, p, _)) = dimension(e, pts) {
                let ink = [0.95, 0.75, 0.35, 1.0];
                let from = if e.entity == "DIMENSION_DIAMETER" { a - (b - a) } else { a };
                g.line(from, b, ink);
                g.line(b, p, ink);
                let u = (b - a).normalize_or(DVec3::X);
                let n = DVec3::new(-u.z, 0.0, u.x);
                g.line(b, b - u * 0.12 + n * 0.04, ink);
                g.line(b, b - u * 0.12 - n * 0.04, ink);
            }
        }
        "DIMENSION_LINEAR" | "DIMENSION_ALIGNED" => {
            if let Some((a, b, p, _)) = dimension(e, pts) {
                let u = dim_dir(e, a, b);
                let (a2, b2) = (p + u * (a - p).dot(u), p + u * (b - p).dot(u));
                let ink = [0.95, 0.75, 0.35, 1.0];
                g.line(a, a2, ink);
                g.line(b, b2, ink);
                g.line(a2, b2, ink);
                // las marcas: 45 grados a través de la línea de cota
                let n = DVec3::new(-u.z, 0.0, u.x);
                let tick = (u + n).normalize_or_zero() * 0.08;
                g.line(a2 - tick, a2 + tick, ink);
                g.line(b2 - tick, b2 + tick, ink);
            }
        }
        "ARC" => {
            // su centro, radio y los ángulos inicial y final en su plano (grados, antihorario)
            if let Some(&c) = pts.first() {
                let Some(Drawing::Arc { radius: r, start, end }) = e.drawing() else { return };
                let (a0, mut a1) = (start.to_radians(), end.to_radians());
                if a1 <= a0 {
                    a1 += std::f64::consts::TAU;
                }
                let n = e.extrusion.map(DVec3::from).unwrap_or(DVec3::Y).normalize_or(DVec3::Y);
                // en planta, como una planta pegada desde GambasCAD: x a la derecha, su y hacia -Z
                let (u, v) = if (n - DVec3::Y).length() < 1e-9 { (DVec3::X, DVec3::NEG_Z) } else { crate::builder::plane_axes(n) };
                let k = (((a1 - a0) / 0.1).ceil() as usize).max(2);
                let arc: Vec<DVec3> = (0..=k).map(|i| {
                    let t = a0 + (a1 - a0) * i as f64 / k as f64;
                    c + (u * t.cos() + v * t.sin()) * r
                }).collect();
                g.polyline(&arc, false, colour);
            }
        }
        "3DFACE" => {
            if pts.len() >= 3 {
                let mut q = pts[..pts.len().min(4)].to_vec();
                if q.len() == 4 && q[3].distance(q[2]) < 1e-9 {
                    q.pop();
                }
                g.polygon(&q, [0.8, 0.8, 0.8, 1.0]);
                g.polyline(&q, true, EDGE);
            }
        }
        "MESH" | "POLYFACEMESH" | "PARALLELEPIPED" | "CILINDER" | "SPHERE" | "TORUS" => mesh(ctx, g, e),
        "NURBSSURFACE" => {
            // su definición teselada (`cadNurbsSurface.MakePolyLine`): cuadriláteros, el borde y algunas isolíneas
            let Some(ns) = e.extra.get("nurbs").and_then(|v| serde_json::from_value::<crate::nurbs::NurbsSurface>(v.clone()).ok()) else { return };
            let colour = [0.78, 0.68, 0.55, 1.0];
            for f in ns.faces() {
                g.polygon(&f, colour);
            }
            let nu = if ns.samples_u > 0 { ns.samples_u } else { ns.auto_samples(true) };
            let nv = if ns.samples_v > 0 { ns.samples_v } else { ns.auto_samples(false) };
            let grid = ns.tessellate(nu, nv);
            if grid.is_empty() {
                return;
            }
            let at = |i: usize, j: usize| grid[j * (nu + 1) + i];
            let (ku, kv) = ((nu / 8).max(1), (nv / 8).max(1));
            for j in (0..=nv).filter(|j| j % kv == 0 || *j == nv) {
                let row: Vec<DVec3> = (0..=nu).map(|i| at(i, j)).collect();
                g.polyline(&row, false, darker(colour));
            }
            for i in (0..=nu).filter(|i| i % ku == 0 || *i == nu) {
                let col: Vec<DVec3> = (0..=nv).map(|j| at(i, j)).collect();
                g.polyline(&col, false, darker(colour));
            }
        }
        _ => {}
    }
}

/// Los puntos medidos de una cota (`P[3]`, `P[4]`), un punto de su línea (`P[0]`) y el centro de su texto (`P[1]`)
pub fn dimension(e: &Entity, pts: &[DVec3]) -> Option<(DVec3, DVec3, DVec3, DVec3)> {
    if !e.entity.starts_with("DIMENSION") || pts.len() < 5 {
        return None;
    }
    Some((pts[3], pts[4], pts[0], pts[1]))
}

/// La dirección a lo largo de la cual mide una cota, en planta: una alineada a lo largo de sus puntos, una lineal por su
/// rotación (0 a lo largo de X; su y hacia -Z)
pub fn dim_dir(e: &Entity, a: DVec3, b: DVec3) -> DVec3 {
    if e.entity == "DIMENSION_ALIGNED" {
        return DVec3::new(b.x - a.x, 0.0, b.z - a.z).normalize_or(DVec3::X);
    }
    let r = match e.drawing() {
        Some(Drawing::Dimension(d)) => d.rotation.to_radians(),
        _ => 0.0,
    };
    DVec3::new(r.cos(), 0.0, -r.sin())
}

/// Lo que mide una cota, m
pub fn dim_value(e: &Entity, a: DVec3, b: DVec3) -> f64 {
    match e.entity.as_str() {
        "DIMENSION_RADIUS" => return (b - a).length(),
        "DIMENSION_DIAMETER" => return 2.0 * (b - a).length(),
        _ => {}
    }
    (b - a).dot(dim_dir(e, a, b)).abs()
}

/// Las mallas de sumi-e: `"faces"`, cada una un polígono plano como tríos x,y,z; una cara con acabado (`"face_finishes"`,
/// por orden) muestra su revestimiento más externo que tiene aspecto (`Coats.FaceTexture`)
fn mesh(ctx: &Ctx, g: &mut Geo, e: &Entity) {
    let Some(faces) = e.extra.get("faces").and_then(|v| v.as_array()) else {
        return;
    };
    let mut colour = match e.color {
        c if c > 0 && c < 256 => [0.8, 0.75, 0.65, 1.0],
        _ => [0.78, 0.68, 0.55, 1.0],
    };
    // el color propio de uno importado (los estilos de IFC), transparente cuando tiene un alfa (vidrio)
    if let Some(c) = e.extra.get("rgb").and_then(|v| v.as_i64()) {
        colour = rgb(c);
        if let Some(a) = e.extra.get("alpha").and_then(|v| v.as_f64()) {
            colour[3] = a.clamp(0.05, 1.0) as f32;
        }
    }
    for f in faces {
        let v: Vec<f64> = f
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_f64()).collect())
            .unwrap_or_default();
        let poly: Vec<DVec3> = v
            .chunks_exact(3)
            .map(|c| DVec3::new(c[0], c[1], c[2]))
            .collect();
        if poly.len() < 3 {
            continue;
        }
        let k = faces.iter().position(|x| std::ptr::eq(x, f)).unwrap_or(0);
        let finish = e.extra.get("face_finishes").and_then(|a| a.get(k)).and_then(|v| v.as_str()).unwrap_or("");
        // `Coats.FaceTexture`: el revestimiento más externo de su acabado que tiene una textura, si no la propia de la cara, si no la
        // de la entidad; su color es el del revestimiento más externo
        let own = e.extra.get("face_textures").and_then(|a| a.get(k)).and_then(|v| v.as_str()).filter(|t| !t.is_empty());
        let keep = g.tex;
        let fallback = own.and_then(|t| ctx.texture_ids.get(t).copied()).unwrap_or(keep);
        let (tex, col) = match ctx.finishes.get(finish) {
            Some(fi) => {
                let tex = fi.layers.iter().rev().map(|c| ctx.coat_tex(c)).find(|t| *t > 0).unwrap_or(fallback);
                let col = fi.layers.iter().rev().find_map(|c| ctx.coats.get(c.as_str()).map(|x| x.1)).unwrap_or(colour);
                (tex, col)
            }
            None => (fallback, colour),
        };
        g.tex = tex;
        g.polygon(&poly, col);
        g.tex = keep;
        g.polyline(&poly, true, darker(col));
    }
    let _ = ear_clip;
}
