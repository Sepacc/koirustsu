//! wgpu 3D toon + outline renderer with 4x MSAA and Koikatsu ramp lookup texture.

use crate::procedural::{GpuVertex, RenderSubmesh};
use bytemuck::{Pod, Zeroable};
use eframe::egui;
use eframe::wgpu;
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct SceneUniform {
    view_proj: [[f32; 4]; 4],
    light_dir: [f32; 4],
    camera_pos: [f32; 4],
    outline_color: [f32; 4],
    ramp_params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct MaterialUniform {
    base_color: [f32; 4],
    color2: [f32; 4],
    color3: [f32; 4],
    color4: [f32; 4],
    shadow_color: [f32; 4],
    params: [f32; 4],
    extra: [f32; 4],
    extra2: [f32; 4],
    pat_color1: [f32; 4],
    pat_color2: [f32; 4],
    pat_color3: [f32; 4],
    pat_uv12: [f32; 4],
    pat_uv3: [f32; 4],
    surf_params: [f32; 4],
    surf_params2: [f32; 4],
    surf_color: [f32; 4],
}

struct GpuDrawItem {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    mat_bind_group: wgpu::BindGroup,
    kind: u32,
    double_sided: bool,
    transparent_overlay: bool,
    alpha_layer: u8,
    through_hair: bool,
}

struct CachedTexture {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    byte_size: usize,
    last_used: u64,
}

pub struct CameraState {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_deg: f32,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.95, 0.0),
            yaw: 0.0,
            pitch: 0.08,
            distance: 2.15,
            fov_deg: 32.0,
        }
    }
}

impl CameraState {
    pub fn eye_pos(&self) -> Vec3 {
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        let sy = self.yaw.sin();
        let cy = self.yaw.cos();
        self.target + Vec3::new(sy * cp, sp, cy * cp) * self.distance
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let eye = self.eye_pos();
        let view = Mat4::look_at_lh(eye, self.target, Vec3::Y);
        let proj = Mat4::perspective_lh(
            self.fov_deg.to_radians(),
            aspect.max(0.1),
            0.01,
            50.0,
        );
        proj * view
    }
}

fn srgb_to_linear_channel(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb_to_linear(c: [f32; 4]) -> [f32; 4] {
    [
        srgb_to_linear_channel(c[0].clamp(0.0, 1.0)),
        srgb_to_linear_channel(c[1].clamp(0.0, 1.0)),
        srgb_to_linear_channel(c[2].clamp(0.0, 1.0)),
        c[3],
    ]
}

const MSAA_SAMPLES: u32 = 4;

pub struct SceneRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    scene_buffer: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    mat_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipeline_cull_back: wgpu::RenderPipeline,
    pipeline_double_sided: wgpu::RenderPipeline,
    pipeline_hair_cull_back: wgpu::RenderPipeline,
    pipeline_hair_double_sided: wgpu::RenderPipeline,
    pipeline_alpha_blend: wgpu::RenderPipeline,
    pipeline_alpha_cull_front: wgpu::RenderPipeline,
    pipeline_alpha_cull_back: wgpu::RenderPipeline,
    pipeline_through_hair: wgpu::RenderPipeline,
    pipeline_outline: wgpu::RenderPipeline,

    target_size: [u32; 2],
    color_tex: Option<wgpu::Texture>,
    color_view: Option<wgpu::TextureView>,
    msaa_view: Option<wgpu::TextureView>,
    depth_view: Option<wgpu::TextureView>,
    egui_tex_id: Option<egui::TextureId>,

    _ramps_tex: CachedTexture,
    _lut_tex: CachedTexture,
    white_tex: CachedTexture,
    cache_dir: PathBuf,
    tex_cache: HashMap<(String, bool), CachedTexture>,
    tex_cache_bytes: usize,
    tex_cache_gen: u64,
    draw_items: Vec<GpuDrawItem>,
}

impl SceneRenderer {
    pub fn new(render_state: &eframe::egui_wgpu::RenderState, cache_dir: &Path) -> Self {
        Self::new_with_device(render_state.device.clone(), render_state.queue.clone(), cache_dir)
    }

    pub fn new_with_device(device: wgpu::Device, queue: wgpu::Queue, cache_dir: &Path) -> Self {

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("koirustsu_toon_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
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

        let mat_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mat_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                tex_entry(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex_entry(6),
                tex_entry(7),
                tex_entry(8),
                tex_entry(9),
                tex_entry(10),
                tex_entry(11),
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("koirustsu_pipeline_layout"),
            bind_group_layouts: &[&scene_layout, &mat_layout],
            push_constant_ranges: &[],
        });

        let v_attrs = [
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 12,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 24,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 32,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 40,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x2,
            },
        ];
        let v_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &v_attrs,
        };

        let target_format = wgpu::TextureFormat::Rgba8UnormSrgb;

        let make_pipeline = |label: &str,
                             vs_entry: &str,
                             fs_entry: &str,
                             cull: Option<wgpu::Face>,
                             blend: Option<wgpu::BlendState>,
                             depth_write: bool,
                             depth_compare: wgpu::CompareFunction,
                             stencil: wgpu::StencilState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs_entry),
                    buffers: &[v_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs_entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: cull,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: depth_write,
                    depth_compare,
                    stencil,
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: MSAA_SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };

        let hair_stencil_face = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Always,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Replace,
        };
        let hair_stencil = wgpu::StencilState {
            front: hair_stencil_face,
            back: hair_stencil_face,
            read_mask: 0xFF,
            write_mask: 0xFF,
        };
        let through_hair_stencil_face = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Equal,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Keep,
        };
        let through_hair_stencil = wgpu::StencilState {
            front: through_hair_stencil_face,
            back: through_hair_stencil_face,
            read_mask: 0xFF,
            write_mask: 0x00,
        };

        let pipeline_cull_back = make_pipeline(
            "toon_cull_back",
            "vs_main",
            "fs_main",
            Some(wgpu::Face::Back),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
            wgpu::CompareFunction::LessEqual,
            wgpu::StencilState::default(),
        );
        let pipeline_double_sided = make_pipeline(
            "toon_double_sided",
            "vs_main",
            "fs_main",
            None,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
            wgpu::CompareFunction::LessEqual,
            wgpu::StencilState::default(),
        );
        let pipeline_hair_cull_back = make_pipeline(
            "toon_hair_cull_back",
            "vs_main",
            "fs_main",
            Some(wgpu::Face::Back),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
            wgpu::CompareFunction::LessEqual,
            hair_stencil.clone(),
        );
        let pipeline_hair_double_sided = make_pipeline(
            "toon_hair_double_sided",
            "vs_main",
            "fs_main",
            None,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            true,
            wgpu::CompareFunction::LessEqual,
            hair_stencil,
        );
        let pipeline_alpha_blend = make_pipeline(
            "toon_alpha_blend",
            "vs_main",
            "fs_main",
            None,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            wgpu::CompareFunction::LessEqual,
            wgpu::StencilState::default(),
        );
        let pipeline_alpha_cull_front = make_pipeline(
            "toon_alpha_cull_front",
            "vs_main",
            "fs_main",
            Some(wgpu::Face::Front),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            wgpu::CompareFunction::LessEqual,
            wgpu::StencilState::default(),
        );
        let pipeline_alpha_cull_back = make_pipeline(
            "toon_alpha_cull_back",
            "vs_main",
            "fs_main",
            Some(wgpu::Face::Back),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            wgpu::CompareFunction::LessEqual,
            wgpu::StencilState::default(),
        );
        let pipeline_through_hair = make_pipeline(
            "toon_through_hair",
            "vs_main",
            "fs_main",
            Some(wgpu::Face::Back),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            wgpu::CompareFunction::Greater,
            through_hair_stencil,
        );
        let pipeline_outline = make_pipeline(
            "toon_outline",
            "vs_outline",
            "fs_outline",
            Some(wgpu::Face::Front),
            None,
            true,
            wgpu::CompareFunction::LessEqual,
            wgpu::StencilState::default(),
        );

        let scene_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene_uniform_buf"),
            size: std::mem::size_of::<SceneUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let ramps_tex = Self::build_ramps_texture(&device, &queue, cache_dir);
        let lut_tex = Self::build_lut_texture(&device, &queue, cache_dir);
        let ramp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ramp_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let lut_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("lut_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene_bg"),
            layout: &scene_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&ramps_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&ramp_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&lut_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&lut_sampler),
                },
            ],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tex_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let white_tex = Self::upload_rgba_texture(&device, &queue, "white_1x1", 1, 1, &[255, 255, 255, 255], true);

        Self {
            device,
            queue,
            scene_buffer,
            scene_bind_group,
            mat_layout,
            sampler,
            pipeline_cull_back,
            pipeline_double_sided,
            pipeline_hair_cull_back,
            pipeline_hair_double_sided,
            pipeline_alpha_blend,
            pipeline_alpha_cull_front,
            pipeline_alpha_cull_back,
            pipeline_through_hair,
            pipeline_outline,
            target_size: [0, 0],
            color_tex: None,
            color_view: None,
            msaa_view: None,
            depth_view: None,
            egui_tex_id: None,
            _ramps_tex: ramps_tex,
            _lut_tex: lut_tex,
            white_tex,
            cache_dir: cache_dir.to_path_buf(),
            tex_cache: HashMap::new(),
            tex_cache_bytes: 0,
            tex_cache_gen: 0,
            draw_items: Vec::new(),
        }
    }

    fn build_ramps_texture(device: &wgpu::Device, queue: &wgpu::Queue, cache_dir: &Path) -> CachedTexture {
        let mut pixels = vec![255u8; 256 * 7 * 4];
        let tex_dir = cache_dir.join("textures");
        for row in 0..7usize {
            let png_path = tex_dir.join(format!("gt_ramp_0{row}.png"));
            if let Ok(img) = image::open(&png_path) {
                let rgb = img.to_rgb8();
                let w = rgb.width().max(1);
                let y = rgb.height() / 2;
                for x in 0..256u32 {
                    let sx = (x * w / 256).min(w - 1);
                    let v = rgb.get_pixel(sx, y)[0];
                    let off = (row * 256 + x as usize) * 4;
                    pixels[off] = v;
                    pixels[off + 1] = v;
                    pixels[off + 2] = v;
                    pixels[off + 3] = 255;
                }
            } else {
                // Analytical fallback matching Koikatsu gt_ramp_00..06
                for x in 0..256usize {
                    let u = x as f32 / 255.0;
                    let v_f = match row {
                        0 => u,
                        1 => if u < 0.50 { 0.0 } else { 1.0 },
                        2 => u * u * (3.0 - 2.0 * u),
                        3 => if u < 0.1 { u * 4.0 } else if u < 0.53 { 0.38 } else { 1.0 },
                        4 => ((u - 0.05) / 0.43).clamp(0.0, 1.0),
                        5 => if u < 0.24 { 0.0 } else { 1.0 },
                        _ => 1.0,
                    };
                    let v = (v_f.clamp(0.0, 1.0) * 255.0).round() as u8;
                    let off = (row * 256 + x) * 4;
                    pixels[off] = v;
                    pixels[off + 1] = v;
                    pixels[off + 2] = v;
                    pixels[off + 3] = 255;
                }
            }
        }
        Self::upload_rgba_texture(device, queue, "koikatsu_ramps", 256, 7, &pixels, false)
    }

    fn build_lut_texture(device: &wgpu::Device, queue: &wgpu::Queue, cache_dir: &Path) -> CachedTexture {
        let mut volume = vec![255u8; 32 * 32 * 32 * 4];
        let lut_path = cache_dir.join("textures").join("Lut_Amount.png");
        let loaded = image::open(&lut_path).ok().map(|im| im.to_rgba8()).filter(|im| im.width() == 1024 && im.height() == 32);

        for b in 0..32u32 {
            for g in 0..32u32 {
                for r in 0..32u32 {
                    let dst = ((b * 32 * 32 + g * 32 + r) * 4) as usize;
                    if let Some(ref img) = loaded {
                        let px = b * 32 + r;
                        let py = 31 - g;
                        let p = img.get_pixel(px, py);
                        volume[dst] = p[0];
                        volume[dst + 1] = p[1];
                        volume[dst + 2] = p[2];
                        volume[dst + 3] = 255;
                    } else {
                        volume[dst] = ((r * 255) / 31) as u8;
                        volume[dst + 1] = ((g * 255) / 31) as u8;
                        volume[dst + 2] = ((b * 255) / 31) as u8;
                        volume[dst + 3] = 255;
                    }
                }
            }
        }

        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("koikatsu_lut_3d"),
            size: wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &volume,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * 32),
                rows_per_image: Some(32),
            },
            wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 32,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let byte_size = 32usize * 32 * 32 * 4;
        CachedTexture {
            _texture: tex,
            view,
            byte_size,
            last_used: 0,
        }
    }
}

pub(crate) enum DecodedTexture {
    Rgba8 { width: u32, height: u32, data: Vec<u8> },
    Bc1 { width: u32, height: u32, data: Vec<u8> },
    Bc3 { width: u32, height: u32, data: Vec<u8> },
}

fn flip_bc1_vertical(src: &[u8], width: u32, height: u32) -> Vec<u8> {
    let bx = (width / 4) as usize;
    let by = (height / 4) as usize;
    let row_bytes = bx * 8;
    let mut out = vec![0u8; by * row_bytes];
    for y in 0..by {
        let src_row = &src[(by - 1 - y) * row_bytes..(by - y) * row_bytes];
        let dst_row = &mut out[y * row_bytes..(y + 1) * row_bytes];
        for x in 0..bx {
            let s = &src_row[x * 8..x * 8 + 8];
            let d = &mut dst_row[x * 8..x * 8 + 8];
            d[0..4].copy_from_slice(&s[0..4]);
            d[4] = s[7];
            d[5] = s[6];
            d[6] = s[5];
            d[7] = s[4];
        }
    }
    out
}

fn flip_bc3_vertical(src: &[u8], width: u32, height: u32) -> Vec<u8> {
    let bx = (width / 4) as usize;
    let by = (height / 4) as usize;
    let row_bytes = bx * 16;
    let mut out = vec![0u8; by * row_bytes];
    for y in 0..by {
        let src_row = &src[(by - 1 - y) * row_bytes..(by - y) * row_bytes];
        let dst_row = &mut out[y * row_bytes..(y + 1) * row_bytes];
        for x in 0..bx {
            let s = &src_row[x * 16..x * 16 + 16];
            let d = &mut dst_row[x * 16..x * 16 + 16];
            d[0] = s[0];
            d[1] = s[1];
            let bits = (s[2] as u64)
                | ((s[3] as u64) << 8)
                | ((s[4] as u64) << 16)
                | ((s[5] as u64) << 24)
                | ((s[6] as u64) << 32)
                | ((s[7] as u64) << 40);
            let r0 = bits & 0xFFF;
            let r1 = (bits >> 12) & 0xFFF;
            let r2 = (bits >> 24) & 0xFFF;
            let r3 = (bits >> 36) & 0xFFF;
            let flipped = r3 | (r2 << 12) | (r1 << 24) | (r0 << 36);
            let fb = flipped.to_le_bytes();
            d[2..8].copy_from_slice(&fb[0..6]);
            d[8..12].copy_from_slice(&s[8..12]);
            d[12] = s[15];
            d[13] = s[14];
            d[14] = s[13];
            d[15] = s[12];
        }
    }
    out
}

#[inline]
fn rgb565_to_rgba(c: u16) -> [u8; 4] {
    let r = ((c >> 11) & 0x1F) as u8;
    let g = ((c >> 5) & 0x3F) as u8;
    let b = (c & 0x1F) as u8;
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2), 255]
}

fn decode_bc1_to_rgba(src: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let bx = w / 4;
    let by = h / 4;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..by {
        for x in 0..bx {
            let b = &src[(y * bx + x) * 8..][..8];
            let c0 = u16::from_le_bytes([b[0], b[1]]);
            let c1 = u16::from_le_bytes([b[2], b[3]]);
            let p0 = rgb565_to_rgba(c0);
            let p1 = rgb565_to_rgba(c1);
            let pal = if c0 > c1 {
                [
                    p0,
                    p1,
                    [
                        ((2 * p0[0] as u16 + p1[0] as u16 + 1) / 3) as u8,
                        ((2 * p0[1] as u16 + p1[1] as u16 + 1) / 3) as u8,
                        ((2 * p0[2] as u16 + p1[2] as u16 + 1) / 3) as u8,
                        255,
                    ],
                    [
                        ((p0[0] as u16 + 2 * p1[0] as u16 + 1) / 3) as u8,
                        ((p0[1] as u16 + 2 * p1[1] as u16 + 1) / 3) as u8,
                        ((p0[2] as u16 + 2 * p1[2] as u16 + 1) / 3) as u8,
                        255,
                    ],
                ]
            } else {
                [
                    p0,
                    p1,
                    [
                        ((p0[0] as u16 + p1[0] as u16) / 2) as u8,
                        ((p0[1] as u16 + p1[1] as u16) / 2) as u8,
                        ((p0[2] as u16 + p1[2] as u16) / 2) as u8,
                        255,
                    ],
                    [0, 0, 0, 0],
                ]
            };
            for py in 0..4 {
                let row_bits = b[4 + py];
                let dst_row = ((y * 4 + py) * w + x * 4) * 4;
                for px in 0..4 {
                    let ci = ((row_bits >> (px * 2)) & 3) as usize;
                    out[dst_row + px * 4..dst_row + px * 4 + 4].copy_from_slice(&pal[ci]);
                }
            }
        }
    }
    out
}

fn decode_bc3_to_rgba(src: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let bx = w / 4;
    let by = h / 4;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..by {
        for x in 0..bx {
            let b = &src[(y * bx + x) * 16..][..16];
            let a0 = b[0] as u16;
            let a1 = b[1] as u16;
            let mut apal = [0u8; 8];
            apal[0] = a0 as u8;
            apal[1] = a1 as u8;
            if a0 > a1 {
                for i in 1..=6u16 {
                    apal[(i + 1) as usize] = (((7 - i) * a0 + i * a1 + 3) / 7) as u8;
                }
            } else {
                for i in 1..=4u16 {
                    apal[(i + 1) as usize] = (((5 - i) * a0 + i * a1 + 2) / 5) as u8;
                }
                apal[6] = 0;
                apal[7] = 255;
            }
            let abits = (b[2] as u64)
                | ((b[3] as u64) << 8)
                | ((b[4] as u64) << 16)
                | ((b[5] as u64) << 24)
                | ((b[6] as u64) << 32)
                | ((b[7] as u64) << 40);
            let c0 = u16::from_le_bytes([b[8], b[9]]);
            let c1 = u16::from_le_bytes([b[10], b[11]]);
            let p0 = rgb565_to_rgba(c0);
            let p1 = rgb565_to_rgba(c1);
            let pal = [
                p0,
                p1,
                [
                    ((2 * p0[0] as u16 + p1[0] as u16 + 1) / 3) as u8,
                    ((2 * p0[1] as u16 + p1[1] as u16 + 1) / 3) as u8,
                    ((2 * p0[2] as u16 + p1[2] as u16 + 1) / 3) as u8,
                    255,
                ],
                [
                    ((p0[0] as u16 + 2 * p1[0] as u16 + 1) / 3) as u8,
                    ((p0[1] as u16 + 2 * p1[1] as u16 + 1) / 3) as u8,
                    ((p0[2] as u16 + 2 * p1[2] as u16 + 1) / 3) as u8,
                    255,
                ],
            ];
            for py in 0..4 {
                let row_bits = b[12 + py];
                let dst_row = ((y * 4 + py) * w + x * 4) * 4;
                for px in 0..4 {
                    let ci = ((row_bits >> (px * 2)) & 3) as usize;
                    let ai = ((abits >> ((py * 4 + px) * 3)) & 7) as usize;
                    let mut px_rgba = pal[ci];
                    px_rgba[3] = apal[ai];
                    out[dst_row + px * 4..dst_row + px * 4 + 4].copy_from_slice(&px_rgba);
                }
            }
        }
    }
    out
}

fn decode_ktex(bytes: &[u8], max_dim: u32, supports_bc: bool) -> Result<DecodedTexture, String> {
    if bytes.len() < 20 || &bytes[0..4] != b"KTEX" {
        return Err("invalid KTEX header".into());
    }
    let ver = u16::from_le_bytes([bytes[4], bytes[5]]);
    if ver != 1 {
        return Err(format!("unsupported KTEX version {ver}"));
    }
    let fmt = u16::from_le_bytes([bytes[6], bytes[7]]);
    let flags = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let width = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let height = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    if width == 0 || height == 0 {
        return Err("zero KTEX dimensions".into());
    }
    let bottom_up = (flags & 1) != 0;
    let payload = &bytes[20..];

    let resize_rgba_if_needed = |w: u32, h: u32, data: Vec<u8>| -> Result<DecodedTexture, String> {
        if w > max_dim || h > max_dim {
            let im = image::RgbaImage::from_raw(w, h, data).ok_or("bad rgba buffer")?;
            let dyn_im = image::DynamicImage::ImageRgba8(im).resize(
                max_dim,
                max_dim,
                image::imageops::FilterType::Triangle,
            );
            let out = dyn_im.into_rgba8();
            let (nw, nh) = out.dimensions();
            Ok(DecodedTexture::Rgba8 {
                width: nw,
                height: nh,
                data: out.into_raw(),
            })
        } else {
            Ok(DecodedTexture::Rgba8 {
                width: w,
                height: h,
                data,
            })
        }
    };

    match fmt {
        1 => {
            let need = (width / 4) as usize * (height / 4) as usize * 8;
            if width % 4 != 0 || height % 4 != 0 || payload.len() < need {
                return Err("truncated KTEX BC1".into());
            }
            let bc = if bottom_up {
                flip_bc1_vertical(&payload[..need], width, height)
            } else {
                payload[..need].to_vec()
            };
            if supports_bc && width <= max_dim && height <= max_dim {
                Ok(DecodedTexture::Bc1 {
                    width,
                    height,
                    data: bc,
                })
            } else {
                let rgba = decode_bc1_to_rgba(&bc, width, height);
                resize_rgba_if_needed(width, height, rgba)
            }
        }
        3 => {
            let need = (width / 4) as usize * (height / 4) as usize * 16;
            if width % 4 != 0 || height % 4 != 0 || payload.len() < need {
                return Err("truncated KTEX BC3".into());
            }
            let bc = if bottom_up {
                flip_bc3_vertical(&payload[..need], width, height)
            } else {
                payload[..need].to_vec()
            };
            if supports_bc && width <= max_dim && height <= max_dim {
                Ok(DecodedTexture::Bc3 {
                    width,
                    height,
                    data: bc,
                })
            } else {
                let rgba = decode_bc3_to_rgba(&bc, width, height);
                resize_rgba_if_needed(width, height, rgba)
            }
        }
        4 => {
            // RGBA8
            let w = width as usize;
            let h = height as usize;
            let need = w * h * 4;
            if payload.len() < need {
                return Err("truncated KTEX RGBA8".into());
            }
            let data = if bottom_up {
                let row_b = w * 4;
                let mut out = vec![0u8; need];
                for y in 0..h {
                    out[y * row_b..(y + 1) * row_b]
                        .copy_from_slice(&payload[(h - 1 - y) * row_b..(h - y) * row_b]);
                }
                out
            } else {
                payload[..need].to_vec()
            };
            resize_rgba_if_needed(width, height, data)
        }
        5 => {
            // RGB24 -> RGBA8
            let w = width as usize;
            let h = height as usize;
            let need = w * h * 3;
            if payload.len() < need {
                return Err("truncated KTEX RGB24".into());
            }
            let mut out = vec![255u8; w * h * 4];
            for y in 0..h {
                let sy = if bottom_up { h - 1 - y } else { y };
                let srow = &payload[sy * w * 3..(sy + 1) * w * 3];
                let drow = &mut out[y * w * 4..(y + 1) * w * 4];
                for x in 0..w {
                    drow[x * 4] = srow[x * 3];
                    drow[x * 4 + 1] = srow[x * 3 + 1];
                    drow[x * 4 + 2] = srow[x * 3 + 2];
                }
            }
            resize_rgba_if_needed(width, height, out)
        }
        6 => {
            // ARGB32 -> RGBA8
            let w = width as usize;
            let h = height as usize;
            let need = w * h * 4;
            if payload.len() < need {
                return Err("truncated KTEX ARGB32".into());
            }
            let mut out = vec![0u8; need];
            for y in 0..h {
                let sy = if bottom_up { h - 1 - y } else { y };
                let srow = &payload[sy * w * 4..(sy + 1) * w * 4];
                let drow = &mut out[y * w * 4..(y + 1) * w * 4];
                for x in 0..w {
                    drow[x * 4] = srow[x * 4 + 1];
                    drow[x * 4 + 1] = srow[x * 4 + 2];
                    drow[x * 4 + 2] = srow[x * 4 + 3];
                    drow[x * 4 + 3] = srow[x * 4];
                }
            }
            resize_rgba_if_needed(width, height, out)
        }
        7 => {
            // BGRA32 -> RGBA8
            let w = width as usize;
            let h = height as usize;
            let need = w * h * 4;
            if payload.len() < need {
                return Err("truncated KTEX BGRA32".into());
            }
            let mut out = vec![0u8; need];
            for y in 0..h {
                let sy = if bottom_up { h - 1 - y } else { y };
                let srow = &payload[sy * w * 4..(sy + 1) * w * 4];
                let drow = &mut out[y * w * 4..(y + 1) * w * 4];
                for x in 0..w {
                    drow[x * 4] = srow[x * 4 + 2];
                    drow[x * 4 + 1] = srow[x * 4 + 1];
                    drow[x * 4 + 2] = srow[x * 4];
                    drow[x * 4 + 3] = srow[x * 4 + 3];
                }
            }
            resize_rgba_if_needed(width, height, out)
        }
        8 => {
            // Alpha8 -> (0, 0, 0, a) matching UnityPy/PIL CONV_TABLE
            let w = width as usize;
            let h = height as usize;
            let need = w * h;
            if payload.len() < need {
                return Err("truncated KTEX ALPHA8".into());
            }
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                let sy = if bottom_up { h - 1 - y } else { y };
                let srow = &payload[sy * w..(sy + 1) * w];
                let drow = &mut out[y * w * 4..(y + 1) * w * 4];
                for x in 0..w {
                    drow[x * 4 + 3] = srow[x];
                }
            }
            resize_rgba_if_needed(width, height, out)
        }
        9 => {
            // R8 -> (r, 0, 0, 255) matching UnityPy/PIL CONV_TABLE
            let w = width as usize;
            let h = height as usize;
            let need = w * h;
            if payload.len() < need {
                return Err("truncated KTEX R8".into());
            }
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                let sy = if bottom_up { h - 1 - y } else { y };
                let srow = &payload[sy * w..(sy + 1) * w];
                let drow = &mut out[y * w * 4..(y + 1) * w * 4];
                for x in 0..w {
                    drow[x * 4] = srow[x];
                    drow[x * 4 + 3] = 255;
                }
            }
            resize_rgba_if_needed(width, height, out)
        }
        other => Err(format!("unsupported KTEX format {other}")),
    }
}

impl SceneRenderer {
    fn upload_rgba_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
        srgb: bool,
    ) -> CachedTexture {
        let format = if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width.max(1)),
                rows_per_image: Some(height.max(1)),
            },
            wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let byte_size = (width.max(1) as usize) * (height.max(1) as usize) * 4;
        CachedTexture {
            _texture: tex,
            view,
            byte_size,
            last_used: 0,
        }
    }

    fn upload_decoded_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        decoded: &DecodedTexture,
        srgb: bool,
    ) -> CachedTexture {
        match decoded {
            DecodedTexture::Rgba8 { width, height, data } => {
                Self::upload_rgba_texture(device, queue, label, *width, *height, data, srgb)
            }
            DecodedTexture::Bc1 { width, height, data } => {
                let format = if srgb {
                    wgpu::TextureFormat::Bc1RgbaUnormSrgb
                } else {
                    wgpu::TextureFormat::Bc1RgbaUnorm
                };
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: *width,
                        height: *height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some((width / 4) * 8),
                        rows_per_image: Some(height / 4),
                    },
                    wgpu::Extent3d {
                        width: *width,
                        height: *height,
                        depth_or_array_layers: 1,
                    },
                );
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                CachedTexture {
                    _texture: tex,
                    view,
                    byte_size: data.len(),
                    last_used: 0,
                }
            }
            DecodedTexture::Bc3 { width, height, data } => {
                let format = if srgb {
                    wgpu::TextureFormat::Bc3RgbaUnormSrgb
                } else {
                    wgpu::TextureFormat::Bc3RgbaUnorm
                };
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: *width,
                        height: *height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some((width / 4) * 16),
                        rows_per_image: Some(height / 4),
                    },
                    wgpu::Extent3d {
                        width: *width,
                        height: *height,
                        depth_or_array_layers: 1,
                    },
                );
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                CachedTexture {
                    _texture: tex,
                    view,
                    byte_size: data.len(),
                    last_used: 0,
                }
            }
        }
    }

    fn resolve_tex_path(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        if p.exists() {
            return p.to_path_buf();
        }
        if p.is_relative() {
            if let Some(root) = self.cache_dir.parent() {
                let candidate = root.join(p);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        if let Some(fname) = p.file_name() {
            let candidate = self.cache_dir.join("textures").join(fname);
            if candidate.exists() {
                return candidate;
            }
        }
        p.to_path_buf()
    }

    fn create_buffer_with_data(&self, label: &str, usage: wgpu::BufferUsages, data: &[u8]) -> wgpu::Buffer {
        let padded_len = ((data.len() + 3) & !3).max(4) as u64;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: padded_len,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if !data.is_empty() {
            self.queue.write_buffer(&buf, 0, data);
        }
        buf
    }

    pub(crate) fn collect_submesh_tex_keys(submeshes: &[RenderSubmesh]) -> std::collections::HashSet<(String, bool)> {
        let mut keys = std::collections::HashSet::new();
        let mut push_k = |p: &str, srgb: bool| {
            if !p.is_empty() {
                keys.insert((p.to_string(), srgb));
            }
        };
        for sm in submeshes {
            if let Some(p) = &sm.main_tex_path {
                push_k(p, true);
            }
            if let Some(p) = &sm.mask_tex_path {
                push_k(p, sm.kind == 3 || sm.kind == 1);
            }
            if let Some(p) = &sm.detail_tex_path {
                push_k(p, false);
            }
            if let Some(p) = &sm.alpha_mask_path {
                push_k(p, sm.kind == 1 || sm.kind == 3);
            }
            if let Some(p) = &sm.overlay_tex_path {
                push_k(p, sm.kind == 1);
            }
            for p in sm.pat_tex_paths.iter().flatten() {
                push_k(p, false);
            }
            if let Some(p) = &sm.another_ramp_path {
                push_k(p, sm.kind == 1 || sm.kind == 3);
            }
            if let Some(p) = &sm.line_mask_path {
                push_k(p, sm.kind == 3);
            }
        }
        keys
    }

    #[cfg(test)]
    pub(crate) fn decode_textures_parallel(
        items: Vec<(PathBuf, Vec<(String, bool)>)>,
        max_dim: u32,
    ) -> Vec<(Vec<(String, bool)>, Result<DecodedTexture, String>)> {
        Self::decode_textures_parallel_bc(items, max_dim, true)
    }

    pub(crate) fn decode_textures_parallel_bc(
        items: Vec<(PathBuf, Vec<(String, bool)>)>,
        max_dim: u32,
        supports_bc: bool,
    ) -> Vec<(Vec<(String, bool)>, Result<DecodedTexture, String>)> {
        if items.is_empty() {
            return Vec::new();
        }
        let decode_one = |resolved: &PathBuf| -> Result<DecodedTexture, String> {
            let bytes = std::fs::read(resolved).map_err(|e| format!("{}: {e}", resolved.display()))?;
            if bytes.len() >= 20 && &bytes[0..4] == b"KTEX" {
                return decode_ktex(&bytes, max_dim, supports_bc)
                    .map_err(|e| format!("{}: {e}", resolved.display()));
            }
            let im = image::load_from_memory(&bytes)
                .map_err(|e| format!("{}: {e}", resolved.display()))?;
            let (w, h) = (im.width(), im.height());
            let im = if w > max_dim || h > max_dim {
                im.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
            } else {
                im
            };
            // `into_rgba8()` moves Rgba8 images with ZERO copy/reallocation!
            let rgba = im.into_rgba8();
            let (rw, rh) = rgba.dimensions();
            Ok(DecodedTexture::Rgba8 {
                width: rw,
                height: rh,
                data: rgba.into_raw(),
            })
        };
        if items.len() == 1 {
            let (resolved, keys) = items.into_iter().next().unwrap();
            let res = decode_one(&resolved);
            return vec![(keys, res)];
        }
        // Group heavy PNGs (card_tex me/ksox often 2K-4K) first so worker threads stay balanced
        let mut ordered = items;
        ordered.sort_by_key(|(p, _)| {
            let s = p.to_string_lossy();
            if s.ends_with(".ktex") {
                3u8
            } else if s.contains("_me_") || s.contains("_ksox_") || s.contains("_kcox_") {
                0u8
            } else if s.contains("_n.") || s.contains("_md.") || s.contains("_mc.") || s.contains("_t.") {
                1u8
            } else {
                2u8
            }
        });
        let n_workers = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 12))
            .unwrap_or(4)
            .min(ordered.len());
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let slice = &ordered;
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..n_workers)
                .map(|_| {
                    let next_ref = &next_idx;
                    scope.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let i = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if i >= slice.len() {
                                break;
                            }
                            let (ref resolved, ref keys) = slice[i];
                            local.push((keys.clone(), decode_one(resolved)));
                        }
                        local
                    })
                })
                .collect();
            let mut all = Vec::with_capacity(ordered.len());
            for h in handles {
                if let Ok(v) = h.join() {
                    all.extend(v);
                }
            }
            all
        })
    }

    pub fn set_meshes(&mut self, submeshes: &[RenderSubmesh]) {
        self.tex_cache_gen = self.tex_cache_gen.wrapping_add(1);
        let cur_gen = self.tex_cache_gen;
        let needed_keys = Self::collect_submesh_tex_keys(submeshes);

        // Touch currently used textures for LRU tracking & deduplicate missing textures by resolved PathBuf!
        let mut by_resolved: HashMap<PathBuf, Vec<(String, bool)>> = HashMap::new();
        for (p, srgb) in &needed_keys {
            let k = (p.clone(), *srgb);
            if let Some(ct) = self.tex_cache.get_mut(&k) {
                ct.last_used = cur_gen;
            } else {
                let resolved = self.resolve_tex_path(p);
                by_resolved.entry(resolved).or_default().push(k);
            }
        }

        // True LRU eviction: keep up to 768 MiB / 1024 textures so card & outfit switches hit GPU cache!
        const MAX_TEX_CACHE_BYTES: usize = 768 * 1024 * 1024;
        const MAX_TEX_CACHE_COUNT: usize = 1024;
        if self.tex_cache_bytes > MAX_TEX_CACHE_BYTES || self.tex_cache.len() > MAX_TEX_CACHE_COUNT {
            let mut evict_cands: Vec<((String, bool), u64, usize)> = self
                .tex_cache
                .iter()
                .filter(|(k, _)| !needed_keys.contains(*k))
                .map(|(k, v)| (k.clone(), v.last_used, v.byte_size))
                .collect();
            evict_cands.sort_by_key(|&(_, lu, _)| lu);
            for (k, _, bsz) in evict_cands {
                if self.tex_cache_bytes <= MAX_TEX_CACHE_BYTES * 3 / 4
                    && self.tex_cache.len() <= MAX_TEX_CACHE_COUNT * 3 / 4
                {
                    break;
                }
                if self.tex_cache.remove(&k).is_some() {
                    self.tex_cache_bytes = self.tex_cache_bytes.saturating_sub(bsz);
                }
            }
        }

        if !by_resolved.is_empty() {
            let max_dim = self.device.limits().max_texture_dimension_2d.max(1024);
            let supports_bc = self
                .device
                .features()
                .contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
            let items: Vec<(PathBuf, Vec<(String, bool)>)> = by_resolved.into_iter().collect();
            let decoded = Self::decode_textures_parallel_bc(items, max_dim, supports_bc);
            let mut staged_bytes = 0usize;
            const FLUSH_STAGE_BYTES: usize = 96 * 1024 * 1024;
            for (keys, res) in decoded {
                match res {
                    Ok(tex_data) => {
                        for (path, srgb) in keys {
                            let mut ct = Self::upload_decoded_texture(
                                &self.device,
                                &self.queue,
                                &path,
                                &tex_data,
                                srgb,
                            );
                            ct.last_used = cur_gen;
                            staged_bytes += ct.byte_size;
                            self.tex_cache_bytes += ct.byte_size;
                            self.tex_cache.insert((path, srgb), ct);
                            if staged_bytes >= FLUSH_STAGE_BYTES {
                                self.queue.submit(std::iter::empty());
                                staged_bytes = 0;
                            }
                        }
                    }
                    Err(err_msg) => {
                        for (path, _) in keys {
                            crate::logger::warn_once(
                                format!("tex_decode:{path}"),
                                "renderer",
                                format!("failed to load texture '{path}' ({err_msg})"),
                            );
                        }
                    }
                }
            }
        }

        let mut items = Vec::with_capacity(submeshes.len());
        for sm in submeshes {
            if sm.vertices.is_empty() || sm.indices.is_empty() {
                continue;
            }
            let vbuf = self.create_buffer_with_data(
                &sm.name,
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&sm.vertices),
            );
            let ibuf = self.create_buffer_with_data(
                &sm.name,
                wgpu::BufferUsages::INDEX,
                bytemuck::cast_slice(&sm.indices),
            );
            let has_main = sm
                .main_tex_path
                .as_ref()
                .map(|p| self.tex_cache.contains_key(&(p.clone(), true)))
                .unwrap_or(false);
            let mask_srgb = sm.kind == 3 || sm.kind == 1;
            let has_mask = sm
                .mask_tex_path
                .as_ref()
                .map(|p| self.tex_cache.contains_key(&(p.clone(), mask_srgb)))
                .unwrap_or(false);
            let has_detail = sm
                .detail_tex_path
                .as_ref()
                .map(|p| self.tex_cache.contains_key(&(p.clone(), false)))
                .unwrap_or(false);
            let alpha_srgb = sm.kind == 1 || sm.kind == 3;
            let has_alpha_mask = sm
                .alpha_mask_path
                .as_ref()
                .map(|p| self.tex_cache.contains_key(&(p.clone(), alpha_srgb)))
                .unwrap_or(false);
            let overlay_srgb = sm.kind == 1;
            let has_overlay = sm
                .overlay_tex_path
                .as_ref()
                .map(|p| self.tex_cache.contains_key(&(p.clone(), overlay_srgb)))
                .unwrap_or(false);
            let pat_has: [bool; 3] = [
                sm.pat_tex_paths[0]
                    .as_ref()
                    .map(|p| self.tex_cache.contains_key(&(p.clone(), false)))
                    .unwrap_or(false),
                sm.pat_tex_paths[1]
                    .as_ref()
                    .map(|p| self.tex_cache.contains_key(&(p.clone(), false)))
                    .unwrap_or(false),
                sm.pat_tex_paths[2]
                    .as_ref()
                    .map(|p| self.tex_cache.contains_key(&(p.clone(), false)))
                    .unwrap_or(false),
            ];
            let pat_rep = |i: usize| -> [f32; 2] {
                if pat_has[i] {
                    [
                        20.0 - 19.0 * sm.pat_tilings[i][0].clamp(0.0, 1.0),
                        20.0 - 19.0 * sm.pat_tilings[i][1].clamp(0.0, 1.0),
                    ]
                } else {
                    [0.0, 0.0]
                }
            };
            let pr1 = pat_rep(0);
            let pr2 = pat_rep(1);
            let pr3 = pat_rep(2);

            let another_ramp_srgb = sm.kind == 1 || sm.kind == 3;
            let line_mask_srgb = sm.kind == 3;
            let has_another_ramp = sm
                .another_ramp_path
                .as_ref()
                .map(|p| self.tex_cache.contains_key(&(p.clone(), another_ramp_srgb)))
                .unwrap_or(false);
            let has_line_mask = sm
                .line_mask_path
                .as_ref()
                .map(|p| self.tex_cache.contains_key(&(p.clone(), line_mask_srgb)))
                .unwrap_or(false);

            let mat_uni = MaterialUniform {
                base_color: srgb_to_linear(sm.base_color),
                color2: srgb_to_linear(sm.color2),
                color3: srgb_to_linear(sm.color3),
                color4: if sm.kind == 0 || sm.kind == 2 || sm.kind == 8 { sm.color4 } else { srgb_to_linear(sm.color4) },
                shadow_color: srgb_to_linear(sm.shadow_color),
                params: [
                    sm.kind as f32,
                    if has_main { 1.0 } else { 0.0 },
                    if has_mask { 1.0 } else { 0.0 },
                    sm.gloss,
                ],
                extra: [
                    if has_detail { 1.0 } else { 0.0 },
                    if has_alpha_mask {
                        if sm.kind == 1 || sm.kind == 2 || sm.kind == 3 || sm.kind == 10 { 1.0 } else { sm.alpha_mask_chan as f32 }
                    } else {
                        0.0
                    },
                    if has_overlay { 1.0 } else { 0.0 },
                    if pat_has[2] { 1.0 } else { 0.0 },
                ],
                extra2: sm.extra2,
                pat_color1: if sm.kind == 3 { sm.pat_colors[0] } else { srgb_to_linear(sm.pat_colors[0]) },
                pat_color2: if sm.kind == 3 { sm.pat_colors[1] } else { srgb_to_linear(sm.pat_colors[1]) },
                pat_color3: srgb_to_linear(sm.pat_colors[2]),
                pat_uv12: if sm.kind == 10 {
                    [sm.pat_tilings[0][0], sm.pat_tilings[0][1], sm.pat_tilings[1][0], sm.pat_tilings[1][1]]
                } else {
                    [pr1[0], pr1[1], pr2[0], pr2[1]]
                },
                pat_uv3: if sm.kind == 10 {
                    [
                        sm.pat_tilings[2][0],
                        sm.pat_tilings[2][1],
                        if has_alpha_mask { 1.0 } else { 0.0 },
                        sm.extra2[0],
                    ]
                } else {
                    [
                        pr3[0],
                        pr3[1],
                        if pat_has[0] { 1.0 } else { 0.0 },
                        if pat_has[1] { 1.0 } else { 0.0 },
                    ]
                },
                surf_params: sm.surf_params,
                surf_params2: [
                    if has_another_ramp { sm.surf_params2[0].max(1.0) } else { 0.0 },
                    if has_line_mask { sm.surf_params2[1].max(1.0) } else { 0.0 },
                    sm.surf_params2[2],
                    sm.surf_params2[3],
                ],
                surf_color: srgb_to_linear(sm.surf_color),
            };
            let mbuf = self.create_buffer_with_data(
                "mat_uni",
                wgpu::BufferUsages::UNIFORM,
                bytemuck::bytes_of(&mat_uni),
            );

            let main_view = sm
                .main_tex_path
                .as_ref()
                .and_then(|p| self.tex_cache.get(&(p.clone(), true)))
                .map(|t| &t.view)
                .unwrap_or(&self.white_tex.view);
            let mask_view = sm
                .mask_tex_path
                .as_ref()
                .and_then(|p| self.tex_cache.get(&(p.clone(), mask_srgb)))
                .map(|t| &t.view)
                .unwrap_or(&self.white_tex.view);
            let detail_view = sm
                .detail_tex_path
                .as_ref()
                .and_then(|p| self.tex_cache.get(&(p.clone(), false)))
                .map(|t| &t.view)
                .unwrap_or(&self.white_tex.view);
            let alpha_mask_view = sm
                .alpha_mask_path
                .as_ref()
                .and_then(|p| self.tex_cache.get(&(p.clone(), alpha_srgb)))
                .map(|t| &t.view)
                .unwrap_or(&self.white_tex.view);
            let overlay_srgb = sm.kind == 1;
            let overlay_view = sm
                .overlay_tex_path
                .as_ref()
                .and_then(|p| self.tex_cache.get(&(p.clone(), overlay_srgb)))
                .map(|t| &t.view)
                .unwrap_or(&self.white_tex.view);
            let pat_view = |i: usize| -> &wgpu::TextureView {
                sm.pat_tex_paths[i]
                    .as_ref()
                    .and_then(|p| self.tex_cache.get(&(p.clone(), false)))
                    .map(|t| &t.view)
                    .unwrap_or(&self.white_tex.view)
            };
            let another_ramp_view = sm
                .another_ramp_path
                .as_ref()
                .and_then(|p| self.tex_cache.get(&(p.clone(), another_ramp_srgb)))
                .map(|t| &t.view)
                .unwrap_or(&self.white_tex.view);
            let line_mask_view = sm
                .line_mask_path
                .as_ref()
                .and_then(|p| self.tex_cache.get(&(p.clone(), line_mask_srgb)))
                .map(|t| &t.view)
                .unwrap_or(&self.white_tex.view);

            let mat_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mat_bg"),
                layout: &self.mat_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: mbuf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(main_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(mask_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(detail_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(alpha_mask_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(overlay_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(pat_view(0)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: wgpu::BindingResource::TextureView(pat_view(1)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: wgpu::BindingResource::TextureView(pat_view(2)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: wgpu::BindingResource::TextureView(another_ramp_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 11,
                        resource: wgpu::BindingResource::TextureView(line_mask_view),
                    },
                ],
            });

            items.push(GpuDrawItem {
                vertex_buffer: vbuf,
                index_buffer: ibuf,
                index_count: sm.indices.len() as u32,
                mat_bind_group: mat_bg,
                kind: sm.kind,
                double_sided: sm.double_sided,
                transparent_overlay: sm.transparent_overlay,
                alpha_layer: sm.alpha_layer,
                through_hair: sm.through_hair,
            });
        }
        items.sort_by_key(|it| it.alpha_layer);
        self.draw_items = items;
    }

    pub fn ensure_target(
        &mut self,
        render_state: &eframe::egui_wgpu::RenderState,
        width: u32,
        height: u32,
    ) -> egui::TextureId {
        let w = width.max(64);
        let h = height.max(64);
        if self.target_size != [w, h] || self.egui_tex_id.is_none() {
            let color_tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("viewport_color"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

            let msaa_tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("viewport_msaa"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: MSAA_SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let msaa_view = msaa_tex.create_view(&wgpu::TextureViewDescriptor::default());

            let depth_tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("viewport_depth"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: MSAA_SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

            let mut renderer = render_state.renderer.write();
            if let Some(id) = self.egui_tex_id {
                renderer.update_egui_texture_from_wgpu_texture(
                    &self.device,
                    &color_view,
                    wgpu::FilterMode::Linear,
                    id,
                );
            } else {
                let id = renderer.register_native_texture(
                    &self.device,
                    &color_view,
                    wgpu::FilterMode::Linear,
                );
                self.egui_tex_id = Some(id);
            }

            self.color_tex = Some(color_tex);
            self.color_view = Some(color_view);
            self.msaa_view = Some(msaa_view);
            self.depth_view = Some(depth_view);
            self.target_size = [w, h];
        }
        self.egui_tex_id.unwrap()
    }

    pub fn render(
        &self,
        cam: &CameraState,
        light_xy: [f32; 2],
        outline_width: f32,
        outline_density: f32,
        shadow_density: f32,
        shadow_type: usize,
        rim_strength: f32,
        time: f32,
    ) {
        let (Some(msaa_view), Some(color_view), Some(depth_view)) =
            (&self.msaa_view, &self.color_view, &self.depth_view)
        else {
            return;
        };
        let aspect = self.target_size[0] as f32 / self.target_size[1].max(1) as f32;
        let vp = cam.view_proj(aspect);
        let eye = cam.eye_pos();

        // Key light angled from upper-right-front so shadows visibly wrap face & folds
        let lx = light_xy[0].sin() * 1.25;
        let ly = 0.45 + light_xy[1] * 1.1;
        let lz = light_xy[0].cos() * 0.95;
        let ldir = Vec3::new(lx, ly, lz).normalize();

        let scene_uni = SceneUniform {
            view_proj: vp.to_cols_array_2d(),
            light_dir: [ldir.x, ldir.y, ldir.z, outline_width],
            camera_pos: [eye.x, eye.y, eye.z, shadow_density],
            outline_color: [0.025, 0.015, 0.03, rim_strength],
            ramp_params: [shadow_type as f32, outline_density, time, 0.0],
        };
        self.queue
            .write_buffer(&self.scene_buffer, 0, bytemuck::bytes_of(&scene_uni));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("viewport_encoder"),
            });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: msaa_view,
                    resolve_target: Some(color_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            rpass.set_bind_group(0, &self.scene_bind_group, &[]);
            rpass.set_stencil_reference(1);

            if outline_width > 0.00005 && outline_density > 0.01 {
                rpass.set_pipeline(&self.pipeline_outline);
                for item in &self.draw_items {
                    if item.kind >= 3 || item.transparent_overlay {
                        continue;
                    }
                    rpass.set_bind_group(1, &item.mat_bind_group, &[]);
                    rpass.set_vertex_buffer(0, item.vertex_buffer.slice(..));
                    rpass.set_index_buffer(item.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    rpass.draw_indexed(0..item.index_count, 0, 0..1);
                }
            }

            for item in &self.draw_items {
                if item.transparent_overlay || matches!(item.kind, 3..=8 | 10) {
                    continue;
                }
                let pipe = if item.kind == 2 {
                    if item.double_sided {
                        &self.pipeline_hair_double_sided
                    } else {
                        &self.pipeline_hair_cull_back
                    }
                } else if item.double_sided {
                    &self.pipeline_double_sided
                } else {
                    &self.pipeline_cull_back
                };
                rpass.set_pipeline(pipe);
                rpass.set_bind_group(1, &item.mat_bind_group, &[]);
                rpass.set_vertex_buffer(0, item.vertex_buffer.slice(..));
                rpass.set_index_buffer(item.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..item.index_count, 0, 0..1);
            }

            for item in &self.draw_items {
                if !item.transparent_overlay && !matches!(item.kind, 3..=8 | 10) {
                    continue;
                }
                rpass.set_bind_group(1, &item.mat_bind_group, &[]);
                rpass.set_vertex_buffer(0, item.vertex_buffer.slice(..));
                rpass.set_index_buffer(item.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                if item.transparent_overlay && item.kind == 0 {
                    // 2-pass back-then-front blending for translucent 3D garments (e.g. raincoats)
                    // prevents front/back quad index-order patchwork artifacts.
                    rpass.set_pipeline(&self.pipeline_alpha_cull_front);
                    rpass.draw_indexed(0..item.index_count, 0, 0..1);
                    rpass.set_pipeline(&self.pipeline_alpha_cull_back);
                    rpass.draw_indexed(0..item.index_count, 0, 0..1);
                } else {
                    rpass.set_pipeline(&self.pipeline_alpha_blend);
                    rpass.draw_indexed(0..item.index_count, 0, 0..1);
                }
            }

            // Show-through-hair pass: draws eyebrows & eyes over front hair pixels (stencil == 1, depth > hair)
            if self.draw_items.iter().any(|it| it.through_hair) {
                rpass.set_pipeline(&self.pipeline_through_hair);
                for pass_kind in [6u32, 3u32, 4u32] {
                    for item in &self.draw_items {
                        if !item.through_hair || item.kind != pass_kind {
                            continue;
                        }
                        rpass.set_bind_group(1, &item.mat_bind_group, &[]);
                        rpass.set_vertex_buffer(0, item.vertex_buffer.slice(..));
                        rpass.set_index_buffer(item.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                        rpass.draw_indexed(0..item.index_count, 0, 0..1);
                    }
                }
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
    }

    pub fn ensure_offscreen_target(&mut self, width: u32, height: u32) {
        let w = width.max(64);
        let h = height.max(64);
        if self.target_size == [w, h] && self.color_view.is_some() {
            return;
        }
        let color_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen_color"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let msaa_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen_msaa"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_view = msaa_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen_depth"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.color_tex = Some(color_tex);
        self.color_view = Some(color_view);
        self.msaa_view = Some(msaa_view);
        self.depth_view = Some(depth_view);
        self.target_size = [w, h];
    }

    #[cfg(test)]
    pub fn ensure_offscreen_for_test(&mut self, width: u32, height: u32) {
        self.ensure_offscreen_target(width, height);
    }

    /// Reads back the resolved offscreen RGBA8 (sRGB) render target to CPU memory.
    pub fn read_target_rgba8(&self) -> Result<(u32, u32, Vec<u8>), String> {
        let Some(tex) = &self.color_tex else {
            return Err("render target not initialized".into());
        };
        let [w, h] = self.target_size;
        if w == 0 || h == 0 {
            return Err("render target has zero size".into());
        }
        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let buf_size = padded_bpr as u64 * h as u64;

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport_readback_staging"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("viewport_readback_encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| format!("readback recv error: {e}"))?
            .map_err(|e| format!("readback map error: {e}"))?;

        let data = slice.get_mapped_range();
        let mut out = vec![0u8; (w * h * 4) as usize];
        let src_stride = padded_bpr as usize;
        let dst_stride = unpadded_bpr as usize;
        for row in 0..(h as usize) {
            let s0 = row * src_stride;
            let d0 = row * dst_stride;
            out[d0..d0 + dst_stride].copy_from_slice(&data[s0..s0 + dst_stride]);
        }
        drop(data);
        staging.unmap();
        Ok((w, h, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ktex_bc1_and_bc3_vertical_flip_is_bit_exact() {
        let w = 8u32;
        let h = 8u32;
        // 2x2 blocks of BC1 (32 bytes) with distinct colors & row patterns
        let bc1: Vec<u8> = (0u8..32).map(|i| i.wrapping_mul(37).wrapping_add(11)).collect();
        let raw_rgba = decode_bc1_to_rgba(&bc1, w, h);
        let flipped_bc1 = flip_bc1_vertical(&bc1, w, h);
        let flipped_rgba = decode_bc1_to_rgba(&flipped_bc1, w, h);
        for y in 0..(h as usize) {
            let src_row = &raw_rgba[((h as usize) - 1 - y) * (w as usize) * 4..][..(w as usize) * 4];
            let dst_row = &flipped_rgba[y * (w as usize) * 4..][..(w as usize) * 4];
            assert_eq!(dst_row, src_row, "BC1 flipped row {y} mismatch");
        }

        // 2x2 blocks of BC3 (64 bytes) with distinct alpha + color bits
        let bc3: Vec<u8> = (0u8..64).map(|i| i.wrapping_mul(53).wrapping_add(7)).collect();
        let raw_rgba3 = decode_bc3_to_rgba(&bc3, w, h);
        let flipped_bc3 = flip_bc3_vertical(&bc3, w, h);
        let flipped_rgba3 = decode_bc3_to_rgba(&flipped_bc3, w, h);
        for y in 0..(h as usize) {
            let src_row = &raw_rgba3[((h as usize) - 1 - y) * (w as usize) * 4..][..(w as usize) * 4];
            let dst_row = &flipped_rgba3[y * (w as usize) * 4..][..(w as usize) * 4];
            assert_eq!(dst_row, src_row, "BC3 flipped row {y} mismatch");
        }

        // Round-trip KTEX header for BC3 with BOTTOM_UP flag
        let mut ktex = Vec::with_capacity(20 + bc3.len());
        ktex.extend_from_slice(b"KTEX");
        ktex.extend_from_slice(&1u16.to_le_bytes());
        ktex.extend_from_slice(&3u16.to_le_bytes());
        ktex.extend_from_slice(&1u32.to_le_bytes());
        ktex.extend_from_slice(&w.to_le_bytes());
        ktex.extend_from_slice(&h.to_le_bytes());
        ktex.extend_from_slice(&bc3);
        match decode_ktex(&ktex, 8192, true).expect("bc3 ktex decode") {
            DecodedTexture::Bc3 { width, height, data } => {
                assert_eq!((width, height), (w, h));
                assert_eq!(data, flipped_bc3);
            }
            _ => panic!("expected Bc3"),
        }
        match decode_ktex(&ktex, 8192, false).expect("bc3 fallback decode") {
            DecodedTexture::Rgba8 { width, height, data } => {
                assert_eq!((width, height), (w, h));
                assert_eq!(data, flipped_rgba3);
            }
            _ => panic!("expected Rgba8 fallback"),
        }
    }

    #[test]
    fn gpu_uploads_ktex_bc1_and_bc3_cleanly() {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Some(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })) else {
            return;
        };
        let req_bc = adapter.features() & wgpu::Features::TEXTURE_COMPRESSION_BC;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("bc_test_dev"),
                required_features: req_bc,
                required_limits: adapter.limits(),
                memory_hints: Default::default(),
            },
            None,
        ))
        .expect("request_device");
        let supports_bc = device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let w = 64u32;
        let h = 32u32;
        for (fmt, blk_bytes) in [(1u16, 8usize), (3u16, 16usize)] {
            let need = (w / 4) as usize * (h / 4) as usize * blk_bytes;
            let mut ktex = Vec::with_capacity(20 + need);
            ktex.extend_from_slice(b"KTEX");
            ktex.extend_from_slice(&1u16.to_le_bytes());
            ktex.extend_from_slice(&fmt.to_le_bytes());
            ktex.extend_from_slice(&1u32.to_le_bytes());
            ktex.extend_from_slice(&w.to_le_bytes());
            ktex.extend_from_slice(&h.to_le_bytes());
            ktex.resize(20 + need, 0x5Au8);
            let dec = decode_ktex(&ktex, 8192, supports_bc).expect("decode_ktex");
            let ct_srgb = SceneRenderer::upload_decoded_texture(&device, &queue, "t_srgb", &dec, true);
            let ct_lin = SceneRenderer::upload_decoded_texture(&device, &queue, "t_lin", &dec, false);
            assert!(ct_srgb.byte_size > 0 && ct_lin.byte_size > 0);
        }
        queue.submit(std::iter::empty());
        device.poll(wgpu::Maintain::Wait);
    }
}
