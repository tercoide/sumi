//! The 3D view's GPU side: an offscreen colour (MSAA, resolved into a texture egui shows) and depth target,
//! one pipeline for triangles and one for lines, and three sets of buffers: what is shown, the selection and the
//! hovered element (drawn again on top with a tint).

use bytemuck::{Pod, Zeroable};
use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use glam::Mat4;
use sumi_geom::Vertex;

const SAMPLES: u32 = 4;
// egui shows a native texture as it is: the shader writes sRGB values itself
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// How the 3D view draws faces (`fModels.ViewModes`; plans always shaded).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Shaded,
    Wireframe,
    XRay,
}

/// The vertex on the GPU: 20 bytes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuVertex {
    pos: [f32; 3],
    n: [i8; 4],
    c: [u8; 4],
}

impl From<&Vertex> for GpuVertex {
    fn from(v: &Vertex) -> Self {
        let q = |f: f32| (f.clamp(-1.0, 1.0) * 127.0).round() as i8;
        let b = |f: f32| (f.clamp(0.0, 1.0) * 255.0).round() as u8;
        GpuVertex {
            pos: v.pos,
            n: [q(v.normal[0]), q(v.normal[1]), q(v.normal[2]), 0],
            c: [b(v.color[0]), b(v.color[1]), b(v.color[2]), b(v.color[3])],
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
}

impl Uniforms {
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
            clip: [clip.0, clip.1, if unlit { 1.0 } else { 0.0 }, alpha],
            tint,
        }
    }
}

/// A set of triangles and lines on the GPU.
#[derive(Default)]
pub struct Mesh {
    tris: Option<wgpu::Buffer>,
    lines: Option<wgpu::Buffer>,
    n_tris: u32,
    n_lines: u32,
}

impl Mesh {
    pub fn upload(&mut self, device: &wgpu::Device, tris: &[GpuVertex], lines: &[GpuVertex]) {
        let mk = |data: &[GpuVertex], label| {
            (!data.is_empty()).then(|| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytemuck::cast_slice(data),
                    usage: wgpu::BufferUsages::VERTEX,
                })
            })
        };
        self.tris = mk(tris, "tris");
        self.lines = mk(lines, "lines");
        self.n_tris = tris.len() as u32;
        self.n_lines = lines.len() as u32;
    }
}

struct Target {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    resolve: wgpu::TextureView,
    depth: wgpu::TextureView,
}

pub struct Renderer {
    tri: wgpu::RenderPipeline,
    xray: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    uniforms: [wgpu::Buffer; 3],
    groups: [wgpu::BindGroup; 3],
    target: Option<Target>,
    pub texture: Option<egui::TextureId>,
    pub scene: Mesh,
    pub selected: Mesh,
    pub hovered: Mesh,
}

impl Renderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sumi"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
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
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sumi"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Unorm8x4];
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
                    // faces a little behind their edges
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
        // X-ray: see-through faces that hide nothing
        let xray = pipeline(wgpu::PrimitiveTopology::TriangleList, "fs_tri", 2, false);
        let line = pipeline(wgpu::PrimitiveTopology::LineList, "fs_line", 0, true);
        let mk = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("u"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let uniforms = [mk(), mk(), mk()];
        let group = |b: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("u"),
                layout: &bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: b.as_entire_binding(),
                }],
            })
        };
        let groups = [
            group(&uniforms[0]),
            group(&uniforms[1]),
            group(&uniforms[2]),
        ];
        Renderer {
            tri,
            xray,
            line,
            uniforms,
            groups,
            target: None,
            texture: None,
            scene: Mesh::default(),
            selected: Mesh::default(),
            hovered: Mesh::default(),
        }
    }

    fn ensure_target(&mut self, rs: &egui_wgpu::RenderState, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let device = &rs.device;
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
        let target = Target {
            size,
            msaa: tex(COLOR, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT),
            resolve: tex(
                COLOR,
                1,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            depth: tex(DEPTH, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT),
        };
        let mut r = rs.renderer.write();
        match self.texture {
            Some(id) => r.update_egui_texture_from_wgpu_texture(
                device,
                &target.resolve,
                wgpu::FilterMode::Linear,
                id,
            ),
            None => {
                self.texture = Some(r.register_native_texture(
                    device,
                    &target.resolve,
                    wgpu::FilterMode::Linear,
                ))
            }
        }
        self.target = Some(target);
    }

    /// Draws the view: `u` for the scene, then the selection and the hovered element with their tints.
    pub fn draw(
        &mut self,
        rs: &egui_wgpu::RenderState,
        mode: Mode,
        size: [u32; 2],
        background: [f32; 3],
        u: [Uniforms; 3],
    ) {
        let size = [size[0].max(1), size[1].max(1)];
        self.ensure_target(rs, size);
        let Some(t) = &self.target else { return };
        for (b, u) in self.uniforms.iter().zip(u.iter()) {
            rs.queue.write_buffer(b, 0, bytemuck::bytes_of(u));
        }
        let mut enc = rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("view"),
            });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("view"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(&t.resolve),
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
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            for (k, m) in [&self.scene, &self.selected, &self.hovered]
                .into_iter()
                .enumerate()
            {
                pass.set_bind_group(0, &self.groups[k], &[]);
                // the scene's faces as the mode says; the selection and hover always solid
                let faces = if k == 0 { mode } else { Mode::Shaded };
                if let (Some(b), true) = (&m.tris, faces != Mode::Wireframe) {
                    pass.set_pipeline(if faces == Mode::XRay {
                        &self.xray
                    } else {
                        &self.tri
                    });
                    pass.set_vertex_buffer(0, b.slice(..));
                    pass.draw(0..m.n_tris, 0..1);
                }
                if let Some(b) = &m.lines {
                    pass.set_pipeline(&self.line);
                    pass.set_vertex_buffer(0, b.slice(..));
                    pass.draw(0..m.n_lines, 0..1);
                }
            }
        }
        rs.queue.submit([enc.finish()]);
    }
}
