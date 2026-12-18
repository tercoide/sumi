//! Con qué se dibuja el cuadro de una pestaña de Modelos, igual en sumi-designer y sumi-e: el sol, el fondo, los tintes
//! de la selección y el resaltado, la grilla de puntos y los ejes, y los uniformes y la oclusión ambiental de un cuadro.

use glam::{DMat4, DVec3};

use crate::camera;
use crate::render::{AoParams, GpuVertex, Mode, Uniforms};

/// El espacio del modelo detrás.
pub const BACKGROUND: [f32; 3] = [0.0, 0.0, 0.0];
/// Detrás, visto desde adentro (caminando): un cielo detrás de las ventanas.
pub const SKY: [f32; 3] = [0.50, 0.60, 0.72];
pub const SELECT_TINT: [f32; 4] = [1.0, 0.55, 0.1, 0.55];
pub const HOVER_TINT: [f32; 4] = [0.45, 0.8, 1.0, 0.18];
/// Lo que se ve a través (una parte en foco): caras pálidas, aristas medio desvanecidas.
pub const GHOST_TINT: [f32; 4] = [0.55, 0.6, 0.68, 0.4];

/// El sol fijo en el mundo, desde el noroeste (-X, -Z) a ~50 grados (`fModels.SunDirection`).
pub fn sun() -> [f32; 3] {
    let v = DVec3::new(-0.455, 0.766, -0.455).normalize();
    [v.x as f32, v.y as f32, v.z as f32]
}

/// Ayudas de la vista 3D de Gambas: el plano del dibujo (y = 0) como una grilla de puntos verdes alrededor del modelo
/// (`lo`, `hi`: su caja), cada 0,5 m (1 o 2 para los grandes), y los ejes por el origen, X rojo, Y verde, Z azul (como
/// los dibuja `fModels`). Los puntos van en la lista de triángulos y se dibujan como puntos.
pub fn helpers(lo: DVec3, hi: DVec3) -> (Vec<GpuVertex>, Vec<GpuVertex>) {
    let v = |p: [f32; 3], c: [f32; 4]| GpuVertex::from(&sumi_geom::Vertex { pos: p, normal: [0.0; 3], color: c, tex: 0, uv: [0.0; 2] });
    let r = ((hi - lo).length() * 0.75).clamp(10.0, 400.0);
    let c = (lo + hi) / 2.0;
    let step = if r > 150.0 {
        2.0
    } else if r > 60.0 {
        1.0
    } else {
        0.5
    };
    let green = [0.1, 0.75, 0.15, 1.0];
    let mut dots = Vec::new();
    let (x0, z0) = (((c.x - r) / step).floor() * step, ((c.z - r) / step).floor() * step);
    let n = (2.0 * r / step) as i32;
    for i in 0..=n {
        for j in 0..=n {
            dots.push(v([(x0 + i as f64 * step) as f32, 0.0, (z0 + j as f64 * step) as f32], green));
        }
    }
    let e = (r * 1.5) as f32;
    let axes = vec![
        v([-e, 0.0, 0.0], [0.85, 0.1, 0.1, 1.0]),
        v([e, 0.0, 0.0], [0.85, 0.1, 0.1, 1.0]),
        v([0.0, -e, 0.0], [0.1, 0.8, 0.1, 1.0]),
        v([0.0, e, 0.0], [0.1, 0.8, 0.1, 1.0]),
        v([0.0, 0.0, -e], [0.15, 0.25, 0.95, 1.0]),
        v([0.0, 0.0, e], [0.15, 0.25, 0.95, 1.0]),
    ];
    (dots, axes)
}

/// Un cuadro de la vista.
pub struct Frame {
    /// Proyección por vista.
    pub vp: DMat4,
    /// Sólo la proyección (la oclusión ambiental la necesita).
    pub proj: DMat4,
    pub mode: Mode,
    /// Una planta (vista desde arriba, sin luz, sin neblina ni oclusión ambiental).
    pub plan: bool,
    /// El ojo; caminando, lleva una luz más brillante.
    pub eye: DVec3,
    pub walking: bool,
    /// La distancia de la órbita (el radio de la oclusión ambiental crece con ella).
    pub distance: f64,
    /// Alturas dibujadas, (abajo, arriba): el corte de una planta.
    pub clip: (f64, f64),
    /// La caja del modelo (lo que es 3D), para la neblina y las sombras del sol.
    pub bounds: Option<(DVec3, DVec3)>,
    /// Qué tan opaco es lo que se ve a través.
    pub ghost_opacity: f32,
}

impl Frame {
    /// Los uniformes de la escena, la selección, el resaltado y lo que se ve a través.
    pub fn uniforms(&self) -> [Uniforms; 4] {
        self.uniforms_lit(sun(), 1.0)
    }

    /// Lo mismo con otro sol (un vector unitario hacia él) y la neblina por `haze_k` (la niebla de una escena).
    pub fn uniforms_lit(&self, light: [f32; 3], haze_k: f32) -> [Uniforms; 4] {
        let (eye, headlight) = match (self.plan, self.walking) {
            (true, _) => (DVec3::new(0.0, 1e4, 0.0), 0.0),
            (false, true) => (self.eye, 0.5f32),
            (false, false) => (self.eye, 0.12),
        };
        let extent = self.bounds.map(|(lo, hi)| (hi - lo).length()).unwrap_or(50.0).max(10.0);
        let haze = if self.plan { 0.0 } else { (0.6 / (extent * 3.0)) as f32 * haze_k };
        let eye_f = [eye.x as f32, eye.y as f32, eye.z as f32];
        let vp = camera::to_f32(self.vp);
        let c = (self.clip.0 as f32, self.clip.1 as f32);
        let alpha = if self.mode == Mode::XRay { 0.22 } else { 1.0 };
        let tx = matches!(self.mode, Mode::Textured | Mode::Rendered);
        // las sombras del sol: su vista sobre los límites del modelo (el PrepareShadows de Gambas)
        let shadow_vp = (self.mode == Mode::Shadows).then(|| {
            let (lo, hi) = self.bounds.unwrap_or((DVec3::splat(-10.0), DVec3::splat(10.0)));
            let (c0, r) = ((lo + hi) / 2.0, ((hi - lo).length() / 2.0).max(1.0));
            let l = DVec3::new(light[0] as f64, light[1] as f64, light[2] as f64);
            let view = DMat4::look_at_rh(c0 + l * (r * 2.0), c0, DVec3::Y);
            camera::to_f32(DMat4::orthographic_rh(-r, r, -r, r, r * 0.5, r * 3.5) * view)
        });
        let plan = self.plan;
        let scene = Uniforms::new(vp, light, c, plan, [0.0; 4], alpha)
            .with_textures(tx)
            .with_eye(eye_f, headlight, haze)
            .with_shadows(shadow_vp);
        let scene = match self.mode {
            Mode::Hidden => scene.with_lines(Some(BACKGROUND)),
            Mode::Wireframe => scene.with_lines(None),
            _ => scene,
        };
        [
            scene,
            Uniforms::new(vp, light, c, plan, SELECT_TINT, 1.0).with_textures(tx).with_eye(eye_f, headlight, haze),
            Uniforms::new(vp, light, c, plan, HOVER_TINT, 1.0).with_textures(tx).with_eye(eye_f, headlight, haze),
            Uniforms::new(vp, light, c, plan, GHOST_TINT, self.ghost_opacity).with_eye(eye_f, headlight, haze),
        ]
    }

    /// Oclusión ambiental: 3D, modos con luz; caminando un radio chico, desde lejos uno que crece con la distancia.
    pub fn ao(&self) -> AoParams {
        let mut ao = AoParams::default();
        if !self.plan && matches!(self.mode, Mode::Textured | Mode::Rendered | Mode::Shaded | Mode::Shadows) {
            let (radius, strength) =
                if self.walking { (0.5, 0.85) } else { ((self.distance * 0.02).clamp(0.3, 4.0), 0.7) };
            let c = self.proj.to_cols_array_2d();
            ao.proj = [c[0][0] as f32, c[1][1] as f32, c[2][2] as f32, c[3][2] as f32];
            ao.look = [strength, radius as f32, 0.0, 0.0];
        }
        ao
    }

    /// Detrás del modelo: caminando, un cielo (salvo en los modos de líneas).
    pub fn background(&self) -> [f32; 3] {
        if self.walking && !matches!(self.mode, Mode::Hidden | Mode::Wireframe) {
            SKY
        } else {
            BACKGROUND
        }
    }
}
