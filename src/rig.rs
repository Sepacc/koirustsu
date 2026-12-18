#![allow(dead_code)]
//! Koikatsu skeleton, shape animation (cf_anmShapeBody/Head), blendshapes, and CPU skinning.

use crate::backend::ExtractResponse;
use crate::card::{ClothPart, KoikatsuCard, PushupBodySliders};
use crate::procedural::{GpuVertex, RenderSubmesh};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Deserialize)]
pub struct BoneDef {
    pub name: String,
    pub parent: i32,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Debug, Clone, Deserialize)]
pub struct AnmKey {
    pub id: i32,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub scale: [f32; 3],
}

#[derive(Debug, Clone, Deserialize)]
pub struct CustomShapeRow {
    pub category: usize,
    pub bone: String,
    pub tx: bool,
    pub ty: bool,
    pub tz: bool,
    pub rx: bool,
    pub ry: bool,
    pub rz: bool,
    pub sx: bool,
    pub sy: bool,
    pub sz: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BlendShapeMeta {
    pub name: String,
    #[serde(default)]
    pub deltas: Vec<(u32, f32, f32, f32, f32, f32, f32)>,
    #[serde(default)]
    pub bin_offset: usize,
    #[serde(default)]
    pub bin_count: usize,
}

fn default_cloth_state() -> String {
    "on".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct MeshMeta {
    pub name: String,
    pub mesh_name: String,
    pub vertex_count: usize,
    pub vertex_offset: usize,
    #[serde(default)]
    pub vertex_stride: Option<usize>,
    pub index_count: usize,
    pub index_offset: usize,
    pub bone_names: Vec<String>,
    #[serde(default)]
    pub bone_indices: Vec<i32>,
    #[serde(default)]
    pub node_idx: Option<usize>,
    pub bindposes: Vec<[f32; 16]>,
    pub textures: HashMap<String, Option<String>>,
    pub material: serde_json::Value,
    pub local_pos: [f32; 3],
    pub local_rot: [f32; 4],
    pub local_scale: [f32; 3],
    pub parent_bone: String,
    #[serde(default = "default_cloth_state")]
    pub cloth_state: String,
    #[serde(default)]
    pub blendshapes: Vec<BlendShapeMeta>,
}

fn default_col_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

fn default_col_rot() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

#[derive(Debug, Clone, Deserialize)]
pub struct ColliderDef {
    pub bone: String,
    #[serde(default)]
    pub parent_bone: String,
    #[serde(default)]
    pub pos: [f32; 3],
    #[serde(default = "default_col_rot")]
    pub rot: [f32; 4],
    #[serde(default = "default_col_scale")]
    pub scale: [f32; 3],
    #[serde(default)]
    pub center: [f32; 3],
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub height: f32,
    #[serde(default)]
    pub direction: i32,
    #[serde(default)]
    pub bound: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DynamicBoneDef {
    pub root: String,
    #[serde(default)]
    pub damping: f32,
    #[serde(default)]
    pub elasticity: f32,
    #[serde(default)]
    pub stiffness: f32,
    #[serde(default)]
    pub inert: f32,
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub radius_curve: Vec<[f32; 2]>,
    #[serde(default)]
    pub end_length: f32,
    #[serde(default)]
    pub end_offset: [f32; 3],
    #[serde(default)]
    pub gravity: [f32; 3],
    #[serde(default)]
    pub force: [f32; 3],
    #[serde(default)]
    pub exclusions: Vec<String>,
    #[serde(default)]
    pub freeze_axis: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BaseMeta {
    pub bones: Vec<BoneDef>,
    pub head_bones: Vec<BoneDef>,
    #[serde(default)]
    pub colliders: Vec<ColliderDef>,
    #[serde(default)]
    pub dynamic_bones: Vec<DynamicBoneDef>,
    pub body_meshes: Vec<MeshMeta>,
    pub head_meshes: Vec<MeshMeta>,
    pub anm_body: HashMap<String, Vec<AnmKey>>,
    pub anm_head: HashMap<String, Vec<AnmKey>>,
    pub textures: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HairLengthTarget {
    pub bone_idx: usize,
    pub base_length: f32,
    pub add_length: f32,
}

fn default_use_color() -> [bool; 3] {
    [true, true, true]
}

#[derive(Debug, Clone, Deserialize)]
pub struct PartMeta {
    pub key: String,
    pub name: String,
    pub cat_no: i32,
    pub item_id: i32,
    pub kind: i32,
    pub state_type: i32,
    #[serde(default)]
    pub not_bra: bool,
    #[serde(default)]
    pub hide_shorts: bool,
    #[serde(default)]
    pub hide_hair: bool,
    #[serde(default = "default_use_color")]
    pub use_color: [bool; 3],
    #[serde(default)]
    pub rend_hair: Vec<String>,
    #[serde(default)]
    pub move_idx: Option<usize>,
    #[serde(default)]
    pub move2_idx: Option<usize>,
    #[serde(default)]
    pub bones: Vec<BoneDef>,
    #[serde(default)]
    pub hair_length_targets: Vec<HairLengthTarget>,
    #[serde(default)]
    pub dynamic_bones: Vec<DynamicBoneDef>,
    #[serde(default)]
    pub colliders: Vec<ColliderDef>,
    #[serde(default)]
    pub anim_clip: Option<crate::pose::LoadedAnimation>,
    #[serde(default)]
    pub over_inner_mask: Option<String>,
    #[serde(default)]
    pub over_bra_mask: Option<String>,
    pub meshes: Vec<MeshMeta>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BodyPaintLayoutRow {
    #[serde(rename = "CenterX", default)]
    pub center_x: String,
    #[serde(rename = "MoveX", default)]
    pub move_x: String,
    #[serde(rename = "CenterY", default)]
    pub center_y: String,
    #[serde(rename = "MoveY", default)]
    pub move_y: String,
    #[serde(rename = "Rot", default)]
    pub rot: String,
    #[serde(rename = "CenterScale", default)]
    pub center_scale: String,
    #[serde(rename = "AddScale", default)]
    pub add_scale: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FacePaintLayoutRow {
    #[serde(rename = "PosX", default)]
    pub pos_x: String,
    #[serde(rename = "PosY", default)]
    pub pos_y: String,
    #[serde(rename = "Rot", default)]
    pub rot: String,
    #[serde(rename = "Scale", default)]
    pub scale: String,
}

#[derive(Debug, Clone)]
pub struct BodyPaintLayout {
    pub center_x: f32,
    pub move_x: f32,
    pub center_y: f32,
    pub move_y: f32,
    pub rot: f32,
    pub center_scale: f32,
    pub add_scale: f32,
}

#[derive(Debug, Clone)]
pub struct FacePaintLayout {
    pub pos_x: f32,
    pub pos_y: f32,
    pub rot: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogCategories {
    #[serde(rename = "3", default)]
    pub body_paint_layout: HashMap<String, BodyPaintLayoutRow>,
    #[serde(rename = "7", default)]
    pub face_paint_layout: HashMap<String, FacePaintLayoutRow>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogFile {
    #[serde(default)]
    pub custom_body: Vec<CustomShapeRow>,
    #[serde(default)]
    pub custom_head: Vec<CustomShapeRow>,
    #[serde(default)]
    pub categories: Option<CatalogCategories>,
}

#[derive(Clone)]
pub struct SkinnedVertex {
    pub pos: Vec3,
    pub norm: Vec3,
    pub uv: Vec2,
    pub uv2: Vec2,
    pub uv1: Vec2,
    pub bones: [u32; 4],
    pub weights: [f32; 4],
}

#[derive(Clone)]
pub struct LoadedMesh {
    pub meta: MeshMeta,
    pub vertices: Vec<SkinnedVertex>,
    pub indices: Vec<u32>,
    pub bindposes: Vec<Mat4>,
}

#[derive(Clone)]
pub struct LoadedPart {
    pub slot_key: String,
    pub name: String,
    pub cat_no: i32,
    pub state_type: i32,
    pub hide_bot: bool,
    pub not_bra: bool,
    pub hide_shorts: bool,
    pub hide_hair: bool,
    pub use_color: [bool; 3],
    pub rend_hair: Vec<String>,
    pub move_idx: Option<usize>,
    pub move2_idx: Option<usize>,
    pub bones: Vec<BoneDef>,
    pub hair_length_targets: Vec<HairLengthTarget>,
    pub dynamic_bones: Vec<DynamicBoneDef>,
    pub colliders: Vec<ColliderDef>,
    pub anim_clip: Option<crate::pose::LoadedAnimation>,
    pub over_inner_mask: Option<String>,
    pub over_bra_mask: Option<String>,
    pub meshes: Vec<LoadedMesh>,
}

pub struct BaseRigAssets {
    pub body_bones: Vec<BoneDef>,
    pub head_bones: Vec<BoneDef>,
    pub colliders: Vec<ColliderDef>,
    pub dynamic_bones: Vec<DynamicBoneDef>,
    pub body_meshes: Vec<LoadedMesh>,
    pub head_meshes: Vec<LoadedMesh>,
    pub anm_body: HashMap<String, Vec<AnmKey>>,
    pub anm_head: HashMap<String, Vec<AnmKey>>,
    pub custom_body: Vec<CustomShapeRow>,
    pub custom_head: Vec<CustomShapeRow>,
    pub base_textures: HashMap<String, String>,
    pub body_paint_layouts: HashMap<i32, BodyPaintLayout>,
    pub face_paint_layouts: HashMap<i32, FacePaintLayout>,
}

pub struct RigAssets {
    pub base: Arc<BaseRigAssets>,
    pub parts: HashMap<String, Arc<LoadedPart>>,
    pub face_textures: HashMap<String, String>,
}

#[derive(Clone)]
pub(crate) struct WorldCollider {
    bone: String,
    p0: Vec3,
    p1: Vec3,
    radius: f32,
    is_capsule: bool,
    bound: i32,
}

#[derive(Clone)]
struct SimParticle {
    bone_idx: usize,
    bone_name: Option<String>,
    parent: Option<usize>,
    primary_child: Option<usize>,
    pos: Vec3,
    prev_pos: Vec3,
    radius: f32,
}

#[derive(Clone)]
struct SimChain {
    particles: Vec<SimParticle>,
    prev_dt_scale: f32,
}

/// Decompose a TRS Mat4 safely even when one or more scale axes are zero (e.g. ABMX zeroed axis),
/// avoiding NaNs from division by zero in `Mat4::to_scale_rotation_translation`.
fn decompose_trs_safe(m: Mat4) -> (Vec3, Quat, Vec3) {
    let p = m.w_axis.truncate();
    let c0 = m.x_axis.truncate();
    let c1 = m.y_axis.truncate();
    let c2 = m.z_axis.truncate();
    let det = c0.dot(c1.cross(c2));
    let sx_abs = c0.length();
    let sy = c1.length();
    let sz = c2.length();
    const EPS: f32 = 1e-6;
    if sx_abs >= EPS && sy >= EPS && sz >= EPS {
        let mut sx = sx_abs;
        let x = if det < 0.0 {
            sx = -sx;
            -c0 / sx_abs
        } else {
            c0 / sx_abs
        };
        let y = (c1 / sy).normalize_or_zero();
        let z = (c2 / sz).normalize_or_zero();
        let q = Quat::from_mat3(&Mat3::from_cols(x, y, z));
        if q.is_finite() {
            return (Vec3::new(sx, sy, sz), q.normalize(), p);
        }
    }
    let (ax, ay, az) = match (sx_abs >= EPS, sy >= EPS, sz >= EPS) {
        (true, true, false) => {
            let x = c0 / sx_abs;
            let y_raw = c1 - x * x.dot(c1);
            let y = if y_raw.length_squared() >= EPS * EPS {
                y_raw.normalize()
            } else {
                x.any_orthonormal_pair().0
            };
            (x, y, x.cross(y))
        }
        (false, true, true) => {
            let y = c1 / sy;
            let z_raw = c2 - y * y.dot(c2);
            let z = if z_raw.length_squared() >= EPS * EPS {
                z_raw.normalize()
            } else {
                y.any_orthonormal_pair().0
            };
            (y.cross(z), y, z)
        }
        (true, false, true) => {
            let z = c2 / sz;
            let x_raw = c0 - z * z.dot(c0);
            let x = if x_raw.length_squared() >= EPS * EPS {
                x_raw.normalize()
            } else {
                z.any_orthonormal_pair().0
            };
            (x, z.cross(x), z)
        }
        (true, false, false) => {
            let x = c0 / sx_abs;
            let (y, z) = x.any_orthonormal_pair();
            (x, y, z)
        }
        (false, true, false) => {
            let y = c1 / sy;
            let (z, x) = y.any_orthonormal_pair();
            (x, y, z)
        }
        (false, false, true) => {
            let z = c2 / sz;
            let (x, y) = z.any_orthonormal_pair();
            (x, y, z)
        }
        _ => (Vec3::X, Vec3::Y, Vec3::Z),
    };
    let q = Quat::from_mat3(&Mat3::from_cols(ax, ay, az));
    let q = if q.is_finite() { q.normalize() } else { Quat::IDENTITY };
    (Vec3::new(sx_abs, sy, sz), q, p)
}

#[derive(Default)]
pub struct DynamicBoneSolver {
    chains: HashMap<(String, String), SimChain>,
    seen_this_frame: Vec<(String, String)>,
    seen_bones: std::collections::HashSet<String>,
    settle_frames_left: u32,
    breast_pos: [Vec3; 2],
    breast_vel: [Vec3; 2],
    spin_impulse: Vec2,
    prev_bra_worn: Option<bool>,
}

impl DynamicBoneSolver {
    pub fn reset(&mut self) {
        self.chains.clear();
        self.settle_frames_left = 12;
        self.breast_pos = [Vec3::ZERO; 2];
        self.breast_vel = [Vec3::ZERO; 2];
        self.spin_impulse = Vec2::ZERO;
        self.prev_bra_worn = None;
    }

    pub fn reset_breast(&mut self) {
        self.breast_pos = [Vec3::ZERO; 2];
        self.breast_vel = [Vec3::ZERO; 2];
        self.spin_impulse = Vec2::ZERO;
        self.prev_bra_worn = None;
    }

    pub fn reset_hair(&mut self) {
        self.chains.retain(|(scope, _), _| !scope.starts_with("hair_") && !scope.starts_with("acc_"));
    }

    pub fn add_breast_impulse(&mut self, dx_px: f32, dy_px: f32) {
        self.spin_impulse.x = (self.spin_impulse.x + dx_px * 0.0024).clamp(-0.22, 0.22);
        self.spin_impulse.y = (self.spin_impulse.y + dy_px * 0.0024).clamp(-0.22, 0.22);
    }

    pub fn is_settled(&self) -> bool {
        self.settle_frames_left == 0
            && self.spin_impulse.length_squared() < 1e-6
            && self.breast_pos[0].length_squared() < 1e-7
            && self.breast_pos[1].length_squared() < 1e-7
            && self.breast_vel[0].length_squared() < 1e-6
            && self.breast_vel[1].length_squared() < 1e-6
    }

    /// Simulates dual breast DynamicBone_Ver02 spring chains (`cf_j_bust01..03_L/R`).
    /// Responds to fast model rotation (`spin_impulse`), bra removal bounce, softness & Pushup firmness.
    pub fn step_breast(
        &mut self,
        dt: f32,
        softness: f32,
        weight: f32,
        size: f32,
        firmness: f32,
        bra_worn: bool,
        animate: bool,
        time: f32,
    ) -> ([Vec3; 2], [Vec3; 2], f32) {
        let soft = softness.clamp(0.0, 1.0);
        let sz = size.clamp(0.0, 1.0);
        let looseness = if bra_worn {
            (0.18 + (1.0 - firmness.clamp(0.0, 1.0)) * 0.55) * (0.55 + soft * 0.65)
        } else {
            (0.75 + soft * 0.95) * (0.50 + sz * 0.70)
        };

        // Taking off bra / pushup triggers an immediate soft drop bounce
        if self.prev_bra_worn == Some(true) && !bra_worn {
            let drop_vel = -0.105 * (0.40 + sz * 0.60) * (0.60 + weight * 0.40);
            self.breast_vel[0].y += drop_vel;
            self.breast_vel[1].y += drop_vel * 0.94;
            self.breast_vel[0].z += 0.03 * (0.4 + sz);
            self.breast_vel[1].z += 0.03 * (0.4 + sz);
        }
        self.prev_bra_worn = Some(bra_worn);

        // Consume angular orbit spin impulse into spring velocity
        if self.spin_impulse.length_squared() > 1e-7 {
            let sx = self.spin_impulse.x * looseness;
            let sy = self.spin_impulse.y * looseness;
            self.breast_vel[0].x += sx;
            self.breast_vel[1].x += sx * 0.92;
            self.breast_vel[0].y += -sy * 0.85;
            self.breast_vel[1].y += -sy * 0.80;
            self.breast_vel[0].z += sx * 0.30;
            self.breast_vel[1].z -= sx * 0.30;
            self.spin_impulse = Vec2::ZERO;
        }

        // Subtle breathing inertial acceleration during idle animation
        let breath_acc = if animate {
            (time * 2.1).cos() * 0.032 * looseness
        } else {
            0.0
        };

        let bra_restrain = if bra_worn {
            (0.35 + firmness.clamp(0.0, 1.0) * 0.65).clamp(0.35, 1.0)
        } else {
            0.0
        };
        let base_omega = if bra_worn {
            17.5 + bra_restrain * 8.5
        } else {
            14.2 - soft * 4.8
        };
        let zeta = if bra_worn {
            0.40 + bra_restrain * 0.32
        } else {
            0.25 - soft * 0.14
        };

        let sub = 3usize;
        let h = dt.clamp(0.001, 0.05) / sub as f32;
        for (side, asym) in [(0usize, 1.0f32), (1usize, 0.94f32)] {
            let omega = base_omega * asym;
            let k = omega * omega;
            let c = 2.0 * zeta * omega;
            for _ in 0..sub {
                let p = self.breast_pos[side];
                let v = self.breast_vel[side];
                let acc = -k * p - c * v + Vec3::new(0.0, breath_acc, 0.0);
                let nv = (v + acc * h).clamp(Vec3::splat(-0.45), Vec3::splat(0.45));
                let np = (p + nv * h).clamp(Vec3::splat(-0.030), Vec3::splat(0.030));
                self.breast_vel[side] = nv;
                self.breast_pos[side] = np;
            }
            if self.breast_pos[side].length_squared() < 1e-8 && self.breast_vel[side].length_squared() < 1e-6 {
                self.breast_pos[side] = Vec3::ZERO;
                self.breast_vel[side] = Vec3::ZERO;
            }
        }

        let droop_deg = if bra_worn {
            0.0
        } else {
            weight.clamp(0.0, 1.0) * (0.25 + sz * 0.75) * 4.2
        };

        let deg_scale = 520.0;
        let mut rot01 = [Vec3::ZERO; 2];
        let mut rot02 = [Vec3::ZERO; 2];
        for i in 0..2 {
            let p = self.breast_pos[i];
            let v = self.breast_vel[i];
            rot01[i] = Vec3::new(
                (-p.y * deg_scale - droop_deg).clamp(-16.0, 16.0),
                (p.x * deg_scale * 0.85).clamp(-14.0, 14.0),
                (-p.x * deg_scale * 0.35).clamp(-8.0, 8.0),
            );
            rot02[i] = Vec3::new(
                ((-p.y * 0.55 - v.y * 0.028) * deg_scale).clamp(-12.0, 12.0),
                ((p.x * 0.55 - v.x * 0.028) * deg_scale).clamp(-12.0, 12.0),
                0.0,
            );
        }
        (rot01, rot02, droop_deg)
    }

    fn eval_curve(keys: &[[f32; 2]], t: f32) -> f32 {
        if keys.is_empty() {
            return 1.0;
        }
        if keys.len() == 1 || t <= keys[0][0] {
            return keys[0][1];
        }
        for w in keys.windows(2) {
            let (t0, v0) = (w[0][0], w[0][1]);
            let (t1, v1) = (w[1][0], w[1][1]);
            if t <= t1 {
                let u = if (t1 - t0).abs() > 1e-6 { (t - t0) / (t1 - t0) } else { 0.0 };
                return v0 + (v1 - v0) * u.clamp(0.0, 1.0);
            }
        }
        keys.last().map(|k| k[1]).unwrap_or(1.0)
    }

    fn build_world_colliders(
        colliders: &[ColliderDef],
        world_map: &HashMap<String, Mat4>,
        char_scale: f32,
    ) -> Vec<WorldCollider> {
        let mut out = Vec::with_capacity(colliders.len());
        for col in colliders {
            if col.radius <= 0.0001 {
                continue;
            }
            let m = world_map.get(&col.bone).copied().unwrap_or_else(|| {
                let pm = world_map.get(&col.parent_bone).copied().unwrap_or(Mat4::IDENTITY);
                let q = Quat::from_xyzw(col.rot[0], col.rot[1], col.rot[2], col.rot[3]).normalize();
                pm * Mat4::from_scale_rotation_translation(Vec3::from(col.scale), q, Vec3::from(col.pos))
            });
            let sx = m.col(0).truncate().length();
            let sy = m.col(1).truncate().length();
            let sz = m.col(2).truncate().length();
            let lat_scale = match col.direction {
                0 => sy.max(sz),
                1 => sx.max(sz),
                _ => sx.max(sy),
            }
            .max(0.005 * char_scale);
            let world_r = col.radius * lat_scale;
            let ctr = Vec3::from(col.center);
            let is_cap = col.height > col.radius * 2.0 + 1e-4;
            let skirt_margin = if col.bone.contains("siri") {
                0.004 * char_scale
            } else {
                0.0
            };
            let eff_r = world_r + skirt_margin;
            if is_cap {
                let dir_v = match col.direction {
                    0 => Vec3::X,
                    1 => Vec3::Y,
                    _ => Vec3::Z,
                };
                let half = (col.height * 0.5 - col.radius).max(0.0);
                out.push(WorldCollider {
                    bone: col.bone.clone(),
                    p0: m.transform_point3(ctr - dir_v * half),
                    p1: m.transform_point3(ctr + dir_v * half),
                    radius: eff_r,
                    is_capsule: true,
                    bound: col.bound,
                });
            } else {
                let p = m.transform_point3(ctr);
                out.push(WorldCollider {
                    bone: col.bone.clone(),
                    p0: p,
                    p1: p,
                    radius: eff_r,
                    is_capsule: false,
                    bound: col.bound,
                });
            }
        }
        // Central glute bridge capsule covering lower-to-mid cleft between cf_hit_siri_L and cf_hit_siri_R
        let siri_cols: Vec<&WorldCollider> = out
            .iter()
            .filter(|c| c.bone.contains("siri") && !c.is_capsule && c.bound == 0)
            .collect();
        if siri_cols.len() >= 2 {
            let mid = (siri_cols[0].p0 + siri_cols[1].p0) * 0.5;
            let avg_r = (siri_cols[0].radius + siri_cols[1].radius) * 0.5;
            out.push(WorldCollider {
                bone: "cf_hit_siri_mid".to_string(),
                p0: mid + Vec3::new(0.0, 0.004 * char_scale, -0.005 * char_scale),
                p1: mid + Vec3::new(0.0, 0.042 * char_scale, -0.001 * char_scale),
                radius: avg_r * 0.92,
                is_capsule: true,
                bound: 0,
            });
        }
        // Anatomical shin/calf capsules (`cf_hit_leg_L/R`) ONLY when the thigh is raised/bent
        // (sitting/squatting poses where folded shins tuck beneath the thighs into the skirt hem).
        // Leaves standing poses 100% untouched.
        for (thigh_b, knee_b, ankle_b, scl_b, col_name) in [
            ("cf_j_thigh00_L", "cf_j_leg01_L", "cf_j_leg03_L", "cf_s_leg02_L", "cf_hit_leg_L"),
            ("cf_j_thigh00_R", "cf_j_leg01_R", "cf_j_leg03_R", "cf_s_leg02_R", "cf_hit_leg_R"),
        ] {
            if let (Some(tm), Some(km), Some(am)) = (
                world_map.get(thigh_b),
                world_map.get(knee_b),
                world_map.get(ankle_b),
            ) {
                let tp = tm.col(3).truncate();
                let kp = km.col(3).truncate();
                let ap = am.col(3).truncate();
                let thigh_dir = (kp - tp).normalize_or_zero();
                // Raised thigh (sitting/squatting/high-kick): thigh points well above straight-down (-Y)
                if thigh_dir.y > -0.65 && kp.distance_squared(ap) > (0.10 * char_scale) * (0.10 * char_scale) {
                    let leg_lat = world_map
                        .get(scl_b)
                        .map(|m| m.col(0).truncate().length().max(m.col(2).truncate().length()))
                        .unwrap_or(char_scale)
                        .clamp(0.2 * char_scale, 2.5 * char_scale);
                    out.push(WorldCollider {
                        bone: col_name.to_string(),
                        p0: kp.lerp(ap, 0.12),
                        p1: kp.lerp(ap, 0.88),
                        radius: 0.052 * leg_lat,
                        is_capsule: true,
                        bound: 0,
                    });
                }
            }
        }
        out
    }

    fn collide_particle(pos: &mut Vec3, p_radius: f32, is_skirt: bool, colliders: &[WorldCollider]) {
        if is_skirt {
            // Smooth, C1-continuous multi-collider resolution prevents left/right thigh ping-pong
            // jitter when sitting with thighs pressed together (overlapping L/R thigh capsules).
            for _sub in 0..4 {
                let mut push_sum = Vec3::ZERO;
                let mut weight_sum = 0.0f32;
                let mut max_pen = 0.0f32;
                for c in colliders {
                    if !(c.bone.contains("siri") || c.bone.contains("thigh") || c.bone.contains("leg")) {
                        continue;
                    }
                    let r = c.radius + p_radius;
                    let r2 = r * r;
                    let closest = if c.is_capsule {
                        let d = c.p1 - c.p0;
                        let d2 = d.length_squared();
                        if d2 > 1e-8 {
                            let t = ((*pos - c.p0).dot(d) / d2).clamp(0.0, 1.0);
                            c.p0 + d * t
                        } else {
                            c.p0
                        }
                    } else {
                        c.p0
                    };
                    let delta = *pos - closest;
                    let dist2 = delta.length_squared();
                    if c.bound == 0 && dist2 < r2 {
                        let dist = dist2.sqrt();
                        let pen = r - dist;
                        let dir = if dist > 1e-5 {
                            delta / dist
                        } else if c.bone.contains("thigh") || c.bone.contains("leg") {
                            Vec3::new(0.0, 0.7, 0.7).normalize()
                        } else {
                            Vec3::NEG_Z
                        };
                        push_sum += dir * pen;
                        weight_sum += pen;
                        max_pen = max_pen.max(pen);
                    } else if c.bound != 0 && dist2 > r2 && dist2 > 1e-10 {
                        *pos = closest + (delta / dist2.sqrt()) * r;
                    }
                }
                if weight_sum <= 1e-6 {
                    break;
                }
                let push_len = push_sum.length();
                if push_len > 1e-6 {
                    // Continuous blend: equals `push_sum` for 1 collider; smoothly scales to
                    // `max_pen` along the net non-canceling direction when 2+ colliders overlap!
                    let step_len = push_len.max(max_pen * (1.0 - (push_len / weight_sum)).clamp(0.0, 1.0) + push_len * (push_len / weight_sum));
                    *pos += (push_sum / push_len) * step_len.min(max_pen * 1.15);
                } else {
                    // Exact symmetric pinch between L & R thighs: lift smoothly up & forward
                    *pos += Vec3::new(0.0, max_pen * 0.85, max_pen * 0.52);
                }
            }
            return;
        }
        for c in colliders {
            let r = c.radius + p_radius;
            let r2 = r * r;
            let closest = if c.is_capsule {
                let d = c.p1 - c.p0;
                let d2 = d.length_squared();
                if d2 > 1e-8 {
                    let t = ((*pos - c.p0).dot(d) / d2).clamp(0.0, 1.0);
                    c.p0 + d * t
                } else {
                    c.p0
                }
            } else {
                c.p0
            };
            let delta = *pos - closest;
            let dist2 = delta.length_squared();
            if c.bound == 0 {
                if dist2 < r2 {
                    let dir = if dist2 > 1e-10 {
                        delta / dist2.sqrt()
                    } else {
                        Vec3::NEG_Z
                    };
                    *pos = closest + dir * r;
                }
            } else if dist2 > r2 && dist2 > 1e-10 {
                *pos = closest + (delta / dist2.sqrt()) * r;
            }
        }
    }

    fn collect_chain_rest(
        db: &DynamicBoneDef,
        bones: &[BoneDef],
        world_map: &HashMap<String, Mat4>,
        world_vec: Option<&[Mat4]>,
    ) -> Option<(Vec<Option<String>>, Vec<usize>, Vec<Option<usize>>, Vec<Option<usize>>, Vec<Mat4>, Vec<f32>)> {
        let root_bi = bones.iter().position(|b| b.name == db.root)?;
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); bones.len()];
        for (i, b) in bones.iter().enumerate() {
            if b.parent >= 0 && (b.parent as usize) < bones.len() {
                children[b.parent as usize].push(i);
            }
        }
        let mut bone_idxs: Vec<usize> = Vec::new();
        let mut parents: Vec<Option<usize>> = Vec::new();
        let mut depths: Vec<usize> = Vec::new();
        let mut stack: Vec<(usize, Option<usize>, usize)> = vec![(root_bi, None, 0)];
        while let Some((bi, pnode, depth)) = stack.pop() {
            let bname = &bones[bi].name;
            if depth > 0 && db.exclusions.iter().any(|ex| ex == bname) {
                continue;
            }
            let node_idx = bone_idxs.len();
            bone_idxs.push(bi);
            parents.push(pnode);
            depths.push(depth);
            for &ch in children[bi].iter().rev() {
                stack.push((ch, Some(node_idx), depth + 1));
            }
        }
        if bone_idxs.len() < 2 {
            return None;
        }
        let mut primary_child: Vec<Option<usize>> = vec![None; bone_idxs.len()];
        for i in 1..bone_idxs.len() {
            if let Some(p) = parents[i] {
                if primary_child[p].is_none() {
                    primary_child[p] = Some(i);
                }
            }
        }
        let mut names: Vec<Option<String>> = bone_idxs.iter().map(|&bi| Some(bones[bi].name.clone())).collect();
        let mut mats: Vec<Mat4> = bone_idxs
            .iter()
            .map(|&bi| {
                world_vec
                    .and_then(|wv| wv.get(bi).copied())
                    .unwrap_or_else(|| world_map.get(&bones[bi].name).copied().unwrap_or(Mat4::IDENTITY))
            })
            .collect();
        let (rs, _, _) = decompose_trs_safe(mats[0]);
        let root_scale = ((rs.x.abs() + rs.y.abs() + rs.z.abs()) / 3.0).max(0.05);

        // Virtual end tip (if end_length > 0 or end_offset != 0) so leaf bone tilts too
        let end_off = Vec3::from(db.end_offset);
        if db.end_length > 0.001 || end_off.length_squared() > 1e-6 {
            let last = names.len() - 1;
            if let Some(lp) = parents[last] {
                let p_last = mats[last].transform_point3(Vec3::ZERO);
                let p_prev = mats[lp].transform_point3(Vec3::ZERO);
                let seg = p_last - p_prev;
                let tip_world = if end_off.length_squared() > 1e-6 {
                    mats[last].transform_point3(end_off)
                } else {
                    p_last + seg.normalize_or_zero() * db.end_length.min(0.25 * root_scale)
                };
                let tip_idx = names.len();
                primary_child[last] = Some(tip_idx);
                names.push(None);
                bone_idxs.push(usize::MAX);
                parents.push(Some(last));
                primary_child.push(None);
                depths.push(depths[last] + 1);
                mats.push(Mat4::from_translation(tip_world));
            }
        }

        let max_depth = depths.iter().copied().max().unwrap_or(1).max(1) as f32;
        let radii: Vec<f32> = depths
            .iter()
            .map(|&d| {
                let t = d as f32 / max_depth;
                (db.radius * root_scale * Self::eval_curve(&db.radius_curve, t)).max(0.0)
            })
            .collect();

        Some((names, bone_idxs, parents, primary_child, mats, radii))
    }

    pub fn begin_frame(&mut self) {
        self.seen_this_frame.clear();
        self.seen_bones.clear();
    }

    pub fn end_frame(&mut self) {
        let seen = &self.seen_this_frame;
        self.chains.retain(|k, _| seen.contains(k));
        if self.settle_frames_left > 0 {
            self.settle_frames_left -= 1;
        }
    }

    pub fn step_chain(
        &mut self,
        scope: &str,
        db: &DynamicBoneDef,
        bones: &[BoneDef],
        colliders: &[WorldCollider],
        world_map: &mut HashMap<String, Mat4>,
        dt: f32,
        extra_settle: usize,
    ) {
        self.step_chain_inner(scope, db, bones, colliders, None, world_map, None, dt, extra_settle);
    }

    pub fn step_chain_vec(
        &mut self,
        scope: &str,
        db: &DynamicBoneDef,
        bones: &[BoneDef],
        colliders: &[WorldCollider],
        world_map: &mut HashMap<String, Mat4>,
        world_vec: &mut [Mat4],
        dt: f32,
        extra_settle: usize,
    ) {
        self.step_chain_inner(scope, db, bones, colliders, None, world_map, Some(world_vec), dt, extra_settle);
    }

    pub fn step_chain_with_rest(
        &mut self,
        scope: &str,
        db: &DynamicBoneDef,
        bones: &[BoneDef],
        colliders: &[WorldCollider],
        rest_world_map: &HashMap<String, Mat4>,
        world_map: &mut HashMap<String, Mat4>,
        dt: f32,
        extra_settle: usize,
    ) {
        self.step_chain_inner(
            scope,
            db,
            bones,
            colliders,
            Some(rest_world_map),
            world_map,
            None,
            dt,
            extra_settle,
        );
    }

    fn step_chain_inner(
        &mut self,
        scope: &str,
        db: &DynamicBoneDef,
        bones: &[BoneDef],
        colliders: &[WorldCollider],
        rest_world_map: Option<&HashMap<String, Mat4>>,
        world_map: &mut HashMap<String, Mat4>,
        mut world_vec: Option<&mut [Mat4]>,
        dt: f32,
        extra_settle: usize,
    ) {
        let key = (scope.to_string(), db.root.clone());
        if self.seen_this_frame.contains(&key) {
            return;
        }
        let read_map = rest_world_map.unwrap_or(world_map);
        let Some((names, bone_idxs, parents, primary_child, rest_mats, radii)) =
            Self::collect_chain_rest(db, bones, read_map, world_vec.as_deref())
        else {
            return;
        };
        if scope == "body"
            && names
                .iter()
                .skip(1)
                .flatten()
                .any(|bn| self.seen_bones.contains(bn))
        {
            return;
        }
        self.seen_this_frame.push(key.clone());
        if scope == "body" {
            for bn in names.iter().flatten() {
                self.seen_bones.insert(bn.clone());
            }
        }

        let n = names.len();
        let rest_pos: Vec<Vec3> = rest_mats.iter().map(|m| m.transform_point3(Vec3::ZERO)).collect();
        let char_scale = read_map
            .get("cf_n_height")
            .map(|m| m.col(1).truncate().length())
            .unwrap_or(1.0)
            .clamp(0.10, 4.0);
        let mut need_init = !self.chains.contains_key(&key);
        if let Some(ch) = self.chains.get(&key) {
            if ch.particles.len() != n || ch.particles[0].pos.distance(rest_pos[0]) > 0.18 * char_scale {
                need_init = true;
            }
        }

        let chain = self.chains.entry(key).or_insert_with(|| SimChain {
            particles: (0..n)
                .map(|i| SimParticle {
                    bone_name: names[i].clone(),
                    bone_idx: bone_idxs[i],
                    parent: parents[i],
                    primary_child: primary_child[i],
                    pos: rest_pos[i],
                    prev_pos: rest_pos[i],
                    radius: radii[i],
                })
                .collect(),
            prev_dt_scale: 1.0,
        });

        let mut settle_iters = extra_settle;
        if need_init {
            chain.particles = (0..n)
                .map(|i| SimParticle {
                    bone_name: names[i].clone(),
                    bone_idx: bone_idxs[i],
                    parent: parents[i],
                    primary_child: primary_child[i],
                    pos: rest_pos[i],
                    prev_pos: rest_pos[i],
                    radius: radii[i],
                })
                .collect();
            chain.prev_dt_scale = 1.0;
            self.settle_frames_left = self.settle_frames_left.max(8);
            settle_iters = settle_iters.max(18);
        }

        let is_skirt = db.root.contains("_sk_");
        let is_acc = scope.starts_with("acc_");
        let raw_dt_scale = (dt * 60.0).clamp(0.25, 2.0);
        let eff_dt_scale = if !is_skirt {
            (chain.prev_dt_scale * 0.65 + raw_dt_scale * 0.35).clamp(0.25, 2.0)
        } else {
            raw_dt_scale
        };
        let dt_ratio = (eff_dt_scale / chain.prev_dt_scale.max(0.25)).clamp(0.5, 1.5);
        chain.prev_dt_scale = eff_dt_scale;
        let damp = db.damping.clamp(0.0, 0.95);
        let eff_damp = if !is_skirt && is_acc { damp.max(0.24) } else { damp };
        let damp_fac = (1.0 - eff_damp).powf(eff_dt_scale);
        let elast = db.elasticity.clamp(0.0, 1.0);
        let stiff = db.stiffness.clamp(0.0, 0.99);
        let base_spring_w = if is_skirt { elast.max(0.28) } else { elast };
        let spring_step_w = if is_skirt || base_spring_w <= 1e-4 {
            base_spring_w
        } else {
            1.0 - (1.0 - base_spring_w).powf(eff_dt_scale)
        };
        let force_dt_scale = if !is_skirt && base_spring_w > 1e-4 && base_spring_w < 0.9999 {
            (spring_step_w / base_spring_w)
                * ((1.0 - base_spring_w) / (1.0 - spring_step_w).max(1e-4))
        } else {
            eff_dt_scale
        };
        let total_force = ((Vec3::from(db.gravity) + Vec3::from(db.force)) * char_scale)
            .clamp_length_max(0.015 * char_scale);

        // Detect sitting/squatting poses (where shin colliders `cf_hit_leg_*` are active) so we
        // only relax vertical gravity pull on raised thighs without altering standing skirt drape!
        let sitting_skirt_pose = is_skirt && colliders.iter().any(|c| c.bone.starts_with("cf_hit_leg_"));

        let steps = settle_iters.max(1);
        let mut collided = vec![false; n];
        for s_idx in 0..steps {
            let is_settling = settle_iters > 0 && s_idx + 1 < steps;
            let root_delta = rest_pos[0] - chain.particles[0].pos;
            if db.inert > 0.001 && !is_settling {
                let shift = root_delta * db.inert.clamp(0.0, 1.0);
                for i in 1..n {
                    chain.particles[i].pos += shift;
                    chain.particles[i].prev_pos += shift;
                }
            }
            chain.particles[0].pos = rest_pos[0];
            chain.particles[0].prev_pos = rest_pos[0];

            for i in 1..n {
                let p = &mut chain.particles[i];
                let mut vel = if is_settling {
                    Vec3::ZERO
                } else {
                    (p.pos - p.prev_pos) * dt_ratio * damp_fac
                };
                if is_skirt {
                    vel = vel.clamp_length_max(if sitting_skirt_pose { 0.008 * char_scale } else { 0.016 * char_scale });
                }
                let deadzone = if is_skirt { 0.00015 * char_scale } else { 0.00018 * char_scale };
                if deadzone > 0.0 && vel.length_squared() < deadzone * deadzone {
                    vel = Vec3::ZERO;
                }
                p.prev_pos = p.pos;
                p.pos += vel + total_force * force_dt_scale;
            }

            // Constraint + Collider passes
            let passes = if is_skirt || is_acc { 4 } else { 2 };
            let mut delta_q = vec![Quat::IDENTITY; n];
            collided.fill(false);
            for pass in 0..passes {
                delta_q.fill(Quat::IDENTITY);
                for i in 1..n {
                    let Some(pi) = chain.particles[i].parent else { continue };
                    let rest_dir = rest_pos[i] - rest_pos[pi];
                    let seg_len = rest_dir.length();
                    if seg_len < 1e-6 {
                        chain.particles[i].pos = chain.particles[pi].pos;
                        chain.particles[i].prev_pos = chain.particles[pi].pos;
                        continue;
                    }
                    let is_stub = !is_skirt && seg_len < 0.025 * char_scale;
                    let parent_on_sitting_thigh = sitting_skirt_pose && collided[pi];
                    // Preserve Koikatsu's authored skirt shape at the hip while damping upper-segment collision
                    // cascade in standing poses, and following thigh-deflected upper segments smoothly when sitting.
                    let inherited_q = if is_skirt && i >= 2 {
                        let follow_w = if parent_on_sitting_thigh {
                            0.50
                        } else if i == 2 {
                            0.14
                        } else {
                            0.08
                        };
                        Quat::IDENTITY.slerp(delta_q[pi], follow_w)
                    } else {
                        delta_q[pi]
                    };
                    let mut target_dir = inherited_q * rest_dir;
                    if is_skirt {
                        let flare_keep = if i >= 3 { 0.12 } else { 0.25 };
                        let down_dir = Vec3::new(rest_dir.x * flare_keep, -seg_len, rest_dir.z * flare_keep)
                            .normalize_or_zero()
                            * seg_len;
                        let mut drape_w = if i == 1 {
                            0.10
                        } else if i == 2 {
                            0.42
                        } else {
                            0.72
                        };
                        if parent_on_sitting_thigh {
                            drape_w *= 0.25;
                        }
                        target_dir = target_dir.lerp(down_dir, drape_w).normalize_or_zero() * seg_len;
                    }
                    let expected = chain.particles[pi].pos + target_dir;
                    if pass == 0 {
                        let mut spring_w = if sitting_skirt_pose {
                            spring_step_w.min(0.18)
                        } else {
                            spring_step_w
                        };
                        let mut eff_stiff = if is_skirt { stiff * 0.35 } else { stiff };
                        if is_stub {
                            spring_w = spring_w.max(0.75);
                            eff_stiff = eff_stiff.max(0.75);
                        }
                        chain.particles[i].pos = chain.particles[i].pos.lerp(expected, spring_w);
                        if eff_stiff > 0.001 {
                            let to_cur = chain.particles[i].pos - expected;
                            let max_dev = seg_len * (1.0 - eff_stiff);
                            let d = to_cur.length();
                            if d > max_dev && d > 1e-6 {
                                chain.particles[i].pos = expected + to_cur * (max_dev / d);
                            }
                        }
                    }
                    if matches!(db.freeze_axis, 1..=3) {
                        let axis_local = match db.freeze_axis {
                            1 => Vec3::X,
                            2 => Vec3::Y,
                            _ => Vec3::Z,
                        };
                        let axis_w = rest_mats[pi].transform_vector3(axis_local).normalize_or_zero();
                        if axis_w.length_squared() > 0.5 {
                            let delta = chain.particles[i].pos - expected;
                            chain.particles[i].pos -= axis_w * delta.dot(axis_w);
                        }
                    }
                    let parent_pos = chain.particles[pi].pos;
                    let dir_pre = (chain.particles[i].pos - parent_pos).normalize_or_zero();
                    if dir_pre.length_squared() > 0.5 {
                        chain.particles[i].pos = parent_pos + dir_pre * seg_len;
                    }
                    let p_rad = chain.particles[i].radius;
                    let pre_col = chain.particles[i].pos;
                    Self::collide_particle(&mut chain.particles[i].pos, p_rad, is_skirt, colliders);
                    if chain.particles[i].pos.distance_squared(pre_col) > 1e-10 {
                        collided[i] = true;
                    }
                    let dir_post = (chain.particles[i].pos - parent_pos).normalize_or_zero();
                    if dir_post.length_squared() > 0.5 {
                        chain.particles[i].pos = parent_pos + dir_post * seg_len;
                        let dq = Quat::from_rotation_arc(rest_dir / seg_len, dir_post);
                        delta_q[i] = dq;
                    }
                }
            }
            for i in 1..n {
                if sitting_skirt_pose && !is_settling && settle_iters == 0 {
                    // Temporal smoothing on collided sitting-pose skirt particles eliminates
                    // frame-to-frame flutter when thighs shift slightly during breathing loops.
                    let prev = chain.particles[i].prev_pos;
                    let cur = chain.particles[i].pos;
                    let delta = cur - prev;
                    let max_step = 0.012 * char_scale;
                    if delta.length_squared() > max_step * max_step {
                        let p_rad = chain.particles[i].radius;
                        chain.particles[i].pos = prev + delta.normalize() * max_step;
                        Self::collide_particle(&mut chain.particles[i].pos, p_rad, true, colliders);
                        if let Some(pi) = chain.particles[i].parent {
                            let pp = chain.particles[pi].pos;
                            let seg_len = (rest_pos[i] - rest_pos[pi]).length();
                            let d = (chain.particles[i].pos - pp).normalize_or_zero();
                            if d.length_squared() > 0.5 && seg_len > 1e-6 {
                                chain.particles[i].pos = pp + d * seg_len;
                            }
                        }
                    }
                }
                if collided[i] {
                    if is_skirt {
                        // Kill collision-induced bounce velocity completely so animated sitting
                        // poses never jitter/explode against thigh colliders.
                        chain.particles[i].prev_pos = chain.particles[i].pos;
                    } else {
                        chain.particles[i].prev_pos =
                            chain.particles[i].prev_pos.lerp(chain.particles[i].pos, 0.70);
                    }
                }
            }
        }

        // Write simulated bone matrices back to world_map and world_vec
        let mut final_dq = vec![Quat::IDENTITY; n];
        for i in 0..n {
            if let Some(ci) = chain.particles[i].primary_child {
                let r_dir = (rest_pos[ci] - rest_pos[i]).normalize_or_zero();
                let s_dir = (chain.particles[ci].pos - chain.particles[i].pos).normalize_or_zero();
                if r_dir.length_squared() > 0.5 && s_dir.length_squared() > 0.5 {
                    final_dq[i] = Quat::from_rotation_arc(r_dir, s_dir);
                }
            } else if let Some(pi) = chain.particles[i].parent {
                final_dq[i] = final_dq[pi];
            }
            if let Some(ref bname) = chain.particles[i].bone_name {
                let (s, r, _p) = decompose_trs_safe(rest_mats[i]);
                let m = Mat4::from_scale_rotation_translation(
                    s,
                    (final_dq[i] * r).normalize(),
                    chain.particles[i].pos,
                );
                if let Some(ref mut wv) = world_vec {
                    let bi = chain.particles[i].bone_idx;
                    if bi < wv.len() {
                        wv[bi] = m;
                    }
                }
                world_map.insert(bname.clone(), m);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct EffectiveBustState {
    pub sliders: PushupBodySliders,
    pub flatten_nipples: bool,
    pub pushup_active: bool,
    pub active_source: &'static str,
    pub bra_worn: bool,
    pub eff_firmness: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct MouthPatternDef {
    pub name: &'static str,
    pub face: (&'static str, &'static str),
    pub nose: (&'static str, &'static str),
    pub tooth: (&'static str, &'static str),
    pub canine: (&'static str, &'static str),
    pub tang: (&'static str, &'static str),
}

/// Exact 43 Koikatsu MouthCtrl patterns extracted from `bo_head_00.unity3d` (`FaceBlendShape.MouthCtrl`).
pub const MOUTH_PATTERNS: [MouthPatternDef; 43] = [
    MouthPatternDef { name: "Default",          face: ("_def_cl", "_def_op"),         nose: ("_def_cl", "_def_op"),         tooth: ("_def_cl", "_def_op"),       canine: ("_def_cl", "_def_op"),       tang: ("_def_cl", "_def_op") },
    MouthPatternDef { name: "Smile",            face: ("_bisyou_op", "_egao_op"),     nose: ("_bisyou_op", "_egao_op"),     tooth: ("_def_cl", "_egao_op"),      canine: ("_def_cl", "_egao_op"),      tang: ("_bisyou_op", "_egao_op") },
    MouthPatternDef { name: "Happy",            face: ("_uresi_cl", "_uresi_op"),     nose: ("_uresi_cl", "_uresi_op"),     tooth: ("_uresi_cl", "_uresi_op"),   canine: ("_uresi_cl", "_uresi_op"),   tang: ("_uresi_cl", "_uresi_op") },
    MouthPatternDef { name: "Happy (S)",        face: ("_bisyou_op", "_uresi_s_op"),  nose: ("_bisyou_op", "_uresi_s_op"),  tooth: ("_def_cl", "_uresi_s_op"),   canine: ("_def_cl", "_uresi_s_op"),   tang: ("_bisyou_op", "_uresi_s_op") },
    MouthPatternDef { name: "Happy (SS)",       face: ("_bisyou_op", "_uresi_ss_op"), nose: ("_bisyou_op", "_uresi_ss_op"), tooth: ("_def_cl", "_uresi_ss_op"),  canine: ("_def_cl", "_uresi_ss_op"),  tang: ("_bisyou_op", "_uresi_ss_op") },
    MouthPatternDef { name: "Doki",             face: ("_doki_cl", "_doki_s_op"),     nose: ("_doki_cl", "_doki_s_op"),     tooth: ("_doki_cl", "_doki_s_op"),   canine: ("_doki_cl", "_doki_s_op"),   tang: ("_doki_cl", "_doki_s_op") },
    MouthPatternDef { name: "Doki (S)",         face: ("_doki_s_cl", "_doki_s_op"),   nose: ("_doki_s_cl", "_doki_s_op"),   tooth: ("_doki_s_cl", "_doki_s_op"), canine: ("_doki_s_cl", "_doki_s_op"), tang: ("_doki_s_cl", "_doki_s_op") },
    MouthPatternDef { name: "Doki (SS)",        face: ("_doki_ss_cl", "_doki_ss_op"), nose: ("_doki_ss_cl", "_doki_ss_op"), tooth: ("_doki_ss_cl", "_doki_ss_op"), canine: ("_doki_ss_cl", "_doki_ss_op"), tang: ("_doki_ss_cl", "_doki_ss_op") },
    MouthPatternDef { name: "Angry",            face: ("_ikari_cl", "_ikari_op"),     nose: ("_ikari_cl", "_ikari_op"),     tooth: ("_ikari_cl", "_ikari_op"),   canine: ("_ikari_cl", "_ikari_op"),   tang: ("_ikari_cl", "_ikari_op") },
    MouthPatternDef { name: "Angry 2",          face: ("_ikari_cl", "_ikari02_op"),   nose: ("_ikari_cl", "_ikari02_op"),   tooth: ("_ikari_cl", "_ikari02_op"), canine: ("_ikari_cl", "_ikari02_op"), tang: ("_ikari_cl", "_ikari02_op") },
    MouthPatternDef { name: "Serious 1",        face: ("_doki_ss_cl", "_sinken02_op"), nose: ("_doki_ss_cl", "_sinken02_op"), tooth: ("_doki_ss_cl", "_sinken02_op"), canine: ("_doki_ss_cl", "_sinken02_op"), tang: ("_doki_ss_cl", "_sinken02_op") },
    MouthPatternDef { name: "Serious 2",        face: ("_sinken03_cl", "_sinken03_op"), nose: ("_sinken03_cl", "_sinken03_op"), tooth: ("_sinken03_cl", "_sinken03_op"), canine: ("_sinken03_cl", "_sinken03_op"), tang: ("_sinken03_cl", "_sinken03_op") },
    MouthPatternDef { name: "Hate",             face: ("_sinken03_cl", "_keno_op"),   nose: ("_sinken03_cl", "_keno_op"),   tooth: ("_sinken03_cl", "_keno_op"), canine: ("_sinken03_cl", "_keno_op"), tang: ("_sinken03_cl", "_keno_op") },
    MouthPatternDef { name: "Lonely",           face: ("_doki_ss_cl", "_sabisi_op"),  nose: ("_doki_ss_cl", "_sabisi_op"),  tooth: ("_doki_ss_cl", "_sabisi_op"), canine: ("_doki_ss_cl", "_sabisi_op"), tang: ("_doki_ss_cl", "_sabisi_op") },
    MouthPatternDef { name: "Flustered",        face: ("_sinken03_cl", "_aseri_op"),  nose: ("_sinken03_cl", "_aseri_op"),  tooth: ("_sinken03_cl", "_aseri_op"), canine: ("_sinken03_cl", "_aseri_op"), tang: ("_sinken03_cl", "_aseri_op") },
    MouthPatternDef { name: "Dissatisfied",     face: ("_human_cl", "_o_l_op"),       nose: ("_human_cl", "_o_l_op"),       tooth: ("_human_cl", "_e_s_op"),     canine: ("_human_cl", "_e_l_op"),     tang: ("_human_cl", "_e_s_op") },
    MouthPatternDef { name: "Amazed",           face: ("_doki_ss_cl", "_akire_op"),   nose: ("_doki_ss_cl", "_akire_op"),   tooth: ("_doki_ss_cl", "_akire_op"), canine: ("_doki_ss_cl", "_akire_op"), tang: ("_doki_ss_cl", "_akire_op") },
    MouthPatternDef { name: "Surprised",        face: ("_def_cl", "_odoro_op"),       nose: ("_def_cl", "_odoro_op"),       tooth: ("_def_cl", "_odoro_op"),     canine: ("_def_cl", "_odoro_op"),     tang: ("_def_cl", "_odoro_op") },
    MouthPatternDef { name: "Surprised (S)",    face: ("_def_cl", "_odoro_s_op"),     nose: ("_def_cl", "_odoro_s_op"),     tooth: ("_def_cl", "_odoro_s_op"),   canine: ("_def_cl", "_odoro_s_op"),   tang: ("_def_cl", "_odoro_s_op") },
    MouthPatternDef { name: "Smug",             face: ("_doya_cl", "_doya_op"),       nose: ("_doya_cl", "_doya_op"),       tooth: ("_doya_cl", "_doya_op"),     canine: ("_doya_cl", "_doya_op"),     tang: ("_doya_cl", "_doya_op") },
    MouthPatternDef { name: "Tongue Out",       face: ("_pero_cl", "_pero_cl"),       nose: ("_pero_cl", "_pero_cl"),       tooth: ("_pero_cl", "_pero_cl"),     canine: ("_pero_cl", "_pero_cl"),     tang: ("_pero_cl", "_pero_cl") },
    MouthPatternDef { name: "Lick",             face: ("_def_cl", "_name_op"),        nose: ("_def_cl", "_name_op"),        tooth: ("_def_cl", "_name_op"),      canine: ("_def_cl", "_name_op"),      tang: ("_def_cl", "_name_op") },
    MouthPatternDef { name: "Hold in Mouth",    face: ("_def_cl", "_kuwae_op"),       nose: ("_def_cl", "_kuwae_op"),       tooth: ("_def_cl", "_kuwae_op"),     canine: ("_def_cl", "_kuwae_op"),     tang: ("_def_cl", "_kuwae_op") },
    MouthPatternDef { name: "Kiss",             face: ("_kisu_op", "_kisu_op"),       nose: ("_kisu_op", "_kisu_op"),       tooth: ("_kisu_op", "_kisu_op"),     canine: ("_kisu_op", "_kisu_op"),     tang: ("_kisu_op", "_kisu_op") },
    MouthPatternDef { name: "Lick 2",           face: ("_name02_op", "_name02_op"),   nose: ("_name02_op", "_name02_op"),   tooth: ("_name02_op", "_name02_op"), canine: ("_name02_op", "_name02_op"), tang: ("_name02_op", "_name02_op") },
    MouthPatternDef { name: "A (Small)",        face: ("_n_s_cl", "_a_s_op"),         nose: ("_n_s_op", "_a_s_op"),         tooth: ("_def_cl", "_a_s_op"),       canine: ("_def_cl", "_a_s_op"),       tang: ("_def_cl", "_a_s_op") },
    MouthPatternDef { name: "A (Large)",        face: ("_n_l_cl", "_a_l_op"),         nose: ("_n_l_op", "_a_l_op"),         tooth: ("_def_cl", "_a_l_op"),       canine: ("_def_cl", "_a_l_op"),       tang: ("_def_cl", "_a_l_op") },
    MouthPatternDef { name: "I (Small)",        face: ("_n_s_cl", "_i_s_op"),         nose: ("_n_s_op", "_i_s_op"),         tooth: ("_def_cl", "_i_s_cl"),       canine: ("_def_cl", "_i_l_cl"),       tang: ("_def_cl", "_def_cl") },
    MouthPatternDef { name: "I (Large)",        face: ("_n_l_cl", "_i_l_op"),         nose: ("_n_l_op", "_i_l_op"),         tooth: ("_def_cl", "_i_l_cl"),       canine: ("_def_cl", "_i_l_cl"),       tang: ("_def_cl", "_def_cl") },
    MouthPatternDef { name: "U (Small)",        face: ("_n_s_cl", "_u_s_op"),         nose: ("_n_s_op", "_u_s_op"),         tooth: ("_def_cl", "_akire_op"),     canine: ("_def_cl", "_akire_op"),     tang: ("_def_cl", "_akire_op") },
    MouthPatternDef { name: "U (Large)",        face: ("_n_l_cl", "_u_l_op"),         nose: ("_n_l_op", "_u_l_op"),         tooth: ("_def_cl", "_akire_op"),     canine: ("_def_cl", "_akire_op"),     tang: ("_def_cl", "_akire_op") },
    MouthPatternDef { name: "E (Small)",        face: ("_n_s_cl", "_e_s_op"),         nose: ("_n_s_op", "_e_s_op"),         tooth: ("_def_cl", "_e_s_op"),       canine: ("_def_cl", "_e_l_op"),       tang: ("_def_cl", "_e_s_op") },
    MouthPatternDef { name: "E (Large)",        face: ("_n_l_cl", "_e_l_op"),         nose: ("_n_l_op", "_e_l_op"),         tooth: ("_def_cl", "_e_s_op"),       canine: ("_def_cl", "_e_l_op"),       tang: ("_def_cl", "_e_s_op") },
    MouthPatternDef { name: "O (Small)",        face: ("_n_s_cl", "_o_s_op"),         nose: ("_n_s_op", "_o_s_op"),         tooth: ("_def_cl", "_e_s_op"),       canine: ("_def_cl", "_e_l_op"),       tang: ("_def_cl", "_e_s_op") },
    MouthPatternDef { name: "O (Large)",        face: ("_n_l_cl", "_o_l_op"),         nose: ("_n_l_op", "_o_l_op"),         tooth: ("_def_cl", "_e_s_op"),       canine: ("_def_cl", "_e_l_op"),       tang: ("_def_cl", "_e_s_op") },
    MouthPatternDef { name: "N (Small)",        face: ("_n_s_cl", "_n_s_cl"),         nose: ("_n_s_op", "_n_s_op"),         tooth: ("_def_cl", "_def_cl"),       canine: ("_def_cl", "_def_cl"),       tang: ("_def_cl", "_def_cl") },
    MouthPatternDef { name: "N (Large)",        face: ("_n_l_cl", "_n_l_cl"),         nose: ("_n_l_op", "_n_l_op"),         tooth: ("_def_cl", "_def_cl"),       canine: ("_def_cl", "_def_cl"),       tang: ("_def_cl", "_def_cl") },
    MouthPatternDef { name: "Cat",              face: ("_neko_cl", "_neko_op"),       nose: ("_def_cl", "_def_op"),         tooth: ("_def_cl", "_e_s_op"),       canine: ("_def_cl", "_e_l_op"),       tang: ("_def_cl", "_e_s_op") },
    MouthPatternDef { name: "Triangle",         face: ("_san_op", "_san_op"),         nose: ("_san_op", "_san_op"),         tooth: ("_e_s_op", "_e_s_op"),       canine: ("_e_l_op", "_e_l_op"),       tang: ("_e_s_op", "_e_s_op") },
    MouthPatternDef { name: "Broad Smile",      face: ("_niko_cl", "_niko_op"),       nose: ("_niko_cl", "_niko_op"),       tooth: ("_def_cl", "_niko_op"),      canine: ("_def_cl", "_niko_op"),      tang: ("_def_cl", "_sinken03_op") },
    MouthPatternDef { name: "Eat",              face: ("_mogu_op", "_tabe_op"),       nose: ("_uresi_cl", "_sinken02_op"),  tooth: ("_def_cl", "_niko_op"),      canine: ("_def_cl", "_niko_op"),      tang: ("_def_cl", "_sinken03_op") },
    MouthPatternDef { name: "Chew",             face: ("_mogu_cl", "_mogu_op"),       nose: ("_n_l_op", "_uresi_cl"),       tooth: ("_def_cl", "_def_cl"),       canine: ("_def_cl", "_def_cl"),       tang: ("_def_cl", "_def_cl") },
    MouthPatternDef { name: "Pout (Closed)",    face: ("_human_cl", "_human_cl"),     nose: ("_human_cl", "_human_cl"),     tooth: ("_human_cl", "_human_cl"),   canine: ("_human_cl", "_human_cl"),   tang: ("_human_cl", "_human_cl") },
];

#[derive(Clone, Debug)]
pub struct PoseParams {
    pub pose_idx: usize,
    pub animate: bool,
    pub enable_breast_physics: bool,
    pub enable_hair_physics: bool,
    pub enable_part_anim: bool,
    pub config_brow_through_hair: bool,
    pub config_eyes_through_hair: bool,
    pub time: f32,
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub eye_look_yaw: f32,
    pub eye_look_pitch: f32,
    pub eye_open: f32,
    pub mouth_open: f32,
    pub eyebrow_ptn: i32,
    pub eyes_ptn: i32,
    pub mouth_ptn: i32,
    pub custom_anim: Option<Arc<crate::pose::LoadedAnimation>>,
    pub custom_anim_time: f32,
    pub custom_anim_loop: bool,
    pub studio_pose: Option<Arc<crate::pose::StudioPose>>,
    pub studio_bones: Option<Arc<HashMap<i32, crate::backend::StudioBoneEntry>>>,
}

impl Default for PoseParams {
    fn default() -> Self {
        Self {
            pose_idx: 0,
            animate: false,
            enable_breast_physics: false,
            enable_hair_physics: false,
            enable_part_anim: true,
            config_brow_through_hair: true,
            config_eyes_through_hair: true,
            time: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            eye_look_yaw: 0.0,
            eye_look_pitch: 0.0,
            eye_open: 1.0,
            mouth_open: 0.0,
            eyebrow_ptn: 0,
            eyes_ptn: 0,
            mouth_ptn: 0,
            custom_anim: None,
            custom_anim_time: 0.0,
            custom_anim_loop: true,
            studio_pose: None,
            studio_bones: None,
        }
    }
}

fn load_mesh_from_bin(mut meta: MeshMeta, bin: &[u8]) -> Option<LoadedMesh> {
    let stride = meta.vertex_stride.unwrap_or(64);
    let v_bytes = meta.vertex_count * stride;
    if meta.vertex_offset + v_bytes > bin.len() {
        return None;
    }
    let i_bytes = meta.index_count * 4;
    if meta.index_offset + i_bytes > bin.len() {
        return None;
    }

    let mut vertices = Vec::with_capacity(meta.vertex_count);
    let vb = &bin[meta.vertex_offset..meta.vertex_offset + v_bytes];
    #[inline(always)]
    fn rd_f32(b: &[u8], off: usize) -> f32 {
        f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }
    #[inline(always)]
    fn rd_u32(b: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }
    if stride >= 80 {
        for c in vb.chunks_exact(stride) {
            vertices.push(SkinnedVertex {
                pos: Vec3::new(rd_f32(c, 0), rd_f32(c, 4), rd_f32(c, 8)),
                norm: Vec3::new(rd_f32(c, 12), rd_f32(c, 16), rd_f32(c, 20)),
                uv: Vec2::new(rd_f32(c, 24), rd_f32(c, 28)),
                uv2: Vec2::new(rd_f32(c, 32), rd_f32(c, 36)),
                uv1: Vec2::new(rd_f32(c, 40), rd_f32(c, 44)),
                bones: [rd_u32(c, 48), rd_u32(c, 52), rd_u32(c, 56), rd_u32(c, 60)],
                weights: [rd_f32(c, 64), rd_f32(c, 68), rd_f32(c, 72), rd_f32(c, 76)],
            });
        }
    } else if stride >= 72 {
        for c in vb.chunks_exact(stride) {
            vertices.push(SkinnedVertex {
                pos: Vec3::new(rd_f32(c, 0), rd_f32(c, 4), rd_f32(c, 8)),
                norm: Vec3::new(rd_f32(c, 12), rd_f32(c, 16), rd_f32(c, 20)),
                uv: Vec2::new(rd_f32(c, 24), rd_f32(c, 28)),
                uv2: Vec2::new(rd_f32(c, 32), rd_f32(c, 36)),
                uv1: Vec2::ZERO,
                bones: [rd_u32(c, 40), rd_u32(c, 44), rd_u32(c, 48), rd_u32(c, 52)],
                weights: [rd_f32(c, 56), rd_f32(c, 60), rd_f32(c, 64), rd_f32(c, 68)],
            });
        }
    } else {
        for c in vb.chunks_exact(stride) {
            let uv0 = Vec2::new(rd_f32(c, 24), rd_f32(c, 28));
            vertices.push(SkinnedVertex {
                pos: Vec3::new(rd_f32(c, 0), rd_f32(c, 4), rd_f32(c, 8)),
                norm: Vec3::new(rd_f32(c, 12), rd_f32(c, 16), rd_f32(c, 20)),
                uv: uv0,
                uv2: uv0,
                uv1: Vec2::ZERO,
                bones: [rd_u32(c, 32), rd_u32(c, 36), rd_u32(c, 40), rd_u32(c, 44)],
                weights: [rd_f32(c, 48), rd_f32(c, 52), rd_f32(c, 56), rd_f32(c, 60)],
            });
        }
    }

    let mut indices = Vec::with_capacity(meta.index_count);
    let ib = &bin[meta.index_offset..meta.index_offset + i_bytes];
    for c in ib.chunks_exact(4) {
        indices.push(u32::from_le_bytes([c[0], c[1], c[2], c[3]]));
    }

    let bindposes = meta
        .bindposes
        .iter()
        .map(|arr| Mat4::from_cols_array(arr))
        .collect();

    // Decode compact binary blendshape deltas if present (28 bytes/delta: u32 + 6*f32)
    for bs in &mut meta.blendshapes {
        if bs.deltas.is_empty() && bs.bin_count > 0 {
            let b_bytes = bs.bin_count * 28;
            if bs.bin_offset + b_bytes <= bin.len() {
                let slice = &bin[bs.bin_offset..bs.bin_offset + b_bytes];
                bs.deltas = Vec::with_capacity(bs.bin_count);
                for c in slice.chunks_exact(28) {
                    bs.deltas.push((
                        rd_u32(c, 0),
                        rd_f32(c, 4),
                        rd_f32(c, 8),
                        rd_f32(c, 12),
                        rd_f32(c, 16),
                        rd_f32(c, 20),
                        rd_f32(c, 24),
                    ));
                }
            }
        }
    }

    Some(LoadedMesh {
        meta,
        vertices,
        indices,
        bindposes,
    })
}

fn load_part_from_disk(slot_key: &str, ppaths: &crate::backend::PartPaths) -> Result<LoadedPart, String> {
    let mbytes = std::fs::read(&ppaths.meta)
        .map_err(|e| format!("{slot_key} meta read failed ({}): {e}", ppaths.meta))?;
    let pbin = std::fs::read(&ppaths.bin)
        .map_err(|e| format!("{slot_key} bin read failed ({}): {e}", ppaths.bin))?;
    let pmeta = serde_json::from_slice::<PartMeta>(&mbytes)
        .map_err(|e| format!("{slot_key} meta JSON parse failed ({}): {e}", ppaths.meta))?;
    let state_type = pmeta.state_type;
    let meshes = pmeta
        .meshes
        .into_iter()
        .filter_map(|mut m| {
            let ln = m.name.to_ascii_lowercase();
            let is_emb = ln.contains("emblem") || ln.contains("enblem");
            if !is_emb
                && (ln.ends_with("_c") || ln.contains("_c_"))
                && !ln.ends_with("_d_c")
                && !ln.contains("_d_")
            {
                m.cloth_state = "hang".to_string();
            }
            let mname = m.name.clone();
            match load_mesh_from_bin(m, &pbin) {
                Some(lm) => Some(lm),
                None => {
                    crate::logger::warn("rig", format!("mesh bin decode failed: {slot_key}/{mname}"));
                    None
                }
            }
        })
        .collect();
    Ok(LoadedPart {
        slot_key: slot_key.to_string(),
        name: pmeta.name,
        cat_no: pmeta.cat_no,
        state_type,
        hide_bot: ppaths.hide_bot,
        not_bra: pmeta.not_bra,
        hide_shorts: pmeta.hide_shorts,
        hide_hair: pmeta.hide_hair,
        use_color: pmeta.use_color,
        rend_hair: pmeta.rend_hair,
        move_idx: pmeta.move_idx,
        move2_idx: pmeta.move2_idx,
        bones: pmeta.bones,
        hair_length_targets: pmeta.hair_length_targets,
        dynamic_bones: pmeta.dynamic_bones,
        colliders: pmeta.colliders,
        anim_clip: pmeta.anim_clip,
        over_inner_mask: pmeta.over_inner_mask,
        over_bra_mask: pmeta.over_bra_mask,
        meshes,
    })
}

impl BaseRigAssets {
    pub fn load(resp: &ExtractResponse) -> Result<Self, String> {
        let base_meta_bytes = std::fs::read(&resp.base.meta)
            .map_err(|e| format!("Failed reading base meta: {e}"))?;
        let base_meta: BaseMeta =
            serde_json::from_slice(&base_meta_bytes).map_err(|e| format!("Base meta JSON: {e}"))?;
        let base_bin =
            std::fs::read(&resp.base.bin).map_err(|e| format!("Failed reading base bin: {e}"))?;

        let cat_bytes = std::fs::read(&resp.catalog).unwrap_or_default();
        let cat: CatalogFile = serde_json::from_slice(&cat_bytes).unwrap_or(CatalogFile {
            custom_body: vec![],
            custom_head: vec![],
            categories: None,
        });
        let parse_f = |s: &str, def: f32| -> f32 { s.trim().parse::<f32>().unwrap_or(def) };
        let mut body_paint_layouts = HashMap::new();
        let mut face_paint_layouts = HashMap::new();
        if let Some(ref cats) = cat.categories {
            for (k, r) in &cats.body_paint_layout {
                if let Ok(id) = k.parse::<i32>() {
                    body_paint_layouts.insert(
                        id,
                        BodyPaintLayout {
                            center_x: parse_f(&r.center_x, 0.345),
                            move_x: parse_f(&r.move_x, 0.085),
                            center_y: parse_f(&r.center_y, -0.365),
                            move_y: parse_f(&r.move_y, 0.105),
                            rot: parse_f(&r.rot, 0.0),
                            center_scale: parse_f(&r.center_scale, -5.5),
                            add_scale: parse_f(&r.add_scale, 4.5),
                        },
                    );
                }
            }
            for (k, r) in &cats.face_paint_layout {
                if let Ok(id) = k.parse::<i32>() {
                    face_paint_layouts.insert(
                        id,
                        FacePaintLayout {
                            pos_x: parse_f(&r.pos_x, 0.5),
                            pos_y: parse_f(&r.pos_y, 0.25),
                            rot: parse_f(&r.rot, 0.5),
                            scale: parse_f(&r.scale, 0.7),
                        },
                    );
                }
            }
        }

        let body_meshes = base_meta
            .body_meshes
            .into_iter()
            .filter_map(|m| load_mesh_from_bin(m, &base_bin))
            .collect();
        let mut head_meshes: Vec<LoadedMesh> = base_meta
            .head_meshes
            .into_iter()
            .filter_map(|m| load_mesh_from_bin(m, &base_bin))
            .collect();
        head_meshes.sort_by_key(|m| match m.meta.name.as_str() {
            "cf_O_face" => 0,
            "cf_O_tooth" | "o_tang" => 1,
            "cf_Ohitomi_L" | "cf_Ohitomi_R" => 2,
            "cf_Ohitomi_L02" | "cf_Ohitomi_R02" => 3,
            "cf_O_eyeline_low" => 4,
            "cf_O_eyeline" => 5,
            "cf_O_mayuge" => 6,
            "cf_O_noseline" => 7,
            _ => 8,
        });

        Ok(Self {
            body_bones: base_meta.bones,
            head_bones: base_meta.head_bones,
            colliders: base_meta.colliders,
            dynamic_bones: base_meta.dynamic_bones,
            body_meshes,
            head_meshes,
            anm_body: base_meta.anm_body,
            anm_head: base_meta.anm_head,
            custom_body: cat.custom_body,
            custom_head: cat.custom_head,
            base_textures: base_meta.textures,
            body_paint_layouts,
            face_paint_layouts,
        })
    }
}

impl RigAssets {
    pub fn load_from_response(resp: &ExtractResponse) -> Result<Self, String> {
        let mut base_cache = None;
        let mut part_cache = HashMap::new();
        Self::load_from_response_cached(resp, &mut base_cache, &mut part_cache)
    }

    pub fn load_from_response_cached(
        resp: &ExtractResponse,
        base_cache: &mut Option<Arc<BaseRigAssets>>,
        part_cache: &mut HashMap<String, Arc<LoadedPart>>,
    ) -> Result<Self, String> {
        let base = if let Some(b) = base_cache {
            Arc::clone(b)
        } else {
            let loaded = Arc::new(BaseRigAssets::load(resp)?);
            *base_cache = Some(Arc::clone(&loaded));
            loaded
        };

        let mut parts: HashMap<String, Arc<LoadedPart>> = HashMap::with_capacity(resp.parts.len());
        // Deduplicate by `cache_k` so duplicate accessory slots sharing the same mesh file only read/parse ONCE!
        let mut unique_to_load: Vec<(String, &crate::backend::PartPaths, Vec<String>)> = Vec::new();
        let mut key_to_idx: HashMap<String, usize> = HashMap::new();
        let mut active_cache_keys: std::collections::HashSet<String> =
            std::collections::HashSet::with_capacity(resp.parts.len());

        for (slot_key, ppaths) in &resp.parts {
            let cache_k = format!("{}|{}", ppaths.meta, ppaths.hide_bot);
            active_cache_keys.insert(cache_k.clone());
            if let Some(cached) = part_cache.get(&cache_k) {
                parts.insert(slot_key.clone(), Arc::clone(cached));
            } else if let Some(&idx) = key_to_idx.get(&cache_k) {
                unique_to_load[idx].2.push(slot_key.clone());
            } else {
                let idx = unique_to_load.len();
                key_to_idx.insert(cache_k.clone(), idx);
                unique_to_load.push((cache_k, ppaths, vec![slot_key.clone()]));
            }
        }

        if !unique_to_load.is_empty() {
            let loaded: Vec<(usize, LoadedPart)> = if unique_to_load.len() == 1 {
                let (_, pp, ref slots) = unique_to_load[0];
                match load_part_from_disk(&slots[0], pp) {
                    Ok(lp) => vec![(0, lp)],
                    Err(e) => {
                        crate::logger::error("rig", e);
                        Vec::new()
                    }
                }
            } else {
                let n_workers = std::thread::available_parallelism()
                    .map(|n| n.get().clamp(2, 12))
                    .unwrap_or(4)
                    .min(unique_to_load.len());
                let next_idx = std::sync::atomic::AtomicUsize::new(0);
                let slice = &unique_to_load;
                std::thread::scope(|s| {
                    let handles: Vec<_> = (0..n_workers)
                        .map(|_| {
                            let next_ref = &next_idx;
                            s.spawn(move || {
                                let mut local = Vec::new();
                                loop {
                                    let i = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                    if i >= slice.len() {
                                        break;
                                    }
                                    let (_, pp, ref slots) = slice[i];
                                    match load_part_from_disk(&slots[0], pp) {
                                        Ok(lp) => local.push((i, lp)),
                                        Err(e) => crate::logger::error("rig", e),
                                    }
                                }
                                local
                            })
                        })
                        .collect();
                    let mut all = Vec::with_capacity(unique_to_load.len());
                    for h in handles {
                        if let Ok(v) = h.join() {
                            all.extend(v);
                        }
                    }
                    all
                })
            };
            if part_cache.len() + loaded.len() > 1024 {
                part_cache.retain(|k, _| active_cache_keys.contains(k));
            }
            for (idx, lp) in loaded {
                let (ref cache_k, _, ref slots) = unique_to_load[idx];
                let arc = Arc::new(lp);
                part_cache.insert(cache_k.clone(), Arc::clone(&arc));
                for sk in slots {
                    parts.insert(sk.clone(), Arc::clone(&arc));
                }
            }
        }

        Ok(Self {
            base,
            parts,
            face_textures: resp.textures.clone(),
        })
    }

    pub fn audit_loaded_character(
        &self,
        card: &KoikatsuCard,
        coord_idx: usize,
        backend_warnings: &[String],
        submeshes: &[RenderSubmesh],
    ) {
        let card_name = card.parameter.full_name();
        let file_name = std::path::Path::new(&card.file_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&card.file_path);
        let coord_name = crate::card::COORDINATE_NAMES
            .get(coord_idx)
            .copied()
            .unwrap_or("Unknown");
        let kcox_n = card
            .kcox_overlays
            .keys()
            .filter(|(ci, _)| *ci == coord_idx)
            .count();
        crate::logger::info(
            "card",
            format!(
                "loaded \"{}\" file={} coord={}({}) parts={} submeshes={} uar={} abm={} me={} kcox={}",
                card_name,
                file_name,
                coord_idx,
                coord_name,
                self.parts.len(),
                submeshes.len(),
                card.uar_info.len(),
                card.abm_bone_data.len(),
                card.me_textures.len(),
                kcox_n,
            ),
        );

        for w in backend_warnings {
            crate::logger::warn("asset", w);
        }

        // Verify referenced textures exist on disk and vertices are finite
        let mut missing_tex_seen = std::collections::HashSet::new();
        for sm in submeshes {
            let mut nan_pos = 0usize;
            let mut nan_norm = 0usize;
            for v in &sm.vertices {
                if !v.position[0].is_finite() || !v.position[1].is_finite() || !v.position[2].is_finite() {
                    nan_pos += 1;
                }
                if !v.normal[0].is_finite() || !v.normal[1].is_finite() || !v.normal[2].is_finite() {
                    nan_norm += 1;
                }
            }
            if nan_pos > 0 || nan_norm > 0 {
                crate::logger::error(
                    "mesh",
                    format!(
                        "\"{}\" non-finite geometry: pos_nan={} norm_nan={}",
                        sm.name, nan_pos, nan_norm
                    ),
                );
            }

            let tex_fields: [(&str, Option<&str>); 10] = [
                ("main", sm.main_tex_path.as_deref()),
                ("mask", sm.mask_tex_path.as_deref()),
                ("detail", sm.detail_tex_path.as_deref()),
                ("alpha_mask", sm.alpha_mask_path.as_deref()),
                ("overlay", sm.overlay_tex_path.as_deref()),
                ("another_ramp", sm.another_ramp_path.as_deref()),
                ("line_mask", sm.line_mask_path.as_deref()),
                ("pat0", sm.pat_tex_paths[0].as_deref()),
                ("pat1", sm.pat_tex_paths[1].as_deref()),
                ("pat2", sm.pat_tex_paths[2].as_deref()),
            ];
            for (slot, path_opt) in tex_fields {
                if let Some(p) = path_opt {
                    if !p.is_empty()
                        && !std::path::Path::new(p).exists()
                        && missing_tex_seen.insert((slot, p.to_string()))
                    {
                        crate::logger::warn(
                            "tex",
                            format!("missing file on disk for \"{}\" ({slot}): {p}", sm.name),
                        );
                    }
                }
            }
        }
    }

    /// Exact `ShapeBodyInfoFemale.DstName` destination bones owned by Koikatsu's body proportion
    /// sliders (`ShapeBodyInfoFemale::Update()` in `LateUpdate`). AnimationClip tracks must not
    /// overwrite these bones, whereas corrective deformation bones (`cf_d_kneeF_*`, `cf_s_kneeB_*`,
    /// `cf_s_elbo_*`, `cf_s_elboback_*`, `cf_s_leg_*`, `cf_d_siri_*`, `cf_d_sirihit_*`, twist
    /// bones `cf_d_arm01..03_*` / `cf_d_forearm02_*` / `cf_d_wrist_*` / `cf_d_thigh01..03_*` /
    /// `cf_d_leg02..03_*`, etc.) are NOT in `DstName` and are driven directly by animations.
    fn is_body_shape_dst_bone(name: &str) -> bool {
        matches!(
            name,
            "cf_n_height"
                | "cf_s_hand_L"
                | "cf_s_hand_R"
                | "cf_s_head"
                | "cf_s_neck"
                | "cf_s_spine01"
                | "cf_s_spine02"
                | "cf_s_spine03"
                | "cf_s_shoulder02_L"
                | "cf_s_shoulder02_R"
                | "cf_s_arm01_L"
                | "cf_s_arm01_R"
                | "cf_s_arm02_L"
                | "cf_s_arm02_R"
                | "cf_s_arm03_L"
                | "cf_s_arm03_R"
                | "cf_s_forearm01_L"
                | "cf_s_forearm01_R"
                | "cf_s_forearm02_L"
                | "cf_s_forearm02_R"
                | "cf_s_wrist_L"
                | "cf_s_wrist_R"
                | "cf_s_waist01"
                | "cf_s_waist02"
                | "cf_s_siri_L"
                | "cf_s_siri_R"
                | "cf_s_thigh01_L"
                | "cf_s_thigh01_R"
                | "cf_s_thigh02_L"
                | "cf_s_thigh02_R"
                | "cf_s_thigh03_L"
                | "cf_s_thigh03_R"
                | "cf_s_leg01_L"
                | "cf_s_leg01_R"
                | "cf_s_leg02_L"
                | "cf_s_leg02_R"
                | "cf_s_leg03_L"
                | "cf_s_leg03_R"
                | "cf_d_kokan"
                | "cf_s_bust00_L"
                | "cf_s_bust00_R"
                | "cf_d_bust01_L"
                | "cf_d_bust01_R"
                | "cf_d_bust02_L"
                | "cf_d_bust02_R"
                | "cf_d_bust03_L"
                | "cf_d_bust03_R"
                | "cf_s_bust01_L"
                | "cf_s_bust01_R"
                | "cf_s_bust02_L"
                | "cf_s_bust02_R"
                | "cf_s_bust03_L"
                | "cf_s_bust03_R"
                | "cf_d_bnip01_L"
                | "cf_d_bnip01_R"
                | "cf_s_bnip01_L"
                | "cf_s_bnip01_R"
                | "cf_s_bnip015_L"
                | "cf_s_bnip015_R"
                | "cf_s_bnip02_L"
                | "cf_s_bnip02_R"
                | "cf_s_bnip025_L"
                | "cf_s_bnip025_R"
                | "cf_s_bnipacc_L"
                | "cf_s_bnipacc_R"
                | "cf_hit_bust02_L"
                | "cf_hit_bust02_R"
                | "cf_hit_siri_L"
                | "cf_hit_siri_R"
                | "cf_hit_waist_L"
                | "cf_hit_berry"
                | "cf_hit_spine02_L"
                | "cf_hit_shoulder_L"
                | "cf_hit_shoulder_R"
                | "cf_hit_arm_L"
                | "cf_hit_arm_R"
                | "cf_hit_spine01"
                | "cf_d_sk_top"
                | "cf_d_sk_00_00"
                | "cf_d_sk_01_00"
                | "cf_d_sk_02_00"
                | "cf_d_sk_03_00"
                | "cf_d_sk_04_00"
                | "cf_d_sk_05_00"
                | "cf_d_sk_06_00"
                | "cf_d_sk_07_00"
        )
    }

    fn is_slider_unlocker_clamped_rot_bone(bone_name: &str) -> bool {
        let lower = bone_name.to_ascii_lowercase();
        lower.starts_with("cf_s_mune")
            || lower.starts_with("cf_s_mouth")
            || lower.starts_with("cf_s_leglow")
            || lower.contains("mayutip")
            || (lower.contains("thigh") && lower.contains("01"))
            || (lower.starts_with("cf_a_bust") && lower.contains("_size"))
    }

    fn sample_anm_key(keys: &[AnmKey], t_norm: f32) -> (Vec3, Vec3, Vec3) {
        Self::sample_anm_key_for_bone("", keys, t_norm)
    }

    fn sample_anm_key_for_bone(bone_name: &str, keys: &[AnmKey], t_norm: f32) -> (Vec3, Vec3, Vec3) {
        if keys.is_empty() {
            return (Vec3::ZERO, Vec3::ZERO, Vec3::ONE);
        }
        if keys.len() == 1 {
            let k = &keys[0];
            return (Vec3::from(k.pos), Vec3::from(k.rot), Vec3::from(k.scale));
        }
        let t = t_norm.clamp(-2.0, 3.0);
        let shortest_delta = |a: f32, b: f32| -> f32 {
            (b - a + 540.0).rem_euclid(360.0) - 180.0
        };
        if t < 0.0 || t > 1.0 {
            // Exact Koikatsu SliderUnlocker (SliderMath::CalculatePosition/Scale/SafeCalculateRotation):
            // extrapolates linearly across the full [keys[0] .. keys[last]] span rather than the first/last step.
            let k_first = &keys[0];
            let k_last = &keys[keys.len() - 1];
            let pos = Vec3::from(k_first.pos) + (Vec3::from(k_last.pos) - Vec3::from(k_first.pos)) * t;
            let scale = (Vec3::from(k_first.scale)
                + (Vec3::from(k_last.scale) - Vec3::from(k_first.scale)) * t)
                .max(Vec3::splat(0.05));
            let rot = if Self::is_slider_unlocker_clamped_rot_bone(bone_name) {
                if t < 0.0 { Vec3::from(k_first.rot) } else { Vec3::from(k_last.rot) }
            } else {
                Vec3::new(
                    k_first.rot[0] + shortest_delta(k_first.rot[0], k_last.rot[0]) * t,
                    k_first.rot[1] + shortest_delta(k_first.rot[1], k_last.rot[1]) * t,
                    k_first.rot[2] + shortest_delta(k_first.rot[2], k_last.rot[2]) * t,
                )
            };
            return (pos, rot, scale);
        }
        let max_idx = (keys.len() - 1) as f32;
        let f = t * max_idx;
        let i0 = (f.floor() as usize).min(keys.len() - 2);
        let i1 = i0 + 1;
        let alpha = f - i0 as f32;
        let k0 = &keys[i0];
        let k1 = &keys[i1];
        let pos = Vec3::from(k0.pos).lerp(Vec3::from(k1.pos), alpha);
        let rot = Vec3::new(
            k0.rot[0] + shortest_delta(k0.rot[0], k1.rot[0]) * alpha,
            k0.rot[1] + shortest_delta(k0.rot[1], k1.rot[1]) * alpha,
            k0.rot[2] + shortest_delta(k0.rot[2], k1.rot[2]) * alpha,
        );
        let scale = Vec3::from(k0.scale).lerp(Vec3::from(k1.scale), alpha).max(Vec3::splat(0.05));
        (pos, rot, scale)
    }

    fn apply_abm_modifiers(
        local_mats: &mut [Mat4],
        bone_idx: &HashMap<&str, usize>,
        abm: &HashMap<String, Vec<crate::card::AbmBoneModifier>>,
        coord_idx: usize,
    ) {
        if abm.is_empty() {
            return;
        }
        for (bname, mods) in abm {
            let Some(&bi) = bone_idx.get(bname.as_str()) else {
                continue;
            };
            let Some(m) = mods.get(coord_idx).or_else(|| mods.first()) else {
                continue;
            };
            let (mut s, mut r, mut p) = decompose_trs_safe(local_mats[bi]);
            p = p * m.length + Vec3::from(m.pos);
            if m.rot[0].abs() > 1e-4 || m.rot[1].abs() > 1e-4 || m.rot[2].abs() > 1e-4 {
                r = (r * Self::unity_euler_to_quat(Vec3::from(m.rot))).normalize();
            }
            s *= Vec3::from(m.scale);
            local_mats[bi] = Mat4::from_scale_rotation_translation(s, r, p);
        }
    }

    fn unity_euler_to_quat(deg: Vec3) -> Quat {
        // Unity Quaternion.Euler(x, y, z) applies Z, then X, then Y
        Quat::from_euler(
            glam::EulerRot::YXZ,
            deg.y.to_radians(),
            deg.x.to_radians(),
            deg.z.to_radians(),
        )
    }

    fn compute_bone_world_map(
        &self,
        card: &KoikatsuCard,
        coord_idx: usize,
        pose: &PoseParams,
        bust: &EffectiveBustState,
        breast_rot: ([Vec3; 2], [Vec3; 2]),
        disable_nip: bool,
    ) -> HashMap<String, Mat4> {
        // 1. Build local transforms for body skeleton
        let mut local_mats: Vec<Mat4> = self
            .base
            .body_bones
            .iter()
            .map(|b| {
                let p = Vec3::from(b.pos);
                let r = Quat::from_xyzw(b.rot[0], b.rot[1], b.rot[2], b.rot[3]).normalize();
                let s = Vec3::from(b.scale);
                Mat4::from_scale_rotation_translation(s, r, p)
            })
            .collect();

        let body_idx: HashMap<&str, usize> = self
            .base
            .body_bones
            .iter()
            .enumerate()
            .map(|(i, b)| (b.name.as_str(), i))
            .collect();

        // Apply cf_custombody shape sliders onto body bones (mapping cf_a_* anims -> cf_s_*/cf_d_*/cf_n_height)
        fn map_body_targets(cf_a: &str) -> &'static [&'static str] {
            match cf_a {
                "cf_a_height" => &["cf_n_height"],
                "cf_a_head" => &["cf_s_head"],
                "cf_a_neck" => &["cf_s_neck"],
                "cf_a_shoulder" => &["cf_d_shoulder02_L", "cf_d_shoulder02_R"],
                "cf_a_arm_L_aid03" => &["cf_s_arm01_L"],
                "cf_a_arm_R_aid03" => &["cf_s_arm01_R"],
                "cf_a_arm02" => &["cf_s_arm02_L", "cf_s_arm02_R"],
                "cf_a_arm03_blend01" => &["cf_s_arm03_L", "cf_s_arm03_R"],
                "cf_a_arm03_blend02" => &["cf_d_arm03_L", "cf_d_arm03_R"],
                "cf_a_farm01" => &["cf_s_forearm01_L", "cf_s_forearm01_R"],
                "cf_a_farm02_blend01" | "cf_a_farm03" => &["cf_s_forearm02_L", "cf_s_forearm02_R"],
                "cf_a_spine01" => &["cf_s_spine01"],
                "cf_a_spine02" => &["cf_s_spine02"],
                "cf_a_spine03" => &["cf_s_spine03"],
                "cf_a_waist01" => &["cf_s_waist01"],
                "cf_a_waist02" => &["cf_s_waist02"],
                "cf_a_siri" => &["cf_s_siri_L", "cf_s_siri_R"],
                "cf_a_thigh01_L" => &["cf_s_thigh01_L"],
                "cf_a_thigh01_R" => &["cf_s_thigh01_R"],
                "cf_a_thigh02_L_blend01" => &["cf_s_thigh02_L"],
                "cf_a_thigh02_R_blend01" => &["cf_s_thigh02_R"],
                "cf_a_thigh03_L" => &["cf_s_thigh03_L"],
                "cf_a_thigh03_R" => &["cf_s_thigh03_R"],
                "cf_a_leg01_L" => &["cf_s_leg01_L"],
                "cf_a_leg01_R" => &["cf_s_leg01_R"],
                "cf_a_leg02_L" => &["cf_s_leg02_L"],
                "cf_a_leg02_R" => &["cf_s_leg02_R"],
                "cf_a_leg03" => &["cf_s_leg03_L", "cf_s_leg03_R"],
                "cf_a_sk_top" => &["cf_d_sk_top"],
                "cf_a_sk_00_00" => &["cf_d_sk_00_00"],
                "cf_a_sk_01_00" => &["cf_d_sk_01_00"],
                "cf_a_sk_02_00" => &["cf_d_sk_02_00"],
                "cf_a_sk_03_00" => &["cf_d_sk_03_00"],
                "cf_a_sk_04_00" => &["cf_d_sk_04_00"],
                "cf_a_sk_05_00" => &["cf_d_sk_05_00"],
                "cf_a_sk_06_00" => &["cf_d_sk_06_00"],
                "cf_a_sk_07_00" => &["cf_d_sk_07_00"],
                "cf_a_sk_00_01" => &["cf_j_sk_00_00"],
                "cf_a_sk_01_01" => &["cf_j_sk_01_00"],
                "cf_a_sk_02_01" => &["cf_j_sk_02_00"],
                "cf_a_sk_03_01" => &["cf_j_sk_03_00"],
                "cf_a_sk_04_01" => &["cf_j_sk_04_00"],
                "cf_a_sk_05_01" => &["cf_j_sk_05_00"],
                "cf_a_sk_06_01" => &["cf_j_sk_06_00"],
                "cf_a_sk_07_01" => &["cf_j_sk_07_00"],
                _ => &[],
            }
        }

        let mut src_vals: HashMap<&str, (Vec3, Vec3, Vec3)> = HashMap::new();
        let mut bone_axes: HashMap<&str, (Vec3, Vec3, Vec3, [bool; 9])> = HashMap::new();
        for row in &self.base.custom_body {
            let mut val = match row.category {
                4 => bust.sliders.size,
                5 => bust.sliders.vertical_position,
                6 => bust.sliders.horizontal_angle,
                7 => bust.sliders.horizontal_position,
                8 => bust.sliders.vertical_angle,
                9 => bust.sliders.depth,
                10 => bust.sliders.roundness,
                11 => bust.sliders.areola_depth,
                12 => bust.sliders.nipple_width,
                13 => bust.sliders.nipple_depth,
                c => card.custom.body.shape_value_body.get(c).copied().unwrap_or(0.5),
            };
            if disable_nip {
                match row.category {
                    11 => val = val.min(0.15),
                    12 => val = 0.0,
                    13 => val = 0.0,
                    _ => {}
                }
            }
            if let Some(keys) = self.base.anm_body.get(&row.bone) {
                let (kp, kr, ks) = Self::sample_anm_key(keys, val);
                let se = src_vals
                    .entry(row.bone.as_str())
                    .or_insert((Vec3::ZERO, Vec3::ZERO, Vec3::ONE));
                if row.tx { se.0.x = kp.x; }
                if row.ty { se.0.y = kp.y; }
                if row.tz { se.0.z = kp.z; }
                if row.rx { se.1.x = kr.x; }
                if row.ry { se.1.y = kr.y; }
                if row.rz { se.1.z = kr.z; }
                if row.sx { se.2.x = ks.x; }
                if row.sy { se.2.y = ks.y; }
                if row.sz { se.2.z = ks.z; }

                for &target in map_body_targets(row.bone.as_str()) {
                    let entry = bone_axes
                        .entry(target)
                        .or_insert((Vec3::ZERO, Vec3::ZERO, Vec3::ONE, [false; 9]));
                    if row.tx { entry.0.x = kp.x; entry.3[0] = true; }
                    if row.ty { entry.0.y = kp.y; entry.3[1] = true; }
                    if row.tz { entry.0.z = kp.z; entry.3[2] = true; }
                    if row.rx { entry.1.x = kr.x; entry.3[3] = true; }
                    if row.ry { entry.1.y = kr.y; entry.3[4] = true; }
                    if row.rz { entry.1.z = kr.z; entry.3[5] = true; }
                    if row.sx { entry.2.x = ks.x; entry.3[6] = true; }
                    if row.sy { entry.2.y = ks.y; entry.3[7] = true; }
                    if row.sz { entry.2.z = ks.z; entry.3[8] = true; }
                }
            }
        }
        for (bname, (ap, ar, ascl, flags)) in bone_axes {
            if let Some(&bi) = body_idx.get(bname) {
                let b = &self.base.body_bones[bi];
                let mut p = Vec3::from(b.pos);
                let mut s = Vec3::from(b.scale);
                let mut q = Quat::from_xyzw(b.rot[0], b.rot[1], b.rot[2], b.rot[3]).normalize();
                if flags[0] { p.x = ap.x; }
                if flags[1] { p.y = ap.y; }
                if flags[2] { p.z = ap.z; }
                if flags[3] || flags[4] || flags[5] {
                    let (ry, rx, rz) = q.to_euler(glam::EulerRot::YXZ);
                    let mut e = Vec3::new(rx.to_degrees(), ry.to_degrees(), rz.to_degrees());
                    if flags[3] { e.x = ar.x; }
                    if flags[4] { e.y = ar.y; }
                    if flags[5] { e.z = ar.z; }
                    q = Self::unity_euler_to_quat(e);
                }
                if flags[6] { s.x = ascl.x; }
                if flags[7] { s.y = ascl.y; }
                if flags[8] { s.z = ascl.z; }
                local_mats[bi] = Mat4::from_scale_rotation_translation(s, q, p);
            }
        }

        // Apply additive skirt butt offset (`cf_a_sk_siri`) onto back skirt anchors without clobbering waist offsets
        if let Some(&(siri_p, siri_r, _)) = src_vals.get("cf_a_sk_siri") {
            let def_siri_p = self
                .base
                .anm_body
                .get("cf_a_sk_siri")
                .map(|k| Self::sample_anm_key(k, 0.5).0)
                .unwrap_or(Vec3::ZERO);
            let def_siri_r = self
                .base
                .anm_body
                .get("cf_a_sk_siri")
                .map(|k| Self::sample_anm_key(k, 0.5).1)
                .unwrap_or(Vec3::ZERO);
            let dp = siri_p - def_siri_p;
            let wrap180 = |a: f32| (a + 180.0).rem_euclid(360.0) - 180.0;
            let dr = Vec3::new(
                wrap180(siri_r.x - def_siri_r.x),
                wrap180(siri_r.y - def_siri_r.y),
                wrap180(siri_r.z - def_siri_r.z),
            );
            for (bname, w) in [("cf_d_sk_04_00", 1.0f32), ("cf_d_sk_03_00", 0.75), ("cf_d_sk_05_00", 0.75)] {
                if let Some(&bi) = body_idx.get(bname) {
                    let (s, r, p) = decompose_trs_safe(local_mats[bi]);
                    let dq = Self::unity_euler_to_quat(dr * w);
                    local_mats[bi] = Mat4::from_scale_rotation_translation(s, (r * dq).normalize(), p + dp * w);
                }
            }
        }

        // Exact ShapeBodyInfoFemale::Update bust & bnip bone formulas
        if !src_vals.is_empty() {
            let sv = |k: &str| -> (Vec3, Vec3, Vec3) {
                src_vals.get(k).copied().unwrap_or((Vec3::ZERO, Vec3::ZERO, Vec3::ONE))
            };
            let set_b = |local_mats: &mut [Mat4], name: &str, p: Option<Vec3>, rot: Option<Vec3>, s: Option<Vec3>| {
                if let Some(&bi) = body_idx.get(name) {
                    let b = &self.base.body_bones[bi];
                    let pos = p.unwrap_or_else(|| Vec3::from(b.pos));
                    let q = rot
                        .map(Self::unity_euler_to_quat)
                        .unwrap_or_else(|| Quat::from_xyzw(b.rot[0], b.rot[1], b.rot[2], b.rot[3]).normalize());
                    let scl = s.unwrap_or_else(|| Vec3::from(b.scale));
                    local_mats[bi] = Mat4::from_scale_rotation_translation(scl, q, pos);
                }
            };

            let bust_ty = sv("cf_a_bust_ty");
            let bust_aid03 = sv("cf_a_bust00_aid03_sz");
            let bust_aid02 = sv("cf_a_bust00_aid02_sz");
            let bust_l_ry = sv("cf_a_bust_L_ry");
            let bust_r_ry = sv("cf_a_bust_R_ry");
            let bust_l_tx = sv("cf_a_bust_L_tx");
            let bust_r_tx = sv("cf_a_bust_R_tx");
            let bust_rx = sv("cf_a_bust_rx");
            let bust_tz = sv("cf_a_bust_tz");
            let bust01_sz = sv("cf_a_bust01_size");
            let bust02_sz = sv("cf_a_bust02_size");
            let bust03_sz = sv("cf_a_bust03_size");
            let bust01_s1 = sv("cf_a_bust01_shape1");
            let bust02_s1 = sv("cf_a_bust02_shape1");
            let bust03_s1 = sv("cf_a_bust03_shape1");
            let bnip01 = sv("cf_a_bnip01");
            let bnip01_sz = sv("cf_a_bnip01_size");
            let d_bnip01_sz = sv("cf_a_d_bnip01_size");
            let bnip015_sz = sv("cf_a_bnip015_size");
            let bnip02 = sv("cf_a_bnip02");
            let bnip02_sz = sv("cf_a_bnip02_size");
            let bnipacc_stand = sv("cf_a_bnipacc_stand");
            let bnipacc_sz = sv("cf_a_bnipacc_size");

            for &(side, sign, ry, tx) in &[("L", 1.0f32, bust_l_ry, bust_l_tx), ("R", -1.0f32, bust_r_ry, bust_r_tx)] {
                let s_b00 = format!("cf_s_bust00_{side}");
                let d_b01 = format!("cf_d_bust01_{side}");
                let d_b02 = format!("cf_d_bust02_{side}");
                let d_b03 = format!("cf_d_bust03_{side}");
                let s_b01 = format!("cf_s_bust01_{side}");
                let s_b02 = format!("cf_s_bust02_{side}");
                let s_b03 = format!("cf_s_bust03_{side}");
                let d_bn01 = format!("cf_d_bnip01_{side}");
                let s_bn01 = format!("cf_s_bnip01_{side}");
                let s_bn025 = format!("cf_s_bnip025_{side}");
                let s_bn015 = format!("cf_s_bnip015_{side}");
                let s_bn02 = format!("cf_s_bnip02_{side}");
                let s_bnacc = format!("cf_s_bnipacc_{side}");

                let b00_z = bust_aid03.0.z + bust_aid02.0.z + bust_l_ry.0.z + bust_ty.0.z + bust_rx.0.z;
                set_b(&mut local_mats, &s_b00, Some(Vec3::new(0.0, bust_ty.0.y, b00_z)), Some(Vec3::new(bust_rx.1.x, 0.0, 0.0)), None);

                let d_b01_ry = if sign > 0.0 { ry.1.y + bust01_sz.1.y } else { ry.1.y - bust01_sz.1.y };
                set_b(&mut local_mats, &d_b01, Some(Vec3::new(tx.0.x, bust01_sz.0.y, bust01_sz.0.z)), Some(Vec3::new(bust01_sz.1.x, d_b01_ry, 0.0)), Some(bust01_sz.2));

                let d2_x = body_idx.get(d_b02.as_str()).map(|&bi| self.base.body_bones[bi].pos[0]).unwrap_or(0.0);
                set_b(&mut local_mats, &d_b02, Some(Vec3::new(d2_x, bust02_sz.0.y, bust02_sz.0.z + bust_tz.0.z)), Some(Vec3::new(bust02_sz.1.x, 0.0, 0.0)), Some(bust02_sz.2));

                let d3_x = body_idx.get(d_b03.as_str()).map(|&bi| self.base.body_bones[bi].pos[0]).unwrap_or(0.0);
                set_b(&mut local_mats, &d_b03, Some(Vec3::new(d3_x, bust03_sz.0.y, bust03_sz.0.z + bust_tz.0.z * 0.5)), Some(Vec3::new(bust03_sz.1.x, 0.0, 0.0)), Some(bust03_sz.2));

                set_b(&mut local_mats, &s_b01, Some(Vec3::new(bust01_s1.0.x * sign, bust01_s1.0.y, bust01_s1.0.z)), Some(Vec3::new(bust01_s1.1.x, bust01_s1.1.y * sign, 0.0)), Some(Vec3::new(bust01_s1.2.x, bust01_s1.2.y, bust_tz.2.z)));
                set_b(&mut local_mats, &s_b02, Some(Vec3::new(bust02_s1.0.x * sign, bust02_s1.0.y, bust02_s1.0.z)), Some(Vec3::new(bust02_s1.1.x, bust02_s1.1.y * sign, 0.0)), Some(Vec3::new(bust02_s1.2.x * bust_tz.2.x, bust02_s1.2.y * bust_tz.2.y, bust02_s1.2.z)));
                set_b(&mut local_mats, &s_b03, Some(Vec3::new(0.0, bust03_s1.0.y, bust03_s1.0.z)), Some(Vec3::new(bust03_s1.1.x, 0.0, 0.0)), Some(Vec3::new(bust03_s1.2.x * bust_tz.2.x, bust03_s1.2.y * bust_tz.2.y, 1.0)));

                set_b(&mut local_mats, &d_bn01, Some(Vec3::new(0.0, 0.0, bnip01.0.z + bnip01_sz.0.z)), None, Some(Vec3::new(d_bnip01_sz.2.x, d_bnip01_sz.2.x, d_bnip01_sz.2.z)));
                set_b(&mut local_mats, &s_bn01, Some(Vec3::new(0.0, 0.0, -(bnip01.0.z - 0.01) * 1.2)), None, Some(bnip01.2 * bnip01_sz.2));
                set_b(&mut local_mats, &s_bn025, None, None, Some(Vec3::new(1.2 * bnip02_sz.2.x / bnip01.2.x.max(0.05), 1.2 * bnip02_sz.2.y / bnip01.2.y.max(0.05), 1.0 / bnip01.2.z.max(0.05))));

                let bn015_sx = 0.1 + bnip015_sz.2.y * bnip015_sz.2.x;
                let bn015_scl_z = 0.1 + bnip015_sz.2.z * bnip015_sz.2.x;
                set_b(&mut local_mats, &s_bn015, Some(Vec3::new(0.0, 0.0, 0.0025 + bnip015_sz.0.z - (bnip01.0.z - 0.01))), None, Some(Vec3::new(bn015_sx, bn015_sx, bn015_scl_z)));
                set_b(&mut local_mats, &s_bn02, Some(Vec3::new(0.0, 0.0, 0.004 + bnip02.0.z + bnip01.0.x + bnip02_sz.0.z)), None, Some(bnip02.2 * bnip02_sz.2));

                let acc_scl = bnipacc_stand.2 / bnip02.2.max(Vec3::splat(0.05)) / bnip02_sz.2.max(Vec3::splat(0.05)) * bnipacc_sz.2;
                set_b(&mut local_mats, &s_bnacc, Some(Vec3::new(0.0, 0.0, bnipacc_stand.0.z)), None, Some(acc_scl));
            }
        }

        // Apply pose rotations + subtle breathing
        let breath = if pose.animate {
            (pose.time * 2.1).sin() * 0.015
        } else {
            0.0
        };
        let apply_rot = |mats: &mut [Mat4], name: &str, euler_deg: Vec3| {
            if let Some(&bi) = body_idx.get(name) {
                let (s, r, p) = decompose_trs_safe(mats[bi]);
                let delta = Self::unity_euler_to_quat(euler_deg);
                mats[bi] = Mat4::from_scale_rotation_translation(s, r * delta, p);
            }
        };

        let recompute_world = |bones: &[BoneDef], locals: &[Mat4], world: &mut [Mat4]| {
            for (i, b) in bones.iter().enumerate() {
                world[i] = if b.parent >= 0 && (b.parent as usize) < i {
                    world[b.parent as usize] * locals[i]
                } else {
                    locals[i]
                };
            }
        };

        let mut head_fk_rot_overrides: HashMap<String, Quat> = HashMap::new();
        let mut head_anim_rot_overrides: HashMap<String, Quat> = HashMap::new();

        // Apply custom Koikatsu AnimationClip OR built-in procedural pose.
        // In Koikatsu, `Animator` evaluates the AnimationClip onto ALL animated bones (including
        // corrective joint bones like `cf_d_kneeF_*`, `cf_s_kneeB_*`, `cf_s_elbo_*`, `cf_s_elboback_*`,
        // `cf_s_leg_*`, `cf_d_siri_*`, `cf_d_sirihit_*`, `cf_d_arm01..03_*`, `cf_d_forearm02_*`,
        // `cf_d_wrist_*`, `cf_d_hand_*`, `cf_d_thigh01..03_*`, `cf_d_leg02..03_*`, `cf_d_shoulder02_*`,
        // `cf_d_bust00`), while `ShapeBodyInfoFemale::Update()` overwrites only its 86 `DstName`
        // body-proportion slider bones in LateUpdate.
        if let Some(anim) = &pose.custom_anim {
            let samples = anim.sample_all(pose.custom_anim_time, pose.custom_anim_loop);
            for (bname, pos_opt, rot_opt, scl_opt) in samples {
                let is_shape_dst = Self::is_body_shape_dst_bone(bname);
                if let Some(&bi) = body_idx.get(bname) {
                    if !is_shape_dst {
                        let (mut s, mut r, mut p) = decompose_trs_safe(local_mats[bi]);
                        if let Some(q) = rot_opt {
                            r = q;
                        }
                        if let Some(ap) = pos_opt {
                            let rest_p = Vec3::from(self.base.body_bones[bi].pos);
                            p += ap - rest_p;
                        }
                        if let Some(ascl) = scl_opt {
                            let rest_s = Vec3::from(self.base.body_bones[bi].scale);
                            let ratio = Vec3::new(
                                if rest_s.x.abs() > 1e-5 { ascl.x / rest_s.x } else { ascl.x },
                                if rest_s.y.abs() > 1e-5 { ascl.y / rest_s.y } else { ascl.y },
                                if rest_s.z.abs() > 1e-5 { ascl.z / rest_s.z } else { ascl.z },
                            );
                            if ratio.is_finite()
                                && ratio.x.abs() > 0.05
                                && ratio.y.abs() > 0.05
                                && ratio.z.abs() > 0.05
                            {
                                s *= ratio;
                            }
                        }
                        local_mats[bi] = Mat4::from_scale_rotation_translation(s, r, p);
                    }
                } else if let Some(q) = rot_opt {
                    if !bname.starts_with("cf_J_Face")
                        && !bname.starts_with("cf_J_Eye")
                        && !bname.starts_with("cf_J_Mayu")
                        && !bname.starts_with("cf_J_Mouth")
                    {
                        head_anim_rot_overrides.insert(bname.to_string(), q);
                    }
                }
            }
        } else {
            // Relaxed natural A-pose -> Koikatsu standing pose (arms down from T-pose!)
            // Left arm extends along -X, Right arm extends along +X.
            match pose.pose_idx {
                4 => {
                    // T-Pose
                }
                2 => {
                    // Hands on hips (wrist palms flat against waist, elbows back & out)
                    apply_rot(&mut local_mats, "cf_j_shoulder_L", Vec3::new(0.0, 0.0, 6.0));
                    apply_rot(&mut local_mats, "cf_j_shoulder_R", Vec3::new(0.0, 0.0, -6.0));
                    apply_rot(&mut local_mats, "cf_j_arm00_L", Vec3::new(10.0, -25.0, 25.0));
                    apply_rot(&mut local_mats, "cf_j_arm00_R", Vec3::new(10.0, 25.0, -25.0));
                    apply_rot(&mut local_mats, "cf_j_forearm01_L", Vec3::new(0.0, 140.0, 50.0));
                    apply_rot(&mut local_mats, "cf_j_forearm01_R", Vec3::new(0.0, -140.0, -50.0));
                    apply_rot(&mut local_mats, "cf_j_hand_L", Vec3::new(-30.0, -90.0, 60.0));
                    apply_rot(&mut local_mats, "cf_j_hand_R", Vec3::new(-30.0, 90.0, -60.0));
                }
                3 => {
                    // Cute tilt
                    apply_rot(&mut local_mats, "cf_j_spine01", Vec3::new(0.0, 4.0, -3.0 + breath * 40.0));
                    apply_rot(&mut local_mats, "cf_j_spine02", Vec3::new(0.0, 5.0, 4.0));
                    apply_rot(&mut local_mats, "cf_j_neck", Vec3::new(2.0, -6.0, 6.0));
                    apply_rot(&mut local_mats, "cf_j_arm00_L", Vec3::new(4.0, 4.0, 68.0));
                    apply_rot(&mut local_mats, "cf_j_arm00_R", Vec3::new(6.0, -20.0, -62.0));
                    apply_rot(&mut local_mats, "cf_j_forearm01_L", Vec3::new(0.0, 22.0, 0.0));
                    apply_rot(&mut local_mats, "cf_j_forearm01_R", Vec3::new(0.0, -40.0, 0.0));
                }
                _ => {
                    // Standard / Idle standing pose
                    apply_rot(&mut local_mats, "cf_j_spine02", Vec3::new(breath * 40.0, 0.0, 0.0));
                    apply_rot(&mut local_mats, "cf_j_shoulder_L", Vec3::new(0.0, 0.0, 6.0));
                    apply_rot(&mut local_mats, "cf_j_shoulder_R", Vec3::new(0.0, 0.0, -6.0));
                    apply_rot(&mut local_mats, "cf_j_arm00_L", Vec3::new(3.0, 4.0, 70.0));
                    apply_rot(&mut local_mats, "cf_j_arm00_R", Vec3::new(3.0, -4.0, -70.0));
                    apply_rot(&mut local_mats, "cf_j_forearm01_L", Vec3::new(0.0, 14.0, 0.0));
                    apply_rot(&mut local_mats, "cf_j_forearm01_R", Vec3::new(0.0, -14.0, 0.0));
                }
            }
        }

        // Apply Studio `.dat` FK rotations (when enabled) on top of base pose/animation
        if let (Some(sp), Some(sbmap)) = (&pose.studio_pose, &pose.studio_bones) {
            if sp.enable_fk {
                for (&bone_id, ca) in &sp.fk_entries {
                    let Some(sb) = sbmap.get(&bone_id) else {
                        continue;
                    };
                    if !sp.is_fk_group_active(sb.group) {
                        continue;
                    }
                    let q = Self::unity_euler_to_quat(Vec3::from(ca.rot_deg));
                    if let Some(&bi) = body_idx.get(sb.bone.as_str()) {
                        let (s, _r, mut p) = decompose_trs_safe(local_mats[bi]);
                        if sb.bone == "cf_j_hips" {
                            p += Vec3::from(ca.pos);
                        }
                        local_mats[bi] = Mat4::from_scale_rotation_translation(s, q, p);
                    } else {
                        head_fk_rot_overrides.insert(sb.bone.clone(), q);
                    }
                }
            }
        }
        if pose.head_pitch.abs() > 1e-4 || pose.head_yaw.abs() > 1e-4 {
            apply_rot(&mut local_mats, "cf_j_head", Vec3::new(pose.head_pitch, pose.head_yaw, 0.0));
        }

        // Apply real-time breast spring bounce + lag to cf_j_bust01..02_L/R
        apply_rot(&mut local_mats, "cf_j_bust01_L", breast_rot.0[0]);
        apply_rot(&mut local_mats, "cf_j_bust01_R", breast_rot.0[1]);
        apply_rot(&mut local_mats, "cf_j_bust02_L", breast_rot.1[0]);
        apply_rot(&mut local_mats, "cf_j_bust02_R", breast_rot.1[1]);

        // Apply KKABMX bone modifiers onto body skeleton before world matrix pass
        Self::apply_abm_modifiers(&mut local_mats, &body_idx, &card.abm_bone_data, coord_idx);

        // 2. Compute body world matrices
        let mut body_world = vec![Mat4::IDENTITY; self.base.body_bones.len()];
        recompute_world(&self.base.body_bones, &local_mats, &mut body_world);

        // Apply Studio `.dat` IK (Pelvis + 2-Bone analytic limb IK with elbow/knee poles & hand/foot rot)
        if let Some(sp) = &pose.studio_pose {
            if sp.enable_ik {
                if sp.active_ik[0] {
                    if let (Some(ik0), Some(&hips_i)) = (sp.ik_entries.get(&0), body_idx.get("cf_j_hips")) {
                        let par_w = {
                            let par = self.base.body_bones[hips_i].parent;
                            if par >= 0 && (par as usize) < body_world.len() {
                                body_world[par as usize]
                            } else {
                                Mat4::IDENTITY
                            }
                        };
                        let (par_s, par_r, _par_p) = decompose_trs_safe(par_w);
                        let (loc_s, _loc_r, _loc_p) = decompose_trs_safe(local_mats[hips_i]);
                        let tgt_pos_world = Vec3::from(ik0.pos);
                        let tgt_rot_world = Self::unity_euler_to_quat(Vec3::from(ik0.rot_deg));
                        let inv_par_s = Vec3::new(
                            if par_s.x.abs() > 1e-5 { 1.0 / par_s.x } else { 1.0 },
                            if par_s.y.abs() > 1e-5 { 1.0 / par_s.y } else { 1.0 },
                            if par_s.z.abs() > 1e-5 { 1.0 / par_s.z } else { 1.0 },
                        );
                        let local_p = par_r.inverse() * ((tgt_pos_world - par_w.col(3).truncate()) * inv_par_s);
                        let local_r = par_r.inverse() * tgt_rot_world;
                        local_mats[hips_i] = Mat4::from_scale_rotation_translation(loc_s, local_r, local_p);
                        recompute_world(&self.base.body_bones, &local_mats, &mut body_world);
                    }
                }

                let solve_limb = |
                    local_mats: &mut [Mat4],
                    body_world: &mut [Mat4],
                    u_name: &str,
                    m_name: &str,
                    e_name: &str,
                    pole_id: i32,
                    end_id: i32,
                | {
                    let (Some(&ui), Some(&mi), Some(&ei)) = (
                        body_idx.get(u_name),
                        body_idx.get(m_name),
                        body_idx.get(e_name),
                    ) else {
                        return;
                    };
                    let (Some(ik_pole), Some(ik_end)) = (sp.ik_entries.get(&pole_id), sp.ik_entries.get(&end_id)) else {
                        return;
                    };
                    let pu = body_world[ui].col(3).truncate();
                    let pm = body_world[mi].col(3).truncate();
                    let pe = body_world[ei].col(3).truncate();
                    let l1 = (pm - pu).length().max(1e-4);
                    let l2 = (pe - pm).length().max(1e-4);
                    let tgt = Vec3::from(ik_end.pos);
                    let pole = Vec3::from(ik_pole.pos);
                    let to_t = tgt - pu;
                    let d = to_t.length().clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4);
                    let dir_ut = to_t.normalize_or_zero();
                    if dir_ut.length_squared() < 1e-6 {
                        return;
                    }
                    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
                    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();
                    let mut bend = (pole - pu) - dir_ut * (pole - pu).dot(dir_ut);
                    if bend.length_squared() < 1e-6 {
                        bend = (pm - pu) - dir_ut * (pm - pu).dot(dir_ut);
                    }
                    if bend.length_squared() < 1e-6 {
                        bend = dir_ut.any_orthogonal_vector();
                    }
                    let bend_n = bend.normalize();
                    let mid_tgt = pu + dir_ut * (l1 * cos_a) + bend_n * (l1 * sin_a);

                    // Step 1: orient upper bone (swing + align bend plane toward pole)
                    let cur_dir1 = (pm - pu).normalize_or_zero();
                    let tgt_dir1 = (mid_tgt - pu).normalize_or_zero();
                    if cur_dir1.length_squared() > 1e-6 && tgt_dir1.length_squared() > 1e-6 {
                        let q_swing = Quat::from_rotation_arc(cur_dir1, tgt_dir1);
                        let (_, q_u_w, _) = decompose_trs_safe(body_world[ui]);
                        let mut q_u_new = (q_swing * q_u_w).normalize();
                        // Align elbow/knee pole twist
                        let pe_after_swing = pu + (q_swing * (pe - pu));
                        let cur_n = (pe_after_swing - pu).cross(mid_tgt - pu);
                        let tgt_n = (tgt - pu).cross(mid_tgt - pu);
                        if cur_n.length_squared() > 1e-8 && tgt_n.length_squared() > 1e-8 {
                            let q_twist = Quat::from_rotation_arc(cur_n.normalize(), tgt_n.normalize());
                            q_u_new = (q_twist * q_u_new).normalize();
                        }
                        let par_u = self.base.body_bones[ui].parent;
                        let par_u_r = if par_u >= 0 { decompose_trs_safe(body_world[par_u as usize]).1 } else { Quat::IDENTITY };
                        let (loc_s, _, loc_p) = decompose_trs_safe(local_mats[ui]);
                        local_mats[ui] = Mat4::from_scale_rotation_translation(loc_s, par_u_r.inverse() * q_u_new, loc_p);
                        recompute_world(&self.base.body_bones, local_mats, body_world);
                    }

                    // Step 2: orient mid bone (elbow / knee) toward end target
                    let pm2 = body_world[mi].col(3).truncate();
                    let pe2 = body_world[ei].col(3).truncate();
                    let cur_dir2 = (pe2 - pm2).normalize_or_zero();
                    let tgt_dir2 = (tgt - pm2).normalize_or_zero();
                    if cur_dir2.length_squared() > 1e-6 && tgt_dir2.length_squared() > 1e-6 {
                        let q_swing2 = Quat::from_rotation_arc(cur_dir2, tgt_dir2);
                        let (_, q_m_w, _) = decompose_trs_safe(body_world[mi]);
                        let q_m_new = (q_swing2 * q_m_w).normalize();
                        let par_m = self.base.body_bones[mi].parent;
                        let par_m_r = if par_m >= 0 { decompose_trs_safe(body_world[par_m as usize]).1 } else { Quat::IDENTITY };
                        let (loc_s, _, loc_p) = decompose_trs_safe(local_mats[mi]);
                        local_mats[mi] = Mat4::from_scale_rotation_translation(loc_s, par_m_r.inverse() * q_m_new, loc_p);
                        recompute_world(&self.base.body_bones, local_mats, body_world);
                    }

                    // Step 3: orient end effector (hand / ankle)
                    let q_end_w = Self::unity_euler_to_quat(Vec3::from(ik_end.rot_deg));
                    let par_e = self.base.body_bones[ei].parent;
                    let par_e_r = if par_e >= 0 { decompose_trs_safe(body_world[par_e as usize]).1 } else { Quat::IDENTITY };
                    let (loc_s, _, loc_p) = decompose_trs_safe(local_mats[ei]);
                    local_mats[ei] = Mat4::from_scale_rotation_translation(loc_s, par_e_r.inverse() * q_end_w, loc_p);
                    recompute_world(&self.base.body_bones, local_mats, body_world);
                };

                if sp.active_ik[1] {
                    solve_limb(&mut local_mats, &mut body_world, "cf_j_arm00_L", "cf_j_forearm01_L", "cf_j_hand_L", 2, 3);
                }
                if sp.active_ik[2] {
                    solve_limb(&mut local_mats, &mut body_world, "cf_j_arm00_R", "cf_j_forearm01_R", "cf_j_hand_R", 5, 6);
                }
                if sp.active_ik[3] {
                    solve_limb(&mut local_mats, &mut body_world, "cf_j_thigh00_L", "cf_j_leg01_L", "cf_j_leg03_L", 8, 9);
                }
                if sp.active_ik[4] {
                    solve_limb(&mut local_mats, &mut body_world, "cf_j_thigh00_R", "cf_j_leg01_R", "cf_j_leg03_R", 11, 12);
                }
            }
        }

        let mut world_map: HashMap<String, Mat4> = HashMap::with_capacity(self.base.body_bones.len() + self.base.head_bones.len());
        for (i, b) in self.base.body_bones.iter().enumerate() {
            world_map.insert(b.name.clone(), body_world[i]);
        }

        // 3. Compute head skeleton attached to `cf_s_head` (or `cf_j_head`)
        let head_attach = world_map
            .get("cf_s_head")
            .or_else(|| world_map.get("cf_j_head"))
            .copied()
            .unwrap_or(Mat4::IDENTITY);

        let head_bones = self
            .parts
            .get("head")
            .filter(|p| !p.bones.is_empty())
            .map(|p| p.bones.as_slice())
            .unwrap_or(&self.base.head_bones);

        let mut head_local: Vec<Mat4> = head_bones
            .iter()
            .map(|b| {
                let p = Vec3::from(b.pos);
                let r = Quat::from_xyzw(b.rot[0], b.rot[1], b.rot[2], b.rot[3]).normalize();
                let s = Vec3::from(b.scale);
                Mat4::from_scale_rotation_translation(s, r, p)
            })
            .collect();

        let head_idx: HashMap<&str, usize> = head_bones
            .iter()
            .enumerate()
            .map(|(i, b)| (b.name.as_str(), i))
            .collect();

        let mut h_axes: HashMap<&str, (Vec3, Vec3, Vec3, [bool; 9])> = HashMap::new();
        for row in &self.base.custom_head {
            let val = card
                .custom
                .face
                .shape_value_face
                .get(row.category)
                .copied()
                .unwrap_or(0.5);
            if let Some(keys) = self.base.anm_head.get(&row.bone) {
                let (kp, kr, ks) = Self::sample_anm_key_for_bone(&row.bone, keys, val);
                let entry = h_axes
                    .entry(row.bone.as_str())
                    .or_insert((Vec3::ZERO, Vec3::ZERO, Vec3::ONE, [false; 9]));
                if row.tx { entry.0.x = kp.x; entry.3[0] = true; }
                if row.ty { entry.0.y = kp.y; entry.3[1] = true; }
                if row.tz { entry.0.z = kp.z; entry.3[2] = true; }
                if row.rx { entry.1.x = kr.x; entry.3[3] = true; }
                if row.ry { entry.1.y = kr.y; entry.3[4] = true; }
                if row.rz { entry.1.z = kr.z; entry.3[5] = true; }
                if row.sx { entry.2.x = ks.x; entry.3[6] = true; }
                if row.sy { entry.2.y = ks.y; entry.3[7] = true; }
                if row.sz { entry.2.z = ks.z; entry.3[8] = true; }
            }
        }
        for (bname, (ap, ar, ascl, flags)) in h_axes {
            if let Some(&bi) = head_idx.get(bname) {
                let b = &head_bones[bi];
                let mut p = Vec3::from(b.pos);
                let mut s = Vec3::from(b.scale);
                let mut q = Quat::from_xyzw(b.rot[0], b.rot[1], b.rot[2], b.rot[3]).normalize();
                if flags[0] { p.x = ap.x; }
                if flags[1] { p.y = ap.y; }
                if flags[2] { p.z = ap.z; }
                if flags[3] || flags[4] || flags[5] {
                    let (ry, rx, rz) = q.to_euler(glam::EulerRot::YXZ);
                    let mut e = Vec3::new(rx.to_degrees(), ry.to_degrees(), rz.to_degrees());
                    if flags[3] { e.x = ar.x; }
                    if flags[4] { e.y = ar.y; }
                    if flags[5] { e.z = ar.z; }
                    q = Self::unity_euler_to_quat(e);
                }
                if flags[6] { s.x = ascl.x; }
                if flags[7] { s.y = ascl.y; }
                if flags[8] { s.z = ascl.z; }
                head_local[bi] = Mat4::from_scale_rotation_translation(s, q, p);
            }
        }

        // Apply eye gaze rotation to iris pivot bones
        for eye_bone in ["cf_J_hitomi_tx_L", "cf_J_hitomi_tx_R"] {
            if let Some(&bi) = head_idx.get(eye_bone) {
                let (s, r, p) = decompose_trs_safe(head_local[bi]);
                let delta = Self::unity_euler_to_quat(Vec3::new(pose.eye_look_pitch, pose.eye_look_yaw, 0.0));
                head_local[bi] = Mat4::from_scale_rotation_translation(s, r * delta, p);
            }
        }
        for (bname, q) in head_anim_rot_overrides.into_iter().chain(head_fk_rot_overrides.into_iter()) {
            if let Some(&bi) = head_idx.get(bname.as_str()) {
                let (s, _r, p) = decompose_trs_safe(head_local[bi]);
                head_local[bi] = Mat4::from_scale_rotation_translation(s, q, p);
            }
        }

        // Apply KKABMX bone modifiers onto head skeleton before world matrix pass
        Self::apply_abm_modifiers(&mut head_local, &head_idx, &card.abm_bone_data, coord_idx);

        let mut head_world = vec![Mat4::IDENTITY; head_bones.len()];
        for (i, b) in head_bones.iter().enumerate() {
            head_world[i] = if b.parent >= 0 && (b.parent as usize) < i {
                head_world[b.parent as usize] * head_local[i]
            } else {
                head_attach * head_local[i]
            };
            world_map.insert(b.name.clone(), head_world[i]);
        }

        world_map
    }

    /// Estimate character head world Y and overall height scale relative to a standard ~1.52m Koikatsu character.
    pub fn estimate_character_metrics(&self, card: &KoikatsuCard, coord_idx: usize) -> (f32, f32) {
        let bust = EffectiveBustState {
            sliders: PushupBodySliders::from_body_custom(&card.custom.body),
            flatten_nipples: false,
            pushup_active: false,
            active_source: "None",
            bra_worn: false,
            eff_firmness: 0.0,
        };
        let pose = PoseParams {
            pose_idx: 0,
            animate: false,
            enable_breast_physics: false,
            enable_hair_physics: false,
            time: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            eye_look_yaw: 0.0,
            eye_look_pitch: 0.0,
            eye_open: 1.0,
            mouth_open: 0.0,
            eyebrow_ptn: 0,
            eyes_ptn: 0,
            mouth_ptn: 0,
..Default::default()
        };
        let wm = self.compute_bone_world_map(card, coord_idx, &pose, &bust, ([Vec3::ZERO; 2], [Vec3::ZERO; 2]), false);
        let head_mat = wm
            .get("cf_j_head")
            .or_else(|| wm.get("cf_s_head"))
            .or_else(|| wm.get("cf_J_FaceBase"))
            .copied()
            .unwrap_or(Mat4::IDENTITY);
        let head_pos_y = head_mat.transform_point3(Vec3::ZERO).y;
        let head_scl = head_mat.col(1).truncate().length().clamp(0.05, 4.0);
        let top_y = (head_pos_y + 0.16 * head_scl).max(0.15);
        let height_ratio = (top_y / 1.54).clamp(0.15, 3.0);
        (head_pos_y + 0.05 * head_scl, height_ratio)
    }

    fn eval_acc_bones(
        bones: &[BoneDef],
        parent_mat: Mat4,
        add_offset: Mat4,
        add_offset2: Mat4,
        out_map: &mut HashMap<String, Mat4>,
    ) -> Mat4 {
        let (s0, r0, p0) = decompose_trs_safe(add_offset);
        let (s1, r1, p1) = decompose_trs_safe(add_offset2);
        let (attach, _) = Self::eval_acc_bones_ex(
            bones,
            parent_mat,
            None,
            None,
            (p0, r0, s0),
            (p1, r1, s1),
            &HashMap::new(),
            0,
            out_map,
        );
        attach
    }

    fn eval_acc_bones_ex(
        bones: &[BoneDef],
        parent_mat: Mat4,
        move_idx: Option<usize>,
        move2_idx: Option<usize>,
        move_trs: (Vec3, Quat, Vec3),
        move2_trs: (Vec3, Quat, Vec3),
        abm: &HashMap<String, Vec<crate::card::AbmBoneModifier>>,
        coord_idx: usize,
        out_map: &mut HashMap<String, Mat4>,
    ) -> (Mat4, Vec<Mat4>) {
        if bones.is_empty() {
            let add_offset = Mat4::from_scale_rotation_translation(move_trs.2, move_trs.1, move_trs.0);
            return (parent_mat * add_offset, Vec::new());
        }
        let target_m1 = move_idx
            .filter(|&i| i < bones.len())
            .or_else(|| bones.iter().position(|b| b.name.eq_ignore_ascii_case("n_move")));
        let target_m2 = move2_idx
            .filter(|&i| i < bones.len())
            .or_else(|| bones.iter().position(|b| b.name.eq_ignore_ascii_case("n_move2")));
        let add_offset = Mat4::from_scale_rotation_translation(move_trs.2, move_trs.1, move_trs.0);
        let root_attach = if target_m1.is_some() {
            parent_mat
        } else {
            parent_mat * add_offset
        };
        let mut local_mats: Vec<Mat4> = bones
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let mut p = Vec3::from(b.pos);
                let mut r = Quat::from_xyzw(b.rot[0], b.rot[1], b.rot[2], b.rot[3]).normalize();
                let mut s = Vec3::from(b.scale);
                if target_m1 == Some(i) {
                    // Koikatsu ChaControl::UpdateAccessoryMoveFromInfo overwrites N_move's
                    // localPosition/localEulerAngles/localScale directly with addMove[0].
                    p = move_trs.0;
                    r = move_trs.1;
                    s = move_trs.2;
                } else if target_m2 == Some(i) {
                    p = move2_trs.0;
                    r = move2_trs.1;
                    s = move2_trs.2;
                }
                Mat4::from_scale_rotation_translation(s, r, p)
            })
            .collect();
        if !abm.is_empty() {
            let mut bone_idx: HashMap<&str, usize> = HashMap::with_capacity(bones.len());
            for (i, b) in bones.iter().enumerate() {
                bone_idx.entry(b.name.as_str()).or_insert(i);
            }
            Self::apply_abm_modifiers(&mut local_mats, &bone_idx, abm, coord_idx);
        }
        let mut world = vec![Mat4::IDENTITY; bones.len()];
        for (i, b) in bones.iter().enumerate() {
            world[i] = if b.parent >= 0 && (b.parent as usize) < i {
                world[b.parent as usize] * local_mats[i]
            } else {
                root_attach * local_mats[i]
            };
            out_map.entry(b.name.clone()).or_insert(world[i]);
        }
        (root_attach, world)
    }

    fn eval_hair_bones(
        bones: &[BoneDef],
        length_targets: &[HairLengthTarget],
        hair_length: f32,
        attach: Mat4,
        out_map: &mut HashMap<String, Mat4>,
    ) {
        let _ = Self::eval_hair_bones_ex(
            bones,
            length_targets,
            hair_length,
            attach,
            &HashMap::new(),
            0,
            None,
            None,
            out_map,
        );
    }

    fn eval_hair_bones_ex(
        bones: &[BoneDef],
        length_targets: &[HairLengthTarget],
        hair_length: f32,
        attach: Mat4,
        abm: &HashMap<String, Vec<crate::card::AbmBoneModifier>>,
        coord_idx: usize,
        anim_clip: Option<&crate::pose::LoadedAnimation>,
        anim_time: Option<f32>,
        out_map: &mut HashMap<String, Mat4>,
    ) -> Vec<Mat4> {
        if bones.is_empty() {
            return Vec::new();
        }
        let sampled_anim: Option<HashMap<&str, (Option<Vec3>, Option<Quat>, Option<Vec3>)>> =
            anim_clip.and_then(|clip| {
                anim_time.map(|t| {
                    clip.sample_all(t, true)
                        .into_iter()
                        .map(|(bn, ap, ar, ascl)| (bn, (ap, ar, ascl)))
                        .collect()
                })
            });
        let len_rate = hair_length.clamp(0.0, 1.0);
        let mut local_mats: Vec<Mat4> = bones
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let mut p = Vec3::from(b.pos);
                for lt in length_targets {
                    if lt.bone_idx == i {
                        p.y = lt.base_length + lt.add_length * len_rate;
                    }
                }
                let mut r = Quat::from_xyzw(b.rot[0], b.rot[1], b.rot[2], b.rot[3]).normalize();
                let mut s = Vec3::from(b.scale);
                if let Some(ref sa) = sampled_anim {
                    if let Some((ap, ar, ascl)) = sa.get(b.name.as_str()) {
                        if let Some(v) = ap {
                            p = *v;
                        }
                        if let Some(q) = ar {
                            r = q.normalize();
                        }
                        if let Some(v) = ascl {
                            s = *v;
                        }
                    }
                }
                Mat4::from_scale_rotation_translation(s, r, p)
            })
            .collect();
        let is_existing: Vec<bool> = bones.iter().map(|b| out_map.contains_key(&b.name)).collect();
        if !abm.is_empty() {
            let mut bone_idx: HashMap<&str, usize> = HashMap::with_capacity(bones.len());
            for (i, b) in bones.iter().enumerate() {
                if !is_existing[i] {
                    bone_idx.entry(b.name.as_str()).or_insert(i);
                }
            }
            Self::apply_abm_modifiers(&mut local_mats, &bone_idx, abm, coord_idx);
        }
        let mut world = vec![Mat4::IDENTITY; bones.len()];
        for (i, b) in bones.iter().enumerate() {
            world[i] = if b.parent >= 0 && (b.parent as usize) < i {
                world[b.parent as usize] * local_mats[i]
            } else {
                attach * local_mats[i]
            };
            out_map.entry(b.name.clone()).or_insert(world[i]);
        }
        world
    }

    fn eval_part_bones(bones: &[BoneDef], attach: Mat4, out_map: &mut HashMap<String, Mat4>) {
        let _ = Self::eval_part_bones_ex(bones, attach, &HashMap::new(), 0, out_map);
    }

    fn eval_part_bones_ex(
        bones: &[BoneDef],
        attach: Mat4,
        abm: &HashMap<String, Vec<crate::card::AbmBoneModifier>>,
        coord_idx: usize,
        out_map: &mut HashMap<String, Mat4>,
    ) -> Vec<Mat4> {
        if bones.is_empty() {
            return Vec::new();
        }
        let mut local_mats: Vec<Mat4> = bones
            .iter()
            .map(|b| {
                let p = Vec3::from(b.pos);
                let r = Quat::from_xyzw(b.rot[0], b.rot[1], b.rot[2], b.rot[3]).normalize();
                let s = Vec3::from(b.scale);
                Mat4::from_scale_rotation_translation(s, r, p)
            })
            .collect();
        let is_body_bone: Vec<bool> = bones.iter().map(|b| out_map.contains_key(&b.name)).collect();
        if !abm.is_empty() {
            let mut bone_idx: HashMap<&str, usize> = HashMap::with_capacity(bones.len());
            for (i, b) in bones.iter().enumerate() {
                if !is_body_bone[i] {
                    bone_idx.entry(b.name.as_str()).or_insert(i);
                }
            }
            Self::apply_abm_modifiers(&mut local_mats, &bone_idx, abm, coord_idx);
        }
        let mut world = vec![Mat4::IDENTITY; bones.len()];
        for (i, b) in bones.iter().enumerate() {
            if is_body_bone[i] {
                if let Some(&wm) = out_map.get(&b.name) {
                    world[i] = wm;
                    continue;
                }
            }
            world[i] = if b.parent >= 0 && (b.parent as usize) < i {
                world[b.parent as usize] * local_mats[i]
            } else {
                attach * local_mats[i]
            };
            out_map.entry(b.name.clone()).or_insert(world[i]);
        }
        world
    }

    fn skin_mesh(
        mesh: &LoadedMesh,
        world_map: &HashMap<String, Mat4>,
        fallback_parent: Mat4,
        blendshape_weights: &[(&str, &str, f32)],
    ) -> (Vec<GpuVertex>, Vec<u32>) {
        Self::skin_mesh_with_vec(mesh, world_map, None, fallback_parent, blendshape_weights)
    }

    fn skin_mesh_with_vec(
        mesh: &LoadedMesh,
        world_map: &HashMap<String, Mat4>,
        part_world_vec: Option<&[Mat4]>,
        fallback_parent: Mat4,
        blendshape_weights: &[(&str, &str, f32)],
    ) -> (Vec<GpuVertex>, Vec<u32>) {
        // Compute bone skinning matrices
        let has_skin = !mesh.meta.bone_names.is_empty() && !mesh.bindposes.is_empty();
        let bone_mats: Vec<(Mat4, Mat3)> = if has_skin {
            mesh.meta
                .bone_names
                .iter()
                .enumerate()
                .map(|(i, bname)| {
                    let wm = part_world_vec
                        .and_then(|wv| {
                            mesh.meta
                                .bone_indices
                                .get(i)
                                .copied()
                                .filter(|&bi| bi >= 0)
                                .and_then(|bi| wv.get(bi as usize).copied())
                        })
                        .or_else(|| world_map.get(bname).copied())
                        .unwrap_or(fallback_parent);
                    let bp = mesh.bindposes.get(i).copied().unwrap_or(Mat4::IDENTITY);
                    let m = wm * bp;
                    let lin = Mat3::from_mat4(m);
                    let nmat = if lin.determinant().abs() > 1e-8 {
                        lin.inverse().transpose()
                    } else {
                        lin
                    };
                    (m, nmat)
                })
                .collect()
        } else {
            Vec::new()
        };
        let fb_lin = Mat3::from_mat4(fallback_parent);
        let fallback_nmat = if fb_lin.determinant().abs() > 1e-8 {
            fb_lin.inverse().transpose()
        } else {
            fb_lin
        };

        // Fast zero-allocation path when no blendshapes apply (body, clothes, hair, all accessories!)
        let use_blendshapes = !mesh.meta.blendshapes.is_empty() && !blendshape_weights.is_empty();
        if !use_blendshapes {
            let mut out_verts = Vec::with_capacity(mesh.vertices.len());
            if has_skin {
                let bm_len = bone_mats.len();
                for sv in &mesh.vertices {
                    let p = sv.pos;
                    let n = sv.norm;
                    let mut sp = Vec3::ZERO;
                    let mut sn = Vec3::ZERO;
                    let mut wsum = 0.0;
                    for k in 0..4 {
                        let w = sv.weights[k];
                        if w > 0.0001 {
                            let bi = sv.bones[k] as usize;
                            if bi < bm_len {
                                let (m, nmat) = bone_mats[bi];
                                sp += m.transform_point3(p) * w;
                                sn += (nmat * n) * w;
                                wsum += w;
                            }
                        }
                    }
                    let (wp, wn) = if wsum > 0.001 {
                        (sp / wsum, sn.normalize_or_zero())
                    } else {
                        (
                            fallback_parent.transform_point3(p),
                            (fallback_nmat * n).normalize_or_zero(),
                        )
                    };
                    out_verts.push(GpuVertex {
                        position: wp.to_array(),
                        normal: wn.to_array(),
                        uv: sv.uv.to_array(),
                        uv2: sv.uv2.to_array(),
                        uv1: sv.uv1.to_array(),
                    });
                }
            } else {
                for sv in &mesh.vertices {
                    let wp = fallback_parent.transform_point3(sv.pos);
                    let wn = (fallback_nmat * sv.norm).normalize_or_zero();
                    out_verts.push(GpuVertex {
                        position: wp.to_array(),
                        normal: wn.to_array(),
                        uv: sv.uv.to_array(),
                        uv2: sv.uv2.to_array(),
                        uv1: sv.uv1.to_array(),
                    });
                }
            }
            return (out_verts, mesh.indices.clone());
        }

        // Apply blendshapes to base positions/normals first
        let mut pos_buf: Vec<Vec3> = mesh.vertices.iter().map(|v| v.pos).collect();
        let mut norm_buf: Vec<Vec3> = mesh.vertices.iter().map(|v| v.norm).collect();
        let mut eye_moved: Vec<f32> = Vec::new();
        {
            let track_eyelids = mesh.meta.name == "cf_O_face";
            if track_eyelids {
                eye_moved.resize(pos_buf.len(), 0.0);
            }
            for bs in &mesh.meta.blendshapes {
                let mut w = 0.0f32;
                for &(cat_prefix, suffix_pat, bw) in blendshape_weights {
                    if bs.name.starts_with(cat_prefix) && bs.name.ends_with(suffix_pat) {
                        w = bw;
                        break;
                    }
                }
                if w.abs() > 0.001 {
                    let is_eyelid_cl = track_eyelids && bs.name.starts_with("eye_") && bs.name.ends_with("_cl");
                    for &(vi, dx, dy, dz, nx, ny, nz) in &bs.deltas {
                        let idx = vi as usize;
                        if idx < pos_buf.len() {
                            let d = Vec3::new(dx, dy, dz) * w;
                            pos_buf[idx] += d;
                            norm_buf[idx] += Vec3::new(nx, ny, nz) * w;
                            if is_eyelid_cl {
                                eye_moved[idx] = eye_moved[idx].max(d.length());
                            }
                        }
                    }
                }
            }
            // Closed-eyelid blendshapes in Koikatsu have zero normal deltas, leaving downward socket
            // normals on stretched eyelids during blinks; blend toward smooth deformed triangle normals.
            if eye_moved.iter().any(|&m| m > 0.0005) {
                let mut smooth_n = vec![Vec3::ZERO; pos_buf.len()];
                for tri in mesh.indices.chunks_exact(3) {
                    let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                    if a < pos_buf.len() && b < pos_buf.len() && c < pos_buf.len() {
                        let fn_vec = (pos_buf[b] - pos_buf[a]).cross(pos_buf[c] - pos_buf[a]);
                        // Skip inner socket back-faces whose normals point into the skull (-Z)
                        if fn_vec.z > 0.0 {
                            smooth_n[a] += fn_vec;
                            smooth_n[b] += fn_vec;
                            smooth_n[c] += fn_vec;
                        }
                    }
                }
                for (idx, &disp) in eye_moved.iter().enumerate() {
                    if disp > 0.0005 && smooth_n[idx].length_squared() > 1e-10 {
                        let sn = smooth_n[idx].normalize();
                        let orig_n = norm_buf[idx].normalize_or_zero();
                        if orig_n.dot(sn) > -0.25 {
                            let blend = ((disp - 0.0005) / 0.004).clamp(0.0, 1.0);
                            norm_buf[idx] = orig_n.lerp(sn, blend).normalize_or_zero();
                        }
                    }
                }
            }
        }

        let mut out_verts = Vec::with_capacity(mesh.vertices.len());
        for (i, sv) in mesh.vertices.iter().enumerate() {
            let p = pos_buf[i];
            let n = norm_buf[i];
            let (wp, wn) = if has_skin {
                let mut sp = Vec3::ZERO;
                let mut sn = Vec3::ZERO;
                let mut wsum = 0.0;
                for k in 0..4 {
                    let w = sv.weights[k];
                    if w > 0.0001 {
                        let bi = sv.bones[k] as usize;
                        if bi < bone_mats.len() {
                            let (m, nmat) = bone_mats[bi];
                            sp += m.transform_point3(p) * w;
                            sn += (nmat * n) * w;
                            wsum += w;
                        }
                    }
                }
                if wsum > 0.001 {
                    (sp / wsum, sn.normalize_or_zero())
                } else {
                    (
                        fallback_parent.transform_point3(p),
                        (fallback_nmat * n).normalize_or_zero(),
                    )
                }
            } else {
                (
                    fallback_parent.transform_point3(p),
                    (fallback_nmat * n).normalize_or_zero(),
                )
            };
            out_verts.push(GpuVertex {
                position: wp.to_array(),
                normal: wn.to_array(),
                uv: sv.uv.to_array(),
                uv2: sv.uv2.to_array(),
                uv1: sv.uv1.to_array(),
            });
        }

        (out_verts, mesh.indices.clone())
    }

    fn is_cloth0_bot_mesh(lower_name: &str) -> bool {
        lower_name.contains("_bot_")
            || lower_name.contains("_bor_")
            || lower_name.starts_with("cf_bot_")
            || lower_name.starts_with("o_bot_")
    }

    /// Returns true if the top (`cloth_0`) hides the bottom slot (`cloth_1`) as a one-piece outfit.
    fn is_top_hiding_bot(&self, clothes_state: &[u8; 9]) -> bool {
        clothes_state[0] == 0
            && self
                .parts
                .get("cloth_0")
                .map(|p| p.hide_bot)
                .unwrap_or(false)
    }

    /// Returns true if the active top (`cloth_0` / `top_sub_0..1`) sets `NotBra`, hiding the bra (`cloth_2`).
    fn is_top_hiding_bra(&self, clothes_state: &[u8; 9]) -> bool {
        clothes_state[0] < 3
            && ["cloth_0", "top_sub_0", "top_sub_1"]
                .iter()
                .any(|k| self.parts.get(*k).map(|p| p.not_bra).unwrap_or(false))
    }

    /// Returns true if worn bottoms (`cloth_1`) or one-piece bra (`cloth_2`) hide panties (`cloth_3`).
    fn is_shorts_hidden(
        &self,
        clothes_state: &[u8; 9],
        shoes_type: u8,
        top_hides_bot: bool,
        top_hides_bra: bool,
    ) -> bool {
        let bot_active = !top_hides_bot && clothes_state[1] < 3 && self.slot_has_part(1, shoes_type);
        let bot_hides_shorts = bot_active
            && clothes_state[1] == 0
            && self.parts.get("cloth_1").map(|p| p.hide_shorts).unwrap_or(false);
        let bra_active = !top_hides_bra && clothes_state[2] < 3 && self.slot_has_part(2, shoes_type);
        let bra_hides_shorts = bra_active
            && self.parts.get("cloth_2").map(|p| p.hide_shorts).unwrap_or(false);
        bot_hides_shorts || bra_hides_shorts
    }

    pub fn effective_bust_state(
        &self,
        card: &KoikatsuCard,
        coord_idx: usize,
        clothes_state: &[u8; 9],
        shoes_type: u8,
    ) -> EffectiveBustState {
        let base = PushupBodySliders::from_body_custom(&card.custom.body);
        let top_hides_bra = self.is_top_hiding_bra(clothes_state);
        let bra_worn = !top_hides_bra && clothes_state[2] == 0 && self.slot_has_part(2, shoes_type);
        let top_worn = clothes_state[0] == 0 && self.slot_has_part(0, shoes_type);
        let top_cfg = card.pushup.top.get(&coord_idx);
        let bra_cfg = card.pushup.bra.get(&coord_idx);

        let (active_cfg, source) = if top_worn && top_cfg.map(|c| c.enabled).unwrap_or(false) {
            (top_cfg, "Top")
        } else if bra_worn && bra_cfg.map(|c| c.enabled).unwrap_or(false) {
            (bra_cfg, "Bra")
        } else {
            (None, "None")
        };

        if let Some(cfg) = active_cfg {
            let mut s = if cfg.use_advanced {
                cfg.adv.clone()
            } else {
                let mut out = base.clone();
                // Koikatsu Pushup formula: Firmness, Lift, Push Together, Squeeze, Center Nipples, Flatten Nipples
                out.softness = (base.softness * (1.0 - cfg.firmness.clamp(0.0, 1.0) * 0.92)).clamp(0.04, 1.0);
                out.weight = (base.weight * (1.0 - cfg.lift.clamp(0.0, 1.0) * 0.55)).clamp(0.0, 1.0);
                out.vertical_position = (base.vertical_position
                    + cfg.lift * (1.0 - base.vertical_position) * 0.32
                    + (cfg.lift - 0.5) * 0.06)
                    .clamp(0.0, 1.0);
                out.vertical_angle = (base.vertical_angle + (cfg.lift - 0.5) * 0.24).clamp(0.0, 1.0);
                out.horizontal_angle = (base.horizontal_angle
                    - cfg.push_together * 0.30
                    + (cfg.center_nipples - 0.5) * 0.14)
                    .clamp(0.0, 1.0);
                out.horizontal_position = (base.horizontal_position - cfg.push_together * 0.28).clamp(0.0, 1.0);
                out.depth = (base.depth + cfg.squeeze * 0.22).clamp(0.0, 1.0);
                out.roundness = (base.roundness - cfg.squeeze * 0.15).clamp(0.0, 1.0);
                out
            };
            if cfg.flatten_nipples {
                s.areola_depth = s.areola_depth.min(0.15);
                s.nipple_depth = 0.0;
            }
            return EffectiveBustState {
                sliders: s,
                flatten_nipples: cfg.flatten_nipples,
                pushup_active: true,
                active_source: source,
                bra_worn: bra_worn || top_worn,
                eff_firmness: cfg.firmness.clamp(0.0, 1.0),
            };
        }

        EffectiveBustState {
            sliders: base,
            flatten_nipples: false,
            pushup_active: false,
            active_source: "None",
            bra_worn,
            eff_firmness: if bra_worn { 0.45 } else { 0.0 },
        }
    }

    pub fn slot_has_part(&self, slot: usize, shoes_type: u8) -> bool {
        match slot {
            0 => {
                self.parts.contains_key("cloth_0")
                    || self.parts.contains_key("top_sub_0")
                    || self.parts.contains_key("top_sub_1")
                    || self.parts.contains_key("top_sub_2")
            }
            1 => {
                self.parts.contains_key("cloth_1")
                    || self.parts
                        .get("cloth_0")
                        .map(|p| p.meshes.iter().any(|m| Self::is_cloth0_bot_mesh(&m.meta.name.to_ascii_lowercase())))
                        .unwrap_or(false)
            }
            7 | 8 => {
                let key = if shoes_type == 0 { "cloth_7" } else { "cloth_8" };
                self.parts.contains_key(key)
            }
            _ => self.parts.contains_key(&format!("cloth_{slot}")),
        }
    }

    pub fn slot_has_shift(&self, slot: usize, shoes_type: u8) -> bool {
        let has_shift_in = |key: &str, only_bot: Option<bool>| -> bool {
            self.parts
                .get(key)
                .map(|p| {
                    p.state_type != 1
                        && p.meshes.iter().any(|m| {
                            if m.meta.cloth_state != "shift" {
                                return false;
                            }
                            match only_bot {
                                Some(want_bot) => Self::is_cloth0_bot_mesh(&m.meta.name.to_ascii_lowercase()) == want_bot,
                                None => true,
                            }
                        })
                })
                .unwrap_or(false)
        };
        match slot {
            0 => has_shift_in("cloth_0", Some(false)) || has_shift_in("cloth_0", None) || has_shift_in("top_sub_0", None) || has_shift_in("top_sub_1", None),
            1 => has_shift_in("cloth_1", None) || has_shift_in("cloth_0", Some(true)),
            7 | 8 => {
                let key = if shoes_type == 0 { "cloth_7" } else { "cloth_8" };
                has_shift_in(key, None)
            }
            _ => has_shift_in(&format!("cloth_{slot}"), None),
        }
    }

    fn compute_body_paint_uv(
        layouts: &HashMap<i32, BodyPaintLayout>,
        layout_id: i32,
        raw_layout: [f32; 4],
    ) -> ([f32; 2], [f32; 2], [f32; 2]) {
        let lay = layouts.get(&layout_id).cloned().unwrap_or(BodyPaintLayout {
            center_x: 0.345,
            move_x: 0.085,
            center_y: -0.365,
            move_y: 0.105,
            rot: 0.0,
            center_scale: -5.5,
            add_scale: 4.5,
        });
        let lx = raw_layout[0].clamp(0.0, 1.0);
        let ly = raw_layout[1].clamp(0.0, 1.0);
        let lrot = raw_layout[2];
        let lscale = raw_layout[3].clamp(0.0, 1.0);
        let px = lay.center_x + (lx * 2.0 - 1.0) * lay.move_x;
        let py = lay.center_y + (ly * 2.0 - 1.0) * lay.move_y;
        let sc = (1.0 - (lay.center_scale + (lscale * 2.0 - 1.0) * lay.add_scale)).clamp(0.8, 18.0);
        let ang = (lrot - 0.5) * std::f32::consts::TAU + lay.rot.to_radians();
        ([0.5 - px, 0.5 - py], [sc, sc], [ang.cos(), ang.sin()])
    }

    fn compute_face_paint_uv(
        layouts: &HashMap<i32, FacePaintLayout>,
        layout_id: i32,
        raw_layout: [f32; 4],
        is_mole: bool,
    ) -> ([f32; 2], [f32; 2], [f32; 2]) {
        if raw_layout[3] < -0.05 || raw_layout[0] < -0.02 {
            let cu = 0.5 + raw_layout[0] * 0.5;
            let cv = 0.35 + raw_layout[1];
            let sc = (1.0 - raw_layout[3]).clamp(1.2, 16.0);
            let ang = raw_layout[2] * std::f32::consts::PI;
            return ([cu, cv], [sc, sc], [ang.cos(), ang.sin()]);
        }
        let _ = layouts.get(&layout_id);
        let lx = raw_layout[0].clamp(0.0, 1.0);
        let ly = raw_layout[1].clamp(0.0, 1.0);
        let lrot = raw_layout[2];
        let lscale = raw_layout[3].clamp(0.0, 1.0);
        let cu = 0.5 + (lx - 0.5) * 0.64;
        let cv = 0.14 + ly * 0.72;
        let sc = if is_mole {
            4.0 - lscale * 3.15
        } else {
            10.0 - lscale * 7.8
        };
        let ang = (lrot - 0.5) * std::f32::consts::TAU;
        ([cu, cv], [sc, sc], [ang.cos(), ang.sin()])
    }

    fn push_skin_overlay_submesh(
        out: &mut Vec<RenderSubmesh>,
        base: &RenderSubmesh,
        name: String,
        tex_path: String,
        paint_mask: Option<String>,
        color: [f32; 4],
        center: [f32; 2],
        scale: [f32; 2],
        rot_cs: [f32; 2],
        clamp_box: bool,
        rgb_mask: bool,
        offset_n: f32,
    ) {
        if color[3] <= 0.01 {
            return;
        }
        let mut ov_verts = base.vertices.clone();
        for v in &mut ov_verts {
            let n = Vec3::from(v.normal).normalize_or_zero();
            let p = Vec3::from(v.position) + n * offset_n;
            v.position = p.to_array();
        }
        out.push(RenderSubmesh {
            name,
            vertices: ov_verts,
            indices: base.indices.clone(),
            kind: 10,
            base_color: color,
            shadow_color: base.shadow_color,
            main_tex_path: Some(tex_path),
            alpha_mask_path: paint_mask,
            extra2: [if clamp_box { 1.0 } else { 0.0 }, if rgb_mask { 1.0 } else { 0.0 }, 0.0, 0.0],
            pat_tilings: [center, scale, rot_cs],
            double_sided: false,
            transparent_overlay: true,
            alpha_layer: 0,
            ..Default::default()
        });
    }

    fn build_surface_props(
        shader_name: &str,
        another_ramp_tex: Option<String>,
        metallic_gloss_tex: Option<String>,
        line_mask_tex: Option<String>,
        emission_tex: Option<String>,
        over_inner: Option<(String, u32)>,
        alpha_mask_tex: Option<String>,
        metallic: f32,
        smoothness: f32,
        em_col: [f32; 4],
        em_pow: f32,
        another_ramp_blend: f32,
        another_ramp_full: f32,
        detail_r_disable: f32,
        bump_scale: f32,
    ) -> (Option<String>, u32, Option<String>, Option<String>, [f32; 4], [f32; 4], [f32; 4]) {
        let (eff_alpha_mask, eff_alpha_chan) = if let Some((om, ch)) = over_inner {
            (Some(om), ch)
        } else if let Some(am) = alpha_mask_tex {
            (Some(am), 3)
        } else {
            (None, 0)
        };
        let is_std = shader_name.contains("standard") || shader_name.contains("pbs");
        let is_pbr = is_std || metallic_gloss_tex.is_some();
        let (ar_path, ar_mode) = if is_std && metallic_gloss_tex.is_some() {
            (metallic_gloss_tex, 2.0)
        } else if let Some(ar) = another_ramp_tex {
            (Some(ar), 1.0)
        } else if let Some(mg) = metallic_gloss_tex {
            (Some(mg), 2.0)
        } else {
            (None, 0.0)
        };
        let eff_metallic = if is_pbr { metallic } else { 0.0 };
        let eff_smoothness = if is_pbr { smoothness } else { 0.0 };
        let (lm_path, lm_mode) = if is_std || shader_name.contains("emission") {
            if let Some(em) = emission_tex {
                (Some(em), 2.0)
            } else if let Some(lm) = line_mask_tex {
                (Some(lm), 1.0)
            } else {
                (None, 0.0)
            }
        } else if let Some(lm) = line_mask_tex {
            (Some(lm), 1.0)
        } else if let Some(em) = emission_tex {
            (Some(em), 2.0)
        } else {
            (None, 0.0)
        };
        let eff_em = if shader_name.contains("emission") {
            em_pow.max(if (em_col[0] + em_col[1] + em_col[2]) > 0.02 { 0.85 } else { 0.0 })
        } else {
            em_pow
        };
        (
            eff_alpha_mask,
            eff_alpha_chan,
            ar_path,
            lm_path,
            [eff_metallic, eff_smoothness, eff_em, another_ramp_blend],
            [ar_mode, lm_mode, detail_r_disable, bump_scale],
            [em_col[0], em_col[1], em_col[2], another_ramp_full],
        )
    }

    pub fn slot_has_hang(&self, slot: usize, shoes_type: u8) -> bool {
        let has_hang_in = |key: &str, only_bot: Option<bool>| -> bool {
            self.parts
                .get(key)
                .map(|p| {
                    p.state_type != 1
                        && p.meshes.iter().any(|m| {
                            if m.meta.cloth_state != "hang" {
                                return false;
                            }
                            match only_bot {
                                Some(want_bot) => Self::is_cloth0_bot_mesh(&m.meta.name.to_ascii_lowercase()) == want_bot,
                                None => true,
                            }
                        })
                })
                .unwrap_or(false)
        };
        match slot {
            0 => has_hang_in("cloth_0", Some(false)) || has_hang_in("top_sub_0", None) || has_hang_in("top_sub_1", None),
            1 => has_hang_in("cloth_1", None) || has_hang_in("cloth_0", Some(true)),
            7 | 8 => {
                let key = if shoes_type == 0 { "cloth_7" } else { "cloth_8" };
                has_hang_in(key, None)
            }
            _ => has_hang_in(&format!("cloth_{slot}"), None),
        }
    }

    pub fn build_render_meshes(
        &self,
        card: &KoikatsuCard,
        coord_idx: usize,
        clothes_state: &[u8; 9], // per-slot: 0=On, 1=Shift, 2=Hang, 3=Off
        body_visible: bool,
        shoes_type: u8,       // 0=Indoors, 1=Outdoors
        show_acc_main: bool,
        show_acc_sub: bool,
        pose: &PoseParams,
        me_tex_paths: &HashMap<i32, String>,
    ) -> Vec<RenderSubmesh> {
        let mut temp_solver = DynamicBoneSolver::default();
        self.build_render_meshes_with_solver(
            card,
            coord_idx,
            clothes_state,
            body_visible,
            shoes_type,
            show_acc_main,
            show_acc_sub,
            pose,
            me_tex_paths,
            1.0 / 60.0,
            &mut temp_solver,
        )
    }

    pub fn build_render_meshes_with_solver(
        &self,
        card: &KoikatsuCard,
        coord_idx: usize,
        clothes_state: &[u8; 9], // per-slot: 0=On, 1=Shift, 2=Hang, 3=Off
        body_visible: bool,
        shoes_type: u8,       // 0=Indoors, 1=Outdoors
        show_acc_main: bool,
        show_acc_sub: bool,
        pose: &PoseParams,
        me_tex_paths: &HashMap<i32, String>,
        dt: f32,
        db_solver: &mut DynamicBoneSolver,
    ) -> Vec<RenderSubmesh> {
        let top_hides_bot = self.is_top_hiding_bot(clothes_state);
        let top_hides_bra = self.is_top_hiding_bra(clothes_state);
        let hide_shorts = self.is_shorts_hidden(clothes_state, shoes_type, top_hides_bot, top_hides_bra);
        let bust = self.effective_bust_state(card, coord_idx, clothes_state, shoes_type);
        let disable_nip = (clothes_state[0] == 0 && self.slot_has_part(0, shoes_type))
            || (!top_hides_bra && clothes_state[2] == 0 && self.slot_has_part(2, shoes_type))
            || (bust.pushup_active && bust.flatten_nipples);
        let (rot01, rot02, _) = if pose.enable_breast_physics {
            db_solver.step_breast(
                dt,
                bust.sliders.softness,
                bust.sliders.weight,
                bust.sliders.size,
                bust.eff_firmness,
                bust.bra_worn,
                pose.animate,
                pose.time,
            )
        } else {
            db_solver.reset_breast();
            ([Vec3::ZERO; 2], [Vec3::ZERO; 2], 0.0)
        };
        let mut world_map = self.compute_bone_world_map(card, coord_idx, pose, &bust, (rot01, rot02), disable_nip);
        let rest_world_map = world_map.clone();
        let char_scale = rest_world_map
            .get("cf_n_height")
            .map(|m| m.col(1).truncate().length())
            .unwrap_or(1.0)
            .clamp(0.10, 4.0);
        let world_colliders = DynamicBoneSolver::build_world_colliders(&self.base.colliders, &rest_world_map, char_scale);
        db_solver.begin_frame();
        for db in &self.base.dynamic_bones {
            db_solver.step_chain_with_rest(
                "body",
                db,
                &self.base.body_bones,
                &world_colliders,
                &rest_world_map,
                &mut world_map,
                dt,
                0,
            );
        }
        // Step clothing DynamicBones attached to base skeleton skirt/ribbon chains (`cf_j_sk_*`).
        // Step visible cloth_1 (Bottom/Skirt) before cloth_0 so full 8-chain skirts win over
        // partial `cf_d_sk_*` leftover refs on tops.
        for (slot_key, st) in [
            ("cloth_1", if top_hides_bot { 3 } else { clothes_state[1] }),
            ("cloth_0", clothes_state[0]),
            ("top_sub_0", clothes_state[0]),
            ("top_sub_1", clothes_state[0]),
            ("top_sub_2", clothes_state[0]),
            ("cloth_2", if top_hides_bra { 3 } else { clothes_state[2] }),
            ("cloth_3", if hide_shorts { 3 } else { clothes_state[3] }),
            ("cloth_4", clothes_state[4]),
            ("cloth_5", clothes_state[5]),
            ("cloth_6", clothes_state[6]),
            (if shoes_type == 0 { "cloth_7" } else { "cloth_8" }, if shoes_type == 0 { clothes_state[7] } else { clothes_state[8] }),
        ] {
            if st >= 3 {
                continue;
            }
            if let Some(part) = self.parts.get(slot_key) {
                for db in &part.dynamic_bones {
                    if self.base.body_bones.iter().any(|b| b.name == db.root) {
                        db_solver.step_chain_with_rest(
                            "body",
                            db,
                            &self.base.body_bones,
                            &world_colliders,
                            &rest_world_map,
                            &mut world_map,
                            dt,
                            0,
                        );
                    }
                }
            }
        }
        let root_mat = world_map.get("cf_n_height").copied().unwrap_or(Mat4::IDENTITY);
        let head_mat = world_map
            .get("cf_J_FaceBase")
            .or_else(|| world_map.get("cf_s_head"))
            .copied()
            .unwrap_or(Mat4::IDENTITY);

        let clean_mat_name = |s: &str| -> String {
            let s = s.strip_suffix(" (Instance)").unwrap_or(s);
            if let Some(idx) = s.find(".MECopy") {
                s[..idx].to_string()
            } else {
                s.to_string()
            }
        };
        let find_char_me_tex = |mat_n: &str, prop: &str| -> Option<String> {
            let mb = clean_mat_name(mat_n);
            card.me_tex_props
                .iter()
                .find(|o| {
                    matches!(o.object_type, 0 | 3 | 4)
                        && (o.coord_idx as usize == coord_idx || o.object_type == 4 || o.object_type == 0)
                        && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mb)
                        && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                })
                .and_then(|o| me_tex_paths.get(&o.tex_id).cloned())
        };
        let find_char_me_color = |mat_n: &str, prop: &str, cur: [f32; 4]| -> [f32; 4] {
            let mb = clean_mat_name(mat_n);
            card.me_color_props
                .iter()
                .find(|o| {
                    matches!(o.object_type, 0 | 3 | 4)
                        && (o.coord_idx as usize == coord_idx || o.object_type == 4 || o.object_type == 0)
                        && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mb)
                        && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                })
                .map(|o| o.color)
                .unwrap_or(cur)
        };
        let find_char_me_float = |mat_n: &str, prop: &str, cur: f32| -> f32 {
            let mb = clean_mat_name(mat_n);
            card.me_float_props
                .iter()
                .find(|o| {
                    matches!(o.object_type, 0 | 3 | 4)
                        && (o.coord_idx as usize == coord_idx || o.object_type == 4 || o.object_type == 0)
                        && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mb)
                        && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                })
                .map(|o| o.value)
                .unwrap_or(cur)
        };
        let find_char_me_shader = |mat_n: &str| -> Option<String> {
            let mb = clean_mat_name(mat_n);
            card.me_shader_props
                .iter()
                .rfind(|o| {
                    matches!(o.object_type, 0 | 3 | 4)
                        && (o.coord_idx as usize == coord_idx || o.object_type == 4 || o.object_type == 0)
                        && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mb)
                })
                .map(|o| o.shader_name.to_ascii_lowercase())
        };
        let ksox_path = |key: &str| -> Option<String> {
            card.ksox_coord_cached_paths
                .get(&(coord_idx, key.to_string()))
                .or_else(|| card.ksox_cached_paths.get(key))
                .cloned()
        };
        let _ = &find_char_me_shader;
        let is_me_hidden = |obj_type: i32, slot: i32, renderer_name: &str| -> bool {
            let rn = renderer_name.trim_end_matches("(Instance)").trim();
            card.me_renderer_props
                .iter()
                .rfind(|o| {
                    o.object_type == obj_type
                        && (o.coord_idx as usize == coord_idx || o.object_type == 0 || o.object_type == 4)
                        && (slot < 0 || o.slot < 0 || o.slot == slot)
                        && o.property == 0
                        && o.renderer_name.trim_end_matches("(Instance)").trim() == rn
                })
                .map(|o| o.value == "0")
                .unwrap_or(false)
        };

        let mut out = Vec::new();

        // 1. Base Body (honoring KK_UncensorSelector `body_uncensor` mesh & textures when installed)
        let skin_main = card.custom.body.skin_main_color;
        let skin_sub = card.custom.body.skin_sub_color;
        let body_meshes: &[LoadedMesh] = self
            .parts
            .get("body_uncensor")
            .filter(|p| !p.meshes.is_empty())
            .map(|p| p.meshes.as_slice())
            .unwrap_or(&self.base.body_meshes);
        let body_tex = find_char_me_tex("cf_m_body", "MainTex")
            .or_else(|| self.face_textures.get("body_uncensor_t").cloned())
            .or_else(|| self.base.base_textures.get("body_t").cloned());
        let body_mc_tex = find_char_me_tex("cf_m_body", "ColorMask")
            .or_else(|| self.face_textures.get("body_uncensor_mc").cloned())
            .or_else(|| self.base.base_textures.get("body_mc").cloned());
        let body_detail_tex = find_char_me_tex("cf_m_body", "DetailMask")
            .or_else(|| self.face_textures.get("body_detail").cloned());
        let body_out_start = out.len();
        if body_visible {
            for m in body_meshes {
                if is_me_hidden(4, 0, &m.meta.name) {
                    continue;
                }
                let mat_raw = m.meta.material.get("name").and_then(|v| v.as_str()).unwrap_or("cf_m_body");
                let (mut verts, idxs) = Self::skin_mesh(m, &world_map, root_mat, &[]);
                if disable_nip {
                    // Tuck body nipple/areola vertices inside bra/top cups so sparser cloth triangles never clip skin
                    let bnip_mask: Vec<bool> = m
                        .meta
                        .bone_names
                        .iter()
                        .map(|n| n.contains("bnip"))
                        .collect();
                    for (vi, sv) in m.vertices.iter().enumerate() {
                        let mut w_nip = 0.0f32;
                        for k in 0..4 {
                            let bi = sv.bones[k] as usize;
                            if bi < bnip_mask.len() && bnip_mask[bi] {
                                w_nip += sv.weights[k];
                            }
                        }
                        if w_nip > 0.005 {
                            let inset = (w_nip * 2.2).clamp(0.0, 1.0) * 0.0055 * char_scale;
                            let n = Vec3::from(verts[vi].normal);
                            let p = Vec3::from(verts[vi].position) - n * inset;
                            verts[vi].position = p.to_array();
                        }
                    }
                }
                out.push(RenderSubmesh {
                    name: m.meta.name.clone(),
                    vertices: verts,
                    indices: idxs,
                    kind: 1,
                    base_color: find_char_me_color(mat_raw, "Color", skin_main),
                    color2: skin_sub,
                    color3: card.custom.body.nail_color,
                    color4: card.custom.body.nip_color,
                    shadow_color: find_char_me_color(mat_raw, "ShadowColor", skin_sub),
                    extra2: [card.custom.body.areola_size, card.custom.body.nip_gloss_power, 2.0, 0.0],
                    gloss: card.custom.body.skin_gloss_power,
                    main_tex_path: body_tex.clone(),
                    mask_tex_path: body_mc_tex.clone(),
                    detail_tex_path: body_detail_tex.clone(),
                    alpha_mask_path: None,
                    overlay_tex_path: self.face_textures.get("nip").cloned(),
                    another_ramp_path: ksox_path("bodyunder"),
                    line_mask_path: find_char_me_tex(mat_raw, "AlphaMask"),
                    alpha_mask_chan: 0,
                    double_sided: false,
                    ..Default::default()
                });
            }
        }
        let body_out_end = out.len();
        if body_visible && body_out_end > body_out_start {
            let base_body = out[body_out_start].clone();
            let body_pm = self.base.base_textures.get("body_paintmask").cloned();
            if let Some(sb_tex) = self.face_textures.get("sunburn").cloned() {
                Self::push_skin_overlay_submesh(
                    &mut out,
                    &base_body,
                    "body_sunburn".to_string(),
                    sb_tex,
                    None,
                    card.custom.body.sunburn_color,
                    [0.5, 0.5],
                    [1.0, 1.0],
                    [1.0, 0.0],
                    false,
                    true,
                    0.00007 * char_scale,
                );
            }
            if let Some(uh_tex) = self.face_textures.get("underhair").cloned() {
                Self::push_skin_overlay_submesh(
                    &mut out,
                    &base_body,
                    "body_underhair".to_string(),
                    uh_tex,
                    None,
                    card.custom.body.underhair_color,
                    [0.156, 0.555],
                    [10.0, 10.0],
                    [1.0, 0.0],
                    true,
                    false,
                    0.00010 * char_scale,
                );
            }
            for slot in 0..2usize {
                if let Some(bp_tex) = self.face_textures.get(&format!("body_paint_{slot}")).cloned() {
                    let (c, s, cs) = Self::compute_body_paint_uv(
                        &self.base.body_paint_layouts,
                        card.custom.body.paint_layout_id[slot],
                        card.custom.body.paint_layout[slot],
                    );
                    Self::push_skin_overlay_submesh(
                        &mut out,
                        &base_body,
                        format!("body_paint_{slot}"),
                        bp_tex,
                        body_pm.clone(),
                        card.custom.body.paint_color[slot],
                        c,
                        s,
                        cs,
                        true,
                        false,
                        (0.00013 + slot as f32 * 0.00003) * char_scale,
                    );
                }
            }
        }
        if let Some(body_ksox) = ksox_path("bodyover").or_else(|| ksox_path("body")) {
            if body_visible && body_out_end > body_out_start {
                let base_body = out[body_out_start].clone();
                let mut ov_verts = base_body.vertices;
                for v in &mut ov_verts {
                    let n = Vec3::from(v.normal).normalize_or_zero();
                    let p = Vec3::from(v.position) + n * (0.00025 * char_scale);
                    v.position = p.to_array();
                }
                out.push(RenderSubmesh {
                    name: "ksox_body_overlay".to_string(),
                    vertices: ov_verts,
                    indices: base_body.indices,
                    kind: 4,
                    base_color: [1.0; 4],
                    main_tex_path: Some(body_ksox.clone()),
                    double_sided: false,
                    transparent_overlay: true,
                    ..Default::default()
                });
            }
        }

        // 2. Head + Face features
        // Compute eye/mouth blendshape weights (prefix + suffix so eye blinks don't affect mouth!)
        // Koikatsu ChaControl::ChangeEyesOpenMax clamps FBSBase.OpenMax to 0.92f
        let eye_closed = 1.0 - pose.eye_open.clamp(0.0, 1.0) * 0.92;
        let mouth_open = pose.mouth_open.clamp(0.0, 1.0);
        let eye_pat = match pose.eyes_ptn {
            1 => "_egao_op",
            2 => "_bisyou_op",
            3 => "_winkl_op",
            4 => "_winkr_op",
            _ => "_def_op",
        };
        let mut eye_bs_weights: Vec<(&str, &str, f32)> = Vec::new();
        if eye_closed > 0.02 {
            eye_bs_weights.push(("eye_", "_def_cl", eye_closed));
            if eye_closed < 0.98 {
                eye_bs_weights.push(("eye_", eye_pat, 1.0 - eye_closed));
            }
        } else {
            eye_bs_weights.push(("eye_", eye_pat, 1.0));
        }
        let mouth_def = &MOUTH_PATTERNS[(pose.mouth_ptn.max(0) as usize).min(MOUTH_PATTERNS.len() - 1)];

        let head_meshes: &[LoadedMesh] = self
            .parts
            .get("head")
            .filter(|p| !p.meshes.is_empty())
            .map(|p| p.meshes.as_slice())
            .unwrap_or(&self.base.head_meshes);

        let face_tex = find_char_me_tex("cf_m_face_00", "MainTex")
            .or_else(|| self.base.base_textures.get("face_t").cloned());
        let show_brow_through_hair = match card.custom.face.foreground_eyebrow {
            1 => false,
            2 => true,
            _ => pose.config_brow_through_hair,
        };
        let show_eyes_through_hair = match card.custom.face.foreground_eyes {
            1 => false,
            2 => true,
            _ => pose.config_eyes_through_hair,
        };
        if body_visible {
            for m in head_meshes {
                let n = m.meta.name.as_str();
                if is_me_hidden(4, 0, n) {
                    continue;
                }
                let raw_mat_name = m.meta.material.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let mat_clean = clean_mat_name(raw_mat_name);
                if n.starts_with("cf_O_namida")
                    || n.starts_with("cf_O_gag_eye")
                    || n == "cf_O_face_atari"
                    || (n == "cf_O_canine" && !card.custom.face.double_tooth)
                {
                    continue;
                }
                let is_kage = mat_clean.eq_ignore_ascii_case("cf_m_eyeline_kage");
                if is_kage
                    && find_char_me_tex(&mat_clean, "MainTex").is_none()
                    && !self.face_textures.contains_key("eyeline_shadow")
                {
                    continue;
                }
                if (n == "cf_O_noseline" && find_char_me_tex(&mat_clean, "MainTex").is_none() && !self.face_textures.contains_key("nose"))
                    || (n == "cf_O_eyeline" && !is_kage && find_char_me_tex(&mat_clean, "MainTex").is_none() && !self.face_textures.contains_key("eyeline_up"))
                    || (n == "cf_O_eyeline_low" && find_char_me_tex(&mat_clean, "MainTex").is_none() && !self.face_textures.contains_key("eyeline_down"))
                    || (n == "cf_O_mayuge" && find_char_me_tex(&mat_clean, "MainTex").is_none() && !self.face_textures.contains_key("eyebrow"))
                {
                    continue;
                }
                let mut mesh_bs = eye_bs_weights.clone();
                let mouth_pair = match n {
                    "cf_O_noseline" => Some(mouth_def.nose),
                    "cf_O_tooth" => Some(mouth_def.tooth),
                    "cf_O_canine" => Some(mouth_def.canine),
                    "o_tang" => Some(mouth_def.tang),
                    "cf_O_face" => Some(mouth_def.face),
                    _ => None,
                };
                if let Some((cl_suf, op_suf)) = mouth_pair {
                    if cl_suf == op_suf {
                        mesh_bs.push(("kuti_", cl_suf, 1.0));
                    } else if mouth_open <= 0.001 {
                        mesh_bs.push(("kuti_", cl_suf, 1.0));
                    } else if mouth_open >= 0.999 {
                        mesh_bs.push(("kuti_", op_suf, 1.0));
                    } else {
                        mesh_bs.push(("kuti_", cl_suf, 1.0 - mouth_open));
                        mesh_bs.push(("kuti_", op_suf, mouth_open));
                    }
                }
                let (mut verts, idxs) = Self::skin_mesh(m, &world_map, head_mat, &mesh_bs);
                if eye_closed > 0.25 && n.starts_with("cf_Ohitomi_") {
                    let head_fwd = head_mat.col(2).truncate().normalize_or_zero();
                    let retract = head_fwd * (0.003 * char_scale * ((eye_closed - 0.25) / 0.75).clamp(0.0, 1.0));
                    for v in &mut verts {
                        let p = Vec3::from(v.position) - retract;
                        v.position = p.to_array();
                    }
                } else if n == "cf_O_eyeline_low" {
                    // Nudge lower eyelashes slightly forward so they never Z-clip into cf_O_face lower eyelid
                    let head_fwd = head_mat.col(2).truncate().normalize_or_zero();
                    let nudge = head_fwd * (0.0006 * char_scale);
                    for v in &mut verts {
                        let p = Vec3::from(v.position) + nudge;
                        v.position = p.to_array();
                    }
                }
                let (kind, base_color, color2, color3, tex_path, mask_path, double_sided) = match n {
                    "cf_O_face" => (
                        1,
                        find_char_me_color(&mat_clean, "Color", skin_main),
                        card.custom.face.cheek_color,
                        skin_sub,
                        find_char_me_tex(&mat_clean, "MainTex").or_else(|| face_tex.clone()),
                        self.face_textures.get("cheek").cloned(),
                        false,
                    ),
                "cf_O_mayuge" => (
                    4,
                    find_char_me_color(&mat_clean, "Color", card.custom.face.eyebrow_color),
                    skin_sub,
                    skin_sub,
                    ksox_path("eyebrowover")
                        .or_else(|| find_char_me_tex(&mat_clean, "MainTex"))
                        .or_else(|| self.face_textures.get("eyebrow").cloned()),
                    None,
                    true,
                ),
                "cf_O_eyeline" if is_kage => {
                    let me_kage_tex = find_char_me_tex(&mat_clean, "MainTex");
                    let def_alpha = if me_kage_tex.is_some() { 1.0 } else { 0.75 };
                    (
                        4,
                        find_char_me_color(&mat_clean, "Color", [1.0, 1.0, 1.0, def_alpha]),
                        skin_sub,
                        skin_sub,
                        me_kage_tex.or_else(|| self.face_textures.get("eyeline_shadow").cloned()),
                        None,
                        true,
                    )
                }
                "cf_O_eyeline" => (
                    4,
                    find_char_me_color(&mat_clean, "Color", card.custom.face.eyeline_color),
                    skin_sub,
                    skin_sub,
                    ksox_path("eyelineover")
                        .or_else(|| find_char_me_tex(&mat_clean, "MainTex"))
                        .or_else(|| self.face_textures.get("eyeline_up").cloned()),
                    None,
                    true,
                ),
                "cf_O_eyeline_low" => (
                    4,
                    find_char_me_color(&mat_clean, "Color", card.custom.face.eyeline_color),
                    skin_sub,
                    skin_sub,
                    find_char_me_tex(&mat_clean, "MainTex").or_else(|| self.face_textures.get("eyeline_down").cloned()),
                    None,
                    true,
                ),
                "cf_Ohitomi_L" | "cf_Ohitomi_R" => (
                    6,
                    find_char_me_color(&mat_clean, "Color", card.custom.face.white_base_color),
                    card.custom.face.white_sub_color,
                    skin_sub,
                    find_char_me_tex(&mat_clean, "MainTex")
                        .or_else(|| self.face_textures.get("white").cloned())
                        .or_else(|| m.meta.textures.get("_MainTex").and_then(|x| x.clone())),
                    None,
                    false,
                ),
                "cf_Ohitomi_L02" => (
                    3,
                    find_char_me_color(&mat_clean, "Color", card.custom.face.pupil[0].base_color),
                    card.custom.face.pupil[0].sub_color,
                    card.custom.face.hl_up_color,
                    find_char_me_tex(&mat_clean, "MainTex").or_else(|| self.face_textures.get("eye_l").cloned()),
                    find_char_me_tex(&mat_clean, "overtex1").or_else(|| self.face_textures.get("hl_up").cloned()),
                    false,
                ),
                "cf_Ohitomi_R02" => (
                    3,
                    find_char_me_color(&mat_clean, "Color", card.custom.face.pupil[1].base_color),
                    card.custom.face.pupil[1].sub_color,
                    card.custom.face.hl_up_color,
                    find_char_me_tex(&mat_clean, "MainTex").or_else(|| self.face_textures.get("eye_r").cloned()),
                    find_char_me_tex(&mat_clean, "overtex1").or_else(|| self.face_textures.get("hl_up").cloned()),
                    false,
                ),
                "cf_O_tooth" | "cf_O_canine" => (
                    4,
                    find_char_me_color(&mat_clean, "Color", [0.98, 0.96, 0.96, 1.0]),
                    skin_sub,
                    skin_sub,
                    find_char_me_tex(&mat_clean, "MainTex"),
                    None,
                    false,
                ),
                "o_tang" => (
                    1,
                    find_char_me_color(&mat_clean, "Color", [0.92, 0.52, 0.56, 1.0]),
                    skin_sub,
                    skin_sub,
                    find_char_me_tex(&mat_clean, "MainTex").or_else(|| m.meta.textures.get("_MainTex").and_then(|x| x.clone())),
                    None,
                    false,
                ),
                "cf_O_noseline" => (
                    4,
                    find_char_me_color(&mat_clean, "Color", [0.72, 0.48, 0.46, 0.75]),
                    skin_sub,
                    skin_sub,
                    find_char_me_tex(&mat_clean, "MainTex").or_else(|| self.face_textures.get("nose").cloned()),
                    None,
                    true,
                ),
                _ => (
                    1,
                    find_char_me_color(&mat_clean, "Color", skin_main),
                    skin_sub,
                    skin_sub,
                    find_char_me_tex(&mat_clean, "MainTex").or_else(|| m.meta.textures.get("_MainTex").and_then(|x| x.clone())),
                    None,
                    false,
                ),
            };
            let is_face = n == "cf_O_face";
            let eye_idx = match n {
                "cf_Ohitomi_L02" => Some(0usize),
                "cf_Ohitomi_R02" => Some(1usize),
                _ => None,
            };
            let grad_key = eye_idx.map(|i| if i == 0 { "eye_grad_l" } else { "eye_grad_r" });
            let eye_over_tex = eye_idx.and_then(|i| {
                let k = if i == 0 { "eyeoverl" } else { "eyeoverr" };
                ksox_path(k).or_else(|| ksox_path("eyeover"))
            });
            let eye_under_tex = eye_idx.and_then(|i| {
                let k = if i == 0 { "eyeunderl" } else { "eyeunderr" };
                ksox_path(k).or_else(|| ksox_path("eyeunder"))
            });
            out.push(RenderSubmesh {
                name: m.meta.name.clone(),
                vertices: verts,
                indices: idxs,
                kind,
                base_color,
                color2,
                color3: if is_face { card.custom.face.eyeshadow_color } else { color3 },
                color4: if is_face {
                    card.custom.face.lip_color
                } else if eye_idx.is_some() {
                    card.custom.face.hl_down_color
                } else {
                    [0.0; 4]
                },
                shadow_color: find_char_me_color(&mat_clean, "ShadowColor", skin_sub),
                extra2: if let Some(i) = eye_idx {
                    let p = &card.custom.face.pupil[i];
                    [p.grad_blend, p.grad_offset_y, p.grad_scale, card.custom.face.hl_up_y]
                } else if is_face {
                    [card.custom.face.detail_power, 0.0, 0.0, 0.0]
                } else if n == "cf_O_eyeline_low" || (n == "cf_O_eyeline" && !is_kage) || n == "cf_O_mayuge" {
                    [0.0, 0.0, 0.0, 1.0]
                } else {
                    [0.0; 4]
                },
                gloss: if eye_idx.is_some() { card.custom.face.hl_down_y } else { 0.0 },
                pat_colors: if let Some(i) = eye_idx {
                    let f = &card.custom.face;
                    [
                        [f.pupil_width, f.pupil_height, f.pupil_x, f.pupil_y],
                        [if i == 0 { 1.0 } else { -1.0 }, 1.0, 0.0, 0.0],
                        [0.0; 4],
                    ]
                } else {
                    [[0.0; 4]; 3]
                },
                main_tex_path: tex_path,
                mask_tex_path: mask_path,
                detail_tex_path: if let Some(gk) = grad_key {
                    self.face_textures.get(gk).cloned()
                } else if is_face {
                    find_char_me_tex(&mat_clean, "DetailMask").or_else(|| self.face_textures.get("face_detail").cloned())
                } else {
                    find_char_me_tex(&mat_clean, "DetailMask").or_else(|| m.meta.textures.get("_DetailMask").and_then(|x| x.clone()))
                },
                alpha_mask_path: if is_face {
                    self.face_textures.get("eyeshadow").cloned()
                } else if eye_idx.is_some() {
                    self.face_textures.get("hl_down").cloned()
                } else {
                    None
                },
                overlay_tex_path: if is_face { self.face_textures.get("lip").cloned() } else { None },
                another_ramp_path: if is_face { ksox_path("faceunder") } else { eye_under_tex },
                line_mask_path: if is_face { find_char_me_tex(&mat_clean, "AlphaMask") } else { eye_over_tex },
                alpha_mask_chan: 0,
                double_sided,
                through_hair: match n {
                    "cf_O_mayuge" => show_brow_through_hair,
                    "cf_O_eyeline" | "cf_O_eyeline_low" | "cf_Ohitomi_L" | "cf_Ohitomi_R" | "cf_Ohitomi_L02" | "cf_Ohitomi_R02" => show_eyes_through_hair,
                    _ => false,
                },
                ..Default::default()
            });
            if is_face {
                if let Some(face_sm) = out.last().cloned() {
                    let face_pm = self.base.base_textures.get("face_paintmask").cloned();
                    for slot in 0..2usize {
                        if let Some(fp_tex) = self.face_textures.get(&format!("face_paint_{slot}")).cloned() {
                            let (c, s, cs) = Self::compute_face_paint_uv(
                                &self.base.face_paint_layouts,
                                card.custom.face.paint_layout_id[slot],
                                card.custom.face.paint_layout[slot],
                                false,
                            );
                            Self::push_skin_overlay_submesh(
                                &mut out,
                                &face_sm,
                                format!("face_paint_{slot}"),
                                fp_tex,
                                face_pm.clone(),
                                card.custom.face.paint_color[slot],
                                c,
                                s,
                                cs,
                                true,
                                false,
                                (0.00010 + slot as f32 * 0.00004) * char_scale,
                            );
                        }
                    }
                    if let Some(mole_tex) = self.face_textures.get("mole").cloned() {
                        let (c, s, cs) = Self::compute_face_paint_uv(
                            &self.base.face_paint_layouts,
                            0,
                            card.custom.face.mole_layout,
                            true,
                        );
                        Self::push_skin_overlay_submesh(
                            &mut out,
                            &face_sm,
                            "face_mole".to_string(),
                            mole_tex,
                            face_pm,
                            card.custom.face.mole_color,
                            c,
                            s,
                            cs,
                            true,
                            false,
                            0.00018 * char_scale,
                        );
                    }
                    if let Some(face_ksox) = ksox_path("faceover").or_else(|| ksox_path("face")) {
                        let mut ov_verts = face_sm.vertices;
                        for v in &mut ov_verts {
                            let n_ov = Vec3::from(v.normal).normalize_or_zero();
                            let p_ov = Vec3::from(v.position) + n_ov * (0.00022 * char_scale);
                            v.position = p_ov.to_array();
                        }
                        out.push(RenderSubmesh {
                            name: "ksox_face_overlay".to_string(),
                            vertices: ov_verts,
                            indices: face_sm.indices,
                            kind: 4,
                            base_color: [1.0; 4],
                            main_tex_path: Some(face_ksox.clone()),
                            double_sided: false,
                            transparent_overlay: true,
                            ..Default::default()
                        });
                    }
                }
            }
            }
        }

        // 3. Hair (0=back, 1=front, 2=side, 3=ext) — hidden if any visible accessory sets HideHair
        let coord = card.coordinates.get(coord_idx).or_else(|| card.coordinates.first());
        let hide_hair = coord
            .map(|c| {
                c.accessories.iter().enumerate().any(|(slot, ap)| {
                    if ap.acc_type <= 120 {
                        return false;
                    }
                    let is_sub = ap.hide_category != 0;
                    let visible = if is_sub { show_acc_sub } else { show_acc_main };
                    visible
                        && self
                            .parts
                            .get(&format!("acc_{slot}"))
                            .map(|p| p.hide_hair)
                            .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        for idx in 0..4 {
            if hide_hair {
                break;
            }
            if let Some(part) = self.parts.get(&format!("hair_{idx}")) {
                let hp = &card.custom.hair.parts[idx];
                let hair_attach = world_map
                    .get("cf_J_FaceUp_ty")
                    .or_else(|| world_map.get("cf_s_head"))
                    .copied()
                    .unwrap_or(head_mat);
                let mut part_world = world_map.clone();
                let part_anim_time = if pose.enable_part_anim {
                    Some(pose.time)
                } else {
                    None
                };
                let mut part_world_vec = Self::eval_hair_bones_ex(
                    &part.bones,
                    &part.hair_length_targets,
                    hp.length,
                    hair_attach,
                    &card.abm_bone_data,
                    coord_idx,
                    part.anim_clip.as_ref(),
                    part_anim_time,
                    &mut part_world,
                );
                if pose.enable_hair_physics {
                    for db in &part.dynamic_bones {
                        db_solver.step_chain_vec(
                            &format!("hair_{idx}"),
                            db,
                            &part.bones,
                            &world_colliders,
                            &mut part_world,
                            &mut part_world_vec,
                            dt,
                            0,
                        );
                    }
                }
                for m in &part.meshes {
                    if is_me_hidden(3, idx as i32, &m.meta.name) {
                        continue;
                    }
                    let mesh_fallback = m
                        .meta
                        .node_idx
                        .and_then(|ni| part_world_vec.get(ni).copied())
                        .or_else(|| part_world.get(&m.meta.name).copied())
                        .or_else(|| part_world.get(&m.meta.parent_bone).copied())
                        .unwrap_or(hair_attach);
                    let (verts, idxs) = Self::skin_mesh_with_vec(
                        m,
                        &part_world,
                        Some(&part_world_vec),
                        mesh_fallback,
                        &[],
                    );
                    let raw_mat_name = m.meta.material.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let mat_base = clean_mat_name(raw_mat_name);
                    let lname = m.meta.name.to_ascii_lowercase();
                    let is_hair_ornament = lname.contains("cf_acs_")
                        || lname.contains("ribon")
                        || lname.contains("kazari")
                        || lname.contains("_pin")
                        || lname.contains("gomu")
                        || lname.contains("_tie");
                    let main_tex = find_char_me_tex(&mat_base, "MainTex")
                        .or_else(|| m.meta.textures.get("_MainTex").and_then(|x| x.clone()));
                    let mask_tex = find_char_me_tex(&mat_base, "ColorMask")
                        .or_else(|| m.meta.textures.get("_ColorMask").and_then(|x| x.clone()));
                    let detail_tex = find_char_me_tex(&mat_base, "DetailMask")
                        .or_else(|| m.meta.textures.get("_DetailMask").and_then(|x| x.clone()));
                    let normal_tex = find_char_me_tex(&mat_base, "NormalMap")
                        .or_else(|| m.meta.textures.get("_NormalMap").and_then(|x| x.clone()));
                    let mat_f = |k: &str, def: f32| -> f32 {
                        m.meta.material.get(k).and_then(|v| v.as_f64()).map(|x| x as f32).unwrap_or(def)
                    };
                    let mat_col = |k: &str, def: [f32; 4]| -> [f32; 4] {
                        m.meta
                            .material
                            .get(k)
                            .and_then(|v| v.as_array())
                            .filter(|a| a.len() >= 3)
                            .map(|a| [
                                a[0].as_f64().unwrap_or(def[0] as f64) as f32,
                                a[1].as_f64().unwrap_or(def[1] as f64) as f32,
                                a[2].as_f64().unwrap_or(def[2] as f64) as f32,
                                a.get(3).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                            ])
                            .unwrap_or(def)
                    };
                    let hg_st = m.meta.material.get("_HairGloss_ST")
                        .and_then(|v| v.as_array())
                        .filter(|a| a.len() >= 4)
                        .map(|a| [
                            a[0].as_f64().unwrap_or(1.0) as f32,
                            a[1].as_f64().unwrap_or(1.0) as f32,
                            a[2].as_f64().unwrap_or(0.0) as f32,
                            a[3].as_f64().unwrap_or(0.0) as f32,
                        ])
                        .unwrap_or([1.0, 1.0, 0.0, 0.0]);
                    if is_hair_ornament {
                        out.push(RenderSubmesh {
                            name: format!("hair_{idx}_{}", m.meta.name),
                            vertices: verts,
                            indices: idxs,
                            kind: 0,
                            base_color: find_char_me_color(&mat_base, "Color", hp.acs_color[0]),
                            color2: find_char_me_color(&mat_base, "Color2", hp.acs_color[1]),
                            color3: find_char_me_color(&mat_base, "Color3", hp.acs_color[2]),
                            color4: [
                                find_char_me_float(&mat_base, "SpecularPower", mat_f("_SpecularPower", 0.2)),
                                0.3,
                                find_char_me_float(&mat_base, "rimpower", mat_f("_rimpower", 0.3)),
                                find_char_me_float(&mat_base, "rimV", mat_f("_rimV", 0.2)),
                            ],
                            shadow_color: find_char_me_color(&mat_base, "ShadowColor", mat_col("_ShadowColor", [0.8304, 0.8662, 0.9412, 1.0])),
                            extra2: [0.0, 0.0, 0.2, 0.3],
                            gloss: 0.33,
                            main_tex_path: main_tex,
                            mask_tex_path: mask_tex,
                            detail_tex_path: detail_tex,
                            alpha_mask_path: None,
                            overlay_tex_path: normal_tex,
                            alpha_mask_chan: 0,
                            double_sided: true,
                            alpha_layer: 5,
                            ..Default::default()
                        });
                    } else {
                        out.push(RenderSubmesh {
                            name: format!("hair_{idx}_{}", m.meta.name),
                            vertices: verts,
                            indices: idxs,
                            kind: 2,
                            base_color: find_char_me_color(&mat_base, "Color", hp.base_color),
                            color2: find_char_me_color(&mat_base, "Color2", hp.start_color),
                            color3: find_char_me_color(&mat_base, "Color3", hp.end_color),
                            color4: [
                                find_char_me_float(&mat_base, "ShadowExtend", mat_f("_ShadowExtend", 0.30)),
                                find_char_me_float(&mat_base, "rimpower", mat_f("_rimpower", 0.20)),
                                find_char_me_float(&mat_base, "rimV", mat_f("_rimV", 0.50)),
                                find_char_me_float(&mat_base, "SpeclarHeight", mat_f("_SpeclarHeight", 0.90)),
                            ],
                            shadow_color: find_char_me_color(&mat_base, "ShadowColor", mat_col("_ShadowColor", [0.8304, 0.8662, 0.9412, 1.0])),
                            extra2: hg_st,
                            gloss: 0.65,
                            main_tex_path: main_tex,
                            mask_tex_path: mask_tex,
                            detail_tex_path: detail_tex,
                            alpha_mask_path: find_char_me_tex(&mat_base, "HairGloss")
                                .or_else(|| m.meta.textures.get("_HairGloss").and_then(|x| x.clone()))
                                .or_else(|| self.face_textures.get("hair_gloss").cloned()),
                            overlay_tex_path: None,
                            alpha_mask_chan: 0,
                            double_sided: true,
                            alpha_layer: 5,
                            ..Default::default()
                        });
                    }
                }
            }
        }

        // 4. Clothes (respecting per-slot On/Shift/Off states & shoes_type)
        let find_cloth_tex = |slot_idx: usize, mat_n: &str, prop: &str| -> Option<String> {
            card.me_tex_props
                .iter()
                .find(|o| {
                    o.object_type == 1
                        && o.coord_idx as usize == coord_idx
                        && o.slot as usize == slot_idx
                        && (o.mat_name.is_empty() || o.mat_name == mat_n)
                        && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                })
                .and_then(|o| me_tex_paths.get(&o.tex_id).cloned())
        };
        let find_cloth_float = |slot_idx: usize, mat_n: &str, prop: &str, cur: f32| -> f32 {
            card.me_float_props
                .iter()
                .find(|o| {
                    o.object_type == 1
                        && o.coord_idx as usize == coord_idx
                        && o.slot as usize == slot_idx
                        && (o.mat_name.is_empty() || o.mat_name == mat_n)
                        && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                })
                .map(|o| o.value)
                .unwrap_or(cur)
        };
        let find_cloth_color = |slot_idx: usize, mat_n: &str, prop: &str, cur: [f32; 4]| -> [f32; 4] {
            card.me_color_props
                .iter()
                .find(|o| {
                    o.object_type == 1
                        && o.coord_idx as usize == coord_idx
                        && o.slot as usize == slot_idx
                        && (o.mat_name.is_empty() || o.mat_name == mat_n)
                        && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                })
                .map(|o| o.color)
                .unwrap_or(cur)
        };
        let find_cloth_shader = |slot_idx: usize, mat_n: &str| -> Option<String> {
            card.me_shader_props
                .iter()
                .rfind(|o| {
                    o.object_type == 1
                        && o.coord_idx as usize == coord_idx
                        && o.slot as usize == slot_idx
                        && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mat_n)
                })
                .map(|o| o.shader_name.to_ascii_lowercase())
        };

        let mut push_cloth = |out: &mut Vec<RenderSubmesh>,
                          key: &str,
                          cloth_slot: usize,
                          cp: Option<&ClothPart>,
                          state: u8,
                          is_top_sub_c: bool,
                          alpha_mask: Option<String>,
                          alpha_chan: u32| {
            if state >= 3 {
                return;
            }
            if let Some(part) = self.parts.get(key) {
                let has_bot_split = key == "cloth_0"
                    && part.meshes.iter().any(|m| Self::is_cloth0_bot_mesh(&m.meta.name.to_ascii_lowercase()))
                    && part.meshes.iter().any(|m| !Self::is_cloth0_bot_mesh(&m.meta.name.to_ascii_lowercase()));
                let bot_state = clothes_state[1];
                let resolve_tag = |st: u8, only_bot: Option<bool>| -> Option<&'static str> {
                    if st >= 3 {
                        return None;
                    }
                    let has_on = part.meshes.iter().any(|m| {
                        m.meta.cloth_state == "on"
                            && only_bot.map(|wb| Self::is_cloth0_bot_mesh(&m.meta.name.to_ascii_lowercase()) == wb).unwrap_or(true)
                    });
                    let has_shift = part.meshes.iter().any(|m| {
                        m.meta.cloth_state == "shift"
                            && only_bot.map(|wb| Self::is_cloth0_bot_mesh(&m.meta.name.to_ascii_lowercase()) == wb).unwrap_or(true)
                    });
                    let has_hang = part.meshes.iter().any(|m| {
                        m.meta.cloth_state == "hang"
                            && only_bot.map(|wb| Self::is_cloth0_bot_mesh(&m.meta.name.to_ascii_lowercase()) == wb).unwrap_or(true)
                    });
                    match st {
                        2 => {
                            if has_hang {
                                Some("hang")
                            } else if has_shift {
                                Some("shift")
                            } else {
                                Some("on")
                            }
                        }
                        1 => {
                            if has_shift {
                                Some("shift")
                            } else {
                                Some("on")
                            }
                        }
                        _ => Some(if has_on { "on" } else { "shift" }),
                    }
                };
                let Some(top_tag) = resolve_tag(state, if has_bot_split { Some(false) } else { None }) else {
                    return;
                };
                let bot_tag = if has_bot_split {
                    resolve_tag(bot_state, Some(true))
                } else {
                    Some(top_tag)
                };

                let c0 = if is_top_sub_c {
                    cp.and_then(|p| p.color_info.get(3).or_else(|| p.color_info.first()))
                        .map(|c| c.base_color)
                        .unwrap_or([0.85, 0.25, 0.30, 1.0])
                } else {
                    cp.and_then(|p| p.color_info.first())
                        .map(|c| c.base_color)
                        .unwrap_or([0.92, 0.92, 0.95, 1.0])
                };
                let c1 = cp.and_then(|p| p.color_info.get(1)).map(|c| c.base_color).unwrap_or(c0);
                let c2 = cp.and_then(|p| p.color_info.get(2)).map(|c| c.base_color).unwrap_or(c0);

                let i0 = if is_top_sub_c && cp.map(|p| p.color_info.len() > 3).unwrap_or(false) {
                    3
                } else {
                    0
                };
                let pat_info = |ci_idx: usize| -> ([f32; 4], [f32; 2], Option<String>) {
                    let ci = cp.and_then(|p| p.color_info.get(ci_idx));
                    let pcol = ci.map(|x| x.pattern_color).unwrap_or([0.2, 0.2, 0.25, 1.0]);
                    let ptile = ci.map(|x| x.tiling).unwrap_or([0.5, 0.5]);
                    let pid = ci.map(|x| x.pattern).unwrap_or(0);
                    let ptex = if pid > 0 {
                        self.face_textures.get(&format!("pattern_{pid}")).cloned()
                    } else {
                        None
                    };
                    (pcol, ptile, ptex)
                };
                let (pc0, pt0, ptex0) = pat_info(i0);
                let (pc1, pt1, ptex1) = pat_info(1);
                let (pc2, pt2, ptex2) = pat_info(2);

                let mut cloth_world = world_map.clone();
                let mut cloth_world_vec = Self::eval_part_bones_ex(
                    &part.bones,
                    root_mat,
                    &card.abm_bone_data,
                    coord_idx,
                    &mut cloth_world,
                );
                // Step clothing-local DynamicBone chains (e.g. necktie/ribbon `src_ribon_00` on `top_sub_2`)
                // against body colliders so ties and scarves drape naturally over the chest.
                for db in &part.dynamic_bones {
                    if !self.base.body_bones.iter().any(|b| b.name == db.root) {
                        db_solver.step_chain_vec(
                            key,
                            db,
                            &part.bones,
                            &world_colliders,
                            &mut cloth_world,
                            &mut cloth_world_vec,
                            dt,
                            0,
                        );
                    }
                }
                let kcox_slot = match key {
                    "cloth_0" => Some("ct_clothesTop"),
                    "top_sub_0" => Some("ct_top_parts_A"),
                    "top_sub_1" => Some("ct_top_parts_B"),
                    "top_sub_2" => Some("ct_top_parts_C"),
                    "cloth_1" => Some("ct_clothesBot"),
                    "cloth_2" => Some("ct_bra"),
                    "cloth_3" => Some("ct_shorts"),
                    "cloth_4" => Some("ct_gloves"),
                    "cloth_5" => Some("ct_panst"),
                    "cloth_6" => Some("ct_socks"),
                    "cloth_7" => Some("ct_shoes_inner"),
                    "cloth_8" => Some("ct_shoes_outer"),
                    _ => None,
                };
                let kcox_ov = kcox_slot.and_then(|sk| card.kcox_cached_paths.get(&(coord_idx, sk.to_string())));

                let layer: u8 = match cloth_slot {
                    2 | 3 => 1,         // bra, panties (innermost)
                    5 | 6 | 7 | 8 => 2, // panst/garters, socks, shoes
                    1 | 4 => 3,         // bottom/skirt, gloves
                    _ => 4,             // cloth_0 / top_sub_* (outer dress / nightgown)
                };
                for m in &part.meshes {
                    if is_me_hidden(1, cloth_slot as i32, &m.meta.name) {
                        continue;
                    }
                    let lower_name = m.meta.name.to_ascii_lowercase();
                    let want_tag = if has_bot_split && Self::is_cloth0_bot_mesh(&lower_name) {
                        match bot_tag {
                            Some(t) => t,
                            None => continue,
                        }
                    } else {
                        top_tag
                    };
                    if m.meta.cloth_state != want_tag {
                        continue;
                    }
                    let lower_mat = m
                        .meta
                        .material
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let is_emblem_mesh = lower_name.contains("emblem")
                        || lower_name.contains("enblem")
                        || lower_mat.contains("emblem");

                    if is_emblem_mesh {
                        let use_emb2 = lower_name.contains("_2_") || lower_name.ends_with("_2");
                        let emb_id = cp
                            .map(|p| if use_emb2 { p.embleme_id_2 } else { p.embleme_id })
                            .unwrap_or(0);
                        if emb_id <= 0 {
                            continue;
                        }
                        let Some(emb_tex) = self.face_textures.get(&format!("emblem_{emb_id}")).cloned() else {
                            continue;
                        };
                        let mesh_fallback = m
                            .meta
                            .node_idx
                            .and_then(|ni| cloth_world_vec.get(ni).copied())
                            .or_else(|| cloth_world.get(&m.meta.name).copied())
                            .or_else(|| cloth_world.get(&m.meta.parent_bone).copied())
                            .unwrap_or(root_mat);
                        let (mut verts, idxs) = Self::skin_mesh_with_vec(
                            m,
                            &cloth_world,
                            Some(&cloth_world_vec),
                            mesh_fallback,
                            &[],
                        );
                    let render_queue = m
                        .meta
                        .material
                        .get("render_queue")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(-1);
                    let transparent_overlay = render_queue >= 3000;
                    if transparent_overlay {
                        for v in &mut verts {
                            let n = Vec3::from(v.normal).normalize_or_zero();
                            let p = Vec3::from(v.position) + n * (0.00045 * char_scale);
                            v.position = p.to_array();
                        }
                    }
                        out.push(RenderSubmesh {
                            name: format!("{key}_{}", m.meta.name),
                            vertices: verts,
                            indices: idxs,
                            kind: 7,
                            base_color: [1.0, 1.0, 1.0, 1.0],
                            shadow_color: [0.8039, 0.8837, 1.0, 1.0],
                            gloss: 0.33,
                            main_tex_path: Some(emb_tex),
                            double_sided: true,
                            alpha_layer: layer,
                            ..Default::default()
                        });
                        continue;
                    }

                    let mesh_fallback = m
                        .meta
                        .node_idx
                        .and_then(|ni| cloth_world_vec.get(ni).copied())
                        .or_else(|| cloth_world.get(&m.meta.name).copied())
                        .or_else(|| cloth_world.get(&m.meta.parent_bone).copied())
                        .unwrap_or(root_mat);
                    let (mut verts, idxs) = Self::skin_mesh_with_vec(
                        m,
                        &cloth_world,
                        Some(&cloth_world_vec),
                        mesh_fallback,
                        &[],
                    );
                    let render_queue = m
                        .meta
                        .material
                        .get("render_queue")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(-1);
                    let raw_mat_name = m.meta.material.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let mat_base = clean_mat_name(raw_mat_name);
                    let shader_name = find_cloth_shader(cloth_slot, &mat_base).unwrap_or_else(|| {
                        m.meta
                            .material
                            .get("shader")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_ascii_lowercase()
                    });
                    let matcap_tex = find_cloth_tex(cloth_slot, &mat_base, "Matcap")
                        .or_else(|| m.meta.textures.get("_Matcap").and_then(|x| x.clone()));
                    let is_kcox_override = matches!(kcox_ov, Some((_, true)));
                    let main_tex = if let Some((kp, true)) = kcox_ov {
                        Some(kp.clone())
                    } else {
                        find_cloth_tex(cloth_slot, &mat_base, "MainTex")
                            .or_else(|| m.meta.textures.get("_MainTex").and_then(|x| x.clone()))
                    };
                    let mask_tex = if is_kcox_override {
                        None
                    } else {
                        kcox_slot
                            .and_then(|sk| {
                                card.kcox_cached_paths
                                    .get(&(coord_idx, format!("Colormask_{sk}")))
                                    .map(|(p, _)| p.clone())
                            })
                            .or_else(|| find_cloth_tex(cloth_slot, &mat_base, "ColorMask"))
                            .or_else(|| m.meta.textures.get("_ColorMask").and_then(|x| x.clone()))
                    };
                    let detail_tex = find_cloth_tex(cloth_slot, &mat_base, "DetailMask")
                        .or_else(|| m.meta.textures.get("_DetailMask").and_then(|x| x.clone()));
                    let normal_tex = find_cloth_tex(cloth_slot, &mat_base, "NormalMap")
                        .or_else(|| find_cloth_tex(cloth_slot, &mat_base, "BumpMap"))
                        .or_else(|| m.meta.textures.get("_NormalMap").and_then(|x| x.clone()))
                        .or_else(|| m.meta.textures.get("_BumpMap").and_then(|x| x.clone()));
                    let mod_alpha_tex = find_cloth_tex(cloth_slot, &mat_base, "AlphaMask")
                        .or_else(|| m.meta.textures.get("_AlphaMask").and_then(|x| x.clone()));
                    let another_ramp_tex = find_cloth_tex(cloth_slot, &mat_base, "AnotherRamp")
                        .or_else(|| m.meta.textures.get("_AnotherRamp").and_then(|x| x.clone()));
                    let metallic_gloss_tex = find_cloth_tex(cloth_slot, &mat_base, "MetallicGlossMap")
                        .or_else(|| m.meta.textures.get("_MetallicGlossMap").and_then(|x| x.clone()));
                    let line_mask_tex = find_cloth_tex(cloth_slot, &mat_base, "LineMask")
                        .or_else(|| m.meta.textures.get("_LineMask").and_then(|x| x.clone()));
                    let emission_tex = find_cloth_tex(cloth_slot, &mat_base, "EmissionMap")
                        .or_else(|| m.meta.textures.get("_EmissionMap").and_then(|x| x.clone()));
                    let mat_f = |k: &str, def: f32| -> f32 {
                        m.meta.material.get(k).and_then(|v| v.as_f64()).map(|x| x as f32).unwrap_or(def)
                    };
                    let mat_col = |k: &str, def: [f32; 4]| -> [f32; 4] {
                        m.meta
                            .material
                            .get(k)
                            .and_then(|v| v.as_array())
                            .filter(|a| a.len() >= 3)
                            .map(|a| [
                                a[0].as_f64().unwrap_or(def[0] as f64) as f32,
                                a[1].as_f64().unwrap_or(def[1] as f64) as f32,
                                a[2].as_f64().unwrap_or(def[2] as f64) as f32,
                                a.get(3).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                            ])
                            .unwrap_or(def)
                    };
                    let is_matcap = shader_name.contains("matcap") || (main_tex.is_none() && matcap_tex.is_some());
                    let eff_c0 = find_cloth_color(cloth_slot, &mat_base, "Color", c0);
                    let eff_c1 = find_cloth_color(cloth_slot, &mat_base, "Color2", c1);
                    let eff_c2 = find_cloth_color(cloth_slot, &mat_base, "Color3", c2);
                    let transparent_overlay = render_queue >= 3000
                        || shader_name.contains("main_alpha")
                        || mat_f("_Mode", 0.0) >= 2.0
                        || eff_c0[3] < 0.98;
                    if transparent_overlay {
                        for v in &mut verts {
                            let n = Vec3::from(v.normal).normalize_or_zero();
                            let p = Vec3::from(v.position) + n * (0.00045 * char_scale);
                            v.position = p.to_array();
                        }
                    }
                    let spec_pow = find_cloth_float(cloth_slot, &mat_base, "SpecularPower", mat_f("_SpecularPower", 0.0));
                    let not_use_tex_spec = find_cloth_float(cloth_slot, &mat_base, "notusetexspecular", mat_f("_notusetexspecular", 0.0));
                    let spec_col = find_cloth_color(cloth_slot, &mat_base, "SpecularColor", mat_col("_SpecularColor", [1.0, 1.0, 1.0, 0.0]));
                    let spec_luma = (spec_col[0] * 0.2126 + spec_col[1] * 0.7152 + spec_col[2] * 0.0722) * spec_col[3];
                    let rim_pow = find_cloth_float(cloth_slot, &mat_base, "rimpower", mat_f("_rimpower", 0.5));
                    let rim_v = find_cloth_float(cloth_slot, &mat_base, "rimV", mat_f("_rimV", 0.10));
                    let shadow_ext = find_cloth_float(cloth_slot, &mat_base, "ShadowExtend", mat_f("_ShadowExtend", 0.33));
                    let mat_shadow = find_cloth_color(cloth_slot, &mat_base, "ShadowColor", mat_col("_ShadowColor", [0.8039, 0.8837, 1.0, 1.0]));
                    let metallic = find_cloth_float(cloth_slot, &mat_base, "Metallic", mat_f("_Metallic", 0.0));
                    let smoothness = find_cloth_float(cloth_slot, &mat_base, "Glossiness", mat_f("_Glossiness", mat_f("_Smoothness", mat_f("_Gloss", 0.0))));
                    let em_col = find_cloth_color(cloth_slot, &mat_base, "EmissionColor", mat_col("_EmissionColor", mat_col("_EmissiveColor", [0.0; 4])));
                    let em_pow = find_cloth_float(cloth_slot, &mat_base, "EmissionPower", mat_f("_EmissionPower", mat_f("_Emission", 0.0)));
                    let ar_blend = find_cloth_float(cloth_slot, &mat_base, "ShadowExtendAnother", mat_f("_ShadowExtendAnother", 0.0));
                    let ar_full = find_cloth_float(cloth_slot, &mat_base, "AnotherRampFull", mat_f("_AnotherRampFull", 0.0));
                    let detail_r_dis = find_cloth_float(cloth_slot, &mat_base, "DetailRLineR", mat_f("_DetailRLineR", 0.0));
                    let bump_scale = find_cloth_float(cloth_slot, &mat_base, "BumpScale", mat_f("_BumpScale", 1.0));
                    let over_inner = alpha_mask.clone().map(|am| (am, alpha_chan));
                    let (eff_alpha_mask, eff_alpha_chan, eff_ar_path, eff_lm_path, sp1, sp2, scol) =
                        Self::build_surface_props(
                            &shader_name,
                            another_ramp_tex,
                            metallic_gloss_tex,
                            line_mask_tex,
                            emission_tex,
                            over_inner,
                            mod_alpha_tex,
                            metallic,
                            smoothness,
                            em_col,
                            em_pow,
                            ar_blend,
                            ar_full,
                            detail_r_dis,
                            bump_scale,
                        );
                    let tint_without_mask = if is_kcox_override && !is_matcap {
                        0.0
                    } else if main_tex.is_none()
                        || shader_name.contains("standard")
                        || shader_name.contains("unlit")
                        || shader_name.contains("legacy")
                    {
                        1.0
                    } else {
                        0.0
                    };
                    let (sub_c0, sub_c1, sub_c2, sub_pat_paths) = if is_kcox_override && !is_matcap {
                        (
                            [1.0, 1.0, 1.0, eff_c0[3]],
                            [1.0; 4],
                            [1.0; 4],
                            [None, None, None],
                        )
                    } else {
                        (
                            eff_c0,
                            eff_c1,
                            eff_c2,
                            [ptex0.clone(), ptex1.clone(), ptex2.clone()],
                        )
                    };
                    out.push(RenderSubmesh {
                        name: format!("{key}_{}", m.meta.name),
                        vertices: verts,
                        indices: idxs,
                        kind: if is_matcap { 9 } else { 0 },
                        base_color: if is_matcap {
                            find_cloth_color(cloth_slot, &mat_base, "Color", mat_col("_Color", [1.0; 4]))
                        } else {
                            sub_c0
                        },
                        color2: sub_c1,
                        color3: sub_c2,
                        color4: [spec_pow, spec_luma, rim_pow, rim_v],
                        shadow_color: mat_shadow,
                        extra2: [not_use_tex_spec, tint_without_mask, rim_v, shadow_ext],
                        gloss: shadow_ext,
                        main_tex_path: if is_matcap { matcap_tex } else { main_tex },
                        mask_tex_path: mask_tex,
                        detail_tex_path: detail_tex,
                        alpha_mask_path: eff_alpha_mask,
                        overlay_tex_path: normal_tex,
                        alpha_mask_chan: eff_alpha_chan,
                        double_sided: true,
                        transparent_overlay,
                        alpha_layer: layer,
                        through_hair: false,
                        pat_colors: [pc0, pc1, pc2],
                        pat_tilings: [pt0, pt1, pt2],
                        pat_tex_paths: sub_pat_paths,
                        another_ramp_path: eff_ar_path,
                        line_mask_path: eff_lm_path,
                        surf_params: sp1,
                        surf_params2: sp2,
                        surf_color: scol,
                    });
                    if let Some((kp, false)) = kcox_ov {
                        if let Some(base_cm) = out.last().cloned() {
                            let mut ov_verts = base_cm.vertices;
                            for v in &mut ov_verts {
                                let n_ov = Vec3::from(v.normal).normalize_or_zero();
                                let p_ov = Vec3::from(v.position) + n_ov * (0.00028 * char_scale);
                                v.position = p_ov.to_array();
                            }
                            out.push(RenderSubmesh {
                                name: format!("{key}_{}_kcox", m.meta.name),
                                vertices: ov_verts,
                                indices: base_cm.indices,
                                kind: 4,
                                base_color: [1.0; 4],
                                main_tex_path: Some(kp.clone()),
                                double_sided: true,
                                transparent_overlay: true,
                                alpha_layer: layer,
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        };

        let clothes_out_start = out.len();
        if let Some(c) = coord {
            let top = c.parts.first();
            let inner_alpha_mask = if clothes_state[0] < 3 {
                self.parts
                    .get("top_sub_1")
                    .and_then(|p| p.over_inner_mask.clone())
            } else {
                None
            };
            let inner_alpha_chan = if inner_alpha_mask.is_some() {
                if clothes_state[0] == 0 { 1 } else { 2 }
            } else {
                0
            };
            let bra_alpha_mask = if clothes_state[0] < 3 {
                ["cloth_0", "top_sub_0", "top_sub_1"]
                    .iter()
                    .find_map(|k| self.parts.get(*k).and_then(|p| p.over_bra_mask.clone()))
            } else {
                None
            };
            let bra_alpha_chan = if bra_alpha_mask.is_some() {
                if clothes_state[0] == 0 { 1 } else { 2 }
            } else {
                0
            };

            push_cloth(&mut out, "cloth_0", 0, top, clothes_state[0], false, None, 0);
            push_cloth(&mut out, "top_sub_0", 0, top, clothes_state[0], false, inner_alpha_mask, inner_alpha_chan);
            push_cloth(&mut out, "top_sub_1", 0, top, clothes_state[0], false, None, 0);
            push_cloth(&mut out, "top_sub_2", 0, top, clothes_state[0], true, None, 0);
            if !top_hides_bot {
                push_cloth(&mut out, "cloth_1", 1, c.parts.get(1), clothes_state[1], false, None, 0);
            }

            if !top_hides_bra {
                push_cloth(&mut out, "cloth_2", 2, c.parts.get(2), clothes_state[2], false, bra_alpha_mask, bra_alpha_chan);
            }
            if !hide_shorts {
                push_cloth(&mut out, "cloth_3", 3, c.parts.get(3), clothes_state[3], false, None, 0);
            }

            push_cloth(&mut out, "cloth_4", 4, c.parts.get(4), clothes_state[4], false, None, 0);
            push_cloth(&mut out, "cloth_5", 5, c.parts.get(5), clothes_state[5], false, None, 0);
            push_cloth(&mut out, "cloth_6", 6, c.parts.get(6), clothes_state[6], false, None, 0);
            if shoes_type == 0 {
                push_cloth(&mut out, "cloth_7", 7, c.parts.get(7), clothes_state[7], false, None, 0);
            } else {
                push_cloth(&mut out, "cloth_8", 8, c.parts.get(8), clothes_state[8], false, None, 0);
            }
            let tuck_top = clothes_state[0] == 0;
            let tuck_bra = !top_hides_bra && clothes_state[2] == 0;
            let tuck_legs = clothes_state[5] == 0 || clothes_state[6] == 0;
            if body_visible && body_out_end > body_out_start && (tuck_top || tuck_bra || tuck_legs) {
                Self::tuck_body_under_clothes(
                    &mut out,
                    body_out_start..body_out_end,
                    body_meshes,
                    clothes_out_start,
                    char_scale,
                    tuck_top,
                    tuck_bra,
                    clothes_state[5] == 0,
                    clothes_state[6] == 0,
                );
            }
            if clothes_state[0] == 0 && !top_hides_bot && clothes_state[1] < 3 {
                let hips_p = world_map
                    .get("cf_j_waist01")
                    .or_else(|| world_map.get("cf_j_hips"))
                    .map(|m| m.col(3).truncate())
                    .unwrap_or(Vec3::ZERO);
                Self::tuck_skirt_under_outer_top_at(
                    &mut out,
                    clothes_out_start,
                    char_scale,
                    Vec2::new(hips_p.x, hips_p.z),
                );
            }

            // 5. Accessories (including MoreAccessories slots >= 20, UAR zipmods, MaterialEditor & addMove)
            let find_me_tex = |slot_idx: usize, mat_n: &str, single_mat: bool, prop: &str| -> Option<String> {
                card.me_tex_props
                    .iter()
                    .find(|o| {
                        o.object_type == 2
                            && o.coord_idx as usize == coord_idx
                            && o.slot as usize == slot_idx
                            && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mat_n)
                            && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                    })
                    .or_else(|| {
                        if !single_mat { return None; }
                        card.me_tex_props.iter().find(|o| {
                            o.object_type == 2
                                && o.coord_idx as usize == coord_idx
                                && o.slot as usize == slot_idx
                                && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                        })
                    })
                    .and_then(|o| me_tex_paths.get(&o.tex_id).cloned())
            };
            let find_me_float = |slot_idx: usize, mat_n: &str, single_mat: bool, prop: &str, cur: f32| -> f32 {
                card.me_float_props
                    .iter()
                    .find(|o| {
                        o.object_type == 2
                            && o.coord_idx as usize == coord_idx
                            && o.slot as usize == slot_idx
                            && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mat_n)
                            && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                    })
                    .or_else(|| {
                        if !single_mat { return None; }
                        card.me_float_props.iter().find(|o| {
                            o.object_type == 2
                                && o.coord_idx as usize == coord_idx
                                && o.slot as usize == slot_idx
                                && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                        })
                    })
                    .map(|o| o.value)
                    .unwrap_or(cur)
            };
            let find_me_color = |slot_idx: usize, mat_n: &str, single_mat: bool, prop: &str, cur: [f32; 4]| -> [f32; 4] {
                card.me_color_props
                    .iter()
                    .find(|o| {
                        o.object_type == 2
                            && o.coord_idx as usize == coord_idx
                            && o.slot as usize == slot_idx
                            && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mat_n)
                            && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                    })
                    .or_else(|| {
                        if !single_mat { return None; }
                        card.me_color_props.iter().find(|o| {
                            o.object_type == 2
                                && o.coord_idx as usize == coord_idx
                                && o.slot as usize == slot_idx
                                && o.property.trim_start_matches('_').eq_ignore_ascii_case(prop)
                        })
                    })
                    .map(|o| o.color)
                    .unwrap_or(cur)
            };
            let find_me_shader = |slot_idx: usize, mat_n: &str, single_mat: bool| -> Option<String> {
                card.me_shader_props
                    .iter()
                    .rfind(|o| {
                        o.object_type == 2
                            && o.coord_idx as usize == coord_idx
                            && o.slot as usize == slot_idx
                            && (o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mat_n)
                    })
                    .or_else(|| {
                        if !single_mat { return None; }
                        card.me_shader_props.iter().rfind(|o| {
                            o.object_type == 2
                                && o.coord_idx as usize == coord_idx
                                && o.slot as usize == slot_idx
                        })
                    })
                    .map(|o| o.shader_name.to_ascii_lowercase())
            };

            for (slot, ap) in c.accessories.iter().enumerate() {
                if ap.acc_type <= 120 {
                    continue;
                }
                let is_sub = ap.hide_category != 0;
                if (is_sub && !show_acc_sub) || (!is_sub && !show_acc_main) {
                    continue;
                }
                if let Some(part) = self.parts.get(&format!("acc_{slot}")) {
                    let parent_mat = world_map
                        .get(&ap.parent_key)
                        .or_else(|| world_map.get("cf_j_head"))
                        .copied()
                        .unwrap_or(head_mat);
                    let move_trs = (
                        Vec3::from(ap.add_move[0]) * 0.01,
                        Self::unity_euler_to_quat(Vec3::from(ap.add_move[1])),
                        Vec3::from(ap.add_move[2]),
                    );
                    let move2_trs = (
                        Vec3::from(ap.add_move2[0]) * 0.01,
                        Self::unity_euler_to_quat(Vec3::from(ap.add_move2[1])),
                        Vec3::from(ap.add_move2[2]),
                    );
                    let mut part_world = world_map.clone();
                    let (attach, mut part_world_vec) = Self::eval_acc_bones_ex(
                        &part.bones,
                        parent_mat,
                        part.move_idx,
                        part.move2_idx,
                        move_trs,
                        move2_trs,
                        &card.abm_bone_data,
                        coord_idx,
                        &mut part_world,
                    );
                    if pose.enable_hair_physics && !ap.no_shake {
                        for db in &part.dynamic_bones {
                            db_solver.step_chain_vec(
                                &format!("acc_{slot}"),
                                db,
                                &part.bones,
                                &world_colliders,
                                &mut part_world,
                                &mut part_world_vec,
                                dt,
                                0,
                            );
                        }
                    }
                    let ha_info = card.hair_acc_custom.get(&(coord_idx, slot));
                    let single_mat = {
                        let mut mats: Vec<String> = part
                            .meshes
                            .iter()
                            .filter(|mm| !is_me_hidden(2, slot as i32, &mm.meta.name))
                            .map(|mm| clean_mat_name(mm.meta.material.get("name").and_then(|v| v.as_str()).unwrap_or("")))
                            .collect();
                        mats.sort_unstable();
                        mats.dedup();
                        mats.len() <= 1
                    };
                    for m in &part.meshes {
                        if is_me_hidden(2, slot as i32, &m.meta.name) {
                            continue;
                        }
                        let mesh_fallback = m
                            .meta
                            .node_idx
                            .and_then(|ni| part_world_vec.get(ni).copied())
                            .or_else(|| part_world.get(&m.meta.name).copied())
                            .or_else(|| part_world.get(&m.meta.parent_bone).copied())
                            .unwrap_or(attach);
                        let (verts, idxs) = Self::skin_mesh_with_vec(
                            m,
                            &part_world,
                            Some(&part_world_vec),
                            mesh_fallback,
                            &[],
                        );
                        let raw_mat_name = m.meta.material.get("name").and_then(|v| v.as_str()).unwrap_or("");
                        let mat_base = clean_mat_name(raw_mat_name);
                        let lower_acc_name = m.meta.name.to_ascii_lowercase();
                        let lower_mat_name = mat_base.to_ascii_lowercase();
                        let me_shader_ov = find_me_shader(slot, &mat_base, single_mat);
                        let shader_name = me_shader_ov.clone().unwrap_or_else(|| {
                            m.meta
                                .material
                                .get("shader")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_ascii_lowercase()
                        });
                        let render_queue = m
                            .meta
                            .material
                            .get("render_queue")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(-1);
                        let main_tex = find_me_tex(slot, &mat_base, single_mat, "MainTex")
                            .or_else(|| m.meta.textures.get("_MainTex").and_then(|x| x.clone()));
                        let matcap_tex = find_me_tex(slot, &mat_base, single_mat, "Matcap")
                            .or_else(|| m.meta.textures.get("_Matcap").and_then(|x| x.clone()));
                        let mask_tex = find_me_tex(slot, &mat_base, single_mat, "ColorMask")
                            .or_else(|| m.meta.textures.get("_ColorMask").and_then(|x| x.clone()));
                        let detail_tex = find_me_tex(slot, &mat_base, single_mat, "DetailMask")
                            .or_else(|| m.meta.textures.get("_DetailMask").and_then(|x| x.clone()));
                        let normal_tex = find_me_tex(slot, &mat_base, single_mat, "NormalMap")
                            .or_else(|| find_me_tex(slot, &mat_base, single_mat, "BumpMap"))
                            .or_else(|| m.meta.textures.get("_NormalMap").and_then(|x| x.clone()))
                            .or_else(|| m.meta.textures.get("_BumpMap").and_then(|x| x.clone()));
                        let mod_alpha_tex = find_me_tex(slot, &mat_base, single_mat, "AlphaMask")
                            .or_else(|| m.meta.textures.get("_AlphaMask").and_then(|x| x.clone()));
                        let another_ramp_tex = find_me_tex(slot, &mat_base, single_mat, "AnotherRamp")
                            .or_else(|| m.meta.textures.get("_AnotherRamp").and_then(|x| x.clone()));
                        let glass_ramp_tex = find_me_tex(slot, &mat_base, single_mat, "GlassRamp")
                            .or_else(|| m.meta.textures.get("_GlassRamp").and_then(|x| x.clone()));
                        let metallic_gloss_tex = find_me_tex(slot, &mat_base, single_mat, "MetallicGlossMap")
                            .or_else(|| m.meta.textures.get("_MetallicGlossMap").and_then(|x| x.clone()));
                        let line_mask_tex = find_me_tex(slot, &mat_base, single_mat, "LineMask")
                            .or_else(|| m.meta.textures.get("_LineMask").and_then(|x| x.clone()));
                        let emission_tex = find_me_tex(slot, &mat_base, single_mat, "EmissionMap")
                            .or_else(|| m.meta.textures.get("_EmissionMap").and_then(|x| x.clone()));

                        let is_glass = shader_name.contains("glass")
                            || lower_mat_name.contains("lens")
                            || lower_acc_name.contains("lens")
                            || lower_acc_name.contains("lrns")
                            || lower_mat_name.contains("binsoko");
                        let is_matcap = !is_glass
                            && (shader_name.contains("matcap")
                                || (main_tex.is_none() && matcap_tex.is_some()));
                        let explicit_non_hair = me_shader_ov.as_ref().is_some_and(|s| !s.contains("hair"));
                        let is_hair_acc = !is_glass
                            && !is_matcap
                            && !explicit_non_hair
                            && (part.rend_hair.iter().any(|rn| rn.eq_ignore_ascii_case(&m.meta.name))
                                || lower_mat_name.contains("hair")
                                || shader_name.contains("hair")
                                || m.meta.textures.contains_key("_HairGloss")
                                || ha_info.is_some());

                        let mat_f = |k: &str, def: f32| -> f32 {
                            m.meta.material.get(k).and_then(|v| v.as_f64()).map(|x| x as f32).unwrap_or(def)
                        };
                        let mat_col = |k: &str, def: [f32; 4]| -> [f32; 4] {
                            m.meta
                                .material
                                .get(k)
                                .and_then(|v| v.as_array())
                                .filter(|a| a.len() >= 3)
                                .map(|a| [
                                    a[0].as_f64().unwrap_or(def[0] as f64) as f32,
                                    a[1].as_f64().unwrap_or(def[1] as f64) as f32,
                                    a[2].as_f64().unwrap_or(def[2] as f64) as f32,
                                    a.get(3).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                                ])
                                .unwrap_or(def)
                        };

                        if is_hair_acc {
                            let hp0 = &card.custom.hair.parts[0];
                            let use_match = ha_info.map(|h| h.color_match).unwrap_or(false);
                            let c_base = find_me_color(slot, &mat_base, single_mat, "Color", if use_match { hp0.base_color } else { ap.color[0] });
                            let c_start = find_me_color(slot, &mat_base, single_mat, "Color2", if use_match { hp0.start_color } else { ap.color[1] });
                            let c_end = find_me_color(slot, &mat_base, single_mat, "Color3", if use_match { hp0.end_color } else { ap.color[2] });
                            let sh_ext = find_me_float(slot, &mat_base, single_mat, "ShadowExtend", mat_f("_ShadowExtend", 0.30));
                            let rim_pow = find_me_float(slot, &mat_base, single_mat, "rimpower", mat_f("_rimpower", 0.20));
                            let rim_v = find_me_float(slot, &mat_base, single_mat, "rimV", mat_f("_rimV", 0.50));
                            let spec_h = find_me_float(slot, &mat_base, single_mat, "SpeclarHeight", mat_f("_SpeclarHeight", 0.90));
                            let sh_col = find_me_color(slot, &mat_base, single_mat, "ShadowColor", mat_col("_ShadowColor", [0.8304, 0.8662, 0.9412, 1.0]));
                            let hg_st = m.meta.material.get("_HairGloss_ST")
                                .and_then(|v| v.as_array())
                                .filter(|a| a.len() >= 4)
                                .map(|a| [
                                    a[0].as_f64().unwrap_or(1.0) as f32,
                                    a[1].as_f64().unwrap_or(1.0) as f32,
                                    a[2].as_f64().unwrap_or(0.0) as f32,
                                    a[3].as_f64().unwrap_or(0.0) as f32,
                                ])
                                .unwrap_or([1.0, 1.0, 0.0, 0.0]);
                            let use_gloss = ha_info.map(|h| h.hair_gloss).unwrap_or(true);
                            let hg_tex = if use_gloss {
                                find_me_tex(slot, &mat_base, single_mat, "HairGloss")
                                    .or_else(|| m.meta.textures.get("_HairGloss").and_then(|x| x.clone()))
                                    .or_else(|| self.face_textures.get("hair_gloss").cloned())
                            } else {
                                None
                            };
                            out.push(RenderSubmesh {
                                name: format!("acc_{slot}_{}", m.meta.name),
                                vertices: verts,
                                indices: idxs,
                                kind: 2,
                                base_color: c_base,
                                color2: c_start,
                                color3: c_end,
                                color4: [sh_ext, rim_pow, rim_v, spec_h],
                                shadow_color: sh_col,
                                extra2: hg_st,
                                gloss: 0.65,
                                main_tex_path: main_tex,
                                mask_tex_path: mask_tex,
                                detail_tex_path: detail_tex,
                                alpha_mask_path: hg_tex,
                                overlay_tex_path: None,
                                alpha_mask_chan: 0,
                                double_sided: true,
                                alpha_layer: 6,
                                ..Default::default()
                            });
                        } else {
                            let def_c0 = if part.use_color[0] { ap.color[0] } else { mat_col("_Color", [1.0; 4]) };
                            let def_c1 = if part.use_color[1] { ap.color[1] } else { mat_col("_Color2", [1.0; 4]) };
                            let def_c2 = if part.use_color[2] { ap.color[2] } else { mat_col("_Color3", [1.0; 4]) };
                            let has_me_color4 = card.me_color_props.iter().any(|o| {
                                o.object_type == 2
                                    && o.coord_idx as usize == coord_idx
                                    && o.slot as usize == slot
                                    && (single_mat || o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mat_base)
                                    && o.property.trim_start_matches('_').eq_ignore_ascii_case("Color4")
                            });
                            let c_base = if is_glass {
                                // Koikatsu `ChaControl::ChangeAccessoryColor` writes `ap.color[3]`
                                // into `_Color4` on `rendAlpha` (keeping `_Color` intact!).
                                // Respect full opacity (`alpha = 1.0`, e.g. reflective swim goggles
                                // `acs_m_swimgoggleR`) while falling back to the material's native
                                // `_Color4.a` (e.g. `0.197` on clear eyeglasses) when a card left
                                // `ap.color[3].a == 1.0` on a naturally translucent lens material.
                                let mut gcol = find_me_color(slot, &mat_base, single_mat, "Color4", ap.color[3]);
                                if !has_me_color4 && (gcol[3] - 1.0).abs() < 0.01 {
                                    let mat_a = mat_col("_Color4", [1.0, 1.0, 1.0, 0.22])[3];
                                    if mat_a < 0.99 {
                                        gcol[3] = mat_a;
                                    }
                                }
                                gcol[3] = gcol[3].clamp(0.0, 1.0);
                                gcol
                            } else if is_matcap {
                                find_me_color(slot, &mat_base, single_mat, "Color", mat_col("_Color", [1.0; 4]))
                            } else {
                                find_me_color(slot, &mat_base, single_mat, "Color", def_c0)
                            };
                            let c2 = if is_glass {
                                // `Shader Forge/toon_glasses_lod0` uses `_Color` ("GlassColor") for
                                // reflection/ramp/rim tint (e.g. bright orange on swim goggles).
                                find_me_color(slot, &mat_base, single_mat, "Color", mat_col("_Color", [1.0; 4]))
                            } else {
                                find_me_color(slot, &mat_base, single_mat, "Color2", def_c1)
                            };
                            let c3 = find_me_color(slot, &mat_base, single_mat, "Color3", def_c2);
                            let glass_col_inv = find_me_float(slot, &mat_base, single_mat, "ColorInverse", mat_f("_ColorInverse", 0.0));
                            let glass_col_sort = find_me_float(slot, &mat_base, single_mat, "ColorSort", mat_f("_ColorSort", 0.0));
                            let glass_rim_pow = find_me_float(slot, &mat_base, single_mat, "RimPower", mat_f("_RimPower", 1.0)).clamp(1.0, 9.0);
                            let transparent_overlay = is_glass
                                || render_queue >= 3000
                                || shader_name.contains("main_alpha")
                                || mat_f("_Mode", 0.0) >= 2.0
                                || c_base[3] < 0.98;
                            let spec_pow = find_me_float(slot, &mat_base, single_mat, "SpecularPower", mat_f("_SpecularPower", if is_glass { 0.85 } else { 0.0 }));
                            let not_use_tex_spec = find_me_float(slot, &mat_base, single_mat, "notusetexspecular", mat_f("_notusetexspecular", 0.0));
                            let spec_col = find_me_color(slot, &mat_base, single_mat, "SpecularColor", mat_col("_SpecularColor", [1.0, 1.0, 1.0, if is_glass { 0.75 } else { 0.0 }]));
                            let spec_luma = (spec_col[0] * 0.2126 + spec_col[1] * 0.7152 + spec_col[2] * 0.0722) * spec_col[3];
                            let rim_pow = find_me_float(slot, &mat_base, single_mat, "rimpower", mat_f("_rimpower", 0.5));
                            let rim_v = find_me_float(slot, &mat_base, single_mat, "rimV", mat_f("_rimV", 0.10));
                            let sh_ext = find_me_float(slot, &mat_base, single_mat, "ShadowExtend", mat_f("_ShadowExtend", if is_glass { 0.05 } else { 0.33 }));
                            let sh_col = find_me_color(slot, &mat_base, single_mat, "ShadowColor", mat_col("_ShadowColor", [0.8039, 0.8837, 1.0, 1.0]));
                            let metallic = find_me_float(slot, &mat_base, single_mat, "Metallic", mat_f("_Metallic", 0.0));
                            let smoothness = find_me_float(slot, &mat_base, single_mat, "Glossiness", mat_f("_Glossiness", mat_f("_Smoothness", mat_f("_Gloss", 0.0))));
                            let em_col = find_me_color(slot, &mat_base, single_mat, "EmissionColor", mat_col("_EmissionColor", mat_col("_EmissiveColor", [0.0; 4])));
                            let em_pow = find_me_float(slot, &mat_base, single_mat, "EmissionPower", mat_f("_EmissionPower", mat_f("_Emission", 0.0)));
                            let ar_blend = find_me_float(slot, &mat_base, single_mat, "ShadowExtendAnother", mat_f("_ShadowExtendAnother", 0.0));
                            let ar_full = find_me_float(slot, &mat_base, single_mat, "AnotherRampFull", mat_f("_AnotherRampFull", 0.0));
                            let detail_r_dis = find_me_float(slot, &mat_base, single_mat, "DetailRLineR", mat_f("_DetailRLineR", 0.0));
                            let bump_scale = find_me_float(slot, &mat_base, single_mat, "BumpScale", mat_f("_BumpScale", 1.0));
                            let (eff_alpha_mask, eff_alpha_chan, eff_ar_path, eff_lm_path, sp1, sp2, scol) =
                                Self::build_surface_props(
                                    &shader_name,
                                    another_ramp_tex,
                                    metallic_gloss_tex,
                                    line_mask_tex,
                                    emission_tex,
                                    None,
                                    mod_alpha_tex,
                                    metallic,
                                    smoothness,
                                    em_col,
                                    em_pow,
                                    ar_blend,
                                    ar_full,
                                    detail_r_dis,
                                    bump_scale,
                                );
                            let has_me_color = card.me_color_props.iter().any(|o| {
                                o.object_type == 2
                                    && o.coord_idx as usize == coord_idx
                                    && o.slot as usize == slot
                                    && (single_mat || o.mat_name.is_empty() || clean_mat_name(&o.mat_name) == mat_base)
                                    && o.property.trim_start_matches('_').eq_ignore_ascii_case("Color")
                            });
                            let tint_without_mask = if main_tex.is_none()
                                || has_me_color
                                || shader_name.contains("standard")
                                || shader_name.contains("unlit")
                                || shader_name.contains("legacy")
                            {
                                1.0
                            } else {
                                0.0
                            };
                            out.push(RenderSubmesh {
                                name: format!("acc_{slot}_{}", m.meta.name),
                                vertices: verts,
                                indices: idxs,
                                kind: if is_glass { 8 } else if is_matcap { 9 } else { 0 },
                                base_color: c_base,
                                color2: c2,
                                color3: c3,
                                color4: [spec_pow, if is_glass { spec_col[3] } else { spec_luma }, rim_pow, rim_v],
                                shadow_color: sh_col,
                                extra2: if is_glass {
                                    [glass_col_inv, glass_col_sort, glass_rim_pow, 0.0]
                                } else {
                                    [not_use_tex_spec, tint_without_mask, rim_v, sh_ext]
                                },
                                gloss: sh_ext,
                                main_tex_path: if is_matcap { matcap_tex } else { main_tex },
                                mask_tex_path: mask_tex,
                                detail_tex_path: detail_tex,
                                alpha_mask_path: eff_alpha_mask,
                                overlay_tex_path: normal_tex,
                                alpha_mask_chan: eff_alpha_chan,
                                double_sided: true,
                                transparent_overlay,
                                alpha_layer: 6,
                                another_ramp_path: if is_glass { glass_ramp_tex } else { eff_ar_path },
                                line_mask_path: eff_lm_path,
                                surf_params: sp1,
                                surf_params2: sp2,
                                surf_color: scol,
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        }

        db_solver.end_frame();
        out
    }

    /// Gently inset torso/bust/limb skin vertices covered by opaque garments so sparse cloth
    /// triangles never show skin poking through tight shirts, long sleeves, pantyhose, or socks
    /// (especially during extreme knee/elbow bends in sitting poses or with uncensor body meshes).
    #[allow(clippy::too_many_arguments)]
    fn tuck_body_under_clothes(
        out: &mut [RenderSubmesh],
        body_range: std::ops::Range<usize>,
        body_meshes: &[LoadedMesh],
        clothes_start: usize,
        char_scale: f32,
        tuck_top: bool,
        tuck_bra: bool,
        tuck_panst: bool,
        tuck_socks: bool,
    ) {
        let tuck_pass = |out: &mut [RenderSubmesh],
                         body_range: std::ops::Range<usize>,
                         match_cloth: &dyn Fn(&str) -> bool,
                         match_bone: &dyn Fn(&str) -> bool,
                         min_clearance: f32,
                         max_inset: f32,
                         max_tan: f32,
                         sample_tris: bool,
                         min_ndot: f32| {
            let cell = 0.032 * char_scale;
            let inv_cell = 1.0 / cell;
            let max_tan2 = max_tan * max_tan;
            let n_proj_min = -0.022 * char_scale;
            let n_proj_max = 0.025 * char_scale;

            let mut raw_pts: Vec<(Vec3, Vec3)> = Vec::new();
            let mut bb_min = Vec3::splat(f32::INFINITY);
            let mut bb_max = Vec3::splat(f32::NEG_INFINITY);
            for sm in &out[clothes_start..] {
                if sm.transparent_overlay || sm.kind != 0 || !match_cloth(&sm.name) {
                    continue;
                }
                raw_pts.reserve(sm.vertices.len() + if sample_tris { sm.indices.len() / 3 * 4 } else { 0 });
                for v in &sm.vertices {
                    let p = Vec3::from(v.position);
                    let n = Vec3::from(v.normal).normalize_or_zero();
                    bb_min = bb_min.min(p);
                    bb_max = bb_max.max(p);
                    raw_pts.push((p, n));
                }
                if sample_tris {
                    for tri in sm.indices.chunks_exact(3) {
                        let (a, b, c) = (
                            &sm.vertices[tri[0] as usize],
                            &sm.vertices[tri[1] as usize],
                            &sm.vertices[tri[2] as usize],
                        );
                        let (pa, pb, pc) = (Vec3::from(a.position), Vec3::from(b.position), Vec3::from(c.position));
                        let (na, nb, nc) = (Vec3::from(a.normal), Vec3::from(b.normal), Vec3::from(c.normal));
                        for (p, n) in [
                            ((pa + pb + pc) / 3.0, (na + nb + nc).normalize_or_zero()),
                            ((pa + pb) * 0.5, (na + nb).normalize_or_zero()),
                            ((pb + pc) * 0.5, (nb + nc).normalize_or_zero()),
                            ((pc + pa) * 0.5, (nc + na).normalize_or_zero()),
                        ] {
                            bb_min = bb_min.min(p);
                            bb_max = bb_max.max(p);
                            raw_pts.push((p, n));
                        }
                    }
                }
            }
            if raw_pts.is_empty() {
                return;
            }
            let g_min_x = (bb_min.x * inv_cell).floor() as i32;
            let g_min_y = (bb_min.y * inv_cell).floor() as i32;
            let g_min_z = (bb_min.z * inv_cell).floor() as i32;
            let nx = (((bb_max.x * inv_cell).floor() as i32 - g_min_x + 1).max(1) as usize).min(128);
            let ny = (((bb_max.y * inv_cell).floor() as i32 - g_min_y + 1).max(1) as usize).min(128);
            let nz = (((bb_max.z * inv_cell).floor() as i32 - g_min_z + 1).max(1) as usize).min(128);
            let total_cells = nx * ny * nz;
            let mut counts = vec![0u32; total_cells + 1];
            for &(p, _) in &raw_pts {
                let ix = ((p.x * inv_cell).floor() as i32 - g_min_x).clamp(0, nx as i32 - 1) as usize;
                let iy = ((p.y * inv_cell).floor() as i32 - g_min_y).clamp(0, ny as i32 - 1) as usize;
                let iz = ((p.z * inv_cell).floor() as i32 - g_min_z).clamp(0, nz as i32 - 1) as usize;
                counts[(ix * ny + iy) * nz + iz + 1] += 1;
            }
            for i in 1..=total_cells {
                counts[i] += counts[i - 1];
            }
            let mut cursor = counts[..total_cells].to_vec();
            let mut sorted_pts = vec![(Vec3::ZERO, Vec3::ZERO); raw_pts.len()];
            for &(p, n) in &raw_pts {
                let ix = ((p.x * inv_cell).floor() as i32 - g_min_x).clamp(0, nx as i32 - 1) as usize;
                let iy = ((p.y * inv_cell).floor() as i32 - g_min_y).clamp(0, ny as i32 - 1) as usize;
                let iz = ((p.z * inv_cell).floor() as i32 - g_min_z).clamp(0, nz as i32 - 1) as usize;
                let cidx = (ix * ny + iy) * nz + iz;
                let dst = cursor[cidx] as usize;
                cursor[cidx] += 1;
                sorted_pts[dst] = (p, n);
            }

            let query_min = bb_min - Vec3::splat(cell);
            let query_max = bb_max + Vec3::splat(cell);
            for (bi, sm) in out[body_range].iter_mut().enumerate() {
                let Some(bm) = body_meshes.get(bi) else {
                    continue;
                };
                let bone_mask: Vec<bool> = bm.meta.bone_names.iter().map(|bn| match_bone(bn)).collect();
                for (vi, sv) in bm.vertices.iter().enumerate() {
                    let mut w_match = 0.0f32;
                    for k in 0..4 {
                        let b_idx = sv.bones[k] as usize;
                        if b_idx < bone_mask.len() && bone_mask[b_idx] {
                            w_match += sv.weights[k];
                        }
                    }
                    if w_match < 0.25 {
                        continue;
                    }
                    let p = Vec3::from(sm.vertices[vi].position);
                    if p.x < query_min.x
                        || p.x > query_max.x
                        || p.y < query_min.y
                        || p.y > query_max.y
                        || p.z < query_min.z
                        || p.z > query_max.z
                    {
                        continue;
                    }
                    let n = Vec3::from(sm.vertices[vi].normal).normalize_or_zero();
                    let gx = (p.x * inv_cell).floor() as i32 - g_min_x;
                    let gy = (p.y * inv_cell).floor() as i32 - g_min_y;
                    let gz = (p.z * inv_cell).floor() as i32 - g_min_z;
                    let x0 = (gx - 1).max(0) as usize;
                    let x1 = (gx + 1).min(nx as i32 - 1);
                    let y0 = (gy - 1).max(0) as usize;
                    let y1 = (gy + 1).min(ny as i32 - 1);
                    let z0 = (gz - 1).max(0) as usize;
                    let z1 = (gz + 1).min(nz as i32 - 1);
                    if x1 < x0 as i32 || y1 < y0 as i32 || z1 < z0 as i32 {
                        continue;
                    }
                    let mut best_tan2 = max_tan2;
                    let mut best_depth = f32::INFINITY;
                    for ix in x0..=(x1 as usize) {
                        let x_off = ix * ny;
                        for iy in y0..=(y1 as usize) {
                            let xy_off = (x_off + iy) * nz;
                            let start = counts[xy_off + z0] as usize;
                            let end = counts[xy_off + (z1 as usize) + 1] as usize;
                            for &(q, nq) in &sorted_pts[start..end] {
                                if n.dot(nq) <= min_ndot {
                                    continue;
                                }
                                let d = q - p;
                                let n_proj = d.dot(n);
                                if n_proj <= n_proj_min || n_proj >= n_proj_max {
                                    continue;
                                }
                                let tan2 = (d - n * n_proj).length_squared();
                                if tan2 < best_tan2 {
                                    best_tan2 = tan2;
                                    best_depth = n_proj;
                                }
                            }
                        }
                    }
                    if best_depth < min_clearance && best_depth > n_proj_min {
                        let shift = (min_clearance - best_depth).min(max_inset);
                        sm.vertices[vi].position = (p - n * shift).to_array();
                    }
                }
            }
        };

        if tuck_top || tuck_bra {
            tuck_pass(
                out,
                body_range.clone(),
                &|name| {
                    let is_top = name.starts_with("cloth_0_")
                        || name.starts_with("top_sub_0_")
                        || name.starts_with("top_sub_1_");
                    let is_bra = name.starts_with("cloth_2_");
                    (tuck_top && is_top) || (tuck_bra && is_bra)
                },
                &|bn| {
                    if tuck_top {
                        bn.contains("bust")
                            || bn.contains("spine")
                            || bn.contains("bnip")
                            || bn.contains("shoulder")
                            || bn.contains("arm")
                            || bn.contains("forearm")
                            || bn.contains("elbo")
                            || bn.contains("waist")
                    } else {
                        bn.contains("bust") || bn.contains("bnip")
                    }
                },
                0.0055 * char_scale,
                0.016 * char_scale,
                0.018 * char_scale,
                false,
                0.30,
            );
        }

        if tuck_panst || tuck_socks {
            tuck_pass(
                out,
                body_range,
                &|name| {
                    (tuck_panst && name.starts_with("cloth_5_"))
                        || (tuck_socks && name.starts_with("cloth_6_"))
                },
                &|bn| {
                    bn.contains("thigh")
                        || bn.contains("leg")
                        || bn.contains("knee")
                        || bn.contains("foot")
                        || bn.contains("toes")
                        || (tuck_panst && (bn.contains("siri") || bn.contains("waist02")))
                },
                0.0040 * char_scale,
                0.011 * char_scale,
                0.022 * char_scale,
                true,
                0.22,
            );
        }
    }

    /// Tuck lower skirt/bottom vertices (`cloth_1_*`) slightly inside covering opaque outer tops
    /// (`cloth_0_*` / `top_sub_0_*` / `top_sub_1_*`) so DynamicBone flare never pokes through blazers or coats.
    fn tuck_skirt_under_outer_top(
        out: &mut [RenderSubmesh],
        clothes_start: usize,
        char_scale: f32,
    ) {
        Self::tuck_skirt_under_outer_top_at(out, clothes_start, char_scale, Vec2::ZERO);
    }

    fn tuck_skirt_under_outer_top_at(
        out: &mut [RenderSubmesh],
        clothes_start: usize,
        char_scale: f32,
        hips_xz: Vec2,
    ) {
        let mut sk_min = Vec3::splat(f32::INFINITY);
        let mut sk_max = Vec3::splat(f32::NEG_INFINITY);
        let mut has_skirt = false;
        for sm in &out[clothes_start..] {
            if !sm.transparent_overlay && sm.kind == 0 && sm.name.starts_with("cloth_1_") {
                has_skirt = true;
                for v in &sm.vertices {
                    let p = Vec3::from(v.position);
                    sk_min = sk_min.min(p);
                    sk_max = sk_max.max(p);
                }
            }
        }
        if !has_skirt {
            return;
        }
        let cell = 0.055 * char_scale;
        let inv_cell = 1.0 / cell;
        let min_clearance = 0.004 * char_scale;
        let full_tan = 0.026 * char_scale;
        let fade_tan = 0.036 * char_scale;
        let fade_tan2 = fade_tan * fade_tan;
        let full_out = 0.045 * char_scale;
        let fade_out = 0.062 * char_scale;
        let max_inset = 0.050 * char_scale;
        // Only index outer-top points whose Y overlaps the skirt's vertical range (+ margin)!
        let sk_y_min = sk_min.y - cell;
        let sk_y_max = sk_max.y + cell;

        let mut raw_pts: Vec<(Vec3, Vec3)> = Vec::new();
        let mut bb_min = Vec3::splat(f32::INFINITY);
        let mut bb_max = Vec3::splat(f32::NEG_INFINITY);
        for sm in &out[clothes_start..] {
            if sm.transparent_overlay || sm.kind != 0 {
                continue;
            }
            if !(sm.name.starts_with("cloth_0_")
                || sm.name.starts_with("top_sub_0_")
                || sm.name.starts_with("top_sub_1_"))
                || Self::is_cloth0_bot_mesh(&sm.name.to_ascii_lowercase())
            {
                continue;
            }
            let mut push_pt = |p: Vec3, n: Vec3| {
                if p.y < sk_y_min || p.y > sk_y_max {
                    return;
                }
                let n_len = n.length();
                let rad_xz = Vec2::new(p.x - hips_xz.x, p.z - hips_xz.y);
                if n_len < 1e-4
                    || n.y <= -0.35 * n_len
                    || rad_xz.dot(Vec2::new(n.x, n.z)) <= 0.10 * n_len * rad_xz.length()
                {
                    return;
                }
                bb_min = bb_min.min(p);
                bb_max = bb_max.max(p);
                raw_pts.push((p, n));
            };
            for v in &sm.vertices {
                push_pt(Vec3::from(v.position), Vec3::from(v.normal).normalize_or_zero());
            }
            for tri in sm.indices.chunks_exact(3) {
                let (a, b, c) = (&sm.vertices[tri[0] as usize], &sm.vertices[tri[1] as usize], &sm.vertices[tri[2] as usize]);
                let (pa, pb, pc) = (Vec3::from(a.position), Vec3::from(b.position), Vec3::from(c.position));
                let max_y = pa.y.max(pb.y).max(pc.y);
                let min_y = pa.y.min(pb.y).min(pc.y);
                if max_y < sk_y_min || min_y > sk_y_max {
                    continue;
                }
                let (na, nb, nc) = (Vec3::from(a.normal), Vec3::from(b.normal), Vec3::from(c.normal));
                push_pt((pa + pb + pc) / 3.0, (na + nb + nc).normalize_or_zero());
                push_pt((pa + pb) * 0.5, (na + nb).normalize_or_zero());
                push_pt((pb + pc) * 0.5, (nb + nc).normalize_or_zero());
                push_pt((pc + pa) * 0.5, (nc + na).normalize_or_zero());
            }
        }
        if raw_pts.is_empty() {
            return;
        }
        let g_min_x = (bb_min.x * inv_cell).floor() as i32;
        let g_min_y = (bb_min.y * inv_cell).floor() as i32;
        let g_min_z = (bb_min.z * inv_cell).floor() as i32;
        let nx = (((bb_max.x * inv_cell).floor() as i32 - g_min_x + 1).max(1) as usize).min(128);
        let ny = (((bb_max.y * inv_cell).floor() as i32 - g_min_y + 1).max(1) as usize).min(128);
        let nz = (((bb_max.z * inv_cell).floor() as i32 - g_min_z + 1).max(1) as usize).min(128);
        let total_cells = nx * ny * nz;
        let mut counts = vec![0u32; total_cells + 1];
        for &(p, _) in &raw_pts {
            let ix = ((p.x * inv_cell).floor() as i32 - g_min_x).clamp(0, nx as i32 - 1) as usize;
            let iy = ((p.y * inv_cell).floor() as i32 - g_min_y).clamp(0, ny as i32 - 1) as usize;
            let iz = ((p.z * inv_cell).floor() as i32 - g_min_z).clamp(0, nz as i32 - 1) as usize;
            counts[(ix * ny + iy) * nz + iz + 1] += 1;
        }
        for i in 1..=total_cells {
            counts[i] += counts[i - 1];
        }
        let mut cursor = counts[..total_cells].to_vec();
        let mut sorted_pts = vec![(Vec3::ZERO, Vec3::ZERO); raw_pts.len()];
        for &(p, n) in &raw_pts {
            let ix = ((p.x * inv_cell).floor() as i32 - g_min_x).clamp(0, nx as i32 - 1) as usize;
            let iy = ((p.y * inv_cell).floor() as i32 - g_min_y).clamp(0, ny as i32 - 1) as usize;
            let iz = ((p.z * inv_cell).floor() as i32 - g_min_z).clamp(0, nz as i32 - 1) as usize;
            let cidx = (ix * ny + iy) * nz + iz;
            let dst = cursor[cidx] as usize;
            cursor[cidx] += 1;
            sorted_pts[dst] = (p, n);
        }

        let query_min = bb_min - Vec3::splat(cell);
        let query_max = bb_max + Vec3::splat(cell);
        for sm in &mut out[clothes_start..] {
            if sm.transparent_overlay || sm.kind != 0 || !sm.name.starts_with("cloth_1_") {
                continue;
            }
            for v in &mut sm.vertices {
                let p = Vec3::from(v.position);
                if p.x < query_min.x
                    || p.x > query_max.x
                    || p.y < query_min.y
                    || p.y > query_max.y
                    || p.z < query_min.z
                    || p.z > query_max.z
                {
                    continue;
                }
                let gx = (p.x * inv_cell).floor() as i32 - g_min_x;
                let gy = (p.y * inv_cell).floor() as i32 - g_min_y;
                let gz = (p.z * inv_cell).floor() as i32 - g_min_z;
                let x0 = (gx - 1).max(0) as usize;
                let x1 = (gx + 1).min(nx as i32 - 1);
                let y0 = (gy - 1).max(0) as usize;
                let y1 = (gy + 1).min(ny as i32 - 1);
                let z0 = (gz - 1).max(0) as usize;
                let z1 = (gz + 1).min(nz as i32 - 1);
                if x1 < x0 as i32 || y1 < y0 as i32 || z1 < z0 as i32 {
                    continue;
                }
                let mut best_nq = Vec3::ZERO;
                let mut best_shift = 0.0f32;
                for ix in x0..=(x1 as usize) {
                    let x_off = ix * ny;
                    for iy in y0..=(y1 as usize) {
                        let xy_off = (x_off + iy) * nz;
                        let start = counts[xy_off + z0] as usize;
                        let end = counts[xy_off + (z1 as usize) + 1] as usize;
                        for &(q, nq) in &sorted_pts[start..end] {
                            let d = p - q;
                            let out_dist = d.dot(nq);
                            if out_dist <= -min_clearance || out_dist >= fade_out {
                                continue;
                            }
                            let tan2 = (d - nq * out_dist).length_squared();
                            if tan2 >= fade_tan2 {
                                continue;
                            }
                            // Full tuck inside `[0..full_tan]` x `[0..full_out]`, with smooth C0
                            // falloff to 0 over `[full..fade]` so animated poses never snap/jitter!
                            let tan_d = tan2.sqrt();
                            let tan_fade = if tan_d <= full_tan {
                                1.0
                            } else {
                                ((fade_tan - tan_d) / (fade_tan - full_tan).max(1e-6)).clamp(0.0, 1.0)
                            };
                            let out_fade = if out_dist <= full_out {
                                1.0
                            } else {
                                ((fade_out - out_dist) / (fade_out - full_out).max(1e-6)).clamp(0.0, 1.0)
                            };
                            let eff_shift = (out_dist + min_clearance) * tan_fade * out_fade;
                            if eff_shift > best_shift {
                                best_shift = eff_shift;
                                best_nq = nq;
                            }
                        }
                    }
                }
                if best_shift > 1e-5 {
                    let shift = best_shift.min(max_inset);
                    v.position = (p - best_nq * shift).to_array();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{BasePaths, ExtractResponse, PartPaths};
    use crate::card::load_card;
    use std::path::Path;

    #[test]
    fn loads_and_skins_cached_assets_if_present() {
        let card_p = Path::new("Lazy.png");
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        if !card_p.exists() || !base_meta.exists() || !base_bin.exists() {
            return;
        }
        let card = load_card(card_p).unwrap();
        let mut parts = HashMap::new();
        for (slot, key) in [("hair_0", "cat101_7"), ("hair_1", "cat102_6"), ("cloth_1", "cat106_4")] {
            let m = format!("cache/parts/{key}.json");
            let b = format!("cache/parts/{key}.bin");
            if Path::new(&m).exists() && Path::new(&b).exists() {
                parts.insert(
                    slot.to_string(),
                    PartPaths {
                        key: key.to_string(),
                        meta: m,
                        bin: b,
                        hide_bot: false,
                    },
                );
            }
        }
        let resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts,
            textures: HashMap::new(),
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        let rig = RigAssets::load_from_response(&resp).expect("RigAssets should load");
        assert!(!rig.base.body_meshes.is_empty());
        assert!(!rig.base.head_meshes.is_empty());
        let pose = PoseParams {
            pose_idx: 0,
            animate: false,
            enable_breast_physics: true,
            enable_hair_physics: true,
            time: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            eye_look_yaw: 0.0,
            eye_look_pitch: 0.0,
            eye_open: 1.0,
            mouth_open: 0.0,
            eyebrow_ptn: 0,
            eyes_ptn: 0,
            mouth_ptn: 0,
..Default::default()
        };
        let submeshes = rig.build_render_meshes(&card, 0, &[0; 9], true, 1, true, true, &pose, &HashMap::new());
        assert!(submeshes.len() >= 10);
        for sm in &submeshes {
            assert!(!sm.vertices.is_empty());
            assert!(!sm.indices.is_empty());
            let mut min_y = f32::MAX;
            let mut max_y = f32::MIN;
            for v in &sm.vertices {
                min_y = min_y.min(v.position[1]);
                max_y = max_y.max(v.position[1]);
            }
            if sm.name == "o_body_a" {
                assert!(min_y >= -0.05 && max_y < 1.80, "body y out of range: [{min_y}, {max_y}]");
            }
            if sm.name.starts_with("hair_") {
                assert!(min_y > 1.0 && max_y < 1.9, "hair {} y out of range: [{min_y}, {max_y}]", sm.name);
                assert!(sm.mask_tex_path.is_some(), "hair {} missing _ColorMask", sm.name);
                assert!(sm.detail_tex_path.is_some(), "hair {} missing _DetailMask", sm.name);
            }
            for opt_path in [
                &sm.main_tex_path,
                &sm.mask_tex_path,
                &sm.detail_tex_path,
                &sm.alpha_mask_path,
                &sm.overlay_tex_path,
            ] {
                if let Some(p) = opt_path {
                    let tp = Path::new(p);
                    assert!(tp.is_absolute(), "texture path for {} should be absolute: {}", sm.name, p);
                    assert!(tp.exists(), "texture path for {} missing on disk: {}", sm.name, p);
                }
            }
        }
    }

    #[test]
    fn dynamic_bone_prevents_butt_skirt_clipping_and_overlay_flags_work() {
        let earth_p = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Anon11\Earth-chan Round.png");
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        if !earth_p.exists() || !base_meta.exists() || !base_bin.exists() {
            return;
        }
        let card = load_card(earth_p).unwrap();
        let mut parts = HashMap::new();
        for (slot, key) in [("cloth_1", "cat106_4"), ("cloth_0", "cat105_216")] {
            let m = format!("cache/parts/{key}.json");
            let b = format!("cache/parts/{key}.bin");
            if Path::new(&m).exists() && Path::new(&b).exists() {
                parts.insert(slot.to_string(), PartPaths { key: key.to_string(), meta: m, bin: b, hide_bot: false });
            }
        }
        if parts.len() < 2 {
            return;
        }
        let resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts,
            textures: HashMap::new(),
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        let rig = RigAssets::load_from_response(&resp).unwrap();
        assert!(!rig.base.colliders.is_empty(), "base colliders should load");
        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: true, enable_hair_physics: true, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };
        let mut solver = DynamicBoneSolver::default();
        let submeshes = rig.build_render_meshes_with_solver(
            &card, 5, &[0; 9], true, 1, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
        );
        let body = submeshes.iter().find(|s| s.name == "o_body_a").unwrap();
        let skirt = submeshes.iter().find(|s| s.name.contains("o_bot_skirt01")).unwrap();
        let china = submeshes.iter().find(|s| s.name.contains("cf_o_bot_china_d") && !s.name.ends_with("_g") && !s.name.ends_with("_ura")).unwrap();
        let china_g = submeshes.iter().find(|s| s.name.contains("cf_o_bot_china_d_g")).unwrap();
        assert!(china_g.transparent_overlay, "cf_o_bot_china_d_g must be transparent_overlay");

        let back_z = |verts: &[GpuVertex]| -> f32 {
            verts.iter()
                .filter(|v| v.position[1] >= 0.74 && v.position[1] <= 0.94 && v.position[0].abs() < 0.14 && v.position[2] < -0.04)
                .map(|v| v.position[2])
                .fold(f32::MAX, f32::min)
        };
        let lobe_z = |verts: &[GpuVertex]| -> f32 {
            verts.iter()
                .filter(|v| v.position[1] >= 0.74 && v.position[1] <= 0.94 && (0.05..=0.14).contains(&v.position[0].abs()) && v.position[2] < -0.04)
                .map(|v| v.position[2])
                .fold(f32::MAX, f32::min)
        };
        let body_z = back_z(&body.vertices);
        let skirt_z = back_z(&skirt.vertices);
        let china_z = back_z(&china.vertices);
        let body_lz = lobe_z(&body.vertices);
        let skirt_lz = lobe_z(&skirt.vertices);
        let china_lz = lobe_z(&china.vertices);
        eprintln!("Butt clearance center: body={body_z:.4}, skirt={skirt_z:.4}, china={china_z:.4}; lobes: body={body_lz:.4}, skirt={skirt_lz:.4}, china={china_lz:.4}");
        // Exact triangle check: for every posterior butt vertex of body, find minimum Z of cloth triangles covering (bx, by)
        let tri_back_poke = |cloth: &RenderSubmesh| -> (f32, [f32; 3], [f32; 3]) {
            let mut max_poke = -1.0f32;
            let mut best_b = [0.0f32; 3];
            let mut best_c = [0.0f32; 3];
            for v in &body.vertices {
                let [bx, by, bz] = v.position;
                if !(0.76..=0.98).contains(&by) || bx.abs() > 0.14 || bz >= -0.06 {
                    continue;
                }
                for tri in cloth.indices.chunks_exact(3) {
                    let a = cloth.vertices[tri[0] as usize].position;
                    let b = cloth.vertices[tri[1] as usize].position;
                    let c = cloth.vertices[tri[2] as usize].position;
                    if a[2] > -0.02 && b[2] > -0.02 && c[2] > -0.02 { continue; }
                    // 2D barycentric in XY
                    let v0x = b[0] - a[0]; let v0y = b[1] - a[1];
                    let v1x = c[0] - a[0]; let v1y = c[1] - a[1];
                    let v2x = bx - a[0];   let v2y = by - a[1];
                    let den = v0x * v1y - v1x * v0y;
                    if den.abs() < 1e-8 { continue; }
                    let u = (v2x * v1y - v1x * v2y) / den;
                    let w = (v0x * v2y - v2x * v0y) / den;
                    let t = 1.0 - u - w;
                    if u >= -0.01 && w >= -0.01 && t >= -0.01 {
                        let cz = t * a[2] + u * b[2] + w * c[2];
                        let poke = cz - bz;
                        if poke > max_poke {
                            max_poke = poke;
                            best_b = v.position;
                            best_c = [bx, by, cz];
                        }
                    }
                }
            }
            (max_poke, best_b, best_c)
        };
        let (sp, sb, sc) = tri_back_poke(skirt);
        let (cp, cb, cc) = tri_back_poke(china);
        let front_max_z = |verts: &[GpuVertex]| -> f32 {
            verts.iter().filter(|v| v.position[1] < 1.05 && v.position[0].abs() < 0.08).map(|v| v.position[2]).fold(f32::MIN, f32::max)
        };
        let hem_back_z = |verts: &[GpuVertex]| -> f32 {
            verts.iter().filter(|v| v.position[1] < 0.80 && v.position[0].abs() < 0.12).map(|v| v.position[2]).fold(f32::MAX, f32::min)
        };
        eprintln!("Triangle butt poke: skirt={sp:.4}m body={sb:?} cloth={sc:?} | china={cp:.4}m body={cb:?} cloth={cc:?}");
        eprintln!("Drape bounds: skirt front={:.4} back_hem={:.4} | china front={:.4} back_hem={:.4}",
            front_max_z(&skirt.vertices), hem_back_z(&skirt.vertices),
            front_max_z(&china.vertices), hem_back_z(&china.vertices));
        assert!(sp < 0.0, "skirt must clear butt triangles (poke={sp:.4})");
        assert!(cp < 0.0, "china dress must clear butt triangles (poke={cp:.4})");
        assert!(skirt_z < body_z && skirt_lz < body_lz, "skirt should clear butt center & lobes");
        assert!(china_z < body_z && china_lz < body_lz, "china dress should clear butt center & lobes");
        assert!(rig.slot_has_part(1, 1), "Bottom slot should be active on Kind=4 China Dress");
        assert!(rig.slot_has_shift(1, 1), "Bottom slot should expose Shift on Kind=4 China Dress");

        // Verify Top: Shift + Bottom: On keeps cf_o_bot_china_d long while opening chest (cf_o_top_china_n_01)
        let mut st_top_shift = [0u8; 9];
        st_top_shift[0] = 1;
        let sub_shift = rig.build_render_meshes_with_solver(
            &card, 5, &st_top_shift, true, 1, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
        );
        assert!(sub_shift.iter().any(|s| s.name.contains("cf_o_top_china_n_01")), "Top shift should open chest");
        assert!(sub_shift.iter().any(|s| s.name.ends_with("cf_o_bot_china_d")), "Bottom On should keep full China skirt");
        assert!(!sub_shift.iter().any(|s| s.name.contains("cf_o_bot_china_n_01")), "Top shift must not lift Bottom skirt");
    }

    #[test]
    fn pushup_nipples_and_breast_physics_work() {
        let earth_p = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Anon11\Earth-chan Round.png");
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        if !earth_p.exists() || !base_meta.exists() || !base_bin.exists() {
            return;
        }
        let mut card = load_card(earth_p).unwrap();
        let mut parts = HashMap::new();
        for (slot, key) in [("cloth_2", "cat107_0"), ("cloth_0", "cat105_216")] {
            let m = format!("cache/parts/{key}.json");
            let b = format!("cache/parts/{key}.bin");
            if Path::new(&m).exists() && Path::new(&b).exists() {
                parts.insert(slot.to_string(), PartPaths { key: key.to_string(), meta: m, bin: b, hide_bot: false });
            }
        }
        let mut textures = HashMap::new();
        let nip_tex = "cache/textures/cw_t_nip_003.png";
        if Path::new(nip_tex).exists() {
            textures.insert("nip".to_string(), nip_tex.to_string());
        }
        let resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts,
            textures,
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        let rig = RigAssets::load_from_response(&resp).unwrap();
        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: true, enable_hair_physics: true, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };
        let mut solver = DynamicBoneSolver::default();

        // 1. Check Pushup active (coord 0, bra/top on) vs Pushup off (Naked)
        if rig.slot_has_part(2, 1) {
            let on_state = rig.effective_bust_state(&card, 0, &[0; 9], 1);
            let naked_state = rig.effective_bust_state(&card, 0, &[3; 9], 1);
            assert!(on_state.pushup_active, "Bra[0] Pushup should be active when clothed");
            assert!(!naked_state.pushup_active, "Pushup should deactivate when naked");
            assert!(
                on_state.sliders.vertical_position > naked_state.sliders.vertical_position,
                "Pushup should lift vertical_position ({} vs {})",
                on_state.sliders.vertical_position,
                naked_state.sliders.vertical_position
            );
            assert!(
                on_state.sliders.horizontal_position < naked_state.sliders.horizontal_position,
                "Pushup should bring breasts together"
            );
        }

        // 2. Check Nipple texture/tint/areola parameters attached to o_body_a
        let submeshes = rig.build_render_meshes_with_solver(
            &card, 0, &[3; 9], true, 1, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
        );
        let body = submeshes.iter().find(|s| s.name == "o_body_a").unwrap();
        assert!((body.extra2[2] - 2.0).abs() < 0.01, "o_body_a body marker flag expected");
        assert!((body.color4[0] - card.custom.body.nip_color[0]).abs() < 0.01);
        if Path::new(nip_tex).exists() {
            assert_eq!(body.overlay_tex_path.as_deref(), Some(nip_tex));
        }

        // 3. Check Breast Physics impulse displacement & recovery when spinning/braless
        card.pushup.bra.clear();
        card.pushup.top.clear();
        assert!(solver.is_settled());
        solver.add_breast_impulse(32.0, -18.0);
        assert!(!solver.is_settled(), "Spin impulse must wake breast physics");
        let _ = rig.build_render_meshes_with_solver(
            &card, 0, &[3; 9], true, 1, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
        );
        let max_rot = solver.breast_pos[0].length();
        assert!(max_rot > 0.0005, "Breast spring must displace on spin (got {max_rot})");
        for _ in 0..240 {
            let _ = rig.build_render_meshes_with_solver(
                &card, 0, &[3; 9], true, 1, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
            );
        }
        assert!(solver.is_settled(), "Breast spring should settle cleanly after ~4s");
    }

    #[test]
    fn hair_length_bones_and_glasses_transparency_work() {
        let bones = vec![
            BoneDef {
                name: "cf_J_hairF_s".to_string(),
                parent: -1,
                pos: [0.0, -0.13, 0.06],
                rot: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            },
        ];
        let lts = vec![HairLengthTarget {
            bone_idx: 0,
            base_length: -0.13,
            add_length: -0.06,
        }];
        let mut map0 = HashMap::new();
        RigAssets::eval_hair_bones(&bones, &lts, 0.0, Mat4::IDENTITY, &mut map0);
        let mut map1 = HashMap::new();
        RigAssets::eval_hair_bones(&bones, &lts, 1.0, Mat4::IDENTITY, &mut map1);
        let y0 = map0["cf_J_hairF_s"].to_scale_rotation_translation().2.y;
        let y1 = map1["cf_J_hairF_s"].to_scale_rotation_translation().2.y;
        assert!((y0 - (-0.13)).abs() < 1e-4);
        assert!((y1 - (-0.19)).abs() < 1e-4, "Hair length should shift bone down -Y (got {y1})");
    }

    #[test]
    fn hair_static_ornament_and_glasses_lens_are_handled_correctly() {
        let card_p = Path::new("Lazy.png");
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        if !card_p.exists() || !base_meta.exists() || !base_bin.exists() {
            return;
        }
        let mut card = load_card(card_p).unwrap();
        let mut parts = HashMap::new();
        for (slot, key) in [
            ("hair_0", "cat101_13"),
            ("top_sub_0", "cat210_0"),
            ("acc_0", "cat123_22"),
        ] {
            let m = format!("cache/parts/{key}.json");
            let b = format!("cache/parts/{key}.bin");
            if Path::new(&m).exists() && Path::new(&b).exists() {
                parts.insert(
                    slot.to_string(),
                    PartPaths {
                        key: key.to_string(),
                        meta: m,
                        bin: b,
                        hide_bot: false,
                    },
                );
            }
        }
        if !parts.contains_key("hair_0") {
            return;
        }
        let cat = Path::new("cache/catalog.json");
        card.coordinates[0].parts[0].id = 2;
        card.coordinates[0].accessories.clear();
        card.coordinates[0].accessories.push(crate::card::AccessoryPart {
            acc_type: 123,
            id: 22,
            parent_key: "a_n_megane".to_string(),
            add_move: [[0.0; 3], [0.0; 3], [1.0; 3]],
            add_move2: [[0.0; 3], [0.0; 3], [1.0; 3]],
            color: [[1.0, 1.0, 1.0, 1.0]; 4],
            hide_category: 0,
            no_shake: false,
        });
        let resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts,
            textures: HashMap::new(),
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        let rig = RigAssets::load_from_response(&resp).unwrap();
        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: true, enable_hair_physics: true, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };
        let mut solver = DynamicBoneSolver::default();
        let submeshes = rig.build_render_meshes_with_solver(
            &card, 0, &[0; 9], true, 0, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
        );
        if let Some(ribon) = submeshes.iter().find(|s| s.name.contains("cf_acs_11_b_ribon_00")) {
            let cy: f32 = ribon.vertices.iter().map(|v| v.position[1]).sum::<f32>() / ribon.vertices.len() as f32;
            assert!(cy < 1.66, "Ponytail ribbon must sit on hair (~1.45-1.60), not float high above head (got {cy})");
        }
        if let Some(lens) = submeshes.iter().find(|s| s.name.contains("lrns") || s.name.contains("lens")) {
            assert_eq!(lens.kind, 8, "Glasses lens must use glass shader kind 8");
            assert!(lens.transparent_overlay, "Glasses lens must render as transparent_overlay");
        }
    }

    #[test]
    fn skirt_zero_offset_bones_kcox_and_hide_bot_work() {
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        let m14_m = Path::new("cache/parts/mod_105_4f4338b70f79_79.json");
        let m14_b = Path::new("cache/parts/mod_105_4f4338b70f79_79.bin");
        let sk_m = Path::new("cache/parts/cat106_11.json");
        let sk_b = Path::new("cache/parts/cat106_11.bin");
        let card_p = Path::new("Lazy.png");
        if !base_meta.exists() || !base_bin.exists() || !card_p.exists() || !m14_m.exists() || !m14_b.exists() {
            return;
        }
        let mut card = load_card(card_p).unwrap();
        card.coordinates[0].parts[0].id = 79;
        card.coordinates[0].parts[1].id = 11;
        let mut parts = HashMap::new();
        parts.insert(
            "cloth_0".to_string(),
            PartPaths {
                key: "mod_105_4f4338b70f79_79".to_string(),
                meta: m14_m.to_string_lossy().into_owned(),
                bin: m14_b.to_string_lossy().into_owned(),
                hide_bot: true,
            },
        );
        if sk_m.exists() && sk_b.exists() {
            parts.insert(
                "cloth_1".to_string(),
                PartPaths {
                    key: "cat106_11".to_string(),
                    meta: sk_m.to_string_lossy().into_owned(),
                    bin: sk_b.to_string_lossy().into_owned(),
                    hide_bot: false,
                },
            );
        }
        let resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts,
            textures: HashMap::new(),
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        let rig = RigAssets::load_from_response(&resp).unwrap();
        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: false, enable_hair_physics: true, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };
        let mut solver = DynamicBoneSolver::default();
        solver.add_breast_impulse(30.0, 20.0);
        let mut submeshes = Vec::new();
        for _ in 0..30 {
            submeshes = rig.build_render_meshes_with_solver(
                &card, 0, &[0; 9], true, 0, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
            );
        }
        assert!(solver.breast_pos[0].length_squared() < 1e-9, "Disabled breast physics must stay zero");
        assert!(
            !submeshes.iter().any(|s| s.name.starts_with("cloth_1_")),
            "hide_bot=true must hide cloth_1 skirt under one-piece dress"
        );
        let cloth0 = submeshes.iter().find(|s| s.name.starts_with("cloth_0_")).unwrap();
        let min_y = cloth0.vertices.iter().map(|v| v.position[1]).fold(f32::MAX, f32::min);
        assert!(min_y > 0.3, "Skirt/uniform vertices must not stretch down through floor (min_y={min_y})");

        let merch = Path::new(r"e:\koikatsu\userdata\chara\female\[betterrepack]\ec br chan\br-chan merch.png");
        if merch.exists() {
            let mut mcard = load_card(merch).unwrap();
            let _ = mcard.ensure_me_textures_cached(Path::new("cache"));
            assert!(!mcard.kcox_cached_paths.is_empty(), "KCOX overlays should parse and cache");
            let req = crate::backend::build_request(&mcard, 0, 1);
            assert!(req.sub_part_mods[0].is_some(), "ClothesJacketSubA must resolve modded sub_part");
            assert_eq!(mcard.custom.face.detail_id, 0);
            let mut msolver = DynamicBoneSolver::default();
            let mmeshes = rig.build_render_meshes_with_solver(
                &mcard, 0, &[0; 9], true, 0, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut msolver,
            );
            let face = mmeshes.iter().find(|s| s.name == "cf_O_face").unwrap();
            assert!(face.detail_tex_path.is_none(), "detail_id=0 must not bind cf_face_00_md as face detail mask");
        }
    }

    #[test]
    fn ksox_faceover_alpha_layers_folder_filter_and_pirate_skirt_work() {
        // 1. Workspace subfolder filter must omit non-card directories like src, target, cache
        let ws_cards = vec![crate::db::CardEntry {
            path: Path::new("Lazy.png").to_path_buf(),
            path_key: "lazy.png".to_string(),
            rel_dir: String::new(),
            dir_parts: Vec::new(),
            name: "Terauchi Emi".to_string(),
            alias: String::new(),
            nickname: String::new(),
            traits: Vec::new(),
            user_tags: Vec::new(),
            thumb_png: Vec::new(),
            hair_rgb: -1,
            eye_rgb: -1,
            eye_rgb_r: -1,
            bust_size: -1.0,
            clothes_count: -1,
            acc_count: -1,
        }];
        let tiles = crate::db::list_direct_subfolders(Path::new("."), "", &ws_cards, &[]);
        assert!(
            tiles.iter().all(|t| !matches!(t.name.as_str(), "src" | "target" | "cache" | "assets" | "python") && t.card_count > 0),
            "Project folders with 0 cards must be hidden: {tiles:?}"
        );

        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        let m14_m = Path::new("cache/parts/mod_105_4f4338b70f79_79.json");
        let m14_b = Path::new("cache/parts/mod_105_4f4338b70f79_79.bin");
        let sk_m = Path::new("cache/parts/cat106_11.json");
        let sk_b = Path::new("cache/parts/cat106_11.bin");
        if !base_meta.exists() || !base_bin.exists() || !cat.exists() || !m14_m.exists() || !sk_m.exists() {
            return;
        }

        // 2. KSOX FaceOver tears on BR-Chan Halloween.png + alpha_layer order
        let halloween = Path::new(r"e:\koikatsu\userdata\chara\female\[betterrepack]\ec br chan\br-chan halloween.png");
        let fallback_card = Path::new("Lazy.png");
        let card_for_skirt = if Path::new(r"e:\koikatsu\userdata\chara\female\[betterrepack]\koikatsu\br-chan pirate (blue).png").exists() {
            Path::new(r"e:\koikatsu\userdata\chara\female\[betterrepack]\koikatsu\br-chan pirate (blue).png")
        } else {
            fallback_card
        };
        if !card_for_skirt.exists() {
            return;
        }

        let mut parts = HashMap::new();
        parts.insert(
            "cloth_0".to_string(),
            PartPaths {
                key: "mod_105_4f4338b70f79_79".to_string(),
                meta: m14_m.to_string_lossy().into_owned(),
                bin: m14_b.to_string_lossy().into_owned(),
                hide_bot: false,
            },
        );
        parts.insert(
            "cloth_1".to_string(),
            PartPaths {
                key: "cat106_11".to_string(),
                meta: sk_m.to_string_lossy().into_owned(),
                bin: sk_b.to_string_lossy().into_owned(),
                hide_bot: false,
            },
        );
        let resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts,
            textures: HashMap::new(),
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        let rig = RigAssets::load_from_response(&resp).unwrap();
        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: false, enable_hair_physics: true, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };

        if halloween.exists() {
            let mut hcard = load_card(halloween).unwrap();
            let _ = hcard.ensure_me_textures_cached(Path::new("cache"));
            assert!(
                hcard.ksox_cached_paths.contains_key("faceover"),
                "BR-Chan Halloween must cache FaceOver KSOX texture: {:?}",
                hcard.ksox_cached_paths
            );
            let mut hsolver = DynamicBoneSolver::default();
            let hmeshes = rig.build_render_meshes_with_solver(
                &hcard, 0, &[0; 9], true, 0, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut hsolver,
            );
            let face_ov = hmeshes.iter().find(|s| s.name == "ksox_face_overlay").expect("ksox_face_overlay submesh must be built for FaceOver");
            assert_eq!(face_ov.alpha_layer, 0);
        }

        // 3. Combined top (partial cf_d_sk_01..07) + bottom tennis skirt (cf_j_sk_00..07):
        // check alpha layers, even front hem, and zero glute poke-through
        let mut scard = load_card(card_for_skirt).unwrap();
        scard.coordinates[0].parts[0].id = 79;
        scard.coordinates[0].parts[1].id = 11;
        let mut solver = DynamicBoneSolver::default();
        let mut submeshes = Vec::new();
        for _ in 0..60 {
            submeshes = rig.build_render_meshes_with_solver(
                &scard, 0, &[0; 9], true, 0, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
            );
        }
        let body = submeshes.iter().find(|s| s.name == "o_body_a").unwrap();
        let top = submeshes.iter().find(|s| s.name.starts_with("cloth_0_")).unwrap();
        let skirt = submeshes.iter().find(|s| s.name.contains("cf_o_bot_tennis_d")).unwrap();
        assert_eq!(top.alpha_layer, 4);
        assert_eq!(skirt.alpha_layer, 3);

        // Front hem (z > 0.05) should not have jagged 5cm+ lifted pleat jumps
        let front_hem_ys: Vec<f32> = skirt
            .vertices
            .iter()
            .filter(|v| v.position[2] > 0.04 && v.position[1] < 0.90)
            .map(|v| v.position[1])
            .collect();
        let f_min = front_hem_ys.iter().copied().fold(f32::MAX, f32::min);
        // Back butt clearance: for each rear glute vertex (y in 0.85..1.10, z < -0.06), find min Z of rear skirt triangles covering (bx, by)
        let mut max_poke = -1.0f32;
        let mut best_b = [0.0f32; 3];
        let mut best_c = [0.0f32; 3];
        for v in &body.vertices {
            let [bx, by, bz] = v.position;
            if !(0.85..=1.10).contains(&by) || bx.abs() > 0.14 || bz >= -0.06 {
                continue;
            }
            let mut min_cz = f32::MAX;
            for tri in skirt.indices.chunks_exact(3) {
                let a = skirt.vertices[tri[0] as usize].position;
                let b = skirt.vertices[tri[1] as usize].position;
                let c = skirt.vertices[tri[2] as usize].position;
                if a[2] > -0.02 || b[2] > -0.02 || c[2] > -0.02 { continue; }
                let v0x = b[0] - a[0]; let v0y = b[1] - a[1];
                let v1x = c[0] - a[0]; let v1y = c[1] - a[1];
                let v2x = bx - a[0];   let v2y = by - a[1];
                let den = v0x * v1y - v1x * v0y;
                if den.abs() < 1e-8 { continue; }
                let u = (v2x * v1y - v1x * v2y) / den;
                let w = (v0x * v2y - v2x * v0y) / den;
                let t = 1.0 - u - w;
                if u >= -0.01 && w >= -0.01 && t >= -0.01 {
                    let cz = t * a[2] + u * b[2] + w * c[2];
                    if cz < min_cz {
                        min_cz = cz;
                    }
                }
            }
            if min_cz < f32::MAX {
                let poke = min_cz - bz;
                if poke > max_poke {
                    max_poke = poke;
                    best_b = v.position;
                    best_c = [bx, by, min_cz];
                }
            }
        }
        let hem_by_angle: Vec<(i32, f32, f32)> = (0..8)
            .map(|k| {
                let ang = (k as f32) * std::f32::consts::FRAC_PI_4;
                let (sx, sz) = (ang.sin(), ang.cos());
                let mut min_y = f32::MAX;
                let mut max_r = 0.0f32;
                for v in &skirt.vertices {
                    let vx = v.position[0];
                    let vz = v.position[2];
                    if vx * sx + vz * sz > 0.7 * (vx * vx + vz * vz).sqrt() && v.position[1] < min_y {
                        min_y = v.position[1];
                        max_r = (vx * vx + vz * vz).sqrt();
                    }
                }
                ((k as i32) * 45, min_y, max_r)
            })
            .collect();
        assert!((hem_by_angle[1].1 - hem_by_angle[7].1).abs() < 0.015, "Front-left and front-right hem heights must be symmetric: {hem_by_angle:?}");
        assert!((hem_by_angle[3].1 - hem_by_angle[5].1).abs() < 0.015, "Rear-left and rear-right hem heights must be symmetric: {hem_by_angle:?}");
        eprintln!("Pirate tennis skirt: front_min_y={f_min:.4}, max_butt_poke={max_poke:.4}, best_b={best_b:?}, best_c={best_c:?}, hem={hem_by_angle:?}");
        assert!(max_poke <= 0.0, "Rear butt must not poke through tennis skirt (max_poke={max_poke:.4})");
    }

    #[test]
    fn chibi_metrics_and_cached_rig_reuse() {
        let chibi_p = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Crox\Chibi_Shinmyoumaru_Sukuna.png");
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        if !chibi_p.exists() || !base_meta.exists() || !base_bin.exists() || !cat.exists() {
            return;
        }
        let card = load_card(chibi_p).unwrap();
        let resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts: HashMap::new(),
            textures: HashMap::new(),
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        let mut base_cache = None;
        let mut part_cache = HashMap::new();
        let rig1 = RigAssets::load_from_response_cached(&resp, &mut base_cache, &mut part_cache).unwrap();
        let rig2 = RigAssets::load_from_response_cached(&resp, &mut base_cache, &mut part_cache).unwrap();
        assert!(Arc::ptr_eq(&rig1.base, &rig2.base), "BaseRigAssets Arc should be reused across loads");

        let (head_y, height_ratio) = rig1.estimate_character_metrics(&card, 0);
        assert!(height_ratio < 0.55, "Chibi height_ratio should be < 0.55, got {height_ratio}");
        assert!(head_y < 0.85, "Chibi head_y should be < 0.85, got {head_y}");

        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: false, enable_hair_physics: false, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };
        let submeshes = rig1.build_render_meshes(&card, 0, &[0; 9], true, 1, false, false, &pose, &HashMap::new());
        let body = submeshes.iter().find(|s| s.name == "o_body_a").expect("o_body_a expected");
        let body_max_y = body.vertices.iter().map(|v| v.position[1]).fold(f32::MIN, f32::max);
        assert!(body_max_y < 0.85, "Chibi body max_y should be < 0.85, got {body_max_y}");
    }

    #[test]
    fn aigis_matcap_no_tint_and_blue_mary_eye_colors() {
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        if !base_meta.exists() || !base_bin.exists() || !cat.exists() {
            return;
        }
        let mut base_cache = None;
        let mut part_cache = HashMap::new();
        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: false, enable_hair_physics: false, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };

        let mary_p = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Crox\Blue_Mary.png");
        if mary_p.exists() {
            let mary = load_card(mary_p).unwrap();
            let resp = ExtractResponse {
                ok: true,
                seq: 0,
                base: BasePaths {
                    meta: base_meta.to_string_lossy().into_owned(),
                    bin: base_bin.to_string_lossy().into_owned(),
                },
                catalog: cat.to_string_lossy().into_owned(),
                parts: HashMap::new(),
                textures: HashMap::new(),
                warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
            };
            let rig = RigAssets::load_from_response_cached(&resp, &mut base_cache, &mut part_cache).unwrap();
            let submeshes = rig.build_render_meshes(&mary, 0, &[0; 9], true, 1, false, false, &pose, &HashMap::new());
            let eye_l = submeshes.iter().find(|s| s.name == "cf_Ohitomi_L02").expect("left iris expected");
            assert_eq!(eye_l.kind, 3);
            assert!(eye_l.base_color[2] > 0.7, "expected blue outer base_color on Blue Mary eye, got {:?}", eye_l.base_color);
        }

        let aigis_p = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Crox\Aigis.png");
        let hp_entry = std::fs::read_dir("cache/parts").ok().and_then(|rd| {
            rd.flatten().find_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("mod_") && name.ends_with("_8205625.json") {
                    let key = name.trim_end_matches(".json").to_string();
                    let json = format!("cache/parts/{key}.json");
                    let bin = format!("cache/parts/{key}.bin");
                    if Path::new(&bin).exists() {
                        Some((key, json, bin))
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
        });
        if aigis_p.exists() {
            if let Some((hp_key, hp_json, hp_bin)) = hp_entry {
                let aigis = load_card(aigis_p).unwrap();
                let slot_idx = aigis.coordinates[0]
                    .accessories
                    .iter()
                    .position(|a| a.acc_type > 120)
                    .unwrap_or(0);
                let mut parts = HashMap::new();
                parts.insert(
                    format!("acc_{slot_idx}"),
                    PartPaths { key: hp_key, meta: hp_json, bin: hp_bin, hide_bot: false },
                );
                let resp = ExtractResponse {
                    ok: true,
                    seq: 0,
                    base: BasePaths {
                        meta: base_meta.to_string_lossy().into_owned(),
                        bin: base_bin.to_string_lossy().into_owned(),
                    },
                    catalog: cat.to_string_lossy().into_owned(),
                    parts,
                    textures: HashMap::new(),
                    warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
                };
                let rig = RigAssets::load_from_response_cached(&resp, &mut base_cache, &mut part_cache).unwrap();
                let submeshes = rig.build_render_meshes(&aigis, 0, &[0; 9], true, 1, true, true, &pose, &HashMap::new());
                let acc_subs: Vec<_> = submeshes.iter().filter(|s| s.name.starts_with(&format!("acc_{slot_idx}_"))).collect();
                let gold = acc_subs.iter().find(|s| s.name.contains("band_gold")).expect("band_gold submesh expected");
                assert_eq!(gold.kind, 9, "band_gold should use MatCap kind 9");
                for sm in &acc_subs {
                    if sm.kind == 0 && sm.main_tex_path.is_some() && sm.mask_tex_path.is_none() {
                        assert_eq!(
                            sm.extra2[1], 0.0,
                            "mod accessory {} without _ColorMask must not tint _MainTex by ap.color[0]",
                            sm.name
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_dynamic_bone_tail_and_wing_stability() {
        let mk_bone = |name: &str, parent: i32, pos: [f32; 3]| BoneDef {
            name: name.to_string(),
            parent,
            pos,
            rot: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        };

        // 1. Demon tail with low damping near glute collider & variable frame dt
        let tail_bones = vec![
            mk_bone("tail_0", -1, [0.0, 0.90, -0.08]),
            mk_bone("tail_1", 0, [0.0, -0.05, -0.14]),
            mk_bone("tail_2", 1, [0.0, -0.08, -0.14]),
            mk_bone("tail_3", 2, [0.0, -0.10, -0.14]),
        ];
        let tail_db = DynamicBoneDef {
            root: "tail_0".to_string(),
            exclusions: Vec::new(),
            damping: 0.08,
            elasticity: 0.10,
            stiffness: 0.12,
            inert: 0.0,
            radius: 0.04,
            end_length: 1.0,
            end_offset: [0.0, 0.0, 0.0],
            gravity: [0.0, -0.004, 0.0],
            force: [0.0, 0.0, 0.0],
            freeze_axis: 0,
            radius_curve: Vec::new(),
        };
        let glute_collider = WorldCollider {
            bone: "cf_hit_siri_L".to_string(),
            p0: Vec3::new(0.0, 0.86, -0.12),
            p1: Vec3::new(0.0, 0.86, -0.12),
            radius: 0.11,
            is_capsule: false,
            bound: 0,
        };
        let mut solver = DynamicBoneSolver::default();
        let mut max_tip_delta = 0.0f32;
        let mut prev_tip = Vec3::ZERO;
        let dts = [0.011, 0.016, 0.023, 0.014, 0.020];
        for frame in 0..90 {
            let dt = dts[frame % dts.len()];
            let mut wm = HashMap::new();
            RigAssets::eval_part_bones(&tail_bones, Mat4::IDENTITY, &mut wm);
            solver.begin_frame();
            solver.step_chain("acc_tail", &tail_db, &tail_bones, &[glute_collider.clone()], &mut wm, dt, 0);
            solver.end_frame();
            let tip = wm["tail_3"].transform_point3(Vec3::ZERO);
            if frame > 60 {
                max_tip_delta = max_tip_delta.max(tip.distance(prev_tip));
            }
            prev_tip = tip;
        }
        assert!(
            max_tip_delta < 0.002,
            "demon tail tip must settle cleanly instead of vibrating (max delta = {max_tip_delta})"
        );

        // 2. Demon wing branched chain: 1.5cm stubs j_L_04/j_L_05 under j_L_03 driving 0.45m ribs
        let wing_bones = vec![
            mk_bone("j_L_03", -1, [-0.08, 1.15, -0.06]),
            mk_bone("j_L_04", 0, [-0.015, 0.0, 0.0]),
            mk_bone("wL4", 1, [-0.30, 0.30, -0.10]),
            mk_bone("j_L_05", 0, [0.0, 0.015, 0.0]),
            mk_bone("wL5", 3, [-0.32, -0.18, -0.12]),
        ];
        let wing_db = DynamicBoneDef {
            root: "j_L_03".to_string(),
            exclusions: Vec::new(),
            damping: 0.10,
            elasticity: 0.15,
            stiffness: 0.25,
            inert: 0.0,
            radius: 0.02,
            end_length: 0.0,
            end_offset: [0.0, 0.0, 0.0],
            gravity: [0.0, -0.003, 0.0],
            force: [0.0, 0.0, 0.0],
            freeze_axis: 0,
            radius_curve: Vec::new(),
        };
        let mut wing_max_delta = 0.0f32;
        let mut prev_w4 = Vec3::ZERO;
        let mut last_w4 = Vec3::ZERO;
        let mut last_w5 = Vec3::ZERO;
        for frame in 0..90 {
            let dt = dts[frame % dts.len()];
            let mut wm = HashMap::new();
            RigAssets::eval_part_bones(&wing_bones, Mat4::IDENTITY, &mut wm);
            solver.begin_frame();
            solver.step_chain("acc_wing", &wing_db, &wing_bones, &[], &mut wm, dt, 0);
            solver.end_frame();
            let p4 = wm["wL4"].transform_point3(Vec3::ZERO);
            let p5 = wm["wL5"].transform_point3(Vec3::ZERO);
            if frame > 60 {
                wing_max_delta = wing_max_delta.max(p4.distance(prev_w4));
            }
            prev_w4 = p4;
            last_w4 = p4;
            last_w5 = p5;
        }
        assert!(
            wing_max_delta < 0.002,
            "demon wing rib must settle cleanly (max delta = {wing_max_delta})"
        );
        assert!(
            last_w4.distance(last_w5) > 0.20,
            "sibling wing ribs must not collapse together ({:?} vs {:?})",
            last_w4,
            last_w5
        );
    }

    #[test]
    fn test_acc_duplicate_n_move_and_inverse_transpose_normals() {
        let bones = vec![
            BoneDef {
                name: "N_move".to_string(),
                parent: -1,
                pos: [0.0, 0.0, 0.12],
                rot: [0.0, 0.0, 0.0, 1.0],
                scale: [1.5, 1.5, 1.5],
            },
            BoneDef {
                name: "ChildA".to_string(),
                parent: 0,
                pos: [0.0, 0.05, 0.0],
                rot: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            },
            BoneDef {
                name: "N_move".to_string(),
                parent: 1,
                pos: [0.10, 0.0, 0.0],
                rot: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 0.25, 1.0],
            },
        ];
        let rot90 = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let move_trs = (Vec3::new(0.02, 0.0, 0.0), rot90, Vec3::splat(2.0));
        let mut out_map: HashMap<String, Mat4> = HashMap::new();
        let (_att, world_vec) = RigAssets::eval_acc_bones_ex(
            &bones,
            Mat4::IDENTITY,
            Some(0),
            None,
            move_trs,
            (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
            &HashMap::new(),
            0,
            &mut out_map,
        );
        // Koikatsu UpdateAccessoryMoveFromInfo overwrites N_move[0]'s authored local TRS directly:
        // pos = move_trs.0 = [0.02, 0, 0], scale = move_trs.2 = 2.0 (authored [0,0,0.12] / 1.5 replaced).
        let p0 = world_vec[0].transform_point3(Vec3::ZERO);
        assert!((p0 - Vec3::new(0.02, 0.0, 0.0)).length() < 1e-4, "p0 mismatch: {p0:?}");
        // N_move[0] scale is 2.0; ChildA local pos y=0.05 -> world y=0.10
        let p1 = world_vec[1].transform_point3(Vec3::ZERO);
        assert!((p1 - Vec3::new(0.02, 0.10, 0.0)).length() < 1e-4, "p1 mismatch: {p1:?}");
        // Duplicate N_move[2] must NOT have move_trs applied a second time, and world_vec[2] != world_vec[0]
        assert!(world_vec[2].transform_point3(Vec3::ZERO).distance(p0) > 0.05);
        assert!((out_map["N_move"].transform_point3(Vec3::ZERO) - p0).length() < 1e-4);

        // Inverse-transpose normal check for non-uniform scale on N_move[2] ([1.0, 0.25, 1.0])
        let mesh = LoadedMesh {
            meta: MeshMeta {
                name: "N_move".to_string(),
                mesh_name: "N_move_mesh".to_string(),
                vertex_count: 1,
                vertex_offset: 0,
                vertex_stride: None,
                index_count: 1,
                index_offset: 0,
                parent_bone: "ChildA".to_string(),
                node_idx: Some(2),
                cloth_state: "on".to_string(),
                bone_names: vec!["N_move".to_string()],
                bone_indices: vec![2],
                bindposes: vec![Mat4::IDENTITY.to_cols_array()],
                local_pos: [0.0, 0.0, 0.0],
                local_rot: [0.0, 0.0, 0.0, 1.0],
                local_scale: [1.0, 1.0, 1.0],
                blendshapes: Vec::new(),
                material: serde_json::Value::Null,
                textures: HashMap::new(),
            },
            vertices: vec![SkinnedVertex {
                pos: Vec3::new(1.0, 1.0, 0.0),
                norm: Vec3::new(0.70710677, 0.70710677, 0.0),
                uv: Vec2::ZERO,
                uv2: Vec2::ZERO,
                uv1: Vec2::ZERO,
                bones: [0; 4],
                weights: [1.0, 0.0, 0.0, 0.0],
            }],
            indices: vec![0],
            bindposes: vec![Mat4::IDENTITY],
        };
        let (verts, _) = RigAssets::skin_mesh_with_vec(&mesh, &out_map, Some(&world_vec), world_vec[2], &[]);
        let wn = Vec3::from(verts[0].normal);
        // Non-uniform squash on Y means normal Y component is amplified (~4x) relative to rotated XZ
        assert!(wn.y.abs() > 0.85, "expected inverse-transpose normal Y > 0.85, got {wn:?}");
    }

    #[test]
    fn test_body_face_tattoos_moles_and_mod_surfaces() {
        // 1. Verify Cat 3 body paint UV placement (chest=0, left shoulder=16) and custom scale/slider math
        let mut bl = HashMap::new();
        bl.insert(
            0,
            BodyPaintLayout {
                center_x: 0.345,
                move_x: 0.085,
                center_y: -0.365,
                move_y: 0.105,
                rot: 0.0,
                center_scale: -5.5,
                add_scale: 4.5,
            },
        );
        bl.insert(
            16,
            BodyPaintLayout {
                center_x: -0.19,
                move_x: 0.06,
                center_y: -0.33,
                move_y: 0.05,
                rot: 0.0,
                center_scale: -6.0,
                add_scale: 4.0,
            },
        );
        let (c_chest, s_chest_mid, cs_0) = RigAssets::compute_body_paint_uv(&bl, 0, [0.5, 0.5, 0.5, 0.5]);
        assert!((c_chest[0] - 0.155).abs() < 1e-4 && (c_chest[1] - 0.865).abs() < 1e-4, "chest center={c_chest:?}");
        assert!((s_chest_mid[0] - 6.5).abs() < 1e-4);
        assert!((cs_0[0] - 1.0).abs() < 1e-4 && cs_0[1].abs() < 1e-4);

        let (c_sh, s_sh_big, cs_rot) = RigAssets::compute_body_paint_uv(&bl, 16, [0.10, 0.43, 0.75, 0.95]);
        assert!((c_sh[0] - 0.738).abs() < 1e-3 && (c_sh[1] - 0.837).abs() < 1e-3, "shoulder center={c_sh:?}");
        assert!(s_sh_big[0] < s_chest_mid[0], "higher slider scale should make larger tattoo (smaller UV multiplier)");
        assert!(cs_rot[1].abs() > 0.99, "rot=0.75 should rotate ~90 deg");

        // 2. Verify Face Paint & Mole UVs (forehead, left cheek, legacy signed)
        let fl = HashMap::new();
        let (c_fh, s_fp, _) = RigAssets::compute_face_paint_uv(&fl, 2, [0.5, 0.75, 0.5, 0.7], false);
        assert!((c_fh[0] - 0.50).abs() < 1e-4 && (c_fh[1] - 0.68).abs() < 1e-4);
        let (_, s_mole, _) = RigAssets::compute_face_paint_uv(&fl, 0, [0.88, 0.39, 0.5, 0.57], true);
        assert!(s_mole[0] < s_fp[0], "pre-shrunk mole texture should keep smaller UV divisor than full paint");
        let (c_leg, s_leg, _) = RigAssets::compute_face_paint_uv(&fl, 0, [-0.13, 0.16, 0.0, -0.90], false);
        assert!((c_leg[0] - 0.435).abs() < 1e-4 && (s_leg[0] - 1.9).abs() < 1e-4);

        // 3. Verify mod surface props helper: _AnotherRamp, _AlphaMask, _LineMask, Standard PBR
        let (_am1, ch1, ar1, _lm1, sp1, sp2, _sc1) = RigAssets::build_surface_props(
            "shader forge/main_opaque",
            Some("Ramp_StateLine60.png".to_string()),
            None,
            None,
            None,
            None,
            None,
            0.0,
            0.5,
            [0.0; 4],
            0.0,
            0.66,
            0.0,
            1.0,
            1.0,
        );
        assert_eq!(ch1, 0);
        assert!(ar1.is_some());
        assert_eq!(sp2[0], 1.0); // AnotherRamp mode
        assert!((sp1[3] - 0.66).abs() < 1e-4);
        assert_eq!(sp2[2], 1.0); // _DetailRLineR

        let (am2, ch2, ar2, lm2, sp1_std, sp2_std, _) = RigAssets::build_surface_props(
            "standard",
            None,
            Some("metal_smooth.png".to_string()),
            Some("line.png".to_string()),
            Some("em.png".to_string()),
            None,
            Some("alpha.png".to_string()),
            0.85,
            0.90,
            [1.0, 0.5, 0.0, 1.0],
            0.6,
            0.0,
            0.0,
            0.0,
            1.0,
        );
        assert_eq!(ch2, 3);
        assert!(am2.is_some());
        assert!(ar2.is_some() && sp2_std[0] == 2.0); // MetallicGlossMap
        assert!(lm2.is_some() && sp2_std[1] == 2.0); // EmissionMap
        assert!((sp1_std[0] - 0.85).abs() < 1e-4 && (sp1_std[2] - 0.6).abs() < 1e-4);

        // Ordinary Shader Forge clothes must NOT leak unused _Glossiness / _Metallic as PBR specular
        let (_am3, _ch3, _ar3, _lm3, sp1_sf, _, _) = RigAssets::build_surface_props(
            "Shader Forge/main_opaque",
            None,
            None,
            None,
            None,
            None,
            None,
            0.35,
            0.80,
            [0.0; 4],
            0.0,
            0.0,
            0.0,
            1.0,
            1.0,
        );
        assert_eq!(sp1_sf[0], 0.0);
        assert_eq!(sp1_sf[1], 0.0);

        // 4. End-to-end check on cached base_female + catalog if present
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        if base_meta.exists() && base_bin.exists() && cat.exists() {
            let resp = ExtractResponse {
                ok: true,
                seq: 0,
                base: BasePaths {
                    meta: base_meta.to_string_lossy().into_owned(),
                    bin: base_bin.to_string_lossy().into_owned(),
                },
                catalog: cat.to_string_lossy().into_owned(),
                parts: HashMap::new(),
                textures: HashMap::from([
                    ("body_paint_0".to_string(), "cache/textures/cf_t_body_paint_06.png".to_string()),
                    ("face_paint_0".to_string(), "cache/textures/cf_t_face_paint_17.png".to_string()),
                    ("mole".to_string(), "cache/textures/cw_t_mole_000.png".to_string()),
                    ("sunburn".to_string(), "cache/textures/cf_t_sunburn_00.png".to_string()),
                ]),
                warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
            };
            let rig = RigAssets::load_from_response(&resp).expect("rig loads");
            assert!(rig.base.body_paint_layouts.len() >= 19, "Cat 3 bodypaint layouts expected");
            assert!(rig.base.face_paint_layouts.len() >= 6, "Cat 7 facepaint layouts expected");
            let mut card = crate::card::KoikatsuCard {
                file_path: String::new(),
                marker: String::new(),
                version: String::new(),
                product_no: 100,
                card_png_bytes: Vec::new(),
                face_png_bytes: Vec::new(),
                custom: Default::default(),
                coordinates: vec![Default::default(); 7],
                parameter: Default::default(),
                status: Default::default(),
                uar_info: Vec::new(),
                me_textures: HashMap::new(),
                me_tex_props: Vec::new(),
                me_float_props: Vec::new(),
                me_color_props: Vec::new(),
                me_renderer_props: Vec::new(),
                me_shader_props: Vec::new(),
                hair_acc_custom: HashMap::new(),
                pushup: Default::default(),
                kcox_overlays: HashMap::new(),
                ksox_overlays: HashMap::new(),
                ksox_coord_overlays: HashMap::new(),
                kcox_cached_paths: HashMap::new(),
                ksox_cached_paths: HashMap::new(),
                ksox_coord_cached_paths: HashMap::new(),
                abm_bone_data: HashMap::new(),
                uncensor_body_guid: None,
            };
            card.custom.body.paint_id[0] = 5;
            card.custom.body.paint_layout_id[0] = 16;
            card.custom.body.paint_color[0] = [0.2, 0.4, 0.9, 0.95];
            card.custom.body.sunburn_id = 11;
            card.custom.body.sunburn_color = [0.9, 0.9, 0.9, 1.0];
            card.custom.face.paint_id[0] = 16;
            card.custom.face.paint_color[0] = [0.8, 0.2, 0.2, 0.9];
            card.custom.face.mole_id = 1;
            card.custom.face.mole_color = [0.15, 0.10, 0.10, 0.9];
            let pose = PoseParams {
                pose_idx: 0, animate: false, enable_breast_physics: false, enable_hair_physics: false, time: 0.0,
                head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
                eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
            };
            let subs = rig.build_render_meshes(&card, 0, &[0; 9], true, 1, false, false, &pose, &HashMap::new());
            let bp = subs.iter().find(|s| s.name == "body_paint_0").expect("body_paint_0 expected");
            assert_eq!(bp.kind, 10);
            assert_eq!(bp.alpha_layer, 0);
            assert!(bp.transparent_overlay);
            assert_eq!(bp.extra2[1], 0.0);
            let sb = subs.iter().find(|s| s.name == "body_sunburn").expect("body_sunburn expected");
            assert_eq!(sb.kind, 10);
            assert_eq!(sb.extra2[1], 1.0, "sunburn must enable RGB mask mode");
            let fp = subs.iter().find(|s| s.name == "face_paint_0").expect("face_paint_0 expected");
            assert_eq!(fp.kind, 10);
            let ml = subs.iter().find(|s| s.name == "face_mole").expect("face_mole expected");
            assert_eq!(ml.kind, 10);

            // ObjectType=4 renderer hide on o_body_a (Coord 0) must hide body even when coord_idx=6
            card.me_renderer_props.push(crate::card::MatRendererOverride {
                object_type: 4,
                coord_idx: 0,
                slot: 0,
                renderer_name: "o_body_a".to_string(),
                property: 0,
                value: "0".to_string(),
            });
            let hidden_subs = rig.build_render_meshes(&card, 6, &[0; 9], true, 1, false, false, &pose, &HashMap::new());
            assert!(hidden_subs.iter().all(|s| s.name != "o_body_a" && s.name != "body_sunburn"));
        }
    }

    #[test]
    fn underhair_overlay_clamped_and_no_detailmask_fallback() {
        let card_p = Path::new("Lazy.png");
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        let uh_tex = Path::new("cache/textures/cf_mnpk_05_t.png");
        if !card_p.exists() || !base_meta.exists() || !base_bin.exists() || !uh_tex.exists() {
            return;
        }
        let card = load_card(card_p).unwrap();
        let mut resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts: HashMap::new(),
            textures: HashMap::new(),
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        resp.textures.insert("underhair".to_string(), uh_tex.to_string_lossy().into_owned());
        let rig = RigAssets::load_from_response(&resp).unwrap();
        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: false, enable_hair_physics: false, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };
        let subs = rig.build_render_meshes(&card, 0, &[0; 9], true, 1, false, false, &pose, &HashMap::new());
        let body = subs.iter().find(|s| s.name == "o_body_a").expect("o_body_a");
        assert!(
            body.detail_tex_path.as_deref().map(|p| !p.contains("_md.png")).unwrap_or(true),
            "o_body_a must not fall back to _DetailMask when detail_id == 0: {:?}",
            body.detail_tex_path
        );
        let underhair = subs.iter().find(|s| s.name == "body_underhair").expect("body_underhair");
        assert_eq!(underhair.kind, 10);
        assert!(underhair.extra2[0] > 0.5, "underhair clamp_box flag (extra2[0]) must be true");
        assert!(underhair.extra2[1] < 0.5, "underhair rgb_mask flag (extra2[1]) must stay false");
        assert!((underhair.pat_tilings[0][0] - 0.156).abs() < 1e-4);
        assert!((underhair.pat_tilings[0][1] - 0.555).abs() < 1e-4);
        assert!((underhair.pat_tilings[1][0] - 10.0).abs() < 1e-4);
    }

    #[test]
    fn wrist_attachment_symmetry_and_maid_skirt_drape() {
        let maid_p = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Witchanon\Maid Cumbot.png");
        let base_meta = Path::new("cache/base_female.json");
        let base_bin = Path::new("cache/base_female.bin");
        let cat = Path::new("cache/catalog.json");
        let maid_m = Path::new("cache/parts/cat106_27.json");
        let maid_b = Path::new("cache/parts/cat106_27.bin");
        if !maid_p.exists() || !base_meta.exists() || !base_bin.exists() || !maid_m.exists() || !maid_b.exists() {
            return;
        }
        let card = load_card(maid_p).unwrap();
        let mut parts = HashMap::new();
        parts.insert(
            "cloth_1".to_string(),
            PartPaths {
                key: "cat106_27".to_string(),
                meta: maid_m.to_string_lossy().into_owned(),
                bin: maid_b.to_string_lossy().into_owned(),
                hide_bot: false,
            },
        );
        let resp = ExtractResponse {
            ok: true,
            seq: 0,
            base: BasePaths {
                meta: base_meta.to_string_lossy().into_owned(),
                bin: base_bin.to_string_lossy().into_owned(),
            },
            catalog: cat.to_string_lossy().into_owned(),
            parts,
            textures: HashMap::new(),
            warnings: Vec::new(),
            uncensors: Vec::new(),
            error: None,
        };
        let rig = RigAssets::load_from_response(&resp).unwrap();
        let wl = rig.base.body_bones.iter().find(|b| b.name == "a_n_wrist_L").expect("a_n_wrist_L");
        let wr = rig.base.body_bones.iter().find(|b| b.name == "a_n_wrist_R").expect("a_n_wrist_R");
        assert!((wl.pos[0] + wr.pos[0]).abs() < 1e-4, "a_n_wrist_L/R pos.x should mirror");
        assert!(
            (wl.rot[0] - wr.rot[0]).abs() < 1e-4
                && (wl.rot[1] - wr.rot[1]).abs() < 1e-4
                && (wl.rot[2] - wr.rot[2]).abs() < 1e-4
                && (wl.rot[3] - wr.rot[3]).abs() < 1e-4,
            "a_n_wrist_R rot should match p_cf_body_bone orientation ({:?} vs {:?})",
            wl.rot,
            wr.rot
        );

        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: false, enable_hair_physics: true, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };
        let mut solver = DynamicBoneSolver::default();
        let mut subs = Vec::new();
        for _ in 0..30 {
            subs = rig.build_render_meshes_with_solver(
                &card, 0, &[0; 9], true, 1, true, true, &pose, &HashMap::new(), 1.0 / 60.0, &mut solver,
            );
        }
        let skirt = subs.iter().find(|s| s.name.contains("o_bot_maid_01_a")).expect("maid skirt");
        let min_z = skirt.vertices.iter().map(|v| v.position[2]).fold(f32::MAX, f32::min);
        let max_x = skirt.vertices.iter().map(|v| v.position[0].abs()).fold(0.0f32, f32::max);
        assert!(min_z > -0.255, "maid skirt must not jut excessively backward (min_z={min_z:.4})");
        assert!(max_x < 0.235, "maid skirt must not flare excessively sideways (max_x={max_x:.4})");
    }

    #[test]
    fn decompose_trs_safe_handles_zero_scale_axes() {
        let q_expected = Quat::from_euler(glam::EulerRot::YXZ, 0.8, -0.3, 0.25).normalize();
        for scl in [
            Vec3::new(0.75, 1.0, 0.0),
            Vec3::new(0.0, 1.2, 0.8),
            Vec3::new(1.0, 0.0, 0.5),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::ZERO,
        ] {
            let m = Mat4::from_scale_rotation_translation(scl, q_expected, Vec3::new(1.0, -2.0, 3.0));
            let (s, q, p) = decompose_trs_safe(m);
            assert!(s.is_finite() && q.is_finite() && p.is_finite());
            assert!((p - Vec3::new(1.0, -2.0, 3.0)).length() < 1e-5);
            assert!((s - scl).length() < 1e-5);
        }
    }

    #[test]
    fn nemuri_kcox_override_and_abmx_zero_scale_skirts() {
        let card_p = Path::new(r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20200718145934664_Kayama Nemuri_Evaan.png");
        if !card_p.exists() {
            return;
        }
        let mut card = load_card(card_p).unwrap();
        let me_tex = card.ensure_me_textures_cached(Path::new("cache"));
        let worker = crate::backend::BackendWorker::spawn(
            "python".to_string(),
            std::path::PathBuf::from("python/kk_backend.py"),
            std::path::PathBuf::from(r"E:\koikatsu\abdata"),
            std::path::PathBuf::from("cache"),
        );
        let mut base_cache = None;
        let mut part_cache = HashMap::new();
        let pose = PoseParams {
            pose_idx: 0, animate: false, enable_breast_physics: false, enable_hair_physics: true, time: 0.0,
            head_yaw: 0.0, head_pitch: 0.0, eye_look_yaw: 0.0, eye_look_pitch: 0.0,
            eye_open: 1.0, mouth_open: 0.0, eyebrow_ptn: 0, eyes_ptn: 0, mouth_ptn: 0,
..Default::default()
        };
        let load_coord = |ci: usize, base_cache: &mut Option<std::sync::Arc<BaseRigAssets>>, part_cache: &mut HashMap<String, std::sync::Arc<LoadedPart>>| {
            worker.send(crate::backend::build_request(&card, ci, (ci + 10) as u64));
            let resp = loop {
                match worker.res_rx.recv().unwrap() {
                    crate::backend::BackendMsg::Ready(r) => break r,
                    crate::backend::BackendMsg::Error(e) => panic!("backend err: {e}"),
                    _ => {}
                }
            };
            let rig = RigAssets::load_from_response_cached(&resp, base_cache, part_cache).unwrap();
            let mut solver = DynamicBoneSolver::default();
            let mut subs = Vec::new();
            for _ in 0..10 {
                subs = rig.build_render_meshes_with_solver(
                    &card, ci, &[0; 9], true, 1, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
                );
            }
            subs
        };

        // Coord 0 & 4 skirts have ABMX scale.z=0 on cf_d_sk_02_00/06_00: must remain finite and preserve side geometry
        for (ci, mesh_pat) in [(0usize, "o_bot_skirt02_a"), (4usize, "n_bot_a")] {
            let subs = load_coord(ci, &mut base_cache, &mut part_cache);
            let skirt = subs.iter().find(|s| s.name.contains(mesh_pat)).expect(mesh_pat);
            assert!(
                skirt.vertices.iter().all(|v| v.position.iter().all(|x| x.is_finite())),
                "coord {ci} {mesh_pat} must have no NaN vertices"
            );
            let max_abs_x = skirt.vertices.iter().map(|v| v.position[0].abs()).fold(0.0f32, f32::max);
            assert!(max_abs_x > 0.14, "coord {ci} {mesh_pat} side vertices missing (max|x|={max_abs_x:.4})");
        }

        // Coord 2 gym uniform has KCOX Override=true on top & bot: must drop ColorMask, patterns, and card tint
        let subs2 = load_coord(2, &mut base_cache, &mut part_cache);
        let gym_top = subs2.iter().find(|s| s.name == "cloth_0_o_top_sweat01_a_fit").expect("gym top");
        assert!(gym_top.mask_tex_path.is_none(), "KCOX Override must clear mask_tex_path");
        assert_eq!(gym_top.pat_tex_paths, [None, None, None], "KCOX Override must clear patterns");
        assert_eq!(&gym_top.base_color[..3], &[1.0, 1.0, 1.0], "KCOX Override must reset base_color RGB");
        assert_eq!(gym_top.extra2[1], 0.0, "KCOX Override must disable tint_without_mask");
        let gym_bot = subs2.iter().find(|s| s.name == "cloth_1_o_bot_sweatpants01_a").expect("gym bot");
        assert!(gym_bot.mask_tex_path.is_none(), "KCOX Override bot must clear mask_tex_path");
        assert_eq!(gym_bot.extra2[1], 0.0);
    }

    #[test]
    fn audit_loaded_character_reports_missing_assets_and_nan() {
        let rig = RigAssets {
            base: Arc::new(BaseRigAssets {
                body_bones: vec![],
                head_bones: vec![],
                colliders: vec![],
                dynamic_bones: vec![],
                body_meshes: vec![],
                head_meshes: vec![],
                anm_body: HashMap::new(),
                anm_head: HashMap::new(),
                custom_body: vec![],
                custom_head: vec![],
                base_textures: HashMap::new(),
                body_paint_layouts: HashMap::new(),
                face_paint_layouts: HashMap::new(),
            }),
            parts: HashMap::new(),
            face_textures: HashMap::new(),
        };
        let card = crate::card::KoikatsuCard {
            file_path: "broken_test_card.png".into(),
            marker: String::new(),
            version: String::new(),
            product_no: 100,
            card_png_bytes: Vec::new(),
            face_png_bytes: Vec::new(),
            custom: Default::default(),
            coordinates: vec![Default::default(); 7],
            parameter: Default::default(),
            status: Default::default(),
            uar_info: Vec::new(),
            me_textures: HashMap::new(),
            me_tex_props: Vec::new(),
            me_float_props: Vec::new(),
            me_color_props: Vec::new(),
            me_renderer_props: Vec::new(),
            me_shader_props: Vec::new(),
            hair_acc_custom: HashMap::new(),
            pushup: Default::default(),
            kcox_overlays: HashMap::new(),
            ksox_overlays: HashMap::new(),
            ksox_coord_overlays: HashMap::new(),
            kcox_cached_paths: HashMap::new(),
            ksox_cached_paths: HashMap::new(),
            ksox_coord_cached_paths: HashMap::new(),
            abm_bone_data: HashMap::new(),
            uncensor_body_guid: None,
        };
        let bad_sub = RenderSubmesh {
            name: "nan_mesh_audit_test".to_string(),
            vertices: vec![GpuVertex {
                position: [f32::NAN, 0.0, 0.0],
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
                uv2: [0.0, 0.0],
                uv1: [0.0, 0.0],
            }],
            indices: vec![0, 0, 0],
            main_tex_path: Some("nonexistent_dir/missing_audit_test.png".to_string()),
            ..Default::default()
        };
        rig.audit_loaded_character(
            &card,
            0,
            &["missing_mod diag_test mod=com.fake.mod cat=105 slot=99".to_string()],
            &[bad_sub],
        );
        let (entries, _, _) = crate::logger::snapshot();
        assert!(entries.iter().any(|e| e.tag == "asset" && e.msg.contains("missing_mod diag_test")));
        assert!(entries.iter().any(|e| e.tag == "mesh" && e.msg.contains("nan_mesh_audit_test")));
        assert!(entries.iter().any(|e| e.tag == "tex" && e.msg.contains("missing_audit_test.png")));
    }

    #[test]
    fn ksox_lookup_me_alpha_shader_override_and_asset_fixes() {
        // Synthetic unit check for MatShaderOverride + KSOX per-coord caching/lookup
        let png_stub = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
        let mut fake_card = KoikatsuCard {
            file_path: "unit_test_ksox_shader.png".to_string(),
            marker: String::new(),
            version: String::new(),
            product_no: 100,
            card_png_bytes: Vec::new(),
            face_png_bytes: Vec::new(),
            custom: Default::default(),
            coordinates: vec![Default::default(); 2],
            parameter: Default::default(),
            status: Default::default(),
            uar_info: Vec::new(),
            me_textures: HashMap::from([(77, png_stub.clone())]),
            me_tex_props: Vec::new(),
            me_float_props: Vec::new(),
            me_color_props: Vec::new(),
            me_renderer_props: Vec::new(),
            me_shader_props: vec![crate::card::MatShaderOverride {
                object_type: 2,
                coord_idx: 1,
                slot: 3,
                mat_name: "Camie Material".to_string(),
                shader_name: "Shader Forge/main_item".to_string(),
            }],
            hair_acc_custom: HashMap::new(),
            pushup: Default::default(),
            kcox_overlays: HashMap::new(),
            ksox_overlays: HashMap::new(),
            ksox_coord_overlays: HashMap::from([((0, "eyeoverl".to_string()), png_stub.clone())]),
            kcox_cached_paths: HashMap::new(),
            ksox_cached_paths: HashMap::new(),
            ksox_coord_cached_paths: HashMap::new(),
            abm_bone_data: HashMap::new(),
            uncensor_body_guid: None,
        };
        let tmp_cache = std::env::temp_dir().join("koirustsu_test_ksox_cache");
        let me_tex = fake_card.ensure_me_textures_cached(&tmp_cache);
        assert!(me_tex.contains_key(&77));
        assert!(fake_card.ksox_coord_cached_paths.contains_key(&(0, "eyeoverl".to_string())));
        assert_eq!(fake_card.me_shader_props[0].shader_name, "Shader Forge/main_item");
        let _ = std::fs::remove_dir_all(&tmp_cache);

        // Integration verification against local card/abdata set when present
        let abdata = std::path::PathBuf::from(r"E:\koikatsu\abdata");
        if !abdata.exists() {
            return;
        }
        let ino_p = std::path::Path::new(
            r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20201226201439680_Yamanaka Ino_Evaan.png",
        );
        let camie_p = std::path::Path::new(
            r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20200912234924763_Utsushimi Camie_Evaan.png",
        );
        if !ino_p.exists() || !camie_p.exists() {
            return;
        }
        let mut solver = DynamicBoneSolver::default();
        let pose = PoseParams {
            pose_idx: 0,
            animate: false,
            enable_breast_physics: false,
            enable_hair_physics: false,
            time: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            eye_look_yaw: 0.0,
            eye_look_pitch: 0.0,
            eye_open: 1.0,
            mouth_open: 0.0,
            eyebrow_ptn: 0,
            eyes_ptn: 0,
            mouth_ptn: 0,
..Default::default()
        };
        let worker = crate::backend::BackendWorker::spawn(
            "python".to_string(),
            std::path::PathBuf::from("python/kk_backend.py"),
            abdata,
            std::path::PathBuf::from("cache"),
        );

        let mut ino = load_card(ino_p).unwrap();
        let ino_me = ino.ensure_me_textures_cached(std::path::Path::new("cache"));
        worker.send(crate::backend::build_request(&ino, 0, 1));
        let ino_resp = loop {
            match worker.res_rx.recv().unwrap() {
                crate::backend::BackendMsg::Ready(r) => break r,
                crate::backend::BackendMsg::Error(e) => panic!("ino backend err: {e}"),
                _ => {}
            }
        };
        assert!(
            !ino_resp.warnings.iter().any(|w| w.contains(".unity3d")),
            "shifted CSV .unity3d warning should not remain: {:?}",
            ino_resp.warnings
        );
        let ino_rig = RigAssets::load_from_response(&ino_resp).unwrap();
        let ino_subs = ino_rig.build_render_meshes_with_solver(
            &ino, 0, &[0; 9], true, 1, true, true, &pose, &ino_me, 1.0 / 60.0, &mut solver,
        );
        let ino_face = ino_subs.iter().find(|s| s.name == "cf_O_face").expect("cf_O_face");
        assert!(ino_face.line_mask_path.is_some(), "Ino cf_O_face must bind ME AlphaMask");

        let mut camie = load_card(camie_p).unwrap();
        let camie_me = camie.ensure_me_textures_cached(std::path::Path::new("cache"));
        assert!(
            camie.ksox_coord_cached_paths.contains_key(&(0, "eyeoverl".to_string())),
            "Camie must parse KSOX Lookup EyeOverL"
        );
        worker.send(crate::backend::build_request(&camie, 1, 1));
        let camie_resp = loop {
            match worker.res_rx.recv().unwrap() {
                crate::backend::BackendMsg::Ready(r) => break r,
                crate::backend::BackendMsg::Error(e) => panic!("camie backend err: {e}"),
                _ => {}
            }
        };
        let camie_rig = RigAssets::load_from_response(&camie_resp).unwrap();
        let camie_subs = camie_rig.build_render_meshes_with_solver(
            &camie, 1, &[0; 9], true, 1, true, true, &pose, &camie_me, 1.0 / 60.0, &mut solver,
        );
        let eye_l = camie_subs.iter().find(|s| s.name == "cf_Ohitomi_L02").expect("eye L");
        assert!(eye_l.line_mask_path.is_some(), "Camie eye L must bind KSOX EyeOverL");
        assert!(
            camie_subs.iter().filter(|s| s.name == "cf_O_eyeline").count() >= 2,
            "Camie cf_O_eyeline must emit both cf_m_eyeline_00_up and cf_m_eyeline_kage"
        );
        let camie_suit = camie_subs.iter().find(|s| s.name.starts_with("cloth_")).expect("camie suit");
        assert!(camie_suit.color4[0] > 0.2 && camie_suit.color4[1] > 0.3, "Camie latex suit must pass specular power & luma");

        for extra_p in [
            r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20200927230015234_Zelda_Evaan.png",
            r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20201002155801911_Android 21_Evaan.png",
            r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20210814123817398_Bulma_Evaan.png",
        ] {
            let p = std::path::Path::new(extra_p);
            if !p.exists() {
                continue;
            }
            let card = load_card(p).unwrap();
            let req = crate::backend::build_request(&card, 0, 1);
            assert!(
                req.patterns.iter().all(|&pat_id| pat_id < 100_000_000),
                "orphaned pattern >= 100M should be skipped on {}: {:?}",
                extra_p,
                req.patterns
            );
            worker.send(req);
            let resp = loop {
                match worker.res_rx.recv().unwrap() {
                    crate::backend::BackendMsg::Ready(r) => break r,
                    crate::backend::BackendMsg::Error(e) => panic!("extra backend err ({extra_p}): {e}"),
                    _ => {}
                }
            };
            assert!(
                !resp.warnings.iter().any(|w| w.contains("ZeldaBOTW_Hair") || w.contains(".unity3d") || w.contains("DisneyGurls") || w.contains("pattern_100")),
                "unexpected asset warnings for {}: {:?}",
                extra_p,
                resp.warnings
            );
        }

        // Validate WGSL shader compiles on GPU backend when available
        let instance = eframe::wgpu::Instance::default();
        if let Some(adapter) = pollster::block_on(instance.request_adapter(&eframe::wgpu::RequestAdapterOptions::default())) {
            let (device, _queue) = pollster::block_on(adapter.request_device(&eframe::wgpu::DeviceDescriptor::default(), None))
                .expect("wgpu device for shader check");
            let _sm = device.create_shader_module(eframe::wgpu::ShaderModuleDescriptor {
                label: Some("wgsl_compile_test"),
                source: eframe::wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
            });
        }
    }

    #[test]
    fn tuck_skirt_under_outer_top_pulls_outward_skirt_ribs_inside_jacket() {
        let mk_v = |p: [f32; 3], n: [f32; 3]| GpuVertex {
            position: p,
            normal: n,
            uv: [0.5, 0.5],
            uv2: [0.5, 0.5],
            uv1: [0.0, 0.0],
        };
        let jacket = RenderSubmesh {
            name: "top_sub_1_o_top_jacket".to_string(),
            kind: 0,
            transparent_overlay: false,
            vertices: vec![
                mk_v([0.18, 0.88, -0.02], [1.0, 0.0, 0.0]),
                mk_v([0.18, 0.94, -0.02], [1.0, 0.0, 0.0]),
                mk_v([0.18, 0.94, 0.02], [1.0, 0.0, 0.0]),
                mk_v([0.18, 0.88, 0.02], [1.0, 0.0, 0.0]),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Default::default()
        };
        let skirt = RenderSubmesh {
            name: "cloth_1_o_bot_skirt".to_string(),
            kind: 0,
            transparent_overlay: false,
            vertices: vec![mk_v([0.195, 0.91, 0.0], [1.0, 0.0, 0.0])],
            indices: Vec::new(),
            ..Default::default()
        };
        let mut subs = vec![jacket, skirt];
        RigAssets::tuck_skirt_under_outer_top(&mut subs, 0, 1.0);
        let tucked_x = subs[1].vertices[0].position[0];
        assert!(tucked_x < 0.178, "expected skirt rib tucked inside 0.18 jacket wall, got x={tucked_x}");
    }

    #[test]
    fn regression_four_cards_graphics_fixes() {
        let abdata = std::path::PathBuf::from(r"E:\koikatsu\abdata");
        if !abdata.exists() {
            return;
        }
        let worker = crate::backend::BackendWorker::spawn(
            "python".to_string(),
            std::path::PathBuf::from("python/kk_backend.py"),
            abdata,
            std::path::PathBuf::from("cache"),
        );
        let base_pose = PoseParams {
            pose_idx: 0,
            animate: false,
            enable_breast_physics: false,
            enable_hair_physics: false,
            time: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            eye_look_yaw: 0.0,
            eye_look_pitch: 0.0,
            eye_open: 1.0,
            mouth_open: 0.0,
            eyebrow_ptn: 0,
            eyes_ptn: 0,
            mouth_ptn: 0,
..Default::default()
        };
        let fetch = |seq: u64, cp: &str, cidx_override: Option<usize>| {
            let mut card = load_card(Path::new(cp)).unwrap();
            let me_tex = card.ensure_me_textures_cached(Path::new("cache"));
            let cidx = cidx_override
                .unwrap_or(card.status.coordinate_type as usize)
                .min(card.coordinates.len().saturating_sub(1));
            worker.send(crate::backend::build_request(&card, cidx, seq));
            let resp = loop {
                match worker.res_rx.recv().unwrap() {
                    crate::backend::BackendMsg::Ready(r) => break r,
                    crate::backend::BackendMsg::Error(e) => panic!("backend err: {e}"),
                    _ => {}
                }
            };
            let rig = RigAssets::load_from_response(&resp).unwrap();
            (card, me_tex, cidx, rig)
        };

        // 1. WhiteSwan: KSOX eyes present + closed eyelid blink normals outward + no iris poke
        let ws_p = r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20210115033516422_White Swan_Evaan.png";
        if Path::new(ws_p).exists() {
            let (card, me_tex, cidx, rig) = fetch(1, ws_p, None);
            let mut solver = DynamicBoneSolver::default();
            let mut pose_cl = base_pose.clone();
            pose_cl.eye_open = 0.0;
            let subs_cl = rig.build_render_meshes_with_solver(
                &card, cidx, &card.status.clothes_state, true, card.status.shoes_type, true, true, &pose_cl, &me_tex, 1.0 / 60.0, &mut solver,
            );
            let eye_l = subs_cl.iter().find(|s| s.name == "cf_Ohitomi_L02").unwrap();
            let eye_r = subs_cl.iter().find(|s| s.name == "cf_Ohitomi_R02").unwrap();
            assert!(eye_l.line_mask_path.as_deref().is_some_and(|p| p.contains("eyeoverl")));
            assert!(eye_r.line_mask_path.as_deref().is_some_and(|p| p.contains("eyeoverr")));
            let fc = subs_cl.iter().find(|s| s.name == "cf_O_face").unwrap();
            let front_lid_min_nz = fc
                .vertices
                .iter()
                .filter(|v| v.position[0] > 0.03 && v.position[0] < 0.06 && v.position[1] > 1.48 && v.position[1] < 1.51 && v.position[2] > 0.065)
                .map(|v| v.normal[2])
                .fold(1.0f32, f32::min);
            assert!(front_lid_min_nz > 0.5, "eyelid front normals should face outward (+Z), got {front_lid_min_nz}");
            let mut tri_poke = 0usize;
            for ve in &eye_l.vertices {
                let pe = Vec3::from(ve.position);
                let mut best_tri_z = -999.0f32;
                for tri in fc.indices.chunks_exact(3) {
                    let a = Vec3::from(fc.vertices[tri[0] as usize].position);
                    let b = Vec3::from(fc.vertices[tri[1] as usize].position);
                    let c = Vec3::from(fc.vertices[tri[2] as usize].position);
                    if a.z < 0.05 && b.z < 0.05 && c.z < 0.05 { continue; }
                    let (v0x, v0y, v1x, v1y, v2x, v2y) = (b.x - a.x, b.y - a.y, c.x - a.x, c.y - a.y, pe.x - a.x, pe.y - a.y);
                    let den = v0x * v1y - v1x * v0y;
                    if den.abs() < 1e-10 { continue; }
                    let u = (v2x * v1y - v1x * v2y) / den;
                    let v = (v0x * v2y - v2x * v0y) / den;
                    if u >= -0.02 && v >= -0.02 && u + v <= 1.02 {
                        best_tri_z = best_tri_z.max(a.z * (1.0 - u - v) + b.z * u + c.z * v);
                    }
                }
                if best_tri_z > -900.0 && pe.z > best_tri_z - 0.0002 {
                    tri_poke += 1;
                }
            }
            assert_eq!(tri_poke, 0, "iris should stay behind closed eyelid");
        }

        // 2. MaryJane: cf_O_face carries non-zero UV1 lip coordinates + KSOX eyeoverl/eyeoverr
        let mj_p = r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20210517164624591_Watson Mary Jane_Evaan.png";
        if Path::new(mj_p).exists() {
            let (card, me_tex, cidx, rig) = fetch(2, mj_p, None);
            let mut solver = DynamicBoneSolver::default();
            let subs = rig.build_render_meshes_with_solver(
                &card, cidx, &card.status.clothes_state, true, card.status.shoes_type, true, true, &base_pose, &me_tex, 1.0 / 60.0, &mut solver,
            );
            let face = subs.iter().find(|s| s.name == "cf_O_face").unwrap();
            let nz_uv1 = face.vertices.iter().filter(|v| v.uv1[0].abs() > 0.01 || (v.uv1[1] - 1.0).abs() > 0.01).count();
            assert!(nz_uv1 > 100, "MaryJane cf_O_face should carry Unity UV1 lip coords, got {nz_uv1}");
            assert!(subs.iter().find(|s| s.name == "cf_Ohitomi_L02").unwrap().line_mask_path.as_deref().is_some_and(|p| p.contains("eyeoverl")));
            assert!(subs.iter().find(|s| s.name == "cf_Ohitomi_R02").unwrap().line_mask_path.as_deref().is_some_and(|p| p.contains("eyeoverr")));
        }

        // 3. Momo coord 0: skirt tucked cleanly inside blazer below open chest lapel (y < 0.99)
        let momo_p = r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20201021064446512_Yaoyorozu Momo_Evaan.png";
        if Path::new(momo_p).exists() {
            let (card, me_tex, _, rig) = fetch(3, momo_p, Some(0));
            let mut solver = DynamicBoneSolver::default();
            let mut phys_pose = base_pose.clone();
            phys_pose.enable_hair_physics = true;
            let mut subs0 = Vec::new();
            for _ in 0..30 {
                subs0 = rig.build_render_meshes_with_solver(
                    &card, 0, &[0; 9], true, 1, true, true, &phys_pose, &me_tex, 1.0 / 60.0, &mut solver,
                );
            }
            let top = subs0.iter().find(|s| s.name.starts_with("top_sub_1_")).unwrap();
            let bot = subs0.iter().find(|s| s.name.starts_with("cloth_1_")).unwrap();
            let mut hip_poke = 0usize;
            for vb in &bot.vertices {
                let pb = Vec3::from(vb.position);
                if pb.y < 0.72 || pb.y >= 0.99 { continue; }
                let mut best_d2 = f32::MAX; let mut best_pt = Vec3::ZERO; let mut best_nt = Vec3::ZERO;
                for vt in &top.vertices {
                    let pt = Vec3::from(vt.position);
                    if (pt.y - pb.y).abs() > 0.03 { continue; }
                    let nt = Vec3::from(vt.normal).normalize_or_zero();
                    // Only compare against outer blazer wall normals (ignore inner lining & downward hem/pocket lips)
                    if nt.y <= -0.30 || pt.x * nt.x + pt.z * nt.z <= 0.0 { continue; }
                    let d2 = (pt - pb).length_squared();
                    if d2 < best_d2 { best_d2 = d2; best_pt = pt; best_nt = nt; }
                }
                if best_d2 < 0.026 * 0.026 && (pb - best_pt).dot(best_nt) > 0.001 {
                    hip_poke += 1;
                }
            }
            assert_eq!(hip_poke, 0, "Momo coord 0 skirt should not poke outside blazer hip/side wall");
        }

        // 4. Meru: horns apply single-material ME textures + eyeoverl/eyeoverr + HairGloss on cf_hairss_2B
        let meru_p = r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20210514182052307_Meru_Evaan.png";
        if Path::new(meru_p).exists() {
            let (card, me_tex, cidx, rig) = fetch(4, meru_p, None);
            let mut solver = DynamicBoneSolver::default();
            let subs = rig.build_render_meshes_with_solver(
                &card, cidx, &card.status.clothes_state, true, card.status.shoes_type, true, true, &base_pose, &me_tex, 1.0 / 60.0, &mut solver,
            );
            let hl = subs.iter().find(|s| s.name == "acc_2_hornsL").unwrap();
            assert!(hl.main_tex_path.as_deref().is_some_and(|p| p.ends_with("_me_1.png")));
            assert!(hl.alpha_mask_path.as_deref().is_some_and(|p| p.ends_with("_me_17.png")));
            assert!(hl.line_mask_path.as_deref().is_some_and(|p| p.ends_with("_me_19.png")));
            let a6 = subs.iter().find(|s| s.name == "acc_6_cf_hairss_2B").unwrap();
            assert!(a6.alpha_mask_path.is_some(), "cf_hairss_2B should load bundle _HairGloss");
            assert!(subs.iter().find(|s| s.name == "cf_Ohitomi_L02").unwrap().line_mask_path.as_deref().is_some_and(|p| p.contains("eyeoverl")));
        }
    }

    #[test]
    fn koikatsu_animations_and_studio_poses_apply_cleanly_to_rig() {
        let abdata = std::path::PathBuf::from(r"E:\koikatsu\abdata");
        let card_p = Path::new(r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20201021064446512_Yaoyorozu Momo_Evaan.png");
        if !abdata.exists() || !card_p.exists() {
            return;
        }
        let cache = std::path::PathBuf::from("cache");
        let worker = crate::backend::BackendWorker::spawn(
            "python".to_string(),
            std::path::PathBuf::from("python/kk_backend.py"),
            abdata.clone(),
            cache.clone(),
        );
        let mut card = crate::card::load_card(card_p).unwrap();
        let me_tex = card.ensure_me_textures_cached(&cache);
        let cidx = (card.status.coordinate_type as usize).min(card.coordinates.len().saturating_sub(1));
        let req = crate::backend::build_request(&card, cidx, 1);
        worker.send(req);
        let rig_resp = loop {
            match worker.res_rx.recv().unwrap() {
                crate::backend::BackendMsg::Ready(r) => break r,
                crate::backend::BackendMsg::Error(e) => panic!("rig load failed: {e}"),
                _ => {}
            }
        };
        let rig = RigAssets::load_from_response(&rig_resp).unwrap();

        worker.send_list_animations(2);
        let (animations, studio_bones, poses) = loop {
            match worker.res_rx.recv().unwrap() {
                crate::backend::BackendMsg::AnimationsListed { animations, studio_bones, poses, .. } => {
                    break (animations, studio_bones, poses);
                }
                crate::backend::BackendMsg::Error(e) => panic!("list_animations failed: {e}"),
                _ => {}
            }
        };
        assert!(animations.len() > 2000, "expected >2000 Koikatsu clips, got {}", animations.len());
        assert!(studio_bones.len() >= 200, "expected >=200 Studio FK bones, got {}", studio_bones.len());
        assert!(poses.len() >= 900, "expected >=900 Studio .dat poses, got {}", poses.len());
        let bones_arc = Arc::new(studio_bones);

        let extract_clip = |seq: u64, bundle: &str, clip: &str| -> crate::pose::LoadedAnimation {
            worker.send_extract_animation(seq, bundle, clip);
            loop {
                match worker.res_rx.recv().unwrap() {
                    crate::backend::BackendMsg::AnimationExtracted { path: Some(p), .. } => {
                        return crate::pose::LoadedAnimation::load_json(Path::new(&p)).unwrap();
                    }
                    crate::backend::BackendMsg::AnimationExtracted { path: None, error, .. } => {
                        panic!("extract_animation {bundle}/{clip} failed: {error:?}");
                    }
                    _ => {}
                }
            }
        };

        let clip_custom = extract_clip(3, "custom/custompose.unity3d", "Stand_00_00");
        let clip_studio = extract_clip(4, "studio/anime/00.unity3d", "f_tachi_00_12");
        let clip_action = extract_clip(5, "action/animator/00.unity3d", "f_suwari_00_08_01_L");
        assert!(clip_custom.matched_binding_paths > 100 && !clip_custom.tracks.is_empty());
        assert!(clip_studio.matched_binding_paths > 100 && !clip_studio.tracks.is_empty());
        assert!(clip_action.matched_binding_paths > 100 && !clip_action.tracks.is_empty());

        let base_tpose = PoseParams {
            pose_idx: 4, // T-Pose
            animate: false,
            enable_breast_physics: false,
            enable_hair_physics: false,
            time: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            eye_look_yaw: 0.0,
            eye_look_pitch: 0.0,
            eye_open: 1.0,
            mouth_open: 0.0,
            eyebrow_ptn: 0,
            eyes_ptn: 0,
            mouth_ptn: 0,
            ..Default::default()
        };
        let mut solver = DynamicBoneSolver::default();
        let tpose_subs = rig.build_render_meshes_with_solver(
            &card, 0, &[0; 9], true, 1, false, false, &base_tpose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        assert!(!tpose_subs.is_empty());
        let max_vert_delta = |subs: &[RenderSubmesh]| -> f32 {
            let mut m = 0.0f32;
            for (sa, sb) in subs.iter().zip(tpose_subs.iter()) {
                for v in &sa.vertices {
                    assert!(v.position.iter().all(|c| c.is_finite()), "NaN/Inf in {}", sa.name);
                }
                for (va, vb) in sa.vertices.iter().zip(sb.vertices.iter()) {
                    m = m.max((Vec3::from(va.position) - Vec3::from(vb.position)).length());
                }
            }
            m
        };

        // Check custom AnimationClip moves vertices & stays finite
        let mut anim_pose = base_tpose.clone();
        anim_pose.custom_anim = Some(Arc::new(clip_studio));
        anim_pose.custom_anim_time = 0.25;
        let anim_subs = rig.build_render_meshes_with_solver(
            &card, 0, &[0; 9], true, 1, false, false, &anim_pose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        let anim_delta = max_vert_delta(&anim_subs);
        assert!(anim_delta > 0.05, "AnimationClip should move mesh away from T-pose, max delta={anim_delta}");

        // Check an IK Studio .dat pose + FK Studio .dat pose
        let mut pose_paths_to_check: Vec<std::path::PathBuf> = Vec::new();
        let ik_sample = std::path::PathBuf::from(r"E:\koikatsu\UserData\studio\pose\Beauty Pose 9.dat");
        if ik_sample.exists() {
            pose_paths_to_check.push(ik_sample);
        }
        if let Some(fk_sample) = poses.iter().find(|pe| {
            crate::pose::load_studio_pose(Path::new(&pe.path))
                .map(|sp| sp.enable_fk && !sp.fk_entries.is_empty())
                .unwrap_or(false)
        }) {
            pose_paths_to_check.push(std::path::PathBuf::from(&fk_sample.path));
        }
        for pose_path in &pose_paths_to_check {
            let sp = crate::pose::load_studio_pose(pose_path).unwrap();
            let mut p = base_tpose.clone();
            p.studio_pose = Some(Arc::new(sp));
            p.studio_bones = Some(bones_arc.clone());
            let subs = rig.build_render_meshes_with_solver(
                &card, 0, &[0; 9], true, 1, false, false, &p, &me_tex, 1.0 / 60.0, &mut solver,
            );
            let delta = max_vert_delta(&subs);
            assert!(delta > 0.02, "Studio pose {} should move mesh, max delta={delta}", pose_path.display());
        }
    }

    #[test]
    fn bra_panties_overbra_and_hide_hair_visibility() {
        let abdata = std::path::PathBuf::from(r"E:\koikatsu\abdata");
        let card_p = Path::new("Lazy.png");
        let tights_p = Path::new(r"E:\koikatsu\UserData\coordinate\Full-Body Tights.png");
        let ribbon_p = Path::new(r"E:\koikatsu\UserData\coordinate\Front Ribbon.png");
        if !abdata.exists() || !card_p.exists() || !tights_p.exists() || !ribbon_p.exists() {
            return;
        }
        let cache = std::path::PathBuf::from("cache");
        let worker = crate::backend::BackendWorker::spawn(
            "python".to_string(),
            std::path::PathBuf::from("python/kk_backend.py"),
            abdata,
            cache.clone(),
        );
        let extract_for = |seq: u64, c: &crate::card::KoikatsuCard| -> RigAssets {
            let req = crate::backend::build_request(c, 0, seq);
            worker.send(req);
            let resp = loop {
                match worker.res_rx.recv().unwrap() {
                    crate::backend::BackendMsg::Ready(r) => break r,
                    crate::backend::BackendMsg::Error(e) => panic!("rig load failed: {e}"),
                    _ => {}
                }
            };
            assert!(resp.warnings.is_empty(), "unexpected warnings: {:?}", resp.warnings);
            RigAssets::load_from_response(&resp).unwrap()
        };

        let pose = PoseParams::default();
        let me_tex = HashMap::new();

        // 1. Full-Body Tights coordinate: accessory 122/5 sets HideHair -> hides hair_0..3 when visible
        let mut card_tights = crate::card::load_card(card_p).unwrap();
        let coord_tights = crate::card::load_coordinate(tights_p).unwrap();
        card_tights.apply_coordinate(0, &coord_tights, None);
        let rig_tights = extract_for(1, &card_tights);
        assert!(rig_tights.parts.get("acc_0").is_some_and(|p| p.hide_hair), "122/5 swimcap must set hide_hair");
        assert!(rig_tights.parts.get("cloth_2").is_some_and(|p| p.hide_shorts), "107/19 bodytights must set hide_shorts");
        let mut solver = DynamicBoneSolver::default();
        let subs_bald = rig_tights.build_render_meshes_with_solver(
            &card_tights, 0, &[0; 9], true, 0, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        assert!(!subs_bald.iter().any(|s| s.name.starts_with("hair_")), "HideHair accessory must hide character hair");
        let subs_hair = rig_tights.build_render_meshes_with_solver(
            &card_tights, 0, &[0; 9], true, 0, false, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        assert!(subs_hair.iter().any(|s| s.name.starts_with("hair_")), "Hiding HideHair accessory must restore hair");

        // 2. Front Ribbon coordinate: Top:on keeps Bra visible with OverBraMask; 106/35 hides Shorts when Bot:on;
        //    replacing Bot with a skirt keeps Shorts/panties visible when Bot:on; NotBra hides Bra when Top:on.
        let mut card_rib = crate::card::load_card(card_p).unwrap();
        let coord_rib = crate::card::load_coordinate(ribbon_p).unwrap();
        card_rib.apply_coordinate(0, &coord_rib, None);
        let mut rig_rib = extract_for(2, &card_rib);
        assert!(rig_rib.parts.get("cloth_0").is_some_and(|p| !p.not_bra && p.over_bra_mask.is_some()));
        assert!(rig_rib.parts.get("cloth_1").is_some_and(|p| p.hide_shorts));

        let subs_rib = rig_rib.build_render_meshes_with_solver(
            &card_rib, 0, &[0; 9], true, 0, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        let bra_sm = subs_rib.iter().find(|s| s.name.starts_with("cloth_2_")).expect("Bra must render under Top:on when NotBra=0");
        assert_eq!(bra_sm.alpha_mask_chan, 1, "OverBraMask must use R channel when Top:on");
        assert!(bra_sm.alpha_mask_path.is_some());
        assert!(!subs_rib.iter().any(|s| s.name.starts_with("cloth_3_")), "106/35 shorts must hide panties when Bot:on");

        // Top:off -> Bra renders without OverBraMask
        let subs_top_off = rig_rib.build_render_meshes_with_solver(
            &card_rib, 0, &[3, 0, 0, 0, 0, 0, 0, 0, 0], true, 0, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        let bra_unmasked = subs_top_off.iter().find(|s| s.name.starts_with("cloth_2_")).unwrap();
        assert_eq!(bra_unmasked.alpha_mask_chan, 0, "OverBraMask must clear when Top:off");

        // Skirt (hide_shorts=false) -> Panties render under Bot:on
        let mut skirt_part = (*rig_rib.parts.get("cloth_1").unwrap().as_ref()).clone();
        skirt_part.hide_shorts = false;
        rig_rib.parts.insert("cloth_1".to_string(), Arc::new(skirt_part));
        let subs_skirt = rig_rib.build_render_meshes_with_solver(
            &card_rib, 0, &[0; 9], true, 0, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        assert!(subs_skirt.iter().any(|s| s.name.starts_with("cloth_3_")), "Panties must render under skirt when Bot:on");

        // NotBra=true on Top -> Bra hides when Top:on, renders in Underwear (Top:off)
        let mut notbra_top = (*rig_rib.parts.get("cloth_0").unwrap().as_ref()).clone();
        notbra_top.not_bra = true;
        rig_rib.parts.insert("cloth_0".to_string(), Arc::new(notbra_top));
        let subs_notbra = rig_rib.build_render_meshes_with_solver(
            &card_rib, 0, &[0; 9], true, 0, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        assert!(!subs_notbra.iter().any(|s| s.name.starts_with("cloth_2_")), "NotBra top must hide Bra when Top:on");
        let subs_under = rig_rib.build_render_meshes_with_solver(
            &card_rib, 0, &[3, 3, 0, 0, 3, 3, 0, 3, 3], true, 0, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
        );
        assert!(subs_under.iter().any(|s| s.name.starts_with("cloth_2_")), "Bra must show in Underwear mode even if Top has NotBra=1");
    }

    #[test]
    fn kawamoto_mina_full_card_check() {
        let abdata = std::path::PathBuf::from(r"E:\koikatsu\abdata");
        let card_p = Path::new(r"E:\koikatsu\UserData\chara\female\Koikatu_F_20261208090435506_Kawamoto Mina.png");
        if !abdata.exists() || !card_p.exists() {
            return;
        }
        let cache = std::path::PathBuf::from("cache");
        let worker = crate::backend::BackendWorker::spawn(
            "python".to_string(),
            std::path::PathBuf::from("python/kk_backend.py"),
            abdata,
            cache.clone(),
        );
        let mut card = crate::card::load_card(card_p).unwrap();
        let me_tex = card.ensure_me_textures_cached(&cache);
        println!(
            "Mina parsed: coords={}, uar={}, abm={}, me_tex={}, kcox={}, shoes_type={}, head_id={}",
            card.coordinates.len(),
            card.uar_info.len(),
            card.abm_bone_data.len(),
            me_tex.len(),
            card.kcox_cached_paths.len(),
            card.status.shoes_type,
            card.custom.face.head_id,
        );
        let req = crate::backend::build_request(&card, 0, 1);
        println!("Mina req: head_id={}, head_mod={:?}, sub={:?}, sub_mods={:?}", req.head_id, req.face_mods.get("head"), req.sub_parts, req.sub_part_mods);
        worker.send(req);
        let resp = loop {
            match worker.res_rx.recv().unwrap() {
                crate::backend::BackendMsg::Ready(r) => break r,
                crate::backend::BackendMsg::Error(e) => panic!("rig load failed: {e}"),
                _ => {}
            }
        };
        println!("Mina resp warnings: {:?}", resp.warnings);
        println!("Mina resp parts: {:?}", resp.parts.keys().collect::<Vec<_>>());
        println!("Mina resp textures: {:?}", resp.textures);
        let rig = RigAssets::load_from_response(&resp).unwrap();
        let pose = PoseParams::default();
        let mut solver = DynamicBoneSolver::default();
        let mut renderer = {
            let instance = eframe::wgpu::Instance::default();
            pollster::block_on(instance.request_adapter(&eframe::wgpu::RequestAdapterOptions::default()))
                .and_then(|adapter| {
                    pollster::block_on(adapter.request_device(&eframe::wgpu::DeviceDescriptor::default(), None))
                        .ok()
                        .map(|(device, queue)| {
                            let mut r = crate::renderer::SceneRenderer::new_with_device(device, queue, &cache);
                            r.ensure_offscreen_for_test(512, 512);
                            r
                        })
                })
        };
        let cam = crate::renderer::CameraState::default();

        for st_shoes in [0u8, 1u8] {
            let subs = rig.build_render_meshes_with_solver(
                &card, 0, &card.status.clothes_state, true, st_shoes, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
            );
            assert!(
                subs.iter().any(|s| s.name.contains("eyeline_low")),
                "cf_O_eyeline_low lower eyelashes must be extracted and emitted"
            );
            assert_eq!(card.custom.face.foreground_eyebrow, 2);
            assert_eq!(card.custom.face.foreground_eyes, 2);
            assert!(
                subs.iter().any(|s| s.name == "cf_O_mayuge" && s.through_hair),
                "eyebrows must have through_hair=true when foreground_eyebrow=2"
            );
            assert!(
                subs.iter().any(|s| s.name == "cf_Ohitomi_L02" && s.through_hair),
                "irises must have through_hair=true when foreground_eyes=2"
            );
            assert!(
                rig.parts.get("hair_3").and_then(|p| p.anim_clip.as_ref()).is_some_and(|c| !c.tracks.is_empty()),
                "fox ears hair_3 must extract embedded AnimationClip tracks"
            );
            let mut shift_state = card.status.clothes_state;
            shift_state[0] = 1;
            let shift_subs = rig.build_render_meshes_with_solver(
                &card, 0, &shift_state, true, st_shoes, true, true, &pose, &me_tex, 1.0 / 60.0, &mut solver,
            );
            assert!(
                shift_subs.iter().any(|s| s.name.starts_with("top_sub_2_")),
                "necktie (top_sub_2) must stay visible on Top Shift"
            );
            let total_verts: usize = subs.iter().map(|s| s.vertices.len()).sum();
            let total_idx: usize = subs.iter().map(|s| s.indices.len()).sum();
            println!("Mina shoes_type={st_shoes}: submeshes={}, verts={total_verts}, tris={}", subs.len(), total_idx / 3);
            for sm in &subs {
                let mut min_p = Vec3::splat(f32::MAX);
                let mut max_p = Vec3::splat(f32::MIN);
                for (vi, v) in sm.vertices.iter().enumerate() {
                    assert!(v.position.iter().all(|x| x.is_finite()), "Non-finite pos in {} v={}", sm.name, vi);
                    assert!(v.normal.iter().all(|x| x.is_finite()), "Non-finite norm in {} v={}", sm.name, vi);
                    assert!(v.uv.iter().all(|x| x.is_finite()), "Non-finite uv in {} v={}", sm.name, vi);
                    let p = Vec3::from(v.position);
                    min_p = min_p.min(p);
                    max_p = max_p.max(p);
                }
                for &idx in &sm.indices {
                    assert!((idx as usize) < sm.vertices.len(), "OOB index in {}", sm.name);
                }
                assert!(min_p.x > -5.0 && max_p.x < 5.0 && min_p.y > -5.0 && max_p.y < 5.0 && min_p.z > -5.0 && max_p.z < 5.0,
                    "Out-of-range bounds in {}: min={min_p:?} max={max_p:?}", sm.name);
                if st_shoes == 1 {
                    println!("  sm {:40} kind={} layer={} overlay={} verts={:5} tris={:5} main={:?} mask={:?}",
                        sm.name, sm.kind, sm.alpha_layer, sm.transparent_overlay,
                        sm.vertices.len(), sm.indices.len()/3,
                        sm.main_tex_path.as_deref().and_then(|s| Path::new(s).file_name()).and_then(|s| s.to_str()),
                        sm.mask_tex_path.as_deref().and_then(|s| Path::new(s).file_name()).and_then(|s| s.to_str()),
                    );
                }
            }
            if let Some(ref mut r) = renderer {
                r.set_meshes(&subs);
                r.render(&cam, [0.6, 0.25], 0.002, 1.0, 0.74, 4, 0.55, 0.0);
            }
        }
        let audit = rig.audit_loaded_character(&card, 0, &resp.warnings, &rig.build_render_meshes(&card, 0, &card.status.clothes_state, true, card.status.shoes_type, true, true, &pose, &me_tex));
        println!("Mina audit: {audit:?}");
    }

    #[test]
    fn test_five_bugfixes_rena_android21_arfoire_uncensor_mouth() {
        use crate::card::{load_card, FACE_SHAPE_NAMES};
        use std::path::{Path, PathBuf};

        // 1. Unit checks that run even without E:\koikatsu:
        // (a) SliderUnlocker full-span extrapolation on AnmKey
        let keys = vec![
            AnmKey { id: 0, pos: [0.0, -0.0013, 0.0], rot: [0.0, 0.0, 10.0], scale: [1.0, 1.0, 1.0] },
            AnmKey { id: 1, pos: [0.0, -0.00146, 0.0], rot: [0.0, 0.0, 9.0], scale: [1.0, 1.0, 1.0] },
            AnmKey { id: 24, pos: [0.0, -0.0150, 0.0], rot: [0.0, 0.0, 350.0], scale: [1.0, 1.0, 1.0] },
        ];
        let (p_ext, r_ext, _) = RigAssets::sample_anm_key_for_bone("cf_J_Eye08_s_L", &keys, -0.40);
        let expected_y = -0.0013 + (-0.0150 - (-0.0013)) * (-0.40);
        assert!((p_ext.y - expected_y).abs() < 1e-5, "SliderUnlocker full-span pos.y mismatch: got {} vs {}", p_ext.y, expected_y);
        assert!((r_ext.z - 18.0).abs() < 1e-3, "SliderUnlocker rot.z mismatch: got {}", r_ext.z);
        // Excluded bone keeps clamped rotation
        let (_, r_clamped, _) = RigAssets::sample_anm_key_for_bone("cf_J_MayuTip_s_L", &keys, -0.40);
        assert!((r_clamped.z - 10.0).abs() < 1e-3, "MayuTip rot must stay clamped on extrapolation");

        // (b) Koikatsu Eyes labels & 43 MouthCtrl patterns
        assert_eq!(FACE_SHAPE_NAMES[24], "Eyelid Shape 1 (Upper)");
        assert_eq!(FACE_SHAPE_NAMES[27], "Eyelid Shape 1 (Lower)");
        assert_eq!(FACE_SHAPE_NAMES[37], "Outer Eye Corner Height");
        assert_eq!(MOUTH_PATTERNS.len(), 43);
        assert_eq!(MOUTH_PATTERNS[0].tooth, ("_def_cl", "_def_op"));
        assert_eq!(MOUTH_PATTERNS[26].tooth, ("_def_cl", "_a_l_op"));

        // 2. Real-card integration checks when E:\koikatsu is available:
        let abdata = PathBuf::from(r"E:\koikatsu\abdata");
        if !abdata.exists() {
            return;
        }
        let worker = crate::backend::BackendWorker::spawn(
            "python".into(),
            PathBuf::from("python/kk_backend.py"),
            abdata,
            PathBuf::from("cache"),
        );
        let fetch = |seq: u64, cp: &str| {
            let mut card = load_card(Path::new(cp)).unwrap();
            let me_tex = card.ensure_me_textures_cached(Path::new("cache"));
            let cidx = (card.status.coordinate_type as usize).min(card.coordinates.len().saturating_sub(1));
            worker.send(crate::backend::build_request(&card, cidx, seq));
            let resp = loop {
                match worker.res_rx.recv().unwrap() {
                    crate::backend::BackendMsg::Ready(r) => break r,
                    crate::backend::BackendMsg::Error(e) => panic!("backend err: {e}"),
                    _ => {}
                }
            };
            let rig = RigAssets::load_from_response(&resp).unwrap();
            (card, me_tex, cidx, resp, rig)
        };

        let base_pose = PoseParams {
            animate: false,
            enable_breast_physics: false,
            enable_hair_physics: false,
            eye_open: 1.0,
            mouth_open: 0.0,
            ..Default::default()
        };

        // Bug 1 + Bug 4: Aihara Rena bra:shift must NOT dent body chest vertices vs bra:off, and uncensor body loads
        let rena_p = r"E:\koikatsu\UserData\chara\female\delinquent.png";
        if Path::new(rena_p).exists() {
            let (card, me_tex, _cidx, resp, rig) = fetch(1, rena_p);
            assert!(!resp.uncensors.is_empty(), "Installed female uncensors must be indexed");
            let mut st_off = [3u8; 9];
            st_off[2] = 3; // top:off, bra:off
            let mut st_shift = [3u8; 9];
            st_shift[2] = 1; // top:off, bra:shift
            let subs_off = rig.build_render_meshes(&card, 0, &st_off, true, 0, true, true, &base_pose, &me_tex);
            let subs_shift = rig.build_render_meshes(&card, 0, &st_shift, true, 0, true, true, &base_pose, &me_tex);
            let body_off = subs_off.iter().find(|s| s.name == "o_body_a").unwrap();
            let body_shift = subs_shift.iter().find(|s| s.name == "o_body_a").unwrap();
            assert!(body_off.vertices.len() > 8500, "Uncensor female o_body_a expected (>8500 verts), got {}", body_off.vertices.len());
            assert!(body_off.mask_tex_path.is_some(), "Body ColorMask (cf_body_00_mc) must be bound");
            let max_diff = body_off
                .vertices
                .iter()
                .zip(body_shift.vertices.iter())
                .map(|(a, b)| Vec3::from(a.position).distance(Vec3::from(b.position)))
                .fold(0.0f32, f32::max);
            assert!(max_diff < 1e-4, "bra:shift must not dent o_body_a chest vertices vs bra:off (max_diff={max_diff})");
        }

        // Bug 2: Android 21 hair accessory 40187 N_move overwrite (hair hangs down around head, not thrown backwards)
        let a21_p = r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20211121070343216_Android 21_Evaan.png";
        if Path::new(a21_p).exists() {
            let (card, me_tex, _cidx, _resp, rig) = fetch(2, a21_p);
            let subs = rig.build_render_meshes(&card, 0, &card.status.clothes_state, true, 0, true, true, &base_pose, &me_tex);
            let head_face = subs.iter().find(|s| s.name == "cf_O_face").unwrap();
            let face_y = head_face.vertices.iter().map(|v| v.position[1]).sum::<f32>() / head_face.vertices.len() as f32;
            let hair_acc: Vec<_> = subs.iter().filter(|s| s.name.starts_with("acc_1_")).collect();
            assert!(!hair_acc.is_empty(), "Android 21 acc_1 hair expected");
            let max_hair_y = hair_acc
                .iter()
                .flat_map(|s| s.vertices.iter().map(|v| v.position[1]))
                .fold(f32::MIN, f32::max);
            let min_hair_y = hair_acc
                .iter()
                .flat_map(|s| s.vertices.iter().map(|v| v.position[1]))
                .fold(f32::MAX, f32::min);
            // When thrown backwards (+90 deg double rotation), hair shot >0.35m above face_y and didn't reach below face_y.
            assert!(
                min_hair_y < face_y - 0.10 && max_hair_y < face_y + 0.30,
                "Android 21 hair misaligned: face_y={face_y:.3}, hair_y=[{min_hair_y:.3}..{max_hair_y:.3}]"
            );
        }

        // Bug 3 + Bug 5: Arfoire cf_m_eyeline_kage full opacity + Mouth Pattern 0 vs 26 tooth difference
        let arf_p = r"E:\koikatsu\UserData\chara\female\ModPack\Evaan\Koikatu_F_20200606203711020_Arfoire_Evaan.png";
        if Path::new(arf_p).exists() {
            let (card, me_tex, _cidx, _resp, rig) = fetch(3, arf_p);
            let subs = rig.build_render_meshes(&card, 0, &card.status.clothes_state, true, 0, true, true, &base_pose, &me_tex);
            let kage = subs
                .iter()
                .find(|s| s.name == "cf_O_eyeline" && s.main_tex_path.as_deref().is_some_and(|p| p.contains("_me_")))
                .expect("Arfoire ME cf_m_eyeline_kage submesh expected");
            assert!(
                (kage.base_color[3] - 1.0).abs() < 1e-4,
                "Arfoire ME cf_m_eyeline_kage must render at full 1.0 alpha, got {}",
                kage.base_color[3]
            );

            // Mouth Pattern 0 (Default open) vs Pattern 26 (A Large open) must produce distinct tooth geometry
            let mut p0 = base_pose.clone();
            p0.mouth_ptn = 0;
            p0.mouth_open = 1.0;
            let mut p26 = base_pose.clone();
            p26.mouth_ptn = 26;
            p26.mouth_open = 1.0;
            let s0 = rig.build_render_meshes(&card, 0, &card.status.clothes_state, true, 0, true, true, &p0, &me_tex);
            let s26 = rig.build_render_meshes(&card, 0, &card.status.clothes_state, true, 0, true, true, &p26, &me_tex);
            let t0 = s0.iter().find(|s| s.name == "cf_O_tooth").unwrap();
            let t26 = s26.iter().find(|s| s.name == "cf_O_tooth").unwrap();
            let tooth_diff = t0
                .vertices
                .iter()
                .zip(t26.vertices.iter())
                .map(|(a, b)| Vec3::from(a.position).distance(Vec3::from(b.position)))
                .fold(0.0f32, f32::max);
            assert!(tooth_diff > 0.002, "Mouth pattern 0 vs 26 must deform cf_O_tooth differently (diff={tooth_diff})");
        }
    }

    #[test]
    fn test_pose_corrective_bones_and_orange_goggles() {
        let abdata = std::path::PathBuf::from(r"E:\koikatsu\abdata");
        let card_p = Path::new("Lazy.png");
        if !abdata.exists() || !card_p.exists() {
            return;
        }
        let worker = crate::backend::BackendWorker::spawn(
            "python".to_string(),
            std::path::PathBuf::from("python/kk_backend.py"),
            abdata.clone(),
            std::path::PathBuf::from("cache"),
        );

        // 1) Pose corrective bones in GSit_00 (`Sit 1 · Maker`) + body slider preservation
        worker.send_extract_animation(1, "custom/custompose.unity3d", "GSit_00");
        let anim_path = loop {
            match worker.res_rx.recv().unwrap() {
                crate::backend::BackendMsg::AnimationExtracted { seq: 1, path, error, .. } => {
                    break path.unwrap_or_else(|| panic!("GSit_00 clip extraction failed: {:?}", error));
                }
                crate::backend::BackendMsg::Error(e) => panic!("backend err: {e}"),
                _ => {}
            }
        };
        let anim = std::sync::Arc::new(
            crate::pose::LoadedAnimation::load_json(Path::new(&anim_path))
                .expect("load GSit_00"),
        );

        let mut card = load_card(card_p).expect("load Lazy.png");
        // Put knee-high socks (cat 111 id 3) and apply non-default bust slider to verify Invariant #7
        card.coordinates[0].parts[6].id = 3;
        if let Some(bust_sz) = card.custom.body.shape_value_body.get_mut(4) {
            *bust_sz = 0.85;
        }
        // Apply サンプルSP3 coordinate card (contains orange swim goggles mod 123/1606) onto coord 1
        let sp3_p = Path::new(r"E:\koikatsu\UserData\coordinate\female\modpack\kkcoordef_20210315004228976.png");
        let has_sp3 = sp3_p.exists();
        if has_sp3 {
            let coord_card = crate::card::load_coordinate(sp3_p).expect("load sp3 coord");
            card.apply_coordinate(1, &coord_card, None);
        }

        let fetch_coord = |seq: u64, cidx: usize, c: &KoikatsuCard| -> RigAssets {
            worker.send(crate::backend::build_request(c, cidx, seq));
            loop {
                match worker.res_rx.recv().unwrap() {
                    crate::backend::BackendMsg::Ready(r) if r.seq == seq => {
                        assert!(r.ok, "extract seq={seq} failed: {:?}", r.error);
                        return RigAssets::load_from_response(&r).expect("load rig");
                    }
                    crate::backend::BackendMsg::Error(e) => panic!("backend err: {e}"),
                    _ => {}
                }
            }
        };

        let rig0 = fetch_coord(2, 0, &card);
        let bust = EffectiveBustState {
            sliders: PushupBodySliders::from_body_custom(&card.custom.body),
            flatten_nipples: false,
            pushup_active: false,
            active_source: "None",
            bra_worn: false,
            eff_firmness: 0.0,
        };
        let stand_pose = PoseParams::default();
        let mut sit_pose = PoseParams::default();
        sit_pose.custom_anim = Some(std::sync::Arc::clone(&anim));
        sit_pose.custom_anim_time = 0.22;

        let wm_stand = rig0.compute_bone_world_map(&card, 0, &stand_pose, &bust, ([Vec3::ZERO; 2], [Vec3::ZERO; 2]), false);
        let wm_sit = rig0.compute_bone_world_map(&card, 0, &sit_pose, &bust, ([Vec3::ZERO; 2], [Vec3::ZERO; 2]), false);

        // Corrective bones must be actively animated in GSit_00 (not frozen at standing rest!)
        let (_, r_kneef_stand, _) = decompose_trs_safe(wm_stand["cf_d_kneeF_L"]);
        let (_, r_kneef_sit, _) = decompose_trs_safe(wm_sit["cf_d_kneeF_L"]);
        let (_, r_leg_sit, _) = decompose_trs_safe(wm_sit["cf_j_leg01_L"]);
        let rel_kneef = (r_leg_sit.inverse() * r_kneef_sit).angle_between(Quat::IDENTITY).to_degrees();
        assert!(
            rel_kneef > 55.0 && r_kneef_stand.angle_between(r_kneef_sit).to_degrees() > 20.0,
            "cf_d_kneeF_L must rotate correctively in GSit_00 (rel_deg={rel_kneef:.1})"
        );
        let (s_leg_stand, _, _) = decompose_trs_safe(wm_stand["cf_s_leg_L"]);
        let (s_leg_sit, _, _) = decompose_trs_safe(wm_sit["cf_s_leg_L"]);
        assert!(
            s_leg_sit.x / s_leg_stand.x.max(1e-4) > 1.4 && s_leg_sit.z / s_leg_stand.z.max(1e-4) > 2.2,
            "cf_s_leg_L must receive animated scale in GSit_00 (stand={s_leg_stand:?} sit={s_leg_sit:?})"
        );

        // Body proportion slider bone (`cf_s_bust01_L`, in ShapeBodyInfoFemale::DstName) must stay scaled!
        let (s_bust_stand, _, _) = decompose_trs_safe(wm_stand["cf_s_bust01_L"]);
        let (s_bust_sit, _, _) = decompose_trs_safe(wm_sit["cf_s_bust01_L"]);
        assert!(
            (s_bust_stand - s_bust_sit).length() < 0.02,
            "Body proportion slider cf_s_bust01_L must be preserved during GSit_00: stand={s_bust_stand:?} sit={s_bust_sit:?}"
        );

        // Skinned meshes in GSit_00 must be finite and socks must sit cleanly over bent knee
        let sit_subs = rig0.build_render_meshes(&card, 0, &[0; 9], true, 0, true, true, &sit_pose, &HashMap::new());
        for sm in &sit_subs {
            for v in &sm.vertices {
                assert!(v.position[0].is_finite() && v.position[1].is_finite() && v.position[2].is_finite());
            }
        }
        let body_sm = sit_subs.iter().find(|s| s.name == "o_body_a").expect("o_body_a");
        let body_meshes = rig0.parts.get("body_uncensor")
            .filter(|p| !p.meshes.is_empty())
            .map(|p| p.meshes.as_slice())
            .unwrap_or(&rig0.base.body_meshes);
        let body_meta = body_meshes.iter().find(|m| m.meta.name == "o_body_a").expect("o_body_a meta");
        let sock_sm = sit_subs.iter().find(|s| s.name.starts_with("cloth_6_")).expect("cloth_6 socks");
        let knee_c = wm_sit["cf_j_leg01_L"].col(3).truncate();
        let is_leg_v = |vi: usize| -> bool {
            let sv = &body_meta.vertices[vi];
            (0..4).any(|k| {
                sv.weights[k] > 0.05
                    && body_meta.meta.bone_names.get(sv.bones[k] as usize)
                        .is_some_and(|bn| bn.contains("knee") || bn.contains("leg01_L"))
            })
        };
        let body_knee_max_z = body_sm.vertices.iter().enumerate()
            .filter(|&(vi, _)| is_leg_v(vi))
            .map(|(_, v)| Vec3::from(v.position))
            .filter(|p| p.distance(knee_c) < 0.09)
            .map(|p| p.z)
            .fold(f32::NEG_INFINITY, f32::max);
        let sock_knee_max_z = sock_sm.vertices.iter()
            .map(|v| Vec3::from(v.position))
            .filter(|p| p.distance(knee_c) < 0.09)
            .map(|p| p.z)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            body_knee_max_z < sock_knee_max_z,
            "Body knee must stay tucked inside knee-high socks in GSit_00: body_z={body_knee_max_z:.4} sock_z={sock_knee_max_z:.4}"
        );

        // Verify skirt stays stable (no thigh ping-pong jitter) across animated GSit_00 playback
        let mut anim_solver = DynamicBoneSolver::default();
        let mut prev_sk: Option<Vec<Vec3>> = None;
        let mut max_sk_frame_jump = 0.0f32;
        for step in 0..30 {
            let mut p = sit_pose.clone();
            p.custom_anim_time = step as f32 / 60.0;
            let subs = rig0.build_render_meshes_with_solver(
                &card, 0, &[0; 9], true, 0, true, true, &p, &HashMap::new(), 1.0 / 60.0, &mut anim_solver,
            );
            if let Some(sk) = subs.iter().find(|s| s.name.starts_with("cloth_1_")) {
                let pts: Vec<Vec3> = sk.vertices.iter().map(|v| Vec3::from(v.position)).collect();
                if step >= 5 {
                    if let Some(ref prev) = prev_sk {
                        let jump = pts
                            .iter()
                            .zip(prev.iter())
                            .map(|(a, b)| a.distance(*b))
                            .fold(0.0f32, f32::max);
                        max_sk_frame_jump = max_sk_frame_jump.max(jump);
                    }
                }
                prev_sk = Some(pts);
            }
        }
        assert!(
            max_sk_frame_jump < 0.035,
            "Skirt must not jitter violently during animated GSit_00 playback (max_jump={max_sk_frame_jump:.4}m)"
        );

        // 2) Orange reflective swim goggles (`サンプルSP3`, `acs_o_swimgoggles_r1`)
        if has_sp3 {
            let rig1 = fetch_coord(3, 1, &card);
            let subs = rig1.build_render_meshes(&card, 1, &[0; 9], true, 0, true, true, &stand_pose, &HashMap::new());
            let lens = subs
                .iter()
                .find(|s| s.name.contains("swimgoggles_r1"))
                .expect("acs_o_swimgoggles_r1 submesh expected on サンプルSP3");
            assert_eq!(lens.kind, 8, "Swim goggles lens must use toon_glasses shader kind 8");
            assert!(
                lens.base_color[3] >= 0.99,
                "Opaque swim goggles must keep _Color4.a == 1.0 (got {})",
                lens.base_color[3]
            );
            assert!(
                lens.color2[0] > 0.85 && lens.color2[1] > 0.55 && lens.color2[2] < 0.55,
                "Swim goggles GlassColor (_Color -> color2) must stay orange, got {:?}",
                lens.color2
            );
            assert!(
                lens.another_ramp_path.as_deref().is_some_and(|p| Path::new(p).exists()),
                "Swim goggles _GlassRamp must be extracted and bound (got {:?})",
                lens.another_ramp_path
            );
            assert!(
                lens.main_tex_path.as_deref().is_some_and(|p| Path::new(p).exists()),
                "Swim goggles _MainTex must be bound (got {:?})",
                lens.main_tex_path
            );
        }
    }
}
