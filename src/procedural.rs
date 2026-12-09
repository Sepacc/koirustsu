//! Procedural Koikatsu-proportioned anime 3D character mesh generator.
//! Used immediately on startup and as a clean fallback when `abdata` is absent.

use crate::card::KoikatsuCard;
use glam::{Mat4, Quat, Vec2, Vec3};

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub uv2: [f32; 2],
    pub uv1: [f32; 2],
}

#[derive(Clone, Debug)]
pub struct RenderSubmesh {
    pub name: String,
    pub vertices: Vec<GpuVertex>,
    pub indices: Vec<u32>,
    pub kind: u32, // 0=cloth, 1=skin, 2=hair, 3=cutout, 4=unlit, 5=floor, 6=emblem
    pub base_color: [f32; 4],
    pub color2: [f32; 4],
    pub color3: [f32; 4],
    pub color4: [f32; 4],
    pub shadow_color: [f32; 4],
    pub extra2: [f32; 4],
    pub gloss: f32,
    pub main_tex_path: Option<String>,
    pub mask_tex_path: Option<String>,
    pub detail_tex_path: Option<String>,
    pub alpha_mask_path: Option<String>,
    pub overlay_tex_path: Option<String>,
    pub alpha_mask_chan: u32, // 0=none, 1=R, 2=G
    pub double_sided: bool,
    pub transparent_overlay: bool,
    pub alpha_layer: u8,
    pub through_hair: bool,
    pub pat_colors: [[f32; 4]; 3],
    pub pat_tilings: [[f32; 2]; 3],
    pub pat_tex_paths: [Option<String>; 3],
    pub another_ramp_path: Option<String>,
    pub line_mask_path: Option<String>,
    pub surf_params: [f32; 4],
    pub surf_params2: [f32; 4],
    pub surf_color: [f32; 4],
}

impl Default for RenderSubmesh {
    fn default() -> Self {
        Self {
            name: String::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            kind: 0,
            base_color: [1.0; 4],
            color2: [1.0; 4],
            color3: [1.0; 4],
            color4: [0.0; 4],
            shadow_color: [0.0; 4],
            extra2: [0.0; 4],
            gloss: 0.0,
            main_tex_path: None,
            mask_tex_path: None,
            detail_tex_path: None,
            alpha_mask_path: None,
            overlay_tex_path: None,
            alpha_mask_chan: 0,
            double_sided: true,
            transparent_overlay: false,
            alpha_layer: 0,
            through_hair: false,
            pat_colors: [[0.2, 0.2, 0.25, 1.0]; 3],
            pat_tilings: [[0.5, 0.5]; 3],
            pat_tex_paths: [None, None, None],
            another_ramp_path: None,
            line_mask_path: None,
            surf_params: [0.0; 4],
            surf_params2: [0.0, 0.0, 1.0, 0.0],
            surf_color: [0.0; 4],
        }
    }
}

fn push_ellipsoid(
    verts: &mut Vec<GpuVertex>,
    idxs: &mut Vec<u32>,
    center: Vec3,
    radii: Vec3,
    rot: Quat,
    segs: u32,
    rings: u32,
) {
    let base = verts.len() as u32;
    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        let sp = phi.sin();
        let cp = phi.cos();
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            let theta = u * std::f32::consts::TAU;
            let local_n = Vec3::new(theta.cos() * sp, cp, theta.sin() * sp);
            let local_p = local_n * radii;
            let p = center + rot * local_p;
            let n = (rot * (local_n / radii.max(Vec3::splat(0.001)))).normalize_or_zero();
            verts.push(GpuVertex {
                position: p.to_array(),
                normal: n.to_array(),
                uv: [u, v],
                uv2: [u, v],
                uv1: [u, v],
            });
        }
    }
    let stride = segs + 1;
    for r in 0..rings {
        for s in 0..segs {
            let a = base + r * stride + s;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            idxs.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
}

fn push_tapered_limb(
    verts: &mut Vec<GpuVertex>,
    idxs: &mut Vec<u32>,
    p0: Vec3,
    p1: Vec3,
    r0: Vec2,
    r1: Vec2,
    segs: u32,
    rings: u32,
) {
    let dir = (p1 - p0).normalize_or_zero();
    let rot = Quat::from_rotation_arc(Vec3::Y, dir);
    let len = (p1 - p0).length();
    let base = verts.len() as u32;
    for r in 0..=rings {
        let t = r as f32 / rings as f32;
        let rx = r0.x + (r1.x - r0.x) * t;
        let rz = r0.y + (r1.y - r0.y) * t;
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            let th = u * std::f32::consts::TAU;
            let local = Vec3::new(th.cos() * rx, t * len, th.sin() * rz);
            let n_local = Vec3::new(th.cos() / rx.max(0.001), 0.0, th.sin() / rz.max(0.001)).normalize_or_zero();
            verts.push(GpuVertex {
                position: (p0 + rot * local).to_array(),
                normal: (rot * n_local).to_array(),
                uv: [u, 1.0 - t],
                uv2: [u, 1.0 - t],
                uv1: [u, 1.0 - t],
            });
        }
    }
    let stride = segs + 1;
    for r in 0..rings {
        for s in 0..segs {
            let a = base + r * stride + s;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            idxs.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
}

pub fn build_floor_disc() -> RenderSubmesh {
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    let r = 0.65;
    verts.push(GpuVertex { position: [-r, 0.001, -r], normal: [0.0, 1.0, 0.0], uv: [0.0, 0.0], uv2: [0.0, 0.0], uv1: [0.0, 0.0] });
    verts.push(GpuVertex { position: [r, 0.001, -r], normal: [0.0, 1.0, 0.0], uv: [1.0, 0.0], uv2: [1.0, 0.0], uv1: [1.0, 0.0] });
    verts.push(GpuVertex { position: [r, 0.001, r], normal: [0.0, 1.0, 0.0], uv: [1.0, 1.0], uv2: [1.0, 1.0], uv1: [1.0, 1.0] });
    verts.push(GpuVertex { position: [-r, 0.001, r], normal: [0.0, 1.0, 0.0], uv: [0.0, 1.0], uv2: [0.0, 1.0], uv1: [0.0, 1.0] });
    idxs.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    RenderSubmesh {
        name: "floor_shadow".into(),
        vertices: verts,
        indices: idxs,
        kind: 5,
        base_color: [1.0; 4],
        color2: [1.0; 4],
        color3: [1.0; 4],
        color4: [0.0; 4],
        shadow_color: [0.0; 4],
        extra2: [0.0; 4],
        gloss: 0.0,
        main_tex_path: None,
        mask_tex_path: None,
        detail_tex_path: None,
        alpha_mask_path: None,
        overlay_tex_path: None,
        alpha_mask_chan: 0,
        double_sided: true,
        ..Default::default()
    }
}

pub fn build_procedural_character(
    card: &KoikatsuCard,
    coord_idx: usize,
    clothes_state: &[u8; 9],
    body_visible: bool,
    pose_idx: usize,
    eye_open: f32,
    mouth_open: f32,
) -> Vec<RenderSubmesh> {
    let bs = &card.custom.body.shape_value_body;
    let fs = &card.custom.face.shape_value_face;
    let g = |arr: &[f32], i: usize| -> f32 { arr.get(i).copied().unwrap_or(0.5) - 0.5 };

    let height_scale = 1.0 + g(bs, 0) * 0.14;
    let head_scale = 1.0 + g(bs, 1) * 0.16;
    let bust_size = 0.052 + g(bs, 4) * 0.048;
    let bust_y = g(bs, 5) * 0.03;
    let bust_x = 0.068 + g(bs, 6) * 0.025;
    let waist_w = 0.095 + g(bs, 21) * 0.035;
    let hip_w = 0.138 + g(bs, 23) * 0.045;
    let shoulder_w = 0.142 + g(bs, 14) * 0.035;
    let thigh_w = 0.068 + g(bs, 27) * 0.025;
    let face_w = 0.092 + g(fs, 0) * 0.015;

    let skin = card.custom.body.skin_main_color;
    let skin_shadow = card.custom.body.skin_sub_color;
    let coord = card.coordinates.get(coord_idx).or_else(|| card.coordinates.first());

    let clothed = clothes_state[0] < 3 || clothes_state[1] < 3;
    let underwear = clothes_state[2] < 3 || clothes_state[3] < 3;
    let _ = body_visible;

    let top_color = coord
        .and_then(|c| c.parts.first())
        .and_then(|p| p.color_info.first())
        .map(|ci| ci.base_color)
        .unwrap_or([0.16, 0.22, 0.38, 1.0]);
    let bot_color = coord
        .and_then(|c| c.parts.get(1))
        .and_then(|p| p.color_info.first())
        .map(|ci| ci.base_color)
        .unwrap_or([0.65, 0.16, 0.20, 1.0]);
    let bra_color = coord
        .and_then(|c| c.parts.get(2))
        .and_then(|p| p.color_info.first())
        .map(|ci| ci.base_color)
        .unwrap_or([0.96, 0.95, 0.98, 1.0]);
    let shorts_color = coord
        .and_then(|c| c.parts.get(3))
        .and_then(|p| p.color_info.first())
        .map(|ci| ci.base_color)
        .unwrap_or([0.96, 0.95, 0.98, 1.0]);
    let sock_color = coord
        .and_then(|c| c.parts.get(6))
        .and_then(|p| p.color_info.first())
        .map(|ci| ci.base_color)
        .unwrap_or([0.14, 0.14, 0.18, 1.0]);

    let arm_spread = match pose_idx {
        4 => 1.35, // T-Pose
        2 => 0.42, // Hands on hips
        _ => 0.20,
    };

    let mut out = Vec::new();
    let y_off = 0.0;
    let sy = height_scale;

    // 1. Skin Body
    let mut sv = Vec::new();
    let mut si = Vec::new();
    // Torso / pelvis / neck
    push_tapered_limb(&mut sv, &mut si, Vec3::new(0.0, 0.78 * sy, 0.0), Vec3::new(0.0, 0.98 * sy, 0.0), Vec2::new(hip_w, 0.098), Vec2::new(waist_w, 0.082), 20, 4);
    push_tapered_limb(&mut sv, &mut si, Vec3::new(0.0, 0.98 * sy, 0.0), Vec3::new(0.0, 1.25 * sy, 0.0), Vec2::new(waist_w, 0.082), Vec2::new(shoulder_w * 0.85, 0.095), 20, 4);
    push_tapered_limb(&mut sv, &mut si, Vec3::new(0.0, 1.24 * sy, 0.0), Vec3::new(0.0, 1.35 * sy, 0.0), Vec2::new(0.044, 0.044), Vec2::new(0.038, 0.038), 16, 2);
    // Bust
    for side in [-1.0f32, 1.0] {
        push_ellipsoid(
            &mut sv, &mut si,
            Vec3::new(side * bust_x, (1.13 + bust_y) * sy, 0.068 + bust_size * 0.4),
            Vec3::new(bust_size, bust_size * 0.95, bust_size * 0.92),
            Quat::IDENTITY,
            16, 12,
        );
    }
    // Head
    let head_c = Vec3::new(0.0, 1.44 * sy, 0.005);
    push_ellipsoid(&mut sv, &mut si, head_c, Vec3::new(face_w, 0.112, 0.102) * head_scale, Quat::IDENTITY, 24, 16);
    // Legs
    for side in [-1.0f32, 1.0] {
        let hip = Vec3::new(side * 0.075, 0.80 * sy, 0.0);
        let knee = Vec3::new(side * 0.070, 0.43 * sy, 0.008);
        let ankle = Vec3::new(side * 0.068, 0.06 * sy, 0.0);
        push_tapered_limb(&mut sv, &mut si, knee, hip, Vec2::new(0.044, 0.044), Vec2::new(thigh_w, thigh_w), 16, 4);
        push_tapered_limb(&mut sv, &mut si, ankle, knee, Vec2::new(0.029, 0.030), Vec2::new(0.043, 0.043), 16, 4);
        push_ellipsoid(&mut sv, &mut si, Vec3::new(side * 0.068, 0.025, 0.028), Vec3::new(0.034, 0.025, 0.072), Quat::IDENTITY, 12, 8);
    }
    // Arms
    for side in [-1.0f32, 1.0] {
        let sh = Vec3::new(side * shoulder_w, 1.22 * sy, 0.0);
        let el = sh + Vec3::new(side * arm_spread * 0.24, -0.23 * sy * (1.0 - arm_spread * 0.45), 0.01);
        let wr = if pose_idx == 2 {
            Vec3::new(side * (waist_w + 0.02), 0.95 * sy, 0.02)
        } else {
            el + Vec3::new(side * arm_spread * 0.22, -0.22 * sy * (1.0 - arm_spread * 0.45), 0.03)
        };
        push_tapered_limb(&mut sv, &mut si, el, sh, Vec2::new(0.031, 0.031), Vec2::new(0.038, 0.038), 14, 3);
        push_tapered_limb(&mut sv, &mut si, wr, el, Vec2::new(0.023, 0.023), Vec2::new(0.030, 0.030), 14, 3);
        push_ellipsoid(&mut sv, &mut si, wr + Vec3::new(0.0, -0.025, 0.0), Vec3::new(0.022, 0.035, 0.015), Quat::IDENTITY, 10, 8);
    }

    out.push(RenderSubmesh {
        name: "proc_body".into(),
        vertices: sv,
        indices: si,
        kind: 1,
        base_color: skin,
        color2: skin_shadow,
        color3: skin_shadow,
        color4: [0.0; 4],
        shadow_color: skin_shadow,
        extra2: [0.0; 4],
        gloss: card.custom.body.skin_gloss_power,
        main_tex_path: None,
        mask_tex_path: None,
        detail_tex_path: None,
        alpha_mask_path: None,
        overlay_tex_path: None,
        alpha_mask_chan: 0,
        double_sided: false,
        ..Default::default()
    });

    // 2. Face Features (Eyes + Mouth + Eyebrows)
    for (idx, side) in [-1.0f32, 1.0].iter().enumerate() {
        let pupil = &card.custom.face.pupil[idx.min(1)];
        let mut ev = Vec::new();
        let mut ei = Vec::new();
        let eh = (0.018 * eye_open.clamp(0.08, 1.0)) * head_scale;
        let ew = (0.016 + (card.custom.face.pupil_width - 0.5) * 0.008) * head_scale;
        let eye_pos = head_c + Vec3::new(side * 0.036 * head_scale, 0.006 * head_scale, 0.094 * head_scale);
        push_ellipsoid(&mut ev, &mut ei, eye_pos, Vec3::new(ew, eh, 0.008), Quat::IDENTITY, 14, 10);
        out.push(RenderSubmesh {
            name: format!("proc_eye_{idx}"),
            vertices: ev,
            indices: ei,
            kind: 4,
            base_color: pupil.base_color,
            color2: pupil.sub_color,
            color3: [1.0; 4],
            color4: [0.0; 4],
            shadow_color: pupil.base_color,
            extra2: [0.0; 4],
            gloss: 0.0,
            main_tex_path: None,
            mask_tex_path: None,
            detail_tex_path: None,
            alpha_mask_path: None,
            overlay_tex_path: None,
            alpha_mask_chan: 0,
            double_sided: false,
            ..Default::default()
        });
    }
    let _ = (mouth_open, y_off);

    // 3. Hair (Front + Back)
    let hp_b = &card.custom.hair.parts[0];
    let hp_f = &card.custom.hair.parts[1];
    let mut hv = Vec::new();
    let mut hi = Vec::new();
    push_ellipsoid(&mut hv, &mut hi, head_c + Vec3::new(0.0, 0.018 * head_scale, -0.012 * head_scale), Vec3::new(0.110, 0.118, 0.112) * head_scale, Quat::IDENTITY, 24, 16);
    if hp_b.id > 0 {
        let len_factor = 0.14 + hp_b.length * 0.25;
        push_tapered_limb(
            &mut hv, &mut hi,
            head_c + Vec3::new(0.0, -len_factor, -0.068 * head_scale),
            head_c + Vec3::new(0.0, 0.04, -0.060 * head_scale),
            Vec2::new(0.125, 0.055), Vec2::new(0.095, 0.050), 18, 4,
        );
    }
    out.push(RenderSubmesh {
        name: "proc_hair".into(),
        vertices: hv,
        indices: hi,
        kind: 2,
        base_color: hp_b.base_color,
        color2: hp_b.start_color,
        color3: hp_b.end_color,
        color4: [0.0; 4],
        shadow_color: hp_f.start_color,
        extra2: [1.0, 1.0, 0.0, 0.0],
        gloss: 0.65,
        main_tex_path: None,
        mask_tex_path: None,
        detail_tex_path: None,
        alpha_mask_path: None,
        overlay_tex_path: None,
        alpha_mask_chan: 0,
        double_sided: false,
        ..Default::default()
    });

    // 4. Clothes / Underwear
    if clothed {
        let mut tv = Vec::new();
        let mut ti = Vec::new();
        push_tapered_limb(&mut tv, &mut ti, Vec3::new(0.0, 0.90 * sy, 0.0), Vec3::new(0.0, 1.255 * sy, 0.0), Vec2::new(waist_w + 0.015, 0.095), Vec2::new(shoulder_w * 0.90, 0.105), 20, 4);
        for side in [-1.0f32, 1.0] {
            push_ellipsoid(&mut tv, &mut ti, Vec3::new(side * bust_x, (1.13 + bust_y) * sy, 0.072 + bust_size * 0.4), Vec3::new(bust_size + 0.008, bust_size + 0.006, bust_size + 0.006), Quat::IDENTITY, 14, 10);
        }
        out.push(RenderSubmesh {
            name: "proc_top".into(),
            vertices: tv,
            indices: ti,
            kind: 0,
            base_color: top_color,
            color2: top_color,
            color3: top_color,
            color4: [0.0; 4],
            shadow_color: top_color,
            extra2: [0.0; 4],
            gloss: 0.1,
            main_tex_path: None,
            mask_tex_path: None,
            detail_tex_path: None,
            alpha_mask_path: None,
            overlay_tex_path: None,
            alpha_mask_chan: 0,
            double_sided: false,
            ..Default::default()
        });

        let mut bv = Vec::new();
        let mut bi = Vec::new();
        push_tapered_limb(&mut bv, &mut bi, Vec3::new(0.0, 0.62 * sy, 0.0), Vec3::new(0.0, 0.92 * sy, 0.0), Vec2::new(hip_w + 0.075, 0.165), Vec2::new(waist_w + 0.016, 0.096), 24, 4);
        out.push(RenderSubmesh {
            name: "proc_bot".into(),
            vertices: bv,
            indices: bi,
            kind: 0,
            base_color: bot_color,
            color2: bot_color,
            color3: bot_color,
            color4: [0.0; 4],
            shadow_color: bot_color,
            extra2: [0.0; 4],
            gloss: 0.08,
            main_tex_path: None,
            mask_tex_path: None,
            detail_tex_path: None,
            alpha_mask_path: None,
            overlay_tex_path: None,
            alpha_mask_chan: 0,
            double_sided: true,
            ..Default::default()
        });

        // Socks
        let mut skv = Vec::new();
        let mut ski = Vec::new();
        for side in [-1.0f32, 1.0] {
            push_tapered_limb(&mut skv, &mut ski, Vec3::new(side * 0.068, 0.05 * sy, 0.0), Vec3::new(side * 0.070, 0.40 * sy, 0.006), Vec2::new(0.032, 0.033), Vec2::new(0.045, 0.045), 14, 3);
        }
        out.push(RenderSubmesh {
            name: "proc_socks".into(),
            vertices: skv,
            indices: ski,
            kind: 0,
            base_color: sock_color,
            color2: sock_color,
            color3: sock_color,
            color4: [0.0; 4],
            shadow_color: sock_color,
            extra2: [0.0; 4],
            gloss: 0.05,
            main_tex_path: None,
            mask_tex_path: None,
            detail_tex_path: None,
            alpha_mask_path: None,
            overlay_tex_path: None,
            alpha_mask_chan: 0,
            double_sided: false,
            ..Default::default()
        });
    } else if underwear {
        let mut uv = Vec::new();
        let mut ui = Vec::new();
        push_tapered_limb(&mut uv, &mut ui, Vec3::new(0.0, 0.78 * sy, 0.0), Vec3::new(0.0, 0.89 * sy, 0.0), Vec2::new(hip_w + 0.005, 0.102), Vec2::new(waist_w + 0.006, 0.088), 20, 3);
        out.push(RenderSubmesh {
            name: "proc_shorts".into(),
            vertices: uv,
            indices: ui,
            kind: 0,
            base_color: shorts_color,
            color2: shorts_color,
            color3: shorts_color,
            color4: [0.0; 4],
            shadow_color: shorts_color,
            extra2: [0.0; 4],
            gloss: 0.05,
            main_tex_path: None,
            mask_tex_path: None,
            detail_tex_path: None,
            alpha_mask_path: None,
            overlay_tex_path: None,
            alpha_mask_chan: 0,
            double_sided: false,
            ..Default::default()
        });
        let mut brv = Vec::new();
        let mut bri = Vec::new();
        for side in [-1.0f32, 1.0] {
            push_ellipsoid(&mut brv, &mut bri, Vec3::new(side * bust_x, (1.13 + bust_y) * sy, 0.070 + bust_size * 0.4), Vec3::new(bust_size + 0.004, bust_size + 0.003, bust_size + 0.003), Quat::IDENTITY, 14, 10);
        }
        out.push(RenderSubmesh {
            name: "proc_bra".into(),
            vertices: brv,
            indices: bri,
            kind: 0,
            base_color: bra_color,
            color2: bra_color,
            color3: bra_color,
            color4: [0.0; 4],
            shadow_color: bra_color,
            extra2: [0.0; 4],
            gloss: 0.05,
            main_tex_path: None,
            mask_tex_path: None,
            detail_tex_path: None,
            alpha_mask_path: None,
            overlay_tex_path: None,
            alpha_mask_chan: 0,
            double_sided: false,
            ..Default::default()
        });
    }

    let _ = Mat4::IDENTITY;
    out
}
