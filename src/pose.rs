#![allow(dead_code)]
//! Parser & evaluator for Koikatsu Studio `.dat` poses (`PauseCtrl.PoseInfo`)
//! and extracted Unity `AnimationClip` tracks.

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Single bone TRS entry from a Koikatsu Studio `.dat` pose (`ChangeAmount`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct StudioChangeAmount {
    pub pos: [f32; 3],
    /// Unity Euler degrees (Z -> X -> Y intrinsic rotation order).
    pub rot_deg: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for StudioChangeAmount {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            rot_deg: [0.0; 3],
            scale: [1.0; 3],
        }
    }
}

impl StudioChangeAmount {
    /// Converts Unity Euler degrees (`Z -> X -> Y` intrinsic) into a unit `Quat`.
    pub fn quat(&self) -> Quat {
        Quat::from_rotation_y(self.rot_deg[1].to_radians())
            * Quat::from_rotation_x(self.rot_deg[0].to_radians())
            * Quat::from_rotation_z(self.rot_deg[2].to_radians())
    }
}

/// Parsed Koikatsu Studio pose (`.dat` saved by Studio's Pose Control).
#[derive(Debug, Clone)]
pub struct StudioPose {
    pub version: i32,
    pub sex: i32,
    pub name: String,
    pub group: i32,
    pub category: i32,
    pub no: i32,
    pub normalized_time: f32,
    pub enable_ik: bool,
    /// `[Body, RightArm, LeftArm, RightLeg, LeftLeg]` (Studio UI activeIK toggles).
    pub active_ik: [bool; 5],
    /// Map from Studio IK target ID (`0..=12`) to world-space target Transform.
    pub ik_entries: HashMap<i32, StudioChangeAmount>,
    pub enable_fk: bool,
    /// `[Hair, Neck, Breast, Body, RightHand, LeftHand, Skirt]`.
    pub active_fk: [bool; 7],
    /// Map from Studio `Bone_00` integer ID to FK Transform.
    pub fk_entries: HashMap<i32, StudioChangeAmount>,
    pub trailing_flags: [bool; 4],
}

impl StudioPose {
    /// Returns whether a bone belonging to Koikatsu Studio `Bone_00` `分類` (`bone_group`)
    /// is enabled by `active_fk` (`[Hair, Neck, Breast, Body, RHand, LHand, Skirt]`).
    pub fn is_fk_group_active(&self, bone_group: i32) -> bool {
        match bone_group {
            0..=4 => self.active_fk[3],   // Body (hips/torso/legs/arms)
            5 => self.active_fk[4],       // RightHand fingers
            6 => self.active_fk[5],       // LeftHand fingers
            7..=9 => self.active_fk[0],   // Hair
            10 => self.active_fk[1],      // Neck/Head
            11..=12 => self.active_fk[2], // Breast
            13 => self.active_fk[6],      // Skirt
            _ => true,
        }
    }
}

struct BinCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BinCursor<'a> {
    fn read_u8(&mut self) -> Result<u8, String> {
        if self.pos >= self.data.len() {
            return Err(format!("unexpected EOF at byte {}", self.pos));
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Ok(b)
    }

    fn read_bool(&mut self) -> Result<bool, String> {
        Ok(self.read_u8()? != 0)
    }

    fn read_i32(&mut self) -> Result<i32, String> {
        if self.pos + 4 > self.data.len() {
            return Err(format!("unexpected EOF reading i32 at byte {}", self.pos));
        }
        let v = i32::from_le_bytes(self.data[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        Ok(v)
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        if self.pos + 4 > self.data.len() {
            return Err(format!("unexpected EOF reading f32 at byte {}", self.pos));
        }
        let v = f32::from_le_bytes(self.data[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        Ok(v)
    }

    fn read_7bit_int(&mut self) -> Result<usize, String> {
        let mut val: usize = 0;
        let mut shift = 0u32;
        for _ in 0..5 {
            let b = self.read_u8()?;
            val |= ((b & 0x7f) as usize) << shift;
            if (b & 0x80) == 0 {
                return Ok(val);
            }
            shift += 7;
        }
        Err("malformed 7-bit string length".to_string())
    }

    fn read_string(&mut self) -> Result<String, String> {
        let len = self.read_7bit_int()?;
        if self.pos + len > self.data.len() {
            return Err(format!("string length {len} exceeds EOF at {}", self.pos));
        }
        let s = String::from_utf8_lossy(&self.data[self.pos..self.pos + len]).into_owned();
        self.pos += len;
        Ok(s)
    }

    fn read_change_amount(&mut self) -> Result<StudioChangeAmount, String> {
        let pos = [self.read_f32()?, self.read_f32()?, self.read_f32()?];
        let rot_deg = [self.read_f32()?, self.read_f32()?, self.read_f32()?];
        let scale = [self.read_f32()?, self.read_f32()?, self.read_f32()?];
        Ok(StudioChangeAmount { pos, rot_deg, scale })
    }
}

/// Parse a Koikatsu Studio `.dat` pose file from raw bytes.
pub fn parse_studio_pose_dat(bytes: &[u8]) -> Result<StudioPose, String> {
    let mut cur = BinCursor { data: bytes, pos: 0 };
    let header = cur.read_string()?;
    if header != "【pose】" {
        return Err(format!("invalid pose header: {header:?}"));
    }
    let version = cur.read_i32()?;
    let sex = cur.read_i32()?;
    let name = cur.read_string()?;
    let group = cur.read_i32()?;
    let category = cur.read_i32()?;
    let no = cur.read_i32()?;
    let normalized_time = cur.read_f32()?;

    let enable_ik = cur.read_bool()?;
    let mut active_ik = [true; 5];
    for flag in &mut active_ik {
        *flag = cur.read_bool()?;
    }
    let ik_cnt = cur.read_i32()?;
    if !(0..=1024).contains(&ik_cnt) {
        return Err(format!("implausible IK entry count: {ik_cnt}"));
    }
    let mut ik_entries = HashMap::with_capacity(ik_cnt as usize);
    for _ in 0..ik_cnt {
        let id = cur.read_i32()?;
        let ca = cur.read_change_amount()?;
        ik_entries.insert(id, ca);
    }

    let enable_fk = cur.read_bool()?;
    let mut active_fk = [false; 7];
    for flag in &mut active_fk {
        *flag = cur.read_bool()?;
    }
    let fk_cnt = cur.read_i32()?;
    if !(0..=4096).contains(&fk_cnt) {
        return Err(format!("implausible FK entry count: {fk_cnt}"));
    }
    let mut fk_entries = HashMap::with_capacity(fk_cnt as usize);
    for _ in 0..fk_cnt {
        let id = cur.read_i32()?;
        let ca = cur.read_change_amount()?;
        fk_entries.insert(id, ca);
    }

    let mut trailing_flags = [false; 4];
    if version >= 101 && cur.pos + 4 <= bytes.len() {
        for flag in &mut trailing_flags {
            *flag = cur.read_bool()?;
        }
    }

    // Exact port of `KK_Fix_PoseLoad.dll` (`IllusionFixes.PoseLoad`):
    // AI-Shoujo / HS2 `.dat` poses store right-hand base fingers (`22/25/28/31/34`) unflipped
    // around X (0 deg instead of Koikatsu's 180 deg rest orientation), opposite Z signs on
    // right-hand mid/tip fingers, unrotated thumb bases (`22/37`), and breast IDs `326..336`.
    // Without conversion, loading them on a Koikatsu rig twists the right palm/fingers 180 deg!
    let has_ai_breast_ids = fk_entries.keys().any(|&k| matches!(k, 326..=330 | 332..=336));
    let has_ai_extra_ids = fk_entries.keys().any(|&k| k >= 300);
    let unity_euler_q = |deg: [f32; 3]| -> Quat {
        Quat::from_rotation_y(deg[1].to_radians())
            * Quat::from_rotation_x(deg[0].to_radians())
            * Quat::from_rotation_z(deg[2].to_radians())
    };
    let quat_to_unity_deg = |q: Quat| -> [f32; 3] {
        let (ry, rx, rz) = q.normalize().to_euler(glam::EulerRot::YXZ);
        [
            rx.to_degrees().rem_euclid(360.0),
            ry.to_degrees().rem_euclid(360.0),
            rz.to_degrees().rem_euclid(360.0),
        ]
    };
    let trim_rot = |r: [f32; 3]| -> [f32; 3] {
        [
            r[0].rem_euclid(360.0),
            r[1].rem_euclid(360.0),
            r[2].rem_euclid(360.0),
        ]
    };

    let unflipped_r_fingers = [25, 28, 31, 34]
        .iter()
        .filter(|id| {
            fk_entries.get(id).is_some_and(|ca| {
                let q = unity_euler_q(ca.rot_deg);
                q.w.abs() > 0.65 && q.x.abs() < 0.55
            })
        })
        .count();
    let needs_ai_hs2_fix = has_ai_breast_ids || has_ai_extra_ids || unflipped_r_fingers >= 2;

    if has_ai_breast_ids {
        for (src_id, dst_id) in [
            (326, 53),
            (327, 54),
            (328, 55),
            (329, 56),
            (330, 57),
            (332, 59),
            (333, 60),
            (334, 61),
            (335, 62),
            (336, 63),
        ] {
            if let Some(ca) = fk_entries.remove(&src_id) {
                fk_entries.insert(dst_id, ca);
            }
        }
    }

    if needs_ai_hs2_fix {
        let thumb_base_off = unity_euler_q([90.0, 10.0, -20.0]);
        let thumb_mid_off = unity_euler_q([0.0, 0.0, 30.0]);
        for (&id, ca) in fk_entries.iter_mut() {
            let mut r = ca.rot_deg;
            if matches!(id, 22 | 25 | 28 | 31 | 34) {
                r = trim_rot([-r[0], 180.0 + r[1], 180.0 - r[2]]);
            } else if matches!(id, 23 | 26 | 29 | 32 | 35 | 24 | 27 | 30 | 33 | 36) {
                r = trim_rot([r[0], -r[1], -r[2]]);
            }
            if matches!(id, 37 | 22) {
                let q = unity_euler_q(r) * thumb_base_off;
                r = quat_to_unity_deg(q);
            } else if matches!(id, 38 | 23) {
                let q = unity_euler_q([0.0, 0.0, -r[1]]) * thumb_mid_off;
                r = quat_to_unity_deg(q);
            } else if matches!(id, 39 | 24) {
                r = trim_rot([0.0, 0.0, -r[1]]);
            }
            ca.rot_deg = r;
        }
    }

    Ok(StudioPose {
        version,
        sex,
        name,
        group,
        category,
        no,
        normalized_time,
        enable_ik,
        active_ik,
        ik_entries,
        enable_fk,
        active_fk,
        fk_entries,
        trailing_flags,
    })
}

/// Load & parse a Koikatsu Studio `.dat` pose file from disk.
pub fn load_studio_pose(path: &Path) -> Result<StudioPose, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    parse_studio_pose_dat(&bytes)
}

/// Per-bone sampled tracks decoded from a Unity `AnimationClip` in Koikatsu bundles.
/// Arrays are either empty (not driven by clip), length 1 (constant across clip),
/// or length `frame_count` (sampled uniformly at `fps`).
#[derive(Debug, Clone, Deserialize)]
pub struct AnimBoneTrack {
    pub bone: String,
    #[serde(default)]
    pub pos: Vec<[f32; 3]>,
    #[serde(default)]
    pub rot: Vec<[f32; 4]>,
    #[serde(default)]
    pub scale: Vec<[f32; 3]>,
}

/// Pre-sampled Koikatsu `AnimationClip` ready for real-time interpolation.
#[derive(Debug, Clone, Deserialize)]
pub struct LoadedAnimation {
    pub name: String,
    pub bundle: String,
    pub duration: f32,
    pub fps: f32,
    pub frame_count: usize,
    #[serde(default)]
    pub loop_time: bool,
    #[serde(default)]
    pub tracks: Vec<AnimBoneTrack>,
    #[serde(default)]
    pub total_binding_paths: usize,
    #[serde(default)]
    pub matched_binding_paths: usize,
}

#[inline]
fn sample_vec3_track(samples: &[[f32; 3]], f0: usize, f1: usize, alpha: f32) -> Option<Vec3> {
    match samples.len() {
        0 => None,
        1 => Some(Vec3::from(samples[0])),
        n => {
            let a = Vec3::from(samples[f0.min(n - 1)]);
            let b = Vec3::from(samples[f1.min(n - 1)]);
            Some(a.lerp(b, alpha))
        }
    }
}

#[inline]
fn sample_quat_track(samples: &[[f32; 4]], f0: usize, f1: usize, alpha: f32) -> Option<Quat> {
    match samples.len() {
        0 => None,
        1 => {
            let q = Quat::from_xyzw(samples[0][0], samples[0][1], samples[0][2], samples[0][3]);
            Some(if q.length_squared() > 1e-8 { q.normalize() } else { Quat::IDENTITY })
        }
        n => {
            let q0 = Quat::from_xyzw(samples[f0.min(n - 1)][0], samples[f0.min(n - 1)][1], samples[f0.min(n - 1)][2], samples[f0.min(n - 1)][3]);
            let mut q1 = Quat::from_xyzw(samples[f1.min(n - 1)][0], samples[f1.min(n - 1)][1], samples[f1.min(n - 1)][2], samples[f1.min(n - 1)][3]);
            let q0n = if q0.length_squared() > 1e-8 { q0.normalize() } else { Quat::IDENTITY };
            if q1.length_squared() > 1e-8 {
                q1 = q1.normalize();
            } else {
                q1 = q0n;
            }
            if q0n.dot(q1) < 0.0 {
                q1 = -q1;
            }
            Some(q0n.slerp(q1, alpha))
        }
    }
}

impl LoadedAnimation {
    /// Load a decoded animation JSON file produced by `kk_backend.py`.
    pub fn load_json(path: &Path) -> Result<Self, String> {
        let s = std::fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        serde_json::from_str(&s).map_err(|e| format!("invalid animation JSON {}: {e}", path.display()))
    }

    /// Convert elapsed playback time (in seconds) into `(f0, f1, alpha)` frame indices.
    pub fn frame_indices_at(&self, time_sec: f32, force_loop: bool) -> (usize, usize, f32) {
        if self.frame_count <= 1 || self.duration <= 1e-5 {
            return (0, 0, 0.0);
        }
        let max_idx = self.frame_count - 1;
        let is_loop = force_loop || self.loop_time;
        let local_t = if is_loop {
            time_sec.rem_euclid(self.duration)
        } else {
            time_sec.clamp(0.0, self.duration)
        };
        let frame_f = (local_t / self.duration) * (max_idx as f32);
        let f0 = (frame_f.floor() as usize).min(max_idx);
        let f1 = if f0 >= max_idx {
            if is_loop { 0 } else { max_idx }
        } else {
            f0 + 1
        };
        let alpha = (frame_f - (f0 as f32)).clamp(0.0, 1.0);
        (f0, f1, alpha)
    }

    /// Sample `(pos, rot, scale)` for every bone track in the clip at `time_sec`.
    pub fn sample_all(&self, time_sec: f32, force_loop: bool) -> Vec<(&str, Option<Vec3>, Option<Quat>, Option<Vec3>)> {
        let (f0, f1, alpha) = self.frame_indices_at(time_sec, force_loop);
        let mut out = Vec::with_capacity(self.tracks.len());
        for tr in &self.tracks {
            let p = sample_vec3_track(&tr.pos, f0, f1, alpha);
            let r = sample_quat_track(&tr.rot, f0, f1, alpha);
            let s = sample_vec3_track(&tr.scale, f0, f1, alpha);
            out.push((tr.bone.as_str(), p, r, s));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_studio_pose_dat_fk_and_ik() {
        let mut buf = Vec::new();
        let write_str = |out: &mut Vec<u8>, s: &str| {
            let b = s.as_bytes();
            assert!(b.len() < 128);
            out.push(b.len() as u8);
            out.extend_from_slice(b);
        };
        write_str(&mut buf, "【pose】");
        buf.extend_from_slice(&101i32.to_le_bytes()); // version
        buf.extend_from_slice(&1i32.to_le_bytes());   // sex
        write_str(&mut buf, "Test Pose");
        buf.extend_from_slice(&0i32.to_le_bytes());   // group
        buf.extend_from_slice(&1i32.to_le_bytes());   // category
        buf.extend_from_slice(&27i32.to_le_bytes());  // no
        buf.extend_from_slice(&0.5f32.to_le_bytes()); // normalizedTime
        buf.push(0); // enable_ik
        buf.extend_from_slice(&[1, 1, 1, 1, 1]); // active_ik[5]
        buf.extend_from_slice(&0i32.to_le_bytes()); // ik_cnt
        buf.push(1); // enable_fk
        buf.extend_from_slice(&[0, 1, 0, 1, 1, 1, 0]); // active_fk[7]
        buf.extend_from_slice(&1i32.to_le_bytes()); // fk_cnt = 1
        buf.extend_from_slice(&15i32.to_le_bytes()); // id = 15 (arm00_R)
        for v in [0.0f32, 0.0, 0.0, 10.0, 20.0, 30.0, 1.0, 1.0, 1.0] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf.extend_from_slice(&[1, 0, 1, 0]); // trailing

        let pose = parse_studio_pose_dat(&buf).expect("pose parse");
        assert_eq!(pose.version, 101);
        assert_eq!(pose.name, "Test Pose");
        assert_eq!(pose.group, 0);
        assert_eq!(pose.category, 1);
        assert_eq!(pose.no, 27);
        assert!(pose.enable_fk);
        assert!(!pose.enable_ik);
        assert!(pose.is_fk_group_active(3));  // Body
        assert!(!pose.is_fk_group_active(7)); // Hair
        let arm = pose.fk_entries.get(&15).expect("arm FK entry");
        assert_eq!(arm.rot_deg, [10.0, 20.0, 30.0]);
    }

    #[test]
    fn loads_all_studio_dat_poses_in_userdata_if_present() {
        let pose_dir = Path::new(r"E:\koikatsu\UserData\studio\pose");
        if !pose_dir.exists() {
            return;
        }
        let mut stack = vec![pose_dir.to_path_buf()];
        let mut total = 0usize;
        let mut fk_count = 0usize;
        let mut ik_count = 0usize;
        while let Some(dir) = stack.pop() {
            for ent in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = ent.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dat")) {
                    let parsed = load_studio_pose(&p)
                        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", p.display()));
                    total += 1;
                    if parsed.enable_fk { fk_count += 1; }
                    if parsed.enable_ik { ik_count += 1; }
                }
            }
        }
        assert!(total > 0, "expected .dat pose files in UserData/studio/pose");
        assert!(fk_count > 0 && ik_count > 0, "expected both FK ({fk_count}) and IK ({ik_count}) poses across {total} files");
    }

    #[test]
    fn loaded_animation_interpolates_and_loops_smoothly() {
        let anim = LoadedAnimation {
            name: "test".into(),
            bundle: "test".into(),
            duration: 1.0,
            fps: 2.0,
            frame_count: 3,
            loop_time: true,
            tracks: vec![AnimBoneTrack {
                bone: "cf_j_hips".into(),
                pos: vec![[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.0]],
                rot: vec![[0.0, 0.0, 0.0, 1.0]],
                scale: vec![],
            }],
            total_binding_paths: 1,
            matched_binding_paths: 1,
        };
        let samples = anim.sample_all(0.25, true);
        assert_eq!(samples.len(), 1);
        let (_, pos, rot, scl) = samples[0];
        let p = pos.unwrap();
        assert!((p.y - 0.5).abs() < 1e-4, "expected mid Y=0.5, got {}", p.y);
        assert!(rot.unwrap().length() > 0.999);
        assert!(scl.is_none());
    }

    #[test]
    fn ai_hs2_dat_pose_converts_right_hand_to_koikatsu_axes() {
        let vible_path = Path::new(r"E:\koikatsu\UserData\studio\pose\~Vible\vible standing v0.4\2021_0922_0051_21_248.dat");
        if vible_path.exists() {
            let pose = load_studio_pose(vible_path).expect("parse vible154");
            // AI/HS2 right base fingers (index01_R=25, middle01_R=28, ring01_R=31, little01_R=34)
            // must be flipped to Koikatsu's 180-deg X rest axis (|qx| > 0.70, not identity qw~1).
            for id in [25i32, 28, 31, 34] {
                let ca = pose.fk_entries.get(&id).unwrap_or_else(|| panic!("missing finger {id}"));
                let q = ca.quat();
                assert!(
                    q.x.abs() > 0.70,
                    "vible154 right base finger {id} should have KK 180deg X orientation, got rot={:?} q={q:?}",
                    ca.rot_deg
                );
            }
            // AI/HS2 breast IDs (326..336) should be remapped to KK (53..63)
            assert!(
                !pose.fk_entries.contains_key(&326) && !pose.fk_entries.contains_key(&332),
                "AI/HS2 breast IDs should be remapped to KK IDs"
            );
        }

        // Native KK pose (Bee.dat) already has KK right-hand base orientation and must stay intact.
        let bee_path = Path::new(r"E:\koikatsu\UserData\studio\pose\~Duck\v11 Kyle\Bathing\Bee.dat");
        if bee_path.exists() {
            let pose = load_studio_pose(bee_path).expect("parse Bee.dat");
            for id in [25i32, 28, 31, 34] {
                if let Some(ca) = pose.fk_entries.get(&id) {
                    let q = ca.quat();
                    assert!(
                        q.x.abs() > 0.70,
                        "native KK Bee.dat right base finger {id} must retain KK orientation, got rot={:?} q={q:?}",
                        ca.rot_deg
                    );
                }
            }
        }
    }
}
