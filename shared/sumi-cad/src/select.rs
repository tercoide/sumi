//! Selección por una ventana o un polígono en la pantalla, el `ScreenSelect` de sumi-e en Gambas: lo que se ve de cada
//! entidad (sus segmentos, triángulos y puntos, en el mundo) se proyecta con la cámara y se compara con el polígono.
//! Una ventana toma las entidades con todo adentro; un cruce también las que tienen algo adentro, un segmento o una
//! arista que corta el polígono, o un triángulo que lo cubre. Lo que está detrás de la cámara no está adentro. Cuenta
//! toda entidad, también las ocultas tras otras, como en un CAD.
//!
//! Las coordenadas de pantalla son las de la vista (cualquier origen, cualquier dirección de y: el polígono y la
//! proyección coinciden).

use glam::{DMat4, DVec2, DVec3};

/// Lo que se ve de una entidad, en coordenadas del mundo.
#[derive(Debug, Default, Clone, Copy)]
pub struct Shape<'a> {
    /// Dos por segmento.
    pub lines: &'a [DVec3],
    /// Tres por triángulo.
    pub tris: &'a [DVec3],
    pub points: &'a [DVec3],
}

/// Dónde está la vista en la pantalla: su esquina y tamaño, y la proyección por la vista.
#[derive(Debug, Clone, Copy)]
pub struct Screen {
    pub vp: DMat4,
    /// El punto de la pantalla en NDC (-1, +1): la esquina superior izquierda de la vista.
    pub origin: DVec2,
    pub size: DVec2,
}

impl Screen {
    /// Un punto del mundo en la pantalla (y hacia abajo), None detrás de la cámara (`ProjectAll`).
    pub fn project(&self, p: DVec3) -> Option<DVec2> {
        let c = self.vp * p.extend(1.0);
        if c.w <= 1e-12 {
            return None;
        }
        let (x, y) = (c.x / c.w, c.y / c.w);
        Some(self.origin + DVec2::new((x + 1.0) / 2.0 * self.size.x, (1.0 - y) / 2.0 * self.size.y))
    }
}

/// El rectángulo entre dos esquinas como polígono (`Rect`).
pub fn rect(a: DVec2, b: DVec2) -> Vec<DVec2> {
    vec![a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)]
}

/// Par-impar: el punto está adentro del polígono (`InsidePoly`).
pub fn inside_poly(p: DVec2, poly: &[DVec2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

// Si dos segmentos se cruzan.
fn segments_cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let d1 = (d.x - c.x) * (a.y - c.y) - (d.y - c.y) * (a.x - c.x);
    let d2 = (d.x - c.x) * (b.y - c.y) - (d.y - c.y) * (b.x - c.x);
    let d3 = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let d4 = (b.x - a.x) * (d.y - a.y) - (b.y - a.y) * (d.x - a.x);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

// Si un segmento cruza algún lado del polígono.
fn segment_crosses_poly(a: DVec2, b: DVec2, poly: &[DVec2]) -> bool {
    (0..poly.len()).any(|i| segments_cross(a, b, poly[i], poly[(i + 1) % poly.len()]))
}

/// Un polígono con que seleccionar, y su caja.
pub struct Window {
    poly: Vec<DVec2>,
    lo: DVec2,
    hi: DVec2,
    pub crossing: bool,
}

impl Window {
    pub fn new(poly: Vec<DVec2>, crossing: bool) -> Window {
        let lo = poly.iter().fold(DVec2::splat(f64::MAX), |a, p| a.min(*p));
        let hi = poly.iter().fold(DVec2::splat(f64::MIN), |a, p| a.max(*p));
        Window { poly, lo, hi, crossing }
    }

    // Si un punto de la pantalla está dentro de la ventana (caja primero, luego el polígono).
    fn inside(&self, p: DVec2) -> bool {
        p.x >= self.lo.x && p.x <= self.hi.x && p.y >= self.lo.y && p.y <= self.hi.y && inside_poly(p, &self.poly)
    }

    /// La entidad cae adentro (o cruza, para un cruce) (`Hit`).
    pub fn hit(&self, s: &Screen, shape: Shape) -> bool {
        if self.poly.len() < 3 || shape.lines.len() + shape.tris.len() + shape.points.len() == 0 {
            return false;
        }
        let all = shape.lines.iter().chain(shape.tris).chain(shape.points);
        if !self.crossing {
            return all.map(|p| s.project(*p)).all(|q| q.is_some_and(|q| self.inside(q)));
        }
        if all.filter_map(|p| s.project(*p)).any(|q| self.inside(q)) {
            return true;
        }
        for l in shape.lines.chunks_exact(2) {
            if let (Some(a), Some(b)) = (s.project(l[0]), s.project(l[1])) {
                if segment_crosses_poly(a, b, &self.poly) {
                    return true;
                }
            }
        }
        for t in shape.tris.chunks_exact(3) {
            let (Some(a), Some(b), Some(c)) = (s.project(t[0]), s.project(t[1]), s.project(t[2])) else { continue };
            if segment_crosses_poly(a, b, &self.poly) || segment_crosses_poly(b, c, &self.poly) || segment_crosses_poly(c, a, &self.poly) {
                return true;
            }
            // el triángulo cubre el polígono
            if inside_poly(self.poly[0], &[a, b, c]) {
                return true;
            }
        }
        false
    }
}

/// Cómo se encuentra una selección nueva con la que había (`clsEntities.SelectionCombine`): Nueva la reemplaza, Agregar
/// (Ctrl) agrega, Quitar (Mayús) quita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Combine {
    New,
    Add,
    Remove,
}

impl Combine {
    /// Mayús quita; Ctrl agrega (y gana cuando se sostienen ambas, como en Gambas).
    pub fn of(shift: bool, ctrl: bool) -> Combine {
        if ctrl {
            Combine::Add
        } else if shift {
            Combine::Remove
        } else {
            Combine::New
        }
    }

    /// La selección después de que llega `new`, en el orden en que se eligieron las cosas.
    pub fn apply(self, current: &mut Vec<usize>, new: &[usize]) {
        match self {
            Combine::New => {
                current.clear();
                current.extend_from_slice(new);
            }
            Combine::Add => {
                for &i in new {
                    if !current.contains(&i) {
                        current.push(i);
                    }
                }
            }
            Combine::Remove => current.retain(|i| !new.contains(i)),
        }
        current.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mirando hacia -Z al origen, una vista de 100 x 100 px; la x, y del mundo en -1..1 la llenan.
    fn screen() -> Screen {
        let vp = DMat4::orthographic_rh(-1.0, 1.0, -1.0, 1.0, 0.1, 10.0) * DMat4::look_at_rh(DVec3::Z * 5.0, DVec3::ZERO, DVec3::Y);
        Screen { vp, origin: DVec2::ZERO, size: DVec2::splat(100.0) }
    }

    #[test]
    fn window_and_crossing() {
        let s = screen();
        assert!((s.project(DVec3::new(-1.0, 1.0, 0.0)).unwrap() - DVec2::ZERO).length() < 1e-9, "top left");
        // un segmento de (-0.5, 0) a (0.5, 0): pantalla 25..75 en y 50
        let seg = [DVec3::new(-0.5, 0.0, 0.0), DVec3::new(0.5, 0.0, 0.0)];
        let line = Shape { lines: &seg, ..Default::default() };
        let w = |a: (f64, f64), b: (f64, f64), crossing| Window::new(rect(DVec2::new(a.0, a.1), DVec2::new(b.0, b.1)), crossing);
        assert!(w((20.0, 40.0), (80.0, 60.0), false).hit(&s, line), "all inside");
        assert!(!w((30.0, 40.0), (80.0, 60.0), false).hit(&s, line), "an end outside");
        assert!(w((30.0, 40.0), (80.0, 60.0), true).hit(&s, line), "crossing: something inside");
        assert!(w((40.0, 40.0), (60.0, 45.0), false).hit(&s, Shape::default()) == false);
        assert!(w((45.0, 40.0), (55.0, 48.0), true).hit(&s, line) == false, "above it");
        assert!(w((45.0, 40.0), (55.0, 60.0), true).hit(&s, Shape { lines: &[seg[0], DVec3::new(0.5, 0.0, 0.0)], ..Default::default() }), "the segment cuts it");
        // un triángulo grande que cubre una ventana chica, sin esquina adentro, sin arista que cruce
        let tri = [DVec3::new(-1.0, -1.0, 0.0), DVec3::new(1.0, -1.0, 0.0), DVec3::new(0.0, 1.0, 0.0)];
        assert!(w((48.0, 60.0), (52.0, 62.0), true).hit(&s, Shape { tris: &tri, ..Default::default() }));
        // detrás de la cámara (en perspectiva) nunca está adentro
        let vp = DMat4::perspective_rh(1.0, 1.0, 0.1, 100.0) * DMat4::look_at_rh(DVec3::Z * 5.0, DVec3::ZERO, DVec3::Y);
        let p = Screen { vp, ..s };
        let behind = [DVec3::new(0.0, 0.0, 20.0)];
        assert!(!w((0.0, 0.0), (100.0, 100.0), true).hit(&p, Shape { points: &behind, ..Default::default() }));
        assert!(w((0.0, 0.0), (100.0, 100.0), false).hit(&p, Shape { points: &[DVec3::ZERO], ..Default::default() }));
    }

    #[test]
    fn combining() {
        let mut sel = vec![1, 2];
        Combine::of(false, true).apply(&mut sel, &[2, 3]);
        assert_eq!(sel, [1, 2, 3]);
        Combine::of(true, false).apply(&mut sel, &[1]);
        assert_eq!(sel, [2, 3]);
        Combine::of(false, false).apply(&mut sel, &[7]);
        assert_eq!(sel, [7]);
    }
}
