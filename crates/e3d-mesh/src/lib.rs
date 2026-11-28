//! Solid model of the structure built from the bar data, for viewing in
//! other programs: STL (binary), OBJ (+MTL) and GLB (binary glTF 2.0).
//!
//! * Bars of type 0 (undefined), 1 (column) and 2 (beam) are extruded along
//!   their local axes with the shape of their section:
//!   rectangle / square / rectangular tube: box, `b` along local y and `a`
//!   along local z (as the section formulas: Iz = a b³ / 12);
//!   circle / annulus: cylinder of diameter `a`;
//!   IPN / IPE / IPB: I of height `a`, flange `b`, web `c`;
//!   L / LD: angle of legs `a` (y) and `b` (z), thickness `c`;
//!   anything else (or no dimensions): square of the same area, limited to
//!   between L/200 and L/10 so a unit section does not become a block.
//! * Slab-grid bars (type 3) and wall-grid bars (type 4) are drawn only when
//!   the model has no slab / wall records; otherwise slabs are plates of
//!   thickness `d` hanging below their nodes and walls are plates of
//!   thickness `d` centred on their nodes. Node order 1-2-4-3, as Gambas.
//!
//! Global axes as estru3D: Y up (also glTF's up axis).

use e3d_core::{Bar, Model, Section};
use std::fmt::Write as _;

pub type V3 = [f64; 3];
pub type Tri = [V3; 3];

/// Colour/material class of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Steel,
    Concrete,
    Wood,
    Other,
    Slab,
    Wall,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Steel => "steel",
            Kind::Concrete => "concrete",
            Kind::Wood => "wood",
            Kind::Other => "other",
            Kind::Slab => "slab",
            Kind::Wall => "wall",
        }
    }

    pub fn rgb(self) -> [f32; 3] {
        match self {
            Kind::Steel => [0.55, 0.58, 0.63],
            Kind::Concrete => [0.75, 0.74, 0.70],
            Kind::Wood => [0.62, 0.45, 0.27],
            Kind::Other => [0.60, 0.60, 0.60],
            Kind::Slab => [0.82, 0.82, 0.80],
            Kind::Wall => [0.78, 0.55, 0.45],
        }
    }

    fn from_material(name: &str) -> Kind {
        let n = name.to_lowercase();
        if n.contains("acero") || n.contains("steel") {
            Kind::Steel
        } else if n.contains("hormig") || n.contains("concret") {
            Kind::Concrete
        } else if n.contains("madera") || n.contains("wood") {
            Kind::Wood
        } else {
            Kind::Other
        }
    }
}

#[derive(Debug, Clone)]
pub struct Group {
    /// e.g. "bar_12", "slab_3"
    pub name: String,
    pub kind: Kind,
    pub tris: Vec<Tri>,
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub groups: Vec<Group>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.groups.iter().map(|g| g.tris.len()).sum()
    }

    pub fn bounds(&self) -> Option<(V3, V3)> {
        let mut it = self.groups.iter().flat_map(|g| g.tris.iter().flatten());
        let first = *it.next()?;
        Some(it.fold((first, first), |(mn, mx), p| ([0, 1, 2].map(|k| mn[k].min(p[k])), [0, 1, 2].map(|k| mx[k].max(p[k])))))
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n > 0.0 { scale(a, 1.0 / n) } else { a }
}

/// Unit normal of a triangle (0 for degenerate ones).
pub fn normal(t: &Tri) -> V3 {
    unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

/// Local axes of a bar from `a` to `b` (rows: x, y, z in global
/// coordinates), the same convention as the solver: y is "up" in the plane
/// containing the bar and the global Y axis; vertical bars use global X/Z.
pub fn local_axes(a: V3, b: V3) -> [V3; 3] {
    let d = sub(b, a);
    let l = norm(d);
    let h = (d[0] * d[0] + d[2] * d[2]).sqrt();
    if h > 1e-12 * l {
        [scale(d, 1.0 / l), [-d[1] * d[0] / l / h, h / l, -d[1] * d[2] / l / h], [-d[2] / h, 0.0, d[0] / h]]
    } else if d[1] > 0.0 {
        [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]
    } else {
        [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]
    }
}

/// Closed prism: a convex polygon `base` swept by `offset`. Triangles face
/// outwards.
fn prism(base: &[V3], offset: V3, out: &mut Vec<Tri>) {
    let n = base.len();
    if n < 3 {
        return;
    }
    let top: Vec<V3> = base.iter().map(|&p| add(p, offset)).collect();
    let centre = scale(base.iter().fold([0.0; 3], |acc, &p| add(acc, p)), 1.0 / n as f64);
    let centre = add(centre, scale(offset, 0.5));
    let mut push = |t: Tri| {
        let c = scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
        let nn = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        if norm(nn) == 0.0 {
            return;
        }
        out.push(if dot(nn, sub(c, centre)) < 0.0 { [t[0], t[2], t[1]] } else { t });
    };
    for i in 1..n - 1 {
        push([base[0], base[i], base[i + 1]]);
        push([top[0], top[i], top[i + 1]]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        push([base[i], base[j], top[j]]);
        push([base[i], top[j], top[i]]);
    }
}

/// Section outline as convex pieces in local (y, z).
fn profile(s: &Section, length: f64) -> Vec<Vec<[f64; 2]>> {
    let rect = |y0: f64, y1: f64, z0: f64, z1: f64| vec![[y0, z0], [y1, z0], [y1, z1], [y0, z1]];
    let kind = s.kind.to_lowercase();
    let (a, b, c) = (s.a, s.b, s.c);
    if kind.contains("rectang") || kind.contains("cuadrad") || kind.contains("tubo") {
        if a > 0.0 {
            let h = if b > 0.0 { b } else { a };
            return vec![rect(-h / 2.0, h / 2.0, -a / 2.0, a / 2.0)];
        }
    } else if kind.contains("circ") || kind.contains("anular") {
        if a > 0.0 {
            let r = a / 2.0;
            return vec![(0..16).map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 16.0;
                [r * t.cos(), r * t.sin()]
            })
            .collect()];
        }
    } else if kind.contains("ipn") || kind.contains("ipe") || kind.contains("ipb") || kind.contains("hea") || kind.contains("heb") || kind.contains("hem") {
        if a > 0.0 && b > 0.0 {
            let tw = if c > 0.0 { c } else { a / 20.0 };
            let tf = (1.5 * tw).min(a / 4.0);
            let (h, w) = (a / 2.0, b / 2.0);
            return vec![rect(h - tf, h, -w, w), rect(-h, -h + tf, -w, w), rect(-h + tf, h - tf, -tw / 2.0, tw / 2.0)];
        }
    } else if (kind.contains(" l") || kind.ends_with('l') || kind.contains("ld")) && a > 0.0 && b > 0.0 {
        let t = if c > 0.0 { c } else { a / 10.0 };
        return vec![rect(0.0, a, 0.0, t), rect(0.0, t, t, b)];
    }
    // unknown shape: square of the same area, kept to a sensible size
    let side = if s.area > 0.0 { s.area.sqrt() } else { length / 50.0 };
    let side = side.clamp(length / 200.0, length / 10.0);
    vec![rect(-side / 2.0, side / 2.0, -side / 2.0, side / 2.0)]
}

fn bar_solid(m: &Model, b: &Bar, out: &mut Vec<Tri>) -> Option<()> {
    let (na, nb) = (m.node(&b.ni)?, m.node(&b.nf)?);
    let (pa, pb) = ([na.x, na.y, na.z], [nb.x, nb.y, nb.z]);
    let l = norm(sub(pb, pa));
    if l == 0.0 {
        return None;
    }
    let [_, y, z] = local_axes(pa, pb);
    let section = m.section(b.section).cloned().unwrap_or_default();
    for piece in profile(&section, l) {
        let base: Vec<V3> = piece.iter().map(|&[py, pz]| add(pa, add(scale(y, py), scale(z, pz)))).collect();
        prism(&base, sub(pb, pa), out);
    }
    Some(())
}

/// Plate through 4 nodes (order 1-2-4-3). `below`: hangs under the nodes
/// (slabs, normal pointing up); otherwise centred (walls).
fn plate(m: &Model, nodes: &[String; 4], d: f64, below: bool, out: &mut Vec<Tri>) -> Option<()> {
    let p = |h: &String| m.node(h).map(|n| [n.x, n.y, n.z]);
    let quad = [p(&nodes[0])?, p(&nodes[1])?, p(&nodes[3])?, p(&nodes[2])?];
    let mut n = unit(cross(sub(quad[1], quad[0]), sub(quad[3], quad[0])));
    if norm(n) == 0.0 {
        return None;
    }
    if n[1] < 0.0 {
        n = scale(n, -1.0);
    }
    let d = if d > 0.0 { d } else { 0.01 * norm(sub(quad[2], quad[0])) };
    let (base, offset) = if below {
        (quad.iter().map(|&q| sub(q, scale(n, d))).collect::<Vec<_>>(), scale(n, d))
    } else {
        (quad.iter().map(|&q| sub(q, scale(n, d / 2.0))).collect(), scale(n, d))
    };
    prism(&base, offset, out);
    Some(())
}

/// Builds the solid model.
pub fn build(m: &Model) -> Mesh {
    let mut groups = Vec::new();
    let draw_slab_bars = m.slabs.is_empty();
    let draw_wall_bars = m.walls.is_empty();
    for b in &m.bars {
        let show = match b.kind {
            3 => draw_slab_bars,
            4 => draw_wall_bars,
            _ => true,
        };
        if !show {
            continue;
        }
        let mut tris = Vec::new();
        if bar_solid(m, b, &mut tris).is_some() {
            groups.push(Group { name: format!("bar_{}", b.handle), kind: Kind::from_material(&b.material), tris });
        }
    }
    for s in &m.slabs {
        let mut tris = Vec::new();
        if plate(m, &s.nodes, s.d, true, &mut tris).is_some() {
            groups.push(Group { name: format!("slab_{}", s.handle), kind: Kind::Slab, tris });
        }
    }
    for w in &m.walls {
        let mut tris = Vec::new();
        if plate(m, &w.nodes, w.d, false, &mut tris).is_some() {
            groups.push(Group { name: format!("wall_{}", w.handle), kind: Kind::Wall, tris });
        }
    }
    Mesh { groups }
}

/// Binary STL.
pub fn stl(mesh: &Mesh) -> Vec<u8> {
    let n = mesh.triangle_count();
    let mut o = Vec::with_capacity(84 + 50 * n);
    let mut header = [0u8; 80];
    let text = b"estru3D solid model";
    header[..text.len()].copy_from_slice(text);
    o.extend_from_slice(&header);
    o.extend_from_slice(&(n as u32).to_le_bytes());
    for t in mesh.groups.iter().flat_map(|g| &g.tris) {
        for v in std::iter::once(normal(t)).chain(t.iter().copied()) {
            for c in v {
                o.extend_from_slice(&(c as f32).to_le_bytes());
            }
        }
        o.extend_from_slice(&[0, 0]);
    }
    o
}

/// OBJ text and its MTL (one object per element, one material per kind).
pub fn obj(mesh: &Mesh, mtl_name: &str) -> (String, String) {
    let mut o = format!("# estru3D solid model\nmtllib {mtl_name}\n");
    let mut idx = 1usize;
    for g in &mesh.groups {
        let _ = writeln!(o, "o {}\nusemtl {}", g.name, g.kind.name());
        for t in &g.tris {
            for v in t {
                let _ = writeln!(o, "v {} {} {}", v[0], v[1], v[2]);
            }
        }
        for _ in &g.tris {
            let _ = writeln!(o, "f {} {} {}", idx, idx + 1, idx + 2);
            idx += 3;
        }
    }
    let mut kinds: Vec<Kind> = mesh.groups.iter().map(|g| g.kind).collect();
    kinds.sort();
    kinds.dedup();
    let mut mtl = String::from("# estru3D materials\n");
    for k in kinds {
        let [r, g, b] = k.rgb();
        let _ = writeln!(mtl, "newmtl {}\nKd {r} {g} {b}\nKa 0.1 0.1 0.1\n", k.name());
    }
    (o, mtl)
}

/// Binary glTF 2.0: one mesh, one primitive per kind (flat-shaded triangles
/// with normals), PBR colour per kind. Y up.
pub fn glb(mesh: &Mesh) -> Vec<u8> {
    let mut kinds: Vec<Kind> = mesh.groups.iter().map(|g| g.kind).collect();
    kinds.sort();
    kinds.dedup();
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut prims, mut mats) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (mi, k) in kinds.iter().enumerate() {
        let tris: Vec<&Tri> = mesh.groups.iter().filter(|g| g.kind == *k).flat_map(|g| &g.tris).collect();
        let count = tris.len() * 3;
        let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
        let pos_off = bin.len();
        for t in &tris {
            for v in t.iter() {
                for c in 0..3 {
                    let f = v[c] as f32;
                    mn[c] = mn[c].min(f);
                    mx[c] = mx[c].max(f);
                    bin.extend_from_slice(&f.to_le_bytes());
                }
            }
        }
        let nor_off = bin.len();
        for t in &tris {
            let n = normal(t);
            for _ in 0..3 {
                for c in n {
                    bin.extend_from_slice(&(c as f32).to_le_bytes());
                }
            }
        }
        let vp = views.len();
        views.push(format!("{{\"buffer\":0,\"byteOffset\":{pos_off},\"byteLength\":{},\"target\":34962}}", count * 12));
        views.push(format!("{{\"buffer\":0,\"byteOffset\":{nor_off},\"byteLength\":{},\"target\":34962}}", count * 12));
        let ap = accessors.len();
        accessors.push(format!(
            "{{\"bufferView\":{vp},\"componentType\":5126,\"count\":{count},\"type\":\"VEC3\",\"min\":[{},{},{}],\"max\":[{},{},{}]}}",
            mn[0], mn[1], mn[2], mx[0], mx[1], mx[2]
        ));
        accessors.push(format!("{{\"bufferView\":{},\"componentType\":5126,\"count\":{count},\"type\":\"VEC3\"}}", vp + 1));
        prims.push(format!("{{\"attributes\":{{\"POSITION\":{ap},\"NORMAL\":{}}},\"material\":{mi}}}", ap + 1));
        let [r, g, b] = k.rgb();
        mats.push(format!("{{\"name\":\"{}\",\"pbrMetallicRoughness\":{{\"baseColorFactor\":[{r},{g},{b},1],\"metallicFactor\":0,\"roughnessFactor\":0.8}},\"doubleSided\":true}}", k.name()));
    }
    let json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"estru3D\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0,\"name\":\"structure\"}}],\
\"meshes\":[{{\"name\":\"structure\",\"primitives\":[{}]}}],\"materials\":[{}],\"accessors\":[{}],\"bufferViews\":[{}],\"buffers\":[{{\"byteLength\":{}}}]}}",
        prims.join(","),
        mats.join(","),
        accessors.join(","),
        views.join(","),
        bin.len()
    );
    let mut jb = json.into_bytes();
    while jb.len() % 4 != 0 {
        jb.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + jb.len() + 8 + bin.len();
    let mut o = Vec::with_capacity(total);
    o.extend_from_slice(b"glTF");
    o.extend_from_slice(&2u32.to_le_bytes());
    o.extend_from_slice(&(total as u32).to_le_bytes());
    o.extend_from_slice(&(jb.len() as u32).to_le_bytes());
    o.extend_from_slice(b"JSON");
    o.extend_from_slice(&jb);
    o.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    o.extend_from_slice(b"BIN\0");
    o.extend_from_slice(&bin);
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use e3d_core::{ce5, MaterialLibrary};

    fn example(name: &str) -> Model {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../Examples").join(name);
        ce5::read_file(&p, &MaterialLibrary::builtin()).unwrap().model
    }

    #[test]
    fn bridge_matches_gambas_stl_extent() {
        // Gambas' STL of this file: 72 triangles, bbox (0,0,-3)..(50,5.2,3)
        let mesh = build(&example("Puente sobre autopista.ce5"));
        assert_eq!(mesh.triangle_count(), 72);
        let (mn, mx) = mesh.bounds().unwrap();
        let close = |a: V3, b: V3| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9);
        assert!(close(mn, [0.0, 0.0, -3.0]), "{mn:?}");
        assert!(close(mx, [50.0, 5.2, 3.0]), "{mx:?}");
    }

    #[test]
    fn closed_and_outward() {
        let mesh = build(&example("Puente sobre autopista.ce5"));
        for g in &mesh.groups {
            // signed volume of a closed outward mesh is positive
            let v: f64 = g.tris.iter().map(|t| dot(t[0], cross(t[1], t[2])) / 6.0).sum();
            assert!(v > 0.0, "{}: volume {v}", g.name);
        }
    }

    #[test]
    fn exports_are_well_formed() {
        let mesh = build(&example("tutorial 2 - portico simple.ce5"));
        let s = stl(&mesh);
        assert_eq!(s.len(), 84 + 50 * mesh.triangle_count());
        let (o, mtl) = obj(&mesh, "x.mtl");
        assert_eq!(o.lines().filter(|l| l.starts_with("f ")).count(), mesh.triangle_count());
        assert!(mtl.contains("newmtl"));
        let g = glb(&mesh);
        assert_eq!(&g[0..4], b"glTF");
        assert_eq!(u32::from_le_bytes(g[8..12].try_into().unwrap()) as usize, g.len());
        let jlen = u32::from_le_bytes(g[12..16].try_into().unwrap()) as usize;
        let json = std::str::from_utf8(&g[20..20 + jlen]).unwrap();
        assert!(json.contains("\"POSITION\""));
    }
}
