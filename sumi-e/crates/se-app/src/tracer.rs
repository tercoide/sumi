//! Ray tracing of a scene (`SceneTracer`, the Renders tab): a progressive path tracer on the CPU. The scene's triangles
//! go into a BVH; each pass adds one sample per pixel to an accumulation buffer and the picture shown is the average.
//! Shadows (the sun is a small disc), the sky's light, reflections of the metals and the light of what is emissive
//! all come from the same calculation.
//!
//! Uses each triangle's colour, its emissive glow and its metal / roughness. Not yet: the textures' maps, the
//! transparency of glass (it is left out), the normal maps, the fog.

use glam::Vec3;

#[derive(Clone)]
pub struct Tri {
    pub p: [Vec3; 3],
    pub n: [Vec3; 3],
    pub color: Vec3,
    pub emissive: Vec3,
    pub metal: f32,
    pub rough: f32,
}

#[derive(Clone, Copy)]
struct Node {
    lo: Vec3,
    hi: Vec3,
    /// A leaf: the first triangle in `order`; else the left child (the right is next to it).
    first: u32,
    /// Triangles in a leaf; 0 = an inner node.
    count: u32,
}

/// A lamp (an omni light): a point that shines on all sides, weaker with the square of the distance.
#[derive(Clone, Copy)]
pub struct Lamp {
    pub pos: Vec3,
    /// Colour times power, in the units of the sun's colour at one metre.
    pub color: Vec3,
    pub shadow: bool,
}

pub struct Scene {
    pub lamps: Vec<Lamp>,
    tris: Vec<Tri>,
    order: Vec<u32>,
    nodes: Vec<Node>,
}

/// A 360 degree photo behind the scene (the Environment's), as the GPU view has it: RGBA half floats.
pub struct Photo {
    pub px: std::sync::Arc<Vec<u16>>,
    pub w: u32,
    pub h: u32,
    /// Radians it is turned, the width covers, and its width / height; the height of eye level in it (0 = its top)
    pub turn: f32,
    pub span: f32,
    pub aspect: f32,
    pub horizon: f32,
    /// A factor on what it shows; linear colours (an EXR) or sRGB
    pub exposure: f32,
    pub linear: bool,
}

fn from_half(h: u16) -> f32 {
    let (s, e, m) = ((h >> 15) & 1, ((h >> 10) & 0x1f) as i32, (h & 0x3ff) as f32);
    let v = if e == 0 { m * 2f32.powi(-24) } else if e == 31 { 65504.0 } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) };
    if s == 1 { -v } else { v }
}

impl Photo {
    /// What the photo shows towards `d` (the same mapping as the view's `fs_env`: mirrored past its edges).
    fn at(&self, d: Vec3) -> Vec3 {
        let mirror = |x: f32| 1.0 - ((x - (x / 2.0).floor() * 2.0) - 1.0).abs();
        let mut u = (d.z.atan2(d.x) + self.turn) / self.span + 0.5;
        if self.span < 6.28 {
            u = mirror(u);
        }
        let v = mirror(self.horizon - d.y.clamp(-1.0, 1.0).asin() * self.aspect / self.span);
        let (x, y) = ((u.clamp(0.0, 1.0) * (self.w - 1) as f32), (v.clamp(0.0, 1.0) * (self.h - 1) as f32));
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w as usize - 1), (y0 + 1).min(self.h as usize - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let px = |x: usize, y: usize| {
            let i = (y * self.w as usize + x) * 4;
            Vec3::new(from_half(self.px[i]), from_half(self.px[i + 1]), from_half(self.px[i + 2]))
        };
        let c = px(x0, y0).lerp(px(x1, y0), fx).lerp(px(x0, y1).lerp(px(x1, y1), fx), fy);
        let c = if self.linear { c } else { Vec3::new(c.x.max(0.0).powf(2.2), c.y.max(0.0).powf(2.2), c.z.max(0.0).powf(2.2)) };
        (c * self.exposure).min(Vec3::splat(8.0))
    }
}

/// What lights it and what is behind.
#[derive(Clone)]
pub struct Light {
    /// A 360 degree photo: seen behind, and the light the sky gives
    pub photo: Option<std::sync::Arc<Photo>>,
    /// Towards the sun, unit.
    pub sun_dir: Option<Vec3>,
    pub sun_color: Vec3,
    pub sky_zenith: Vec3,
    pub sky_horizon: Vec3,
    /// How much the sky lights what is under it.
    pub sky_power: f32,
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub eye: Vec3,
    pub target: Vec3,
    /// Vertical field of view, radians.
    pub fov: f32,
}

struct Hit {
    t: f32,
    tri: u32,
    u: f32,
    v: f32,
}

fn tri_hit(t: &Tri, o: Vec3, d: Vec3, tmax: f32) -> Option<(f32, f32, f32)> {
    let e1 = t.p[1] - t.p[0];
    let e2 = t.p[2] - t.p[0];
    let pv = d.cross(e2);
    let det = e1.dot(pv);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let tv = o - t.p[0];
    let u = tv.dot(pv) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let qv = tv.cross(e1);
    let v = d.dot(qv) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let tt = e2.dot(qv) * inv;
    (tt > 1e-4 && tt < tmax).then_some((tt, u, v))
}

fn slab(lo: Vec3, hi: Vec3, o: Vec3, inv: Vec3, tmax: f32) -> bool {
    let t1 = (lo - o) * inv;
    let t2 = (hi - o) * inv;
    let tn = t1.min(t2).max_element();
    let tf = t1.max(t2).min_element();
    tn <= tf.min(tmax) && tf > 0.0
}

impl Scene {
    pub fn new(tris: Vec<Tri>) -> Scene {
        let n = tris.len();
        let mut s = Scene { lamps: Vec::new(), tris, order: (0..n as u32).collect(), nodes: Vec::new() };
        if n > 0 {
            s.nodes.push(Node { lo: Vec3::ZERO, hi: Vec3::ZERO, first: 0, count: 0 });
            s.build(0, 0, n);
        }
        s
    }

    fn centroid(&self, i: u32) -> Vec3 {
        let t = &self.tris[i as usize];
        (t.p[0] + t.p[1] + t.p[2]) / 3.0
    }

    fn build(&mut self, node: usize, from: usize, to: usize) {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        let (mut clo, mut chi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for k in from..to {
            let t = &self.tris[self.order[k] as usize];
            for p in t.p {
                lo = lo.min(p);
                hi = hi.max(p);
            }
            let c = self.centroid(self.order[k]);
            clo = clo.min(c);
            chi = chi.max(c);
        }
        if to - from <= 4 {
            self.nodes[node] = Node { lo, hi, first: from as u32, count: (to - from) as u32 };
            return;
        }
        let ext = chi - clo;
        let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
        let mut part: Vec<u32> = self.order[from..to].to_vec();
        part.sort_by(|a, b| self.centroid(*a)[axis].total_cmp(&self.centroid(*b)[axis]));
        self.order[from..to].copy_from_slice(&part);
        let mid = (from + to) / 2;
        let left = self.nodes.len();
        self.nodes.push(Node { lo, hi, first: 0, count: 0 });
        self.nodes.push(Node { lo, hi, first: 0, count: 0 });
        self.nodes[node] = Node { lo, hi, first: left as u32, count: 0 };
        self.build(left, from, mid);
        self.build(left + 1, mid, to);
    }

    fn closest(&self, o: Vec3, d: Vec3) -> Option<Hit> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut best: Option<Hit> = None;
        let mut tmax = f32::MAX;
        let mut stack = [0u32; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let n = self.nodes[stack[sp] as usize];
            if !slab(n.lo, n.hi, o, inv, tmax) {
                continue;
            }
            if n.count > 0 {
                for k in n.first..n.first + n.count {
                    let i = self.order[k as usize];
                    if let Some((t, u, v)) = tri_hit(&self.tris[i as usize], o, d, tmax) {
                        tmax = t;
                        best = Some(Hit { t, tri: i, u, v });
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = n.first;
                stack[sp + 1] = n.first + 1;
                sp += 2;
            }
        }
        best
    }

    fn occluded(&self, o: Vec3, d: Vec3) -> bool {
        self.closest(o, d).is_some()
    }
}

/// A small xorshift generator: fast and good enough for sampling.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(seed.wrapping_mul(2654435761).max(1))
    }
    pub fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / 16_777_216.0
    }
}

fn basis(n: Vec3) -> (Vec3, Vec3) {
    let a = if n.x.abs() > 0.9 { Vec3::Y } else { Vec3::X };
    let t = n.cross(a).normalize();
    (t, n.cross(t))
}

fn cosine(n: Vec3, rng: &mut Rng) -> Vec3 {
    let (u1, u2) = (rng.next(), rng.next());
    let r = u1.sqrt();
    let phi = 2.0 * std::f32::consts::PI * u2;
    let (t, b) = basis(n);
    (t * (r * phi.cos()) + b * (r * phi.sin()) + n * (1.0 - u1).max(0.0).sqrt()).normalize()
}

fn sky(l: &Light, d: Vec3) -> Vec3 {
    if let Some(p) = &l.photo {
        return p.at(d);
    }
    let h = d.y.clamp(0.0, 1.0).sqrt();
    let mut c = l.sky_horizon.lerp(l.sky_zenith, h);
    if d.y < 0.0 {
        c *= 0.5;
    }
    if let Some(s) = l.sun_dir {
        // the sun's disc, bright
        if d.dot(s) > 0.9995 {
            c += l.sun_color * 4.0;
        }
    }
    c
}

impl Scene {
    fn radiance(&self, mut o: Vec3, mut d: Vec3, l: &Light, rng: &mut Rng) -> Vec3 {
        let (mut through, mut col) = (Vec3::ONE, Vec3::ZERO);
        for depth in 0..4 {
            let Some(h) = self.closest(o, d) else {
                col += through * sky(l, d) * if depth == 0 { 1.0 } else { l.sky_power };
                break;
            };
            let t = &self.tris[h.tri as usize];
            let p = o + d * h.t;
            let mut n = (t.n[0] * (1.0 - h.u - h.v) + t.n[1] * h.u + t.n[2] * h.v).normalize_or_zero();
            if n == Vec3::ZERO {
                n = (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]).normalize_or_zero();
            }
            if n.dot(d) > 0.0 {
                n = -n;
            }
            col += through * t.emissive;
            // the sun: a shadow ray to a point of its disc
            if let Some(s) = l.sun_dir {
                let (a, b) = basis(s);
                let (r1, r2) = (rng.next() - 0.5, rng.next() - 0.5);
                let ls = (s + (a * r1 + b * r2) * 0.03).normalize();
                let c = n.dot(ls);
                if c > 0.0 && !self.occluded(p + n * 1e-3, ls) {
                    col += through * t.color * l.sun_color * c;
                }
            }
            for lamp in &self.lamps {
                let to = lamp.pos - p;
                let d2 = to.length_squared().max(0.01);
                let dist = d2.sqrt();
                let ld = to / dist;
                let c = n.dot(ld);
                if c <= 0.0 {
                    continue;
                }
                if lamp.shadow {
                    let o = p + n * 1e-3;
                    if self.closest(o, ld).is_some_and(|h| h.t < dist - 2e-3) {
                        continue;
                    }
                }
                col += through * t.color * lamp.color * (c / d2);
            }
            let origin = p + n * 1e-3;
            if rng.next() < t.metal {
                // a metal: the mirror direction, blurred by its roughness
                let r = d - n * 2.0 * d.dot(n);
                let blur = cosine(n, rng);
                d = (r * (1.0 - t.rough) + blur * t.rough).normalize();
                if d.dot(n) <= 0.0 {
                    d = r;
                }
                through *= t.color;
            } else {
                d = cosine(n, rng);
                through *= t.color;
            }
            o = origin;
            if through.max_element() < 0.02 {
                break;
            }
        }
        col
    }

    /// One sample per pixel of a `w` x `h` picture, as linear RGB, rows from `y0` to `y1`.
    fn rows(&self, cam: &Camera, l: &Light, w: usize, h: usize, y0: usize, y1: usize, pass: u32) -> Vec<f32> {
        let fwd = (cam.target - cam.eye).normalize();
        let right = fwd.cross(Vec3::Y).normalize_or_zero();
        let right = if right == Vec3::ZERO { Vec3::X } else { right };
        let up = right.cross(fwd);
        let th = (cam.fov / 2.0).tan();
        let aspect = w as f32 / h as f32;
        let mut out = vec![0.0f32; (y1 - y0) * w * 3];
        for y in y0..y1 {
            let mut rng = Rng::new((y as u32).wrapping_mul(7919).wrapping_add(pass.wrapping_mul(104729)).wrapping_add(1));
            for x in 0..w {
                let (jx, jy) = (rng.next(), rng.next());
                let sx = ((x as f32 + jx) / w as f32 * 2.0 - 1.0) * th * aspect;
                let sy = (1.0 - (y as f32 + jy) / h as f32 * 2.0) * th;
                let d = (fwd + right * sx + up * sy).normalize();
                let c = self.radiance(cam.eye, d, l, &mut rng);
                let i = ((y - y0) * w + x) * 3;
                // a firefly is cut: one very bright sample would stay for good
                let c = c.min(Vec3::splat(12.0));
                out[i] = c.x;
                out[i + 1] = c.y;
                out[i + 2] = c.z;
            }
        }
        out
    }

    /// One pass over the whole picture, in as many bands as threads.
    pub fn pass(&self, cam: &Camera, l: &Light, w: usize, h: usize, pass: u32) -> Vec<f32> {
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 16);
        let band = h.div_ceil(threads);
        let mut parts: Vec<Vec<f32>> = Vec::new();
        std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads)
                .filter(|t| t * band < h)
                .map(|t| {
                    let (y0, y1) = (t * band, ((t + 1) * band).min(h));
                    sc.spawn(move || self.rows(cam, l, w, h, y0, y1, pass))
                })
                .collect();
            for hnd in hs {
                parts.push(hnd.join().unwrap_or_default());
            }
        });
        parts.concat()
    }
}

/// The accumulated sum as 8-bit sRGB: the mean of `samples`, with a soft shoulder for what is brighter than white.
pub fn to_rgba(sum: &[f32], samples: u32) -> Vec<u8> {
    let k = 1.0 / samples.max(1) as f32;
    let tone = |x: f32| {
        let x = (x * k).max(0.0);
        let x = if x > 0.8 { 0.8 + (1.0 - (-(x - 0.8) * 3.0).exp()) * 0.2 } else { x };
        (x.powf(1.0 / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8
    };
    let mut out = Vec::with_capacity(sum.len() / 3 * 4);
    for p in sum.chunks_exact(3) {
        out.extend_from_slice(&[tone(p[0]), tone(p[1]), tone(p[2]), 255]);
    }
    out
}

/// Cleans the noise of the picture, keeping edges (`Denoise`): each pixel is the mean of its 5 x 5 neighbours weighted by how
/// near they are in colour, so a flat noisy area is smoothed and a border between two colours stays.
pub fn denoise(rgba: &mut [u8], w: usize, h: usize) {
    let src = rgba.to_vec();
    let at = |x: usize, y: usize, c: usize| src[(y * w + x) * 4 + c] as f32;
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            let mut wsum = 0.0;
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let (nx, ny) = (nx as usize, ny as usize);
                    let d: f32 = (0..3).map(|c| (at(nx, ny, c) - at(x, y, c)).powi(2)).sum();
                    let wt = (-d / (2.0 * 40.0 * 40.0)).exp() * (-((dx * dx + dy * dy) as f32) / 8.0).exp();
                    for c in 0..3 {
                        acc[c] += wt * at(nx, ny, c);
                    }
                    wsum += wt;
                }
            }
            for c in 0..3 {
                rgba[(y * w + x) * 4 + c] = (acc[c] / wsum).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: Vec3, emissive: Vec3) -> Vec<Tri> {
        let n = (b - a).cross(c - a).normalize();
        let mk = |p: [Vec3; 3]| Tri { p, n: [n; 3], color, emissive, metal: 0.0, rough: 1.0 };
        vec![mk([a, b, c]), mk([a, c, d])]
    }

    fn light() -> Light {
        Light { photo: None, sun_dir: Some(Vec3::new(0.0, 1.0, 0.0)), sun_color: Vec3::splat(2.0), sky_zenith: Vec3::new(0.4, 0.6, 0.9), sky_horizon: Vec3::splat(0.8), sky_power: 0.5 }
    }

    #[test]
    fn a_floor_is_lit_by_the_sun_and_a_box_over_it_throws_a_shadow() {
        // a floor 10 x 10 at y = 0 and a roof 2 x 2 at y = 1 over its middle
        let mut tris = quad(Vec3::new(-5.0, 0.0, -5.0), Vec3::new(-5.0, 0.0, 5.0), Vec3::new(5.0, 0.0, 5.0), Vec3::new(5.0, 0.0, -5.0), Vec3::splat(0.5), Vec3::ZERO);
        tris.extend(quad(Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, 1.0, 1.0), Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, 1.0, -1.0), Vec3::splat(0.5), Vec3::ZERO));
        let s = Scene::new(tris);
        let mut rng = Rng::new(1);
        let l = light();
        let mut avg = |x: f32| {
            let mut sum = Vec3::ZERO;
            for _ in 0..64 {
                // a ray down to the floor point (x, 0, 0), from between the floor and the roof
                sum += s.radiance(Vec3::new(x, 0.5, 0.0), Vec3::new(0.0, -1.0, 0.0), &l, &mut rng);
            }
            sum / 64.0
        };
        let sunny = avg(3.0);
        let shaded = avg(0.0);
        // under the roof it sees the roof (lit from above only by bounces): much darker than the open floor
        assert!(sunny.x > 0.7, "{sunny:?}");
        assert!(shaded.x < sunny.x * 0.8, "{shaded:?} {sunny:?}");
    }

    #[test]
    fn a_lamp_lights_the_floor_under_it_and_a_roof_shades_it() {
        let floor = quad(Vec3::new(-5.0, 0.0, -5.0), Vec3::new(-5.0, 0.0, 5.0), Vec3::new(5.0, 0.0, 5.0), Vec3::new(5.0, 0.0, -5.0), Vec3::splat(0.5), Vec3::ZERO);
        let lamp = Lamp { pos: Vec3::new(0.0, 2.0, 0.0), color: Vec3::splat(4.0), shadow: true };
        let l = Light { photo: None, sun_dir: None, sky_zenith: Vec3::ZERO, sky_horizon: Vec3::ZERO, ..light() };
        let mut s = Scene::new(floor.clone());
        s.lamps.push(lamp);
        let mut rng = Rng::new(3);
        let near = s.radiance(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0), &l, &mut rng);
        let far = s.radiance(Vec3::new(4.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0), &l, &mut rng);
        assert!(near.x > far.x * 2.0, "{near:?} {far:?}");
        // a roof between the lamp and the floor
        let mut tris = floor;
        tris.extend(quad(Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, 1.0, 1.0), Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, 1.0, -1.0), Vec3::splat(0.5), Vec3::ZERO));
        let mut s2 = Scene::new(tris);
        s2.lamps.push(lamp);
        let under = s2.radiance(Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.0, -1.0, 0.0), &l, &mut rng);
        assert!(under.x < near.x * 0.5, "{under:?}");
    }

    #[test]
    fn denoise_smooths_noise_and_keeps_an_edge() {
        // left half dark with noise, right half light with noise
        let (w, h) = (16, 8);
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let base = if x < 8 { 40 } else { 200 };
                let n = ((x * 7 + y * 13) % 5) as i32 * 4 - 8;
                let v = (base + n) as u8;
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let before: Vec<u8> = px.clone();
        denoise(&mut px, w, h);
        let spread = |p: &[u8], x0: usize| {
            let v: Vec<i32> = (0..h).flat_map(|y| (x0..x0 + 3).map(move |x| (y, x))).map(|(y, x)| p[(y * w + x) * 4] as i32).collect();
            v.iter().max().unwrap() - v.iter().min().unwrap()
        };
        assert!(spread(&px, 2) < spread(&before, 2));
        // the border is still a jump
        assert!(px[(3 * w + 9) * 4] as i32 - px[(3 * w + 6) * 4] as i32 > 120);
    }

    #[test]
    fn an_emitter_shines_and_the_image_converts() {
        let tris = quad(Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(-1.0, 1.0, 0.0), Vec3::ZERO, Vec3::new(1.0, 0.5, 0.0));
        let s = Scene::new(tris);
        let cam = Camera { eye: Vec3::new(0.0, 0.0, 4.0), target: Vec3::ZERO, fov: 0.8 };
        let l = Light { sun_dir: None, ..light() };
        let buf = s.pass(&cam, &l, 8, 8, 1);
        assert_eq!(buf.len(), 8 * 8 * 3);
        let mid = (4 * 8 + 4) * 3;
        assert!((buf[mid] - 1.0).abs() < 1e-3 && (buf[mid + 1] - 0.5).abs() < 1e-3, "{:?}", &buf[mid..mid + 3]);
        let px = to_rgba(&buf, 1);
        assert_eq!(px.len(), 8 * 8 * 4);
        assert_eq!(px[(4 * 8 + 4) * 4 + 3], 255);
    }
}
