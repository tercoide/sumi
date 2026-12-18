//! El lado GPU de la vista 3D: un color fuera de pantalla (MSAA, resuelto en una textura que muestra egui) y un destino de
//! profundidad, un pipeline para triángulos y uno para líneas, y tres juegos de búferes: lo que se muestra, la selección y
//! el elemento resaltado (dibujado otra vez encima con un tinte).

use bytemuck::{Pod, Zeroable};
use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use glam::Mat4;
use sumi_geom::Vertex;

const SAMPLES: u32 = 4;
// egui muestra una textura nativa tal cual: el shader escribe los valores sRGB él mismo
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// El mapa de sombras del sol, px por lado (Gambas: 4096 sobre los límites del modelo)
const SHADOW_SIZE: u32 = 4096;

/// Cómo dibuja la vista 3D las caras (`fModels.ViewModes`; las plantas siempre sombreadas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Cada superficie con su textura (proyectada desde los tres ejes, como el modo por omisión de Gambas), si no su color
    Textured,
    /// Como Textured, sin las aristas: las superficies solas, como una representación
    Rendered,
    Shaded,
    /// Colores y las sombras del sol (el modo sombras de Gambas)
    Shadows,
    /// Aristas, con las caras en el color de fondo ocultando lo que hay detrás
    Hidden,
    Wireframe,
    XRay,
}

/// El vértice en la GPU: 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuVertex {
    pos: [f32; 3],
    n: [i8; 4],
    c: [u8; 4],
    t: u32,
    uv: [f32; 2],
}

impl GpuVertex {
    /// La opacidad de la cara, de 0 a 1.
    pub fn set_alpha(&mut self, a: f32) {
        self.c[3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    /// Cuánto mueve el viento este vértice (metros a todo viento), de 0 a unos 16: nada en el pie, más arriba.
    pub fn with_sway(mut self, metres: f32) -> Self {
        self.n[3] = (metres / SWAY_STEP).round().clamp(0.0, 127.0) as i8;
        self
    }
}

/// Metros por paso del vaivén de un vértice (se guarda en el byte libre de la normal, como un snorm).
const SWAY_STEP: f32 = 0.125;

impl From<&Vertex> for GpuVertex {
    fn from(v: &Vertex) -> Self {
        let q = |f: f32| (f.clamp(-1.0, 1.0) * 127.0).round() as i8;
        let b = |f: f32| (f.clamp(0.0, 1.0) * 255.0).round() as u8;
        GpuVertex {
            pos: v.pos,
            n: [q(v.normal[0]), q(v.normal[1]), q(v.normal[2]), 0],
            c: [b(v.color[0]), b(v.color[1]), b(v.color[2]), b(v.color[3])],
            t: v.tex,
            uv: v.uv,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Uniforms {
    pub vp: [[f32; 4]; 4],
    pub light: [f32; 4],
    pub clip: [f32; 4],
    pub tint: [f32; 4],
    /// El ojo (xyz) y cuánta luz lleva (w: las vistas interiores)
    pub eye: [f32; 4],
    /// x: la densidad de la neblina (por metro), y: 1 = las sombras del sol, zw: sin uso
    pub look: [f32; 4],
    /// El viento sobre lo que se mece: x, y hacia dónde sopla (en el plano del suelo), z qué tan fuerte de 0 a 1 (0: nada se mueve), w las ráfagas
    pub wind: [f32; 4],
    /// La vista-proyección del sol (su mapa de sombras)
    pub shadow_vp: [[f32; 4]; 4],
    /// La inversa de `vp`, y la vista (x, y sus píxeles, z 1 = dos lado a lado): se llena al dibujar
    pub inv_vp: [[f32; 4]; 4],
    pub view: [f32; 4],
    /// Un plano [n, d]: lo que está detrás se corta (la vista en un espejo); cero: ninguno
    pub plane: [f32; 4],
}

impl Uniforms {
    /// Dónde está el ojo, la luz que lleva (0 afuera, cerca de 0,5 adentro) y la neblina (0: ninguna).
    pub fn with_eye(mut self, eye: [f32; 3], headlight: f32, haze: f32) -> Self {
        self.eye = [eye[0], eye[1], eye[2], headlight];
        self.look[0] = haze;
        self
    }

    /// Sombrea con el mapa de sombras del sol (su vista-proyección).
    pub fn with_shadows(mut self, vp: Option<Mat4>) -> Self {
        if let Some(vp) = vp {
            self.look[1] = 1.0;
            self.shadow_vp = vp.to_cols_array_2d();
        }
        self
    }

    /// Dibuja las caras con textura con sus texturas.
    pub fn with_textures(mut self, on: bool) -> Self {
        self.light[3] = if on { 1.0 } else { 0.0 };
        self
    }

    /// Aristas en colores claros sobre la vista oscura (alambre), o eso y las caras en el color de fondo
    /// (`background`: líneas ocultas).
    pub fn with_lines(mut self, background: Option<[f32; 3]>) -> Self {
        match background {
            Some(b) => {
                self.light[3] = 2.0;
                self.tint = [b[0], b[1], b[2], 0.0];
            }
            None => self.light[3] = 3.0,
        }
        self
    }

    pub fn new(
        vp: Mat4,
        light: [f32; 3],
        clip: (f32, f32),
        unlit: bool,
        tint: [f32; 4],
        alpha: f32,
    ) -> Self {
        Uniforms {
            vp: vp.to_cols_array_2d(),
            light: [light[0], light[1], light[2], 0.0],
            // texturas: las fija `with_textures`
            clip: [clip.0, clip.1, if unlit { 1.0 } else { 0.0 }, alpha],
            tint,
            eye: [0.0, 0.0, 0.0, 0.0],
            look: [0.0; 4],
            wind: [0.0; 4],
            shadow_vp: Mat4::IDENTITY.to_cols_array_2d(),
            inv_vp: Mat4::IDENTITY.to_cols_array_2d(),
            view: [0.0; 4],
            plane: [0.0; 4],
        }
    }
}

/// Cuántas texturas tiene la vista a la vez.
pub const MAX_TEXTURES: usize = 128;
/// El tamaño de cada textura en la GPU (reescalada a él), con sus mipmaps.
const TEX_SIZE: u32 = 512;

/// La colocación y el factor de color de una textura, como la lee el shader.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct TexParams {
    /// 1 / tamaño del mosaico, rotación (radianes), desplazamiento u, v
    pub place: [f32; 4],
    /// RGBA lineal
    pub factor: [f32; 4],
    /// Metálico, rugosidad, la escala del mapa de normales, 1 = tiene un mapa de normales
    pub pbr: [f32; 4],
    /// x: 1 = puesta sobre las UV de los vértices (el material propio de un Asset de malla) en lugar de desde los tres ejes;
    /// y: el alfa por debajo de esto se corta (`MASK`), 0 = no se corta; zw: sin uso
    pub uv: [f32; 4],
}

/// Una textura lista para subir: su mapa de color (sRGB, de cualquier tamaño; ninguno = el factor solo), su mapa de normales
/// (lineal, convención OpenGL) y sus parámetros.
pub struct TexImage {
    pub rgba: Option<image::RgbaImage>,
    pub normal: Option<image::RgbaImage>,
    pub params: TexParams,
}

/// Un conjunto de triángulos y líneas en la GPU.
#[derive(Default)]
pub struct Mesh {
    tris: Option<wgpu::Buffer>,
    lines: Option<wgpu::Buffer>,
    n_tris: u32,
    n_lines: u32,
    /// Cambia con cada subida
    gen: u64,
}

impl Mesh {
    pub fn upload(&mut self, device: &wgpu::Device, tris: &[GpuVertex], lines: &[GpuVertex]) {
        let mk = |data: &[GpuVertex], label| {
            (!data.is_empty()).then(|| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytemuck::cast_slice(data),
                    // (`patch_tris` escribe sobre partes de los triángulos)
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                })
            })
        };
        self.tris = mk(tris, "tris");
        self.lines = mk(lines, "lines");
        self.n_tris = tris.len() as u32;
        self.n_lines = lines.len() as u32;
        self.gen += 1;
    }

    /// Escribe vértices nuevos sobre los triángulos desde el vértice `start` en adelante (la misma cantidad que antes, p. ej.
    /// carteles girados hacia la cámara), sin enviar el resto otra vez.
    pub fn patch_tris(&mut self, queue: &wgpu::Queue, start: usize, data: &[GpuVertex]) {
        let Some(b) = &self.tris else { return };
        if start + data.len() > self.n_tris as usize {
            return;
        }
        let size = std::mem::size_of::<GpuVertex>() as u64;
        queue.write_buffer(b, start as u64 * size, bytemuck::cast_slice(data));
        self.gen += 1;
    }
}

struct Target {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    resolve: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// Lo que se muestra: la escena con su oclusión ambiental
    out: wgpu::TextureView,
    /// Su textura, para leer la imagen de vuelta (capturas)
    out_tex: wgpu::Texture,
    /// La oclusión antes de desenfocarla
    ao_tex: wgpu::TextureView,
    ao_group: wgpu::BindGroup,
    comp_group: wgpu::BindGroup,
    /// La profundidad del paso previo (OpenGL)
    single: Option<wgpu::TextureView>,
}

/// Los parámetros de la oclusión ambiental: la proyección (su escala en x e y, y lo que convierte profundidad en distancia)
/// y qué tan fuerte es (0: apagada, la escena copiada tal cual).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct AoParams {
    /// P00, P11, P22, P32 de una proyección en perspectiva
    pub proj: [f32; 4],
    /// fuerza (0..1), radio m, _, _
    pub look: [f32; 4],
}

pub struct Renderer {
    /// El paso de sólo profundidad de OpenGL para la oclusión (`gl_source`); ninguno en otros lados, que lee la profundidad propia de la vista
    prepass: Option<wgpu::RenderPipeline>,
    ao_pipeline: wgpu::RenderPipeline,
    ao_layout: wgpu::BindGroupLayout,
    comp_pipeline: wgpu::RenderPipeline,
    comp_layout: wgpu::BindGroupLayout,
    ao_uniform: wgpu::Buffer,
    tri: wgpu::RenderPipeline,
    xray: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    /// Las llamas: cuadrados de cara a la cámara, con luz sumada a través de ellos (`fs_fire`)
    fire_pipeline: wgpu::RenderPipeline,
    fire_uniform: wgpu::Buffer,
    fire_group: wgpu::BindGroup,
    fire_verts: Option<wgpu::Buffer>,
    fire_n: u32,
    /// El pasto: briznas desde su número de instancia sobre un área (`vs_grass`)
    grass_pipeline: wgpu::RenderPipeline,
    grass_uniform: wgpu::Buffer,
    grass_mask: wgpu::Texture,
    grass_group: wgpu::BindGroup,
    grass_n: u32,
    grass_state: Vec<f32>,
    /// Lo que hay detrás de la escena: un cielo o una foto de 360 grados (`fs_env`)
    env_pipeline: wgpu::RenderPipeline,
    env_uniform: wgpu::Buffer,
    env_photo: wgpu::Texture,
    env_group: wgpu::BindGroup,
    env: Option<Environment>,
    env_photo_id: u64,
    env_layout: wgpu::BindGroupLayout,
    env_sampler: wgpu::Sampler,
    capture: Capture,
    refl: Option<Reflections>,
    /// Los espejos planos: planos [n, d] con n . p + d = 0
    mirror_planes: Vec<[f32; 4]>,
    refl_gen: u64,
    tex_gen: u64,
    shadow_map: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_uniform: wgpu::Buffer,
    shadow_group: wgpu::BindGroup,
    /// El mapa de sombras se dibuja otra vez antes del próximo cuadro (la escena cambió)
    pub shadow_dirty: bool,
    /// Una malla o textura cambió desde la última imagen: dibujar otra vez aunque la cámara no se haya movido
    pub fresh: bool,
    /// Las caras de la escena sin sus aristas, sea cual sea el modo (una representación)
    pub no_edges: bool,
    /// La oclusión ambiental de la próxima imagen (fuerza 0: ninguna)
    pub ao: AoParams,
    /// Con qué se dibujó la última imagen (uniformes, tamaño, modo...): lo mismo otra vez la reutiliza
    last: Vec<u8>,
    uniforms: [wgpu::Buffer; 4],
    groups: [wgpu::BindGroup; 4],
    /// Los del ojo derecho: uniformes y sus grupos (VR lado a lado)
    uniforms_r: [wgpu::Buffer; 4],
    groups_r: [wgpu::BindGroup; 4],
    /// Lado a lado: los uniformes del ojo derecho; la imagen son dos vistas, la izquierda con el `u` de `draw`
    pub stereo: Option<[Uniforms; 4]>,
    tex_layout: wgpu::BindGroupLayout,
    tex_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    tex_params: wgpu::Buffer,
    target: Option<Target>,
    pub texture: Option<egui::TextureId>,
    /// La grilla de puntos del plano de dibujo y los ejes (sólo 3D)
    pub helpers: Mesh,
    point: wgpu::RenderPipeline,
    pub scene: Mesh,
    pub selected: Mesh,
    /// Lo que se ve a través cuando una instalación está en foco (dibujado transparente sobre el resto)
    pub ghost: Mesh,
    /// Vidrio y todo lo que tiene transparencia propia: transparente sobre la escena
    pub glass: Mesh,
    pub hovered: Mesh,
}

/// Capas de un arreglo de texturas de `n` imágenes. El backend OpenGL de wgpu adivina el tipo de textura por la cuenta (una
/// capa: una 2D común; seis o un múltiplo, cuadradas: mapas cúbicos), y entonces el shader lee negro: nunca esos.
fn array_layers(n: usize) -> u32 {
    let n = n.max(2) as u32;
    if n % 6 == 0 { n + 1 } else { n }
}

/// El shader para OpenGL. El backend de wgpu allí no puede leer una textura multimuestreada (la hace una 2D común) y GLSL
/// no tiene `textureLoad` de una de profundidad: la oclusión lee una profundidad propia, una muestra, como flotantes.
fn gl_source(wgsl: &str) -> String {
    wgsl.replace("var ao_depth: texture_depth_multisampled_2d;", "var ao_depth: texture_2d<f32>;")
        .replace("return textureLoad(ao_depth, q, 0); }", "return textureLoad(ao_depth, q, 0).x; }")
}

/// La caja de la escena, para los reflejos (`SceneRenderer.EnvBox`): las superficies brillantes muestran lo que se vio desde
/// la cámara, movido a esta caja.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Reflections {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// A lo sumo cuántos espejos planos, el lado de sus mapas y sus niveles de mip (`MAX_MIRRORS`, `PLANAR_LODS`)
pub const MIRRORS: usize = 3;
const PLANAR: u32 = 1024;
const PLANAR_LODS: u32 = 6;

/// El lado de las caras de la captura, y sus niveles de mip (cuanto más rugoso, más borroso).
const CAPTURE: u32 = 256;
const CAPTURE_LODS: u32 = 9;

/// El cubo en que se captura la escena, sus caras, y lo que dibuja en él.
#[allow(dead_code)]
struct Capture {
    cube: wgpu::Texture,
    view: wgpu::TextureView,
    dummy: wgpu::TextureView,
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    faces: Vec<wgpu::TextureView>,
    uniforms: Vec<wgpu::Buffer>,
    groups: Vec<wgpu::BindGroup>,
    /// La vista de ello de las superficies brillantes: dónde, la caja
    buffer: wgpu::Buffer,
    blit: wgpu::RenderPipeline,
    /// [cara][nivel]: de qué se hace cada nivel, y adónde va
    blit_from: Vec<Vec<wgpu::BindGroup>>,
    blit_to: Vec<Vec<wgpu::TextureView>>,
    /// Los mapas de los espejos: la escena vista en cada plano (una capa cada uno, con mips)
    planar_view: wgpu::TextureView,
    planar_dummy: wgpu::TextureView,
    planar_msaa: wgpu::TextureView,
    planar_depth: wgpu::TextureView,
    planar_faces: Vec<wgpu::TextureView>,
    planar_uniforms: Vec<wgpu::Buffer>,
    planar_groups: Vec<wgpu::BindGroup>,
    planar_buffer: wgpu::Buffer,
    planar_off: wgpu::Buffer,
    planar_blit_from: Vec<Vec<wgpu::BindGroup>>,
    planar_blit_to: Vec<Vec<wgpu::TextureView>>,
    ready: std::cell::Cell<bool>,
    at: std::cell::Cell<Option<glam::Vec3>>,
    key: std::cell::RefCell<Vec<u8>>,
}

/// Lo que hay detrás de una escena (`Environment.EnvKind`): un cielo con nubes, o una foto de 360 grados.
#[derive(Clone, Debug)]
pub struct Environment {
    /// 1 un cielo, 2 una foto
    pub kind: u32,
    /// Radianes que se gira la foto
    pub turn: f32,
    /// Radianes que cubre el ancho de la foto (2 pi: todo alrededor)
    pub span: f32,
    /// El ancho / alto de la foto
    pub aspect: f32,
    /// La altura en la foto a la altura de los ojos, 0 = su borde superior
    pub horizon: f32,
    pub clouds: f32,
    /// Un factor (2 a los pasos de exposición)
    pub exposure: f32,
    /// Los colores de la foto son lineales (un EXR) y pueden pasar de 1
    pub linear: bool,
    /// Hacia el sol
    pub sun: [f32; 3],
    /// 0 de día, 0,6 al atardecer, 1 de noche
    pub night: f32,
    /// La foto: RGBA como medios flotantes (`PHOTO_SIDE` de ancho como máximo), con un número que cambia con la imagen
    pub photo: Option<(std::sync::Arc<Vec<u16>>, u32, u32, u64)>,
}

/// La textura de la foto: esta cantidad de píxeles de ancho y la mitad de alto, como máximo.
pub const PHOTO_SIDE: u32 = 4096;

/// El lado de la máscara del pasto (`SceneLook.GRASS_MASK`).
pub const GRASS_MASK: u32 = 512;
/// El máximo de briznas que dibuja una vista (`SceneRenderer.GRASS_MAX`): sobre un área mayor quedan más separadas.
const GRASS_MAX: f32 = 600_000.0;

/// El pasto de una escena: su área, y dónde no crece nada.
#[derive(Clone, Debug)]
pub struct Grass {
    /// x0, z0, x1, z1
    pub area: [f32; 4],
    pub ground_y: f32,
    /// Briznas por metro cuadrado cerca de la cámara
    pub density: f32,
    pub height: f32,
    /// Metros en que se ralea en el borde del área (0: no lo hace)
    pub edge_fade: f32,
    /// Colores lineales
    pub color: [f32; 3],
    pub ground: [f32; 3],
    /// Dónde no crece: `GRASS_MASK` al cuadrado en bytes (distinto de cero = cubierto) sobre [x0, z0, x1, z1]
    pub mask: Option<(Vec<u8>, [f32; 4])>,
    /// Otro número cuando la máscara es otra imagen
    pub mask_id: u32,
}

/// El máximo de fuegos que dibuja una vista.
pub const MAX_FIRES: usize = 32;

/// Un fuego: dónde está su pie, el radio del pie, qué altura alcanzan las llamas, y un número para que dos fuegos no bailen juntos.
#[derive(Clone, Copy, Debug)]
pub struct Fire {
    pub base: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub seed: f32,
}

impl Renderer {
    /// Lo que hay detrás de la escena, o nada (el color de fondo). La vista se dibuja otra vez sólo si cambió.
    pub fn set_environment(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, e: Option<&Environment>) {
        let same = match (&self.env, e) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.kind == b.kind && a.turn == b.turn && a.span == b.span && a.aspect == b.aspect && a.horizon == b.horizon && a.clouds == b.clouds
                    && a.exposure == b.exposure && a.linear == b.linear && a.sun == b.sun && a.night == b.night
                    && a.photo.as_ref().map(|p| p.3) == b.photo.as_ref().map(|p| p.3)
            }
            _ => false,
        };
        if same {
            return;
        }
        if let Some(p) = e.and_then(|e| e.photo.as_ref()) {
            if p.3 != self.env_photo_id {
                let (w, h) = (p.1, p.2);
                self.env_photo = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("360 photo"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &self.env_photo, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    bytemuck::cast_slice(&p.0),
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 8), rows_per_image: Some(h) },
                    wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                );
                self.env_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("environment"),
                    layout: &self.env_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 3, resource: self.env_uniform.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&self.env_photo.create_view(&Default::default())) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.env_sampler) },
                    ],
                });
                self.env_photo_id = p.3;
            }
        }
        self.env = e.cloned();
        self.fresh = true;
    }

    /// La caja de la escena, si sus superficies brillantes han de reflejar lo que las rodea (la escena vista desde la cámara).
    pub fn set_reflections(&mut self, r: Option<Reflections>) {
        if r != self.refl {
            self.refl = r;
            self.refl_gen += 1;
            self.fresh = true;
        }
    }

    /// Los espejos planos de la escena: planos [nx, ny, nz, d] con n . p + d = 0, el mayor primero; a lo sumo `MIRRORS`.
    pub fn set_mirrors(&mut self, planes: &[[f32; 4]]) {
        let planes = &planes[..planes.len().min(MIRRORS)];
        if planes != self.mirror_planes.as_slice() {
            self.mirror_planes = planes.to_vec();
            self.refl_gen += 1;
            self.fresh = true;
        }
    }

    /// La escena vista en cada espejo: desde el ojo reflejado en su plano, cortada en él (`DrawMirrors`), con mips.
    fn draw_mirrors(&self, rs: &egui_wgpu::RenderState, enc: &mut wgpu::CommandEncoder, u0: &Uniforms, background: [f32; 3], draw_env: bool) {
        use glam::{Vec3, Vec4};
        let Some(tris) = &self.scene.tris else { return };
        let eye = Vec3::new(u0.eye[0], u0.eye[1], u0.eye[2]);
        for (i, pl) in self.mirror_planes.iter().enumerate() {
            let (n, d) = (Vec3::new(pl[0], pl[1], pl[2]), pl[3]);
            let side = n.dot(eye) + d;
            if side.abs() < 1e-4 {
                continue;
            }
            // el reflejo en el plano
            let r = Mat4::from_cols(
                Vec4::new(1.0 - 2.0 * n.x * n.x, -2.0 * n.x * n.y, -2.0 * n.x * n.z, 0.0),
                Vec4::new(-2.0 * n.x * n.y, 1.0 - 2.0 * n.y * n.y, -2.0 * n.y * n.z, 0.0),
                Vec4::new(-2.0 * n.x * n.z, -2.0 * n.y * n.z, 1.0 - 2.0 * n.z * n.z, 0.0),
                Vec4::new(-2.0 * d * n.x, -2.0 * d * n.y, -2.0 * d * n.z, 1.0),
            );
            let vp = Mat4::from_cols_array_2d(&u0.vp) * r;
            let e = r.transform_point3(eye);
            let mut fu = *u0;
            fu.vp = vp.to_cols_array_2d();
            fu.inv_vp = vp.inverse().to_cols_array_2d();
            fu.eye = [e.x, e.y, e.z, u0.eye[3]];
            fu.view = [PLANAR as f32, PLANAR as f32, 0.0, 0.0];
            fu.tint = [0.0; 4];
            let s = side.signum();
            fu.plane = [n.x * s, n.y * s, n.z * s, d * s - 0.002];
            rs.queue.write_buffer(&self.capture.planar_uniforms[i], 0, bytemuck::bytes_of(&fu));
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mirror"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.capture.planar_msaa,
                    depth_slice: None,
                    resolve_target: Some(&self.capture.planar_faces[i]),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: background[0] as f64, g: background[1] as f64, b: background[2] as f64, a: 1.0 }), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.capture.planar_depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.capture.planar_groups[i], &[]);
            pass.set_bind_group(1, &self.tex_group, &[]);
            pass.set_bind_group(2, &self.env_group, &[]);
            if draw_env {
                pass.set_pipeline(&self.env_pipeline);
                pass.set_bind_group(2, &self.env_group, &[]);
                pass.draw(0..3, 0..1);
            }
            pass.set_pipeline(&self.tri);
            pass.set_vertex_buffer(0, tris.slice(..));
            pass.draw(0..self.scene.n_tris, 0..1);
            if let Some(b) = &self.glass.tris {
                pass.set_pipeline(&self.xray);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..self.glass.n_tris, 0..1);
            }
            drop(pass);
            for l in 0..(PLANAR_LODS - 1) as usize {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mirror mips"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.capture.planar_blit_to[i][l], depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.capture.blit);
                pass.set_bind_group(0, &self.capture.planar_blit_from[i][l], &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }

    /// La escena en las seis caras del cubo, desde la cámara (`DrawCapture`), y sus mips.
    fn capture(&self, rs: &egui_wgpu::RenderState, enc: &mut wgpu::CommandEncoder, u0: &Uniforms, background: [f32; 3], draw_env: bool) {
        use glam::Vec3;
        let Some(r) = self.refl else { return };
        let c = Vec3::new(u0.eye[0], u0.eye[1], u0.eye[2]);
        let (lo, hi) = (Vec3::from(r.min), Vec3::from(r.max));
        let radius = ((hi - lo).length() / 2.0).max(1.0);
        let mut key: Vec<u8> = Vec::new();
        key.extend_from_slice(&self.scene.gen.to_le_bytes());
        key.extend_from_slice(&self.glass.gen.to_le_bytes());
        key.extend_from_slice(&self.grass_n.to_le_bytes());
        key.extend_from_slice(&self.refl_gen.to_le_bytes());
        key.extend_from_slice(&self.tex_gen.to_le_bytes());
        key.extend_from_slice(&self.env_photo_id.to_le_bytes());
        key.push(draw_env as u8);
        key.extend_from_slice(bytemuck::cast_slice(&u0.light));
        key.extend_from_slice(bytemuck::cast_slice(&background));
        if let Some(e) = &self.env {
            key.extend_from_slice(bytemuck::cast_slice(&[e.turn, e.span, e.horizon, e.clouds, e.exposure, e.night, e.sun[0], e.sun[1], e.sun[2]]));
        }
        let far_enough = self.capture.at.get().is_none_or(|p| p.distance(c) > radius / 2.0);
        if !far_enough && key == *self.capture.key.borrow() {
            return;
        }
        let Some(tris) = &self.scene.tris else { return };
        let far = radius * 20.0 + 100.0;
        let proj = Mat4::perspective_rh(std::f32::consts::FRAC_PI_2, 1.0, 0.05, far);
        // cada cara: adónde mira, su derecha y arriba, como se lee un mapa cúbico
        let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
        let faces = [(x, -z, y), (-x, z, y), (y, x, -z), (-y, x, z), (z, x, y), (-z, -x, y)];
        for (f, (fwd, right, up)) in faces.into_iter().enumerate() {
            let view = Mat4::from_cols(
                glam::Vec4::new(right.x, up.x, -fwd.x, 0.0),
                glam::Vec4::new(right.y, up.y, -fwd.y, 0.0),
                glam::Vec4::new(right.z, up.z, -fwd.z, 0.0),
                glam::Vec4::new(-right.dot(c), -up.dot(c), fwd.dot(c), 1.0),
            );
            let vp = proj * view;
            let mut fu = *u0;
            fu.vp = vp.to_cols_array_2d();
            fu.inv_vp = vp.inverse().to_cols_array_2d();
            fu.view = [CAPTURE as f32, CAPTURE as f32, 0.0, 0.0];
            fu.tint = [0.0; 4];
            rs.queue.write_buffer(&self.capture.uniforms[f], 0, bytemuck::bytes_of(&fu));
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("capture"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.capture.msaa,
                    depth_slice: None,
                    resolve_target: Some(&self.capture.faces[f]),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: background[0] as f64, g: background[1] as f64, b: background[2] as f64, a: 1.0 }), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.capture.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.capture.groups[f], &[]);
            pass.set_bind_group(1, &self.tex_group, &[]);
            pass.set_bind_group(2, &self.env_group, &[]);
            if draw_env {
                pass.set_pipeline(&self.env_pipeline);
                pass.set_bind_group(2, &self.env_group, &[]);
                pass.draw(0..3, 0..1);
            }
            pass.set_pipeline(&self.tri);
            pass.set_vertex_buffer(0, tris.slice(..));
            pass.draw(0..self.scene.n_tris, 0..1);
            // el vidrio, transparente, y el pasto (las llamas miran a la cámara: no van en una captura)
            if let Some(b) = &self.glass.tris {
                pass.set_pipeline(&self.xray);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..self.glass.n_tris, 0..1);
            }
            if self.grass_n > 0 {
                pass.set_pipeline(&self.grass_pipeline);
                pass.set_bind_group(2, &self.grass_group, &[]);
                pass.draw(0..7, 0..self.grass_n);
            }
        }
        // los niveles de cada cara, cada uno la mitad del anterior
        for f in 0..6 {
            for l in 0..(CAPTURE_LODS - 1) as usize {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("capture mips"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.capture.blit_to[f][l], depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.capture.blit);
                pass.set_bind_group(0, &self.capture.blit_from[f][l], &[]);
                pass.draw(0..3, 0..1);
            }
        }
        self.capture.ready.set(true);
        self.capture.at.set(Some(c));
        *self.capture.key.borrow_mut() = key;
    }

    /// El pasto de los próximos dibujos, o ninguno. La vista se dibuja otra vez sólo si cambió.
    pub fn set_grass(&mut self, queue: &wgpu::Queue, g: Option<&Grass>) {
        let Some(g) = g else {
            if self.grass_n != 0 {
                self.grass_n = 0;
                self.grass_state.clear();
                self.fresh = true;
            }
            return;
        };
        let (w, d) = (g.area[2] - g.area[0], g.area[3] - g.area[1]);
        let mut spacing = 1.0 / g.density.max(1.0).sqrt();
        if w * d / (spacing * spacing) > GRASS_MAX {
            spacing = (w * d / GRASS_MAX).sqrt();
        }
        let columns = (w / spacing).ceil().max(1.0);
        let rows = (d / spacing).ceil().max(1.0);
        let mb = g.mask.as_ref().map_or([0.0; 4], |m| [m.1[0], m.1[1], 1.0 / (m.1[2] - m.1[0]), 1.0 / (m.1[3] - m.1[1])]);
        let data: Vec<f32> = vec![
            g.area[0], g.area[1], w, d,
            columns, spacing, g.ground_y, g.height,
            g.edge_fade, g.mask.is_some() as u8 as f32, g.mask_id as f32, 0.0,
            mb[0], mb[1], mb[2], mb[3],
            g.color[0], g.color[1], g.color[2], 0.0,
            g.ground[0], g.ground[1], g.ground[2], 0.0,
        ];
        let n = (columns * rows) as u32;
        if n == self.grass_n && data == self.grass_state {
            return;
        }
        queue.write_buffer(&self.grass_uniform, 0, bytemuck::cast_slice(&data));
        if let Some((px, _)) = &g.mask {
            if px.len() == (GRASS_MASK * GRASS_MASK) as usize {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &self.grass_mask, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    px,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(GRASS_MASK), rows_per_image: Some(GRASS_MASK) },
                    wgpu::Extent3d { width: GRASS_MASK, height: GRASS_MASK, depth_or_array_layers: 1 },
                );
            }
        }
        self.grass_n = n;
        self.grass_state = data;
        self.fresh = true;
    }

    /// Los fuegos de los próximos dibujos: un cuadrado para cada uno, de cara a la cámara (`right`, `up`: sus ejes en el mundo). La vista
    /// se dibuja otra vez, pues las llamas se mueven; llamar con ninguno para borrarlos.
    pub fn set_fires(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, fires: &[Fire], right: [f32; 3], up: [f32; 3]) {
        let fires = &fires[..fires.len().min(MAX_FIRES)];
        self.fire_n = (fires.len() * 6) as u32;
        if fires.is_empty() {
            return;
        }
        let mut data = vec![[0.0f32; 4]; MAX_FIRES * 2];
        let mut verts = Vec::with_capacity(fires.len() * 6);
        for (k, f) in fires.iter().enumerate() {
            data[k * 2] = [f.base[0], f.base[1], f.base[2], f.radius];
            data[k * 2 + 1] = [f.height, f.seed, 0.0, 0.0];
            let c = [f.base[0], f.base[1] + f.height / 2.0, f.base[2]];
            let reach = (f.radius * f.radius + f.height * f.height / 4.0).sqrt() * 1.05;
            let corner = |x: f32, y: f32| GpuVertex {
                pos: [c[0] + (right[0] * x + up[0] * y) * reach, c[1] + (right[1] * x + up[1] * y) * reach, c[2] + (right[2] * x + up[2] * y) * reach],
                n: [0, 0, 0, 0],
                c: [255; 4],
                t: k as u32,
                uv: [0.0; 2],
            };
            let (a, b, c2, d) = (corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0));
            verts.extend([a, b, c2, a, c2, d]);
        }
        queue.write_buffer(&self.fire_uniform, 0, bytemuck::cast_slice(&data));
        self.fire_verts = Some(wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor { label: Some("fire quads"), contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX },
        ));
        self.fresh = true;
    }

    pub fn new(device: &wgpu::Device) -> Self {
        let gl = device.adapter_info().backend == wgpu::Backend::Gl;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sumi"),
            source: wgpu::ShaderSource::Wgsl(if gl { gl_source(include_str!("shader.wgsl")).into() } else { include_str!("shader.wgsl").into() }),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("u"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::Cube, multisampled: false },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("textures"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let env_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("environment"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sumi"),
            bind_group_layouts: &[Some(&bgl), Some(&tex_layout), Some(&env_bgl)],
            immediate_size: 0,
        });
        let attrs =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Unorm8x4, 3 => Uint32, 4 => Float32x2];
        let vbl = Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attrs,
        });
        let pipeline = |topology, fs: &str, bias: i32, write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&vbl),
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    // las caras un poco detrás de sus aristas
                    bias: wgpu::DepthBiasState {
                        constant: bias,
                        slope_scale: if bias > 0 { 1.0 } else { 0.0 },
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let tri = pipeline(wgpu::PrimitiveTopology::TriangleList, "fs_tri", 2, true);
        // Rayos X: caras transparentes que no ocultan nada
        let xray = pipeline(wgpu::PrimitiveTopology::TriangleList, "fs_tri", 2, false);
        let line = pipeline(wgpu::PrimitiveTopology::LineList, "fs_line", 0, true);
        let point = pipeline(wgpu::PrimitiveTopology::PointList, "fs_line", 0, true);
        let fire_layout_bg = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fires"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let fire_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sumi fire"),
            bind_group_layouts: &[Some(&bgl), Some(&tex_layout), Some(&fire_layout_bg)],
            immediate_size: 0,
        });
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let fire_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fire"),
            layout: Some(&fire_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: std::slice::from_ref(&vbl) },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_fire"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR,
                    blend: Some(wgpu::BlendState { color: add, alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add } }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let fire_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fires"),
            size: (MAX_FIRES * 32) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fire_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fires"),
            layout: &fire_layout_bg,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: fire_uniform.as_entire_binding() }],
        });
        let grass_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grass"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
            ],
        });
        let grass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sumi grass"),
            bind_group_layouts: &[Some(&bgl), Some(&tex_layout), Some(&grass_bgl)],
            immediate_size: 0,
        });
        let grass_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grass"),
            layout: Some(&grass_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_grass"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_grass"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let grass_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grass"),
            size: 6 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let grass_mask = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("grass mask"),
            size: wgpu::Extent3d { width: GRASS_MASK, height: GRASS_MASK, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let grass_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("grass"),
            layout: &grass_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 1, resource: grass_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&grass_mask.create_view(&Default::default())) },
            ],
        });
        let env_layout_p = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sumi environment"),
            bind_group_layouts: &[Some(&bgl), Some(&tex_layout), Some(&env_bgl)],
            immediate_size: 0,
        });
        let env_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("environment"),
            layout: Some(&env_layout_p),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_env"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let env_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("environment"),
            size: 2 * 64 + 4 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let env_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("360 photo"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let env_photo = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("360 photo"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let env_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("environment"),
            layout: &env_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 3, resource: env_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&env_photo.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&env_sampler) },
            ],
        });
        let prepass = gl.then(|| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("ao depth"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&vbl),
                },
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_depth"),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        // la captura de la escena, que reflejan las superficies brillantes
        let cube = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("reflections"),
            size: wgpu::Extent3d { width: CAPTURE, height: CAPTURE, depth_or_array_layers: 6 },
            mip_level_count: CAPTURE_LODS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let cube_view = cube.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::Cube), ..Default::default() });
        let dummy = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("no reflections"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 6 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::Cube), ..Default::default() });
        let refl_buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("reflections"), size: 48, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let refl_off = device.create_buffer(&wgpu::BufferDescriptor { label: Some("no reflections"), size: 48, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let cube_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("reflections"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        // los mapas de los espejos planos
        let planar = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mirrors"),
            size: wgpu::Extent3d { width: PLANAR, height: PLANAR, depth_or_array_layers: MIRRORS as u32 },
            mip_level_count: PLANAR_LODS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let planar_view = planar.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let planar_dummy = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("no mirrors"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: MIRRORS as u32 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let planar_buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("mirrors"), size: 64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let planar_off = device.create_buffer(&wgpu::BufferDescriptor { label: Some("no mirrors"), size: 64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let mk = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("u"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let uniforms = [mk(), mk(), mk(), mk()];
        let group_with = |b: &wgpu::Buffer, cube: &wgpu::TextureView, refl: &wgpu::Buffer, pl: &wgpu::TextureView, mir: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("u"),
                layout: &bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: b.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(cube) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&cube_sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: refl.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(pl) },
                    wgpu::BindGroupEntry { binding: 8, resource: mir.as_entire_binding() },
                ],
            })
        };
        let group = |b: &wgpu::Buffer| group_with(b, &cube_view, &refl_buffer, &planar_view, &planar_buffer);
        let groups = [
            group(&uniforms[0]),
            group(&uniforms[1]),
            group(&uniforms[2]),
            group(&uniforms[3]),
        ];
        let uniforms_r = [mk(), mk(), mk(), mk()];
        let groups_r = [group(&uniforms_r[0]), group(&uniforms_r[1]), group(&uniforms_r[2]), group(&uniforms_r[3])];
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("textures"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let tex_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("texture params"),
            size: (MAX_TEXTURES * std::mem::size_of::<TexParams>()) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // el mapa de sombras del sol: se dibuja otra vez sólo cuando cambia la escena (el PrepareShadows de Gambas)
        let shadow_map = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("shadow map"),
                size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: std::slice::from_ref(&vbl),
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 3, slope_scale: 2.5, clamp: 0.0 },
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let ao_sample = if gl { wgpu::TextureSampleType::Float { filterable: false } } else { wgpu::TextureSampleType::Depth };
        let ao_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ao"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: ao_sample,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: !gl,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let ao_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ao"),
            bind_group_layouts: &[Some(&ao_layout)],
            immediate_size: 0,
        });
        let ao_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ao"),
            layout: Some(&ao_pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_ao"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let comp_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ao comp"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: ao_sample,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: !gl,
                    },
                    count: None,
                },
                tex_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                tex_entry(3),
            ],
        });
        let comp_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ao comp"),
            bind_group_layouts: &[Some(&comp_layout)],
            immediate_size: 0,
        });
        let comp_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ao comp"),
            layout: Some(&comp_pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_comp"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let ao_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ao"),
            size: std::mem::size_of::<AoParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_uniform = mk();
        let shadow_group = group(&shadow_uniform);
        let tex_group = Self::texture_group(device, &tex_layout, &sampler, &tex_params, None, &[], &shadow_map, &shadow_sampler);
        let face_view = |layer: u32, mip: u32| cube.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_mip_level: mip, mip_level_count: Some(1), base_array_layer: layer, array_layer_count: Some(1), ..Default::default() });
        let capture_uniforms: Vec<wgpu::Buffer> = (0..6).map(|_| mk()).collect();
        let capture_groups: Vec<wgpu::BindGroup> = capture_uniforms.iter().map(|b| group_with(b, &dummy, &refl_off, &planar_dummy, &planar_off)).collect();
        let planar_uniforms: Vec<wgpu::Buffer> = (0..MIRRORS).map(|_| mk()).collect();
        let planar_groups: Vec<wgpu::BindGroup> = planar_uniforms.iter().map(|b| group_with(b, &dummy, &refl_off, &planar_dummy, &planar_off)).collect();
        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 5, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let blit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("blit"), bind_group_layouts: &[Some(&blit_bgl)], immediate_size: 0 });
        let blit = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blit"),
            layout: Some(&blit_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_blit"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let mut blit_from = Vec::new();
        let mut blit_to = Vec::new();
        for f in 0..6 {
            let (mut from, mut to) = (Vec::new(), Vec::new());
            for l in 1..CAPTURE_LODS {
                let src = face_view(f, l - 1);
                from.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("blit"),
                    layout: &blit_bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&src) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&cube_sampler) },
                    ],
                }));
                to.push(face_view(f, l));
            }
            blit_from.push(from);
            blit_to.push(to);
        }
        let cap_tex = |format: wgpu::TextureFormat| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("capture"),
                    size: wgpu::Extent3d { width: CAPTURE, height: CAPTURE, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let planar_face = |layer: u32, mip: u32| planar.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_mip_level: mip, mip_level_count: Some(1), base_array_layer: layer, array_layer_count: Some(1), ..Default::default() });
        let (mut planar_blit_from, mut planar_blit_to) = (Vec::new(), Vec::new());
        for f in 0..MIRRORS as u32 {
            let (mut from, mut to) = (Vec::new(), Vec::new());
            for l in 1..PLANAR_LODS {
                let src = planar_face(f, l - 1);
                from.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("blit"),
                    layout: &blit_bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&src) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&cube_sampler) },
                    ],
                }));
                to.push(planar_face(f, l));
            }
            planar_blit_from.push(from);
            planar_blit_to.push(to);
        }
        let planar_tex = |format: wgpu::TextureFormat| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("mirror pass"),
                    size: wgpu::Extent3d { width: PLANAR, height: PLANAR, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let capture = Capture {
            planar_faces: (0..MIRRORS as u32).map(|f| planar_face(f, 0)).collect(),
            planar_msaa: planar_tex(COLOR),
            planar_depth: planar_tex(DEPTH),
            planar_view,
            planar_dummy,
            planar_uniforms,
            planar_groups,
            planar_buffer,
            planar_off,
            planar_blit_from,
            planar_blit_to,
            faces: (0..6).map(|f| face_view(f, 0)).collect(),
            msaa: cap_tex(COLOR),
            depth: cap_tex(DEPTH),
            cube,
            view: cube_view,
            dummy,
            uniforms: capture_uniforms,
            groups: capture_groups,
            buffer: refl_buffer,
            blit,
            blit_from,
            blit_to,
            ready: Default::default(),
            at: Default::default(),
            key: Default::default(),
        };
        Renderer {
            capture,
            refl: None,
            mirror_planes: Vec::new(),
            refl_gen: 0,
            tex_gen: 0,
            prepass,
            ao_pipeline,
            ao_layout,
            comp_pipeline,
            comp_layout,
            ao_uniform,
            ao: AoParams::default(),
            shadow_map,
            shadow_sampler,
            shadow_pipeline,
            shadow_uniform,
            shadow_group,
            shadow_dirty: true,
            fresh: true,
            no_edges: false,
            last: Vec::new(),
            tri,
            xray,
            line,
            fire_pipeline,
            fire_uniform,
            fire_group,
            fire_verts: None,
            fire_n: 0,
            grass_pipeline,
            grass_uniform,
            grass_mask,
            grass_group,
            grass_n: 0,
            grass_state: Vec::new(),
            env_pipeline,
            env_uniform,
            env_photo,
            env_group,
            env: None,
            env_photo_id: 0,
            env_layout: env_bgl,
            env_sampler,
            uniforms,
            groups,
            uniforms_r,
            groups_r,
            stereo: None,
            tex_layout,
            tex_group,
            sampler,
            tex_params,
            target: None,
            texture: None,
            helpers: Mesh::default(),
            point,
            scene: Mesh::default(),
            selected: Mesh::default(),
            ghost: Mesh::default(),
            glass: Mesh::default(),
            hovered: Mesh::default(),
        }
    }

    /// Sube las texturas: la textura id k (1..) es `images[k - 1]`.
    pub fn set_textures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, images: &[TexImage]) {
        self.fresh = true;
        self.tex_gen += 1;
        let images = &images[..images.len().min(MAX_TEXTURES)];
        let mut params = vec![TexParams::default(); MAX_TEXTURES];
        for (p, i) in params.iter_mut().zip(images) {
            *p = i.params;
        }
        queue.write_buffer(&self.tex_params, 0, bytemuck::cast_slice(&params));
        self.tex_group = Self::texture_group(
            device,
            &self.tex_layout,
            &self.sampler,
            &self.tex_params,
            Some(queue),
            images,
            &self.shadow_map,
            &self.shadow_sampler,
        );
    }

    /// El arreglo de texturas (una capa por imagen, una blanca donde no hay) y su grupo de enlace.
    fn texture_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        params: &wgpu::Buffer,
        queue: Option<&wgpu::Queue>,
        images: &[TexImage],
        shadow_map: &wgpu::TextureView,
        shadow_sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        // los mapas de color (sRGB) y los de normales (lineales): una capa por imagen cada uno
        let array = |format: wgpu::TextureFormat, pick: &dyn Fn(&TexImage) -> Option<&image::RgbaImage>, blank: [u8; 4]| {
            let layers = array_layers(images.len());
            let mips = TEX_SIZE.ilog2() + 1;
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("textures"),
                size: wgpu::Extent3d { width: TEX_SIZE, height: TEX_SIZE, depth_or_array_layers: layers },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            if let Some(queue) = queue {
                for (layer, img) in images.iter().enumerate() {
                    let mut level = match pick(img) {
                        Some(i) => image::imageops::resize(i, TEX_SIZE, TEX_SIZE, image::imageops::FilterType::Triangle),
                        None => image::RgbaImage::from_pixel(TEX_SIZE, TEX_SIZE, image::Rgba(blank)),
                    };
                    for mip in 0..mips {
                        let size = level.width();
                        queue.write_texture(
                            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: mip, origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: wgpu::TextureAspect::All },
                            level.as_raw(),
                            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * size), rows_per_image: Some(size) },
                            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                        );
                        if size > 1 {
                            level = image::imageops::resize(&level, size / 2, size / 2, image::imageops::FilterType::Triangle);
                        }
                    }
                }
            }
            tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
        };
        let view = array(wgpu::TextureFormat::Rgba8UnormSrgb, &|i| i.rgba.as_ref(), [255; 4]);
        let normals = array(wgpu::TextureFormat::Rgba8Unorm, &|i| i.normal.as_ref(), [128, 128, 255, 255]);
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("textures"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(shadow_map) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(shadow_sampler) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&normals) },
            ],
        })
    }

    fn ensure_target(&mut self, rs: &egui_wgpu::RenderState, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let device = &rs.device;
        let texture = |format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("view"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let tex = |format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("view"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let msaa = tex(COLOR, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let resolve = tex(COLOR, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let read = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let depth = tex(DEPTH, SAMPLES, if self.prepass.is_some() { wgpu::TextureUsages::RENDER_ATTACHMENT } else { read });
        let single = self.prepass.is_some().then(|| tex(DEPTH, 1, read));
        let ao_depth = single.as_ref().unwrap_or(&depth);
        let out_tex = texture(COLOR, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        let out = out_tex.create_view(&Default::default());
        let ao_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ao"),
            layout: &self.ao_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(ao_depth) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&resolve) },
                wgpu::BindGroupEntry { binding: 2, resource: self.ao_uniform.as_entire_binding() },
            ],
        });
        let ao_tex = tex(COLOR, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let comp_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ao comp"),
            layout: &self.comp_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(ao_depth) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&resolve) },
                wgpu::BindGroupEntry { binding: 2, resource: self.ao_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&ao_tex) },
            ],
        });
        let target = Target { size, msaa, resolve, depth, out, out_tex, ao_tex, ao_group, comp_group, single };
        let mut r = rs.renderer.write();
        match self.texture {
            Some(id) => r.update_egui_texture_from_wgpu_texture(
                device,
                &target.out,
                wgpu::FilterMode::Linear,
                id,
            ),
            None => {
                self.texture = Some(r.register_native_texture(
                    device,
                    &target.out,
                    wgpu::FilterMode::Linear,
                ))
            }
        }
        self.target = Some(target);
    }

    /// La última imagen dibujada, leída de vuelta de la GPU: ancho, alto y filas RGBA de arriba abajo (capturas BCF).
    pub fn read_image(&self, rs: &egui_wgpu::RenderState) -> Option<(u32, u32, Vec<u8>)> {
        let t = self.target.as_ref()?;
        let [w, h] = t.size;
        let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buf = rs.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read"),
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = rs.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("read") });
        enc.copy_texture_to_buffer(
            t.out_tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        rs.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        rs.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        rx.recv().ok()?.ok()?;
        let data = slice.get_mapped_range().ok()?;
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            px.extend_from_slice(&data[y * row as usize..y * row as usize + w as usize * 4]);
        }
        drop(data);
        buf.unmap();
        // opaco: la composición puede dejar el alfa por debajo de 1
        for a in px.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
        Some((w, h, px))
    }

    /// Dibuja la vista: `u` para la escena, luego la selección y el elemento resaltado con sus tintes.
    pub fn draw(
        &mut self,
        rs: &egui_wgpu::RenderState,
        mode: Mode,
        size: [u32; 2],
        background: [f32; 3],
        u: [Uniforms; 4],
        show_helpers: bool,
    ) {
        // nunca mayor de lo que toma la GPU (egui arma un primer cuadro en una pantalla de 10000 puntos antes de conocer la ventana)
        let max = rs.device.limits().max_texture_dimension_2d;
        let size = [size[0].clamp(1, max), size[1].clamp(1, max)];
        // nada cambió: la última imagen se mantiene (si no, un modelo grande cuesta un dibujo entero en cada movimiento del mouse)
        let mut key: Vec<u8> = bytemuck::cast_slice(&u).to_vec();
        key.extend_from_slice(bytemuck::cast_slice(&size));
        key.extend_from_slice(bytemuck::cast_slice(&background));
        key.push(mode as u8);
        key.push(show_helpers as u8);
        key.push(self.no_edges as u8);
        key.extend_from_slice(bytemuck::bytes_of(&self.ao));
        if let Some(r) = &self.stereo {
            key.extend_from_slice(bytemuck::cast_slice(r));
        }
        if !self.fresh && self.target.is_some() && key == self.last {
            return;
        }
        self.fresh = false;
        self.last = key;
        self.ensure_target(rs, size);
        let Some(t) = &self.target else { return };
        let stereo = self.stereo.is_some();
        // la inversa y el tamaño de cada vista, para lo que se dibuja desde los píxeles (el fondo)
        let view_px = [if stereo { size[0] / 2 } else { size[0] } as f32, size[1] as f32, stereo as u8 as f32, 0.0];
        let fill = |mut u: Uniforms| {
            u.inv_vp = Mat4::from_cols_array_2d(&u.vp).inverse().to_cols_array_2d();
            u.view = view_px;
            u
        };
        for (b, u) in self.uniforms.iter().zip(u.iter()) {
            rs.queue.write_buffer(b, 0, bytemuck::bytes_of(&fill(*u)));
        }
        let draw_env = self.env.as_ref().is_some_and(|_| !matches!(mode, Mode::Wireframe | Mode::Hidden));
        if let (Some(e), true) = (&self.env, draw_env) {
            let mut data: Vec<f32> = Vec::with_capacity(12);
            data.extend([e.kind as f32, e.turn, e.span, e.aspect]);
            data.extend([e.horizon, e.clouds, e.exposure, e.linear as u8 as f32]);
            data.extend([e.sun[0], e.sun[1], e.sun[2], e.night]);
            rs.queue.write_buffer(&self.env_uniform, 0, bytemuck::cast_slice(&data));
        }
        if let Some(r) = &self.stereo {
            for (b, u) in self.uniforms_r.iter().zip(r.iter()) {
                rs.queue.write_buffer(b, 0, bytemuck::bytes_of(&fill(*u)));
            }
        }
        let mut enc = rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("view"),
            });
        // el mapa de sombras del sol, cuando hay sombras y la escena cambió
        if u[0].look[1] > 0.5 && self.shadow_dirty {
            let mut su = u[0];
            su.vp = su.shadow_vp;
            rs.queue.write_buffer(&self.shadow_uniform, 0, bytemuck::bytes_of(&su));
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_map,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(b) = &self.scene.tris {
                pass.set_pipeline(&self.shadow_pipeline);
                pass.set_bind_group(0, &self.shadow_group, &[]);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..self.scene.n_tris, 0..1);
            }
            drop(pass);
            self.shadow_dirty = false;
        }
        // lo que reflejan las superficies brillantes: la escena vista desde la cámara, otra vez cuando cambió o la cámara se alejó mucho
        let shiny = self.refl.is_some() && !matches!(mode, Mode::Wireframe | Mode::Hidden | Mode::XRay) && self.scene.tris.is_some();
        if shiny {
            self.capture(rs, &mut enc, &fill(u[0]), background, draw_env);
        }
        // los espejos planos (no en dos vistas lado a lado)
        let mirrored = shiny && !stereo && !self.mirror_planes.is_empty();
        if mirrored {
            self.draw_mirrors(rs, &mut enc, &fill(u[0]), background, draw_env);
        }
        {
            let mut data = [0.0f32; 16];
            data[0] = if mirrored { self.mirror_planes.len() as f32 } else { 0.0 };
            data[1] = (PLANAR_LODS - 1) as f32;
            for (k, p) in self.mirror_planes.iter().enumerate() {
                data[4 + 4 * k..8 + 4 * k].copy_from_slice(p);
            }
            rs.queue.write_buffer(&self.capture.planar_buffer, 0, bytemuck::cast_slice(&data));
        }
        {
            let on = shiny && self.capture.ready.get();
            let r = self.refl.unwrap_or(Reflections { min: [0.0; 3], max: [0.0; 3] });
            let c = self.capture.at.get().unwrap_or_default();
            let data = [c.x, c.y, c.z, on as u8 as f32, r.min[0], r.min[1], r.min[2], (CAPTURE_LODS - 1) as f32, r.max[0], r.max[1], r.max[2], 0.0];
            rs.queue.write_buffer(&self.capture.buffer, 0, bytemuck::cast_slice(&data));
        }
        // sin oclusión (plantas, modos de líneas) la escena se resuelve directo en lo que se muestra
        let occluded = self.ao.look[0] > 0.0 && !stereo;
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("view"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(if occluded { &t.resolve } else { &t.out }),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: background[0] as f64,
                            g: background[1] as f64,
                            b: background[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let eyes = if stereo { 2 } else { 1 };
            for eye in 0..eyes {
                let groups = if eye == 1 { &self.groups_r } else { &self.groups };
                if stereo {
                    let half = (size[0] / 2) as f32;
                    pass.set_viewport(eye as f32 * half, 0.0, half, size[1] as f32, 0.0, 1.0);
                }
                // lo que hay detrás, primero
                if draw_env {
                    pass.set_pipeline(&self.env_pipeline);
                    pass.set_bind_group(0, &groups[0], &[]);
                    pass.set_bind_group(1, &self.tex_group, &[]);
                    pass.set_bind_group(2, &self.env_group, &[]);
                    pass.draw(0..3, 0..1);
                }
                pass.set_bind_group(1, &self.tex_group, &[]);
                pass.set_bind_group(2, &self.env_group, &[]);
                // los puntos de la grilla (en el búfer de triángulos de las ayudas, dibujados como puntos) y los ejes, bajo el modelo
                if show_helpers {
                    pass.set_bind_group(0, &groups[0], &[]);
                    if let Some(b) = &self.helpers.tris {
                        pass.set_pipeline(&self.point);
                        pass.set_vertex_buffer(0, b.slice(..));
                        pass.draw(0..self.helpers.n_tris, 0..1);
                    }
                    if let Some(b) = &self.helpers.lines {
                        pass.set_pipeline(&self.line);
                        pass.set_vertex_buffer(0, b.slice(..));
                        pass.draw(0..self.helpers.n_lines, 0..1);
                    }
                }
                for (k, m) in [&self.scene, &self.ghost, &self.glass, &self.selected, &self.hovered]
                    .into_iter()
                    .enumerate()
                {
                    // juegos de uniformes: 0 escena, 3 fantasma, 0 vidrio, 1 selección, 2 resaltado
                    let g = [0, 3, 0, 1, 2][k];
                    pass.set_bind_group(0, &groups[g], &[]);
                    if k == 2 {
                        // vidrio: transparente, no oculta nada (el alambre no dibuja ninguno)
                        if let (Some(b), true) = (&m.tris, mode != Mode::Wireframe) {
                            pass.set_pipeline(&self.xray);
                            pass.set_vertex_buffer(0, b.slice(..));
                            pass.draw(0..m.n_tris, 0..1);
                        }
                        continue;
                    }
                    if k == 1 {
                        // el resto, transparente: caras que no ocultan nada, aristas tenues
                        if let Some(b) = &m.tris {
                            pass.set_pipeline(&self.xray);
                            pass.set_vertex_buffer(0, b.slice(..));
                            pass.draw(0..m.n_tris, 0..1);
                        }
                        if let Some(b) = &m.lines {
                            pass.set_pipeline(&self.line);
                            pass.set_vertex_buffer(0, b.slice(..));
                            pass.draw(0..m.n_lines, 0..1);
                        }
                        continue;
                    }
                    // las caras de la escena como dice el modo; la selección y el resaltado siempre sólidos
                    let faces = if k == 0 || matches!(mode, Mode::Textured | Mode::Rendered | Mode::Shadows) { mode } else { Mode::Shaded };
                    if let (Some(b), true) = (&m.tris, faces != Mode::Wireframe) {
                        pass.set_pipeline(if faces == Mode::XRay {
                            &self.xray
                        } else {
                            &self.tri
                        });
                        pass.set_vertex_buffer(0, b.slice(..));
                        pass.draw(0..m.n_tris, 0..1);
                    }
                    // sin aristas, las de la escena (lo seleccionado o bajo el cursor las conserva)
                    if k == 0 && (mode == Mode::Rendered || self.no_edges) {
                        continue;
                    }
                    if let Some(b) = &m.lines {
                        pass.set_pipeline(&self.line);
                        pass.set_vertex_buffer(0, b.slice(..));
                        pass.draw(0..m.n_lines, 0..1);
                    }
                }
            // el pasto, en el suelo de la escena (no en los modos de líneas)
            if self.grass_n > 0 && !matches!(mode, Mode::Wireframe | Mode::Hidden | Mode::XRay) {
                pass.set_pipeline(&self.grass_pipeline);
                pass.set_bind_group(0, &groups[0], &[]);
                pass.set_bind_group(1, &self.tex_group, &[]);
                pass.set_bind_group(2, &self.grass_group, &[]);
                pass.draw(0..7, 0..self.grass_n);
            }
                // las llamas, sobre todo (luz sumada, ocultas por lo que está delante)
                if let (Some(b), true) = (&self.fire_verts, self.fire_n > 0 && !matches!(mode, Mode::Wireframe | Mode::Hidden)) {
                    pass.set_pipeline(&self.fire_pipeline);
                    pass.set_bind_group(0, &groups[0], &[]);
                    pass.set_bind_group(1, &self.tex_group, &[]);
                    pass.set_bind_group(2, &self.fire_group, &[]);
                    pass.set_vertex_buffer(0, b.slice(..));
                    pass.draw(0..self.fire_n, 0..1);
                }
            }
        }
        // OpenGL: lo que escribe profundidad en la vista (la escena, la selección, el resaltado), otra vez, una muestra
        if let (true, Some(pipeline), Some(depth)) = (occluded, &self.prepass, &t.single) {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ao depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &self.tex_group, &[]);
            pass.set_bind_group(2, &self.env_group, &[]);
            let solid = mode != Mode::XRay && mode != Mode::Wireframe;
            for (m, g) in [(&self.scene, 0), (&self.selected, 1), (&self.hovered, 2)] {
                if let (Some(b), true) = (&m.tris, solid) {
                    pass.set_bind_group(0, &self.groups[g], &[]);
                    pass.set_vertex_buffer(0, b.slice(..));
                    pass.draw(0..m.n_tris, 0..1);
                }
            }
        }
        // la oclusión ambiental: calculada desde la profundidad, luego desenfocada y puesta sobre la escena en lo que se muestra
        rs.queue.write_buffer(&self.ao_uniform, 0, bytemuck::bytes_of(&self.ao));
        for (view, pipeline, group) in [(&t.ao_tex, &self.ao_pipeline, &t.ao_group), (&t.out, &self.comp_pipeline, &t.comp_group)].into_iter().filter(|_| occluded) {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ao"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
        rs.queue.submit([enc.finish()]);
    }
}

#[cfg(test)]
mod gl_tests {
    #[test]
    fn never_a_plain_or_cube_texture() {
        for n in 0..=super::MAX_TEXTURES {
            let l = super::array_layers(n);
            assert!(l >= 2 && l % 6 != 0 && l as usize >= n, "{n} -> {l}");
        }
    }

    #[test]
    fn the_gl_shader_reads_one_sample() {
        let s = super::gl_source(include_str!("shader.wgsl"));
        assert!(s.contains("var ao_depth: texture_2d<f32>;") && s.contains("textureLoad(ao_depth, q, 0).x; }"));
        assert!(!s.contains("multisampled_2d"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_wgpu::wgpu;

    #[test]
    fn triangles_already_sent_can_be_written_over() {
        let instance = wgpu::Instance::default();
        // una máquina sin ningún adaptador no tiene nada que probar
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else { return };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) else { return };
        let v = GpuVertex::from(&Vertex::default());
        let mut mesh = Mesh::default();
        mesh.upload(&device, &[v; 6], &[]);
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        mesh.patch_tris(&queue, 3, &[v; 3]);
        queue.submit([]);
        let error = pollster::block_on(scope.pop());
        assert!(error.is_none(), "{error:?}");
    }
}
