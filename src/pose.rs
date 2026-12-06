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
}
