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

    pub(crate) fn decode_textures_parallel(
        items: Vec<(PathBuf, Vec<(String, bool)>)>,
        max_dim: u32,
    ) -> Vec<(Vec<(String, bool)>, Result<image::RgbaImage, String>)> {
        if items.is_empty() {
            return Vec::new();
        }
        let decode_one = |resolved: &PathBuf| -> Result<image::RgbaImage, String> {
            let bytes = std::fs::read(resolved).map_err(|e| format!("{}: {e}", resolved.display()))?;
            let im = image::load_from_memory(&bytes)
                .map_err(|e| format!("{}: {e}", resolved.display()))?;
            let (w, h) = (im.width(), im.height());
            let im = if w > max_dim || h > max_dim {
                im.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
            } else {
                im
            };
            // `into_rgba8()` moves Rgba8 images with ZERO copy/reallocation!
            Ok(im.into_rgba8())
        };
        if items.len() == 1 {
            let (resolved, keys) = items.into_iter().next().unwrap();
            let res = decode_one(&resolved);
            return vec![(keys, res)];
        }
        // Pre-order by estimated pixel count (24-byte PNG IHDR) or file size in parallel?
        // Actually reading PNG IHDR takes 1 syscall; instead, group card_tex (me/ksox often 2K-4K)
        // and larger filenames first with ZERO main-thread syscalls, then steal dynamically!
        let mut ordered = items;
        ordered.sort_by_key(|(p, _)| {
            let s = p.to_string_lossy();
            if s.contains("_me_") || s.contains("_ksox_") || s.contains("_kcox_") {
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

        // True LRU eviction: keep up to 512 MiB / 512 textures so card & outfit switches hit GPU cache!
        const MAX_TEX_CACHE_BYTES: usize = 512 * 1024 * 1024;
        const MAX_TEX_CACHE_COUNT: usize = 512;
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
            let items: Vec<(PathBuf, Vec<(String, bool)>)> = by_resolved.into_iter().collect();
            let decoded = Self::decode_textures_parallel(items, max_dim);
            let mut uploaded_in_batch = 0usize;
            for (keys, res) in decoded {
                match res {
                    Ok(rgba) => {
                        let (w, h) = rgba.dimensions();
                        for (path, srgb) in keys {
                            let mut ct = Self::upload_rgba_texture(
                                &self.device,
                                &self.queue,
                                &path,
                                w,
                                h,
                                &rgba,
                                srgb,
                            );
                            ct.last_used = cur_gen;
                            self.tex_cache_bytes += ct.byte_size;
                            self.tex_cache.insert((path, srgb), ct);
                            uploaded_in_batch += 1;
                            if uploaded_in_batch % 16 == 0 {
                                self.queue.submit(std::iter::empty());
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
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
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

    #[cfg(test)]
    pub fn ensure_offscreen_for_test(&mut self, width: u32, height: u32) {
        let w = width.max(64);
        let h = height.max(64);
        if self.target_size == [w, h] && self.color_view.is_some() {
            return;
        }
        let color_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test_color"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let msaa_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test_msaa"),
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
            label: Some("test_depth"),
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
}
