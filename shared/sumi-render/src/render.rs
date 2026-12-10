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
/// The sun's shadow map, px a side (Gambas: 4096 over the model's bounds)
const SHADOW_SIZE: u32 = 4096;

/// How the 3D view draws faces (`fModels.ViewModes`; plans always shaded).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Each surface with its texture (projected from the three axes, as Gambas' default mode), else its colour
    Textured,
    /// As Textured, without the edges: the surfaces alone, as a rendering
    Rendered,
    Shaded,
    /// Colours and the sun's shadows (Gambas' shadows mode)
    Shadows,
    /// Edges, the faces in the background colour hiding what is behind them
    Hidden,
    Wireframe,
    XRay,
}

/// The vertex on the GPU: 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuVertex {
    pos: [f32; 3],
    n: [i8; 4],
    c: [u8; 4],
    t: u32,
    uv: [f32; 2],
}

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
    /// The eye (xyz) and how much light it carries (w: the inside views)
    pub eye: [f32; 4],
    /// x: the haze's density (per meter), y: 1 = the sun's shadows, zw: unused
    pub look: [f32; 4],
    /// The sun's view-projection (its shadow map)
    pub shadow_vp: [[f32; 4]; 4],
}

impl Uniforms {
    /// Where the eye is, the light it carries (0 outside, about 0.5 inside) and the haze (0: none).
    pub fn with_eye(mut self, eye: [f32; 3], headlight: f32, haze: f32) -> Self {
        self.eye = [eye[0], eye[1], eye[2], headlight];
        self.look[0] = haze;
        self
    }

    /// Shades with the sun's shadow map (its view-projection).
    pub fn with_shadows(mut self, vp: Option<Mat4>) -> Self {
        if let Some(vp) = vp {
            self.look[1] = 1.0;
            self.shadow_vp = vp.to_cols_array_2d();
        }
        self
    }

    /// Draws the textured faces with their textures.
    pub fn with_textures(mut self, on: bool) -> Self {
        self.light[3] = if on { 1.0 } else { 0.0 };
        self
    }

    /// Edges in light colours on the dark view (wireframe), or that and the faces in the background colour
    /// (`background`: hidden lines).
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
            // textures: set by `with_textures`
            clip: [clip.0, clip.1, if unlit { 1.0 } else { 0.0 }, alpha],
            tint,
            eye: [0.0, 0.0, 0.0, 0.0],
            look: [0.0; 4],
            shadow_vp: Mat4::IDENTITY.to_cols_array_2d(),
        }
    }
}

/// How many textures the view holds at once.
pub const MAX_TEXTURES: usize = 128;
/// Each texture's size on the GPU (resized to it), with its mipmaps.
const TEX_SIZE: u32 = 512;

/// One texture's placement and colour factor, as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct TexParams {
    /// 1 / tile size, rotation (radians), offset u, v
    pub place: [f32; 4],
    /// Linear RGBA
    pub factor: [f32; 4],
    /// Metallic, roughness, the normal map's scale, 1 = it has a normal map
    pub pbr: [f32; 4],
    /// x: 1 = laid on the vertices' UVs (a mesh Asset's own material) instead of from the three axes;
    /// y: alpha below this is cut away (`MASK`), 0 = not cut; zw: unused
    pub uv: [f32; 4],
}

/// A texture ready to upload: its colour map (sRGB, any size; none = the factor alone), its normal map (linear,
/// OpenGL convention) and its params.
pub struct TexImage {
    pub rgba: Option<image::RgbaImage>,
    pub normal: Option<image::RgbaImage>,
    pub params: TexParams,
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
    /// What is shown: the scene with its ambient occlusion
    out: wgpu::TextureView,
    /// Its texture, to read the image back (snapshots)
    out_tex: wgpu::Texture,
    /// The occlusion before it is blurred
    ao_tex: wgpu::TextureView,
    ao_group: wgpu::BindGroup,
    comp_group: wgpu::BindGroup,
    /// The prepass's depth (OpenGL)
    single: Option<wgpu::TextureView>,
}

/// The ambient occlusion's parameters: the projection (its x and y scale, and what turns depth into distance) and
/// how strong it is (0: off, the scene copied as it is).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct AoParams {
    /// P00, P11, P22, P32 of a perspective projection
    pub proj: [f32; 4],
    /// strength (0..1), radius m, _, _
    pub look: [f32; 4],
}

pub struct Renderer {
    /// OpenGL's depth-only pass for the occlusion (`gl_source`); none elsewhere, which reads the view's own depth
    prepass: Option<wgpu::RenderPipeline>,
    ao_pipeline: wgpu::RenderPipeline,
    ao_layout: wgpu::BindGroupLayout,
    comp_pipeline: wgpu::RenderPipeline,
    comp_layout: wgpu::BindGroupLayout,
    ao_uniform: wgpu::Buffer,
    tri: wgpu::RenderPipeline,
    xray: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    /// The flames: squares facing the camera, light added through them (`fs_fire`)
    fire_pipeline: wgpu::RenderPipeline,
    fire_uniform: wgpu::Buffer,
    fire_group: wgpu::BindGroup,
    fire_verts: Option<wgpu::Buffer>,
    fire_n: u32,
    shadow_map: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_uniform: wgpu::Buffer,
    shadow_group: wgpu::BindGroup,
    /// The shadow map is drawn again before the next frame (the scene changed)
    pub shadow_dirty: bool,
    /// A mesh or texture changed since the last image: draw again even if the camera didn't move
    pub fresh: bool,
    /// The ambient occlusion of the next image (strength 0: none)
    pub ao: AoParams,
    /// What the last image was drawn with (uniforms, size, mode...): the same again reuses it
    last: Vec<u8>,
    uniforms: [wgpu::Buffer; 4],
    groups: [wgpu::BindGroup; 4],
    /// The right eye's: uniforms and their groups (VR side by side)
    uniforms_r: [wgpu::Buffer; 4],
    groups_r: [wgpu::BindGroup; 4],
    /// Side by side: the uniforms of the right eye; the image is two views, the left one with `u` of `draw`
    pub stereo: Option<[Uniforms; 4]>,
    tex_layout: wgpu::BindGroupLayout,
    tex_group: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    tex_params: wgpu::Buffer,
    target: Option<Target>,
    pub texture: Option<egui::TextureId>,
    /// The drawing plane's dot grid and the axes (3D only)
    pub helpers: Mesh,
    point: wgpu::RenderPipeline,
    pub scene: Mesh,
    pub selected: Mesh,
    /// What is seen through when one installation is in focus (drawn see-through over the rest)
    pub ghost: Mesh,
    /// Glass and whatever has its own transparency: see-through over the scene
    pub glass: Mesh,
    pub hovered: Mesh,
}

/// Layers of a texture array of `n` images. wgpu's OpenGL backend guesses the kind of texture from the count (one
/// layer: a plain 2D one; six or a multiple, square: cube maps), and the shader then reads black: never those.
fn array_layers(n: usize) -> u32 {
    let n = n.max(2) as u32;
    if n % 6 == 0 { n + 1 } else { n }
}

/// The shader for OpenGL. wgpu's backend there can't read a multisampled texture (it makes it a plain 2D one) and GLSL
/// has no `textureLoad` from a depth one: the occlusion reads a depth of its own, one sample, as floats.
fn gl_source(wgsl: &str) -> String {
    wgsl.replace("var ao_depth: texture_depth_multisampled_2d;", "var ao_depth: texture_2d<f32>;")
        .replace("return textureLoad(ao_depth, q, 0); }", "return textureLoad(ao_depth, q, 0).x; }")
}

/// The most fires a view draws.
pub const MAX_FIRES: usize = 32;

/// A fire: where its foot is, the foot's radius, how high the flames go, and a number so two fires don't dance together.
#[derive(Clone, Copy, Debug)]
pub struct Fire {
    pub base: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub seed: f32,
}

impl Renderer {
    /// The fires of the next draws: a square for each, facing the camera (`right`, `up`: its axes in the world). The view
    /// is drawn again, as flames move; call it with none to clear them.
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sumi"),
            bind_group_layouts: &[Some(&bgl), Some(&tex_layout)],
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
        let mk = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("u"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let uniforms = [mk(), mk(), mk(), mk()];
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
        // the sun's shadow map: drawn again only when the scene changes (Gambas' PrepareShadows)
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
        Renderer {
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
            last: Vec::new(),
            tri,
            xray,
            line,
            fire_pipeline,
            fire_uniform,
            fire_group,
            fire_verts: None,
            fire_n: 0,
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

    /// Uploads the textures: texture id k (1..) is `images[k - 1]`.
    pub fn set_textures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, images: &[TexImage]) {
        self.fresh = true;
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

    /// The texture array (one layer per image, a white one where there is none) and its bind group.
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
        // the colour maps (sRGB) and the normal maps (linear): one layer per image each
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

    /// The last image drawn, read back from the GPU: width, height and RGBA rows top down (BCF snapshots).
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
        // opaque: the composite may leave alpha below 1
        for a in px.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
        Some((w, h, px))
    }

    /// Draws the view: `u` for the scene, then the selection and the hovered element with their tints.
    pub fn draw(
        &mut self,
        rs: &egui_wgpu::RenderState,
        mode: Mode,
        size: [u32; 2],
        background: [f32; 3],
        u: [Uniforms; 4],
        show_helpers: bool,
    ) {
        // never bigger than the GPU takes (egui lays out a first frame on a 10000-point screen before it knows the window)
        let max = rs.device.limits().max_texture_dimension_2d;
        let size = [size[0].clamp(1, max), size[1].clamp(1, max)];
        // nothing changed: the last image stands (a big model costs a whole draw on every mouse move otherwise)
        let mut key: Vec<u8> = bytemuck::cast_slice(&u).to_vec();
        key.extend_from_slice(bytemuck::cast_slice(&size));
        key.extend_from_slice(bytemuck::cast_slice(&background));
        key.push(mode as u8);
        key.push(show_helpers as u8);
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
        for (b, u) in self.uniforms.iter().zip(u.iter()) {
            rs.queue.write_buffer(b, 0, bytemuck::bytes_of(u));
        }
        let stereo = self.stereo.is_some();
        if let Some(r) = &self.stereo {
            for (b, u) in self.uniforms_r.iter().zip(r.iter()) {
                rs.queue.write_buffer(b, 0, bytemuck::bytes_of(u));
            }
        }
        let mut enc = rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("view"),
            });
        // the sun's shadow map, when shadows are on and the scene changed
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
        // without occlusion (plans, line modes) the scene is resolved straight into what is shown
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
                pass.set_bind_group(1, &self.tex_group, &[]);
                // the grid's dots (in the helpers' triangle buffer, drawn as points) and the axes, under the model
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
                    // uniform sets: 0 scene, 3 ghost, 0 glass, 1 selection, 2 hover
                    let g = [0, 3, 0, 1, 2][k];
                    pass.set_bind_group(0, &groups[g], &[]);
                    if k == 2 {
                        // glass: see-through, hiding nothing (wireframe draws none)
                        if let (Some(b), true) = (&m.tris, mode != Mode::Wireframe) {
                            pass.set_pipeline(&self.xray);
                            pass.set_vertex_buffer(0, b.slice(..));
                            pass.draw(0..m.n_tris, 0..1);
                        }
                        continue;
                    }
                    if k == 1 {
                        // the rest, see-through: faces that hide nothing, faint edges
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
                    // the scene's faces as the mode says; the selection and hover always solid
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
                    // without edges, the scene's (what is selected or under the cursor keeps them)
                    if k == 0 && mode == Mode::Rendered {
                        continue;
                    }
                    if let Some(b) = &m.lines {
                        pass.set_pipeline(&self.line);
                        pass.set_vertex_buffer(0, b.slice(..));
                        pass.draw(0..m.n_lines, 0..1);
                    }
                }
                // the flames, over everything (light added, hidden by what is in front)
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
        // OpenGL: what writes depth in the view (the scene, the selection, the hover), again, one sample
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
            let solid = mode != Mode::XRay && mode != Mode::Wireframe;
            for (m, g) in [(&self.scene, 0), (&self.selected, 1), (&self.hovered, 2)] {
                if let (Some(b), true) = (&m.tris, solid) {
                    pass.set_bind_group(0, &self.groups[g], &[]);
                    pass.set_vertex_buffer(0, b.slice(..));
                    pass.draw(0..m.n_tris, 0..1);
                }
            }
        }
        // the ambient occlusion: computed from the depth, then blurred and laid on the scene into what is shown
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
