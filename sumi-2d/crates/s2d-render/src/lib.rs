//! sumi-2d's drawing on the GPU, in an offscreen texture that egui shows (as sumi-designer's view).
//!
//! The drawing's strokes are uploaded once, as a line list relative to the drawing's origin (its bounds' center,
//! so that f32 keeps the precision of large coordinates); a pan or zoom only changes the view uniform, and the
//! image is redrawn only when the view, the size or the strokes changed.

use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use glam::DVec2;
use s2d_core::geometry::Stroke;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;

/// What part of the drawing the view shows.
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
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    color: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    center: [f32; 2],
    scale: [f32; 2],
}

struct Target {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    out: wgpu::TextureView,
}

pub struct Renderer {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    lines: Option<(wgpu::Buffer, u32)>,
    origin: DVec2,
    target: Option<Target>,
    texture: Option<egui::TextureId>,
    /// What the last image showed: nothing to redraw while it is the same
    last: Option<(Uniform, [u32; 2], [u8; 3])>,
}

impl Renderer {
    pub fn new(rs: &egui_wgpu::RenderState) -> Renderer {
        let device = &rs.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lines"),
            source: wgpu::ShaderSource::Wgsl(include_str!("lines.wgsl").into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lines"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lines"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::LineList, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        Renderer { pipeline, uniform, bind_group, lines: None, origin: DVec2::ZERO, target: None, texture: None, last: None }
    }

    /// Uploads the strokes to draw (a new drawing or sheet).
    pub fn set_strokes(&mut self, rs: &egui_wgpu::RenderState, strokes: &[Stroke]) {
        self.origin = s2d_core::geometry::bounds(strokes).map_or(DVec2::ZERO, |(lo, hi)| (lo + hi) / 2.0);
        let mut v: Vec<Vertex> = Vec::new();
        for s in strokes {
            let color = [s.rgb[0], s.rgb[1], s.rgb[2], 255];
            for w in s.points.windows(2) {
                for p in w {
                    let q = *p - self.origin;
                    v.push(Vertex { pos: [q.x as f32, q.y as f32], color });
                }
            }
        }
        self.lines = (!v.is_empty()).then(|| {
            let buf = rs.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("lines"),
                contents: bytemuck::cast_slice(&v),
                usage: wgpu::BufferUsages::VERTEX,
            });
            (buf, v.len() as u32)
        });
        self.last = None;
    }

    /// Draws the view at `size` pixels and gives the texture egui shows.
    pub fn draw(&mut self, rs: &egui_wgpu::RenderState, view: &View, size: [u32; 2], background: [u8; 3]) -> Option<egui::TextureId> {
        let max = rs.device.limits().max_texture_dimension_2d;
        let size = [size[0].clamp(1, max), size[1].clamp(1, max)];
        let c = view.center - self.origin;
        let u = Uniform {
            center: [c.x as f32, c.y as f32],
            scale: [(2.0 * view.zoom / size[0] as f64) as f32, (2.0 * view.zoom / size[1] as f64) as f32],
        };
        if self.last == Some((u, size, background)) {
            return self.texture;
        }
        self.last = Some((u, size, background));
        self.ensure_target(rs, size);
        let t = self.target.as_ref()?;
        rs.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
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
            if let Some((buf, n)) = &self.lines {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
        }
        rs.queue.submit([enc.finish()]);
        self.texture
    }

    fn ensure_target(&mut self, rs: &egui_wgpu::RenderState, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let tex = |samples, usage| {
            rs.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("view"),
                    size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format: COLOR,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let msaa = tex(SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let out = tex(1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let mut r = rs.renderer.write();
        match self.texture {
            Some(id) => r.update_egui_texture_from_wgpu_texture(&rs.device, &out, wgpu::FilterMode::Linear, id),
            None => self.texture = Some(r.register_native_texture(&rs.device, &out, wgpu::FilterMode::Linear)),
        }
        self.target = Some(Target { size, msaa, out });
    }
}
