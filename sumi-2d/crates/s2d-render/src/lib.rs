//! El dibujo de sumi-2d en la GPU, dentro de una textura fuera de pantalla que egui muestra (como la vista de
//! sumi-designer).
//!
//! Las mallas (las líneas y rellenos de una hoja, el resaltado de la selección, la hoja blanca de un papel) se
//! suben cuando cambian; un cuadro es una lista de llamadas de dibujo, cada una con su malla, su propia vista,
//! un rectángulo de recorte opcional (un viewport del papel) y si va sobre papel (el blanco se dibuja negro).
//! Cada coordenada llega a la GPU como dos f32 (su valor y el resto que el f32 perdió), igual que el centro de la
//! vista, así que la precisión es la de un f64 en cualquier parte del dibujo. La imagen se vuelve a dibujar sólo
//! cuando cambian las llamadas, el tamaño o alguna malla.

// Capa de wgpu que trae egui, y el vector de doble precisión del dibujo.
use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use glam::DVec2;
use s2d_core::geometry::Shapes;

// Formato de la textura de salida y cantidad de muestras del antialiasing (MSAA).
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;
/// Los uniformes de llamadas sucesivas van separados por esto (la alineación del desplazamiento dinámico que
/// wgpu garantiza).
const UNIFORM_STRIDE: u64 = 256;

/// Qué parte del dibujo muestra una vista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// El punto del mundo en el centro de la vista
    pub center: DVec2,
    /// Píxeles de pantalla por unidad de dibujo
    pub zoom: f64,
}

impl View {
    /// La vista que muestra la caja `(lo, hi)` entera en una vista de `size` píxeles, con un margen.
    pub fn fit(lo: DVec2, hi: DVec2, size: DVec2) -> View {
        // el tramo nunca es cero, para no dividir por cero con un dibujo de un solo punto
        let span = (hi - lo).max(DVec2::splat(1e-9));
        // el 0.95 deja un margen alrededor; si la cuenta no da un número usable, se usa zoom 1
        let zoom = (size.x / span.x).min(size.y / span.y) * 0.95;
        View { center: (lo + hi) / 2.0, zoom: if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 } }
    }

    /// El punto del mundo bajo un píxel de la vista (la y crece hacia abajo en la pantalla y hacia arriba en el
    /// dibujo).
    pub fn to_world(&self, pixel: DVec2, size: DVec2) -> DVec2 {
        let d = pixel - size / 2.0;
        self.center + DVec2::new(d.x, -d.y) / self.zoom
    }

    /// El píxel de un punto del mundo (la cuenta inversa de `to_world`).
    pub fn to_pixel(&self, world: DVec2, size: DVec2) -> DVec2 {
        let d = (world - self.center) * self.zoom;
        size / 2.0 + DVec2::new(d.x, -d.y)
    }
}

/// Una malla dibujada con una vista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawCall {
    pub mesh: usize,
    pub view: View,
    /// Píxeles (x0, y0, x1, y1) fuera de los cuales no se dibuja
    pub clip: Option<[u32; 4]>,
    /// Sobre papel: el blanco se dibuja negro
    pub paper: bool,
    /// Píxeles por mm de ancho de línea; 0 dibuja todas las líneas de un píxel
    pub px_per_mm: f64,
}

// Un vértice como lo recibe el shader: la posición partida en dos f32 (`hi` y `lo`) y el color.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    hi: [f32; 2],
    lo: [f32; 2],
    color: [u8; 4],
}

/// Una coordenada como dos f32: el más cercano y lo que sobra.
fn split(x: f64) -> (f32, f32) {
    // `hi` es el valor redondeado a f32; `lo` guarda la diferencia que ese redondeo se llevó
    let hi = x as f32;
    (hi, (x - hi as f64) as f32)
}

/// Un segmento de línea más ancho que un píxel: se dibuja como una instancia de `vs_wide`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Segment {
    a: Vertex2,
    b: Vertex2,
    color: [u8; 4],
    width: f32,
}

// Una posición sin color, partida en dos f32 igual que `Vertex`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex2 {
    hi: [f32; 2],
    lo: [f32; 2],
}

// Arma el vértice (sin color) de un punto del mundo.
fn vertex2(p: DVec2) -> Vertex2 {
    let ((xh, xl), (yh, yl)) = (split(p.x), split(p.y));
    Vertex2 { hi: [xh, yh], lo: [xl, yl] }
}

// Arma el vértice de un punto del mundo con su color.
fn vertex(p: DVec2, color: [u8; 4]) -> Vertex {
    let ((xh, xl), (yh, yl)) = (split(p.x), split(p.y));
    Vertex { hi: [xh, yh], lo: [xl, yl], color }
}

// Los datos de la vista de cada llamada, tal como los lee el shader (el orden y los tamaños deben coincidir con
// la estructura `View` de `lines.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    scale: [f32; 2],
    paper: f32,
    px_per_mm: f32,
    pixel: [f32; 2],
}

/// La esquina de una imagen: dónde está y qué parte de la imagen le toca (coordenadas de textura).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PictureVertex {
    hi: [f32; 2],
    lo: [f32; 2],
    uv: [f32; 2],
}

/// El lado más grande con que se sube una imagen (las más grandes se achican).
const PICTURE_MAX: u32 = 4096;

/// Una malla: sus partes, cada una con sus buffers, así que un cambio sube sólo las partes que tocó
#[derive(Default)]
struct Mesh {
    parts: Vec<Part>,
}

/// Qué es una parte de una malla, tal como la recibe `set_parts`
pub struct PartIn<'a> {
    /// Cambia cuando cambian sus formas (la versión del chunk): una clave igual conserva lo ya subido
    pub key: u64,
    /// La caja alrededor de sus puntos; mientras esté fuera de la vista no se dibuja ni se vuelve a subir
    pub lo: DVec2,
    pub hi: DVec2,
    pub shapes: &'a Shapes,
}

// Lo que ya está subido a la GPU de una parte de la malla.
#[derive(Default)]
struct Part {
    key: u64,
    lo: DVec2,
    hi: DVec2,
    /// El más ancho de sus trazos anchos, en mm (para el margen de la caja)
    widest: f32,
    /// IMAGEs: el archivo de cada imagen y sus dos triángulos
    pictures: Vec<(String, wgpu::Buffer)>,
    /// Cada uno en trozos, ninguno más grande de lo que el dispositivo admite en un buffer (las líneas de un
    /// dibujo grande pueden pasarlo)
    lines: Vec<(wgpu::Buffer, u32)>,
    tris: Vec<(wgpu::Buffer, u32)>,
    dots: Vec<(wgpu::Buffer, u32)>,
    /// Segmentos de líneas más anchas que la fina, una instancia cada uno
    wide: Vec<(wgpu::Buffer, u32)>,
    /// Lo mismo con los anchos de las plumillas, dibujado en papel (None: las plumillas no cambian nada)
    wide_pens: Option<Vec<(wgpu::Buffer, u32)>>,
}

/// Cuántos elementos caben en cada buffer: tantos como entren en `max_bytes`, múltiplo de 6 (líneas y
/// triángulos enteros)
fn chunk_len(item_bytes: usize, max_bytes: u64) -> usize {
    let n = (max_bytes as usize / item_bytes.max(1)) / 6 * 6;
    n.max(6)
}

/// Sube `v` como buffers de vértices, cada uno por debajo del buffer más grande del dispositivo
fn upload<T: bytemuck::Pod>(device: &wgpu::Device, label: &str, v: &[T]) -> Vec<(wgpu::Buffer, u32)> {
    let n = chunk_len(std::mem::size_of::<T>(), device.limits().max_buffer_size);
    v.chunks(n)
        .map(|c| {
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytemuck::cast_slice(c), usage: wgpu::BufferUsages::VERTEX });
            (buf, c.len() as u32)
        })
        .collect()
}

// La textura donde se dibuja: la de muestras múltiples y la resuelta que egui muestra.
struct Target {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    out: wgpu::TextureView,
    /// La textura de `out`, para leerla de vuelta (pruebas)
    out_texture: wgpu::Texture,
}

// El dibujante: pipelines de wgpu (líneas, rellenos, puntos, trazos anchos, imágenes), las mallas subidas y la
// última imagen producida.
pub struct Renderer {
    pictures: wgpu::RenderPipeline,
    picture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Imágenes ya leídas, por archivo (None: no se pudo leer)
    textures: std::collections::HashMap<String, Option<wgpu::BindGroup>>,
    lines: wgpu::RenderPipeline,
    tris: wgpu::RenderPipeline,
    dots: wgpu::RenderPipeline,
    wide: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    uniform_slots: u64,
    bind_group: wgpu::BindGroup,
    meshes: Vec<Mesh>,
    target: Option<Target>,
    texture: Option<egui::TextureId>,
    /// Cambia cuando se sube una malla: la última imagen quedó vieja
    generation: u64,
    /// Lo que mostró la última imagen
    last: Option<FrameKey>,
}

/// Las llamadas, el tamaño, el fondo y la generación de mallas de una imagen. Si no cambia, no se redibuja.
type FrameKey = (Vec<DrawCall>, [u32; 2], [u8; 3], u64);

impl Renderer {
    // un solo shader (`lines.wgsl`) con tres puntos de entrada: `vs`, `vs_wide` y `fs`
    pub fn new(rs: &egui_wgpu::RenderState) -> Renderer {
        let device = &rs.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("drawing"),
            source: wgpu::ShaderSource::Wgsl(include_str!("lines.wgsl").into()),
        });
        // el uniforme de la vista se pasa con desplazamiento dinámico: una vista distinta por llamada
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Uniform>() as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("drawing"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // las líneas, los rellenos y los puntos son el mismo pipeline con otra topología
        let pipeline = |topology, label| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState { topology, ..Default::default() },
                depth_stencil: None,
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        let lines = pipeline(wgpu::PrimitiveTopology::LineList, "lines");
        let tris = pipeline(wgpu::PrimitiveTopology::TriangleList, "fills");
        let dots = pipeline(wgpu::PrimitiveTopology::PointList, "dots");
        // los trazos anchos: cada segmento es una instancia de dos triángulos que el shader ensancha
        let wide = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("wide"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_wide"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Segment>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2, 4 => Unorm8x4, 5 => Float32],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        // IMAGEs: el uniforme de la vista y la imagen
        let picture_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pictures"),
            source: wgpu::ShaderSource::Wgsl(include_str!("pictures.wgsl").into()),
        });
        let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("picture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let pictures_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pictures"),
            bind_group_layouts: &[Some(&layout), Some(&picture_layout)],
            immediate_size: 0,
        });
        let pictures = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pictures"),
            layout: Some(&pictures_layout),
            vertex: wgpu::VertexState {
                module: &picture_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<PictureVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &picture_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pictures"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // 16 espacios de uniforme al principio; `draw` los agranda si hacen falta más llamadas
        let (uniform, bind_group) = Self::uniforms(device, &layout, 16);
        Renderer { pictures, picture_layout, sampler, textures: std::collections::HashMap::new(), lines, tris, dots, wide, layout, uniform, uniform_slots: 16, bind_group, meshes: Vec::new(), target: None, texture: None, generation: 0, last: None }
    }

    // Crea el buffer de uniformes (una ranura por llamada) y su grupo de enlace.
    fn uniforms(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, slots: u64) -> (wgpu::Buffer, wgpu::BindGroup) {
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("views"),
            size: UNIFORM_STRIDE * slots,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("views"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniform,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<Uniform>() as u64),
                }),
            }],
        });
        (uniform, bind_group)
    }

    /// Sube la malla `slot` (reemplazando lo que tenía), en una sola parte que siempre se dibuja. `color`
    /// reemplaza el color de todas las formas (un resaltado).
    pub fn set_mesh(&mut self, rs: &egui_wgpu::RenderState, slot: usize, shapes: &Shapes, color: Option<[u8; 3]>) {
        if self.meshes.len() <= slot {
            self.meshes.resize_with(slot + 1, Mesh::default);
        }
        // primero se suelta la vieja: la nueva puede necesitar su memoria
        self.meshes[slot] = Mesh::default();
        let part = self.build_part(rs, shapes, color, 0, DVec2::NEG_INFINITY, DVec2::INFINITY);
        self.meshes[slot].parts = vec![part];
        self.generation += 1;
    }

    /// La malla `slot` en partes (los chunks de un dibujo): sólo se suben las partes cuya clave cambió, y se
    /// quitan las que sobran. Devuelve cuántas partes se subieron.
    pub fn set_parts(&mut self, rs: &egui_wgpu::RenderState, slot: usize, parts: &[PartIn], color: Option<[u8; 3]>) -> usize {
        if self.meshes.len() <= slot {
            self.meshes.resize_with(slot + 1, Mesh::default);
        }
        let mut uploaded = 0;
        // misma clave = mismas formas: no hay nada que volver a subir
        for (i, p) in parts.iter().enumerate() {
            if self.meshes[slot].parts.get(i).is_some_and(|old| old.key == p.key) {
                continue;
            }
            let part = self.build_part(rs, p.shapes, color, p.key, p.lo, p.hi);
            let mesh = &mut self.meshes[slot];
            if i < mesh.parts.len() {
                mesh.parts[i] = part;
            } else {
                mesh.parts.push(part);
            }
            uploaded += 1;
        }
        // si la lista es más corta que antes, se descartan las partes de más
        let mesh = &mut self.meshes[slot];
        if mesh.parts.len() > parts.len() {
            mesh.parts.truncate(parts.len());
            uploaded += 1;
        }
        if uploaded > 0 {
            self.generation += 1;
        }
        uploaded
    }

    /// Los buffers de una parte
    fn build_part(&mut self, rs: &egui_wgpu::RenderState, shapes: &Shapes, color: Option<[u8; 3]>, key: u64, lo: DVec2, hi: DVec2) -> Part {
        let rgba = |rgb: [u8; 3]| {
            let c = color.unwrap_or(rgb);
            [c[0], c[1], c[2], 255]
        };
        // cada trazo se parte en segmentos de dos vértices (líneas finas de un píxel)
        let mut lines: Vec<Vertex> = Vec::new();
        for s in &shapes.strokes {
            let c = rgba(s.rgb);
            for w in s.points.windows(2) {
                lines.push(vertex(w[0], c));
                lines.push(vertex(w[1], c));
            }
        }
        // los rellenos ya vienen en triángulos
        let mut tris: Vec<Vertex> = Vec::new();
        for f in &shapes.fills {
            let c = rgba(f.rgb);
            for t in &f.triangles {
                tris.extend(t.iter().map(|p| vertex(*p, c)));
            }
        }
        let dots: Vec<Vertex> = shapes.dots.iter().map(|d| vertex(d.at, rgba(d.rgb))).collect();
        let thin = s2d_core::lineweights::THIN as f64 / 100.0;
        // las líneas más anchas que la fina: con sus propios anchos, y sobre papel con los de las plumillas (sólo
        // cuando alguna plumilla cambia algo): se guardan ambas, así que pasar del Modelo al papel no sube nada
        let segments = |width: &dyn Fn(&s2d_core::geometry::Stroke) -> f64| {
            let mut out: Vec<Segment> = Vec::new();
            for s in shapes.strokes.iter().filter(|s| width(s) > thin + 1e-9) {
                let c = rgba(s.rgb);
                for w in s.points.windows(2) {
                    out.push(Segment { a: vertex2(w[0]), b: vertex2(w[1]), color: c, width: width(s) as f32 });
                }
            }
            out
        };
        // la clave de las plumillas: si ninguna cambia un ancho, no hace falta el segundo juego
        let wide = segments(&|s| s.width);
        let pens = shapes.strokes.iter().any(|s| s.pen > 0.0 && s.pen != s.width).then(|| segments(&|s| if s.pen > 0.0 { s.pen } else { s.width }));
        let widest = wide.iter().chain(pens.iter().flatten()).map(|w| w.width).fold(0.0f32, f32::max);
        let wide = upload(&rs.device, "wide", &wide);
        let wide_pens = pens.map(|p| upload(&rs.device, "wide pens", &p));
        // las imágenes: cada una son dos triángulos con su textura
        let mut pictures = Vec::new();
        for p in &shapes.pictures {
            if !self.picture(rs, &p.path) {
                continue;
            }
            // la esquina inferior izquierda es la fila de abajo de la imagen: v = 1
            let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
            let corner = |k: usize| {
                let ((xh, xl), (yh, yl)) = (split(p.corners[k].x), split(p.corners[k].y));
                PictureVertex { hi: [xh, yh], lo: [xl, yl], uv: uv[k] }
            };
            let v = [corner(0), corner(1), corner(2), corner(0), corner(2), corner(3)];
            let buf = rs.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("picture"), contents: bytemuck::cast_slice(&v), usage: wgpu::BufferUsages::VERTEX });
            pictures.push((p.path.clone(), buf));
        }
        Part { key, lo, hi, widest, wide_pens, pictures, lines: upload(&rs.device, "lines", &lines), tris: upload(&rs.device, "tris", &tris), dots: upload(&rs.device, "dots", &dots), wide }
    }

    /// Lee una imagen la primera vez que se pide; si se puede dibujar.
    fn picture(&mut self, rs: &egui_wgpu::RenderState, path: &str) -> bool {
        if let Some(t) = self.textures.get(path) {
            return t.is_some();
        }
        // se achica si pasa el máximo y se sube como textura RGBA
        let group = image::open(path).ok().map(|img| {
            let img = if img.width().max(img.height()) > PICTURE_MAX { img.thumbnail(PICTURE_MAX, PICTURE_MAX) } else { img };
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let texture = rs.device.create_texture_with_data(
                &rs.queue,
                &wgpu::TextureDescriptor {
                    label: Some("picture"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &rgba,
            );
            let view = texture.create_view(&Default::default());
            rs.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("picture"),
                layout: &self.picture_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) }],
            })
        });
        let ok = group.is_some();
        self.textures.insert(path.to_string(), group);
        ok
    }

    /// Dibuja las llamadas a `size` píxeles y da la textura que egui muestra.
    pub fn draw(&mut self, rs: &egui_wgpu::RenderState, calls: &[DrawCall], size: [u32; 2], background: [u8; 3]) -> Option<egui::TextureId> {
        // el tamaño se limita a lo que la GPU admite
        let max = rs.device.limits().max_texture_dimension_2d;
        let size = [size[0].clamp(1, max), size[1].clamp(1, max)];
        let key = (calls.to_vec(), size, background, self.generation);
        // si nada cambió desde la última vez, se devuelve la misma imagen
        if self.last.as_ref() == Some(&key) {
            return self.texture;
        }
        self.last = Some(key);
        self.ensure_target(rs, size);
        // si hay más llamadas que ranuras, se agranda el buffer de uniformes
        if calls.len() as u64 > self.uniform_slots {
            self.uniform_slots = (calls.len() as u64).next_power_of_two();
            (self.uniform, self.bind_group) = Self::uniforms(&rs.device, &self.layout, self.uniform_slots);
        }
        // un uniforme por llamada: centro, escala, papel y ancho por mm
        let mut data = vec![0u8; (UNIFORM_STRIDE * calls.len() as u64) as usize];
        for (i, c) in calls.iter().enumerate() {
            let ((cxh, cxl), (cyh, cyl)) = (split(c.view.center.x), split(c.view.center.y));
            let u = Uniform {
                center_hi: [cxh, cyh],
                center_lo: [cxl, cyl],
                scale: [(2.0 * c.view.zoom / size[0] as f64) as f32, (2.0 * c.view.zoom / size[1] as f64) as f32],
                paper: if c.paper { 1.0 } else { 0.0 },
                px_per_mm: c.px_per_mm as f32,
                pixel: [2.0 / size[0] as f32, 2.0 / size[1] as f32],
            };
            let at = i * UNIFORM_STRIDE as usize;
            data[at..at + std::mem::size_of::<Uniform>()].copy_from_slice(bytemuck::bytes_of(&u));
        }
        if !data.is_empty() {
            rs.queue.write_buffer(&self.uniform, 0, &data);
        }
        let t = self.target.as_ref()?;
        // una pasada de render: se limpia con el fondo y se dibujan las llamadas
        let mut enc = rs.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("view") });
        {
            let bg = |x: u8| x as f64 / 255.0;
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("view"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    resolve_target: Some(&t.out),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: bg(background[0]), g: bg(background[1]), b: bg(background[2]), a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            for (i, c) in calls.iter().enumerate() {
                // el recorte, dentro de la imagen
                let Some(mesh) = self.meshes.get(c.mesh) else { continue };
                let [x0, y0, x1, y1] = c.clip.unwrap_or([0, 0, size[0], size[1]]);
                let (x0, y0) = (x0.min(size[0]), y0.min(size[1]));
                let (x1, y1) = (x1.clamp(x0, size[0]), y1.clamp(y0, size[1]));
                if x1 == x0 || y1 == y0 {
                    continue;
                }
                pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                pass.set_bind_group(0, &self.bind_group, &[(i as u64 * UNIFORM_STRIDE) as u32]);
                // lo que el recorte muestra, en el dibujo
                let full = DVec2::new(size[0] as f64, size[1] as f64);
                let a = c.view.to_world(DVec2::new(x0 as f64, y1 as f64), full);
                let b = c.view.to_world(DVec2::new(x1 as f64, y0 as f64), full);
                for mesh in mesh.parts.iter().filter(|p| {
                    // un margen para las líneas anchas y los puntos
                    let m = (4.0 + p.widest as f64 * c.px_per_mm.max(0.0)) / c.view.zoom;
                    p.lo.x <= b.x + m && p.hi.x >= a.x - m && p.lo.y <= b.y + m && p.hi.y >= a.y - m
                }) {
                // las imágenes primero, debajo de lo demás
                for (path, buf) in &mesh.pictures {
                    let Some(Some(group)) = self.textures.get(path) else { continue };
                    pass.set_pipeline(&self.pictures);
                    pass.set_bind_group(1, group, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..6, 0..1);
                }
                // luego los rellenos, las líneas finas, las anchas y los puntos
                for (buf, n) in &mesh.tris {
                    pass.set_pipeline(&self.tris);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..*n, 0..1);
                }
                for (buf, n) in &mesh.lines {
                    pass.set_pipeline(&self.lines);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..*n, 0..1);
                }
                let wide = if c.paper { mesh.wide_pens.as_ref().unwrap_or(&mesh.wide) } else { &mesh.wide };
                for (buf, n) in wide.iter().filter(|_| c.px_per_mm > 0.0) {
                    pass.set_pipeline(&self.wide);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..6, 0..*n);
                }
                for (buf, n) in &mesh.dots {
                    pass.set_pipeline(&self.dots);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..*n, 0..1);
                }
                }
            }
        }
        rs.queue.submit([enc.finish()]);
        self.texture
    }

    // Crea (o cambia de tamaño) las texturas de salida y se las registra a egui.
    fn ensure_target(&mut self, rs: &egui_wgpu::RenderState, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let texture = |samples, usage| {
            rs.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("view"),
                    size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format: COLOR,
                    usage,
                    view_formats: &[],
                })
        };
        let msaa = texture(SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
        let out_texture = texture(1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        let out = out_texture.create_view(&Default::default());
        let mut r = rs.renderer.write();
        match self.texture {
            Some(id) => r.update_egui_texture_from_wgpu_texture(&rs.device, &out, wgpu::FilterMode::Linear, id),
            None => self.texture = Some(r.register_native_texture(&rs.device, &out, wgpu::FilterMode::Linear)),
        }
        self.target = Some(Target { size, msaa, out, out_texture });
    }

    /// La última imagen dibujada, RGBA por filas (para las pruebas: espera a la GPU)
    pub fn pixels(&self, rs: &egui_wgpu::RenderState) -> Option<([u32; 2], Vec<u8>)> {
        let t = self.target.as_ref()?;
        let [w, h] = t.size;
        // las filas del buffer van alineadas a 256 bytes; luego se recortan al ancho real
        let row = (w * 4).div_ceil(256) * 256;
        let buf = rs.device.create_buffer(&wgpu::BufferDescriptor { label: Some("read"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = rs.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("read") });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &t.out_texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        rs.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = rs.device.poll(wgpu::PollType::wait_indefinitely());
        let data = slice.get_mapped_range().ok()?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(&data[y * row as usize..y * row as usize + (w * 4) as usize]);
        }
        Some((t.size, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_hold_whole_lines_and_triangles_under_the_limit() {
        // 256 MiB de vértices de 20 bytes
        let n = chunk_len(20, 268_435_456);
        assert!(n * 20 <= 268_435_456 && n % 6 == 0 && (n + 6) * 20 > 268_435_456);
        assert_eq!(chunk_len(20, 10), 6);
        // el dibujo que falló: 281 529 880 bytes de líneas en dos trozos
        assert_eq!((281_529_880 / 20usize).div_ceil(n), 2);
    }
}
