//! 3D wireframe view drawn with egui's 2D painter (orthographic projection).
//! Global axes as in estru3D: Y up (gravity is -Y), X right, Z towards the
//! viewer.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Vec2};

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    /// rotation about global Y (radians)
    pub yaw: f32,
    /// rotation about the screen X axis (radians)
    pub pitch: f32,
    /// pixels per model unit
    pub scale: f32,
    /// model point at the centre of the view
    pub target: [f32; 3],
}

impl Default for Camera {
    fn default() -> Self {
        Camera { yaw: -0.6, pitch: 0.35, scale: 50.0, target: [0.0; 3] }
    }
}

impl Camera {
    /// Model point -> (screen x right, screen y up, depth towards viewer).
    fn view(&self, p: [f64; 3]) -> [f32; 3] {
        let x = p[0] as f32 - self.target[0];
        let y = p[1] as f32 - self.target[1];
        let z = p[2] as f32 - self.target[2];
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        // yaw about Y
        let x1 = cy * x + sy * z;
        let z1 = -sy * x + cy * z;
        // pitch about screen X
        let y2 = cp * y - sp * z1;
        let z2 = sp * y + cp * z1;
        [x1, y2, z2]
    }

    pub fn project(&self, rect: Rect, p: [f64; 3]) -> Pos2 {
        let v = self.view(p);
        rect.center() + Vec2::new(v[0] * self.scale, -v[1] * self.scale)
    }

    /// Ray (origin, direction towards the scene) through a screen point.
    pub fn ray(&self, rect: Rect, pos: Pos2) -> ([f64; 3], [f64; 3]) {
        let (sy, cy) = (self.yaw as f64).sin_cos();
        let (sp, cp) = (self.pitch as f64).sin_cos();
        let vx = ((pos.x - rect.center().x) / self.scale) as f64;
        let vy = (-(pos.y - rect.center().y) / self.scale) as f64;
        let right = [cy, 0.0, sy];
        let up = [sy * sp, cp, -cy * sp];
        let toward_viewer = [-sy * cp, sp, cy * cp];
        let t = self.target.map(|v| v as f64);
        let o = [0, 1, 2].map(|k| t[k] + right[k] * vx + up[k] * vy + toward_viewer[k] * 1e6);
        (o, toward_viewer.map(|v| -v))
    }

    /// Screen-space pan (pixels) -> move the target.
    pub fn pan(&mut self, delta: Vec2) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let dx = -delta.x / self.scale;
        let dy = delta.y / self.scale;
        // inverse of view(): screen x axis and screen y axis in model coords
        let right = [cy, 0.0, sy];
        let up = [-sy * -sp, cp, cy * -sp];
        for i in 0..3 {
            self.target[i] += right[i] * dx + up[i] * dy;
        }
    }

    /// Centre and scale the view on a bounding box, using its projection
    /// with the current orientation.
    pub fn fit(&mut self, rect: Rect, min: [f64; 3], max: [f64; 3]) {
        self.target = [0, 1, 2].map(|i| ((min[i] + max[i]) / 2.0) as f32);
        let (mut w, mut h) = (0.0f32, 0.0f32);
        for c in 0..8 {
            let p = [0, 1, 2].map(|i| if c & (1 << i) != 0 { max[i] } else { min[i] });
            let v = self.view(p);
            w = w.max(v[0].abs() * 2.0);
            h = h.max(v[1].abs() * 2.0);
        }
        let sw = rect.width() / w.max(1e-6);
        let sh = rect.height() / h.max(1e-6);
        self.scale = 0.85 * sw.min(sh);
    }

}

/// Painter wrapper that projects model coordinates.
pub struct View<'a> {
    pub painter: &'a egui::Painter,
    pub rect: Rect,
    pub cam: &'a Camera,
}

impl View<'_> {
    pub fn p(&self, p: [f64; 3]) -> Pos2 {
        self.cam.project(self.rect, p)
    }

    pub fn line(&self, a: [f64; 3], b: [f64; 3], stroke: Stroke) {
        self.painter.line_segment([self.p(a), self.p(b)], stroke);
    }

    pub fn polyline(&self, pts: &[[f64; 3]], stroke: Stroke) {
        let pts: Vec<Pos2> = pts.iter().map(|&q| self.p(q)).collect();
        self.painter.add(Shape::line(pts, stroke));
    }

    pub fn dot(&self, p: [f64; 3], r: f32, c: Color32) {
        self.painter.circle_filled(self.p(p), r, c);
    }

    pub fn text(&self, p: [f64; 3], s: &str, c: Color32) {
        self.painter.text(self.p(p) + Vec2::new(4.0, -4.0), Align2::LEFT_BOTTOM, s, FontId::proportional(11.0), c);
    }

    /// Value label with a dark background, offset from the projected point.
    pub fn value(&self, p: [f64; 3], s: &str, c: Color32) {
        let galley = self.painter.layout_no_wrap(s.to_string(), FontId::proportional(11.0), c);
        let pos = self.p(p) + Vec2::new(3.0, -3.0 - galley.size().y);
        let rect = Rect::from_min_size(pos, galley.size()).expand(1.5);
        self.painter.rect_filled(rect, 2.0, Color32::from_black_alpha(170));
        self.painter.galley(pos, galley, c);
    }

    /// Filled quad (for diagrams).
    pub fn quad(&self, q: [[f64; 3]; 4], fill: Color32) {
        let pts = q.iter().map(|&x| self.p(x)).collect();
        self.painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
    }

    /// Arrow ending at `tip`, coming from `tip - dir` (model units).
    pub fn arrow(&self, tip: [f64; 3], dir: [f64; 3], stroke: Stroke) {
        let tail = [tip[0] - dir[0], tip[1] - dir[1], tip[2] - dir[2]];
        let (a, b) = (self.p(tail), self.p(tip));
        self.painter.line_segment([a, b], stroke);
        let d = b - a;
        if d.length() > 1.0 {
            let u = d.normalized() * 7.0;
            let n = Vec2::new(-u.y, u.x) * 0.5;
            self.painter.add(Shape::convex_polygon(vec![b, b - u + n, b - u - n], stroke.color, Stroke::NONE));
        }
    }
}

/// Distance from point p to segment ab (screen space).
pub fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t).distance(p)
}

/// Number for labels in the drawing: few digits, scientific when tiny.
pub fn fmt_val(v: f64) -> String {
    let a = v.abs();
    if a == 0.0 {
        "0".into()
    } else if a >= 1000.0 {
        format!("{v:.0}")
    } else if a >= 1.0 {
        format!("{v:.2}")
    } else if a >= 0.01 {
        format!("{v:.3}")
    } else {
        format!("{v:.2e}")
    }
}
