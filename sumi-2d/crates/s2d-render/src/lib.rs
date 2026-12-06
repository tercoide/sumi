//! sumi-2d's drawing on the GPU, in an offscreen texture that egui shows (as sumi-designer's view).
//!
//! Meshes (a sheet's lines and fills, the selection's highlight, a paper's white sheet) are uploaded when they
//! change; a frame is a list of draw calls, each a mesh with its own view, an optional clip rectangle (a paper
//! viewport) and whether it is on paper (white drawn black). Each coordinate goes to the GPU as two f32 (its value
//! and the rest f32 lost), as the view's center does, so the precision is f64's anywhere in the drawing. The
//! image is redrawn only when the calls, the size or a mesh changed.

use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use glam::DVec2;
use s2d_core::geometry::Shapes;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;
/// Uniforms of successive calls are this far apart (the dynamic offset alignment wgpu guarantees).
const UNIFORM_STRIDE: u64 = 256;

/// What part of the drawing a view shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The world point at the view's center
    pub center: DVec2,
    /// Screen pixels per drawing unit
    pub zoom: f64,
}

impl View {
    /// The view that shows the box `(lo, hi)` whole in a view of `size` pixels, with a margin.
    pub fn fit(lo: DVec2, hi: DVec2, size: DVec2) -> View {
        let span = (hi - lo).max(DVec2::splat(1e-9));
        let zoom = (size.x / span.x).min(size.y / span.y) * 0.95;
        View { center: (lo + hi) / 2.0, zoom: if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 } }
    }

    /// The world point under a pixel of the view (y grows downwards on the screen, upwards in the drawing).
    pub fn to_world(&self, pixel: DVec2, size: DVec2) -> DVec2 {
        let d = pixel - size / 2.0;
        self.center + DVec2::new(d.x, -d.y) / self.zoom
    }

    /// The pixel of a world point.
    pub fn to_pixel(&self, world: DVec2, size: DVec2) -> DVec2 {
        let d = (world - self.center) * self.zoom;
        size / 2.0 + DVec2::new(d.x, -d.y)
    }
}

/// One mesh drawn with a view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawCall {
    pub mesh: usize,
    pub view: View,
    /// Pixels (x0, y0, x1, y1) outside which nothing is drawn
    pub clip: Option<[u32; 4]>,
    /// On paper: white is drawn black
    pub paper: bool,
    /// Pixels per mm of line width; 0 draws every line one pixel wide
    pub px_per_mm: f64,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    hi: [f32; 2],
    lo: [f32; 2],
    color: [u8; 4],
}

/// A coordinate as two f32: the nearest one and what is left.
fn split(x: f64) -> (f32, f32) {
    let hi = x as f32;
    (hi, (x - hi as f64) as f32)
}

/// A line segment wider than one pixel: drawn as an instance of `vs_wide`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Segment {
    a: Vertex2,
    b: Vertex2,
    color: [u8; 4],
    width: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex2 {
    hi: [f32; 2],
    lo: [f32; 2],
}

fn vertex2(p: DVec2) -> Vertex2 {
    let ((xh, xl), (yh, yl)) = (split(p.x), split(p.y));
    Vertex2 { hi: [xh, yh], lo: [xl, yl] }
}

fn vertex(p: DVec2, color: [u8; 4]) -> Vertex {
    let ((xh, xl), (yh, yl)) = (split(p.x), split(p.y));
    Vertex { hi: [xh, yh], lo: [xl, yl], color }
}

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

/// A picture's corner: where it is and where in the picture.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PictureVertex {
    hi: [f32; 2],
    lo: [f32; 2],
    uv: [f32; 2],
}

/// The biggest side a picture is uploaded with (larger ones are made smaller).
const PICTURE_MAX: u32 = 4096;

/// A mesh: its parts, each with its own buffers, so that a change uploads only the parts it touched
#[derive(Default)]
struct Mesh {
    parts: Vec<Part>,
}

/// What one part of a mesh is, as `set_parts` gets it
pub struct PartIn<'a> {
    /// Changes when its shapes do (the chunk's version): an unchanged key keeps what was uploaded
    pub key: u64,
    /// The box around its points; nothing of it is drawn, nor uploaded again, while off the view
    pub lo: DVec2,
    pub hi: DVec2,
    pub shapes: &'a Shapes,
}

#[derive(Default)]
struct Part {
    key: u64,
    lo: DVec2,
    hi: DVec2,
    /// The widest of its wide lines, mm (for the box's margin)
    widest: f32,
    /// IMAGEs: each picture's file and its two triangles
    pictures: Vec<(String, wgpu::Buffer)>,
    /// Each in pieces, none larger than the device takes in one buffer (a big drawing's lines can pass it)
    lines: Vec<(wgpu::Buffer, u32)>,
    tris: Vec<(wgpu::Buffer, u32)>,
    dots: Vec<(wgpu::Buffer, u32)>,
    /// Segments of lines wider than thin, one instance each
    wide: Vec<(wgpu::Buffer, u32)>,
    /// The same with the plot pens' widths, drawn on paper (None: the pens change nothing)
    wide_pens: Option<Vec<(wgpu::Buffer, u32)>>,
}

/// How many items go in each buffer: as many as fit in `max_bytes`, a multiple of 6 (whole lines and triangles)
fn chunk_len(item_bytes: usize, max_bytes: u64) -> usize {
    let n = (max_bytes as usize / item_bytes.max(1)) / 6 * 6;
    n.max(6)
}

/// Uploads `v` as vertex buffers, each under the device's largest buffer
fn upload<T: bytemuck::Pod>(device: &wgpu::Device, label: &str, v: &[T]) -> Vec<(wgpu::Buffer, u32)> {
    let n = chunk_len(std::mem::size_of::<T>(), device.limits().max_buffer_size);
    v.chunks(n)
        .map(|c| {
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytemuck::cast_slice(c), usage: wgpu::BufferUsages::VERTEX });
            (buf, c.len() as u32)
        })
        .collect()
}

struct Target {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    out: wgpu::TextureView,
    /// The texture of `out`, to read it back (tests)
    out_texture: wgpu::Texture,
}

pub struct Renderer {
    pictures: wgpu::RenderPipeline,
    picture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Pictures read, by file (None: it couldn't be read)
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
    /// Changes when a mesh is uploaded: the last image is stale
    generation: u64,
    /// What the last image showed
    last: Option<FrameKey>,
}

/// The calls, size, background and mesh generation of an image.
type FrameKey = (Vec<DrawCall>, [u32; 2], [u8; 3], u64);

impl Renderer {
    pub fn new(rs: &egui_wgpu::RenderState) -> Renderer {
        let device = &rs.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("drawing"),
            source: wgpu::ShaderSource::Wgsl(include_str!("lines.wgsl").into()),
        });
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
        // IMAGEs: the view's uniform and the picture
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
        let (uniform, bind_group) = Self::uniforms(device, &layout, 16);
        Renderer { pictures, picture_layout, sampler, textures: std::collections::HashMap::new(), lines, tris, dots, wide, layout, uniform, uniform_slots: 16, bind_group, meshes: Vec::new(), target: None, texture: None, generation: 0, last: None }
    }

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

    /// Uploads mesh `slot` (replacing what it had), one part, always drawn. `color` overrides every shape's
    /// colour (a highlight).
    pub fn set_mesh(&mut self, rs: &egui_wgpu::RenderState, slot: usize, shapes: &Shapes, color: Option<[u8; 3]>) {
        if self.meshes.len() <= slot {
            self.meshes.resize_with(slot + 1, Mesh::default);
        }
        // the old one goes first: the new one may need its memory
        self.meshes[slot] = Mesh::default();
        let part = self.build_part(rs, shapes, color, 0, DVec2::NEG_INFINITY, DVec2::INFINITY);
        self.meshes[slot].parts = vec![part];
        self.generation += 1;
    }

    /// Mesh `slot` in parts (a drawing's chunks): only parts whose key changed are uploaded, those beyond the
    /// list removed. The number of parts uploaded.
    pub fn set_parts(&mut self, rs: &egui_wgpu::RenderState, slot: usize, parts: &[PartIn], color: Option<[u8; 3]>) -> usize {
        if self.meshes.len() <= slot {
            self.meshes.resize_with(slot + 1, Mesh::default);
        }
        let mut uploaded = 0;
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

    /// The buffers of one part
    fn build_part(&mut self, rs: &egui_wgpu::RenderState, shapes: &Shapes, color: Option<[u8; 3]>, key: u64, lo: DVec2, hi: DVec2) -> Part {
        let rgba = |rgb: [u8; 3]| {
            let c = color.unwrap_or(rgb);
            [c[0], c[1], c[2], 255]
        };
        let mut lines: Vec<Vertex> = Vec::new();
        for s in &shapes.strokes {
            let c = rgba(s.rgb);
            for w in s.points.windows(2) {
                lines.push(vertex(w[0], c));
                lines.push(vertex(w[1], c));
            }
        }
        let mut tris: Vec<Vertex> = Vec::new();
        for f in &shapes.fills {
            let c = rgba(f.rgb);
            for t in &f.triangles {
                tris.extend(t.iter().map(|p| vertex(*p, c)));
            }
        }
        let dots: Vec<Vertex> = shapes.dots.iter().map(|d| vertex(d.at, rgba(d.rgb))).collect();
        let thin = s2d_core::lineweights::THIN as f64 / 100.0;
        // the lines wider than thin: with their own widths, and on paper with the plot pens' (only when a pen
        // changes some): both kept, so that going from the Model to paper uploads nothing again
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
        let wide = segments(&|s| s.width);
        let pens = shapes.strokes.iter().any(|s| s.pen > 0.0 && s.pen != s.width).then(|| segments(&|s| if s.pen > 0.0 { s.pen } else { s.width }));
        let widest = wide.iter().chain(pens.iter().flatten()).map(|w| w.width).fold(0.0f32, f32::max);
        let wide = upload(&rs.device, "wide", &wide);
        let wide_pens = pens.map(|p| upload(&rs.device, "wide pens", &p));
        let mut pictures = Vec::new();
        for p in &shapes.pictures {
            if !self.picture(rs, &p.path) {
                continue;
            }
            // the lower left corner is the picture's bottom row: v = 1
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

    /// Reads a picture the first time it is asked for; whether it can be drawn.
    fn picture(&mut self, rs: &egui_wgpu::RenderState, path: &str) -> bool {
        if let Some(t) = self.textures.get(path) {
            return t.is_some();
        }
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

    /// Draws the calls at `size` pixels and gives the texture egui shows.
    pub fn draw(&mut self, rs: &egui_wgpu::RenderState, calls: &[DrawCall], size: [u32; 2], background: [u8; 3]) -> Option<egui::TextureId> {
        let max = rs.device.limits().max_texture_dimension_2d;
        let size = [size[0].clamp(1, max), size[1].clamp(1, max)];
        let key = (calls.to_vec(), size, background, self.generation);
        if self.last.as_ref() == Some(&key) {
            return self.texture;
        }
        self.last = Some(key);
        self.ensure_target(rs, size);
        if calls.len() as u64 > self.uniform_slots {
            self.uniform_slots = (calls.len() as u64).next_power_of_two();
            (self.uniform, self.bind_group) = Self::uniforms(&rs.device, &self.layout, self.uniform_slots);
        }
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
                let Some(mesh) = self.meshes.get(c.mesh) else { continue };
                let [x0, y0, x1, y1] = c.clip.unwrap_or([0, 0, size[0], size[1]]);
                let (x0, y0) = (x0.min(size[0]), y0.min(size[1]));
                let (x1, y1) = (x1.clamp(x0, size[0]), y1.clamp(y0, size[1]));
                if x1 == x0 || y1 == y0 {
                    continue;
                }
                pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                pass.set_bind_group(0, &self.bind_group, &[(i as u64 * UNIFORM_STRIDE) as u32]);
                // what the clip shows, in the drawing
                let full = DVec2::new(size[0] as f64, size[1] as f64);
                let a = c.view.to_world(DVec2::new(x0 as f64, y1 as f64), full);
                let b = c.view.to_world(DVec2::new(x1 as f64, y0 as f64), full);
                for mesh in mesh.parts.iter().filter(|p| {
                    // a margin for wide lines and dots
                    let m = (4.0 + p.widest as f64 * c.px_per_mm.max(0.0)) / c.view.zoom;
                    p.lo.x <= b.x + m && p.hi.x >= a.x - m && p.lo.y <= b.y + m && p.hi.y >= a.y - m
                }) {
                // pictures first, under the rest
                for (path, buf) in &mesh.pictures {
                    let Some(Some(group)) = self.textures.get(path) else { continue };
                    pass.set_pipeline(&self.pictures);
                    pass.set_bind_group(1, group, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..6, 0..1);
                }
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

    /// The last image drawn, RGBA by rows (for tests: it waits for the GPU)
    pub fn pixels(&self, rs: &egui_wgpu::RenderState) -> Option<([u32; 2], Vec<u8>)> {
        let t = self.target.as_ref()?;
        let [w, h] = t.size;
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
        // 256 MiB of 20-byte vertices
        let n = chunk_len(20, 268_435_456);
        assert!(n * 20 <= 268_435_456 && n % 6 == 0 && (n + 6) * 20 > 268_435_456);
        assert_eq!(chunk_len(20, 10), 6);
        // the drawing that failed: 281 529 880 bytes of lines in two pieces
        assert_eq!((281_529_880 / 20usize).div_ceil(n), 2);
    }
}
