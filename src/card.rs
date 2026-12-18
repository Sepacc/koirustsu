#![allow(dead_code)]
//! Pure-Rust parser for Koikatsu / Koikatsu Party / Koikatsu Sunshine character cards (.png).

use rmpv::Value;
use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct UarResolveInfo {
    pub mod_id: String,
    pub slot: i32,
    pub property: String,
    pub category_no: i32,
}

#[derive(Debug, Clone)]
pub struct MatTexOverride {
    pub object_type: i32,
    pub coord_idx: i32,
    pub slot: i32,
    pub mat_name: String,
    pub property: String,
    pub tex_id: i32,
}

#[derive(Debug, Clone)]
pub struct MatFloatOverride {
    pub object_type: i32,
    pub coord_idx: i32,
    pub slot: i32,
    pub mat_name: String,
    pub property: String,
    pub value: f32,
}

#[derive(Debug, Clone)]
pub struct MatColorOverride {
    pub object_type: i32,
    pub coord_idx: i32,
    pub slot: i32,
    pub mat_name: String,
    pub property: String,
    pub color: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct MatShaderOverride {
    pub object_type: i32,
    pub coord_idx: i32,
    pub slot: i32,
    pub mat_name: String,
    pub shader_name: String,
}

#[derive(Debug, Clone, Default)]
pub struct HairAccCustomInfo {
    pub hair_gloss: bool,
    pub color_match: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PushupBodySliders {
    pub size: f32,
    pub vertical_position: f32,
    pub horizontal_angle: f32,
    pub horizontal_position: f32,
    pub vertical_angle: f32,
    pub depth: f32,
    pub roundness: f32,
    pub softness: f32,
    pub weight: f32,
    pub areola_depth: f32,
    pub nipple_width: f32,
    pub nipple_depth: f32,
}

impl Default for PushupBodySliders {
    fn default() -> Self {
        Self {
            size: 0.5,
            vertical_position: 0.5,
            horizontal_angle: 0.5,
            horizontal_position: 0.5,
            vertical_angle: 0.5,
            depth: 0.5,
            roundness: 0.5,
            softness: 0.5,
            weight: 0.5,
            areola_depth: 0.5,
            nipple_width: 0.5,
            nipple_depth: 0.5,
        }
    }
}

impl PushupBodySliders {
    pub fn from_body_custom(body: &BodyCustom) -> Self {
        let g = |i: usize| body.shape_value_body.get(i).copied().unwrap_or(0.5);
        Self {
            size: g(4),
            vertical_position: g(5),
            horizontal_angle: g(6),
            horizontal_position: g(7),
            vertical_angle: g(8),
            depth: g(9),
            roundness: g(10),
            softness: body.bust_softness,
            weight: body.bust_weight,
            areola_depth: g(11),
            nipple_width: g(12),
            nipple_depth: g(13),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PushupClothConfig {
    pub enabled: bool,
    pub firmness: f32,
    pub lift: f32,
    pub push_together: f32,
    pub squeeze: f32,
    pub center_nipples: f32,
    pub flatten_nipples: bool,
    pub use_advanced: bool,
    pub adv: PushupBodySliders,
}

impl Default for PushupClothConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            firmness: 0.90,
            lift: 0.60,
            push_together: 0.55,
            squeeze: 0.60,
            center_nipples: 0.50,
            flatten_nipples: true,
            use_advanced: false,
            adv: PushupBodySliders::default(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PushupData {
    pub has_data: bool,
    pub body: PushupBodySliders,
    pub bra: HashMap<usize, PushupClothConfig>,
    pub top: HashMap<usize, PushupClothConfig>,
}

#[derive(Debug, Clone)]
pub struct AbmBoneModifier {
    pub scale: [f32; 3],
    pub length: f32,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
}

impl Default for AbmBoneModifier {
    fn default() -> Self {
        Self {
            scale: [1.0, 1.0, 1.0],
            length: 1.0,
            pos: [0.0, 0.0, 0.0],
            rot: [0.0, 0.0, 0.0],
        }
    }
}

#[derive(Debug, Clone)]
pub struct MatRendererOverride {
    pub object_type: i32,
    pub coord_idx: i32,
    pub slot: i32,
    pub renderer_name: String,
    pub property: i32,
    pub value: String,
}

#[derive(Debug, Clone)]
pub struct KoikatsuCard {
    pub file_path: String,
    pub marker: String,
    pub version: String,
    pub product_no: i32,
    pub card_png_bytes: Vec<u8>,
    pub face_png_bytes: Vec<u8>,
    pub custom: CustomData,
    pub coordinates: Vec<CoordinateData>,
    pub parameter: ParameterData,
    pub status: StatusData,
    pub uar_info: Vec<UarResolveInfo>,
    pub me_textures: HashMap<i32, Vec<u8>>,
    pub me_tex_props: Vec<MatTexOverride>,
    pub me_float_props: Vec<MatFloatOverride>,
    pub me_color_props: Vec<MatColorOverride>,
    pub me_renderer_props: Vec<MatRendererOverride>,
    pub me_shader_props: Vec<MatShaderOverride>,
    pub hair_acc_custom: HashMap<(usize, usize), HairAccCustomInfo>,
    pub pushup: PushupData,
    pub kcox_overlays: HashMap<(usize, String), (Vec<u8>, bool)>,
    pub ksox_overlays: HashMap<String, Vec<u8>>,
    pub ksox_coord_overlays: HashMap<(usize, String), Vec<u8>>,
    pub kcox_cached_paths: HashMap<(usize, String), (String, bool)>,
    pub ksox_cached_paths: HashMap<String, String>,
    pub ksox_coord_cached_paths: HashMap<(usize, String), String>,
    pub abm_bone_data: HashMap<String, Vec<AbmBoneModifier>>,
    pub uncensor_body_guid: Option<String>,
}

#[inline]
fn fast_content_hash64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0x517cc1b727220a95 ^ (bytes.len() as u64);
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        h = (h.rotate_left(5) ^ w).wrapping_mul(0x517cc1b727220a95);
    }
    for &b in chunks.remainder() {
        h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(0x517cc1b727220a95);
    }
    h ^ (h >> 33)
}

fn write_cached_bytes_hashed(p: &Path, bytes: &[u8], tag: &str) {
    static WRITTEN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>> =
        std::sync::OnceLock::new();
    let set_lock = WRITTEN.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    if let Ok(guard) = set_lock.lock() {
        if guard.contains(p) {
            return;
        }
    }
    let already_ok = std::fs::metadata(p)
        .map(|m| m.is_file() && m.len() as usize == bytes.len())
        .unwrap_or(false);
    if !already_ok {
        if let Err(e) = std::fs::write(p, bytes) {
            crate::logger::warn("card_tex", format!("failed writing {tag}: {e}"));
            return;
        }
    }
    if let Ok(mut guard) = set_lock.lock() {
        if guard.len() > 4096 {
            guard.clear();
        }
        guard.insert(p.to_path_buf());
    }
}

impl KoikatsuCard {
    /// Save embedded MaterialEditor TextureDictionary PNGs & KCOX/KSOX overlays into `cache_dir/card_tex/`.
    pub fn ensure_me_textures_cached(&mut self, cache_dir: &Path) -> HashMap<i32, String> {
        let mut out = HashMap::new();
        self.kcox_cached_paths.clear();
        self.ksox_cached_paths.clear();
        self.ksox_coord_cached_paths.clear();
        if self.me_textures.is_empty()
            && self.kcox_overlays.is_empty()
            && self.ksox_overlays.is_empty()
            && self.ksox_coord_overlays.is_empty()
        {
            return out;
        }
        let dir = cache_dir.join("card_tex");
        let _ = std::fs::create_dir_all(&dir);
        let h = fast_content_hash64(self.file_path.as_bytes());
        let total_items = self.me_textures.len()
            + self.kcox_overlays.len()
            + self.ksox_overlays.len()
            + self.ksox_coord_overlays.len();

        enum TexJob<'a> {
            Me(i32, &'a [u8]),
            Kcox(usize, &'a str, &'a [u8], bool),
            Ksox(&'a str, &'a [u8]),
            KsoxCoord(usize, &'a str, &'a [u8]),
        }
        enum TexDone {
            Me(i32, String),
            Kcox(usize, String, String, bool),
            Ksox(String, String),
            KsoxCoord(usize, String, String),
        }

        let run_job = |job: &TexJob<'_>| -> TexDone {
            match *job {
                TexJob::Me(tid, bytes) => {
                    let ch = fast_content_hash64(bytes);
                    let p = dir.join(format!("{h:016x}_{ch:016x}_me_{tid}.png"));
                    write_cached_bytes_hashed(&p, bytes, &format!("me_tex {tid}"));
                    TexDone::Me(tid, p.to_string_lossy().into_owned())
                }
                TexJob::Kcox(cidx, slot, bytes, is_override) => {
                    let safe_slot: String = slot
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
                        .collect();
                    let ch = fast_content_hash64(bytes);
                    let p = dir.join(format!("{h:016x}_{ch:016x}_kcox_{cidx}_{safe_slot}.png"));
                    write_cached_bytes_hashed(&p, bytes, &format!("kcox {cidx}/{slot}"));
                    TexDone::Kcox(cidx, slot.to_string(), p.to_string_lossy().into_owned(), is_override)
                }
                TexJob::Ksox(k, bytes) => {
                    let safe_k: String = k
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
                        .collect();
                    let ch = fast_content_hash64(bytes);
                    let p = dir.join(format!("{h:016x}_{ch:016x}_ksox_{safe_k}.png"));
                    write_cached_bytes_hashed(&p, bytes, &format!("ksox {k}"));
                    TexDone::Ksox(k.to_string(), p.to_string_lossy().into_owned())
                }
                TexJob::KsoxCoord(cidx, k, bytes) => {
                    let safe_k: String = k
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
                        .collect();
                    let ch = fast_content_hash64(bytes);
                    let p = dir.join(format!("{h:016x}_{ch:016x}_ksox_c{cidx}_{safe_k}.png"));
                    write_cached_bytes_hashed(&p, bytes, &format!("ksox c{cidx}/{k}"));
                    TexDone::KsoxCoord(cidx, k.to_string(), p.to_string_lossy().into_owned())
                }
            }
        };

        let mut jobs: Vec<TexJob<'_>> = Vec::with_capacity(total_items);
        for (&tid, bytes) in &self.me_textures {
            jobs.push(TexJob::Me(tid, bytes));
        }
        for ((cidx, slot), (bytes, is_override)) in &self.kcox_overlays {
            jobs.push(TexJob::Kcox(*cidx, slot, bytes, *is_override));
        }
        for (k, bytes) in &self.ksox_overlays {
            jobs.push(TexJob::Ksox(k, bytes));
        }
        for ((cidx, k), bytes) in &self.ksox_coord_overlays {
            jobs.push(TexJob::KsoxCoord(*cidx, k, bytes));
        }

        let results: Vec<TexDone> = if jobs.len() >= 4 {
            let n_workers = std::thread::available_parallelism()
                .map(|n| n.get().clamp(2, 8))
                .unwrap_or(4)
                .min(jobs.len());
            let next_idx = std::sync::atomic::AtomicUsize::new(0);
            let slice = &jobs;
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..n_workers)
                    .map(|_| {
                        let nr = &next_idx;
                        let rj = &run_job;
                        scope.spawn(move || {
                            let mut local = Vec::new();
                            loop {
                                let i = nr.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                if i >= slice.len() {
                                    break;
                                }
                                local.push(rj(&slice[i]));
                            }
                            local
                        })
                    })
                    .collect();
                let mut all = Vec::with_capacity(jobs.len());
                for h in handles {
                    if let Ok(v) = h.join() {
                        all.extend(v);
                    }
                }
                all
            })
        } else {
            jobs.iter().map(&run_job).collect()
        };

        for done in results {
            match done {
                TexDone::Me(tid, path) => {
                    out.insert(tid, path);
                }
                TexDone::Kcox(cidx, slot, path, is_override) => {
                    self.kcox_cached_paths.insert((cidx, slot), (path, is_override));
                }
                TexDone::Ksox(k, path) => {
                    self.ksox_cached_paths.insert(k, path);
                }
                TexDone::KsoxCoord(cidx, k, path) => {
                    self.ksox_coord_cached_paths.insert((cidx, k), path);
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone, Default)]
pub struct CustomData {
    pub face: FaceCustom,
    pub body: BodyCustom,
    pub hair: HairCustom,
}

#[derive(Debug, Clone)]
pub struct PupilInfo {
    pub id: i32,
    pub base_color: [f32; 4],
    pub sub_color: [f32; 4],
    pub grad_mask_id: i32,
    pub grad_blend: f32,
    pub grad_offset_y: f32,
    pub grad_scale: f32,
}

impl Default for PupilInfo {
    fn default() -> Self {
        Self {
            id: 0,
            base_color: [0.22, 0.30, 0.55, 1.0],
            sub_color: [0.45, 0.58, 0.85, 1.0],
            grad_mask_id: 0,
            grad_blend: 0.5,
            grad_offset_y: 0.0,
            grad_scale: 0.5,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FaceCustom {
    pub head_id: i32,
    pub skin_id: i32,
    pub detail_id: i32,
    pub detail_power: f32,
    pub cheek_gloss_power: f32,
    pub eyebrow_id: i32,
    pub eyebrow_color: [f32; 4],
    pub nose_id: i32,
    pub pupil: [PupilInfo; 2],
    pub hl_up_id: i32,
    pub hl_up_color: [f32; 4],
    pub hl_down_id: i32,
    pub hl_down_color: [f32; 4],
    pub white_id: i32,
    pub white_base_color: [f32; 4],
    pub white_sub_color: [f32; 4],
    pub pupil_width: f32,
    pub pupil_height: f32,
    pub pupil_x: f32,
    pub pupil_y: f32,
    pub hl_up_y: f32,
    pub hl_down_y: f32,
    pub eyeline_up_id: i32,
    pub eyeline_up_weight: f32,
    pub eyeline_down_id: i32,
    pub eyeline_color: [f32; 4],
    /// Koikatsu "Eyebrows Show Through Hair": 0 = Config Decides, 1 = No, 2 = Yes
    pub foreground_eyebrow: u8,
    /// Koikatsu "Irises Show Through Hair": 0 = Config Decides, 1 = No, 2 = Yes
    pub foreground_eyes: u8,
    pub mole_id: i32,
    pub mole_color: [f32; 4],
    pub mole_layout: [f32; 4],
    pub paint_id: [i32; 2],
    pub paint_color: [[f32; 4]; 2],
    pub paint_layout_id: [i32; 2],
    pub paint_layout: [[f32; 4]; 2],
    pub lip_line_id: i32,
    pub lip_line_color: [f32; 4],
    pub lip_gloss_power: f32,
    pub double_tooth: bool,
    pub eyeshadow_id: i32,
    pub eyeshadow_color: [f32; 4],
    pub cheek_id: i32,
    pub cheek_color: [f32; 4],
    pub lip_id: i32,
    pub lip_color: [f32; 4],
    pub shape_value_face: Vec<f32>,
}

impl Default for FaceCustom {
    fn default() -> Self {
        Self {
            head_id: 0,
            skin_id: 0,
            detail_id: 0,
            detail_power: 0.0,
            cheek_gloss_power: 0.0,
            eyebrow_id: 0,
            eyebrow_color: [0.35, 0.22, 0.16, 1.0],
            nose_id: 0,
            pupil: [PupilInfo::default(), PupilInfo::default()],
            hl_up_id: 0,
            hl_up_color: [1.0, 1.0, 1.0, 1.0],
            hl_down_id: 0,
            hl_down_color: [1.0, 1.0, 1.0, 1.0],
            white_id: 0,
            white_base_color: [1.0, 1.0, 1.0, 1.0],
            white_sub_color: [0.85, 0.88, 0.94, 1.0],
            pupil_width: 0.5,
            pupil_height: 0.5,
            pupil_x: 0.5,
            pupil_y: 0.5,
            hl_up_y: 0.5,
            hl_down_y: 0.5,
            eyeline_up_id: 0,
            eyeline_up_weight: 0.5,
            eyeline_down_id: 0,
            eyeline_color: [0.12, 0.09, 0.09, 1.0],
            foreground_eyebrow: 0,
            foreground_eyes: 0,
            mole_id: 0,
            mole_color: [0.2, 0.15, 0.15, 1.0],
            mole_layout: [0.5, 0.4, 0.0, 0.5],
            paint_id: [0; 2],
            paint_color: [[1.0; 4]; 2],
            paint_layout_id: [0, 1],
            paint_layout: [[0.75, 0.25, 0.5, 0.7], [0.25, 0.25, 0.5, 0.7]],
            lip_line_id: 0,
            lip_line_color: [0.8, 0.45, 0.45, 1.0],
            lip_gloss_power: 0.3,
            double_tooth: false,
            eyeshadow_id: 0,
            eyeshadow_color: [0.8, 0.5, 0.6, 0.0],
            cheek_id: 0,
            cheek_color: [1.0, 0.55, 0.55, 0.5],
            lip_id: 0,
            lip_color: [0.9, 0.5, 0.55, 0.4],
            shape_value_face: vec![0.5; 52],
        }
    }
}

#[derive(Debug, Clone)]
pub struct BodyCustom {
    pub shape_value_body: Vec<f32>,
    pub bust_softness: f32,
    pub bust_weight: f32,
    pub skin_id: i32,
    pub detail_id: i32,
    pub detail_power: f32,
    pub skin_main_color: [f32; 4],
    pub skin_sub_color: [f32; 4],
    pub skin_gloss_power: f32,
    pub sunburn_id: i32,
    pub sunburn_color: [f32; 4],
    pub paint_id: [i32; 2],
    pub paint_color: [[f32; 4]; 2],
    pub paint_layout_id: [i32; 2],
    pub paint_layout: [[f32; 4]; 2],
    pub nip_id: i32,
    pub nip_color: [f32; 4],
    pub nip_gloss_power: f32,
    pub areola_size: f32,
    pub underhair_id: i32,
    pub underhair_color: [f32; 4],
    pub nail_color: [f32; 4],
}

impl Default for BodyCustom {
    fn default() -> Self {
        Self {
            shape_value_body: vec![0.5; 44],
            bust_softness: 0.5,
            bust_weight: 0.5,
            skin_id: 0,
            detail_id: 0,
            detail_power: 0.0,
            skin_main_color: [0.99, 0.87, 0.81, 1.0],
            skin_sub_color: [0.93, 0.72, 0.65, 1.0],
            skin_gloss_power: 0.2,
            sunburn_id: 0,
            sunburn_color: [0.8, 0.55, 0.45, 0.0],
            paint_id: [0; 2],
            paint_color: [[1.0; 4]; 2],
            paint_layout_id: [0; 2],
            paint_layout: [[0.5; 4]; 2],
            nip_id: 0,
            nip_color: [0.88, 0.56, 0.56, 1.0],
            nip_gloss_power: 0.5,
            areola_size: 0.5,
            underhair_id: 0,
            underhair_color: [0.2, 0.15, 0.12, 1.0],
            nail_color: [0.98, 0.82, 0.82, 1.0],
        }
    }
}

#[derive(Debug, Clone)]
pub struct HairPart {
    pub id: i32,
    pub base_color: [f32; 4],
    pub start_color: [f32; 4],
    pub end_color: [f32; 4],
    pub length: f32,
    pub outline_color: [f32; 4],
    pub acs_color: [[f32; 4]; 3],
}

impl Default for HairPart {
    fn default() -> Self {
        Self {
            id: 0,
            base_color: [0.55, 0.35, 0.25, 1.0],
            start_color: [0.45, 0.28, 0.20, 1.0],
            end_color: [0.65, 0.42, 0.30, 1.0],
            length: 0.5,
            outline_color: [0.1, 0.05, 0.05, 1.0],
            acs_color: [[1.0; 4]; 3],
        }
    }
}

#[derive(Debug, Clone)]
pub struct HairCustom {
    pub kind: i32,
    pub gloss_id: i32,
    pub parts: Vec<HairPart>,
}

impl Default for HairCustom {
    fn default() -> Self {
        Self {
            kind: 0,
            gloss_id: 0,
            parts: vec![HairPart::default(); 4],
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClothColorInfo {
    pub base_color: [f32; 4],
    pub pattern: i32,
    pub pattern_color: [f32; 4],
    pub tiling: [f32; 2],
}

impl Default for ClothColorInfo {
    fn default() -> Self {
        Self {
            base_color: [0.9, 0.9, 0.92, 1.0],
            pattern: 0,
            pattern_color: [0.2, 0.2, 0.25, 1.0],
            tiling: [0.5, 0.5],
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ClothPart {
    pub id: i32,
    pub color_info: Vec<ClothColorInfo>,
    pub embleme_id: i32,
    pub embleme_id_2: i32,
    pub hide_opt: [bool; 2],
}

#[derive(Debug, Clone)]
pub struct AccessoryPart {
    pub acc_type: i32,
    pub id: i32,
    pub parent_key: String,
    pub add_move: [[f32; 3]; 3],  // pos, rot, scale (Part 01 / N_move)
    pub add_move2: [[f32; 3]; 3], // pos, rot, scale (Part 02 / N_move2)
    pub color: [[f32; 4]; 4],
    pub hide_category: i32,
    pub no_shake: bool,
}

impl Default for AccessoryPart {
    fn default() -> Self {
        Self {
            acc_type: 120,
            id: 0,
            parent_key: String::new(),
            add_move: [[0.0; 3], [0.0; 3], [1.0; 3]],
            add_move2: [[0.0; 3], [0.0; 3], [1.0; 3]],
            color: [[1.0; 4]; 4],
            hide_category: 0,
            no_shake: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CoordinateData {
    pub parts: Vec<ClothPart>,       // 9 slots: top, bot, bra, shorts, gloves, panst, socks, inner_shoes, outer_shoes
    pub sub_parts_id: Vec<i32>,      // 3 slots: A, B, C (e.g. inner, jacket, collar/ribbon)
    pub hide_bra_opt: [bool; 2],
    pub hide_shorts_opt: [bool; 2],
    pub accessories: Vec<AccessoryPart>,
}

#[derive(Debug, Clone, Default)]
pub struct ParameterData {
    pub sex: i32,
    pub lastname: String,
    pub firstname: String,
    pub nickname: String,
    pub personality: i32,
    pub blood_type: i32,
    pub birth_month: i32,
    pub birth_day: i32,
    pub club_activities: i32,
    pub voice_rate: f32,
    pub attributes: Vec<String>,
}

impl ParameterData {
    pub fn full_name(&self) -> String {
        let joined = format!("{} {}", self.lastname.trim(), self.firstname.trim())
            .trim()
            .to_string();
        if joined.is_empty() {
            if !self.nickname.trim().is_empty() {
                self.nickname.clone()
            } else {
                "Unnamed".to_string()
            }
        } else {
            joined
        }
    }
}

#[derive(Debug, Clone)]
pub struct StatusData {
    pub coordinate_type: usize,
    pub clothes_state: [u8; 9],
    pub shoes_type: u8, // 0 = Indoors, 1 = Outdoors
    pub show_accessory: Vec<bool>,
    pub eyebrow_ptn: i32,
    pub eyes_ptn: i32,
    pub eyes_open_max: f32,
    pub eyes_blink: bool,
    pub mouth_ptn: i32,
    pub mouth_open_max: f32,
    pub eyes_look_ptn: i32,
    pub neck_look_ptn: i32,
    pub hoho_aka_rate: f32,
    pub nip_stand_rate: f32,
    pub hide_eyes_highlight: bool,
}

impl Default for StatusData {
    fn default() -> Self {
        Self {
            coordinate_type: 0,
            clothes_state: [0; 9],
            shoes_type: 1,
            show_accessory: vec![true; 20],
            eyebrow_ptn: 0,
            eyes_ptn: 0,
            eyes_open_max: 1.0,
            eyes_blink: true,
            mouth_ptn: 0,
            mouth_open_max: 0.0,
            eyes_look_ptn: 1,
            neck_look_ptn: 3,
            hoho_aka_rate: 0.0,
            nip_stand_rate: 0.0,
            hide_eyes_highlight: false,
        }
    }
}

pub const COORDINATE_NAMES: [&str; 7] = [
    "In School",
    "Going Home",
    "Gym Uniform",
    "Swimsuit",
    "Club Activities",
    "Casual Clothes",
    "Sleeping Over",
];

pub const CLOTH_SLOT_NAMES: [&str; 9] = [
    "Top",
    "Bottom",
    "Bra",
    "Shorts",
    "Gloves",
    "Tights",
    "Socks",
    "Inner Shoes",
    "Outer Shoes",
];

pub const BODY_SHAPE_NAMES: [&str; 44] = [
    "Height", "Head Size", "Neck Width", "Neck Thick", "Bust Size", "Bust Y", "Bust X", "Bust Dir",
    "Bust Droop", "Bust Angle", "Bust Soft", "Areola Size", "Nipple Thick", "Nipple Erect",
    "Shoulder W", "Shoulder T", "Upper Torso W", "Upper Torso T", "Lower Torso W", "Lower Torso T",
    "Waist Pos", "Waist Width", "Waist Thick", "Hip Width", "Hip Thick", "Butt Size", "Butt Angle",
    "Thigh Top W", "Thigh Top T", "Thigh Mid W", "Thigh Mid T", "Knee W", "Knee T",
    "Calf Size", "Ankle W", "Ankle T", "Shoulder Muscle", "Upper Arm W", "Upper Arm T",
    "Elbow W", "Elbow T", "Forearm W", "Forearm T", "Wrist Size",
];

pub const FACE_SHAPE_NAMES: [&str; 52] = [
    // General (0..6)
    "Face Width", "Upper Face Depth", "Upper Face Height", "Upper Face Size", "Lower Face Depth", "Lower Face Width",
    // Jaw (6..14)
    "Lower Jaw Vertical Position", "Lower Jaw Depth", "Jaw Vertical Position", "Jaw Width", "Jaw Depth", "Chin Vertical Position", "Chin Depth", "Chin Width",
    // Cheeks (14..19)
    "Cheekbone Width", "Cheekbone Depth", "Cheek Width", "Cheek Depth", "Cheek Vertical Position",
    // Eyebrows (19..24)
    "Eyebrow Vertical Position", "Eyebrow Spacing", "Eyebrow Angle", "Inner Eyebrow Shape", "Outer Eyebrow Shape",
    // Eyes (24..38) — exact Koikatsu Eyes tab order
    "Eyelid Shape 1 (Upper)", "Eyelid Shape 2 (Upper)", "Eyelid Shape 3 (Upper)",
    "Eyelid Shape 1 (Lower)", "Eyelid Shape 2 (Lower)", "Eyelid Shape 3 (Lower)",
    "Eye Vertical Position", "Eye Spacing", "Eye Depth", "Eye Rotation", "Eye Height", "Eye Width",
    "Inner Eye Corner Height", "Outer Eye Corner Height",
    // Nose (38..41)
    "Nose Tip Height", "Nose Vertical Position", "Nose Ridge Height",
    // Mouth (41..47)
    "Mouth Vertical Position", "Mouth Width", "Mouth Depth", "Upper Lip Depth", "Lower Lip Depth", "Mouth Corner Shape",
    // Ears (47..52)
    "Ear Size", "Ear Angle (Y Axis)", "Ear Angle (Z Axis)", "Upper Ear Shape", "Lower Ear Shape",
];

fn find_png_iend_end(data: &[u8]) -> Option<usize> {
    if data.len() < 8 || &data[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let mut pos = 8;
    while pos + 12 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        let ctype = &data[pos + 4..pos + 8];
        let next = pos.checked_add(12)?.checked_add(len)?;
        if next > data.len() {
            return None;
        }
        if ctype == b"IEND" {
            return Some(next);
        }
        pos = next;
    }
    None
}

fn read_i32(data: &[u8], pos: &mut usize) -> Result<i32, String> {
    if *pos + 4 > data.len() {
        return Err("Unexpected EOF reading i32".into());
    }
    let v = i32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
    *pos += 4;
    Ok(v)
}

fn read_i64(data: &[u8], pos: &mut usize) -> Result<i64, String> {
    if *pos + 8 > data.len() {
        return Err("Unexpected EOF reading i64".into());
    }
    let v = i64::from_le_bytes(data[*pos..*pos + 8].try_into().unwrap());
    *pos += 8;
    Ok(v)
}

fn read_7bit_str(data: &[u8], pos: &mut usize) -> Result<String, String> {
    let mut len: usize = 0;
    let mut shift = 0;
    loop {
        if *pos >= data.len() {
            return Err("Unexpected EOF reading string length".into());
        }
        let b = data[*pos];
        *pos += 1;
        len |= ((b & 0x7F) as usize) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
    }
    if *pos + len > data.len() {
        return Err("Unexpected EOF reading string bytes".into());
    }
    let s = String::from_utf8_lossy(&data[*pos..*pos + len]).into_owned();
    *pos += len;
    Ok(s)
}

fn unpack_msgpack(bytes: &[u8]) -> Result<Value, String> {
    let mut cur = Cursor::new(bytes);
    rmpv::decode::read_value(&mut cur).map_err(|e| format!("MsgPack decode error: {e}"))
}

fn val_map(v: &Value) -> HashMap<&str, &Value> {
    let mut m = HashMap::new();
    if let Value::Map(entries) = v {
        for (k, val) in entries {
            if let Some(ks) = k.as_str() {
                m.insert(ks, val);
            }
        }
    }
    m
}

fn val_i32(v: Option<&&Value>, default: i32) -> i32 {
    v.and_then(|x| x.as_i64()).map(|n| n as i32).unwrap_or(default)
}

fn val_f32(v: Option<&&Value>, default: f32) -> f32 {
    v.and_then(|x| x.as_f64()).map(|n| n as f32).unwrap_or(default)
}

fn val_bool(v: Option<&&Value>, default: bool) -> bool {
    v.and_then(|x| x.as_bool()).unwrap_or(default)
}

fn val_str(v: Option<&&Value>) -> String {
    v.and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn val_color(v: Option<&&Value>, default: [f32; 4]) -> [f32; 4] {
    if let Some(Value::Array(arr)) = v {
        if arr.len() >= 4 {
            return [
                arr[0].as_f64().unwrap_or(default[0] as f64) as f32,
                arr[1].as_f64().unwrap_or(default[1] as f64) as f32,
                arr[2].as_f64().unwrap_or(default[2] as f64) as f32,
                arr[3].as_f64().unwrap_or(default[3] as f64) as f32,
            ];
        }
    }
    default
}

fn val_vec3(v: Option<&&Value>, default: [f32; 3]) -> [f32; 3] {
    if let Some(Value::Array(arr)) = v {
        if arr.len() >= 3 {
            return [
                arr[0].as_f64().unwrap_or(default[0] as f64) as f32,
                arr[1].as_f64().unwrap_or(default[1] as f64) as f32,
                arr[2].as_f64().unwrap_or(default[2] as f64) as f32,
            ];
        }
    }
    default
}

fn val_f32_vec(v: Option<&&Value>, expected_len: usize) -> Vec<f32> {
    if let Some(Value::Array(arr)) = v {
        let mut out: Vec<f32> = arr.iter().map(|x| x.as_f64().unwrap_or(0.5) as f32).collect();
        if out.len() < expected_len {
            out.resize(expected_len, 0.5);
        }
        out
    } else {
        vec![0.5; expected_len]
    }
}

fn val_i32_pair(v: Option<&&Value>, def: [i32; 2]) -> [i32; 2] {
    if let Some(Value::Array(arr)) = v {
        [
            arr.first().and_then(|x| x.as_i64()).map(|n| n as i32).unwrap_or(def[0]),
            arr.get(1).and_then(|x| x.as_i64()).map(|n| n as i32).unwrap_or(def[1]),
        ]
    } else {
        def
    }
}

fn val_vec4(v: Option<&&Value>, def: [f32; 4]) -> [f32; 4] {
    if let Some(Value::Array(arr)) = v {
        if arr.len() >= 4 {
            return [
                arr[0].as_f64().unwrap_or(def[0] as f64) as f32,
                arr[1].as_f64().unwrap_or(def[1] as f64) as f32,
                arr[2].as_f64().unwrap_or(def[2] as f64) as f32,
                arr[3].as_f64().unwrap_or(def[3] as f64) as f32,
            ];
        }
    }
    def
}

fn val_vec4_pair(v: Option<&&Value>, def: [[f32; 4]; 2]) -> [[f32; 4]; 2] {
    if let Some(Value::Array(arr)) = v {
        [
            arr.first().map(|x| val_vec4(Some(&x), def[0])).unwrap_or(def[0]),
            arr.get(1).map(|x| val_vec4(Some(&x), def[1])).unwrap_or(def[1]),
        ]
    } else {
        def
    }
}

fn val_color_pair(v: Option<&&Value>, def: [[f32; 4]; 2]) -> [[f32; 4]; 2] {
    if let Some(Value::Array(arr)) = v {
        [
            arr.first().map(|x| val_color(Some(&x), def[0])).unwrap_or(def[0]),
            arr.get(1).map(|x| val_color(Some(&x), def[1])).unwrap_or(def[1]),
        ]
    } else {
        def
    }
}

fn parse_pupil(v: &Value) -> PupilInfo {
    let m = val_map(v);
    PupilInfo {
        id: val_i32(m.get("id"), 0),
        base_color: val_color(m.get("baseColor"), [0.22, 0.30, 0.55, 1.0]),
        sub_color: val_color(m.get("subColor"), [0.45, 0.58, 0.85, 1.0]),
        grad_mask_id: val_i32(m.get("gradMaskId"), 0),
        grad_blend: val_f32(m.get("gradBlend"), 0.5),
        grad_offset_y: val_f32(m.get("gradOffsetY"), 0.0),
        grad_scale: val_f32(m.get("gradScale"), 0.5),
    }
}

fn parse_custom(chunk: &[u8]) -> Result<CustomData, String> {
    let mut pos = 0usize;
    let face_len = read_i32(chunk, &mut pos)? as usize;
    let face_val = unpack_msgpack(&chunk[pos..pos + face_len])?;
    pos += face_len;

    let body_len = read_i32(chunk, &mut pos)? as usize;
    let body_val = unpack_msgpack(&chunk[pos..pos + body_len])?;
    pos += body_len;

    let hair_len = read_i32(chunk, &mut pos)? as usize;
    let hair_val = unpack_msgpack(&chunk[pos..pos + hair_len])?;

    let fm = val_map(&face_val);
    let mut pupils = [PupilInfo::default(), PupilInfo::default()];
    if let Some(Value::Array(arr)) = fm.get("pupil") {
        if let Some(p0) = arr.first() {
            pupils[0] = parse_pupil(p0);
        }
        if let Some(p1) = arr.get(1) {
            pupils[1] = parse_pupil(p1);
        } else {
            pupils[1] = pupils[0].clone();
        }
    }
    let makeup_m = fm.get("baseMakeup").map(|v| val_map(v)).unwrap_or_default();

    let face = FaceCustom {
        head_id: val_i32(fm.get("headId"), 0),
        skin_id: val_i32(fm.get("skinId"), 0),
        detail_id: val_i32(fm.get("detailId"), 0),
        detail_power: val_f32(fm.get("detailPower"), 0.0),
        cheek_gloss_power: val_f32(fm.get("cheekGlossPower"), 0.0),
        eyebrow_id: val_i32(fm.get("eyebrowId"), 0),
        eyebrow_color: val_color(fm.get("eyebrowColor"), [0.35, 0.22, 0.16, 1.0]),
        nose_id: val_i32(fm.get("noseId"), 0),
        pupil: pupils,
        hl_up_id: val_i32(fm.get("hlUpId"), 0),
        hl_up_color: val_color(fm.get("hlUpColor"), [1.0; 4]),
        hl_down_id: val_i32(fm.get("hlDownId"), 0),
        hl_down_color: val_color(fm.get("hlDownColor"), [1.0; 4]),
        white_id: val_i32(fm.get("whiteId"), 0),
        white_base_color: val_color(fm.get("whiteBaseColor"), [1.0; 4]),
        white_sub_color: val_color(fm.get("whiteSubColor"), [0.85, 0.88, 0.94, 1.0]),
        pupil_width: val_f32(fm.get("pupilWidth"), 0.5),
        pupil_height: val_f32(fm.get("pupilHeight"), 0.5),
        pupil_x: val_f32(fm.get("pupilX"), 0.5),
        pupil_y: val_f32(fm.get("pupilY"), 0.5),
        hl_up_y: val_f32(fm.get("hlUpY"), 0.5),
        hl_down_y: val_f32(fm.get("hlDownY"), 0.5),
        eyeline_up_id: val_i32(fm.get("eyelineUpId"), 0),
        eyeline_up_weight: val_f32(fm.get("eyelineUpWeight"), 0.5),
        eyeline_down_id: val_i32(fm.get("eyelineDownId"), 0),
        eyeline_color: val_color(fm.get("eyelineColor"), [0.12, 0.09, 0.09, 1.0]),
        foreground_eyebrow: val_i32(fm.get("foregroundEyebrow"), 0).clamp(0, 2) as u8,
        foreground_eyes: val_i32(fm.get("foregroundEyes"), 0).clamp(0, 2) as u8,
        mole_id: val_i32(fm.get("moleId"), 0),
        mole_color: val_color(fm.get("moleColor"), [0.2, 0.15, 0.15, 1.0]),
        mole_layout: val_vec4(fm.get("moleLayout"), [0.5, 0.4, 0.0, 0.5]),
        paint_id: val_i32_pair(makeup_m.get("paintId").or_else(|| fm.get("paintId")), [0; 2]),
        paint_color: val_color_pair(makeup_m.get("paintColor").or_else(|| fm.get("paintColor")), [[1.0; 4]; 2]),
        paint_layout_id: val_i32_pair(makeup_m.get("paintLayoutId").or_else(|| fm.get("paintLayoutId")), [0, 1]),
        paint_layout: val_vec4_pair(
            makeup_m.get("paintLayout").or_else(|| fm.get("paintLayout")),
            [[0.75, 0.25, 0.5, 0.7], [0.25, 0.25, 0.5, 0.7]],
        ),
        lip_line_id: val_i32(fm.get("lipLineId"), 0),
        lip_line_color: val_color(fm.get("lipLineColor"), [0.8, 0.45, 0.45, 1.0]),
        lip_gloss_power: val_f32(fm.get("lipGlossPower"), 0.3),
        double_tooth: val_bool(fm.get("doubleTooth"), false),
        eyeshadow_id: val_i32(makeup_m.get("eyeshadowId"), 0),
        eyeshadow_color: val_color(makeup_m.get("eyeshadowColor"), [0.8, 0.5, 0.6, 0.0]),
        cheek_id: val_i32(makeup_m.get("cheekId"), 0),
        cheek_color: val_color(makeup_m.get("cheekColor"), [1.0, 0.55, 0.55, 0.5]),
        lip_id: val_i32(makeup_m.get("lipId"), 0),
        lip_color: val_color(makeup_m.get("lipColor"), [0.9, 0.5, 0.55, 0.4]),
        shape_value_face: val_f32_vec(fm.get("shapeValueFace"), 52),
    };

    let bm = val_map(&body_val);
    let body = BodyCustom {
        shape_value_body: val_f32_vec(bm.get("shapeValueBody"), 44),
        bust_softness: val_f32(bm.get("bustSoftness"), 0.5),
        bust_weight: val_f32(bm.get("bustWeight"), 0.5),
        skin_id: val_i32(bm.get("skinId"), 0),
        detail_id: val_i32(bm.get("detailId"), 0),
        detail_power: val_f32(bm.get("detailPower"), 0.0),
        skin_main_color: val_color(bm.get("skinMainColor"), [0.99, 0.87, 0.81, 1.0]),
        skin_sub_color: val_color(bm.get("skinSubColor"), [0.93, 0.72, 0.65, 1.0]),
        skin_gloss_power: val_f32(bm.get("skinGlossPower"), 0.2),
        sunburn_id: val_i32(bm.get("sunburnId"), 0),
        sunburn_color: val_color(bm.get("sunburnColor"), [0.8, 0.55, 0.45, 0.0]),
        paint_id: val_i32_pair(bm.get("paintId"), [0; 2]),
        paint_color: val_color_pair(bm.get("paintColor"), [[1.0; 4]; 2]),
        paint_layout_id: val_i32_pair(bm.get("paintLayoutId"), [0; 2]),
        paint_layout: val_vec4_pair(bm.get("paintLayout"), [[0.5; 4]; 2]),
        nip_id: val_i32(bm.get("nipId"), 0),
        nip_color: val_color(bm.get("nipColor"), [0.88, 0.56, 0.56, 1.0]),
        nip_gloss_power: val_f32(bm.get("nipGlossPower"), 0.5),
        areola_size: val_f32(bm.get("areolaSize"), 0.5),
        underhair_id: val_i32(bm.get("underhairId"), 0),
        underhair_color: val_color(bm.get("underhairColor"), [0.2, 0.15, 0.12, 1.0]),
        nail_color: val_color(bm.get("nailColor"), [0.98, 0.82, 0.82, 1.0]),
    };

    let hm = val_map(&hair_val);
    let mut parts = Vec::new();
    if let Some(Value::Array(arr)) = hm.get("parts") {
        for pv in arr {
            let pm = val_map(pv);
            let mut acs_color = [[1.0; 4]; 3];
            if let Some(Value::Array(ac)) = pm.get("acsColor") {
                for (i, cv) in ac.iter().take(3).enumerate() {
                    acs_color[i] = val_color(Some(&cv), [1.0; 4]);
                }
            }
            parts.push(HairPart {
                id: val_i32(pm.get("id"), 0),
                base_color: val_color(pm.get("baseColor"), [0.55, 0.35, 0.25, 1.0]),
                start_color: val_color(pm.get("startColor"), [0.45, 0.28, 0.20, 1.0]),
                end_color: val_color(pm.get("endColor"), [0.65, 0.42, 0.30, 1.0]),
                length: val_f32(pm.get("length"), 0.5),
                outline_color: val_color(pm.get("outlineColor"), [0.1, 0.05, 0.05, 1.0]),
                acs_color,
            });
        }
    }
    while parts.len() < 4 {
        parts.push(HairPart::default());
    }

    Ok(CustomData {
        face,
        body,
        hair: HairCustom {
            kind: val_i32(hm.get("kind"), 0),
            gloss_id: val_i32(hm.get("glossId"), 0),
            parts,
        },
    })
}

fn parse_coordinate_blob(bytes: &[u8]) -> Result<CoordinateData, String> {
    let mut pos = 0usize;
    if pos + 4 > bytes.len() {
        return Err("Coordinate payload too short".into());
    }
    let clen = read_i32(bytes, &mut pos)? as usize;
    if pos + clen > bytes.len() {
        return Err("Coordinate clothes block extends past EOF".into());
    }
    let cval = unpack_msgpack(&bytes[pos..pos + clen])?;
    pos += clen;

    let mut coord = CoordinateData::default();
    let cm = val_map(&cval);
    if let Some(Value::Array(parts_arr)) = cm.get("parts") {
        for pv in parts_arr {
            let pm = val_map(pv);
            let mut color_info = Vec::new();
            if let Some(Value::Array(ci_arr)) = pm.get("colorInfo") {
                for civ in ci_arr {
                    let cim = val_map(civ);
                    let tiling = match cim.get("tiling") {
                        Some(Value::Array(arr)) if arr.len() >= 2 => [
                            arr[0].as_f64().unwrap_or(0.5) as f32,
                            arr[1].as_f64().unwrap_or(0.5) as f32,
                        ],
                        _ => [0.5, 0.5],
                    };
                    color_info.push(ClothColorInfo {
                        base_color: val_color(cim.get("baseColor"), [0.9, 0.9, 0.92, 1.0]),
                        pattern: val_i32(cim.get("pattern"), 0),
                        pattern_color: val_color(cim.get("patternColor"), [0.2, 0.2, 0.25, 1.0]),
                        tiling,
                    });
                }
            }
            let mut hide_opt = [false; 2];
            if let Some(Value::Array(ho)) = pm.get("hideOpt") {
                for (i, b) in ho.iter().take(2).enumerate() {
                    hide_opt[i] = b.as_bool().unwrap_or(false);
                }
            }
            coord.parts.push(ClothPart {
                id: val_i32(pm.get("id"), 0),
                color_info,
                embleme_id: val_i32(pm.get("emblemeId"), 0),
                embleme_id_2: val_i32(pm.get("emblemeId2"), 0),
                hide_opt,
            });
        }
    }
    if let Some(Value::Array(sp_arr)) = cm.get("subPartsId") {
        coord.sub_parts_id = sp_arr.iter().map(|v| v.as_i64().unwrap_or(0) as i32).collect();
    }
    if let Some(Value::Array(hb)) = cm.get("hideBraOpt") {
        for (i, b) in hb.iter().take(2).enumerate() {
            coord.hide_bra_opt[i] = b.as_bool().unwrap_or(false);
        }
    }
    if let Some(Value::Array(hs)) = cm.get("hideShortsOpt") {
        for (i, b) in hs.iter().take(2).enumerate() {
            coord.hide_shorts_opt[i] = b.as_bool().unwrap_or(false);
        }
    }

    if pos + 4 <= bytes.len() {
        let alen = read_i32(bytes, &mut pos)? as usize;
        if pos + alen <= bytes.len() {
            if let Ok(aval) = unpack_msgpack(&bytes[pos..pos + alen]) {
                let am = val_map(&aval);
                if let Some(Value::Array(aparts)) = am.get("parts") {
                    for ap in aparts {
                        let apm = val_map(ap);
                        let mut add_move = [[0.0; 3], [0.0; 3], [1.0; 3]];
                        let mut add_move2 = [[0.0; 3], [0.0; 3], [1.0; 3]];
                        if let Some(Value::Array(am_arr)) = apm.get("addMove") {
                            // Koikatsu saves addMove as [2, 3, [[p0],[r0],[s0],[p1],[r1],[s1]]]
                            let rows: &[Value] = if am_arr.len() == 3 {
                                if let Value::Array(inner) = &am_arr[2] {
                                    inner.as_slice()
                                } else {
                                    am_arr.as_slice()
                                }
                            } else {
                                am_arr.as_slice()
                            };
                            for (i, v) in rows.iter().take(3).enumerate() {
                                add_move[i] = val_vec3(Some(&v), add_move[i]);
                            }
                            for (i, v) in rows.iter().skip(3).take(3).enumerate() {
                                add_move2[i] = val_vec3(Some(&v), add_move2[i]);
                            }
                        }
                        let mut color = [[1.0; 4]; 4];
                        if let Some(Value::Array(c_arr)) = apm.get("color") {
                            for (i, v) in c_arr.iter().take(4).enumerate() {
                                color[i] = val_color(Some(&v), [1.0; 4]);
                            }
                        }
                        coord.accessories.push(AccessoryPart {
                            acc_type: val_i32(apm.get("type"), 120),
                            id: val_i32(apm.get("id"), 0),
                            parent_key: val_str(apm.get("parentKey")),
                            add_move,
                            add_move2,
                            color,
                            hide_category: val_i32(apm.get("hideCategory"), 0),
                            no_shake: val_bool(apm.get("noShake"), false),
                        });
                    }
                }
            }
        }
    }
    Ok(coord)
}

fn parse_coordinates(chunk: &[u8]) -> Result<Vec<CoordinateData>, String> {
    let val = unpack_msgpack(chunk)?;
    let mut out = Vec::new();
    if let Value::Array(arr) = val {
        for item in arr {
            let bytes = match item {
                Value::Binary(b) => b,
                _ => continue,
            };
            if let Ok(coord) = parse_coordinate_blob(&bytes) {
                out.push(coord);
            }
        }
    }
    Ok(out)
}

fn parse_parameter(chunk: &[u8]) -> Result<ParameterData, String> {
    let val = unpack_msgpack(chunk)?;
    let m = val_map(&val);
    let mut attributes = Vec::new();
    if let Some(Value::Map(attr_map)) = m.get("attribute") {
        for (k, v) in attr_map {
            if v.as_bool() == Some(true) {
                if let Some(s) = k.as_str() {
                    attributes.push(s.to_string());
                }
            }
        }
    }
    Ok(ParameterData {
        sex: val_i32(m.get("sex"), 1),
        lastname: val_str(m.get("lastname")),
        firstname: val_str(m.get("firstname")),
        nickname: val_str(m.get("nickname")),
        personality: val_i32(m.get("personality"), 0),
        blood_type: val_i32(m.get("bloodType"), 0),
        birth_month: val_i32(m.get("birthMonth"), 1),
        birth_day: val_i32(m.get("birthDay"), 1),
        club_activities: val_i32(m.get("clubActivities"), 0),
        voice_rate: val_f32(m.get("voiceRate"), 0.5),
        attributes,
    })
}

fn parse_status(chunk: &[u8]) -> Result<StatusData, String> {
    let val = unpack_msgpack(chunk)?;
    let m = val_map(&val);
    let mut clothes_state = [0u8; 9];
    if let Some(Value::Binary(b)) = m.get("clothesState") {
        for (i, byte) in b.iter().take(9).enumerate() {
            clothes_state[i] = *byte;
        }
    } else if let Some(Value::Array(arr)) = m.get("clothesState") {
        for (i, v) in arr.iter().take(9).enumerate() {
            clothes_state[i] = v.as_u64().unwrap_or(0) as u8;
        }
    }
    let mut show_accessory = Vec::new();
    if let Some(Value::Array(arr)) = m.get("showAccessory") {
        show_accessory = arr.iter().map(|v| v.as_bool().unwrap_or(true)).collect();
    }
    if show_accessory.len() < 20 {
        show_accessory.resize(20, true);
    }
    Ok(StatusData {
        coordinate_type: val_i32(m.get("coordinateType"), 0).max(0) as usize,
        clothes_state,
        shoes_type: val_i32(m.get("shoesType"), 1) as u8,
        show_accessory,
        eyebrow_ptn: val_i32(m.get("eyebrowPtn"), 0),
        eyes_ptn: val_i32(m.get("eyesPtn"), 0),
        eyes_open_max: val_f32(m.get("eyesOpenMax"), 1.0),
        eyes_blink: val_bool(m.get("eyesBlink"), true),
        mouth_ptn: val_i32(m.get("mouthPtn"), 0),
        mouth_open_max: val_f32(m.get("mouthOpenMax"), 0.0),
        eyes_look_ptn: val_i32(m.get("eyesLookPtn"), 1),
        neck_look_ptn: val_i32(m.get("neckLookPtn"), 3),
        hoho_aka_rate: val_f32(m.get("hohoAkaRate"), 0.0),
        nip_stand_rate: val_f32(m.get("nipStandRate"), 0.0),
        hide_eyes_highlight: val_bool(m.get("hideEyesHighlight"), false),
    })
}

pub fn load_card(path: &Path) -> Result<KoikatsuCard, String> {
    let data = std::fs::read(path).map_err(|e| format!("Failed to read card {}: {e}", path.display()))?;
    let iend = find_png_iend_end(&data).ok_or_else(|| "Not a valid PNG file".to_string())?;
    let card_png_bytes = data[..iend].to_vec();

    if iend + 8 >= data.len() {
        return Err("No Koikatsu character data after PNG IEND".into());
    }

    let mut pos = iend;
    let product_no = read_i32(&data, &mut pos)?;
    let marker = read_7bit_str(&data, &mut pos)?;
    if !marker.contains("KoiKatuChara") && !marker.contains("Koikatsu") {
        return Err(format!("Unsupported card marker: {marker}"));
    }
    let version = read_7bit_str(&data, &mut pos)?;

    let mut face_png_bytes = Vec::new();
    // KK has face image length if product_no == 100 or marker is KoiKatuChara
    let face_len = read_i32(&data, &mut pos)? as usize;
    if face_len > 0 && pos + face_len <= data.len() {
        face_png_bytes = data[pos..pos + face_len].to_vec();
        pos += face_len;
    }

    let bh_len = read_i32(&data, &mut pos)? as usize;
    if pos + bh_len > data.len() {
        return Err("Block header extends past EOF".into());
    }
    let bh_val = unpack_msgpack(&data[pos..pos + bh_len])?;
    pos += bh_len;

    let data_len = read_i64(&data, &mut pos)? as usize;
    if pos + data_len > data.len() {
        return Err("Payload data extends past EOF".into());
    }
    let payload = &data[pos..pos + data_len];

    let bh_map = val_map(&bh_val);
    let lst_info = bh_map
        .get("lstInfo")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Missing lstInfo in block header".to_string())?;

    let mut custom = CustomData::default();
    let mut coordinates = Vec::new();
    let mut parameter = ParameterData::default();
    let mut status = StatusData::default();
    let mut kkex_chunk: Option<&[u8]> = None;

    for info in lst_info {
        let im = val_map(info);
        let name = val_str(im.get("name"));
        let bpos = val_i32(im.get("pos"), 0) as usize;
        let bsize = val_i32(im.get("size"), 0) as usize;
        if bpos + bsize > payload.len() {
            continue;
        }
        let chunk = &payload[bpos..bpos + bsize];
        match name.as_str() {
            "Custom" => custom = parse_custom(chunk)?,
            "Coordinate" => coordinates = parse_coordinates(chunk)?,
            "Parameter" => parameter = parse_parameter(chunk)?,
            "Status" => status = parse_status(chunk)?,
            "KKEx" => kkex_chunk = Some(chunk),
            _ => {}
        }
    }

    let mut uar_info = Vec::new();
    let mut me_textures = HashMap::new();
    let mut me_tex_props = Vec::new();
    let mut me_float_props = Vec::new();
    let mut me_color_props = Vec::new();
    let mut me_renderer_props = Vec::new();
    let mut me_shader_props = Vec::new();
    let mut hair_acc_custom = HashMap::new();
    let mut pushup = PushupData {
        has_data: false,
        body: PushupBodySliders::from_body_custom(&custom.body),
        bra: HashMap::new(),
        top: HashMap::new(),
    };
    let mut kcox_overlays = HashMap::new();
    let mut ksox_overlays = HashMap::new();
    let mut ksox_coord_overlays = HashMap::new();
    let mut abm_bone_data = HashMap::new();
    let mut uncensor_body_guid = None;
    if let Some(chunk) = kkex_chunk {
        parse_kkex(
            chunk,
            &mut coordinates,
            &mut uar_info,
            &mut me_textures,
            &mut me_tex_props,
            &mut me_float_props,
            &mut me_color_props,
            &mut me_renderer_props,
            &mut me_shader_props,
            &mut hair_acc_custom,
            &mut pushup,
            &mut kcox_overlays,
            &mut ksox_overlays,
            &mut ksox_coord_overlays,
            &mut abm_bone_data,
            &mut uncensor_body_guid,
        );
    }

    Ok(KoikatsuCard {
        file_path: path.to_string_lossy().into_owned(),
        marker,
        version,
        product_no,
        card_png_bytes,
        face_png_bytes,
        custom,
        coordinates,
        parameter,
        status,
        uar_info,
        me_textures,
        me_tex_props,
        me_float_props,
        me_color_props,
        me_renderer_props,
        me_shader_props,
        hair_acc_custom,
        pushup,
        kcox_overlays,
        ksox_overlays,
        ksox_coord_overlays,
        kcox_cached_paths: HashMap::new(),
        ksox_cached_paths: HashMap::new(),
        ksox_coord_cached_paths: HashMap::new(),
        abm_bone_data,
        uncensor_body_guid,
    })
}

fn xml_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

fn xml_f32(tag: &str, name: &str, def: f32) -> f32 {
    xml_attr(tag, name).and_then(|s| s.parse::<f32>().ok()).unwrap_or(def)
}

fn parse_accessory_xml_tags(body: &str, out: &mut Vec<AccessoryPart>) {
    let mut acc_scan = body;
    while let Some(a_start) = acc_scan.find("<accessory") {
        let sub = &acc_scan[a_start..];
        let Some(a_end) = sub.find('>') else { break };
        let tag = &sub[..a_end];
        let mut acc_type = 120i32;
        let mut id = 0i32;
        let mut parent_key = String::new();
        let mut hide_category = 0i32;
        let mut no_shake = false;
        let mut add_move = [[0.0f32; 3], [0.0f32; 3], [1.0f32; 3]];
        let mut add_move2 = [[0.0f32; 3], [0.0f32; 3], [1.0f32; 3]];
        let mut color = [[1.0f32; 4]; 4];

        // Single-pass zero-allocation scan over `key="val"` attributes inside `<accessory ...>`
        let bytes = tag.as_bytes();
        let mut i = 10usize.min(bytes.len());
        while i < bytes.len() {
            while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
                i += 1;
            }
            let k_start = i;
            while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() || bytes[i] != b'=' {
                break;
            }
            let key = &tag[k_start..i];
            i += 1; // skip '='
            if i >= bytes.len() || bytes[i] != b'"' {
                break;
            }
            i += 1; // skip opening '"'
            let v_start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            let val = &tag[v_start..i];
            if i < bytes.len() {
                i += 1; // skip closing '"'
            }
            match key {
                "type" => if let Ok(v) = val.parse::<i32>() { acc_type = v; },
                "id" => if let Ok(v) = val.parse::<i32>() { id = v; },
                "parentKey" => parent_key = val.to_string(),
                "hideCategory" => if let Ok(v) = val.parse::<i32>() { hide_category = v; },
                "noShake" => no_shake = val.eq_ignore_ascii_case("true"),
                "addMove00x" => if let Ok(v) = val.parse::<f32>() { add_move[0][0] = v; },
                "addMove00y" => if let Ok(v) = val.parse::<f32>() { add_move[0][1] = v; },
                "addMove00z" => if let Ok(v) = val.parse::<f32>() { add_move[0][2] = v; },
                "addMove01x" => if let Ok(v) = val.parse::<f32>() { add_move[1][0] = v; },
                "addMove01y" => if let Ok(v) = val.parse::<f32>() { add_move[1][1] = v; },
                "addMove01z" => if let Ok(v) = val.parse::<f32>() { add_move[1][2] = v; },
                "addMove02x" => if let Ok(v) = val.parse::<f32>() { add_move[2][0] = v; },
                "addMove02y" => if let Ok(v) = val.parse::<f32>() { add_move[2][1] = v; },
                "addMove02z" => if let Ok(v) = val.parse::<f32>() { add_move[2][2] = v; },
                "addMove10x" => if let Ok(v) = val.parse::<f32>() { add_move2[0][0] = v; },
                "addMove10y" => if let Ok(v) = val.parse::<f32>() { add_move2[0][1] = v; },
                "addMove10z" => if let Ok(v) = val.parse::<f32>() { add_move2[0][2] = v; },
                "addMove11x" => if let Ok(v) = val.parse::<f32>() { add_move2[1][0] = v; },
                "addMove11y" => if let Ok(v) = val.parse::<f32>() { add_move2[1][1] = v; },
                "addMove11z" => if let Ok(v) = val.parse::<f32>() { add_move2[1][2] = v; },
                "addMove12x" => if let Ok(v) = val.parse::<f32>() { add_move2[2][0] = v; },
                "addMove12y" => if let Ok(v) = val.parse::<f32>() { add_move2[2][1] = v; },
                "addMove12z" => if let Ok(v) = val.parse::<f32>() { add_move2[2][2] = v; },
                "color0r" => if let Ok(v) = val.parse::<f32>() { color[0][0] = v; },
                "color0g" => if let Ok(v) = val.parse::<f32>() { color[0][1] = v; },
                "color0b" => if let Ok(v) = val.parse::<f32>() { color[0][2] = v; },
                "color0a" => if let Ok(v) = val.parse::<f32>() { color[0][3] = v; },
                "color1r" => if let Ok(v) = val.parse::<f32>() { color[1][0] = v; },
                "color1g" => if let Ok(v) = val.parse::<f32>() { color[1][1] = v; },
                "color1b" => if let Ok(v) = val.parse::<f32>() { color[1][2] = v; },
                "color1a" => if let Ok(v) = val.parse::<f32>() { color[1][3] = v; },
                "color2r" => if let Ok(v) = val.parse::<f32>() { color[2][0] = v; },
                "color2g" => if let Ok(v) = val.parse::<f32>() { color[2][1] = v; },
                "color2b" => if let Ok(v) = val.parse::<f32>() { color[2][2] = v; },
                "color2a" => if let Ok(v) = val.parse::<f32>() { color[2][3] = v; },
                "color3r" => if let Ok(v) = val.parse::<f32>() { color[3][0] = v; },
                "color3g" => if let Ok(v) = val.parse::<f32>() { color[3][1] = v; },
                "color3b" => if let Ok(v) = val.parse::<f32>() { color[3][2] = v; },
                "color3a" => if let Ok(v) = val.parse::<f32>() { color[3][3] = v; },
                _ => {}
            }
        }
        out.push(AccessoryPart {
            acc_type,
            id,
            parent_key,
            add_move,
            add_move2,
            color,
            hide_category,
            no_shake,
        });
        acc_scan = &sub[a_end + 1..];
    }
}

fn parse_more_accessories_xml(xml: &str, coordinates: &mut Vec<CoordinateData>) {
    let mut rest = xml;
    while let Some(s_start) = rest.find("<accessorySet") {
        let after_set = &rest[s_start..];
        let Some(tag_end) = after_set.find('>') else { break };
        let set_tag = &after_set[..tag_end];
        let coord_idx = xml_attr(set_tag, "type")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let body_start = tag_end + 1;
        let Some(s_end) = after_set[body_start..].find("</accessorySet>") else { break };
        let body = &after_set[body_start..body_start + s_end];

        if let Some(coord) = coordinates.get_mut(coord_idx) {
            parse_accessory_xml_tags(body, &mut coord.accessories);
        }
        rest = &after_set[body_start + s_end + 15..];
    }
}

fn kkex_plugin_map(v: &Value) -> Option<HashMap<&str, &Value>> {
    if let Value::Array(arr) = v {
        if arr.len() >= 2 && matches!(arr[1], Value::Map(_)) {
            return Some(val_map(&arr[1]));
        }
    }
    if matches!(v, Value::Map(_)) {
        return Some(val_map(v));
    }
    None
}

fn val_f32_flex(v: Option<&&Value>, default: f32) -> f32 {
    match v {
        Some(x) => x
            .as_f64()
            .map(|f| f as f32)
            .or_else(|| x.as_str().and_then(|s| s.parse::<f32>().ok()))
            .unwrap_or(default),
        None => default,
    }
}

fn parse_pushup_body(v: &Value, fallback: &PushupBodySliders) -> PushupBodySliders {
    let m = val_map(v);
    PushupBodySliders {
        size: val_f32_flex(m.get("Size"), fallback.size),
        vertical_position: val_f32_flex(m.get("VerticalPosition"), fallback.vertical_position),
        horizontal_angle: val_f32_flex(m.get("HorizontalAngle"), fallback.horizontal_angle),
        horizontal_position: val_f32_flex(m.get("HorizontalPosition"), fallback.horizontal_position),
        vertical_angle: val_f32_flex(m.get("VerticalAngle"), fallback.vertical_angle),
        depth: val_f32_flex(m.get("Depth"), fallback.depth),
        roundness: val_f32_flex(m.get("Roundness"), fallback.roundness),
        softness: val_f32_flex(m.get("Softness"), fallback.softness),
        weight: val_f32_flex(m.get("Weight"), fallback.weight),
        areola_depth: val_f32_flex(m.get("AreolaDepth"), fallback.areola_depth),
        nipple_width: val_f32_flex(m.get("NippleWidth"), fallback.nipple_width),
        nipple_depth: val_f32_flex(m.get("NippleDepth"), fallback.nipple_depth),
    }
}

fn parse_pushup_cloth_entry(cv: &Value, fallback_body: &PushupBodySliders) -> PushupClothConfig {
    let m = val_map(cv);
    PushupClothConfig {
        enabled: val_bool(m.get("EnablePushup"), false),
        firmness: val_f32_flex(m.get("Firmness"), 0.90),
        lift: val_f32_flex(m.get("Lift"), 0.60),
        push_together: val_f32_flex(m.get("PushTogether"), 0.55),
        squeeze: val_f32_flex(m.get("Squeeze"), 0.60),
        center_nipples: val_f32_flex(m.get("CenterNipples"), 0.50),
        flatten_nipples: val_bool(m.get("FlattenNipples"), true),
        use_advanced: val_bool(m.get("UseAdvanced"), false),
        adv: parse_pushup_body(cv, fallback_body),
    }
}

fn parse_pushup_cloth_map(v: &Value, fallback_body: &PushupBodySliders) -> HashMap<usize, PushupClothConfig> {
    let mut out = HashMap::new();
    if let Value::Map(entries) = v {
        for (k, cv) in entries {
            let Some(cidx) = k.as_i64().map(|n| n as usize) else { continue };
            out.insert(cidx, parse_pushup_cloth_entry(cv, fallback_body));
        }
    }
    out
}

fn lz4_decompress_block(src: &[u8], expected_len: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(expected_len.min(4 * 1024 * 1024));
    let mut i = 0usize;
    let n = src.len();
    while i < n {
        let tok = src[i];
        i += 1;
        let mut lit = (tok >> 4) as usize;
        if lit == 15 {
            loop {
                if i >= n {
                    return None;
                }
                let b = src[i];
                i += 1;
                lit += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        if i + lit > n {
            return None;
        }
        out.extend_from_slice(&src[i..i + lit]);
        i += lit;
        if i >= n {
            break;
        }
        if i + 2 > n {
            return None;
        }
        let off = (src[i] as usize) | ((src[i + 1] as usize) << 8);
        i += 2;
        if off == 0 || off > out.len() {
            return None;
        }
        let mut mlen = (tok & 0x0f) as usize + 4;
        if (tok & 0x0f) == 15 {
            loop {
                if i >= n {
                    return None;
                }
                let b = src[i];
                i += 1;
                mlen += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        for _ in 0..mlen {
            let b = out[out.len() - off];
            out.push(b);
        }
    }
    Some(out)
}

fn unpack_lz4_msgpack(mut v: Value) -> Option<Value> {
    if let Value::Binary(b) = v {
        v = unpack_msgpack(&b).ok()?;
    }
    let mut depth = 0;
    while let Value::Ext(99, data) = v {
        depth += 1;
        if depth > 4 {
            return None;
        }
        let mut cur = Cursor::new(data.as_slice());
        let raw_len_val = rmpv::decode::read_value(&mut cur).ok()?;
        let raw_len = raw_len_val.as_u64().unwrap_or(0) as usize;
        let pos = cur.position() as usize;
        let raw = lz4_decompress_block(&data[pos..], raw_len)?;
        let slice = if raw_len > 0 && raw_len <= raw.len() {
            &raw[..raw_len]
        } else {
            raw.as_slice()
        };
        v = unpack_msgpack(slice).ok()?;
    }
    Some(v)
}

fn parse_abm_single(val: &Value) -> Option<AbmBoneModifier> {
    let fields = val.as_array()?;
    if fields.is_empty() {
        return None;
    }
    let scale = val_vec3(fields.first().as_ref(), [1.0, 1.0, 1.0]);
    let length = val_f32(fields.get(1).as_ref(), 1.0);
    let pos = val_vec3(fields.get(2).as_ref(), [0.0, 0.0, 0.0]);
    let rot = val_vec3(fields.get(3).as_ref(), [0.0, 0.0, 0.0]);
    Some(AbmBoneModifier {
        scale,
        length,
        pos,
        rot,
    })
}

fn parse_abm_coords(val: &Value) -> Vec<AbmBoneModifier> {
    let Some(coords) = val.as_array() else {
        return Vec::new();
    };
    coords.iter().filter_map(parse_abm_single).collect()
}

fn parse_uar_plugin(kkex: &HashMap<&str, &Value>, uar_info: &mut Vec<UarResolveInfo>) {
    if let Some(uar_map) = kkex
        .get("com.bepis.sideloader.universalautoresolver")
        .and_then(|v| kkex_plugin_map(v))
    {
        if let Some(Value::Array(items)) = uar_map.get("info") {
            for item in items {
                let decoded = match item {
                    Value::Binary(b) => unpack_msgpack(b).ok(),
                    Value::Map(_) => Some(item.clone()),
                    _ => None,
                };
                if let Some(ref dv) = decoded {
                    let dm = val_map(dv);
                    let mod_id = val_str(dm.get("ModID"));
                    let slot = val_i32(dm.get("Slot"), -1);
                    let property = val_str(dm.get("Property"));
                    let category_no = val_i32(dm.get("CategoryNo"), 0);
                    if !mod_id.is_empty() && slot >= 0 && !property.is_empty() {
                        uar_info.push(UarResolveInfo {
                            mod_id,
                            slot,
                            property,
                            category_no,
                        });
                    }
                }
            }
        }
    }
}

fn parse_me_plugin(
    kkex: &HashMap<&str, &Value>,
    me_textures: &mut HashMap<i32, Vec<u8>>,
    me_tex_props: &mut Vec<MatTexOverride>,
    me_float_props: &mut Vec<MatFloatOverride>,
    me_color_props: &mut Vec<MatColorOverride>,
    me_renderer_props: &mut Vec<MatRendererOverride>,
    me_shader_props: &mut Vec<MatShaderOverride>,
) {
    let Some(me_map) = kkex
        .get("com.deathweasel.bepinex.materialeditor")
        .and_then(|v| kkex_plugin_map(v))
    else {
        return;
    };
    if let Some(Value::Binary(tb)) = me_map.get("TextureDictionary") {
        if let Ok(Value::Map(entries)) = unpack_msgpack(tb) {
            for (k, v) in entries {
                if let (Some(tid), Value::Binary(png)) = (k.as_i64(), v) {
                    me_textures.insert(tid as i32, png);
                }
            }
        }
    }
    if let Some(Value::Binary(tb)) = me_map.get("MaterialTexturePropertyList") {
        if let Ok(Value::Array(arr)) = unpack_msgpack(tb) {
            for row in arr {
                let rm = val_map(&row);
                let tid = val_i32(rm.get("TexID"), -1);
                if tid >= 0 {
                    me_tex_props.push(MatTexOverride {
                        object_type: val_i32(rm.get("ObjectType"), 0),
                        coord_idx: val_i32(rm.get("CoordinateIndex"), 0),
                        slot: val_i32(rm.get("Slot"), 0),
                        mat_name: val_str(rm.get("MaterialName")),
                        property: val_str(rm.get("Property")),
                        tex_id: tid,
                    });
                }
            }
        }
    }
    if let Some(Value::Binary(fb)) = me_map.get("MaterialFloatPropertyList") {
        if let Ok(Value::Array(arr)) = unpack_msgpack(fb) {
            for row in arr {
                let rm = val_map(&row);
                me_float_props.push(MatFloatOverride {
                    object_type: val_i32(rm.get("ObjectType"), 0),
                    coord_idx: val_i32(rm.get("CoordinateIndex"), 0),
                    slot: val_i32(rm.get("Slot"), 0),
                    mat_name: val_str(rm.get("MaterialName")),
                    property: val_str(rm.get("Property")),
                    value: val_f32_flex(rm.get("Value"), 0.0),
                });
            }
        }
    }
    if let Some(Value::Binary(cb)) = me_map.get("MaterialColorPropertyList") {
        if let Ok(Value::Array(arr)) = unpack_msgpack(cb) {
            for row in arr {
                let rm = val_map(&row);
                me_color_props.push(MatColorOverride {
                    object_type: val_i32(rm.get("ObjectType"), 0),
                    coord_idx: val_i32(rm.get("CoordinateIndex"), 0),
                    slot: val_i32(rm.get("Slot"), 0),
                    mat_name: val_str(rm.get("MaterialName")),
                    property: val_str(rm.get("Property")),
                    color: val_color(rm.get("Value"), [1.0; 4]),
                });
            }
        }
    }
    if let Some(Value::Binary(rb)) = me_map.get("RendererPropertyList") {
        if let Ok(Value::Array(arr)) = unpack_msgpack(rb) {
            for row in arr {
                let rm = val_map(&row);
                let val_s = match rm.get("Value") {
                    Some(Value::String(s)) => s.as_str().unwrap_or("").to_string(),
                    Some(v) => v
                        .as_i64()
                        .map(|n| n.to_string())
                        .or_else(|| v.as_bool().map(|b| if b { "1".to_string() } else { "0".to_string() }))
                        .unwrap_or_default(),
                    None => String::new(),
                };
                me_renderer_props.push(MatRendererOverride {
                    object_type: val_i32(rm.get("ObjectType"), 0),
                    coord_idx: val_i32(rm.get("CoordinateIndex"), 0),
                    slot: val_i32(rm.get("Slot"), 0),
                    renderer_name: val_str(rm.get("RendererName")),
                    property: val_i32(rm.get("Property"), -1),
                    value: val_s,
                });
            }
        }
    }
    if let Some(Value::Binary(sb)) = me_map.get("MaterialShaderList") {
        if let Ok(Value::Array(arr)) = unpack_msgpack(sb) {
            for row in arr {
                let rm = val_map(&row);
                let shader_name = val_str(rm.get("ShaderName"));
                if !shader_name.is_empty() {
                    me_shader_props.push(MatShaderOverride {
                        object_type: val_i32(rm.get("ObjectType"), 0),
                        coord_idx: val_i32(rm.get("CoordinateIndex"), 0),
                        slot: val_i32(rm.get("Slot"), 0),
                        mat_name: val_str(rm.get("MaterialName")),
                        shader_name,
                    });
                }
            }
        }
    }
}

fn parse_kcox_slot_entry(sv: &Value) -> Option<(Vec<u8>, bool)> {
    if let Value::Array(pair) = sv {
        if let Some(Value::Binary(png)) = pair.first() {
            if !png.is_empty() {
                let ovr = pair.get(1).and_then(|b| b.as_bool()).unwrap_or(false);
                return Some((png.clone(), ovr));
            }
        }
    } else if let Value::Binary(png) = sv {
        if !png.is_empty() {
            return Some((png.clone(), false));
        }
    }
    None
}

fn parse_kkex(
    chunk: &[u8],
    coordinates: &mut Vec<CoordinateData>,
    uar_info: &mut Vec<UarResolveInfo>,
    me_textures: &mut HashMap<i32, Vec<u8>>,
    me_tex_props: &mut Vec<MatTexOverride>,
    me_float_props: &mut Vec<MatFloatOverride>,
    me_color_props: &mut Vec<MatColorOverride>,
    me_renderer_props: &mut Vec<MatRendererOverride>,
    me_shader_props: &mut Vec<MatShaderOverride>,
    hair_acc_custom: &mut HashMap<(usize, usize), HairAccCustomInfo>,
    pushup: &mut PushupData,
    kcox_overlays: &mut HashMap<(usize, String), (Vec<u8>, bool)>,
    ksox_overlays: &mut HashMap<String, Vec<u8>>,
    ksox_coord_overlays: &mut HashMap<(usize, String), Vec<u8>>,
    abm_bone_data: &mut HashMap<String, Vec<AbmBoneModifier>>,
    uncensor_body_guid: &mut Option<String>,
) {
    let root = match unpack_msgpack(chunk) {
        Ok(r) => r,
        Err(e) => {
            crate::logger::warn("kkex", format!("failed unpacking KKEX chunk: {e}"));
            return;
        }
    };
    let kkex = val_map(&root);

    // 1. MoreAccessories (slots >= 20)
    if let Some(ma_val) = kkex.get("moreAccessories").and_then(|v| kkex_plugin_map(v)) {
        let xml = val_str(ma_val.get("additionalAccessories"));
        if !xml.is_empty() {
            parse_more_accessories_xml(&xml, coordinates);
        }
    }

    // 2. Sideloader UniversalAutoResolver
    parse_uar_plugin(&kkex, uar_info);

    // 3. MaterialEditor (textures, float/color/tex overrides)
    parse_me_plugin(
        &kkex,
        me_textures,
        me_tex_props,
        me_float_props,
        me_color_props,
        me_renderer_props,
        me_shader_props,
    );

    // 4. HairAccessoryCustomizer
    if let Some(ha_map) = kkex
        .get("com.deathweasel.bepinex.hairaccessorycustomizer")
        .and_then(|v| kkex_plugin_map(v))
    {
        if let Some(Value::Binary(hb)) = ha_map.get("HairAccessories") {
            if let Ok(Value::Map(coords_m)) = unpack_msgpack(hb) {
                for (ck, cv) in coords_m {
                    let Some(cidx) = ck.as_i64().map(|n| n as usize) else { continue };
                    if let Value::Map(slots_m) = cv {
                        for (sk, sv) in slots_m {
                            let Some(sidx) = sk.as_i64().map(|n| n as usize) else { continue };
                            let sm = val_map(&sv);
                            hair_acc_custom.insert(
                                (cidx, sidx),
                                HairAccCustomInfo {
                                    hair_gloss: val_bool(sm.get("HairGloss"), true),
                                    color_match: val_bool(sm.get("ColorMatch"), false),
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    // 5. Pushup plugin (com.deathweasel.bepinex.pushup)
    if let Some(pu_map) = kkex
        .get("com.deathweasel.bepinex.pushup")
        .and_then(|v| kkex_plugin_map(v))
    {
        pushup.has_data = true;
        if let Some(Value::Binary(bb)) = pu_map.get("Pushup_BodyData") {
            if let Ok(bv) = unpack_msgpack(bb) {
                pushup.body = parse_pushup_body(&bv, &pushup.body);
            }
        }
        if let Some(Value::Binary(bb)) = pu_map.get("Pushup_BraData") {
            if let Ok(bv) = unpack_msgpack(bb) {
                pushup.bra = parse_pushup_cloth_map(&bv, &pushup.body);
            }
        }
        if let Some(Value::Binary(tb)) = pu_map.get("Pushup_TopData") {
            if let Ok(tv) = unpack_msgpack(tb) {
                pushup.top = parse_pushup_cloth_map(&tv, &pushup.body);
            }
        }
    }

    // 6. KoiClothesOverlay (KCOX)
    if let Some(kcox_map) = kkex.get("KCOX").and_then(|v| kkex_plugin_map(v)) {
        if let Some(Value::Binary(ob)) = kcox_map.get("Overlays") {
            if let Ok(Value::Map(coords_m)) = unpack_msgpack(ob) {
                for (ck, cv) in coords_m {
                    let Some(cidx) = ck.as_i64().map(|n| n as usize) else { continue };
                    if let Value::Map(slots_m) = cv {
                        for (sk, sv) in slots_m {
                            let Some(slot_name) = sk.as_str().map(|s| s.to_string()) else { continue };
                            if let Some(entry) = parse_kcox_slot_entry(&sv) {
                                kcox_overlays.insert((cidx, slot_name), entry);
                            }
                        }
                    }
                }
            }
        }
    }

    // 7. KoiSkinOverlay (KSOX)
    if let Some(ksox_map) = kkex.get("KSOX").and_then(|v| kkex_plugin_map(v)) {
        let mut id_pngs: HashMap<i64, Vec<u8>> = HashMap::new();
        let mut lookup_decoded: Option<Value> = None;
        for (k, v) in &ksox_map {
            if let Some(tid_str) = k.strip_prefix("_TextureID_") {
                if let (Ok(tid), Value::Binary(bytes)) = (tid_str.parse::<i64>(), v) {
                    if !bytes.is_empty() {
                        id_pngs.insert(tid, bytes.clone());
                    }
                    continue;
                }
            }
            if *k == "Lookup" {
                match v {
                    Value::Binary(bytes) => {
                        if let Ok(decoded) = unpack_msgpack(bytes) {
                            lookup_decoded = Some(decoded);
                        }
                    }
                    Value::Map(_) => lookup_decoded = Some((*v).clone()),
                    _ => {}
                }
                continue;
            }
            if let Value::Binary(bytes) = v {
                if bytes.starts_with(b"\x89PNG") {
                    ksox_overlays.insert(k.to_ascii_lowercase(), bytes.clone());
                } else if let Ok(Value::Map(m)) = unpack_msgpack(bytes) {
                    for (mk, mv) in m {
                        if let (Some(name), Value::Binary(png)) = (mk.as_str(), mv) {
                            if !png.is_empty() {
                                ksox_overlays.insert(name.to_ascii_lowercase(), png);
                            }
                        }
                    }
                }
            }
        }
        if let Some(Value::Map(coord_entries)) = lookup_decoded {
            let ksox_tex_type = |t: i64| -> Option<&'static str> {
                match t {
                    1 => Some("bodyover"),
                    2 => Some("faceover"),
                    3 => Some("bodyunder"),
                    4 => Some("faceunder"),
                    5 => Some("eyeunder"),
                    6 => Some("eyeover"),
                    7 => Some("eyeunderl"),
                    8 => Some("eyeoverl"),
                    9 => Some("eyeunderr"),
                    10 => Some("eyeoverr"),
                    20 => Some("eyebrowunder"),
                    30 => Some("eyelineunder"),
                    _ => None,
                }
            };
            for (ck, cv) in coord_entries {
                let Some(cidx) = ck.as_i64().filter(|&n| n >= 0).map(|n| n as usize) else {
                    continue;
                };
                if let Value::Map(type_entries) = cv {
                    for (tk, tv) in type_entries {
                        let Some(tname) = tk.as_i64().and_then(ksox_tex_type) else {
                            continue;
                        };
                        let Some(tid) = tv.as_i64() else {
                            continue;
                        };
                        if let Some(png) = id_pngs.get(&tid) {
                            ksox_coord_overlays.insert((cidx, tname.to_string()), png.clone());
                            if cidx == 0 || !ksox_overlays.contains_key(tname) {
                                ksox_overlays.insert(tname.to_string(), png.clone());
                            }
                        }
                    }
                }
            }
        }
    }

    // 8. KKABMPlugin (ABMX Bonemod)
    if let Some(abm_map) = kkex
        .get("KKABMPlugin.ABMData")
        .and_then(|v| kkex_plugin_map(v))
    {
        if let Some(bd_val) = abm_map.get("boneData") {
            if let Some(decoded) = unpack_lz4_msgpack((*bd_val).clone()) {
                match decoded {
                    Value::Array(items) => {
                        for it in items {
                            if let Some(pair) = it.as_array() {
                                if pair.len() >= 2 {
                                    if let Some(bname) = pair[0].as_str() {
                                        let mods = parse_abm_coords(&pair[1]);
                                        if !mods.is_empty() {
                                            abm_bone_data.insert(bname.to_string(), mods);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Value::Map(entries) => {
                        for (k, v) in entries {
                            if let Some(bname) = k.as_str() {
                                let mods = parse_abm_coords(&v);
                                if !mods.is_empty() {
                                    abm_bone_data.insert(bname.to_string(), mods);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // 9. KK_UncensorSelector (female/male uncensor BodyGUID)
    if let Some(us_map) = kkex
        .get("com.deathweasel.bepinex.uncensorselector")
        .and_then(|v| kkex_plugin_map(v))
    {
        let bg = val_str(us_map.get("BodyGUID"));
        let trimmed = bg.trim();
        if !trimmed.is_empty()
            && !trimmed.eq_ignore_ascii_case("default")
            && !trimmed.eq_ignore_ascii_case("random")
        {
            *uncensor_body_guid = Some(trimmed.to_string());
        }
    }
}

#[derive(Debug, Clone)]
pub struct CardSummary {
    pub name: String,
    pub nickname: String,
    pub sex: i32,
    pub traits: Vec<String>,
    pub thumb_png: Vec<u8>,
    pub hair_rgb: i32,
    pub eye_rgb: i32,
    pub eye_rgb_r: i32,
    pub bust_size: f32,
    pub clothes_count: i32,
    pub acc_count: i32,
}

fn pack_rgb_i32(c: [f32; 4]) -> i32 {
    let r = (c[0].clamp(0.0, 1.0) * 255.0).round() as i32;
    let g = (c[1].clamp(0.0, 1.0) * 255.0).round() as i32;
    let b = (c[2].clamp(0.0, 1.0) * 255.0).round() as i32;
    (r << 16) | (g << 8) | b
}

/// Fast metadata + thumbnail reader for the card browser grid and SQLite index.
pub fn peek_card_meta(path: &Path) -> Option<CardSummary> {
    let data = std::fs::read(path).ok()?;
    let iend = find_png_iend_end(&data)?;
    if iend + 8 >= data.len() {
        return None;
    }
    let mut pos = iend;
    let _prod = read_i32(&data, &mut pos).ok()?;
    let marker = read_7bit_str(&data, &mut pos).ok()?;
    if !marker.contains("KoiKatuChara") {
        return None;
    }
    let _ver = read_7bit_str(&data, &mut pos).ok()?;
    let face_len = read_i32(&data, &mut pos).ok()? as usize;
    if pos + face_len > data.len() {
        return None;
    }
    pos += face_len;
    let bh_len = read_i32(&data, &mut pos).ok()? as usize;
    if pos + bh_len > data.len() {
        return None;
    }
    let bh_val = unpack_msgpack(&data[pos..pos + bh_len]).ok()?;
    pos += bh_len;
    let data_len = read_i64(&data, &mut pos).ok()? as usize;
    if pos + data_len > data.len() {
        return None;
    }
    let payload = &data[pos..pos + data_len];
    let bh_map = val_map(&bh_val);
    let lst_info = bh_map.get("lstInfo")?.as_array()?;
    let mut name = path.file_stem()?.to_string_lossy().into_owned();
    let mut nickname = String::new();
    let mut sex = 1;
    let mut traits = Vec::new();
    let mut hair_rgb = -1i32;
    let mut eye_rgb = -1i32;
    let mut eye_rgb_r = -1i32;
    let mut bust_size = -1.0f32;
    let mut clothes_count = -1i32;
    let mut acc_count = -1i32;
    let mut base_hair_empty = false;
    let mut front_side_empty = false;
    let mut coords_parsed: Vec<CoordinateData> = Vec::new();
    let mut kkex_slice: Option<&[u8]> = None;
    for info in lst_info {
        let im = val_map(info);
        let bname = val_str(im.get("name"));
        let bpos = val_i32(im.get("pos"), 0) as usize;
        let bsize = val_i32(im.get("size"), 0) as usize;
        if bpos + bsize > payload.len() {
            continue;
        }
        let slice = &payload[bpos..bpos + bsize];
        match bname.as_str() {
            "Parameter" => {
                if let Ok(p) = parse_parameter(slice) {
                    let full = p.full_name();
                    if full != "Unnamed" {
                        name = full;
                    }
                    nickname = p.nickname;
                    sex = p.sex;
                    traits = p.attributes;
                }
            }
            "Custom" => {
                if let Ok(custom) = parse_custom(slice) {
                    // Note: in Koikatsu cat 101 (back hair), id=0 is Long Hair, while id=500 (yamadamod.nohairB)
                    // and id=205 (vanilla Bald) are empty/bald; in cat 102/103/104, id=0 is None (p_dummy).
                    let back_id = custom.hair.parts.first().map(|p| p.id).unwrap_or(0);
                    let front_id = custom.hair.parts.get(1).map(|p| p.id).unwrap_or(0);
                    let side_id = custom.hair.parts.get(2).map(|p| p.id).unwrap_or(0);
                    let back_is_bald = back_id == 500 || back_id == 205;
                    front_side_empty = front_id == 0 && side_id == 0;
                    base_hair_empty = back_is_bald && front_id == 0;
                    if base_hair_empty {
                        // Hidden / bald / accessory-built hair
                        hair_rgb = -2;
                    } else if back_is_bald {
                        // Back hair is bald/none, take color from front/side hair
                        let hc = custom
                            .hair
                            .parts
                            .iter()
                            .skip(1)
                            .find(|hp| hp.id > 0)
                            .map(|hp| hp.base_color)
                            .unwrap_or([0.2, 0.2, 0.2, 1.0]);
                        hair_rgb = pack_rgb_i32(hc);
                    } else {
                        let hc = custom
                            .hair
                            .parts
                            .first()
                            .map(|hp| hp.base_color)
                            .unwrap_or([0.2, 0.2, 0.2, 1.0]);
                        hair_rgb = pack_rgb_i32(hc);
                    }
                    eye_rgb = pack_rgb_i32(custom.face.pupil[0].base_color);
                    eye_rgb_r = pack_rgb_i32(custom.face.pupil[1].base_color);
                    bust_size = custom.body.shape_value_body.get(4).copied().unwrap_or(0.5);
                }
            }
            "Coordinate" => {
                if let Ok(coords) = parse_coordinates(slice) {
                    coords_parsed = coords;
                }
            }
            "KKEx" => {
                kkex_slice = Some(slice);
            }
            _ => {}
        }
    }
    if let Some(ks) = kkex_slice {
        if !coords_parsed.is_empty() {
            if let Ok(root) = unpack_msgpack(ks) {
                let kkex = val_map(&root);
                if let Some(ma_val) = kkex.get("moreAccessories").and_then(|v| kkex_plugin_map(v)) {
                    let xml = val_str(ma_val.get("additionalAccessories"));
                    if !xml.is_empty() {
                        parse_more_accessories_xml(&xml, &mut coords_parsed);
                    }
                }
            }
        }
    }
    if let Some(c0) = coords_parsed.first() {
        clothes_count = c0.parts.iter().filter(|p| p.id != 0).count() as i32;
        acc_count = c0
            .accessories
            .iter()
            .filter(|a| a.acc_type != 120 && a.id != 0)
            .count() as i32;
        let hair_acc_count = c0
            .accessories
            .iter()
            .filter(|a| a.acc_type == 121 && a.id != 0)
            .count();
        if base_hair_empty || (front_side_empty && hair_acc_count >= 2) || hair_acc_count >= 6 {
            hair_rgb = -2;
        }
    }
    Some(CardSummary {
        name,
        nickname,
        sex,
        traits,
        thumb_png: data[..iend].to_vec(),
        hair_rgb,
        eye_rgb,
        eye_rgb_r,
        bust_size,
        clothes_count,
        acc_count,
    })
}

/// Fast metadata + thumbnail reader for the card browser grid.
pub fn peek_card_summary(path: &Path) -> Option<(String, Vec<u8>)> {
    let s = peek_card_meta(path)?;
    Some((s.name, s.thumb_png))
}

pub fn accessory_type_name(acc_type: i32) -> &'static str {
    match acc_type {
        121 => "Hair",
        122 => "Head",
        123 => "Face",
        124 => "Neck",
        125 => "Body",
        126 => "Waist",
        127 => "Leg",
        128 => "Arm",
        129 => "Hand",
        130 => "Kokan",
        _ => "Accessory",
    }
}

#[derive(Debug, Clone)]
pub struct CoordinateSummary {
    pub name: String,
    pub thumb_png: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct KoikatsuCoordinate {
    pub file_path: String,
    pub marker: String,
    pub version: String,
    pub product_no: i32,
    pub name: String,
    pub thumb_png: Vec<u8>,
    pub coordinate: CoordinateData,
    pub uar_info: Vec<UarResolveInfo>,
    pub me_textures: HashMap<i32, Vec<u8>>,
    pub me_tex_props: Vec<MatTexOverride>,
    pub me_float_props: Vec<MatFloatOverride>,
    pub me_color_props: Vec<MatColorOverride>,
    pub me_renderer_props: Vec<MatRendererOverride>,
    pub me_shader_props: Vec<MatShaderOverride>,
    pub hair_acc_custom: HashMap<usize, HairAccCustomInfo>,
    pub pushup_bra: Option<PushupClothConfig>,
    pub pushup_top: Option<PushupClothConfig>,
    pub kcox_overlays: HashMap<String, (Vec<u8>, bool)>,
    pub abm_bone_data: HashMap<String, AbmBoneModifier>,
}

#[derive(Debug, Clone)]
pub struct CostumeApplySelection {
    pub apply_clothes: [bool; 9],
    pub apply_accessories: Vec<bool>,
    pub replace_existing_accessories: bool,
}

impl CostumeApplySelection {
    pub fn all_for(coord: &CoordinateData) -> Self {
        Self {
            apply_clothes: [true; 9],
            apply_accessories: coord.accessories.iter().map(|a| a.acc_type > 120).collect(),
            replace_existing_accessories: true,
        }
    }
}

fn is_coordinate_marker(marker: &str) -> bool {
    marker.contains("KoiKatuClothes")
        || marker.contains("KoikatsuClothes")
        || marker.contains("KKS_Clothes")
}

/// Fast metadata + thumbnail reader for coordinate (.png) costume cards.
pub fn peek_coordinate_meta(path: &Path) -> Option<CoordinateSummary> {
    let data = std::fs::read(path).ok()?;
    let iend = find_png_iend_end(&data)?;
    if iend + 8 >= data.len() {
        return None;
    }
    let mut pos = iend;
    let _prod = read_i32(&data, &mut pos).ok()?;
    let marker = read_7bit_str(&data, &mut pos).ok()?;
    if !is_coordinate_marker(&marker) {
        return None;
    }
    let _ver = read_7bit_str(&data, &mut pos).ok()?;
    let coord_name = read_7bit_str(&data, &mut pos).ok()?;
    let name = if coord_name.trim().is_empty() {
        path.file_stem()?.to_string_lossy().into_owned()
    } else {
        coord_name
    };
    Some(CoordinateSummary {
        name,
        thumb_png: data[..iend].to_vec(),
    })
}

fn parse_coordinate_kkex(
    chunk: &[u8],
    coord: &mut CoordinateData,
    uar_info: &mut Vec<UarResolveInfo>,
    me_textures: &mut HashMap<i32, Vec<u8>>,
    me_tex_props: &mut Vec<MatTexOverride>,
    me_float_props: &mut Vec<MatFloatOverride>,
    me_color_props: &mut Vec<MatColorOverride>,
    me_renderer_props: &mut Vec<MatRendererOverride>,
    me_shader_props: &mut Vec<MatShaderOverride>,
    hair_acc_custom: &mut HashMap<usize, HairAccCustomInfo>,
    pushup_bra: &mut Option<PushupClothConfig>,
    pushup_top: &mut Option<PushupClothConfig>,
    kcox_overlays: &mut HashMap<String, (Vec<u8>, bool)>,
    abm_bone_data: &mut HashMap<String, AbmBoneModifier>,
) {
    let root = match unpack_msgpack(chunk) {
        Ok(r) => r,
        Err(e) => {
            crate::logger::warn("coord_kkex", format!("failed unpacking coordinate KKEX chunk: {e}"));
            return;
        }
    };
    let kkex = val_map(&root);

    // 1. MoreAccessories (coordinate cards place <accessory .../> directly under <additionalAccessories>)
    if let Some(ma_val) = kkex.get("moreAccessories").and_then(|v| kkex_plugin_map(v)) {
        let xml = val_str(ma_val.get("additionalAccessories"));
        if !xml.is_empty() {
            if xml.contains("<accessorySet") {
                let mut tmp = vec![std::mem::take(coord)];
                parse_more_accessories_xml(&xml, &mut tmp);
                *coord = tmp.into_iter().next().unwrap_or_default();
            } else {
                parse_accessory_xml_tags(&xml, &mut coord.accessories);
            }
        }
    }

    // 2. Sideloader UniversalAutoResolver
    parse_uar_plugin(&kkex, uar_info);

    // 3. MaterialEditor
    parse_me_plugin(
        &kkex,
        me_textures,
        me_tex_props,
        me_float_props,
        me_color_props,
        me_renderer_props,
        me_shader_props,
    );

    // 4. HairAccessoryCustomizer ("CoordinateHairAccessories")
    if let Some(ha_map) = kkex
        .get("com.deathweasel.bepinex.hairaccessorycustomizer")
        .and_then(|v| kkex_plugin_map(v))
    {
        if let Some(Value::Binary(hb)) = ha_map.get("CoordinateHairAccessories") {
            if let Ok(Value::Map(slots_m)) = unpack_msgpack(hb) {
                for (sk, sv) in slots_m {
                    let Some(sidx) = sk.as_i64().map(|n| n as usize) else { continue };
                    let sm = val_map(&sv);
                    hair_acc_custom.insert(
                        sidx,
                        HairAccCustomInfo {
                            hair_gloss: val_bool(sm.get("HairGloss"), true),
                            color_match: val_bool(sm.get("ColorMatch"), false),
                        },
                    );
                }
            }
        }
    }

    // 5. Pushup ("PushupCoordinate_BraData" / "PushupCoordinate_TopData")
    if let Some(pu_map) = kkex
        .get("com.deathweasel.bepinex.pushup")
        .and_then(|v| kkex_plugin_map(v))
    {
        let fallback_body = PushupBodySliders::default();
        if let Some(Value::Binary(bb)) = pu_map.get("PushupCoordinate_BraData") {
            if let Ok(bv) = unpack_msgpack(bb) {
                *pushup_bra = Some(parse_pushup_cloth_entry(&bv, &fallback_body));
            }
        }
        if let Some(Value::Binary(tb)) = pu_map.get("PushupCoordinate_TopData") {
            if let Ok(tv) = unpack_msgpack(tb) {
                *pushup_top = Some(parse_pushup_cloth_entry(&tv, &fallback_body));
            }
        }
    }

    // 6. KCOX ("Overlays" maps slot_name -> [png, ovr] directly)
    if let Some(kcox_map) = kkex.get("KCOX").and_then(|v| kkex_plugin_map(v)) {
        if let Some(Value::Binary(ob)) = kcox_map.get("Overlays") {
            if let Ok(Value::Map(slots_m)) = unpack_msgpack(ob) {
                for (sk, sv) in slots_m {
                    let Some(slot_name) = sk.as_str().map(|s| s.to_string()) else { continue };
                    if let Some(entry) = parse_kcox_slot_entry(&sv) {
                        kcox_overlays.insert(slot_name, entry);
                    }
                }
            }
        }
    }

    // 7. KKABMPlugin (coordinate ABMData maps bone_name -> [scale, len, pos, rot])
    if let Some(abm_map) = kkex
        .get("KKABMPlugin.ABMData")
        .and_then(|v| kkex_plugin_map(v))
    {
        if let Some(bd_val) = abm_map.get("boneData") {
            if let Some(decoded) = unpack_lz4_msgpack((*bd_val).clone()) {
                if let Value::Map(entries) = decoded {
                    for (k, v) in entries {
                        if let Some(bname) = k.as_str() {
                            if let Some(m) = parse_abm_single(&v) {
                                abm_bone_data.insert(bname.to_string(), m);
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn load_coordinate(path: &Path) -> Result<KoikatsuCoordinate, String> {
    let data = std::fs::read(path).map_err(|e| format!("Failed to read coordinate {}: {e}", path.display()))?;
    let iend = find_png_iend_end(&data).ok_or_else(|| "Not a valid PNG file".to_string())?;
    let thumb_png = data[..iend].to_vec();

    if iend + 8 >= data.len() {
        return Err("No Koikatsu coordinate data after PNG IEND".into());
    }

    let mut pos = iend;
    let product_no = read_i32(&data, &mut pos)?;
    let marker = read_7bit_str(&data, &mut pos)?;
    if !is_coordinate_marker(&marker) {
        return Err(format!("Unsupported coordinate marker: {marker}"));
    }
    let version = read_7bit_str(&data, &mut pos)?;
    let raw_name = read_7bit_str(&data, &mut pos)?;
    let name = if raw_name.trim().is_empty() {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Coordinate".to_string())
    } else {
        raw_name
    };

    let clen = read_i32(&data, &mut pos)? as usize;
    if pos + clen > data.len() {
        return Err("Coordinate payload extends past EOF".into());
    }
    let mut coordinate = parse_coordinate_blob(&data[pos..pos + clen])?;
    pos += clen;

    let mut uar_info = Vec::new();
    let mut me_textures = HashMap::new();
    let mut me_tex_props = Vec::new();
    let mut me_float_props = Vec::new();
    let mut me_color_props = Vec::new();
    let mut me_renderer_props = Vec::new();
    let mut me_shader_props = Vec::new();
    let mut hair_acc_custom = HashMap::new();
    let mut pushup_bra = None;
    let mut pushup_top = None;
    let mut kcox_overlays = HashMap::new();
    let mut abm_bone_data = HashMap::new();

    if pos < data.len() {
        if let Ok(tag) = read_7bit_str(&data, &mut pos) {
            if tag == "KKEx" && pos + 8 <= data.len() {
                let _kver = read_i32(&data, &mut pos)?;
                let klen = read_i32(&data, &mut pos)? as usize;
                if pos + klen <= data.len() {
                    parse_coordinate_kkex(
                        &data[pos..pos + klen],
                        &mut coordinate,
                        &mut uar_info,
                        &mut me_textures,
                        &mut me_tex_props,
                        &mut me_float_props,
                        &mut me_color_props,
                        &mut me_renderer_props,
                        &mut me_shader_props,
                        &mut hair_acc_custom,
                        &mut pushup_bra,
                        &mut pushup_top,
                        &mut kcox_overlays,
                        &mut abm_bone_data,
                    );
                }
            }
        }
    }

    Ok(KoikatsuCoordinate {
        file_path: path.to_string_lossy().into_owned(),
        marker,
        version,
        product_no,
        name,
        thumb_png,
        coordinate,
        uar_info,
        me_textures,
        me_tex_props,
        me_float_props,
        me_color_props,
        me_renderer_props,
        me_shader_props,
        hair_acc_custom,
        pushup_bra,
        pushup_top,
        kcox_overlays,
        abm_bone_data,
    })
}

fn cloth_slot_uar_prefixes(slot: usize) -> &'static [&'static str] {
    match slot {
        0 => &[
            "ChaFileClothes.ClothesTop",
            "ChaFileClothes.ClothesJacketSub",
            "ChaFileClothes.ClothesSailorSub",
            "ChaFileClothes.ClothesSubParts",
        ],
        1 => &["ChaFileClothes.ClothesBot"],
        2 => &["ChaFileClothes.ClothesBra"],
        3 => &["ChaFileClothes.ClothesShorts"],
        4 => &["ChaFileClothes.ClothesGloves"],
        5 => &["ChaFileClothes.ClothesPants", "ChaFileClothes.ClothesPanst"],
        6 => &["ChaFileClothes.ClothesSocks"],
        7 => &["ChaFileClothes.ClothesShoesInner"],
        8 => &["ChaFileClothes.ClothesShoesOuter"],
        _ => &[],
    }
}

fn cloth_slot_kcox_keys(slot: usize) -> &'static [&'static str] {
    match slot {
        0 => &["ct_clothesTop", "ct_top_parts_A", "ct_top_parts_B", "ct_top_parts_C"],
        1 => &["ct_clothesBot"],
        2 => &["ct_bra"],
        3 => &["ct_shorts"],
        4 => &["ct_gloves"],
        5 => &["ct_panst"],
        6 => &["ct_socks"],
        7 => &["ct_shoes_inner"],
        8 => &["ct_shoes_outer"],
        _ => &[],
    }
}

fn uar_matches_cloth_slot(prop: &str, outfit_prefix: &str, slot: usize) -> bool {
    let Some(rest) = prop.strip_prefix(outfit_prefix) else {
        return false;
    };
    cloth_slot_uar_prefixes(slot).iter().any(|p| rest.starts_with(p))
}

fn sub_part_uar_prefixes(sub_idx: usize) -> &'static [&'static str] {
    match sub_idx {
        0 => &[
            "ChaFileClothes.ClothesJacketSubA",
            "ChaFileClothes.ClothesSailorSubA",
            "ChaFileClothes.ClothesSubParts0",
        ],
        1 => &[
            "ChaFileClothes.ClothesJacketSubB",
            "ChaFileClothes.ClothesSailorSubB",
            "ChaFileClothes.ClothesSubParts1",
        ],
        2 => &[
            "ChaFileClothes.ClothesJacketSubC",
            "ChaFileClothes.ClothesSailorSubC",
            "ChaFileClothes.ClothesSubParts2",
        ],
        _ => &[],
    }
}

fn uar_matches_top_main(prop: &str, outfit_prefix: &str) -> bool {
    let Some(rest) = prop.strip_prefix(outfit_prefix) else {
        return false;
    };
    rest.starts_with("ChaFileClothes.ClothesTop")
}

fn uar_matches_sub_part(prop: &str, outfit_prefix: &str, sub_idx: usize) -> bool {
    let Some(rest) = prop.strip_prefix(outfit_prefix) else {
        return false;
    };
    sub_part_uar_prefixes(sub_idx).iter().any(|p| rest.starts_with(p))
}

fn kcox_key_matches(key: &str, base_keys: &[&str]) -> bool {
    base_keys.iter().any(|&bk| {
        key.eq_ignore_ascii_case(bk)
            || key
                .strip_prefix("Colormask_")
                .or_else(|| key.strip_prefix("colormask_"))
                .map(|tail| tail.eq_ignore_ascii_case(bk))
                .unwrap_or(false)
    })
}

fn copy_kcox_keys_between_coords(
    kcox: &mut HashMap<(usize, String), (Vec<u8>, bool)>,
    src_coord: usize,
    dst_coord: usize,
    base_keys: &[&str],
) {
    kcox.retain(|(c, k), _| !(*c == dst_coord && kcox_key_matches(k, base_keys)));
    let to_copy: Vec<(String, (Vec<u8>, bool))> = kcox
        .iter()
        .filter(|((c, k), _)| *c == src_coord && kcox_key_matches(k, base_keys))
        .map(|((_, k), v)| (k.clone(), v.clone()))
        .collect();
    for (k, v) in to_copy {
        kcox.insert((dst_coord, k), v);
    }
}

/// Selection of clothing slots & sub-parts when copying between two outfits of the same card.
#[derive(Clone, Debug)]
pub struct OutfitClothesCopySelection {
    pub clothes: [bool; 9],
    pub sub_parts: [bool; 3],
}

impl Default for OutfitClothesCopySelection {
    fn default() -> Self {
        Self {
            clothes: [true; 9],
            sub_parts: [true; 3],
        }
    }
}

impl KoikatsuCard {
    /// Apply all or selected parts of a `KoikatsuCoordinate` into `self.coordinates[coord_idx]`,
    /// preserving UAR mod refs, MaterialEditor overrides/textures, KCOX overlays, Pushup, HairAcc, and ABM.
    pub fn apply_coordinate(
        &mut self,
        coord_idx: usize,
        src: &KoikatsuCoordinate,
        selection: Option<&CostumeApplySelection>,
    ) {
        let default_sel = CostumeApplySelection::all_for(&src.coordinate);
        let sel = selection.unwrap_or(&default_sel);

        while self.coordinates.len() <= coord_idx {
            self.coordinates.push(CoordinateData::default());
        }
        let target_outfit_prefix = format!("outfit{coord_idx}.");

        // Ensure MaterialEditor texture IDs from `src` never collide with existing card textures.
        let mut next_tid = self.me_textures.keys().copied().max().unwrap_or(0) + 1;
        let mut tid_remap: HashMap<i32, i32> = HashMap::new();
        let mut remap_tid = |src_tid: i32, card_textures: &mut HashMap<i32, Vec<u8>>| -> i32 {
            if let Some(&mapped) = tid_remap.get(&src_tid) {
                return mapped;
            }
            if let Some(png) = src.me_textures.get(&src_tid) {
                let assigned = next_tid;
                next_tid += 1;
                card_textures.insert(assigned, png.clone());
                tid_remap.insert(src_tid, assigned);
                assigned
            } else {
                src_tid
            }
        };

        // 1. Clothing slots 0..9
        {
            let target_coord = &mut self.coordinates[coord_idx];
            if target_coord.parts.len() < 9 {
                target_coord.parts.resize(9, ClothPart::default());
            }
            for slot in 0..9 {
                if !sel.apply_clothes[slot] {
                    continue;
                }
                if let Some(sp) = src.coordinate.parts.get(slot) {
                    target_coord.parts[slot] = sp.clone();
                } else {
                    target_coord.parts[slot] = ClothPart::default();
                }
                if slot == 0 {
                    target_coord.sub_parts_id = src.coordinate.sub_parts_id.clone();
                } else if slot == 2 {
                    target_coord.hide_bra_opt = src.coordinate.hide_bra_opt;
                } else if slot == 3 {
                    target_coord.hide_shorts_opt = src.coordinate.hide_shorts_opt;
                }
            }
        }

        for slot in 0..9 {
            if !sel.apply_clothes[slot] {
                continue;
            }
            // UAR
            self.uar_info
                .retain(|u| !uar_matches_cloth_slot(&u.property, &target_outfit_prefix, slot));
            for u in &src.uar_info {
                if uar_matches_cloth_slot(&u.property, "", slot) {
                    self.uar_info.push(UarResolveInfo {
                        mod_id: u.mod_id.clone(),
                        slot: u.slot,
                        property: format!("{target_outfit_prefix}{}", u.property),
                        category_no: u.category_no,
                    });
                }
            }
            // KCOX
            for &kkey in cloth_slot_kcox_keys(slot) {
                self.kcox_overlays.remove(&(coord_idx, kkey.to_string()));
                self.kcox_cached_paths.remove(&(coord_idx, kkey.to_string()));
                if let Some(ov) = src.kcox_overlays.get(kkey) {
                    self.kcox_overlays.insert((coord_idx, kkey.to_string()), ov.clone());
                }
            }
            // Pushup
            if slot == 0 {
                if let Some(cfg) = &src.pushup_top {
                    self.pushup.has_data = true;
                    self.pushup.top.insert(coord_idx, cfg.clone());
                } else {
                    self.pushup.top.remove(&coord_idx);
                }
            } else if slot == 2 {
                if let Some(cfg) = &src.pushup_bra {
                    self.pushup.has_data = true;
                    self.pushup.bra.insert(coord_idx, cfg.clone());
                } else {
                    self.pushup.bra.remove(&coord_idx);
                }
            }
            // MaterialEditor (object_type == 1, slot)
            let slot_i = slot as i32;
            let cidx_i = coord_idx as i32;
            self.me_tex_props
                .retain(|o| !(o.object_type == 1 && o.coord_idx == cidx_i && o.slot == slot_i));
            self.me_float_props
                .retain(|o| !(o.object_type == 1 && o.coord_idx == cidx_i && o.slot == slot_i));
            self.me_color_props
                .retain(|o| !(o.object_type == 1 && o.coord_idx == cidx_i && o.slot == slot_i));
            self.me_renderer_props
                .retain(|o| !(o.object_type == 1 && o.coord_idx == cidx_i && o.slot == slot_i));
            self.me_shader_props
                .retain(|o| !(o.object_type == 1 && o.coord_idx == cidx_i && o.slot == slot_i));

            for o in &src.me_tex_props {
                if o.object_type == 1 && o.slot == slot_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    copy.tex_id = remap_tid(o.tex_id, &mut self.me_textures);
                    self.me_tex_props.push(copy);
                }
            }
            for o in &src.me_float_props {
                if o.object_type == 1 && o.slot == slot_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    self.me_float_props.push(copy);
                }
            }
            for o in &src.me_color_props {
                if o.object_type == 1 && o.slot == slot_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    self.me_color_props.push(copy);
                }
            }
            for o in &src.me_renderer_props {
                if o.object_type == 1 && o.slot == slot_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    self.me_renderer_props.push(copy);
                }
            }
            for o in &src.me_shader_props {
                if o.object_type == 1 && o.slot == slot_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    self.me_shader_props.push(copy);
                }
            }
        }

        // 2. Accessories
        let cidx_i = coord_idx as i32;
        if sel.replace_existing_accessories {
            self.coordinates[coord_idx].accessories = vec![AccessoryPart::default(); 20];
            let acc_prefix = format!("{target_outfit_prefix}accessory");
            self.uar_info.retain(|u| !u.property.starts_with(&acc_prefix));
            self.me_tex_props
                .retain(|o| !(o.object_type == 2 && o.coord_idx == cidx_i));
            self.me_float_props
                .retain(|o| !(o.object_type == 2 && o.coord_idx == cidx_i));
            self.me_color_props
                .retain(|o| !(o.object_type == 2 && o.coord_idx == cidx_i));
            self.me_renderer_props
                .retain(|o| !(o.object_type == 2 && o.coord_idx == cidx_i));
            self.me_shader_props
                .retain(|o| !(o.object_type == 2 && o.coord_idx == cidx_i));
            self.hair_acc_custom.retain(|&(c, _), _| c != coord_idx);
        }

        let mut copy_acc_ext = |old_slot: usize, new_slot: usize| {
            let old_pref = format!("accessory{old_slot}.");
            let new_pref = format!("{target_outfit_prefix}accessory{new_slot}.");
            for u in &src.uar_info {
                if let Some(tail) = u.property.strip_prefix(&old_pref) {
                    self.uar_info.push(UarResolveInfo {
                        mod_id: u.mod_id.clone(),
                        slot: u.slot,
                        property: format!("{new_pref}{tail}"),
                        category_no: u.category_no,
                    });
                }
            }
            let old_i = old_slot as i32;
            let new_i = new_slot as i32;
            for o in &src.me_tex_props {
                if o.object_type == 2 && o.slot == old_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    copy.slot = new_i;
                    copy.tex_id = remap_tid(o.tex_id, &mut self.me_textures);
                    self.me_tex_props.push(copy);
                }
            }
            for o in &src.me_float_props {
                if o.object_type == 2 && o.slot == old_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    copy.slot = new_i;
                    self.me_float_props.push(copy);
                }
            }
            for o in &src.me_color_props {
                if o.object_type == 2 && o.slot == old_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    copy.slot = new_i;
                    self.me_color_props.push(copy);
                }
            }
            for o in &src.me_renderer_props {
                if o.object_type == 2 && o.slot == old_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    copy.slot = new_i;
                    self.me_renderer_props.push(copy);
                }
            }
            for o in &src.me_shader_props {
                if o.object_type == 2 && o.slot == old_i {
                    let mut copy = o.clone();
                    copy.coord_idx = cidx_i;
                    copy.slot = new_i;
                    self.me_shader_props.push(copy);
                }
            }
            if let Some(ha) = src.hair_acc_custom.get(&old_slot) {
                self.hair_acc_custom.insert((coord_idx, new_slot), ha.clone());
            } else {
                self.hair_acc_custom.remove(&(coord_idx, new_slot));
            }
        };

        for (old_slot, ap) in src.coordinate.accessories.iter().enumerate() {
            if !sel.apply_accessories.get(old_slot).copied().unwrap_or(false) || ap.acc_type <= 120 {
                continue;
            }
            let target_acc = &mut self.coordinates[coord_idx].accessories;
            let new_slot = if sel.replace_existing_accessories {
                if target_acc.len() <= old_slot {
                    target_acc.resize(old_slot + 1, AccessoryPart::default());
                }
                old_slot
            } else if let Some(free) = target_acc.iter().position(|x| x.acc_type <= 120) {
                free
            } else {
                target_acc.push(AccessoryPart::default());
                target_acc.len() - 1
            };
            target_acc[new_slot] = ap.clone();
            copy_acc_ext(old_slot, new_slot);
        }

        // 3. Coordinate ABM bone modifiers (e.g. skirt bone length/scale)
        if sel.apply_clothes[0] || sel.apply_clothes[1] {
            for (bname, mods) in self.abm_bone_data.iter_mut() {
                if (bname.starts_with("cf_d_sk_") || bname.starts_with("cf_j_sk_"))
                    && coord_idx < mods.len()
                {
                    mods[coord_idx] = AbmBoneModifier::default();
                }
            }
            for (bname, m) in &src.abm_bone_data {
                let entry = self.abm_bone_data.entry(bname.clone()).or_default();
                if entry.len() <= coord_idx {
                    entry.resize(coord_idx + 1, AbmBoneModifier::default());
                }
                entry[coord_idx] = m.clone();
            }
        }

        // Prune ME textures no longer referenced by any ME texture override (prevents stale PNG accumulation across costume switches)
        if !self.me_textures.is_empty() {
            let live_tids: std::collections::HashSet<i32> =
                self.me_tex_props.iter().map(|p| p.tex_id).collect();
            self.me_textures.retain(|tid, _| live_tids.contains(tid));
        }
    }

    /// Copy selected clothing slots and Top sub-parts (`Part A/B/C`) from `src_coord` to `dst_coord`
    /// within the same card, updating `parts`, `sub_parts_id`, UAR, KCOX, Pushup, MaterialEditor, and skirt ABM.
    pub fn copy_clothes_between_coords(
        &mut self,
        src_coord: usize,
        dst_coord: usize,
        sel: &OutfitClothesCopySelection,
    ) {
        if src_coord == dst_coord || src_coord >= self.coordinates.len() {
            return;
        }
        while self.coordinates.len() <= dst_coord {
            self.coordinates.push(CoordinateData::default());
        }
        let src_prefix = format!("outfit{src_coord}.");
        let dst_prefix = format!("outfit{dst_coord}.");

        let copy_uar_where = |uar: &mut Vec<UarResolveInfo>, pred: &dyn Fn(&str, &str) -> bool| {
            uar.retain(|u| !pred(&u.property, &dst_prefix));
            let cloned: Vec<UarResolveInfo> = uar
                .iter()
                .filter(|u| pred(&u.property, &src_prefix))
                .filter_map(|u| {
                    u.property.strip_prefix(&src_prefix).map(|tail| UarResolveInfo {
                        mod_id: u.mod_id.clone(),
                        slot: u.slot,
                        property: format!("{dst_prefix}{tail}"),
                        category_no: u.category_no,
                    })
                })
                .collect();
            uar.extend(cloned);
        };

        let copy_me_slot = |card: &mut KoikatsuCard, obj_type: i32, slot_i: i32| {
            card.copy_me_coord_slot(obj_type, src_coord as i32, dst_coord as i32, slot_i);
        };

        let src_snapshot = self.coordinates[src_coord].clone();
        {
            let dst = &mut self.coordinates[dst_coord];
            if dst.parts.len() < 9 {
                dst.parts.resize(9, ClothPart::default());
            }
            if dst.sub_parts_id.len() < 3 {
                dst.sub_parts_id.resize(3, 0);
            }

            // Slot 0 (Top main) & Part C color preservation
            if sel.clothes[0] {
                let prev_c3 = dst.parts[0].color_info.get(3).cloned();
                let mut new_top = src_snapshot.parts.first().cloned().unwrap_or_default();
                if !sel.sub_parts[2] {
                    if let Some(c3) = prev_c3 {
                        if new_top.color_info.len() < 4 {
                            new_top.color_info.resize(4, ClothColorInfo::default());
                        }
                        new_top.color_info[3] = c3;
                    }
                }
                dst.parts[0] = new_top;
            }
            // Sub-parts A, B, C
            for sub_idx in 0..3 {
                if !sel.sub_parts[sub_idx] {
                    continue;
                }
                dst.sub_parts_id[sub_idx] = src_snapshot.sub_parts_id.get(sub_idx).copied().unwrap_or(0);
                if sub_idx == 2 && !sel.clothes[0] {
                    if let Some(src_c3) = src_snapshot.parts.first().and_then(|p| p.color_info.get(3)) {
                        if dst.parts[0].color_info.len() < 4 {
                            dst.parts[0].color_info.resize(4, ClothColorInfo::default());
                        }
                        dst.parts[0].color_info[3] = src_c3.clone();
                    }
                }
            }
            // Slots 1..9
            for slot in 1..9 {
                if !sel.clothes[slot] {
                    continue;
                }
                dst.parts[slot] = src_snapshot.parts.get(slot).cloned().unwrap_or_default();
                if slot == 2 {
                    dst.hide_bra_opt = src_snapshot.hide_bra_opt;
                } else if slot == 3 {
                    dst.hide_shorts_opt = src_snapshot.hide_shorts_opt;
                }
            }
        }

        if sel.clothes[0] {
            copy_uar_where(&mut self.uar_info, &uar_matches_top_main);
            copy_kcox_keys_between_coords(&mut self.kcox_overlays, src_coord, dst_coord, &["ct_clothesTop"]);
            if let Some(cfg) = self.pushup.top.get(&src_coord).cloned() {
                self.pushup.has_data = true;
                self.pushup.top.insert(dst_coord, cfg);
            } else {
                self.pushup.top.remove(&dst_coord);
            }
            copy_me_slot(self, 1, 0);
        }
        let sub_kcox = ["ct_top_parts_A", "ct_top_parts_B", "ct_top_parts_C"];
        for sub_idx in 0..3 {
            if !sel.sub_parts[sub_idx] {
                continue;
            }
            copy_uar_where(&mut self.uar_info, &|p, pref| uar_matches_sub_part(p, pref, sub_idx));
            copy_kcox_keys_between_coords(&mut self.kcox_overlays, src_coord, dst_coord, &[sub_kcox[sub_idx]]);
        }
        for slot in 1..9 {
            if !sel.clothes[slot] {
                continue;
            }
            copy_uar_where(&mut self.uar_info, &|p, pref| uar_matches_cloth_slot(p, pref, slot));
            copy_kcox_keys_between_coords(&mut self.kcox_overlays, src_coord, dst_coord, cloth_slot_kcox_keys(slot));
            if slot == 2 {
                if let Some(cfg) = self.pushup.bra.get(&src_coord).cloned() {
                    self.pushup.has_data = true;
                    self.pushup.bra.insert(dst_coord, cfg);
                } else {
                    self.pushup.bra.remove(&dst_coord);
                }
            }
            copy_me_slot(self, 1, slot as i32);
        }
        if sel.clothes[0] || sel.clothes[1] {
            for (bname, mods) in self.abm_bone_data.iter_mut() {
                if !(bname.starts_with("cf_d_sk_") || bname.starts_with("cf_j_sk_")) {
                    continue;
                }
                if mods.len() > src_coord || mods.len() > dst_coord {
                    if mods.len() <= dst_coord {
                        mods.resize(dst_coord + 1, AbmBoneModifier::default());
                    }
                    mods[dst_coord] = mods.get(src_coord).cloned().unwrap_or_default();
                }
            }
        }
    }

    /// Copy selected accessory slots (`slot_mask[i]`) from `src_coord` to `dst_coord` within the same card,
    /// preserving UAR mod refs, MaterialEditor overrides, and HairAccessoryCustomizer entries.
    pub fn copy_accessories_between_coords(
        &mut self,
        src_coord: usize,
        dst_coord: usize,
        slot_mask: &[bool],
    ) {
        if src_coord == dst_coord || src_coord >= self.coordinates.len() {
            return;
        }
        while self.coordinates.len() <= dst_coord {
            self.coordinates.push(CoordinateData::default());
        }
        let max_needed = slot_mask.iter().rposition(|&b| b).map(|i| i + 1).unwrap_or(0);
        if max_needed == 0 {
            return;
        }
        let src_acc = self.coordinates[src_coord].accessories.clone();
        if self.coordinates[dst_coord].accessories.len() < max_needed.max(20) {
            self.coordinates[dst_coord]
                .accessories
                .resize(max_needed.max(20), AccessoryPart::default());
        }

        let src_i = src_coord as i32;
        let dst_i = dst_coord as i32;
        for (slot, &copy_slot) in slot_mask.iter().enumerate() {
            if !copy_slot {
                continue;
            }
            self.coordinates[dst_coord].accessories[slot] =
                src_acc.get(slot).cloned().unwrap_or_default();

            let src_pref = format!("outfit{src_coord}.accessory{slot}.");
            let dst_pref = format!("outfit{dst_coord}.accessory{slot}.");
            self.uar_info.retain(|u| !u.property.starts_with(&dst_pref));
            let uar_cloned: Vec<UarResolveInfo> = self
                .uar_info
                .iter()
                .filter_map(|u| {
                    u.property.strip_prefix(&src_pref).map(|tail| UarResolveInfo {
                        mod_id: u.mod_id.clone(),
                        slot: u.slot,
                        property: format!("{dst_pref}{tail}"),
                        category_no: u.category_no,
                    })
                })
                .collect();
            self.uar_info.extend(uar_cloned);

            self.copy_me_coord_slot(2, src_i, dst_i, slot as i32);

            if let Some(ha) = self.hair_acc_custom.get(&(src_coord, slot)).cloned() {
                self.hair_acc_custom.insert((dst_coord, slot), ha);
            } else {
                self.hair_acc_custom.remove(&(dst_coord, slot));
            }
        }
    }

    fn copy_me_coord_slot(&mut self, obj_type: i32, src_i: i32, dst_i: i32, slot_i: i32) {
        macro_rules! copy_vec {
            ($field:ident) => {
                self.$field
                    .retain(|o| !(o.object_type == obj_type && o.coord_idx == dst_i && o.slot == slot_i));
                let copied: Vec<_> = self
                    .$field
                    .iter()
                    .filter(|o| o.object_type == obj_type && o.coord_idx == src_i && o.slot == slot_i)
                    .cloned()
                    .map(|mut o| {
                        o.coord_idx = dst_i;
                        o
                    })
                    .collect();
                self.$field.extend(copied);
            };
        }
        copy_vec!(me_tex_props);
        copy_vec!(me_float_props);
        copy_vec!(me_color_props);
        copy_vec!(me_renderer_props);
        copy_vec!(me_shader_props);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lazy_card_if_present() {
        let p = Path::new("Lazy.png");
        if !p.exists() {
            return;
        }
        let card = load_card(p).expect("Lazy.png should parse cleanly");
        assert_eq!(card.parameter.full_name(), "Terauchi Emi");
        assert_eq!(card.coordinates.len(), 7);
        assert_eq!(card.custom.body.shape_value_body.len(), 44);
        assert_eq!(card.custom.face.shape_value_face.len(), 52);
        assert_eq!(card.custom.hair.parts[0].id, 7);
        assert_eq!(card.custom.hair.parts[1].id, 6);
    }

    #[test]
    fn parses_modded_kkex_and_more_accessories_if_present() {
        let earth = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Anon11\Earth-chan Flat.png");
        if earth.exists() {
            let card = load_card(earth).expect("Earth-chan Flat should parse");
            assert!(!card.uar_info.is_empty(), "UAR entries expected");
            assert!(card.uar_info.iter().any(|u| u.mod_id == "com.DeathWeasel.AccessoryHairFront" && u.slot == 61));
            assert!(card.uar_info.iter().any(|u| u.mod_id == "yamadamod.accprim" && u.slot == 501));
            assert_eq!(card.me_textures.len(), 4);
            assert_eq!(card.custom.body.nip_id, 3);
            assert!(card.pushup.has_data, "Pushup data expected on Earth-chan");
            assert!(card.pushup.bra.get(&0).map(|b| b.enabled).unwrap_or(false), "Earth-chan Flat Bra[0] should enable Pushup");
            let acc0 = &card.coordinates[0].accessories[0];
            assert!((acc0.add_move[0][1] - (-2.1)).abs() < 0.01);
            assert!((acc0.add_move[1][0] - 355.0).abs() < 0.01);
            let acc19 = &card.coordinates[0].accessories[19];
            assert!((acc19.add_move[0][0] - (-10.2)).abs() < 0.01);
            assert!((acc19.add_move[2][0] - 0.4).abs() < 0.01);
        }

        let kit = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Anon11\Kit.png");
        if kit.exists() {
            let card = load_card(kit).expect("Kit should parse");
            assert!(card.coordinates[0].accessories.len() > 20, "MoreAccessories slots expected");
        }
    }

    #[test]
    fn parses_chibi_abm_and_crox_cards_if_present() {
        let chibi = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Crox\Chibi_Shinmyoumaru_Sukuna.png");
        if chibi.exists() {
            let card = load_card(chibi).expect("Chibi_Shinmyoumaru_Sukuna.png should parse");
            assert!(
                card.custom.body.shape_value_body[0] < 0.0,
                "chibi height slider should be negative: {}",
                card.custom.body.shape_value_body[0]
            );
            assert!(
                card.custom.body.shape_value_body[1] > 1.0,
                "chibi head slider should exceed 1.0: {}",
                card.custom.body.shape_value_body[1]
            );
            let h_mods = card
                .abm_bone_data
                .get("cf_n_height")
                .expect("ABMX cf_n_height modifier expected");
            assert!(
                !h_mods.is_empty() && h_mods[0].scale[0] > 0.0 && h_mods[0].scale[0] < 0.5,
                "unexpected cf_n_height scale: {:?}",
                h_mods
            );
            assert!(card.abm_bone_data.contains_key("cf_j_hips"), "ABMX cf_j_hips modifier expected");
        }

        let padoru = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Crox\Padoru_Padoru.png");
        if padoru.exists() {
            let card = load_card(padoru).expect("Padoru_Padoru.png should parse");
            assert!(card.custom.body.shape_value_body[0] < 0.0);
            assert!(!card.abm_bone_data.is_empty(), "ABMX data expected on Padoru_Padoru");
        }

        let mary = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Crox\Blue_Mary.png");
        if mary.exists() {
            let card = load_card(mary).expect("Blue_Mary.png should parse");
            assert!(card.custom.face.pupil[0].base_color[2] > 0.7, "expected blue base pupil color");
            assert_eq!(card.custom.face.pupil[0].grad_mask_id, 0);
        }

        let aigis = Path::new(r"E:\koikatsu\UserData\chara\female\[Community]\Crox\Aigis.png");
        if aigis.exists() {
            let card = load_card(aigis).expect("Aigis.png should parse");
            assert!(!card.uar_info.is_empty(), "UAR entries expected on Aigis.png");
            assert!(
                !card.me_renderer_props.is_empty(),
                "MaterialEditor RendererPropertyList expected on Aigis.png"
            );
            assert!(
                card.me_renderer_props.iter().any(|r| r.property == 0 && r.value == "0"),
                "Expected hidden renderer entry (Enabled=0) in Aigis MaterialEditor data"
            );
        }

        let br = Path::new(r"E:\koikatsu\UserData\chara\female\[BetterRepack]\EC BR Chan\BR-Chan.png");
        if br.exists() {
            let card = load_card(br).expect("BR-Chan.png should parse");
            assert_eq!(card.custom.body.paint_id, [5, 506]);
            assert_eq!(card.custom.body.paint_layout_id, [1, 2]);
            assert!((card.custom.body.paint_layout[0][3] - 0.9645).abs() < 0.01);
        }
    }

    #[test]
    fn parses_and_applies_coordinate_cards() {
        let p_lazy = Path::new("Lazy.png");
        let mut card = if p_lazy.exists() {
            load_card(p_lazy).expect("Lazy.png should parse")
        } else {
            KoikatsuCard {
                file_path: String::new(),
                marker: "Test".into(),
                version: "0.0.0".into(),
                product_no: 100,
                card_png_bytes: vec![],
                face_png_bytes: vec![],
                custom: CustomData::default(),
                coordinates: vec![CoordinateData::default()],
                parameter: ParameterData::default(),
                status: StatusData::default(),
                uar_info: vec![],
                me_textures: HashMap::new(),
                me_tex_props: vec![],
                me_float_props: vec![],
                me_color_props: vec![],
                me_renderer_props: vec![],
                me_shader_props: vec![],
                hair_acc_custom: HashMap::new(),
                pushup: PushupData::default(),
                kcox_overlays: HashMap::new(),
                ksox_overlays: HashMap::new(),
                ksox_coord_overlays: HashMap::new(),
                kcox_cached_paths: HashMap::new(),
                ksox_cached_paths: HashMap::new(),
                ksox_coord_cached_paths: HashMap::new(),
                abm_bone_data: HashMap::new(),
                uncensor_body_guid: None,
            }
        };

        // Test synthetic partial + merge apply
        let mut src_coord_data = CoordinateData::default();
        src_coord_data.parts = vec![ClothPart::default(); 9];
        src_coord_data.parts[0].id = 42;
        src_coord_data.parts[1].id = 77;
        src_coord_data.sub_parts_id = vec![10, 20, 30];
        src_coord_data.accessories = vec![AccessoryPart::default(); 20];
        src_coord_data.accessories[0].acc_type = 123;
        src_coord_data.accessories[0].id = 99;
        src_coord_data.accessories[2].acc_type = 124;
        src_coord_data.accessories[2].id = 55;

        let src = KoikatsuCoordinate {
            file_path: "test_coord.png".into(),
            marker: "【KoiKatuClothes】".into(),
            version: "0.0.0".into(),
            product_no: 100,
            name: "Test Outfit".into(),
            thumb_png: vec![],
            coordinate: src_coord_data,
            uar_info: vec![
                UarResolveInfo {
                    mod_id: "mod.top".into(),
                    slot: 42,
                    property: "ChaFileClothes.ClothesTop".into(),
                    category_no: 105,
                },
                UarResolveInfo {
                    mod_id: "mod.acc0".into(),
                    slot: 99,
                    property: "accessory0.ChaFileAccessory.PartsInfo.id".into(),
                    category_no: 123,
                },
            ],
            me_textures: HashMap::from([(0, vec![1, 2, 3])]),
            me_tex_props: vec![MatTexOverride {
                object_type: 1,
                coord_idx: 4,
                slot: 0,
                mat_name: "m".into(),
                property: "MainTex".into(),
                tex_id: 0,
            }],
            me_float_props: vec![],
            me_color_props: vec![],
            me_renderer_props: vec![],
            me_shader_props: vec![],
            hair_acc_custom: HashMap::from([(2, HairAccCustomInfo { hair_gloss: false, color_match: true })]),
            pushup_bra: None,
            pushup_top: Some(PushupClothConfig { enabled: true, ..Default::default() }),
            kcox_overlays: HashMap::from([("ct_clothesTop".into(), (vec![9, 8], true))]),
            abm_bone_data: HashMap::new(),
        };

        // Partial apply: only Top + accessory[2], merging into existing accessories
        let mut orig_acc0 = AccessoryPart::default();
        orig_acc0.acc_type = 122;
        orig_acc0.id = 11;
        card.coordinates[0].accessories = vec![AccessoryPart::default(); 20];
        card.coordinates[0].accessories[0] = orig_acc0;
        let prev_bot_id = card.coordinates[0].parts[1].id;

        let mut sel = CostumeApplySelection::all_for(&src.coordinate);
        sel.apply_clothes = [true, false, false, false, false, false, false, false, false];
        sel.apply_accessories[0] = false;
        sel.apply_accessories[2] = true;
        sel.replace_existing_accessories = false;
        card.apply_coordinate(0, &src, Some(&sel));

        assert_eq!(card.coordinates[0].parts[0].id, 42);
        assert_eq!(card.coordinates[0].parts[1].id, prev_bot_id, "Unchecked Bottom must remain untouched");
        assert_eq!(card.coordinates[0].sub_parts_id, vec![10, 20, 30]);
        assert_eq!(card.coordinates[0].accessories[0].id, 11, "Existing acc[0] must be preserved when merging");
        assert_eq!(card.coordinates[0].accessories[1].id, 55, "Selected acc[2] should fill first free slot [1]");
        assert!(card.uar_info.iter().any(|u| u.property == "outfit0.ChaFileClothes.ClothesTop" && u.mod_id == "mod.top"));
        assert!(!card.uar_info.iter().any(|u| u.mod_id == "mod.acc0"));
        assert!(card.hair_acc_custom.get(&(0, 1)).map(|h| h.color_match).unwrap_or(false));
        assert!(card.kcox_overlays.contains_key(&(0, "ct_clothesTop".into())));
        assert!(card.pushup.top.get(&0).map(|p| p.enabled).unwrap_or(false));
        assert!(card.me_tex_props.iter().any(|o| o.object_type == 1 && o.coord_idx == 0 && o.slot == 0));

        // Switching from a KCOX/ME costume to a plain costume must clear kcox_cached_paths & dead me_textures
        let tmp_cache = std::env::temp_dir().join("koirustsu_test_kcox_clear");
        let _ = card.ensure_me_textures_cached(&tmp_cache);
        assert!(
            card.kcox_cached_paths.contains_key(&(0, "ct_clothesTop".into())),
            "KCOX path should be cached after applying KCOX costume"
        );
        let plain_coord = KoikatsuCoordinate {
            file_path: "plain_coord.png".into(),
            marker: "【KoiKatuClothes】".into(),
            version: "0.0.0".into(),
            product_no: 100,
            name: "Plain Outfit".into(),
            thumb_png: vec![],
            coordinate: CoordinateData::default(),
            uar_info: vec![],
            me_textures: HashMap::new(),
            me_tex_props: vec![],
            me_float_props: vec![],
            me_color_props: vec![],
            me_renderer_props: vec![],
            me_shader_props: vec![],
            hair_acc_custom: HashMap::new(),
            pushup_bra: None,
            pushup_top: None,
            kcox_overlays: HashMap::new(),
            abm_bone_data: HashMap::new(),
        };
        card.apply_coordinate(0, &plain_coord, None);
        let me_after = card.ensure_me_textures_cached(&tmp_cache);
        let _ = std::fs::remove_dir_all(&tmp_cache);
        assert!(
            card.kcox_cached_paths.is_empty(),
            "Switching to a non-KCOX costume must clear stale kcox_cached_paths"
        );
        assert!(
            card.me_textures.is_empty() && me_after.is_empty(),
            "Switching to a non-ME costume must prune unused me_textures"
        );

        // Real coordinate cards in E:\koikatsu\UserData\coordinate (if present)
        let br_coord = Path::new(r"E:\koikatsu\UserData\coordinate\BR-Chan KKP Outing.png");
        if br_coord.exists() {
            let meta = peek_coordinate_meta(br_coord).expect("BR-Chan coordinate meta");
            assert_eq!(meta.name, "BR-Chan KKP Outing");
            let loaded = load_coordinate(br_coord).expect("BR-Chan coordinate should parse");
            assert_eq!(loaded.coordinate.parts.len(), 9);
            assert!(!loaded.uar_info.is_empty());
            assert!(loaded.kcox_overlays.contains_key("ct_clothesBot"));
        }
        let me_coord = Path::new(r"E:\koikatsu\UserData\coordinate\Female\ModPack\92219523 p4_(煙 PIXIV72308873)_.png");
        if me_coord.exists() {
            let loaded = load_coordinate(me_coord).expect("ModPack coordinate should parse");
            assert!(!loaded.me_textures.is_empty());
            assert!(!loaded.me_tex_props.is_empty());
            assert!(!loaded.hair_acc_custom.is_empty());
        }
        let abm_coord = Path::new(r"E:\koikatsu\UserData\coordinate\Female\ModPack\KKCoordeF_reverseBunny1.png");
        if abm_coord.exists() {
            let loaded = load_coordinate(abm_coord).expect("reverseBunny1 coordinate should parse");
            assert!(loaded.abm_bone_data.contains_key("cf_d_sk_06_00"));
        }

        let coord_root = Path::new(r"E:\koikatsu\UserData\coordinate");
        if coord_root.exists() {
            let mut stack = vec![coord_root.to_path_buf()];
            let mut count = 0usize;
            while let Some(dir) = stack.pop() {
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    for ent in rd.flatten() {
                        let p = ent.path();
                        if p.is_dir() {
                            stack.push(p);
                        } else if p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("png")).unwrap_or(false) {
                            let loaded = load_coordinate(&p)
                                .unwrap_or_else(|e| panic!("Failed to parse coordinate {}: {e}", p.display()));
                            assert_eq!(loaded.coordinate.parts.len(), 9, "9 cloth parts expected in {}", p.display());
                            assert!(peek_coordinate_meta(&p).is_some(), "peek_coordinate_meta failed on {}", p.display());
                            count += 1;
                        }
                    }
                }
            }
            assert!(count > 0);
        }
    }

    #[test]
    fn copy_clothes_and_accessories_between_coords_preserves_plugin_data() {
        let mut card = KoikatsuCard {
            file_path: String::new(),
            marker: "Test".into(),
            version: "0.0.0".into(),
            product_no: 100,
            card_png_bytes: vec![],
            face_png_bytes: vec![],
            custom: CustomData::default(),
            coordinates: vec![CoordinateData::default(), CoordinateData::default()],
            parameter: ParameterData::default(),
            status: StatusData::default(),
            uar_info: vec![],
            me_textures: HashMap::new(),
            me_tex_props: vec![],
            me_float_props: vec![],
            me_color_props: vec![],
            me_renderer_props: vec![],
            me_shader_props: vec![],
            hair_acc_custom: HashMap::new(),
            pushup: PushupData::default(),
            kcox_overlays: HashMap::new(),
            ksox_overlays: HashMap::new(),
            ksox_coord_overlays: HashMap::new(),
            kcox_cached_paths: HashMap::new(),
            ksox_cached_paths: HashMap::new(),
            ksox_coord_cached_paths: HashMap::new(),
            abm_bone_data: HashMap::new(),
            uncensor_body_guid: None,
        };
        for c in &mut card.coordinates {
            c.parts.resize(9, ClothPart::default());
            c.sub_parts_id = vec![0, 0, 0];
            c.accessories.resize(20, AccessoryPart::default());
        }
        // Populate coord 0 (In School)
        card.coordinates[0].parts[0].id = 10;
        card.coordinates[0].parts[0].color_info.resize(4, ClothColorInfo::default());
        card.coordinates[0].parts[0].color_info[3].base_color = [0.1, 0.2, 0.9, 1.0];
        card.coordinates[0].sub_parts_id = vec![11, 22, 33];
        card.coordinates[0].parts[8].id = 77;
        card.coordinates[0].accessories[2] = AccessoryPart {
            acc_type: 121,
            id: 55,
            parent_key: "N_Head".into(),
            ..Default::default()
        };
        card.uar_info.push(UarResolveInfo {
            mod_id: "m.top".into(),
            slot: 1,
            property: "outfit0.ChaFileClothes.ClothesTop".into(),
            category_no: 105,
        });
        card.uar_info.push(UarResolveInfo {
            mod_id: "m.subb".into(),
            slot: 2,
            property: "outfit0.ChaFileClothes.ClothesJacketSubB".into(),
            category_no: 211,
        });
        card.uar_info.push(UarResolveInfo {
            mod_id: "m.acc2".into(),
            slot: 3,
            property: "outfit0.accessory2.PartsInfo.id".into(),
            category_no: 121,
        });
        card.kcox_overlays
            .insert((0, "Colormask_ct_top_parts_B".into()), (vec![4, 5], false));
        card.pushup.top.insert(
            0,
            PushupClothConfig {
                enabled: true,
                ..Default::default()
            },
        );
        card.hair_acc_custom.insert(
            (0, 2),
            HairAccCustomInfo {
                hair_gloss: true,
                color_match: true,
                ..Default::default()
            },
        );
        card.me_float_props.push(MatFloatOverride {
            object_type: 2,
            coord_idx: 0,
            slot: 2,
            mat_name: "mat".into(),
            property: "Gloss".into(),
            value: 0.75,
        });

        // Target coord 1 starts with its own Part A/C & Top
        card.coordinates[1].parts[0].id = 99;
        card.coordinates[1].sub_parts_id = vec![100, 200, 300];
        card.uar_info.push(UarResolveInfo {
            mod_id: "old.subb".into(),
            slot: 9,
            property: "outfit1.ChaFileClothes.ClothesJacketSubB".into(),
            category_no: 211,
        });

        // Copy only Part B and Outdoor Shoes from coord 0 -> coord 1
        let mut sel = OutfitClothesCopySelection {
            clothes: [false; 9],
            sub_parts: [false; 3],
        };
        sel.sub_parts[1] = true;
        sel.clothes[8] = true;
        card.copy_clothes_between_coords(0, 1, &sel);

        assert_eq!(card.coordinates[1].parts[0].id, 99, "Top must remain unchanged");
        assert_eq!(card.coordinates[1].sub_parts_id, vec![100, 22, 300], "Only Part B copied");
        assert_eq!(card.coordinates[1].parts[8].id, 77, "Outdoor shoes copied");
        assert!(card
            .uar_info
            .iter()
            .any(|u| u.property == "outfit1.ChaFileClothes.ClothesJacketSubB" && u.mod_id == "m.subb"));
        assert!(!card.uar_info.iter().any(|u| u.mod_id == "old.subb"));
        assert!(!card
            .uar_info
            .iter()
            .any(|u| u.property == "outfit1.ChaFileClothes.ClothesTop"));
        assert!(card.kcox_overlays.contains_key(&(1, "Colormask_ct_top_parts_B".into())));
        assert!(!card.pushup.top.contains_key(&1));

        // Copy only accessory slot 2 from coord 0 -> coord 1
        let mut acc_mask = vec![false; 20];
        acc_mask[2] = true;
        card.copy_accessories_between_coords(0, 1, &acc_mask);
        assert_eq!(card.coordinates[1].accessories[2].id, 55);
        assert!(card
            .uar_info
            .iter()
            .any(|u| u.property == "outfit1.accessory2.PartsInfo.id" && u.mod_id == "m.acc2"));
        assert!(card.hair_acc_custom.get(&(1, 2)).map(|h| h.color_match).unwrap_or(false));
        assert!(card
            .me_float_props
            .iter()
            .any(|o| o.object_type == 2 && o.coord_idx == 1 && o.slot == 2));
    }
}
