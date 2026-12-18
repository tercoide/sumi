//! El área cerrada alrededor de un punto, para un HATCH hecho eligiendo puntos (el `HatchBoundary` de Gambas).
//!
//! Las entidades que pueden ser contorno (líneas, polilíneas, arcos, círculos, elipses, splines) se vuelven
//! segmentos, cortados donde se cruzan, y forman un grafo plano: los nodos son los extremos y los cruces, las
//! aristas los trozos entre ellos. Las ramas sueltas (que no cierran nada) se podan. Un rayo desde el punto hacia
//! +X encuentra la arista más cercana, y se recorre la cara a su izquierda: si gira en sentido antihorario es el
//! contorno alrededor del punto; si es horario, es el exterior de un grupo que está dentro de esa cara (una isla) y
//! el rayo sigue hasta la arista siguiente de otro grupo. Las islas son los otros grupos dentro del contorno: cada
//! una da su exterior, y el relleno par-impar del HATCH las deja vacías.
//!
//! El mismo grafo da los contornos de entidades seleccionadas (`outer_loops`): el exterior de cada grupo conexo.

use std::collections::{HashMap, HashSet};

use glam::DVec2;

use crate::curves;
use crate::geometry;
use crate::{Entity, EntityKind};

/// Puntos con que se dibuja un círculo completo, como contorno.
const CIRCLE_SEGMENTS: f64 = 96.0;

/// Si una entidad puede ser parte de un contorno.
pub fn can_bound(k: &EntityKind) -> bool {
    matches!(k, EntityKind::Line(_) | EntityKind::LwPolyline(_) | EntityKind::Arc(_) | EntityKind::Circle(_) | EntityKind::Ellipse(_) | EntityKind::Spline(_))
}

/// Una entidad como polilínea (`cadHatch.BorderToXY`), sin trazos; vacía si no puede ser contorno.
pub fn outline(e: &Entity) -> Vec<DVec2> {
    match &e.kind {
        EntityKind::Line(l) => vec![l.start.truncate(), l.end.truncate()],
        EntityKind::LwPolyline(p) => geometry::bulged(&p.vertices, p.closed),
        EntityKind::Spline(s) => geometry::spline_points(s),
        EntityKind::Arc(_) | EntityKind::Circle(_) | EntityKind::Ellipse(_) => {
            let r = curves::range(&e.kind);
            let n = ((r.length() / std::f64::consts::TAU * CIRCLE_SEGMENTS).ceil() as usize).max(4);
            (0..=n).map(|i| curves::point_at(&e.kind, r.start + r.length() * i as f64 / n as f64)).collect()
        }
        _ => vec![],
    }
}

/// Los contornos del área alrededor de `p`: el primero es el exterior, los otros las islas; cada uno cerrado (el
/// último punto repite el primero). Vacío si `p` no está encerrado.
pub fn loops_at(entities: &[&Entity], p: DVec2) -> Vec<Vec<DVec2>> {
    let Some(mut g) = Graph::new(entities) else { return vec![] };
    let Some((outer, comp)) = g.face_around(p) else { return vec![] };
    let mut out = vec![outer];
    let mut done = HashSet::from([comp]);
    // las islas: cada grupo aparte que cae dentro del contorno exterior
    for n in 0..g.adj.len() {
        let c = g.comp[n];
        if g.adj[n].is_empty() || !done.insert(c) {
            continue;
        }
        if !inside(&out[0], g.nodes[n]) {
            continue;
        }
        if let Some(island) = g.outer_face(c) {
            out.push(island);
        }
    }
    out
}

/// El exterior de cada grupo conexo, cerrado (contornos elegidos seleccionando sus entidades).
pub fn outer_loops(entities: &[&Entity]) -> Vec<Vec<DVec2>> {
    let Some(mut g) = Graph::new(entities) else { return vec![] };
    let comps: Vec<usize> = {
        let mut seen = HashSet::new();
        (0..g.adj.len()).filter(|&n| !g.adj[n].is_empty()).map(|n| g.comp[n]).filter(|c| seen.insert(*c)).collect()
    };
    comps.into_iter().filter_map(|c| g.outer_face(c)).collect()
}

/// Si `p` está dentro del polígono cerrado (número impar de cruces).
pub fn inside(poly: &[DVec2], p: DVec2) -> bool {
    let mut odd = false;
    for w in poly.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            odd = !odd;
        }
    }
    odd
}

/// Área de un polígono cerrado, positiva si gira en sentido antihorario.
pub fn signed_area(poly: &[DVec2]) -> f64 {
    poly.windows(2).map(|w| w[0].perp_dot(w[1])).sum::<f64>() / 2.0
}

// El grafo plano: nodos, vecinos de cada nodo, aristas ya recorridas y grupo conexo de cada nodo.
struct Graph {
    nodes: Vec<DVec2>,
    /// Los vecinos de cada nodo, en sentido antihorario desde +X
    adj: Vec<Vec<usize>>,
    /// Arista nodo → vecino ya recorrida
    used: HashSet<(usize, usize)>,
    /// El grupo conexo de cada nodo
    comp: Vec<usize>,
}

impl Graph {
    fn new(entities: &[&Entity]) -> Option<Graph> {
        // los segmentos de todas las entidades
        let mut segs: Vec<(DVec2, DVec2)> = Vec::new();
        for e in entities {
            for w in outline(e).windows(2) {
                if w[0] != w[1] {
                    segs.push((w[0], w[1]));
                }
            }
        }
        if segs.len() < 2 {
            return None;
        }
        let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for (a, b) in &segs {
            lo = lo.min(a.min(*b));
            hi = hi.max(a.max(*b));
        }
        // tolerancia relativa al tamaño de lo que hay
        let tol = ((hi - lo).max_element() * 1e-9).max(1e-12);
        let params = split(&segs, tol);

        // los nodos (los puntos dentro de la tolerancia son uno) y las aristas
        let mut g = Graph { nodes: Vec::new(), adj: Vec::new(), used: HashSet::new(), comp: Vec::new() };
        let cell = tol * 100.0;
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        let mut edges = HashSet::new();
        for (k, (a, b)) in segs.iter().enumerate() {
            let mut ts = params[k].clone();
            ts.sort_by(f64::total_cmp);
            let mut prev: Option<usize> = None;
            for t in ts {
                let n = g.node_at(*a + (*b - *a) * t, tol, cell, &mut grid);
                if let Some(p) = prev.filter(|p| *p != n) {
                    if edges.insert((p.min(n), p.max(n))) {
                        g.adj[p].push(n);
                        g.adj[n].push(p);
                    }
                }
                prev = Some(n);
            }
        }
        // se podan ramas sueltas, se ordenan los vecinos por ángulo y se marcan los grupos
        g.prune();
        g.sort_by_angle();
        g.components();
        Some(g)
    }

    // El nodo en `p` (el de una celda cercana si hay uno dentro de la tolerancia), o uno nuevo.
    fn node_at(&mut self, p: DVec2, tol: f64, cell: f64, grid: &mut HashMap<(i64, i64), Vec<usize>>) -> usize {
        let (cx, cy) = ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        for ix in cx - 1..=cx + 1 {
            for iy in cy - 1..=cy + 1 {
                for &n in grid.get(&(ix, iy)).into_iter().flatten() {
                    let d = (self.nodes[n] - p).abs();
                    if d.x <= tol * 10.0 && d.y <= tol * 10.0 {
                        return n;
                    }
                }
            }
        }
        self.nodes.push(p);
        self.adj.push(Vec::new());
        grid.entry((cx, cy)).or_default().push(self.nodes.len() - 1);
        self.nodes.len() - 1
    }

    /// Las ramas sueltas se van: un nodo con un solo vecino no puede estar en un contorno cerrado.
    fn prune(&mut self) {
        let mut stack: Vec<usize> = (0..self.adj.len()).filter(|&n| self.adj[n].len() == 1).collect();
        while let Some(n) = stack.pop() {
            if self.adj[n].len() != 1 {
                continue;
            }
            let next = self.adj[n][0];
            self.adj[n].clear();
            self.adj[next].retain(|&x| x != n);
            if self.adj[next].len() == 1 {
                stack.push(next);
            }
        }
    }

    // Ordena los vecinos de cada nodo por ángulo, en sentido antihorario.
    fn sort_by_angle(&mut self) {
        for n in 0..self.adj.len() {
            let at = self.nodes[n];
            let nodes = &self.nodes;
            self.adj[n].sort_by(|a, b| {
                let (da, db) = (nodes[*a] - at, nodes[*b] - at);
                da.y.atan2(da.x).total_cmp(&db.y.atan2(db.x))
            });
        }
    }

    // Marca el grupo conexo de cada nodo (recorrido en profundidad).
    fn components(&mut self) {
        self.comp = vec![usize::MAX; self.adj.len()];
        let mut c = 0;
        for n in 0..self.adj.len() {
            if self.comp[n] != usize::MAX || self.adj[n].is_empty() {
                continue;
            }
            self.comp[n] = c;
            let mut stack = vec![n];
            while let Some(x) = stack.pop() {
                for &y in &self.adj[x] {
                    if self.comp[y] == usize::MAX {
                        self.comp[y] = c;
                        stack.push(y);
                    }
                }
            }
            c += 1;
        }
    }

    /// La cara alrededor de `p` (antihoraria) y su grupo.
    fn face_around(&mut self, p: DVec2) -> Option<(Vec<DVec2>, usize)> {
        // las aristas que cruza el rayo y = p.y, x > p.x, cada una girada para que p quede a su izquierda
        let mut hits: Vec<(f64, usize, usize)> = Vec::new();
        for a in 0..self.adj.len() {
            for &b in &self.adj[a] {
                let (na, nb) = (self.nodes[a], self.nodes[b]);
                if b < a || (na.y > p.y) == (nb.y > p.y) {
                    continue;
                }
                let x = na.x + (p.y - na.y) * (nb.x - na.x) / (nb.y - na.y);
                if x <= p.x {
                    continue;
                }
                hits.push(if nb.y > na.y { (x, a, b) } else { (x, b, a) });
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        // la más cercana primero, saltando los grupos que resultaron ser islas
        let mut skip = HashSet::new();
        for (_, a, b) in hits {
            let c = self.comp[a];
            if skip.contains(&c) {
                continue;
            }
            if let Some(face) = self.trace(a, b, false) {
                if signed_area(&face) > 0.0 {
                    return Some((face, c));
                }
            }
            skip.insert(c);
        }
        None
    }

    /// El exterior de un grupo: su única cara horaria, cerrada.
    fn outer_face(&mut self, comp: usize) -> Option<Vec<DVec2>> {
        for n in 0..self.adj.len() {
            if self.comp[n] != comp {
                continue;
            }
            for i in 0..self.adj[n].len() {
                let m = self.adj[n][i];
                if self.used.contains(&(n, m)) {
                    continue;
                }
                if let Some(face) = self.trace(n, m, true) {
                    if signed_area(&face) < 0.0 {
                        return Some(face);
                    }
                }
            }
        }
        None
    }

    /// Recorre la cara a la izquierda de la arista a → b; cerrada. `mark`: las aristas recorridas no se recorren
    /// otra vez.
    fn trace(&mut self, a: usize, b: usize, mark: bool) -> Option<Vec<DVec2>> {
        let mut face = vec![self.nodes[a]];
        let (mut u, mut v) = (a, b);
        for _ in 0..=self.nodes.len() * 2 {
            if mark {
                self.used.insert((u, v));
            }
            face.push(self.nodes[v]);
            // en v, la arista justo en sentido horario respecto a la que vuelve a u
            let k = self.adj[v].iter().position(|&x| x == u)?;
            let w = self.adj[v][if k == 0 { self.adj[v].len() - 1 } else { k - 1 }];
            (u, v) = (v, w);
            if u == a && v == b {
                return Some(face);
            }
        }
        None
    }
}

/// Dónde se corta cada segmento (parámetros de 0 a 1, con sus extremos) por los otros, y por los extremos de los que
/// están sobre él. Un barrido en X compara sólo los segmentos que se superponen en X.
fn split(segs: &[(DVec2, DVec2)], tol: f64) -> Vec<Vec<f64>> {
    let mut params: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; segs.len()];
    let min_x: Vec<f64> = segs.iter().map(|(a, b)| a.x.min(b.x)).collect();
    let mut order: Vec<usize> = (0..segs.len()).collect();
    order.sort_by(|a, b| min_x[*a].total_cmp(&min_x[*b]));
    for i in 0..order.len() {
        let k = order[i];
        let (a0, a1) = segs[k];
        let la = a0.distance(a1);
        for &j in &order[i + 1..] {
            if min_x[j] > a0.x.max(a1.x) + tol {
                break;
            }
            let (b0, b1) = segs[j];
            // se descartan los que no se superponen en Y
            if b0.y.min(b1.y) > a0.y.max(a1.y) + tol || b0.y.max(b1.y) < a0.y.min(a1.y) - tol {
                continue;
            }
            let lb = b0.distance(b1);
            // cruce de dos rectas: parámetros t y u sobre cada segmento
            let d = (a1 - a0).perp_dot(b1 - b0);
            if d.abs() > 1e-12 * la * lb {
                let t = (b0 - a0).perp_dot(b1 - b0) / d;
                let u = (b0 - a0).perp_dot(a1 - a0) / d;
                if t >= -tol / la && t <= 1.0 + tol / la && u >= -tol / lb && u <= 1.0 + tol / lb {
                    params[k].push(t.clamp(0.0, 1.0));
                    params[j].push(u.clamp(0.0, 1.0));
                }
            } else if (b0 - a0).perp_dot(a1 - a0).abs() <= tol * la {
                // paralelos sobre la misma recta: cada uno se corta en los extremos del otro
                let mut on = |k: usize, p: DVec2, (s0, s1): (DVec2, DVec2), len: f64| {
                    let t = (p - s0).dot(s1 - s0) / (len * len);
                    if t > 0.0 && t < 1.0 {
                        params[k].push(t);
                    }
                };
                on(k, b0, segs[k], la);
                on(k, b1, segs[k], la);
                on(j, a0, segs[j], lb);
                on(j, a1, segs[j], lb);
            }
        }
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Circle, Line};
    use crate::{Drawing, Handle};
    use glam::DVec3;

    fn ent(kind: EntityKind) -> Entity {
        let mut drw = Drawing::blank();
        Entity {
            handle: Handle(drw.new_handle().0),
            layer: "0".into(),
            color: 256,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        }
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> Entity {
        ent(EntityKind::Line(Line { start: DVec3::new(a.0, a.1, 0.0), end: DVec3::new(b.0, b.1, 0.0) }))
    }

    #[test]
    fn a_square_of_lines_that_overshoot_with_a_circle_inside() {
        // un cuadrado de 10 x 10 cuyos lados pasan de las esquinas, una línea suelta y un círculo dentro
        let es = [
            line((-2.0, 0.0), (12.0, 0.0)),
            line((10.0, -2.0), (10.0, 12.0)),
            line((12.0, 10.0), (-2.0, 10.0)),
            line((0.0, 12.0), (0.0, -2.0)),
            line((20.0, 20.0), (30.0, 30.0)),
            ent(EntityKind::Circle(Circle { center: DVec3::new(5.0, 5.0, 0.0), radius: 2.0 })),
        ];
        let refs: Vec<&Entity> = es.iter().collect();
        let loops = loops_at(&refs, DVec2::new(1.0, 1.0));
        assert_eq!(loops.len(), 2, "the square and the circle as an island");
        assert!((signed_area(&loops[0]) - 100.0).abs() < 1e-9);
        assert!(signed_area(&loops[1]) < 0.0 && (signed_area(&loops[1]).abs() - std::f64::consts::PI * 4.0).abs() < 0.05);
        // dentro del círculo: sólo el círculo
        let loops = loops_at(&refs, DVec2::new(5.0, 5.0));
        assert_eq!(loops.len(), 1);
        assert!(signed_area(&loops[0]) > 12.0);
        // fuera de todo: nada
        assert!(loops_at(&refs, DVec2::new(50.0, 5.0)).is_empty());
        // seleccionado: el exterior de cada grupo
        assert_eq!(outer_loops(&refs).len(), 2);
    }
}
