//! Main eframe application & modern minimal Koikatsu-inspired UI.

use crate::backend::{
    build_request, find_project_paths, AnimCatalogEntry, BackendMsg, BackendWorker,
    PoseFileEntry, StudioBoneEntry,
};
use crate::card::{
    accessory_type_name, load_card, load_coordinate, peek_card_meta, peek_coordinate_meta,
    CostumeApplySelection, KoikatsuCard, KoikatsuCoordinate, OutfitClothesCopySelection,
    BODY_SHAPE_NAMES, CLOTH_SLOT_NAMES, COORDINATE_NAMES, FACE_SHAPE_NAMES,
};
use crate::db::{
    bust_bucket_of, list_direct_subfolders, AdvancedCardFilter, CardDatabase, CardEntry,
    CardFilterSpec, CatalogKind, CountFilterMode, FilterState, FolderTile, BUST_BUCKET_NAMES,
    BUST_BUCKET_SHORT, COLOR_BUCKETS, HAIR_CUSTOM_BUCKET,
};
use crate::pose::{load_studio_pose, LoadedAnimation, StudioPose};
use crate::procedural::{build_floor_disc, build_procedural_character};
use crate::renderer::{CameraState, SceneRenderer};
use crate::rig::{DynamicBoneSolver, PoseParams, RigAssets};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use glam::Vec3;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

#[derive(PartialEq, Clone, Copy)]
enum NavTab {
    Cards,
    Costumes,
    Face,
    Body,
    Hair,
    Outfit,
    Info,
    Settings,
}

#[derive(PartialEq, Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum BgMode {
    Image,
    Static,
}

#[derive(PartialEq, Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) enum ScreenshotTarget {
    #[default]
    Folder,
    Clipboard,
    Both,
}

/// Persistent application settings stored in a separate human-readable `config.json` file.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct AppConfig {
    pub abdata_dir: String,
    pub python_exe: String,
    pub bg_mode: BgMode,
    pub bg_index: usize,
    pub static_bg_color: [f32; 3],
    pub left_panel_open: bool,
    pub right_panel_open: bool,
    pub show_cloth_state_menu: bool,
    pub show_camera_presets: bool,
    pub reset_outfit_on_card_switch: bool,
    pub advanced_costumes: bool,
    pub advanced_filters: bool,
    pub advanced_chara_edit: bool,
    pub show_card_meta_badges: bool,
    pub enable_breast_physics: bool,
    pub enable_hair_physics: bool,
    pub enable_part_anim: bool,
    pub config_brow_through_hair: bool,
    pub config_eyes_through_hair: bool,
    pub auto_blink: bool,
    pub animate_pose: bool,
    pub gaze_mode: usize,
    pub head_dir_mode: usize,
    pub pose_idx: usize,
    pub light_xy: [f32; 2],
    pub shadow_type: usize,
    pub shadow_density: f32,
    pub outline_density: f32,
    pub outline_thickness: f32,
    pub rim_strength: f32,
    pub anim_loop: bool,
    pub anim_speed: f32,
    pub pose_browser_columns: usize, // 0 = Auto, 2..=6 = fixed columns
    pub pose_browser_show_preview_slots: bool,
    pub screenshot_target: ScreenshotTarget,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            abdata_dir: r"E:\koikatsu\abdata".to_string(),
            python_exe: "python".to_string(),
            bg_mode: BgMode::Image,
            bg_index: 0,
            static_bg_color: [0.10, 0.12, 0.17],
            left_panel_open: true,
            right_panel_open: true,
            show_cloth_state_menu: true,
            show_camera_presets: false,
            reset_outfit_on_card_switch: true,
            advanced_costumes: false,
            advanced_filters: false,
            advanced_chara_edit: false,
            show_card_meta_badges: false,
            enable_breast_physics: true,
            enable_hair_physics: true,
            enable_part_anim: true,
            config_brow_through_hair: true,
            config_eyes_through_hair: true,
            auto_blink: true,
            animate_pose: true,
            gaze_mode: 0,
            head_dir_mode: 0,
            pose_idx: 0,
            light_xy: [0.60, 0.25],
            shadow_type: 4,
            shadow_density: 74.0,
            outline_density: 100.0,
            outline_thickness: 31.0,
            rim_strength: 0.55,
            anim_loop: true,
            anim_speed: 1.0,
            pose_browser_columns: 0,
            pose_browser_show_preview_slots: true,
            screenshot_target: ScreenshotTarget::Folder,
        }
    }
}

impl AppConfig {
    pub(crate) fn load(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut cfg) => {
                cfg.shadow_type = cfg.shadow_type.min(6);
                cfg.shadow_density = cfg.shadow_density.clamp(0.0, 100.0);
                cfg.outline_density = cfg.outline_density.clamp(0.0, 100.0);
                cfg.outline_thickness = cfg.outline_thickness.clamp(0.0, 100.0);
                cfg.rim_strength = cfg.rim_strength.clamp(0.0, 2.0);
                cfg.anim_speed = cfg.anim_speed.clamp(0.1, 2.5);
                cfg.gaze_mode = cfg.gaze_mode.min(3);
                cfg.head_dir_mode = cfg.head_dir_mode.min(3);
                cfg.pose_idx = cfg.pose_idx.min(4);
                if cfg.pose_browser_columns != 0 {
                    cfg.pose_browser_columns = cfg.pose_browser_columns.clamp(2, 6);
                }
                Some(cfg)
            }
            Err(e) => {
                crate::logger::warn("config", format!("failed to parse {}: {e}", path.display()));
                None
            }
        }
    }

    pub(crate) fn save_atomic(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| format!("serialize config: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json.as_bytes()).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).or_else(|_| {
            // Windows rename fallback if destination is briefly locked
            std::fs::write(path, json.as_bytes()).map_err(|e| format!("write {}: {e}", path.display()))
        })?;
        let _ = std::fs::remove_file(&tmp);
        Ok(())
    }
}

/// Extensible thumbnail cache for the expanded Pose Browser window.
/// Ready to bind pre-rendered or on-demand pose preview textures (`"clip:<bundle>::<clip>"` / `"dat:<path>"`).
#[derive(Default)]
struct PosePreviewStore {
    textures: HashMap<String, egui::TextureHandle>,
}

impl PosePreviewStore {
    fn get(&self, key: &str) -> Option<egui::TextureId> {
        self.textures.get(key).map(|h| h.id())
    }
}

struct CardTagEditorState {
    card_path: PathBuf,
    card_name: String,
    rel_dir: String,
    alias_input: String,
    new_tag_input: String,
}

struct AdvancedCostumeModal {
    coord: KoikatsuCoordinate,
    coord_path: PathBuf,
    selection: CostumeApplySelection,
}

struct CopyClothesModal {
    src_coord: usize,
    dst_coord: usize,
    selection: OutfitClothesCopySelection,
    status_note: Option<String>,
}

struct CopyAccessoriesModal {
    src_coord: usize,
    dst_coord: usize,
    slots: Vec<bool>,
    status_note: Option<String>,
}

#[derive(Default)]
pub(crate) struct ItemNameCatalog {
    pub(crate) vanilla_names: HashMap<(i32, i32), String>,
    pub(crate) vanilla_top_kind: HashMap<i32, i32>,
    pub(crate) mod_names: HashMap<(String, i32, i32), String>,
    pub(crate) mod_top_kind: HashMap<(String, i32, i32), i32>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum StrOrInt {
    Str(String),
    Int(i64),
}

impl StrOrInt {
    fn as_i32(&self) -> Option<i32> {
        match self {
            StrOrInt::Str(s) => s.trim().parse::<i32>().ok(),
            StrOrInt::Int(n) => Some(*n as i32),
        }
    }
}

#[derive(serde::Deserialize)]
struct MinimalCatalogRow {
    #[serde(rename = "Name", default)]
    name: Option<String>,
    #[serde(rename = "Kind", default)]
    kind: Option<StrOrInt>,
}

#[derive(serde::Deserialize)]
struct MinimalVanillaCatalog {
    #[serde(default)]
    categories: HashMap<String, HashMap<String, MinimalCatalogRow>>,
}

#[derive(serde::Deserialize)]
struct MinimalModCatalog {
    #[serde(default)]
    mods: HashMap<String, HashMap<String, HashMap<String, MinimalCatalogRow>>>,
}

impl ItemNameCatalog {
    pub(crate) fn load(cache_dir: &Path) -> Self {
        let mut out = Self::default();
        if let Ok(bytes) = std::fs::read(cache_dir.join("catalog.json")) {
            if let Ok(parsed) = serde_json::from_slice::<MinimalVanillaCatalog>(&bytes) {
                for (cat_s, items) in parsed.categories {
                    let Ok(cat_no) = cat_s.parse::<i32>() else { continue };
                    for (id_s, row) in items {
                        let Ok(item_id) = id_s.parse::<i32>() else { continue };
                        if let Some(name) = row.name {
                            let clean = if name == "なし" { "None".to_string() } else { name };
                            out.vanilla_names.insert((cat_no, item_id), clean);
                        }
                        if cat_no == 105 {
                            if let Some(kind) = row.kind.and_then(|k| k.as_i32()) {
                                out.vanilla_top_kind.insert(item_id, kind);
                            }
                        }
                    }
                }
            }
        }
        if let Ok(bytes) = std::fs::read(cache_dir.join("mod_catalog.json")) {
            if let Ok(parsed) = serde_json::from_slice::<MinimalModCatalog>(&bytes) {
                for (mod_id, cats) in parsed.mods {
                    for (cat_s, slots) in cats {
                        let Ok(cat_no) = cat_s.parse::<i32>() else { continue };
                        for (slot_s, row) in slots {
                            let Ok(slot_id) = slot_s.parse::<i32>() else { continue };
                            if let Some(name) = row.name {
                                let clean = if name == "なし" { "None".to_string() } else { name };
                                out.mod_names.insert((mod_id.clone(), cat_no, slot_id), clean);
                            }
                            if cat_no == 105 {
                                if let Some(kind) = row.kind.and_then(|k| k.as_i32()) {
                                    out.mod_top_kind.insert((mod_id.clone(), cat_no, slot_id), kind);
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn find_uar<'a>(
        card: &'a KoikatsuCard,
        coord_idx: usize,
        suffixes: &[&str],
    ) -> Option<&'a crate::card::UarResolveInfo> {
        let pref = format!("outfit{coord_idx}.");
        for suf in suffixes {
            let full = format!("{pref}{suf}");
            if let Some(u) = card.uar_info.iter().find(|u| u.property == full) {
                return Some(u);
            }
        }
        None
    }

    fn lookup_mod_or_vanilla(&self, uar: Option<&crate::card::UarResolveInfo>, cat_no: i32, item_id: i32) -> String {
        if let Some(u) = uar {
            let cat = if u.category_no > 0 { u.category_no } else { cat_no };
            if let Some(n) = self.mod_names.get(&(u.mod_id.clone(), cat, u.slot)) {
                return n.clone();
            }
            if cat != cat_no {
                if let Some(n) = self.mod_names.get(&(u.mod_id.clone(), cat_no, u.slot)) {
                    return n.clone();
                }
            }
            return format!("Mod #{} ({})", u.slot, u.mod_id);
        }
        if item_id < 0 {
            return "None".to_string();
        }
        self.vanilla_names
            .get(&(cat_no, item_id))
            .cloned()
            .unwrap_or_else(|| if item_id == 0 { "None".to_string() } else { format!("ID {item_id}") })
    }

    fn cloth_name(&self, card: &KoikatsuCard, coord_idx: usize, slot: usize) -> String {
        let Some(coord) = card.coordinates.get(coord_idx) else {
            return "None".to_string();
        };
        let item_id = coord.parts.get(slot).map(|p| p.id).unwrap_or(-1);
        let cat_no = [105, 106, 107, 108, 109, 110, 111, 112, 112]
            .get(slot)
            .copied()
            .unwrap_or(105);
        let uar_sufs: &[&str] = match slot {
            0 => &["ChaFileClothes.ClothesTop"],
            1 => &["ChaFileClothes.ClothesBot"],
            2 => &["ChaFileClothes.ClothesBra"],
            3 => &["ChaFileClothes.ClothesShorts"],
            4 => &["ChaFileClothes.ClothesGloves"],
            5 => &["ChaFileClothes.ClothesPants", "ChaFileClothes.ClothesPanst"],
            6 => &["ChaFileClothes.ClothesSocks"],
            7 => &["ChaFileClothes.ClothesShoesInner"],
            8 => &["ChaFileClothes.ClothesShoesOuter"],
            _ => &[],
        };
        self.lookup_mod_or_vanilla(Self::find_uar(card, coord_idx, uar_sufs), cat_no, item_id)
    }

    fn sub_part_name(&self, card: &KoikatsuCard, coord_idx: usize, sub_idx: usize) -> String {
        let Some(coord) = card.coordinates.get(coord_idx) else {
            return "None".to_string();
        };
        let top_id = coord.parts.first().map(|p| p.id).unwrap_or(0);
        let top_uar = Self::find_uar(card, coord_idx, &["ChaFileClothes.ClothesTop"]);
        let top_kind = if let Some(u) = top_uar {
            let cat = if u.category_no > 0 { u.category_no } else { 105 };
            self.mod_top_kind
                .get(&(u.mod_id.clone(), cat, u.slot))
                .copied()
                .unwrap_or(0)
        } else {
            self.vanilla_top_kind.get(&top_id).copied().unwrap_or(0)
        };
        let (cats, sufs): ([i32; 3], [&[&str]; 3]) = match top_kind {
            1 => (
                [200, 201, 202],
                [
                    &["ChaFileClothes.ClothesSailorSubA", "ChaFileClothes.ClothesSubParts0"],
                    &["ChaFileClothes.ClothesSailorSubB", "ChaFileClothes.ClothesSubParts1"],
                    &["ChaFileClothes.ClothesSailorSubC", "ChaFileClothes.ClothesSubParts2"],
                ],
            ),
            2 => (
                [210, 211, 212],
                [
                    &["ChaFileClothes.ClothesJacketSubA", "ChaFileClothes.ClothesSubParts0"],
                    &["ChaFileClothes.ClothesJacketSubB", "ChaFileClothes.ClothesSubParts1"],
                    &["ChaFileClothes.ClothesJacketSubC", "ChaFileClothes.ClothesSubParts2"],
                ],
            ),
            _ => return "None".to_string(),
        };
        let sub_id = coord.sub_parts_id.get(sub_idx).copied().unwrap_or(0);
        self.lookup_mod_or_vanilla(Self::find_uar(card, coord_idx, sufs[sub_idx]), cats[sub_idx], sub_id)
    }

    fn acc_name(&self, card: &KoikatsuCard, coord_idx: usize, slot: usize) -> String {
        let Some(ap) = card
            .coordinates
            .get(coord_idx)
            .and_then(|c| c.accessories.get(slot))
        else {
            return "None".to_string();
        };
        if ap.acc_type <= 120 {
            return "None".to_string();
        }
        let acc_pref = format!("outfit{coord_idx}.accessory{slot}.");
        let uar = card
            .uar_info
            .iter()
            .find(|u| {
                u.property.starts_with(&acc_pref)
                    && (u.property.ends_with(".id") || u.property.ends_with("PartsInfo.id"))
            })
            .or_else(|| card.uar_info.iter().find(|u| u.property.starts_with(&acc_pref)));
        if uar.is_none() && ap.id < 0 {
            return "None".to_string();
        }
        self.lookup_mod_or_vanilla(uar, ap.acc_type, ap.id)
    }
}

struct BrowserState {
    folders: Vec<(String, PathBuf)>,
    selected_folder: usize,
    current_subpath: String,
    entries: Vec<CardEntry>,
    thumbs: HashMap<PathBuf, egui::TextureHandle>,
    search: String,
    show_filters: bool,
    filter_show_folders: bool,
    filter_show_nested: bool,
    tag_filters: HashMap<String, FilterState>,
    folder_filters: HashMap<String, FilterState>,
    adv_filter: AdvancedCardFilter,
    show_card_meta_badges: bool,
    scan_seq: u64,
    scanning: bool,
    scan_rx: Option<mpsc::Receiver<(u64, Vec<CardEntry>, Vec<String>)>>,
}

impl BrowserState {
    fn new(folders: Vec<(String, PathBuf)>) -> Self {
        Self {
            folders,
            selected_folder: 0,
            current_subpath: String::new(),
            entries: Vec::new(),
            thumbs: HashMap::new(),
            search: String::new(),
            show_filters: false,
            filter_show_folders: true,
            filter_show_nested: false,
            tag_filters: HashMap::new(),
            folder_filters: HashMap::new(),
            adv_filter: AdvancedCardFilter::default(),
            show_card_meta_badges: false,
            scan_seq: 0,
            scanning: false,
            scan_rx: None,
        }
    }
}

pub struct KoiRustsuApp {
    renderer: SceneRenderer,
    camera: CameraState,
    camera_presets: [CameraState; 5],
    active_cam_preset: Option<usize>,

    // Current card & assets
    card: KoikatsuCard,
    loaded_card: KoikatsuCard,
    me_tex_paths: HashMap<i32, String>,
    loaded_me_tex_paths: HashMap<i32, String>,
    rig: Option<RigAssets>,
    base_rig_cache: Option<Arc<crate::rig::BaseRigAssets>>,
    part_cache: HashMap<String, Arc<crate::rig::LoadedPart>>,
    backend: BackendWorker,
    request_seq: u64,
    is_loading_assets: bool,
    backend_status: String,
    mesh_dirty: bool,

    // Paths & Config persistence
    abdata_dir: PathBuf,
    python_exe: String,
    script_path: PathBuf,
    cache_dir: PathBuf,
    config_path: PathBuf,
    last_saved_config: AppConfig,
    config_dirty_since: Option<f32>,
    config_status_msg: String,

    // Card & costume browsers + SQLite index
    card_db: Option<Arc<CardDatabase>>,
    card_browser: BrowserState,
    costume_browser: BrowserState,
    all_known_tags: Vec<String>,
    tag_editor: Option<CardTagEditorState>,
    quick_tag_input: String,
    advanced_costumes: bool,
    advanced_filters: bool,
    advanced_chara_edit: bool,
    advanced_costume_modal: Option<AdvancedCostumeModal>,
    copy_clothes_modal: Option<CopyClothesModal>,
    copy_accessories_modal: Option<CopyAccessoriesModal>,
    item_catalog: Option<ItemNameCatalog>,
    active_costume_path: Option<String>,

    // Backgrounds
    bg_mode: BgMode,
    bg_paths: Vec<PathBuf>,
    bg_index: usize,
    bg_tex_cache: HashMap<PathBuf, egui::TextureHandle>,
    static_bg_color: [f32; 3],

    // UI state
    active_tab: NavTab,
    left_panel_open: bool,
    right_panel_open: bool,

    // Koikatsu Control Panel state
    coord_idx: usize,
    loaded_coord_idx: usize,
    reset_outfit_on_card_switch: bool,
    clothes_state: [u8; 9], // per-slot: 0=On, 1=Shift, 2=Hang, 3=Off
    body_visible: bool,
    show_cloth_state_menu: bool,
    show_camera_presets: bool,
    shoes_type: u8,       // 0=Indoors, 1=Outdoors
    show_acc_main: bool,
    show_acc_sub: bool,
    eyebrow_ptn: i32,
    eyes_ptn: i32,
    eye_open: f32,
    auto_blink: bool,
    mouth_ptn: i32,
    mouth_open: f32,
    gaze_mode: usize, // 0=Camera, 1=Front, 2=Left, 3=Right
    head_dir_mode: usize, // 0=Front, 1=Camera, 2=Left, 3=Right
    pose_idx: usize,  // 0=Standard, 1=Idle, 2=Hands on Hips, 3=Cute Tilt, 4=T-Pose
    animate_pose: bool,
    enable_breast_physics: bool,
    enable_hair_physics: bool,
    enable_part_anim: bool,
    config_brow_through_hair: bool,
    config_eyes_through_hair: bool,
    pushup_ui_is_top: bool,
    head_type_options: Vec<(i32, String)>,
    face_detail_options: Vec<(i32, String)>,
    eyebrow_options: Vec<(i32, String)>,
    eyeline_up_options: Vec<(i32, String)>,
    eyeline_down_options: Vec<(i32, String)>,
    eyeline_catalog_loaded: bool,
    abm_side_sel: HashMap<&'static str, u8>,
    item_picker: crate::item_picker::ItemPickerState,
    iris_edit_side: u8,
    eye_overlay_per_outfit: bool,
    eye_over_side: u8,
    eye_under_side: u8,
    overlay_preview_cache: HashMap<String, egui::TextureHandle>,
    uncensor_override: Option<String>,
    available_uncensors: Vec<crate::backend::UncensorEntry>,

    // Lighting & shader (Koikatsu Light Settings)
    light_xy: [f32; 2],
    shadow_type: usize,     // 0..6 (4 = Deep & Smooth)
    shadow_density: f32,    // 0..100 (74 default)
    outline_density: f32,   // 0..100 (100 default)
    outline_thickness: f32, // 0..100 (31 default)
    rim_strength: f32,
    start_time: std::time::Instant,
    last_frame_t: f32,
    db_solver: DynamicBoneSolver,
    char_head_y: f32,
    char_height_ratio: f32,
    pending_audit_warnings: Option<Vec<String>>,
    console_open: bool,
    console_filter: String,
    console_min_level: u8,
    console_auto_scroll: bool,
    console_copied_until: f32,

    // Koikatsu Animations & Studio (.dat) Poses
    anim_catalog: Vec<AnimCatalogEntry>,
    anim_categories: Vec<String>,
    studio_bones: Arc<HashMap<i32, StudioBoneEntry>>,
    studio_pose_files: Vec<PoseFileEntry>,
    anim_catalog_requested: bool,
    anim_search: String,
    anim_cat_idx: usize,
    pose_search: String,
    anim_tab_poses: bool,
    active_anim: Option<Arc<LoadedAnimation>>,
    active_anim_key: Option<(String, String)>,
    anim_playing: bool,
    anim_loop: bool,
    anim_speed: f32,
    anim_time: f32,
    last_anim_step_t: f32,
    anim_loading_status: String,
    active_studio_pose: Option<Arc<StudioPose>>,
    active_pose_path: Option<String>,
    pending_anim_seek_norm: Option<((String, String), f32)>,
    pose_browser_open: bool,
    pose_browser_columns: usize, // 0 = Auto, 2..=6
    pose_browser_show_preview_slots: bool,
    pose_browser_folder: String, // "" = All folders for .dat poses
    pose_previews: PosePreviewStore,

    // Viewport screenshot & video recording
    captures_dir: PathBuf,
    screenshot_target: ScreenshotTarget,
    pending_screenshot: bool,
    pending_start_rec: bool,
    video_recorder: Option<crate::capture::VideoRecorder>,
    rec_fps: u32,
    rec_last_frame_t: f32,
    bg_rgba_cache: Option<(PathBuf, u32, u32, Vec<u8>)>,
    capture_toast: Option<(String, bool, f32)>,
}

fn feather_icon<'a>(src: egui::ImageSource<'a>, size: f32, tint: Color32) -> egui::Image<'a> {
    egui::Image::new(src)
        .fit_to_exact_size(Vec2::splat(size))
        .tint(tint)
}

impl KoiRustsuApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        Self::apply_modern_theme(&cc.egui_ctx);

        let render_state = cc
            .wgpu_render_state
            .as_ref()
            .expect("wgpu render state required");
        let (script_path, cache_dir) = find_project_paths();
        let app_root = cache_dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let logs_dir = app_root.join("logs");
        let log_file = crate::logger::init(&logs_dir);
        let config_path = app_root.join("config.json");
        let loaded_cfg = AppConfig::load(&config_path);
        let cfg_existed = loaded_cfg.is_some();
        let cfg = loaded_cfg.unwrap_or_default();
        let default_abdata = PathBuf::from(&cfg.abdata_dir);
        crate::logger::info(
            "app",
            format!(
                "start log={} config={} (loaded={}) abdata={} (exists={})",
                log_file.display(),
                config_path.display(),
                cfg_existed,
                default_abdata.display(),
                default_abdata.exists()
            ),
        );
        let renderer = SceneRenderer::new(render_state, &cache_dir);
        let mut card_folders = Vec::new();
        let ws_dir = PathBuf::from(r"c:\HDD\code\gemini antigrav\koikatsu\koiRUSTsu");
        if ws_dir.exists() {
            card_folders.push(("Workspace".to_string(), ws_dir.clone()));
        } else if let Ok(cwd) = std::env::current_dir() {
            card_folders.push(("Current".to_string(), cwd));
        }
        let kk_female = PathBuf::from(r"E:\koikatsu\UserData\chara\female");
        if kk_female.exists() {
            card_folders.push(("Female".to_string(), kk_female));
        }

        let mut coord_folders = Vec::new();
        let kk_coord = PathBuf::from(r"E:\koikatsu\UserData\coordinate");
        if kk_coord.exists() {
            coord_folders.push(("Coordinate".to_string(), kk_coord));
        } else if let Some(parent) = default_abdata.parent() {
            let candidate = parent.join("UserData").join("coordinate");
            if candidate.exists() {
                coord_folders.push(("Coordinate".to_string(), candidate));
            }
        }

        let card_db = CardDatabase::open(cache_dir.join("cards.db")).ok().map(Arc::new);
        let all_known_tags = card_db
            .as_ref()
            .and_then(|db| db.list_all_tags().ok())
            .unwrap_or_default();

        // Scan backgrounds
        let mut bg_paths = Vec::new();
        let bg_dir = PathBuf::from(r"E:\koikatsu\UserData\bg");
        if bg_dir.exists() {
            if let Ok(entries) = std::fs::read_dir(&bg_dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("png")).unwrap_or(false) {
                        bg_paths.push(p);
                    }
                }
            }
            bg_paths.sort();
        }

        let presets = [
            CameraState {
                target: Vec3::new(0.0, 1.32, 0.0),
                yaw: 0.0,
                pitch: 0.04,
                distance: 1.05,
                fov_deg: 30.0,
            },
            CameraState {
                target: Vec3::new(0.0, 0.88, 0.0),
                yaw: 0.0,
                pitch: 0.06,
                distance: 2.35,
                fov_deg: 34.0,
            },
            CameraState {
                target: Vec3::new(0.0, 1.48, 0.02),
                yaw: 0.08,
                pitch: 0.02,
                distance: 0.55,
                fov_deg: 28.0,
            },
            CameraState {
                target: Vec3::new(0.0, 0.95, 0.0),
                yaw: 0.65,
                pitch: 0.10,
                distance: 2.15,
                fov_deg: 32.0,
            },
            CameraState {
                target: Vec3::new(0.0, 0.95, 0.0),
                yaw: std::f32::consts::PI,
                pitch: 0.08,
                distance: 2.15,
                fov_deg: 32.0,
            },
        ];

        // Load Lazy.png or first available card
        let initial_card_path = ws_dir.join("Lazy.png");
        let fallback_card = KoikatsuCard {
            file_path: String::new(),
            marker: "Procedural".into(),
            version: "0.0.0".into(),
            product_no: 100,
            card_png_bytes: Vec::new(),
            face_png_bytes: Vec::new(),
            custom: Default::default(),
            coordinates: vec![Default::default()],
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

        let mut card = if initial_card_path.exists() {
            match load_card(&initial_card_path) {
                Ok(c) => c,
                Err(e) => {
                    crate::logger::error(
                        "card",
                        format!("initial card load failed ({}): {e}", initial_card_path.display()),
                    );
                    fallback_card
                }
            }
        } else {
            fallback_card
        };

        let python_exe = if cfg.python_exe.trim().is_empty() {
            "python".to_string()
        } else {
            cfg.python_exe.clone()
        };
        let backend = BackendWorker::spawn(
            python_exe.clone(),
            script_path.clone(),
            default_abdata.clone(),
            cache_dir.clone(),
        );

        let init_coord = card.status.coordinate_type.min(6);
        let init_pushup_top = card.pushup.top.get(&init_coord).map(|c| c.enabled).unwrap_or(false)
            && !card.pushup.bra.get(&init_coord).map(|c| c.enabled).unwrap_or(false);
        let init_me_tex = card.ensure_me_textures_cached(&cache_dir);
        let init_bg_mode = if bg_paths.is_empty() { BgMode::Static } else { cfg.bg_mode };
        let init_bg_index = if bg_paths.is_empty() {
            0
        } else {
            cfg.bg_index.min(bg_paths.len() - 1)
        };
        let mut card_browser = BrowserState::new(card_folders);
        card_browser.show_card_meta_badges = cfg.show_card_meta_badges;
        let mut app = Self {
            renderer,
            camera: CameraState {
                target: presets[1].target,
                yaw: presets[1].yaw,
                pitch: presets[1].pitch,
                distance: presets[1].distance,
                fov_deg: presets[1].fov_deg,
            },
            camera_presets: presets,
            active_cam_preset: Some(1),
            coord_idx: init_coord,
            loaded_coord_idx: init_coord,
            reset_outfit_on_card_switch: cfg.reset_outfit_on_card_switch,
            shoes_type: card.status.shoes_type,
            eyebrow_ptn: card.status.eyebrow_ptn,
            eyes_ptn: card.status.eyes_ptn,
            eye_open: card.status.eyes_open_max.clamp(0.0, 1.0),
            auto_blink: if cfg_existed { cfg.auto_blink } else { card.status.eyes_blink },
            mouth_ptn: card.status.mouth_ptn,
            mouth_open: card.status.mouth_open_max,
            me_tex_paths: init_me_tex.clone(),
            loaded_me_tex_paths: init_me_tex,
            loaded_card: card.clone(),
            card,
            rig: None,
            base_rig_cache: None,
            part_cache: HashMap::new(),
            backend,
            request_seq: 0,
            is_loading_assets: false,
            backend_status: "Procedural Preview".into(),
            mesh_dirty: true,
            abdata_dir: default_abdata,
            python_exe,
            script_path,
            cache_dir: cache_dir.clone(),
            config_path: config_path.clone(),
            last_saved_config: cfg.clone(),
            config_dirty_since: None,
            config_status_msg: String::new(),
            card_db,
            card_browser,
            costume_browser: BrowserState::new(coord_folders),
            all_known_tags,
            tag_editor: None,
            quick_tag_input: String::new(),
            advanced_costumes: cfg.advanced_costumes,
            advanced_filters: cfg.advanced_filters,
            advanced_chara_edit: cfg.advanced_chara_edit,
            advanced_costume_modal: None,
            copy_clothes_modal: None,
            copy_accessories_modal: None,
            item_catalog: None,
            active_costume_path: None,
            bg_mode: init_bg_mode,
            bg_paths,
            bg_index: init_bg_index,
            bg_tex_cache: HashMap::new(),
            static_bg_color: cfg.static_bg_color,
            active_tab: NavTab::Cards,
            left_panel_open: cfg.left_panel_open,
            right_panel_open: cfg.right_panel_open,
            clothes_state: [0; 9],
            body_visible: true,
            show_cloth_state_menu: cfg.show_cloth_state_menu,
            show_camera_presets: cfg.show_camera_presets,
            show_acc_main: true,
            show_acc_sub: true,
            gaze_mode: cfg.gaze_mode,
            head_dir_mode: cfg.head_dir_mode,
            pose_idx: cfg.pose_idx,
            animate_pose: cfg.animate_pose,
            enable_breast_physics: cfg.enable_breast_physics,
            enable_hair_physics: cfg.enable_hair_physics,
            enable_part_anim: cfg.enable_part_anim,
            config_brow_through_hair: cfg.config_brow_through_hair,
            config_eyes_through_hair: cfg.config_eyes_through_hair,
            pushup_ui_is_top: init_pushup_top,
            head_type_options: Vec::new(),
            face_detail_options: Vec::new(),
            eyebrow_options: Vec::new(),
            eyeline_up_options: Vec::new(),
            eyeline_down_options: Vec::new(),
            eyeline_catalog_loaded: false,
            abm_side_sel: HashMap::new(),
            item_picker: crate::item_picker::ItemPickerState::new(&cache_dir),
            iris_edit_side: 0,
            eye_overlay_per_outfit: false,
            eye_over_side: 0,
            eye_under_side: 0,
            overlay_preview_cache: HashMap::new(),
            uncensor_override: None,
            available_uncensors: Vec::new(),
            light_xy: cfg.light_xy,
            shadow_type: cfg.shadow_type,
            shadow_density: cfg.shadow_density,
            outline_density: cfg.outline_density,
            outline_thickness: cfg.outline_thickness,
            rim_strength: cfg.rim_strength,
            start_time: std::time::Instant::now(),
            last_frame_t: 0.0,
            db_solver: DynamicBoneSolver::default(),
            char_head_y: 1.48,
            char_height_ratio: 1.0,
            pending_audit_warnings: None,
            console_open: false,
            console_filter: String::new(),
            console_min_level: 0,
            console_auto_scroll: true,
            console_copied_until: 0.0,
            anim_catalog: Vec::new(),
            anim_categories: vec!["All".to_string()],
            studio_bones: Arc::new(HashMap::new()),
            studio_pose_files: Vec::new(),
            anim_catalog_requested: false,
            anim_search: String::new(),
            anim_cat_idx: 0,
            pose_search: String::new(),
            anim_tab_poses: false,
            active_anim: None,
            active_anim_key: None,
            anim_playing: true,
            anim_loop: cfg.anim_loop,
            anim_speed: cfg.anim_speed,
            anim_time: 0.0,
            last_anim_step_t: 0.0,
            anim_loading_status: String::new(),
            active_studio_pose: None,
            active_pose_path: None,
            pending_anim_seek_norm: None,
            pose_browser_open: false,
            pose_browser_columns: cfg.pose_browser_columns,
            pose_browser_show_preview_slots: cfg.pose_browser_show_preview_slots,
            pose_browser_folder: String::new(),
            pose_previews: PosePreviewStore::default(),
            captures_dir: crate::capture::captures_dir(&app_root.join("cache")),
            screenshot_target: cfg.screenshot_target,
            pending_screenshot: false,
            pending_start_rec: false,
            video_recorder: None,
            rec_fps: 30,
            rec_last_frame_t: -1.0,
            bg_rgba_cache: None,
            capture_toast: None,
        };

        // Ensure config.json exists on first launch so users can inspect/edit it immediately.
        let initial_snap = app.capture_config();
        app.last_saved_config = initial_snap.clone();
        if !cfg_existed {
            let _ = initial_snap.save_atomic(&app.config_path);
        }

        app.scan_browser(CatalogKind::Cards);
        app.scan_browser(CatalogKind::Coordinates);
        app.trigger_backend_extract();
        if app.abdata_dir.exists() {
            app.anim_catalog_requested = true;
            app.backend.send_list_animations(app.request_seq);
        }
        app
    }

    fn capture_config(&self) -> AppConfig {
        AppConfig {
            abdata_dir: self.abdata_dir.to_string_lossy().into_owned(),
            python_exe: self.python_exe.clone(),
            bg_mode: self.bg_mode,
            bg_index: self.bg_index,
            static_bg_color: self.static_bg_color,
            left_panel_open: self.left_panel_open,
            right_panel_open: self.right_panel_open,
            show_cloth_state_menu: self.show_cloth_state_menu,
            show_camera_presets: self.show_camera_presets,
            reset_outfit_on_card_switch: self.reset_outfit_on_card_switch,
            advanced_costumes: self.advanced_costumes,
            advanced_filters: self.advanced_filters,
            advanced_chara_edit: self.advanced_chara_edit,
            show_card_meta_badges: self.card_browser.show_card_meta_badges,
            enable_breast_physics: self.enable_breast_physics,
            enable_hair_physics: self.enable_hair_physics,
            enable_part_anim: self.enable_part_anim,
            config_brow_through_hair: self.config_brow_through_hair,
            config_eyes_through_hair: self.config_eyes_through_hair,
            auto_blink: self.auto_blink,
            animate_pose: self.animate_pose,
            gaze_mode: self.gaze_mode,
            head_dir_mode: self.head_dir_mode,
            pose_idx: self.pose_idx,
            light_xy: self.light_xy,
            shadow_type: self.shadow_type,
            shadow_density: self.shadow_density,
            outline_density: self.outline_density,
            outline_thickness: self.outline_thickness,
            rim_strength: self.rim_strength,
            anim_loop: self.anim_loop,
            anim_speed: self.anim_speed,
            pose_browser_columns: self.pose_browser_columns,
            pose_browser_show_preview_slots: self.pose_browser_show_preview_slots,
            screenshot_target: self.screenshot_target,
        }
    }

    fn apply_config_defaults(&mut self) {
        let cfg = AppConfig::default();
        self.abdata_dir = PathBuf::from(&cfg.abdata_dir);
        self.python_exe = cfg.python_exe.clone();
        self.bg_mode = if self.bg_paths.is_empty() { BgMode::Static } else { cfg.bg_mode };
        self.bg_index = 0;
        self.static_bg_color = cfg.static_bg_color;
        self.left_panel_open = cfg.left_panel_open;
        self.right_panel_open = cfg.right_panel_open;
        self.show_cloth_state_menu = cfg.show_cloth_state_menu;
        self.show_camera_presets = cfg.show_camera_presets;
        self.reset_outfit_on_card_switch = cfg.reset_outfit_on_card_switch;
        self.advanced_costumes = cfg.advanced_costumes;
        self.advanced_filters = cfg.advanced_filters;
        self.advanced_chara_edit = cfg.advanced_chara_edit;
        self.card_browser.show_card_meta_badges = cfg.show_card_meta_badges;
        self.enable_breast_physics = cfg.enable_breast_physics;
        self.enable_hair_physics = cfg.enable_hair_physics;
        self.enable_part_anim = cfg.enable_part_anim;
        self.config_brow_through_hair = cfg.config_brow_through_hair;
        self.config_eyes_through_hair = cfg.config_eyes_through_hair;
        self.auto_blink = cfg.auto_blink;
        self.animate_pose = cfg.animate_pose;
        self.gaze_mode = cfg.gaze_mode;
        self.head_dir_mode = cfg.head_dir_mode;
        self.pose_idx = cfg.pose_idx;
        self.light_xy = cfg.light_xy;
        self.shadow_type = cfg.shadow_type;
        self.shadow_density = cfg.shadow_density;
        self.outline_density = cfg.outline_density;
        self.outline_thickness = cfg.outline_thickness;
        self.rim_strength = cfg.rim_strength;
        self.anim_loop = cfg.anim_loop;
        self.anim_speed = cfg.anim_speed;
        self.pose_browser_columns = cfg.pose_browser_columns;
        self.pose_browser_show_preview_slots = cfg.pose_browser_show_preview_slots;
        self.screenshot_target = cfg.screenshot_target;
        self.mesh_dirty = true;
        self.save_config_now();
    }

    fn save_config_now(&mut self) {
        let cur = self.capture_config();
        match cur.save_atomic(&self.config_path) {
            Ok(()) => {
                self.last_saved_config = cur;
                self.config_dirty_since = None;
                self.config_status_msg = "Saved".to_string();
            }
            Err(e) => {
                crate::logger::warn("config", format!("save failed: {e}"));
                self.config_status_msg = format!("Save error: {e}");
            }
        }
    }

    fn toggle_recording(&mut self, t: f32) {
        if let Some(rec) = self.video_recorder.take() {
            self.pending_start_rec = false;
            match rec.finish() {
                Ok(summary) => {
                    let fname = summary
                        .path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| summary.path.display().to_string());
                    crate::logger::info(
                        "capture",
                        format!(
                            "saved video {} ({} frames, dropped {}, {:.1}s, {})",
                            summary.path.display(),
                            summary.frames,
                            summary.dropped,
                            summary.elapsed_secs,
                            summary.backend_label
                        ),
                    );
                    self.capture_toast = Some((
                        format!("Saved {fname} ({}f, {:.1}s)", summary.frames, summary.elapsed_secs),
                        false,
                        t + 5.0,
                    ));
                }
                Err(e) => {
                    crate::logger::error("capture", format!("video finalize failed: {e}"));
                    self.capture_toast = Some((format!("Record error: {e}"), true, t + 6.0));
                }
            }
        } else if self.pending_start_rec {
            self.pending_start_rec = false;
        } else {
            self.pending_start_rec = true;
            self.rec_last_frame_t = -1.0;
        }
    }

    fn open_captures_folder(&self) {
        let _ = std::fs::create_dir_all(&self.captures_dir);
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("explorer")
                .arg(&self.captures_dir)
                .spawn();
        }
        #[cfg(not(windows))]
        {
            let _ = std::process::Command::new("xdg-open")
                .arg(&self.captures_dir)
                .spawn();
        }
    }

    fn capture_viewport_frame(&mut self, w: u32, h: u32, t: f32) {
        let want_shot = self.pending_screenshot;
        let want_start_rec = self.pending_start_rec;
        let want_rec_frame = self.video_recorder.as_ref().is_some_and(|rec| {
            self.rec_last_frame_t < 0.0 || (t - self.rec_last_frame_t) >= (1.0 / rec.fps() as f32) - 0.002
        });
        if !want_shot && !want_start_rec && !want_rec_frame {
            return;
        }
        self.pending_screenshot = false;
        self.pending_start_rec = false;

        let (rw, rh, mut rgba) = match self.renderer.read_target_rgba8() {
            Ok(v) => v,
            Err(e) => {
                crate::logger::error("capture", format!("GPU readback failed: {e}"));
                self.capture_toast = Some((format!("Capture error: {e}"), true, t + 5.0));
                return;
            }
        };

        // Composite active background (image cover-crop or static RGB) behind the 3D render
        let mut bg_ready = false;
        if self.bg_mode == BgMode::Image {
            if let Some(bg_path) = self.bg_paths.get(self.bg_index).cloned() {
                let cache_hit = self
                    .bg_rgba_cache
                    .as_ref()
                    .is_some_and(|(p, cw, ch, _)| p == &bg_path && *cw == rw && *ch == rh);
                if !cache_hit {
                    match crate::capture::prepare_cover_bg_rgba(&bg_path, rw, rh) {
                        Ok(buf) => {
                            self.bg_rgba_cache = Some((bg_path, rw, rh, buf));
                            bg_ready = true;
                        }
                        Err(e) => {
                            crate::logger::warn("capture", format!("bg composite skipped: {e}"));
                        }
                    }
                } else {
                    bg_ready = true;
                }
            }
        }
        let bg_slice = if bg_ready {
            self.bg_rgba_cache.as_ref().map(|(_, _, _, buf)| buf.as_slice())
        } else {
            None
        };
        crate::capture::composite_premul_srgb_over_bg(&mut rgba, bg_slice, self.static_bg_color);

        if want_shot {
            let save_file = matches!(self.screenshot_target, ScreenshotTarget::Folder | ScreenshotTarget::Both);
            let copy_clip = matches!(self.screenshot_target, ScreenshotTarget::Clipboard | ScreenshotTarget::Both);
            let mut saved_fname: Option<String> = None;
            let mut errs: Vec<String> = Vec::new();

            if save_file {
                let out_path = crate::capture::make_capture_path(&self.captures_dir, "shot", "png");
                match crate::capture::save_rgba_png(&out_path, rw, rh, &rgba) {
                    Ok(()) => {
                        let fname = out_path
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| out_path.display().to_string());
                        crate::logger::info(
                            "capture",
                            format!("saved screenshot {} ({rw}x{rh})", out_path.display()),
                        );
                        saved_fname = Some(fname);
                    }
                    Err(e) => {
                        crate::logger::error("capture", format!("screenshot save failed: {e}"));
                        errs.push(e);
                    }
                }
            }
            let mut copied_ok = false;
            if copy_clip {
                match crate::capture::copy_rgba_to_clipboard(rw, rh, &rgba) {
                    Ok(()) => {
                        crate::logger::info("capture", format!("copied screenshot to clipboard ({rw}x{rh})"));
                        copied_ok = true;
                    }
                    Err(e) => {
                        crate::logger::error("capture", format!("clipboard copy failed: {e}"));
                        errs.push(e);
                    }
                }
            }
            if !errs.is_empty() {
                self.capture_toast = Some((format!("Shot error: {}", errs.join("; ")), true, t + 5.0));
            } else {
                let msg = match (saved_fname, copied_ok) {
                    (Some(f), true) => format!("Saved {f} & copied"),
                    (Some(f), false) => format!("Saved {f}"),
                    (None, true) => "Copied screenshot to clipboard".to_string(),
                    (None, false) => "Screenshot captured".to_string(),
                };
                self.capture_toast = Some((msg, false, t + 4.5));
            }
        }

        if want_start_rec {
            let out_path = crate::capture::make_capture_path(&self.captures_dir, "rec", "mp4");
            match crate::capture::VideoRecorder::start(
                out_path.clone(),
                rw.max(w),
                rh.max(h),
                self.rec_fps,
                false,
            ) {
                Ok(mut rec) => {
                    if let Err(e) = rec.push_frame(rw, rh, rgba) {
                        crate::logger::error("capture", format!("first frame failed: {e}"));
                        let _ = rec.finish();
                        self.capture_toast = Some((format!("Record error: {e}"), true, t + 5.0));
                    } else {
                        crate::logger::info(
                            "capture",
                            format!("recording started -> {} ({rw}x{rh} @ {}fps)", out_path.display(), self.rec_fps),
                        );
                        self.rec_last_frame_t = t;
                        self.video_recorder = Some(rec);
                    }
                }
                Err(e) => {
                    crate::logger::error("capture", format!("recording start failed: {e}"));
                    self.capture_toast = Some((format!("Record error: {e}"), true, t + 5.0));
                }
            }
        } else if want_rec_frame {
            if let Some(rec) = &mut self.video_recorder {
                if let Err(e) = rec.push_frame(rw, rh, rgba) {
                    crate::logger::error("capture", format!("video frame write failed: {e}"));
                    if let Some(r) = self.video_recorder.take() {
                        let _ = r.finish();
                    }
                    self.capture_toast = Some((format!("Record stopped: {e}"), true, t + 6.0));
                } else {
                    self.rec_last_frame_t = t;
                }
            }
        }
    }

    fn sync_config_autosave(&mut self, now_t: f32) {
        let cur = self.capture_config();
        if cur != self.last_saved_config {
            let since = *self.config_dirty_since.get_or_insert(now_t);
            if now_t - since >= 0.40 {
                match cur.save_atomic(&self.config_path) {
                    Ok(()) => {
                        self.last_saved_config = cur;
                        self.config_dirty_since = None;
                    }
                    Err(e) => {
                        crate::logger::warn("config", format!("autosave failed: {e}"));
                        self.config_dirty_since = Some(now_t + 5.0);
                    }
                }
            }
        } else {
            self.config_dirty_since = None;
        }
    }

    fn apply_modern_theme(ctx: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();
        for cjk_path in [
            r"C:\Windows\Fonts\YuGothR.ttc",
            r"C:\Windows\Fonts\msgothic.ttc",
            r"C:\Windows\Fonts\meiryo.ttc",
            r"C:\Windows\Fonts\msyh.ttc",
        ] {
            if let Ok(bytes) = std::fs::read(cjk_path) {
                fonts.font_data.insert(
                    "cjk_fallback".to_owned(),
                    std::sync::Arc::new(egui::FontData::from_owned(bytes)),
                );
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("cjk_fallback".to_owned());
                fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default()
                    .push("cjk_fallback".to_owned());
                break;
            }
        }
        ctx.set_fonts(fonts);

        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = Color32::from_rgba_unmultiplied(18, 21, 30, 240);
        style.visuals.window_fill = Color32::from_rgba_unmultiplied(22, 25, 36, 248);
        style.visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(28, 32, 46);
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(212, 218, 232));
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(34, 39, 56);
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(225, 230, 242));
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(48, 55, 78);
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(255, 95, 158));
        style.visuals.widgets.active.bg_fill = Color32::from_rgb(255, 95, 158);
        style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(255, 95, 158, 180);
        style.visuals.selection.stroke = Stroke::new(1.2, Color32::from_rgb(255, 140, 188));
        for cr in [
            &mut style.visuals.widgets.noninteractive.corner_radius,
            &mut style.visuals.widgets.inactive.corner_radius,
            &mut style.visuals.widgets.hovered.corner_radius,
            &mut style.visuals.widgets.active.corner_radius,
        ] {
            *cr = CornerRadius::same(7);
        }
        style.spacing.item_spacing = Vec2::new(7.0, 6.0);
        style.spacing.button_padding = Vec2::new(9.0, 5.0);
        style.spacing.combo_height = 280.0;
        ctx.set_style(style);
    }

    fn collect_pngs_recursive(root: &Path, out: &mut Vec<PathBuf>) {
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.is_file()
                    && p.extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.eq_ignore_ascii_case("png"))
                        .unwrap_or(false)
                {
                    out.push(p);
                }
            }
        }
        out.sort();
    }

    fn browser_mut(&mut self, kind: CatalogKind) -> &mut BrowserState {
        match kind {
            CatalogKind::Cards => &mut self.card_browser,
            CatalogKind::Coordinates => &mut self.costume_browser,
        }
    }

    fn scan_browser(&mut self, kind: CatalogKind) {
        let db_opt = self.card_db.clone();
        let b = self.browser_mut(kind);
        b.entries.clear();
        b.thumbs.clear();
        let Some((_, dir)) = b.folders.get(b.selected_folder) else {
            b.scanning = false;
            return;
        };
        let dir = dir.clone();
        b.scan_seq = b.scan_seq.wrapping_add(1);
        let seq = b.scan_seq;
        let (tx, rx) = mpsc::channel();
        b.scan_rx = Some(rx);
        b.scanning = true;

        if let Some(db) = &db_opt {
            if let Ok(cached) = db.load_kind_cached(kind, &dir) {
                self.browser_mut(kind).entries = cached;
            }
            if let Ok(tags) = db.list_all_tags() {
                self.all_known_tags = tags;
            }
        }

        std::thread::spawn(move || {
            if let Some(db) = db_opt {
                if let Ok(entries) = db.sync_and_load_kind(kind, &dir, 5000) {
                    let tags = db.list_all_tags().unwrap_or_default();
                    let _ = tx.send((seq, entries, tags));
                    return;
                }
            }
            let mut paths = Vec::new();
            Self::collect_pngs_recursive(&dir, &mut paths);
            let mut out = Vec::with_capacity(paths.len().min(3000));
            for p in paths.into_iter().take(3000) {
                let meta = match kind {
                    CatalogKind::Cards => peek_card_meta(&p).map(|s| (s.name, s.nickname, s.traits, s.thumb_png)),
                    CatalogKind::Coordinates => {
                        peek_coordinate_meta(&p).map(|s| (s.name, String::new(), Vec::new(), s.thumb_png))
                    }
                };
                if let Some((name, nickname, traits, thumb_png)) = meta {
                    let rel_dir = p
                        .parent()
                        .and_then(|par| par.strip_prefix(&dir).ok())
                        .map(|rp| {
                            rp.components()
                                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                                .filter(|x| !x.is_empty() && x != ".")
                                .collect::<Vec<_>>()
                                .join("/")
                        })
                        .unwrap_or_default();
                    let dir_parts = rel_dir
                        .split('/')
                        .filter(|x| !x.is_empty())
                        .map(|x| x.to_string())
                        .collect();
                    out.push(CardEntry {
                        path_key: CardDatabase::normalize_path_key(&p),
                        path: p,
                        rel_dir,
                        dir_parts,
                        name,
                        alias: String::new(),
                        nickname,
                        traits,
                        user_tags: Vec::new(),
                        thumb_png,
                        hair_rgb: -1,
                        eye_rgb: -1,
                        eye_rgb_r: -1,
                        bust_size: -1.0,
                        clothes_count: -1,
                        acc_count: -1,
                    });
                }
            }
            let _ = tx.send((seq, out, Vec::new()));
        });
    }

    fn poll_one_browser_scan(
        b: &mut BrowserState,
        all_known_tags: &mut Vec<String>,
        ctx: &egui::Context,
    ) {
        let Some(rx) = &b.scan_rx else {
            return;
        };
        if let Ok((seq, entries, tags)) = rx.try_recv() {
            if seq == b.scan_seq {
                b.entries = entries;
                if !tags.is_empty() {
                    *all_known_tags = tags;
                }
                b.scanning = false;
                b.scan_rx = None;
                ctx.request_repaint();
            }
        } else if b.scanning {
            ctx.request_repaint();
        }
    }

    fn poll_browser_scans(&mut self, ctx: &egui::Context) {
        Self::poll_one_browser_scan(&mut self.card_browser, &mut self.all_known_tags, ctx);
        Self::poll_one_browser_scan(&mut self.costume_browser, &mut self.all_known_tags, ctx);
    }

    fn set_card_alias(&mut self, card_path: &Path, alias: &str) {
        let trimmed = alias.trim().to_string();
        if let Some(db) = &self.card_db {
            let _ = db.set_alias(card_path, &trimmed);
        }
        let key = CardDatabase::normalize_path_key(card_path);
        for c in self
            .card_browser
            .entries
            .iter_mut()
            .chain(self.costume_browser.entries.iter_mut())
        {
            if c.path_key == key {
                c.alias = trimmed.clone();
            }
        }
    }

    fn add_card_tag(&mut self, card_path: &Path, tag: &str) {
        let clean = tag.trim().trim_start_matches('#').trim().to_string();
        if clean.is_empty() {
            return;
        }
        if let Some(db) = &self.card_db {
            let _ = db.add_tag(card_path, &clean);
            if let Ok(tags) = db.list_all_tags() {
                self.all_known_tags = tags;
            }
        }
        let key = CardDatabase::normalize_path_key(card_path);
        for c in self
            .card_browser
            .entries
            .iter_mut()
            .chain(self.costume_browser.entries.iter_mut())
        {
            if c.path_key == key && !c.user_tags.iter().any(|t| t.eq_ignore_ascii_case(&clean)) {
                c.user_tags.push(clean.clone());
                c.user_tags.sort_by_key(|t| t.to_ascii_lowercase());
            }
        }
    }

    fn remove_card_tag(&mut self, card_path: &Path, tag: &str) {
        if let Some(db) = &self.card_db {
            let _ = db.remove_tag(card_path, tag);
            if let Ok(tags) = db.list_all_tags() {
                self.all_known_tags = tags;
            }
        }
        let key = CardDatabase::normalize_path_key(card_path);
        for c in self
            .card_browser
            .entries
            .iter_mut()
            .chain(self.costume_browser.entries.iter_mut())
        {
            if c.path_key == key {
                c.user_tags.retain(|t| !t.eq_ignore_ascii_case(tag));
            }
        }
    }

    fn clear_card_tags(&mut self, card_path: &Path) {
        if let Some(db) = &self.card_db {
            let _ = db.clear_tags(card_path);
            if let Ok(tags) = db.list_all_tags() {
                self.all_known_tags = tags;
            }
        }
        let key = CardDatabase::normalize_path_key(card_path);
        for c in self
            .card_browser
            .entries
            .iter_mut()
            .chain(self.costume_browser.entries.iter_mut())
        {
            if c.path_key == key {
                c.user_tags.clear();
            }
        }
    }

    fn load_card_from_path(&mut self, path: &Path) {
        match load_card(path) {
            Ok(mut c) => {
                if self.reset_outfit_on_card_switch {
                    self.coord_idx = 0;
                } else {
                    self.coord_idx = self.coord_idx.min(c.coordinates.len().saturating_sub(1));
                }
                self.shoes_type = c.status.shoes_type;
                self.eyebrow_ptn = c.status.eyebrow_ptn;
                self.eyes_ptn = c.status.eyes_ptn;
                self.eye_open = c.status.eyes_open_max.clamp(0.0, 1.0);
                self.auto_blink = c.status.eyes_blink;
                self.mouth_ptn = c.status.mouth_ptn;
                self.mouth_open = c.status.mouth_open_max;
                self.me_tex_paths = c.ensure_me_textures_cached(&self.cache_dir);
                self.pushup_ui_is_top = c.pushup.top.get(&self.coord_idx).map(|x| x.enabled).unwrap_or(false)
                    && !c.pushup.bra.get(&self.coord_idx).map(|x| x.enabled).unwrap_or(false);
                self.card = c;
                self.active_costume_path = None;
                self.trigger_backend_extract();
            }
            Err(e) => {
                crate::logger::error("card", format!("load failed {}: {e}", path.display()));
                self.backend_status = format!("Card Error: {e}");
            }
        }
    }

    fn open_advanced_costume_modal(&mut self, path: &Path) {
        match load_coordinate(path) {
            Ok(coord) => {
                let selection = CostumeApplySelection::all_for(&coord.coordinate);
                self.advanced_costume_modal = Some(AdvancedCostumeModal {
                    coord,
                    coord_path: path.to_path_buf(),
                    selection,
                });
            }
            Err(e) => {
                crate::logger::error("coord", format!("load failed {}: {e}", path.display()));
                self.backend_status = format!("Costume Error: {e}");
            }
        }
    }

    fn apply_costume_from_path(&mut self, path: &Path, selection: Option<&CostumeApplySelection>) {
        match load_coordinate(path) {
            Ok(coord) => self.apply_loaded_costume(&coord, selection),
            Err(e) => {
                crate::logger::error("coord", format!("load failed {}: {e}", path.display()));
                self.backend_status = format!("Costume Error: {e}");
            }
        }
    }

    fn apply_loaded_costume(
        &mut self,
        coord: &KoikatsuCoordinate,
        selection: Option<&CostumeApplySelection>,
    ) {
        let cidx = self.coord_idx;
        self.card.apply_coordinate(cidx, coord, selection);
        if let Some(sel) = selection {
            for (slot, &apply) in sel.apply_clothes.iter().enumerate() {
                if apply {
                    self.clothes_state[slot] = 0;
                }
            }
        } else {
            self.clothes_state = [0; 9];
        }
        self.me_tex_paths = self.card.ensure_me_textures_cached(&self.cache_dir);
        self.pushup_ui_is_top = self
            .card
            .pushup
            .top
            .get(&cidx)
            .map(|x| x.enabled)
            .unwrap_or(false)
            && !self
                .card
                .pushup
                .bra
                .get(&cidx)
                .map(|x| x.enabled)
                .unwrap_or(false);
        self.active_costume_path = Some(coord.file_path.clone());
        self.db_solver.reset();
        self.trigger_backend_extract();
    }

    fn trigger_backend_extract(&mut self) {
        if !self.abdata_dir.exists() {
            self.is_loading_assets = false;
            self.loaded_card = self.card.clone();
            self.loaded_coord_idx = self.coord_idx;
            self.loaded_me_tex_paths = self.me_tex_paths.clone();
            self.backend_status = "Procedural (no abdata)".into();
            self.mesh_dirty = true;
            return;
        }
        self.request_seq += 1;
        self.is_loading_assets = true;
        self.backend_status = "Loading Koikatsu assets...".into();
        let mut req = build_request(&self.card, self.coord_idx, self.request_seq);
        if let Some(ov) = &self.uncensor_override {
            req.uncensor_body = Some(ov.clone());
        }
        self.backend.send(req);
    }

    fn poll_backend(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.backend.res_rx.try_recv() {
            match m {
                BackendMsg::Ready(resp) => {
                    if resp.seq != 0 && resp.seq != self.request_seq {
                        continue;
                    }
                    self.is_loading_assets = false;
                    match RigAssets::load_from_response_cached(
                        &resp,
                        &mut self.base_rig_cache,
                        &mut self.part_cache,
                    ) {
                        Ok(assets) => {
                            self.loaded_card = self.card.clone();
                            self.loaded_coord_idx = self.coord_idx;
                            self.loaded_me_tex_paths = self.me_tex_paths.clone();
                            self.db_solver.reset();
                            let prev_ratio = self.char_height_ratio.max(0.1);
                            let (head_y, height_ratio) = assets.estimate_character_metrics(&self.loaded_card, self.loaded_coord_idx);
                            self.char_head_y = head_y;
                            self.char_height_ratio = height_ratio;
                            if let Some(p_idx) = self.active_cam_preset {
                                let p = &self.camera_presets[p_idx];
                                self.camera.target = Vec3::new(p.target.x, p.target.y * height_ratio, p.target.z * height_ratio);
                                self.camera.distance = (p.distance * height_ratio).clamp(0.06, 8.0);
                            } else if (height_ratio / prev_ratio - 1.0).abs() > 0.12 {
                                let ratio = height_ratio / prev_ratio;
                                self.camera.target.y *= ratio;
                                self.camera.distance = (self.camera.distance * ratio).clamp(0.06, 8.0);
                            }
                            self.rig = Some(assets);
                            if !resp.uncensors.is_empty() {
                                self.available_uncensors = resp.uncensors;
                            }
                            self.pending_audit_warnings = Some(resp.warnings);
                            self.backend_status = "Koikatsu abdata".into();
                            self.mesh_dirty = true;
                            ctx.request_repaint();
                        }
                        Err(e) => {
                            crate::logger::error(
                                "rig",
                                format!("load_from_response failed for \"{}\": {e}", self.card.parameter.full_name()),
                            );
                            self.loaded_card = self.card.clone();
                            self.loaded_coord_idx = self.coord_idx;
                            self.loaded_me_tex_paths = self.me_tex_paths.clone();
                            self.backend_status = format!("Asset load err: {e}");
                            self.mesh_dirty = true;
                        }
                    }
                }
                BackendMsg::TextureReady { seq: _, key, path } => {
                    if key.starts_with("picker_thumb:") {
                        self.item_picker.on_thumb_ready(ctx, key, path);
                        ctx.request_repaint();
                    } else if let Some(rig) = &mut self.rig {
                        if let Some(p) = path {
                            rig.face_textures.insert(key, p);
                        } else {
                            rig.face_textures.remove(&key);
                        }
                        self.mesh_dirty = true;
                        ctx.request_repaint();
                    }
                }
                BackendMsg::AnimationsListed {
                    seq: _,
                    animations,
                    studio_bones,
                    poses,
                } => {
                    let mut cats: BTreeSet<String> = BTreeSet::new();
                    for a in &animations {
                        if !a.category.is_empty() {
                            cats.insert(a.category.clone());
                        }
                    }
                    let mut cat_list = vec!["All".to_string()];
                    cat_list.extend(cats);
                    self.anim_categories = cat_list;
                    if self.anim_cat_idx >= self.anim_categories.len() {
                        self.anim_cat_idx = 0;
                    }
                    self.anim_catalog = animations;
                    self.studio_bones = Arc::new(studio_bones);
                    self.studio_pose_files = poses;
                    self.anim_loading_status = format!(
                        "{} clips, {} .dat poses",
                        self.anim_catalog.len(),
                        self.studio_pose_files.len()
                    );
                    ctx.request_repaint();
                }
                BackendMsg::AnimationExtracted {
                    seq: _,
                    bundle,
                    clip,
                    path,
                    error,
                } => {
                    if let Some(p) = path {
                        match LoadedAnimation::load_json(Path::new(&p)) {
                            Ok(loaded) => {
                                let dur = loaded.duration.max(0.0);
                                let matched = loaded.matched_binding_paths;
                                let total = loaded.total_binding_paths;
                                let disp_name = self
                                    .anim_catalog
                                    .iter()
                                    .find(|e| e.bundle == bundle && e.clip == clip)
                                    .map(|e| e.name.clone())
                                    .unwrap_or_else(|| loaded.name.clone());
                                self.active_anim = Some(Arc::new(loaded));
                                self.active_anim_key = Some((bundle.clone(), clip.clone()));
                                if let Some(((pb, pc), norm)) = self.pending_anim_seek_norm.take() {
                                    if pb == bundle && pc == clip {
                                        self.anim_time = if dur > 1e-4 { norm.fract().abs() * dur } else { 0.0 };
                                        self.anim_playing = false;
                                    } else {
                                        self.anim_time = 0.0;
                                        self.anim_playing = true;
                                    }
                                } else {
                                    self.anim_time = 0.0;
                                    self.anim_playing = true;
                                }
                                self.anim_loading_status = format!("{disp_name} ({matched}/{total} bones)");
                                self.mesh_dirty = true;
                                ctx.request_repaint();
                            }
                            Err(e) => {
                                crate::logger::error("anim", format!("load clip json failed ({p}): {e}"));
                                self.anim_loading_status = format!("Clip err: {e}");
                            }
                        }
                    } else {
                        let msg = error.unwrap_or_else(|| "extract failed".to_string());
                        crate::logger::error("anim", format!("extract animation {bundle}/{clip} failed: {msg}"));
                        self.anim_loading_status = format!("Clip err: {msg}");
                    }
                }
                BackendMsg::Error(e) => {
                    crate::logger::error(
                        "backend",
                        format!("extract error for \"{}\": {e}", self.card.parameter.full_name()),
                    );
                    self.is_loading_assets = false;
                    self.loaded_card = self.card.clone();
                    self.loaded_coord_idx = self.coord_idx;
                    self.loaded_me_tex_paths = self.me_tex_paths.clone();
                    self.backend_status = format!("Fallback ({e})");
                    self.mesh_dirty = true;
                }
            }
        }
    }

    fn compute_pose_params(&self, t: f32) -> PoseParams {
        let mut eye_open = self.eye_open;
        if self.auto_blink {
            let phase = t % 3.8;
            if phase > 3.62 {
                let blink = ((phase - 3.62) / 0.09).min(1.0);
                let b = if phase < 3.71 { 1.0 - blink } else { ((phase - 3.71) / 0.09).min(1.0) };
                eye_open *= b;
            }
        }

        let head_ref = Vec3::new(0.0, self.char_head_y, 0.0);
        let to_cam = (self.camera.eye_pos() - head_ref).normalize_or_zero();
        let raw_yaw_deg = to_cam.x.atan2(to_cam.z).to_degrees();
        let raw_pitch_deg = -to_cam.y.clamp(-0.98, 0.98).asin().to_degrees();
        let yaw_scale = if raw_yaw_deg.abs() > 105.0 {
            ((180.0 - raw_yaw_deg.abs()) / 75.0).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let cam_yaw = (raw_yaw_deg * yaw_scale).clamp(-42.0, 42.0);
        let cam_pitch = raw_pitch_deg.clamp(-24.0, 24.0);

        let (head_yaw, head_pitch) = match self.head_dir_mode {
            1 => (cam_yaw * 0.72, cam_pitch * 0.65),
            2 => (-24.0, 0.0),
            3 => (24.0, 0.0),
            _ => (0.0, 0.0),
        };

        let (eye_look_yaw, eye_look_pitch) = match self.gaze_mode {
            0 => (
                (cam_yaw - head_yaw).clamp(-7.5, 7.5),
                (cam_pitch - head_pitch).clamp(-5.5, 5.5),
            ),
            2 => (-7.5, 0.0),
            3 => (7.5, 0.0),
            _ => (0.0, 0.0),
        };

        PoseParams {
            pose_idx: self.pose_idx,
            animate: self.animate_pose,
            enable_breast_physics: self.enable_breast_physics,
            enable_hair_physics: self.enable_hair_physics,
            enable_part_anim: self.enable_part_anim,
            config_brow_through_hair: self.config_brow_through_hair,
            config_eyes_through_hair: self.config_eyes_through_hair,
            time: t,
            head_yaw,
            head_pitch,
            eye_look_yaw,
            eye_look_pitch,
            eye_open,
            mouth_open: self.mouth_open,
            eyebrow_ptn: self.eyebrow_ptn,
            eyes_ptn: self.eyes_ptn,
            mouth_ptn: self.mouth_ptn,
            custom_anim: self.active_anim.clone(),
            custom_anim_time: self.anim_time,
            custom_anim_loop: self.anim_loop,
            studio_pose: self.active_studio_pose.clone(),
            studio_bones: if self.studio_bones.is_empty() {
                None
            } else {
                Some(self.studio_bones.clone())
            },
        }
    }

    fn request_anim_entry(&mut self, bundle: &str, clip: &str, seek_norm: Option<f32>) {
        if let (Some(anim), Some((ab, ac))) = (&self.active_anim, &self.active_anim_key) {
            if ab == bundle && ac == clip {
                if let Some(norm) = seek_norm {
                    self.anim_time = if anim.duration > 1e-4 {
                        norm.fract().abs() * anim.duration
                    } else {
                        0.0
                    };
                    self.anim_playing = false;
                } else {
                    self.anim_time = 0.0;
                    self.anim_playing = true;
                }
                self.mesh_dirty = true;
                return;
            }
        }
        self.pending_anim_seek_norm = seek_norm.map(|n| ((bundle.to_string(), clip.to_string()), n));
        self.anim_loading_status = format!("Loading {clip}...");
        self.request_seq += 1;
        self.backend.send_extract_animation(self.request_seq, bundle, clip);
    }

    fn apply_studio_pose_from_path(&mut self, path: &Path) {
        match load_studio_pose(path) {
            Ok(pose) => {
                let norm = pose.normalized_time.fract().abs();
                let base_match = self
                    .anim_catalog
                    .iter()
                    .find(|e| {
                        pose.group >= 0
                            && e.group == pose.group
                            && e.cat_id == pose.category
                            && e.no == pose.no
                    })
                    .map(|e| (e.bundle.clone(), e.clip.clone()));
                let p_str = path.to_string_lossy().into_owned();
                let disp_pose_name = self
                    .studio_pose_files
                    .iter()
                    .find(|pe| pe.path == p_str)
                    .map(|pe| pe.name.as_str())
                    .unwrap_or(&pose.name);
                self.anim_loading_status = format!(
                    "Pose: {} (FK={} IK={})",
                    disp_pose_name, pose.fk_entries.len(), pose.ik_entries.len()
                );
                self.active_studio_pose = Some(Arc::new(pose));
                self.active_pose_path = Some(p_str);
                self.anim_playing = false;
                if let Some((bundle, clip)) = base_match {
                    self.request_anim_entry(&bundle, &clip, Some(norm));
                } else {
                    self.active_anim = None;
                    self.active_anim_key = None;
                    self.pending_anim_seek_norm = None;
                }
                self.mesh_dirty = true;
            }
            Err(e) => {
                crate::logger::error("pose", format!("load_studio_pose failed ({}): {e}", path.display()));
                self.anim_loading_status = format!("Pose err: {e}");
            }
        }
    }

    fn rebuild_scene_meshes(&mut self, t: f32) {
        let dt = (t - self.last_frame_t).clamp(0.001, 0.0333);
        self.last_frame_t = t;
        let pose = self.compute_pose_params(t);
        let mut submeshes = if let Some(rig) = &self.rig {
            let sm = rig.build_render_meshes_with_solver(
                &self.loaded_card,
                self.loaded_coord_idx,
                &self.clothes_state,
                self.body_visible,
                self.shoes_type,
                self.show_acc_main,
                self.show_acc_sub,
                &pose,
                &self.loaded_me_tex_paths,
                dt,
                &mut self.db_solver,
            );
            if let Some(warns) = self.pending_audit_warnings.take() {
                rig.audit_loaded_character(&self.loaded_card, self.loaded_coord_idx, &warns, &sm);
            }
            sm
        } else {
            build_procedural_character(
                &self.card,
                self.coord_idx,
                &self.clothes_state,
                self.body_visible,
                self.pose_idx,
                pose.eye_open,
                pose.mouth_open,
            )
        };
        submeshes.push(build_floor_disc());
        self.renderer.set_meshes(&submeshes);
        self.mesh_dirty = false;
    }

    fn draw_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar")
            .exact_height(46.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(16, 19, 28))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(38, 44, 62)))
                    .inner_margin(egui::Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    // Brand
                    ui.add(feather_icon(
                        egui::include_image!("../assets/icons/feather/feather.svg"),
                        17.0,
                        Color32::from_rgb(255, 110, 170),
                    ));
                    ui.label(
                        RichText::new("koiRUSTsu")
                            .strong()
                            .size(16.0)
                            .color(Color32::from_rgb(255, 110, 170)),
                    );
                    ui.separator();

                    // Category Tabs with Feather Icons
                    let tabs = [
                        (NavTab::Cards, "Cards", egui::include_image!("../assets/icons/feather/grid.svg")),
                        (NavTab::Costumes, "Costumes", egui::include_image!("../assets/icons/feather/image.svg")),
                        (NavTab::Face, "Face", egui::include_image!("../assets/icons/feather/smile.svg")),
                        (NavTab::Body, "Body", egui::include_image!("../assets/icons/feather/user.svg")),
                        (NavTab::Hair, "Hair", egui::include_image!("../assets/icons/feather/scissors.svg")),
                        (NavTab::Outfit, "Outfit", egui::include_image!("../assets/icons/feather/layers.svg")),
                        (NavTab::Info, "Info", egui::include_image!("../assets/icons/feather/info.svg")),
                        (NavTab::Settings, "Settings", egui::include_image!("../assets/icons/feather/settings.svg")),
                    ];
                    for (tab, label, icon_src) in tabs {
                        let active = self.active_tab == tab && self.left_panel_open;
                        let fg = if active { Color32::WHITE } else { Color32::from_rgb(185, 194, 214) };
                        let btn = egui::Button::image_and_text(
                            feather_icon(icon_src, 14.0, fg),
                            RichText::new(label).size(12.5).color(fg),
                        )
                        .fill(if active {
                            Color32::from_rgb(220, 72, 136)
                        } else {
                            Color32::from_rgb(28, 33, 48)
                        });
                        if ui.add(btn).clicked() {
                            if active {
                                self.left_panel_open = false;
                            } else {
                                self.active_tab = tab;
                                self.left_panel_open = true;
                            }
                        }
                    }

                    ui.separator();

                    // Uniform Type dropdown (matching Koikatsu screenshot!)
                    ui.label(RichText::new("Uniform:").size(12.5).color(Color32::from_rgb(165, 175, 198)));
                    let current_name = COORDINATE_NAMES
                        .get(self.coord_idx)
                        .copied()
                        .unwrap_or("In School");
                    let prev_coord = self.coord_idx;
                    egui::ComboBox::from_id_salt("uniform_combo")
                        .selected_text(current_name)
                        .width(126.0)
                        .show_ui(ui, |ui| {
                            for (idx, name) in COORDINATE_NAMES.iter().enumerate() {
                                if idx < self.card.coordinates.len().max(1) {
                                    ui.selectable_value(&mut self.coord_idx, idx, *name);
                                }
                            }
                        });
                    if self.coord_idx != prev_coord {
                        self.db_solver.reset();
                        self.trigger_backend_extract();
                    }

                    if ui
                        .small_button("Copy Clothes")
                        .on_hover_text("Copy selected clothes & Part A/B/C between uniforms")
                        .clicked()
                    {
                        self.open_copy_clothes_modal();
                    }
                    if ui
                        .small_button("Copy Acc")
                        .on_hover_text("Copy selected accessory slots between uniforms")
                        .clicked()
                    {
                        self.open_copy_accessories_modal();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let r_icon = if self.right_panel_open {
                            egui::include_image!("../assets/icons/feather/chevron-right.svg")
                        } else {
                            egui::include_image!("../assets/icons/feather/chevron-left.svg")
                        };
                        if ui
                            .add(egui::Button::image_and_text(
                                feather_icon(r_icon, 14.0, Color32::from_rgb(200, 210, 230)),
                                RichText::new("Controls").size(12.5),
                            ))
                            .clicked()
                        {
                            self.right_panel_open = !self.right_panel_open;
                        }
                        if ui
                            .add(egui::Button::image_and_text(
                                feather_icon(
                                    egui::include_image!("../assets/icons/feather/folder.svg"),
                                    14.0,
                                    Color32::from_rgb(200, 210, 230),
                                ),
                                RichText::new("Open Card").size(12.5),
                            ))
                            .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("Koikatsu Card", &["png"])
                                .pick_file()
                            {
                                self.load_card_from_path(&p);
                            }
                        }
                        let (warn_n, err_n) = crate::logger::counts();
                        let console_label = if err_n > 0 || warn_n > 0 {
                            format!("~ {warn_n}W {err_n}E")
                        } else {
                            "~ Log".to_string()
                        };
                        let console_bg = if self.console_open {
                            Color32::from_rgb(66, 78, 108)
                        } else if err_n > 0 {
                            Color32::from_rgb(130, 42, 52)
                        } else if warn_n > 0 {
                            Color32::from_rgb(122, 88, 32)
                        } else {
                            Color32::from_rgb(28, 33, 48)
                        };
                        if ui
                            .add(egui::Button::new(RichText::new(console_label).size(11.5).color(Color32::WHITE)).fill(console_bg))
                            .on_hover_text("Toggle Console (~)")
                            .clicked()
                        {
                            self.console_open = !self.console_open;
                        }
                        let pill_col = if self.rig.is_some() {
                            Color32::from_rgb(56, 189, 148)
                        } else {
                            Color32::from_rgb(130, 150, 185)
                        };
                        let avail_w = ui.available_width();
                        if avail_w > 32.0 {
                            let status_text = format!(
                                "{}  •  {}",
                                self.card.parameter.full_name(),
                                self.backend_status
                            );
                            ui.allocate_ui_with_layout(
                                egui::vec2(avail_w, ui.available_height()),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&status_text)
                                                .size(12.0)
                                                .color(pill_col),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&status_text);
                                },
                            );
                        }
                    });
                });
            });
    }

    fn draw_left_panel(&mut self, ctx: &egui::Context) {
        if !self.left_panel_open {
            return;
        }
        egui::SidePanel::left("left_drawer")
            .resizable(true)
            .default_width(365.0)
            .min_width(280.0)
            .max_width(860.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(18, 21, 31, 242))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(38, 44, 62)))
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| match self.active_tab {
                NavTab::Cards => self.draw_browser_tab(CatalogKind::Cards, ctx, ui),
                NavTab::Costumes => self.draw_browser_tab(CatalogKind::Coordinates, ctx, ui),
                NavTab::Face => self.draw_face_tab(ui),
                NavTab::Body => self.draw_body_tab(ui),
                NavTab::Hair => self.draw_hair_tab(ui),
                NavTab::Outfit => self.draw_outfit_tab(ui),
                NavTab::Info => self.draw_info_tab(ui),
                NavTab::Settings => self.draw_settings_tab(ui),
            });
    }

    fn draw_browser_tab(&mut self, kind: CatalogKind, ctx: &egui::Context, ui: &mut egui::Ui) {
        let (title, noun, icon_src) = match kind {
            CatalogKind::Cards => (
                "Character Cards",
                "cards",
                egui::include_image!("../assets/icons/feather/grid.svg"),
            ),
            CatalogKind::Coordinates => (
                "Costumes",
                "costumes",
                egui::include_image!("../assets/icons/feather/image.svg"),
            ),
        };

        let mut need_scan = false;
        {
            let b = self.browser_mut(kind);
            ui.horizontal(|ui| {
                ui.add(feather_icon(
                    icon_src,
                    15.0,
                    Color32::from_rgb(255, 110, 170),
                ));
                ui.label(RichText::new(title).strong().size(14.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::image_and_text(
                            feather_icon(
                                egui::include_image!("../assets/icons/feather/folder.svg"),
                                13.0,
                                Color32::from_rgb(200, 210, 230),
                            ),
                            RichText::new("Folder").size(12.0),
                        ))
                        .clicked()
                    {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            let label = dir
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "Custom".into());
                            b.folders.push((label, dir));
                            b.selected_folder = b.folders.len() - 1;
                            b.current_subpath.clear();
                            b.folder_filters.clear();
                            need_scan = true;
                        }
                    }
                    if ui
                        .add(egui::Button::image_and_text(
                            feather_icon(
                                egui::include_image!("../assets/icons/feather/refresh-cw.svg"),
                                13.0,
                                Color32::from_rgb(200, 210, 230),
                            ),
                            RichText::new("Refresh").size(12.0),
                        ))
                        .clicked()
                    {
                        need_scan = true;
                    }
                });
            });

            if b.folders.is_empty() {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!("No {noun} folder found. Click \"Folder\" above to pick one."))
                        .size(12.0)
                        .color(Color32::from_rgb(160, 170, 195)),
                );
                return;
            }

            // Root Folder chips
            ui.horizontal_wrapped(|ui| {
                let mut switch_to = None;
                for (idx, (label, _)) in b.folders.iter().enumerate() {
                    let sel = idx == b.selected_folder;
                    if ui.selectable_label(sel, label).clicked() {
                        switch_to = Some(idx);
                    }
                }
                if let Some(idx) = switch_to {
                    b.selected_folder = idx;
                    b.current_subpath.clear();
                    b.folder_filters.clear();
                    need_scan = true;
                }
            });
        }
        if need_scan {
            self.scan_browser(kind);
        }

        let active_path_snap = match kind {
            CatalogKind::Cards => self.card.file_path.clone(),
            CatalogKind::Coordinates => self.active_costume_path.clone().unwrap_or_default(),
        };
        let advanced_costumes_on = self.advanced_costumes;
        let advanced_filters_on = self.advanced_filters;
        let known_tags_snap = self.all_known_tags.clone();
        let card_db_snap = self.card_db.clone();

        enum PendingAction {
            Primary(PathBuf),
            ApplyFullCostume(PathBuf),
            ApplyAdvancedCostume(PathBuf),
            EnterFolder(String),
            FilterFolder(String, FilterState),
            OpenTagEditor(PathBuf, String, String, String),
            AddTag(PathBuf, String),
            RemoveTag(PathBuf, String),
            ClearTags(PathBuf),
            ClearAlias(PathBuf),
            RevealInExplorer(PathBuf),
        }

        let mut action: Option<PendingAction> = None;
        let mut quick_tag_buf = std::mem::take(&mut self.quick_tag_input);

        {
            let b = match kind {
                CatalogKind::Cards => &mut self.card_browser,
                CatalogKind::Coordinates => &mut self.costume_browser,
            };

            // Search box + Filters toggle
            let adv_active_count = if advanced_filters_on && kind == CatalogKind::Cards {
                b.adv_filter.active_count()
            } else {
                0
            };
            let active_pill_count = b.tag_filters.len() + b.folder_filters.len() + adv_active_count;
            ui.horizontal(|ui| {
                ui.add(feather_icon(
                    egui::include_image!("../assets/icons/feather/search.svg"),
                    14.0,
                    Color32::from_rgb(150, 160, 185),
                ));
                let filter_btn_lbl = if active_pill_count > 0 {
                    format!("Filters ({active_pill_count})")
                } else {
                    "Filters".to_string()
                };
                let reserve_w = if active_pill_count > 0 { 154.0 } else { 132.0 };
                ui.add(
                    egui::TextEdit::singleline(&mut b.search)
                        .hint_text("Search / #tag -#no folder:dir...")
                        .desired_width((ui.available_width() - reserve_w).max(60.0)),
                );
                let fbtn = egui::Button::new(
                    RichText::new(filter_btn_lbl).size(11.5).color(
                        if b.show_filters || active_pill_count > 0 {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(195, 205, 225)
                        },
                    ),
                )
                .fill(if active_pill_count > 0 {
                    Color32::from_rgb(200, 68, 128)
                } else if b.show_filters {
                    Color32::from_rgb(52, 62, 88)
                } else {
                    Color32::from_rgb(32, 37, 52)
                });
                if ui.add(fbtn).clicked() {
                    b.show_filters = !b.show_filters;
                }
                if ui
                    .add(egui::Button::image(feather_icon(
                        egui::include_image!("../assets/icons/feather/x.svg"),
                        13.0,
                        Color32::from_rgb(185, 195, 215),
                    )))
                    .on_hover_text("Clear search & filters")
                    .clicked()
                {
                    b.search.clear();
                    b.tag_filters.clear();
                    b.folder_filters.clear();
                    b.adv_filter.clear();
                }
            });

            // Collapsible Tag & Folder Filter Panel
            if b.show_filters {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(24, 28, 40))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(48, 56, 78)))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(egui::Margin::same(7))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut b.filter_show_folders, "Show Subfolders");
                            ui.checkbox(&mut b.filter_show_nested, "Nested Items");
                            if !b.tag_filters.is_empty()
                                || !b.folder_filters.is_empty()
                                || !b.search.is_empty()
                                || !b.adv_filter.is_empty()
                            {
                                if ui.small_button("Reset Filters").clicked() {
                                    b.search.clear();
                                    b.tag_filters.clear();
                                    b.folder_filters.clear();
                                    b.adv_filter.clear();
                                }
                            }
                        });
                        ui.label(
                            RichText::new("Click chip: Include (+) -> Exclude (-) -> Clear | Right-click: Exclude")
                                .size(10.5)
                                .color(Color32::from_rgb(140, 150, 175)),
                        );

                        let mut tag_names: BTreeSet<String> = BTreeSet::new();
                        for t in &known_tags_snap {
                            tag_names.insert(t.clone());
                        }
                        for t in b.tag_filters.keys() {
                            tag_names.insert(t.clone());
                        }
                        let kind_salt = match kind {
                            CatalogKind::Cards => "cards",
                            CatalogKind::Coordinates => "coords",
                        };
                        if !tag_names.is_empty() {
                            let tag_hdr = format!("Tags ({})", tag_names.len());
                            egui::CollapsingHeader::new(
                                RichText::new(tag_hdr).size(11.0).strong().color(Color32::from_rgb(185, 195, 220)),
                            )
                            .id_salt((kind_salt, "filter_tags_sec"))
                            .default_open(true)
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    for t in tag_names {
                                        Self::filter_chip(ui, "#", &t, &mut b.tag_filters);
                                    }
                                });
                            });
                        }

                        let mut folder_names: BTreeSet<String> = BTreeSet::new();
                        for c in &b.entries {
                            for seg in &c.dir_parts {
                                folder_names.insert(seg.clone());
                            }
                        }
                        for f in b.folder_filters.keys() {
                            folder_names.insert(f.clone());
                        }
                        if !folder_names.is_empty() {
                            let fld_hdr = format!("Folders ({})", folder_names.len());
                            egui::CollapsingHeader::new(
                                RichText::new(fld_hdr).size(11.0).strong().color(Color32::from_rgb(185, 195, 220)),
                            )
                            .id_salt((kind_salt, "filter_folders_sec"))
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    for f in folder_names {
                                        Self::filter_chip(ui, "", &f, &mut b.folder_filters);
                                    }
                                });
                            });
                        }

                        if advanced_filters_on && kind == CatalogKind::Cards {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Advanced Filters (Approximate)")
                                        .size(11.0)
                                        .strong()
                                        .color(Color32::from_rgb(255, 130, 185)),
                                );
                                ui.checkbox(
                                    &mut b.show_card_meta_badges,
                                    RichText::new("Show on cards").size(10.5),
                                )
                                .on_hover_text("Show hair/eye color squares, bust size, and clothes/accessories counts on card previews");
                            });
                            let draw_color_row = |ui: &mut egui::Ui, label: &str, target: &mut Option<String>, include_custom: bool| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(label).size(11.0).color(Color32::from_rgb(175, 185, 210)));
                                    if ui.selectable_label(target.is_none(), RichText::new("Any").size(10.5)).clicked() {
                                        *target = None;
                                    }
                                    let extra_slice = if include_custom { &[HAIR_CUSTOM_BUCKET][..] } else { &[][..] };
                                    for &(key, name, [r, g, b_c]) in COLOR_BUCKETS.iter().chain(extra_slice.iter()) {
                                        let sel = target.as_deref() == Some(key);
                                        let bg = Color32::from_rgb(r, g, b_c);
                                        let fg = if (r as u16 * 3 + g as u16 * 6 + b_c as u16) > 1400 {
                                            Color32::from_rgb(20, 22, 30)
                                        } else {
                                            Color32::WHITE
                                        };
                                        let btn = egui::Button::new(RichText::new(name).size(10.0).color(fg))
                                            .fill(bg)
                                            .stroke(if sel {
                                                Stroke::new(2.0, Color32::WHITE)
                                            } else {
                                                Stroke::new(0.5, Color32::from_rgb(60, 68, 90))
                                            })
                                            .corner_radius(CornerRadius::same(4));
                                        let resp = ui.add(btn);
                                        let resp = if key == "custom" {
                                            resp.on_hover_text("Hidden base hair or custom accessory-built hair")
                                        } else {
                                            resp
                                        };
                                        if resp.clicked() {
                                            *target = if sel { None } else { Some(key.to_string()) };
                                        }
                                    }
                                });
                            };
                            draw_color_row(ui, "Hair:", &mut b.adv_filter.hair_color, true);
                            draw_color_row(ui, "Eyes:", &mut b.adv_filter.eye_color, false);

                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Bust:").size(11.0).color(Color32::from_rgb(175, 185, 210)));
                                if ui.selectable_label(b.adv_filter.bust_bucket.is_none(), RichText::new("Any").size(10.5)).clicked() {
                                    b.adv_filter.bust_bucket = None;
                                }
                                for (idx, bname) in BUST_BUCKET_NAMES.iter().enumerate() {
                                    let bi = idx as u8;
                                    let sel = b.adv_filter.bust_bucket == Some(bi);
                                    if ui.selectable_label(sel, RichText::new(*bname).size(10.5)).clicked() {
                                        b.adv_filter.bust_bucket = if sel { None } else { Some(bi) };
                                    }
                                }
                            });

                            let draw_slider_row = |ui: &mut egui::Ui, label: &str, mode: &mut CountFilterMode, val: &mut i32, hi: i32| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(label).size(11.0).color(Color32::from_rgb(175, 185, 210)));
                                    if ui.selectable_label(*mode == CountFilterMode::Min, RichText::new("Min").size(10.5)).clicked() {
                                        *mode = if *mode == CountFilterMode::Min { CountFilterMode::Any } else { CountFilterMode::Min };
                                    }
                                    let slider_resp = ui.add(egui::Slider::new(val, 0..=hi));
                                    if slider_resp.changed() && *mode == CountFilterMode::Any {
                                        *mode = CountFilterMode::Min;
                                    }
                                    if ui.selectable_label(*mode == CountFilterMode::Max, RichText::new("Max").size(10.5)).clicked() {
                                        *mode = if *mode == CountFilterMode::Max { CountFilterMode::Any } else { CountFilterMode::Max };
                                    }
                                    if *mode != CountFilterMode::Any && ui.small_button("×").on_hover_text("Clear").clicked() {
                                        *mode = CountFilterMode::Any;
                                    }
                                });
                            };
                            draw_slider_row(ui, "Clothes:", &mut b.adv_filter.clothes_mode, &mut b.adv_filter.clothes_val, 9);
                            draw_slider_row(ui, "Acc:", &mut b.adv_filter.acc_mode, &mut b.adv_filter.acc_val, 100);
                        }
                    });
            }

            // Subfolder breadcrumbs when inside a nested directory
            let root_label = b
                .folders
                .get(b.selected_folder)
                .map(|(n, _)| n.clone())
                .unwrap_or_else(|| "Root".to_string());
            if !b.current_subpath.is_empty() {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Up").clicked() {
                        if let Some(pos) = b.current_subpath.rfind('/') {
                            b.current_subpath.truncate(pos);
                        } else {
                            b.current_subpath.clear();
                        }
                    }
                    if ui.selectable_label(false, &root_label).clicked() {
                        b.current_subpath.clear();
                    }
                    let segs: Vec<String> = b
                        .current_subpath
                        .split('/')
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .collect();
                    let mut acc = String::new();
                    for (i, seg) in segs.iter().enumerate() {
                        ui.label(RichText::new("/").color(Color32::from_rgb(120, 130, 155)));
                        if !acc.is_empty() {
                            acc.push('/');
                        }
                        acc.push_str(seg);
                        let is_last = i + 1 == segs.len();
                        if ui.selectable_label(is_last, seg).clicked() && !is_last {
                            b.current_subpath = acc.clone();
                        }
                    }
                });
            }

            ui.add_space(3.0);

            let mut filter = CardFilterSpec::from_query_and_pills(&b.search, &b.tag_filters, &b.folder_filters);
            if advanced_filters_on && kind == CatalogKind::Cards {
                filter.advanced = b.adv_filter.clone();
            }
            let has_filter = !filter.is_empty();
            let root_dir = b
                .folders
                .get(b.selected_folder)
                .map(|(_, p)| p.clone())
                .unwrap_or_default();

            let direct_folders: Vec<FolderTile> = if !has_filter && b.filter_show_folders && root_dir.exists() {
                list_direct_subfolders(&root_dir, &b.current_subpath, &b.entries, &filter.exclude_folders)
            } else {
                Vec::new()
            };

            let sub_prefix = if b.current_subpath.is_empty() {
                String::new()
            } else {
                format!("{}/", b.current_subpath)
            };
            let mut filtered_items: Vec<usize> = Vec::new();
            for (i, c) in b.entries.iter().enumerate() {
                let in_scope = b.current_subpath.is_empty()
                    || c.rel_dir == b.current_subpath
                    || c.rel_dir.starts_with(&sub_prefix);
                if !in_scope {
                    continue;
                }
                if has_filter {
                    if filter.matches_card(c) {
                        filtered_items.push(i);
                    }
                } else if b.filter_show_nested || c.rel_dir == b.current_subpath {
                    filtered_items.push(i);
                }
            }

            enum GridItem {
                Folder(usize),
                Entry(usize),
            }
            let mut grid_items: Vec<GridItem> = Vec::with_capacity(direct_folders.len() + filtered_items.len());
            for fi in 0..direct_folders.len() {
                grid_items.push(GridItem::Folder(fi));
            }
            for ci in filtered_items.iter().copied() {
                grid_items.push(GridItem::Entry(ci));
            }

            let status_lbl = if b.scanning && b.entries.is_empty() {
                format!("Indexing {noun} into SQLite...")
            } else if direct_folders.is_empty() {
                format!("{} {noun}{}", filtered_items.len(), if b.scanning { " (syncing...)" } else { "" })
            } else {
                format!(
                    "{} folders, {} {noun}{}",
                    direct_folders.len(),
                    filtered_items.len(),
                    if b.scanning { " (syncing...)" } else { "" }
                )
            };
            ui.label(
                RichText::new(status_lbl)
                    .size(11.5)
                    .color(Color32::from_rgb(138, 148, 170)),
            );

            let spacing = 8.0;
            let avail_grid_w = (ui.available_width() - 16.0).max(200.0);
            let cols = ((avail_grid_w / 112.0).floor() as usize).clamp(2, 6);
            let card_w = ((avail_grid_w - spacing * (cols as f32 - 1.0)) / cols as f32).max(72.0);
            let card_h = card_w * 1.38;
            let total_rows = grid_items.len().div_ceil(cols);
            let current_sub_snap = b.current_subpath.clone();

            egui::ScrollArea::vertical()
                .id_salt(match kind {
                    CatalogKind::Cards => "cards_grid_scroll",
                    CatalogKind::Coordinates => "costumes_grid_scroll",
                })
                .auto_shrink([false, false])
                .show_rows(ui, card_h, total_rows, |ui, row_range| {
                    // Batch-fetch & parallel-decode any missing visible thumbnails in one shot!
                    let mut missing_visible: Vec<(PathBuf, String, Option<Vec<u8>>)> = Vec::new();
                    let mut seen_missing: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
                    for row_idx in row_range.clone() {
                        let start = row_idx * cols;
                        let end = (start + cols).min(grid_items.len());
                        for item in &grid_items[start..end] {
                            match item {
                                GridItem::Folder(fi) => {
                                    if let Some(prev_path) = &direct_folders[*fi].preview_card_path {
                                        if !b.thumbs.contains_key(prev_path) && seen_missing.insert(prev_path.clone()) {
                                            let pkey = CardDatabase::normalize_path_key(prev_path);
                                            let inline = b.entries
                                                .iter()
                                                .find(|c| &c.path == prev_path && !c.thumb_png.is_empty())
                                                .map(|c| c.thumb_png.clone());
                                            missing_visible.push((prev_path.clone(), pkey, inline));
                                        }
                                    }
                                }
                                GridItem::Entry(ci) => {
                                    let entry = &b.entries[*ci];
                                    if !b.thumbs.contains_key(&entry.path) && seen_missing.insert(entry.path.clone()) {
                                        let inline = if !entry.thumb_png.is_empty() {
                                            Some(entry.thumb_png.clone())
                                        } else {
                                            None
                                        };
                                        missing_visible.push((entry.path.clone(), entry.path_key.clone(), inline));
                                    }
                                }
                            }
                        }
                    }
                    if !missing_visible.is_empty() {
                        let db_keys: Vec<String> = missing_visible
                            .iter()
                            .filter(|(_, _, inline)| inline.is_none())
                            .map(|(_, pk, _)| pk.clone())
                            .collect();
                        let mut db_blobs = if !db_keys.is_empty() {
                            card_db_snap
                                .as_ref()
                                .map(|db| db.load_thumbs_batch(kind, &db_keys))
                                .unwrap_or_default()
                        } else {
                            HashMap::new()
                        };
                        let to_decode: Vec<(PathBuf, Vec<u8>)> = missing_visible
                            .into_iter()
                            .filter_map(|(path, pk, inline)| {
                                inline.or_else(|| db_blobs.remove(&pk)).map(|bytes| (path, bytes))
                            })
                            .collect();
                        let decoded: Vec<(PathBuf, egui::ColorImage)> = if to_decode.len() <= 2 {
                            to_decode
                                .into_iter()
                                .filter_map(|(path, bytes)| {
                                    let img = image::load_from_memory(&bytes).ok()?;
                                    let rgba = img.into_rgba8();
                                    let size = [rgba.width() as usize, rgba.height() as usize];
                                    Some((path, egui::ColorImage::from_rgba_unmultiplied(size, &rgba)))
                                })
                                .collect()
                        } else {
                            let n_workers = std::thread::available_parallelism()
                                .map(|n| n.get().clamp(2, 8))
                                .unwrap_or(4)
                                .min(to_decode.len());
                            let next_idx = std::sync::atomic::AtomicUsize::new(0);
                            let slice = &to_decode;
                            std::thread::scope(|scope| {
                                let handles: Vec<_> = (0..n_workers)
                                    .map(|_| {
                                        let next_ref = &next_idx;
                                        scope.spawn(move || {
                                            let mut out = Vec::new();
                                            loop {
                                                let i = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                                if i >= slice.len() {
                                                    break;
                                                }
                                                let (ref path, ref bytes) = slice[i];
                                                if let Ok(img) = image::load_from_memory(bytes) {
                                                    let rgba = img.into_rgba8();
                                                    let size = [rgba.width() as usize, rgba.height() as usize];
                                                    out.push((
                                                        path.clone(),
                                                        egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
                                                    ));
                                                }
                                            }
                                            out
                                        })
                                    })
                                    .collect();
                                let mut all = Vec::with_capacity(to_decode.len());
                                for h in handles {
                                    if let Ok(v) = h.join() {
                                        all.extend(v);
                                    }
                                }
                                all
                            })
                        };
                        for (path, cimg) in decoded {
                            let tex = ctx.load_texture(path.to_string_lossy(), cimg, egui::TextureOptions::LINEAR);
                            b.thumbs.insert(path, tex);
                        }
                    }

                    for row_idx in row_range {
                        let start = row_idx * cols;
                        let end = (start + cols).min(grid_items.len());
                        let row = &grid_items[start..end];
                        ui.horizontal(|ui| {
                            for item in row {
                                match item {
                                    GridItem::Folder(fi) => {
                                        let tile = &direct_folders[*fi];
                                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
                                        let stroke = if resp.hovered() {
                                            Stroke::new(1.5, Color32::from_rgb(255, 130, 185))
                                        } else {
                                            Stroke::new(1.0, Color32::from_rgb(56, 66, 94))
                                        };
                                        ui.painter().rect(
                                            rect,
                                            CornerRadius::same(7),
                                            Color32::from_rgb(28, 34, 50),
                                            stroke,
                                            egui::StrokeKind::Inside,
                                        );

                                        if let Some(prev_path) = &tile.preview_card_path {
                                            if let Some(tex) = b.thumbs.get(prev_path) {
                                                ui.painter().image(
                                                    tex.id(),
                                                    rect.shrink(6.0),
                                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                                    Color32::from_rgba_unmultiplied(255, 255, 255, 58),
                                                );
                                            }
                                        }

                                        let tab_r = egui::Rect::from_min_size(
                                            egui::pos2(rect.center().x - 20.0, rect.center().y - 24.0),
                                            Vec2::new(18.0, 7.0),
                                        );
                                        let body_r = egui::Rect::from_min_size(
                                            egui::pos2(rect.center().x - 22.0, rect.center().y - 18.0),
                                            Vec2::new(44.0, 30.0),
                                        );
                                        ui.painter().rect_filled(tab_r, CornerRadius::same(2), Color32::from_rgb(236, 108, 166));
                                        ui.painter().rect_filled(body_r, CornerRadius::same(4), Color32::from_rgb(255, 134, 188));

                                        if tile.card_count > 0 {
                                            let cnt = format!("{}", tile.card_count);
                                            let pr = egui::Rect::from_min_max(
                                                egui::pos2(rect.right() - 36.0, rect.top() + 5.0),
                                                egui::pos2(rect.right() - 5.0, rect.top() + 20.0),
                                            );
                                            ui.painter().rect_filled(pr, CornerRadius::same(4), Color32::from_rgba_unmultiplied(12, 16, 26, 200));
                                            ui.painter().text(
                                                pr.center(),
                                                egui::Align2::CENTER_CENTER,
                                                cnt,
                                                egui::FontId::proportional(10.0),
                                                Color32::from_rgb(200, 215, 245),
                                            );
                                        }

                                        let scrim = egui::Rect::from_min_max(
                                            egui::pos2(rect.left() + 2.0, rect.bottom() - 24.0),
                                            egui::pos2(rect.right() - 2.0, rect.bottom() - 2.0),
                                        );
                                        ui.painter().rect_filled(
                                            scrim,
                                            CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 },
                                            Color32::from_rgba_unmultiplied(12, 16, 28, 225),
                                        );
                                        ui.painter().text(
                                            scrim.center(),
                                            egui::Align2::CENTER_CENTER,
                                            &tile.name,
                                            egui::FontId::proportional(11.0),
                                            Color32::from_rgb(245, 232, 250),
                                        );

                                        if resp.clicked() {
                                            action = Some(PendingAction::EnterFolder(tile.rel_path.clone()));
                                        }
                                        let rel_clone = tile.rel_path.clone();
                                        let fname_clone = tile.name.clone();
                                        let cnt_txt = tile.card_count;
                                        let tip = format!("Folder: {}\n{} {noun} inside", tile.rel_path, cnt_txt);
                                        let resp = resp.on_hover_text(tip);
                                        resp.context_menu(|ui| {
                                            ui.label(RichText::new(format!("Folder: {fname_clone}")).strong());
                                            ui.separator();
                                            if ui.button("Open Folder").clicked() {
                                                action = Some(PendingAction::EnterFolder(rel_clone.clone()));
                                                ui.close_menu();
                                            }
                                            if ui.button(format!("Filter: + Include ({fname_clone})")).clicked() {
                                                action = Some(PendingAction::FilterFolder(fname_clone.clone(), FilterState::Include));
                                                ui.close_menu();
                                            }
                                            if ui.button(format!("Filter: - Exclude ({fname_clone})")).clicked() {
                                                action = Some(PendingAction::FilterFolder(fname_clone.clone(), FilterState::Exclude));
                                                ui.close_menu();
                                            }
                                        });
                                    }
                                    GridItem::Entry(ci) => {
                                        let entry = &b.entries[*ci];
                                        let is_active = !active_path_snap.is_empty()
                                            && active_path_snap == entry.path.to_string_lossy();

                                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
                                        let stroke = if is_active {
                                            Stroke::new(2.0, Color32::from_rgb(255, 95, 158))
                                        } else if resp.hovered() {
                                            Stroke::new(1.5, Color32::from_rgb(120, 175, 255))
                                        } else {
                                            Stroke::new(1.0, Color32::from_rgb(42, 48, 66))
                                        };
                                        ui.painter().rect(
                                            rect,
                                            CornerRadius::same(6),
                                            Color32::from_rgb(26, 30, 42),
                                            stroke,
                                            egui::StrokeKind::Inside,
                                        );
                                        if let Some(tex) = b.thumbs.get(&entry.path) {
                                            let img_rect = rect.shrink(2.0);
                                            ui.painter().image(
                                                tex.id(),
                                                img_rect,
                                                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                                Color32::WHITE,
                                            );
                                        }

                                        if advanced_filters_on && b.show_card_meta_badges && kind == CatalogKind::Cards {
                                            let rgb_c32 = |rgb: i32| -> Color32 {
                                                Color32::from_rgb(
                                                    ((rgb >> 16) & 0xFF) as u8,
                                                    ((rgb >> 8) & 0xFF) as u8,
                                                    (rgb & 0xFF) as u8,
                                                )
                                            };
                                            let hetero = entry.eye_rgb >= 0
                                                && entry.eye_rgb_r >= 0
                                                && entry.eye_rgb != entry.eye_rgb_r;
                                            let bust_lbl = bust_bucket_of(entry.bust_size)
                                                .and_then(|bi| BUST_BUCKET_SHORT.get(bi as usize).copied())
                                                .unwrap_or("?");
                                            let sw = 9.0f32;
                                            let gap = 3.0f32;
                                            let num_sw = 2 + usize::from(hetero);
                                            let pill1_w = (4.0 + num_sw as f32 * (sw + gap) + 12.0).min(card_w - 8.0);
                                            let p1 = egui::Rect::from_min_max(
                                                egui::pos2(rect.left() + 4.0, rect.top() + 4.0),
                                                egui::pos2(rect.left() + 4.0 + pill1_w, rect.top() + 19.0),
                                            );
                                            ui.painter().rect_filled(
                                                p1,
                                                CornerRadius::same(4),
                                                Color32::from_rgba_unmultiplied(14, 18, 28, 215),
                                            );
                                            let mut cx = p1.left() + 3.0;
                                            let sy = p1.center().y - sw * 0.5;
                                            let hr = egui::Rect::from_min_size(egui::pos2(cx, sy), Vec2::splat(sw));
                                            if entry.hair_rgb == -2 {
                                                ui.painter().rect(
                                                    hr,
                                                    CornerRadius::same(2),
                                                    Color32::from_rgb(112, 96, 146),
                                                    Stroke::new(0.8, Color32::WHITE),
                                                    egui::StrokeKind::Inside,
                                                );
                                                ui.painter().text(
                                                    hr.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "?",
                                                    egui::FontId::proportional(8.0),
                                                    Color32::WHITE,
                                                );
                                            } else if entry.hair_rgb >= 0 {
                                                ui.painter().rect(
                                                    hr,
                                                    CornerRadius::same(2),
                                                    rgb_c32(entry.hair_rgb),
                                                    Stroke::new(0.8, Color32::from_rgba_unmultiplied(255, 255, 255, 190)),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            cx += sw + gap;
                                            if entry.eye_rgb >= 0 {
                                                let er = egui::Rect::from_min_size(egui::pos2(cx, sy), Vec2::splat(sw));
                                                ui.painter().rect(
                                                    er,
                                                    CornerRadius::same(2),
                                                    rgb_c32(entry.eye_rgb),
                                                    Stroke::new(0.8, Color32::from_rgba_unmultiplied(255, 255, 255, 190)),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            cx += sw + gap;
                                            if hetero {
                                                let er2 = egui::Rect::from_min_size(egui::pos2(cx, sy), Vec2::splat(sw));
                                                ui.painter().rect(
                                                    er2,
                                                    CornerRadius::same(2),
                                                    rgb_c32(entry.eye_rgb_r),
                                                    Stroke::new(0.8, Color32::from_rgba_unmultiplied(255, 255, 255, 190)),
                                                    egui::StrokeKind::Inside,
                                                );
                                                cx += sw + gap;
                                            }
                                            ui.painter().text(
                                                egui::pos2(cx + 4.5, p1.center().y),
                                                egui::Align2::CENTER_CENTER,
                                                bust_lbl,
                                                egui::FontId::proportional(9.5),
                                                Color32::from_rgb(255, 185, 215),
                                            );

                                            if entry.clothes_count >= 0 || entry.acc_count >= 0 {
                                                let cnt_txt = format!(
                                                    "C:{} A:{}",
                                                    entry.clothes_count.max(0),
                                                    entry.acc_count.max(0)
                                                );
                                                let pill2_w = (cnt_txt.len() as f32 * 5.2 + 8.0).clamp(38.0, card_w - 8.0);
                                                let p2 = egui::Rect::from_min_max(
                                                    egui::pos2(rect.left() + 4.0, rect.top() + 21.0),
                                                    egui::pos2(rect.left() + 4.0 + pill2_w, rect.top() + 35.0),
                                                );
                                                ui.painter().rect_filled(
                                                    p2,
                                                    CornerRadius::same(4),
                                                    Color32::from_rgba_unmultiplied(14, 18, 28, 210),
                                                );
                                                ui.painter().text(
                                                    p2.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    cnt_txt,
                                                    egui::FontId::proportional(9.0),
                                                    Color32::from_rgb(205, 218, 240),
                                                );
                                            }
                                        }

                                        if !entry.user_tags.is_empty() {
                                            let badge = if entry.user_tags.len() == 1 {
                                                format!("#{}", entry.user_tags[0])
                                            } else {
                                                format!("#{} +{}", entry.user_tags[0], entry.user_tags.len() - 1)
                                            };
                                            let badge_w = (badge.len() as f32 * 5.6 + 8.0).clamp(32.0, card_w - 8.0);
                                            let br = egui::Rect::from_min_max(
                                                egui::pos2(rect.right() - badge_w - 4.0, rect.top() + 4.0),
                                                egui::pos2(rect.right() - 4.0, rect.top() + 19.0),
                                            );
                                            ui.painter().rect_filled(
                                                br,
                                                CornerRadius::same(4),
                                                Color32::from_rgba_unmultiplied(18, 24, 38, 215),
                                            );
                                            ui.painter().text(
                                                br.center(),
                                                egui::Align2::CENTER_CENTER,
                                                badge,
                                                egui::FontId::proportional(9.5),
                                                Color32::from_rgb(155, 225, 255),
                                            );
                                        }

                                        let show_sub_badge = !entry.rel_dir.is_empty() && entry.rel_dir != current_sub_snap;
                                        let scrim_h = if show_sub_badge { 33.0 } else { 22.0 };
                                        let scrim = egui::Rect::from_min_max(
                                            egui::pos2(rect.left() + 2.0, rect.bottom() - scrim_h),
                                            egui::pos2(rect.right() - 2.0, rect.bottom() - 2.0),
                                        );
                                        ui.painter().rect_filled(
                                            scrim,
                                            CornerRadius { nw: 0, ne: 0, sw: 5, se: 5 },
                                            Color32::from_rgba_unmultiplied(10, 12, 18, 210),
                                        );
                                        if show_sub_badge {
                                            ui.painter().text(
                                                egui::pos2(scrim.center().x, scrim.top() + 7.5),
                                                egui::Align2::CENTER_CENTER,
                                                &entry.rel_dir,
                                                egui::FontId::proportional(9.0),
                                                Color32::from_rgb(160, 175, 205),
                                            );
                                        }
                                        let name_col = if !entry.alias.is_empty() {
                                            Color32::from_rgb(255, 216, 138)
                                        } else {
                                            Color32::WHITE
                                        };
                                        let name_y = if show_sub_badge { scrim.bottom() - 10.5 } else { scrim.center().y };
                                        ui.painter().text(
                                            egui::pos2(scrim.center().x, name_y),
                                            egui::Align2::CENTER_CENTER,
                                            entry.display_name(),
                                            egui::FontId::proportional(11.0),
                                            name_col,
                                        );

                                        if resp.clicked() {
                                            action = Some(PendingAction::Primary(entry.path.clone()));
                                        }

                                        let p_clone = entry.path.clone();
                                        let n_clone = entry.name.clone();
                                        let a_clone = entry.alias.clone();
                                        let r_clone = entry.rel_dir.clone();
                                        let t_clone = entry.user_tags.clone();
                                        resp.context_menu(|ui| {
                                            ui.label(RichText::new(entry.display_name()).strong());
                                            if !a_clone.is_empty() {
                                                ui.label(RichText::new(format!("Original: {n_clone}")).size(10.5).color(Color32::from_rgb(155, 165, 190)));
                                            }
                                            ui.separator();
                                            match kind {
                                                CatalogKind::Cards => {
                                                    if ui.button("Open Card").clicked() {
                                                        action = Some(PendingAction::Primary(p_clone.clone()));
                                                        ui.close_menu();
                                                    }
                                                }
                                                CatalogKind::Coordinates => {
                                                    if ui.button("Apply Costume").clicked() {
                                                        action = Some(PendingAction::ApplyFullCostume(p_clone.clone()));
                                                        ui.close_menu();
                                                    }
                                                    if ui.button("Apply (Choose Parts)...").clicked() {
                                                        action = Some(PendingAction::ApplyAdvancedCostume(p_clone.clone()));
                                                        ui.close_menu();
                                                    }
                                                }
                                            }
                                            if ui.button("Edit Tags & Alias...").clicked() {
                                                action = Some(PendingAction::OpenTagEditor(
                                                    p_clone.clone(),
                                                    n_clone.clone(),
                                                    r_clone.clone(),
                                                    a_clone.clone(),
                                                ));
                                                ui.close_menu();
                                            }
                                            ui.menu_button("Quick Tags", |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.add(
                                                        egui::TextEdit::singleline(&mut quick_tag_buf)
                                                            .hint_text("new tag...")
                                                            .desired_width(96.0),
                                                    );
                                                    if ui.small_button("+").clicked() && !quick_tag_buf.trim().is_empty() {
                                                        let nt = std::mem::take(&mut quick_tag_buf);
                                                        action = Some(PendingAction::AddTag(p_clone.clone(), nt));
                                                    }
                                                });
                                                if !known_tags_snap.is_empty() {
                                                    ui.separator();
                                                    for kt in &known_tags_snap {
                                                        let mut has = t_clone.iter().any(|x| x.eq_ignore_ascii_case(kt));
                                                        if ui.checkbox(&mut has, format!("#{kt}")).changed() {
                                                            if has {
                                                                action = Some(PendingAction::AddTag(p_clone.clone(), kt.clone()));
                                                            } else {
                                                                action = Some(PendingAction::RemoveTag(p_clone.clone(), kt.clone()));
                                                            }
                                                        }
                                                    }
                                                }
                                            });
                                            if !r_clone.is_empty() && r_clone != current_sub_snap {
                                                if ui.button(format!("Jump to Folder ({r_clone})")).clicked() {
                                                    action = Some(PendingAction::EnterFolder(r_clone.clone()));
                                                    ui.close_menu();
                                                }
                                            }
                                            ui.separator();
                                            if ui.button("Reveal in Explorer").clicked() {
                                                action = Some(PendingAction::RevealInExplorer(p_clone.clone()));
                                                ui.close_menu();
                                            }
                                            if ui.button("Copy File Path").clicked() {
                                                ctx.copy_text(p_clone.to_string_lossy().into_owned());
                                                ui.close_menu();
                                            }
                                            if !a_clone.is_empty() {
                                                if ui.button("Clear Alias").clicked() {
                                                    action = Some(PendingAction::ClearAlias(p_clone.clone()));
                                                    ui.close_menu();
                                                }
                                            }
                                            if !t_clone.is_empty() {
                                                if ui.button("Clear All Tags").clicked() {
                                                    action = Some(PendingAction::ClearTags(p_clone.clone()));
                                                    ui.close_menu();
                                                }
                                            }
                                        });

                                        let mut tip = entry.display_name().to_string();
                                        if !entry.alias.is_empty() {
                                            tip.push_str(&format!("\nName: {}", entry.name));
                                        }
                                        if !entry.rel_dir.is_empty() {
                                            tip.push_str(&format!("\nFolder: {}", entry.rel_dir));
                                        }
                                        if !entry.user_tags.is_empty() {
                                            let ts: Vec<String> = entry.user_tags.iter().map(|t| format!("#{t}")).collect();
                                            tip.push_str(&format!("\nTags: {}", ts.join(" ")));
                                        }
                                        if !entry.traits.is_empty() {
                                            tip.push_str(&format!("\nTraits: {}", entry.traits.join(", ")));
                                        }
                                        if kind == CatalogKind::Coordinates && advanced_costumes_on {
                                            tip.push_str("\nClick to choose costume parts (Advanced)");
                                        }
                                        tip.push_str(&format!("\n{}", entry.path.display()));
                                        resp.on_hover_text(tip);
                                    }
                                }
                            }
                        });
                    }
                });
        }

        self.quick_tag_input = quick_tag_buf;

        if let Some(act) = action {
            match act {
                PendingAction::Primary(p) => match kind {
                    CatalogKind::Cards => self.load_card_from_path(&p),
                    CatalogKind::Coordinates => {
                        if self.advanced_costumes {
                            self.open_advanced_costume_modal(&p);
                        } else {
                            self.apply_costume_from_path(&p, None);
                        }
                    }
                },
                PendingAction::ApplyFullCostume(p) => self.apply_costume_from_path(&p, None),
                PendingAction::ApplyAdvancedCostume(p) => self.open_advanced_costume_modal(&p),
                PendingAction::EnterFolder(rel) => {
                    let b = self.browser_mut(kind);
                    b.current_subpath = rel;
                    b.search.clear();
                    b.folder_filters.clear();
                }
                PendingAction::FilterFolder(name, st) => {
                    let b = self.browser_mut(kind);
                    b.folder_filters.insert(name, st);
                    b.show_filters = true;
                }
                PendingAction::OpenTagEditor(card_path, card_name, rel_dir, alias_input) => {
                    self.tag_editor = Some(CardTagEditorState {
                        card_path,
                        card_name,
                        rel_dir,
                        alias_input,
                        new_tag_input: String::new(),
                    });
                }
                PendingAction::AddTag(p, t) => self.add_card_tag(&p, &t),
                PendingAction::RemoveTag(p, t) => self.remove_card_tag(&p, &t),
                PendingAction::ClearTags(p) => self.clear_card_tags(&p),
                PendingAction::ClearAlias(p) => self.set_card_alias(&p, ""),
                PendingAction::RevealInExplorer(p) => {
                    #[cfg(windows)]
                    {
                        let _ = std::process::Command::new("explorer.exe")
                            .arg(format!("/select,{}", p.to_string_lossy()))
                            .spawn();
                    }
                    #[cfg(not(windows))]
                    let _ = p;
                }
            }
        }
    }

    fn filter_chip(
        ui: &mut egui::Ui,
        prefix: &str,
        label: &str,
        map: &mut HashMap<String, FilterState>,
    ) {
        let cur = map.get(label).copied();
        let (text, fill, stroke, txt_col) = match cur {
            Some(FilterState::Include) => (
                format!("+{prefix}{label}"),
                Color32::from_rgb(24, 78, 66),
                Stroke::new(1.0, Color32::from_rgb(64, 212, 160)),
                Color32::from_rgb(210, 255, 238),
            ),
            Some(FilterState::Exclude) => (
                format!("-{prefix}{label}"),
                Color32::from_rgb(86, 28, 42),
                Stroke::new(1.0, Color32::from_rgb(245, 92, 118)),
                Color32::from_rgb(255, 205, 215),
            ),
            None => (
                format!("{prefix}{label}"),
                Color32::from_rgb(34, 40, 56),
                Stroke::new(1.0, Color32::from_rgb(56, 66, 92)),
                Color32::from_rgb(200, 210, 232),
            ),
        };
        let btn = egui::Button::new(RichText::new(text).size(10.8).color(txt_col))
            .fill(fill)
            .stroke(stroke);
        let resp = ui.add(btn);
        if resp.clicked() {
            match cur {
                None => {
                    map.insert(label.to_string(), FilterState::Include);
                }
                Some(FilterState::Include) => {
                    map.insert(label.to_string(), FilterState::Exclude);
                }
                Some(FilterState::Exclude) => {
                    map.remove(label);
                }
            }
        } else if resp.secondary_clicked() {
            match cur {
                Some(FilterState::Exclude) => {
                    map.remove(label);
                }
                _ => {
                    map.insert(label.to_string(), FilterState::Exclude);
                }
            }
        }
    }

    fn draw_tag_editor_modal(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.tag_editor.take() else {
            return;
        };
        let mut keep_open = true;
        let pkey = CardDatabase::normalize_path_key(&ed.card_path);
        let current_tags = self
            .card_browser
            .entries
            .iter()
            .chain(self.costume_browser.entries.iter())
            .find(|c| c.path_key == pkey)
            .map(|c| c.user_tags.clone())
            .unwrap_or_default();

        egui::Window::new("Card Tags & Alias")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(340.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let thumb = self
                        .card_browser
                        .thumbs
                        .get(&ed.card_path)
                        .or_else(|| self.costume_browser.thumbs.get(&ed.card_path));
                    if let Some(tex) = thumb {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(58.0, 80.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&ed.card_name).strong().size(14.0));
                        if !ed.rel_dir.is_empty() {
                            ui.label(
                                RichText::new(format!("Folder: {}", ed.rel_dir))
                                    .size(11.5)
                                    .color(Color32::from_rgb(160, 175, 205)),
                            );
                        }
                        ui.label(
                            RichText::new(ed.card_path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
                                .size(11.0)
                                .color(Color32::from_rgb(130, 140, 165)),
                        );
                    });
                });
                ui.separator();

                ui.label(RichText::new("Alias (custom card caption):").strong().size(12.0));
                let mut save_alias = false;
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut ed.alias_input)
                            .hint_text("Enter custom alias...")
                            .desired_width(210.0),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        save_alias = true;
                    }
                    if ui.button("Save").clicked() {
                        save_alias = true;
                    }
                    if ui.button("Clear").clicked() {
                        ed.alias_input.clear();
                        save_alias = true;
                    }
                });
                if save_alias {
                    self.set_card_alias(&ed.card_path, &ed.alias_input);
                }

                ui.add_space(6.0);
                ui.label(RichText::new("Card Tags:").strong().size(12.0));
                if current_tags.is_empty() {
                    ui.label(RichText::new("No tags assigned yet.").size(11.5).color(Color32::from_rgb(140, 150, 175)));
                } else {
                    let mut remove_t: Option<String> = None;
                    ui.horizontal_wrapped(|ui| {
                        for t in &current_tags {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(format!("#{t}  ×")).size(11.5))
                                        .fill(Color32::from_rgb(38, 66, 98)),
                                )
                                .clicked()
                            {
                                remove_t = Some(t.clone());
                            }
                        }
                    });
                    if let Some(rt) = remove_t {
                        self.remove_card_tag(&ed.card_path, &rt);
                    }
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let tresp = ui.add(
                        egui::TextEdit::singleline(&mut ed.new_tag_input)
                            .hint_text("Add tag (e.g. favorite, blond)...")
                            .desired_width(235.0),
                    );
                    let enter = tresp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.button("Add Tag").clicked() || enter) && !ed.new_tag_input.trim().is_empty() {
                        let nt = std::mem::take(&mut ed.new_tag_input);
                        self.add_card_tag(&ed.card_path, &nt);
                        tresp.request_focus();
                    }
                });

                let suggestions: Vec<String> = self
                    .all_known_tags
                    .iter()
                    .filter(|t| !current_tags.iter().any(|ct| ct.eq_ignore_ascii_case(t)))
                    .cloned()
                    .collect();
                if !suggestions.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Existing tags (click to add):").size(11.0).color(Color32::from_rgb(160, 172, 196)));
                    let mut add_sugg: Option<String> = None;
                    ui.horizontal_wrapped(|ui| {
                        for s in &suggestions {
                            if ui.small_button(format!("+#{s}")).clicked() {
                                add_sugg = Some(s.clone());
                            }
                        }
                    });
                    if let Some(st) = add_sugg {
                        self.add_card_tag(&ed.card_path, &st);
                    }
                }
            });

        if keep_open {
            self.tag_editor = Some(ed);
        }
    }

    fn draw_advanced_costume_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.advanced_costume_modal.take() else {
            return;
        };
        let mut keep_open = true;
        let mut apply_now = false;
        let mut cancelled = false;
        let target_coord_name = COORDINATE_NAMES
            .get(self.coord_idx)
            .copied()
            .unwrap_or("Outfit");
        let thumb_tex = self.costume_browser.thumbs.get(&modal.coord_path).cloned();

        egui::Window::new("Apply Costume Parts")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(400.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = &thumb_tex {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(58.0, 80.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&modal.coord.name).strong().size(14.5));
                        ui.label(
                            RichText::new(format!("Target slot: {target_coord_name}"))
                                .size(11.5)
                                .color(Color32::from_rgb(255, 130, 185)),
                        );
                        ui.label(
                            RichText::new(
                                modal
                                    .coord_path
                                    .file_name()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                            )
                            .size(11.0)
                            .color(Color32::from_rgb(135, 145, 170)),
                        );
                    });
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("All").clicked() {
                        modal.selection = CostumeApplySelection::all_for(&modal.coord.coordinate);
                    }
                    if ui.small_button("None").clicked() {
                        modal.selection.apply_clothes = [false; 9];
                        modal.selection.apply_accessories.fill(false);
                        modal.selection.replace_existing_accessories = false;
                    }
                    if ui.small_button("Clothes Only").clicked() {
                        modal.selection.apply_clothes = [true; 9];
                        modal.selection.apply_accessories.fill(false);
                        modal.selection.replace_existing_accessories = false;
                    }
                    if ui.small_button("Accessories Only").clicked() {
                        modal.selection.apply_clothes = [false; 9];
                        for (i, a) in modal.coord.coordinate.accessories.iter().enumerate() {
                            if let Some(b) = modal.selection.apply_accessories.get_mut(i) {
                                *b = a.acc_type > 120;
                            }
                        }
                        modal.selection.replace_existing_accessories = false;
                    }
                });
                ui.separator();

                egui::ScrollArea::vertical()
                    .id_salt("adv_costume_scroll")
                    .max_height(360.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Clothes")
                                    .strong()
                                    .size(12.5)
                                    .color(Color32::from_rgb(255, 130, 185)),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let all_clothes = modal.selection.apply_clothes.iter().all(|&x| x);
                                if ui
                                    .small_button(if all_clothes { "Uncheck All" } else { "Check All" })
                                    .clicked()
                                {
                                    modal.selection.apply_clothes = [!all_clothes; 9];
                                }
                            });
                        });

                        for slot in 0..9 {
                            let slot_name = CLOTH_SLOT_NAMES.get(slot).copied().unwrap_or("Part");
                            let part_id = modal
                                .coord
                                .coordinate
                                .parts
                                .get(slot)
                                .map(|p| p.id)
                                .unwrap_or(0);
                            let has_sub = slot == 0
                                && modal.coord.coordinate.sub_parts_id.iter().any(|&x| x > 0);
                            let has_uar = !modal.coord.uar_info.is_empty()
                                && modal.coord.uar_info.iter().any(|u| {
                                    let p = &u.property;
                                    match slot {
                                        0 => p.contains("ClothesTop") || p.contains("Sub"),
                                        1 => p.contains("ClothesBot"),
                                        2 => p.contains("ClothesBra"),
                                        3 => p.contains("ClothesShorts"),
                                        4 => p.contains("ClothesGloves"),
                                        5 => p.contains("ClothesPant"),
                                        6 => p.contains("ClothesSocks"),
                                        7 => p.contains("ClothesShoesInner"),
                                        8 => p.contains("ClothesShoesOuter"),
                                        _ => false,
                                    }
                                });
                            let is_empty = part_id <= 0 && !has_sub && !has_uar;
                            let detail = if is_empty {
                                "(Empty)".to_string()
                            } else if has_sub {
                                format!("(ID {part_id} + Sub)")
                            } else {
                                format!("(ID {part_id})")
                            };
                            let col = if is_empty {
                                Color32::from_rgb(130, 140, 165)
                            } else {
                                Color32::from_rgb(225, 232, 248)
                            };
                            ui.checkbox(
                                &mut modal.selection.apply_clothes[slot],
                                RichText::new(format!("{slot_name}  {detail}")).color(col),
                            );
                        }

                        ui.add_space(6.0);
                        ui.separator();

                        let active_acc: Vec<(usize, &crate::card::AccessoryPart)> = modal
                            .coord
                            .coordinate
                            .accessories
                            .iter()
                            .enumerate()
                            .filter(|(_, a)| a.acc_type > 120)
                            .collect();

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Accessories ({})", active_acc.len()))
                                    .strong()
                                    .size(12.5)
                                    .color(Color32::from_rgb(140, 210, 255)),
                            );
                            if !active_acc.is_empty() {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let all_acc = active_acc.iter().all(|(i, _)| {
                                        modal.selection.apply_accessories.get(*i).copied().unwrap_or(false)
                                    });
                                    if ui
                                        .small_button(if all_acc { "Uncheck All" } else { "Check All" })
                                        .clicked()
                                    {
                                        for (i, _) in &active_acc {
                                            if let Some(b) = modal.selection.apply_accessories.get_mut(*i) {
                                                *b = !all_acc;
                                            }
                                        }
                                    }
                                });
                            }
                        });

                        ui.checkbox(
                            &mut modal.selection.replace_existing_accessories,
                            "Replace existing accessories",
                        )
                        .on_hover_text(
                            "Checked: clear current character accessories before applying selected ones.\nUnchecked: keep existing accessories and add selected ones into free slots.",
                        );

                        if active_acc.is_empty() {
                            ui.label(
                                RichText::new("No accessories in this costume.")
                                    .size(11.5)
                                    .color(Color32::from_rgb(135, 145, 170)),
                            );
                        } else {
                            for (slot, ap) in active_acc {
                                if let Some(checked) = modal.selection.apply_accessories.get_mut(slot) {
                                    let tname = accessory_type_name(ap.acc_type);
                                    let parent_hint = if ap.parent_key.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" • {}", ap.parent_key)
                                    };
                                    ui.checkbox(
                                        checked,
                                        format!("Slot {}: [{}] ID {}{}", slot + 1, tname, ap.id, parent_hint),
                                    );
                                }
                            }
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    let any_selected = modal.selection.apply_clothes.iter().any(|&x| x)
                        || modal.selection.apply_accessories.iter().any(|&x| x)
                        || modal.selection.replace_existing_accessories;
                    let apply_btn = egui::Button::new(
                        RichText::new("Apply Selected").strong().color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(220, 72, 136));
                    if ui.add_enabled(any_selected, apply_btn).clicked() {
                        apply_now = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancelled = true;
                    }
                });
            });

        if apply_now {
            self.apply_loaded_costume(&modal.coord, Some(&modal.selection));
        } else if keep_open && !cancelled {
            self.advanced_costume_modal = Some(modal);
        }
    }

    fn ensure_item_catalog(&mut self) -> &ItemNameCatalog {
        let cache_dir = self.cache_dir.clone();
        self.item_catalog
            .get_or_insert_with(|| ItemNameCatalog::load(&cache_dir))
    }

    fn set_shoes_type(&mut self, st: u8) {
        let st = st.min(1);
        if self.shoes_type != st {
            self.shoes_type = st;
            self.card.status.shoes_type = st;
            self.loaded_card.status.shoes_type = st;
            self.mesh_dirty = true;
        }
    }

    fn open_copy_clothes_modal(&mut self) {
        self.copy_accessories_modal = None;
        let max_c = COORDINATE_NAMES.len().max(1);
        let src = self.coord_idx.min(max_c - 1);
        let dst = if max_c > 1 { (src + 1) % max_c } else { src };
        self.copy_clothes_modal = Some(CopyClothesModal {
            src_coord: src,
            dst_coord: dst,
            selection: OutfitClothesCopySelection {
                clothes: [false; 9],
                sub_parts: [false; 3],
            },
            status_note: None,
        });
    }

    fn open_copy_accessories_modal(&mut self) {
        self.copy_clothes_modal = None;
        let max_c = COORDINATE_NAMES.len().max(1);
        let src = self.coord_idx.min(max_c - 1);
        let dst = if max_c > 1 { (src + 1) % max_c } else { src };
        let slot_count = self
            .card
            .coordinates
            .iter()
            .map(|c| c.accessories.len())
            .max()
            .unwrap_or(20)
            .max(20);
        self.copy_accessories_modal = Some(CopyAccessoriesModal {
            src_coord: src,
            dst_coord: dst,
            slots: vec![false; slot_count],
            status_note: None,
        });
    }

    fn apply_coord_copy_side_effects(&mut self, dst_coord: usize) {
        self.me_tex_paths = self.card.ensure_me_textures_cached(&self.cache_dir);
        if dst_coord == self.coord_idx {
            self.db_solver.reset();
            self.mesh_dirty = true;
            self.trigger_backend_extract();
        }
    }

    fn draw_uniform_copy_header(
        ui: &mut egui::Ui,
        id_salt: &str,
        src_coord: &mut usize,
        dst_coord: &mut usize,
    ) {
        egui::Grid::new(format!("{id_salt}_hdr"))
            .num_columns(3)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Uniform Source")
                        .strong()
                        .size(12.5)
                        .color(Color32::from_rgb(200, 212, 235)),
                );
                ui.label("");
                ui.label(
                    RichText::new("Uniform Destination")
                        .strong()
                        .size(12.5)
                        .color(Color32::from_rgb(255, 145, 195)),
                );
                ui.end_row();

                let src_name = COORDINATE_NAMES.get(*src_coord).copied().unwrap_or("In School");
                egui::ComboBox::from_id_salt(format!("{id_salt}_src"))
                    .selected_text(src_name)
                    .width(195.0)
                    .show_ui(ui, |ui| {
                        for (idx, name) in COORDINATE_NAMES.iter().enumerate() {
                            ui.selectable_value(src_coord, idx, *name);
                        }
                    });
                ui.label(RichText::new("▶").size(14.0).color(Color32::from_rgb(235, 240, 250)));
                let dst_name = COORDINATE_NAMES.get(*dst_coord).copied().unwrap_or("Going Home");
                egui::ComboBox::from_id_salt(format!("{id_salt}_dst"))
                    .selected_text(dst_name)
                    .width(195.0)
                    .show_ui(ui, |ui| {
                        for (idx, name) in COORDINATE_NAMES.iter().enumerate() {
                            ui.selectable_value(dst_coord, idx, *name);
                        }
                    });
                ui.end_row();
            });
    }

    fn draw_copy_item_cell(ui: &mut egui::Ui, text: &str) {
        let col = if text == "None" {
            Color32::from_rgb(125, 132, 152)
        } else {
            Color32::from_rgb(225, 232, 245)
        };
        let truncated = if text.chars().count() > 26 {
            let s: String = text.chars().take(25).collect();
            format!("{s}…")
        } else {
            text.to_string()
        };
        let resp = ui.label(RichText::new(truncated).size(12.0).color(col));
        if text.chars().count() > 26 {
            resp.on_hover_text(text);
        }
    }

    fn draw_copy_clothes_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.copy_clothes_modal.take() else {
            return;
        };
        let _ = self.ensure_item_catalog();
        let catalog = self.item_catalog.as_ref().expect("catalog initialized");

        let mut keep_open = true;
        let mut copy_now = false;
        let mut close_now = false;

        egui::Window::new("Copy Clothes (Per Uniform)")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(540.0)
            .show(ctx, |ui| {
                Self::draw_uniform_copy_header(
                    ui,
                    "copy_clothes",
                    &mut modal.src_coord,
                    &mut modal.dst_coord,
                );
                ui.separator();

                egui::Grid::new("copy_clothes_grid")
                    .num_columns(3)
                    .striped(true)
                    .spacing([12.0, 5.0])
                    .min_col_width(145.0)
                    .show(ui, |ui| {
                        // Top
                        ui.checkbox(&mut modal.selection.clothes[0], "Top");
                        Self::draw_copy_item_cell(ui, &catalog.cloth_name(&self.card, modal.src_coord, 0));
                        Self::draw_copy_item_cell(ui, &catalog.cloth_name(&self.card, modal.dst_coord, 0));
                        ui.end_row();

                        // Part A / B / C (indented under Top)
                        for (sub_idx, label) in [(0usize, "Part A"), (1, "Part B"), (2, "Part C")] {
                            ui.horizontal(|ui| {
                                ui.add_space(16.0);
                                ui.checkbox(&mut modal.selection.sub_parts[sub_idx], label);
                            });
                            Self::draw_copy_item_cell(ui, &catalog.sub_part_name(&self.card, modal.src_coord, sub_idx));
                            Self::draw_copy_item_cell(ui, &catalog.sub_part_name(&self.card, modal.dst_coord, sub_idx));
                            ui.end_row();
                        }

                        // Remaining slots 1..9
                        for slot in 1..9 {
                            let label = CLOTH_SLOT_NAMES.get(slot).copied().unwrap_or("Part");
                            ui.checkbox(&mut modal.selection.clothes[slot], label);
                            Self::draw_copy_item_cell(ui, &catalog.cloth_name(&self.card, modal.src_coord, slot));
                            Self::draw_copy_item_cell(ui, &catalog.cloth_name(&self.card, modal.dst_coord, slot));
                            ui.end_row();
                        }
                    });

                ui.add_space(4.0);
                if modal.src_coord == modal.dst_coord {
                    ui.label(
                        RichText::new("Select a different Destination uniform to copy.")
                            .size(11.5)
                            .color(Color32::from_rgb(235, 175, 95)),
                    );
                } else if let Some(note) = &modal.status_note {
                    ui.label(
                        RichText::new(note)
                            .size(11.5)
                            .color(Color32::from_rgb(130, 225, 165)),
                    );
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("All").clicked() {
                        modal.selection.clothes = [true; 9];
                        modal.selection.sub_parts = [true; 3];
                    }
                    if ui.button("None").clicked() {
                        modal.selection.clothes = [false; 9];
                        modal.selection.sub_parts = [false; 3];
                    }
                    let any_selected = modal.selection.clothes.iter().any(|&b| b)
                        || modal.selection.sub_parts.iter().any(|&b| b);
                    let can_copy = modal.src_coord != modal.dst_coord && any_selected;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close_now = true;
                        }
                        let copy_btn = egui::Button::new(
                            RichText::new("Copy").strong().color(Color32::WHITE),
                        )
                        .fill(if can_copy {
                            Color32::from_rgb(220, 72, 136)
                        } else {
                            Color32::from_rgb(65, 68, 82)
                        })
                        .min_size(Vec2::new(88.0, 24.0));
                        if ui.add_enabled(can_copy, copy_btn).clicked() {
                            copy_now = true;
                        }
                    });
                });
            });

        if copy_now {
            self.card
                .copy_clothes_between_coords(modal.src_coord, modal.dst_coord, &modal.selection);
            self.apply_coord_copy_side_effects(modal.dst_coord);
            let sname = COORDINATE_NAMES.get(modal.src_coord).copied().unwrap_or("Source");
            let dname = COORDINATE_NAMES.get(modal.dst_coord).copied().unwrap_or("Destination");
            modal.status_note = Some(format!("Copied selected clothes: {sname} -> {dname}"));
        }
        if keep_open && !close_now {
            self.copy_clothes_modal = Some(modal);
        }
    }

    fn draw_copy_accessories_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.copy_accessories_modal.take() else {
            return;
        };
        let _ = self.ensure_item_catalog();
        let catalog = self.item_catalog.as_ref().expect("catalog initialized");

        let slot_count = modal
            .slots
            .len()
            .max(
                self.card
                    .coordinates
                    .get(modal.src_coord)
                    .map(|c| c.accessories.len())
                    .unwrap_or(0),
            )
            .max(
                self.card
                    .coordinates
                    .get(modal.dst_coord)
                    .map(|c| c.accessories.len())
                    .unwrap_or(0),
            )
            .max(20);
        if modal.slots.len() < slot_count {
            modal.slots.resize(slot_count, false);
        }

        let mut keep_open = true;
        let mut copy_now = false;
        let mut close_now = false;

        egui::Window::new("Copy Accessories (Per Uniform)")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(540.0)
            .show(ctx, |ui| {
                Self::draw_uniform_copy_header(
                    ui,
                    "copy_acc",
                    &mut modal.src_coord,
                    &mut modal.dst_coord,
                );
                ui.separator();

                egui::ScrollArea::vertical()
                    .id_salt("copy_acc_scroll")
                    .max_height(390.0)
                    .show(ui, |ui| {
                        egui::Grid::new("copy_acc_grid")
                            .num_columns(3)
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .min_col_width(145.0)
                            .show(ui, |ui| {
                                for slot in 0..slot_count {
                                    ui.checkbox(&mut modal.slots[slot], format!("{:02}", slot + 1));
                                    Self::draw_copy_item_cell(ui, &catalog.acc_name(&self.card, modal.src_coord, slot));
                                    Self::draw_copy_item_cell(ui, &catalog.acc_name(&self.card, modal.dst_coord, slot));
                                    ui.end_row();
                                }
                            });
                    });

                ui.add_space(4.0);
                if modal.src_coord == modal.dst_coord {
                    ui.label(
                        RichText::new("Select a different Destination uniform to copy.")
                            .size(11.5)
                            .color(Color32::from_rgb(235, 175, 95)),
                    );
                } else if let Some(note) = &modal.status_note {
                    ui.label(
                        RichText::new(note)
                            .size(11.5)
                            .color(Color32::from_rgb(130, 225, 165)),
                    );
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("All").clicked() {
                        modal.slots.fill(true);
                    }
                    if ui.button("None").clicked() {
                        modal.slots.fill(false);
                    }
                    if ui.button("Equipped").clicked() {
                        let src_accs = self
                            .card
                            .coordinates
                            .get(modal.src_coord)
                            .map(|c| c.accessories.as_slice())
                            .unwrap_or(&[]);
                        for (slot, b) in modal.slots.iter_mut().enumerate() {
                            *b = src_accs
                                .get(slot)
                                .map(|a| a.acc_type > 120 && a.id >= 0)
                                .unwrap_or(false);
                        }
                    }
                    let any_selected = modal.slots.iter().any(|&b| b);
                    let can_copy = modal.src_coord != modal.dst_coord && any_selected;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close_now = true;
                        }
                        let copy_btn = egui::Button::new(
                            RichText::new("Copy").strong().color(Color32::WHITE),
                        )
                        .fill(if can_copy {
                            Color32::from_rgb(220, 72, 136)
                        } else {
                            Color32::from_rgb(65, 68, 82)
                        })
                        .min_size(Vec2::new(88.0, 24.0));
                        if ui.add_enabled(can_copy, copy_btn).clicked() {
                            copy_now = true;
                        }
                    });
                });
            });

        if copy_now {
            self.card
                .copy_accessories_between_coords(modal.src_coord, modal.dst_coord, &modal.slots);
            self.apply_coord_copy_side_effects(modal.dst_coord);
            let sname = COORDINATE_NAMES.get(modal.src_coord).copied().unwrap_or("Source");
            let dname = COORDINATE_NAMES.get(modal.dst_coord).copied().unwrap_or("Destination");
            modal.status_note = Some(format!("Copied selected accessories: {sname} -> {dname}"));
        }
        if keep_open && !close_now {
            self.copy_accessories_modal = Some(modal);
        }
    }

    fn ensure_eyeline_catalog_loaded(&mut self) {
        if self.eyeline_catalog_loaded {
            return;
        }
        let cat_path = self.cache_dir.join("catalog.json");
        let Ok(txt) = std::fs::read_to_string(&cat_path) else {
            return;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else {
            return;
        };
        let format_kk_name = |raw: &str, id: i32| -> String {
            let trimmed = raw.trim();
            if trimmed == "なし" || trimmed.eq_ignore_ascii_case("none") {
                return "None".to_string();
            }
            if let Some(rest) = trimmed.strip_prefix("タイプ") {
                // Convert fullwidth Japanese digits to ASCII
                let ascii: String = rest
                    .chars()
                    .map(|c| match c {
                        '０'..='９' => char::from_u32('0' as u32 + (c as u32 - '０' as u32)).unwrap_or(c),
                        _ => c,
                    })
                    .collect();
                if !ascii.is_empty() {
                    return format!("Type {ascii}");
                }
            }
            if trimmed.is_empty() {
                format!("Type {}", id + 1)
            } else {
                trimmed.to_string()
            }
        };
        let parse_cat = |cat_key: &str| -> Vec<(i32, String)> {
            let mut list: Vec<(i32, String)> = v
                .get("categories")
                .and_then(|c| c.get(cat_key))
                .and_then(|m| m.as_object())
                .map(|obj| {
                    obj.iter()
                        .filter_map(|(k, item)| {
                            let id = k.parse::<i32>().ok()?;
                            let raw_name = item.get("Name").and_then(|x| x.as_str()).unwrap_or("");
                            Some((id, format_kk_name(raw_name, id)))
                        })
                        .collect()
                })
                .unwrap_or_default();
            list.sort_by_key(|(id, _)| *id);
            list
        };
        self.head_type_options = parse_cat("100");
        self.face_detail_options = parse_cat("400");
        self.eyebrow_options = parse_cat("406");
        self.eyeline_up_options = parse_cat("412");
        self.eyeline_down_options = parse_cat("413");
        self.eyeline_catalog_loaded = !self.eyeline_up_options.is_empty()
            || !self.eyeline_down_options.is_empty()
            || !self.eyebrow_options.is_empty();
    }

    fn current_picker_item_info(&self, target: crate::item_picker::ItemPickerTarget) -> (i32, Option<String>) {
        use crate::item_picker::ItemPickerTarget as T;
        let f = &self.card.custom.face;
        let find_uar = |suffix: &str| -> Option<String> {
            self.card
                .uar_info
                .iter()
                .find(|u| u.property.ends_with(suffix))
                .map(|u| u.mod_id.clone())
        };
        match target {
            T::HeadType => (f.head_id, find_uar("headId")),
            T::FaceDetail => (f.detail_id, find_uar("detailId")),
            T::Eyebrow => (f.eyebrow_id, find_uar("eyebrowId")),
            T::EyelineUp => (f.eyeline_up_id, find_uar("eyelineUpId")),
            T::EyelineDown => (f.eyeline_down_id, find_uar("eyelineDownId")),
            T::Sclera => (f.white_id, find_uar("whiteId")),
            T::HighlightUp => (f.hl_up_id, find_uar("hlUpId")),
            T::HighlightDown => (f.hl_down_id, find_uar("hlDownId")),
            T::EyeType(side) => {
                let idx = if side == 2 { 1 } else { 0 };
                (f.pupil[idx].id, find_uar(if idx == 0 { "pupil.0.id" } else { "pupil.1.id" }))
            }
            T::EyeGradient(side) => {
                let idx = if side == 2 { 1 } else { 0 };
                (
                    f.pupil[idx].grad_mask_id,
                    find_uar(if idx == 0 { "pupil.0.gradMaskId" } else { "pupil.1.gradMaskId" }),
                )
            }
            T::Nose => (f.nose_id, find_uar("noseId")),
            T::LipLine => (f.lip_line_id, find_uar("lipLineId")),
            T::Mole => (f.mole_id, find_uar("moleId")),
            T::Eyeshadow => (f.eyeshadow_id, find_uar("eyeshadowId")),
            T::Cheek => (f.cheek_id, find_uar("cheekId")),
            T::Lip => (f.lip_id, find_uar("lipId")),
            T::FacePaint(slot) => {
                let s = slot.min(1);
                (f.paint_id[s], find_uar(if s == 0 { "paintId.0" } else { "paintId.1" }))
            }
        }
    }

    fn apply_item_picker_selection(&mut self, sel: crate::item_picker::PickerSelection) {
        use crate::item_picker::ItemPickerTarget as T;
        let id = sel.item_id;
        let mod_ref = sel.mod_ref;

        let set_tex = |app: &mut Self, key: &str, cat_no: i32, item_id: i32, col: &str, mref: Option<crate::backend::ModSlotRef>, clear_on_zero: bool| {
            if clear_on_zero && item_id == 0 && mref.is_none() {
                if let Some(rig) = &mut app.rig {
                    rig.face_textures.remove(key);
                }
            } else if app.abdata_dir.exists() && app.rig.is_some() {
                app.request_seq += 1;
                app.backend.send_texture(app.request_seq, key, cat_no, item_id, col, mref);
            } else {
                app.trigger_backend_extract();
            }
        };

        match sel.target {
            T::HeadType => {
                self.card.custom.face.head_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("headId"));
                self.trigger_backend_extract();
            }
            T::FaceDetail => {
                self.card.custom.face.detail_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("detailId"));
                set_tex(self, "face_detail", 400, id, "LineMask", mod_ref, true);
            }
            T::Eyebrow => {
                self.card.custom.face.eyebrow_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("eyebrowId"));
                set_tex(self, "eyebrow", 406, id, "EyebrowTex", mod_ref, false);
            }
            T::EyelineUp => {
                self.card.custom.face.eyeline_up_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("eyelineUpId"));
                set_tex(self, "eyeline_up", 412, id, "EyelineUpTex", mod_ref.clone(), false);
                set_tex(self, "eyeline_shadow", 412, id, "EyelineShadowTex", mod_ref, false);
            }
            T::EyelineDown => {
                self.card.custom.face.eyeline_down_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("eyelineDownId"));
                set_tex(self, "eyeline_down", 413, id, "EyelineDownTex", mod_ref, false);
            }
            T::Sclera => {
                self.card.custom.face.white_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("whiteId"));
                set_tex(self, "white", 407, id, "EyeWhiteTex", mod_ref, false);
            }
            T::HighlightUp => {
                self.card.custom.face.hl_up_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("hlUpId"));
                set_tex(self, "hl_up", 410, id, "EyeHiUpTex", mod_ref, true);
            }
            T::HighlightDown => {
                self.card.custom.face.hl_down_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("hlDownId"));
                set_tex(self, "hl_down", 411, id, "EyeHiDownTex", mod_ref, true);
            }
            T::EyeType(side) => {
                if side == 0 || side == 1 {
                    self.card.custom.face.pupil[0].id = id;
                    self.card.uar_info.retain(|u| !u.property.ends_with("pupil.0.id"));
                    set_tex(self, "eye_l", 408, id, "EyeTex", mod_ref.clone(), false);
                }
                if side == 0 || side == 2 {
                    self.card.custom.face.pupil[1].id = id;
                    self.card.uar_info.retain(|u| !u.property.ends_with("pupil.1.id"));
                    set_tex(self, "eye_r", 408, id, "EyeTex", mod_ref, false);
                }
            }
            T::EyeGradient(side) => {
                if side == 0 || side == 1 {
                    self.card.custom.face.pupil[0].grad_mask_id = id;
                    self.card.uar_info.retain(|u| !u.property.ends_with("pupil.0.gradMaskId"));
                    set_tex(self, "eye_grad_l", 409, id, "ColorMaskTex", mod_ref.clone(), false);
                }
                if side == 0 || side == 2 {
                    self.card.custom.face.pupil[1].grad_mask_id = id;
                    self.card.uar_info.retain(|u| !u.property.ends_with("pupil.1.gradMaskId"));
                    set_tex(self, "eye_grad_r", 409, id, "ColorMaskTex", mod_ref, false);
                }
            }
            T::Nose => {
                self.card.custom.face.nose_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("noseId"));
                let clear = id == 4; // cat 414: id 4 is "None"
                if clear && mod_ref.is_none() {
                    if let Some(rig) = &mut self.rig {
                        rig.face_textures.remove("nose");
                    }
                } else {
                    set_tex(self, "nose", 414, id, "NoseTex", mod_ref, false);
                }
            }
            T::LipLine => {
                self.card.custom.face.lip_line_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("lipLineId"));
                set_tex(self, "lip_line", 404, id, "LiplineTex", mod_ref, true);
            }
            T::Mole => {
                self.card.custom.face.mole_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("moleId"));
                set_tex(self, "mole", 415, id, "MoleTex", mod_ref, true);
            }
            T::Eyeshadow => {
                self.card.custom.face.eyeshadow_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("eyeshadowId"));
                set_tex(self, "eyeshadow", 401, id, "EyeshadowTex", mod_ref, true);
            }
            T::Cheek => {
                self.card.custom.face.cheek_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("cheekId"));
                set_tex(self, "cheek", 402, id, "CheekTex", mod_ref, true);
            }
            T::Lip => {
                self.card.custom.face.lip_id = id;
                self.card.uar_info.retain(|u| !u.property.ends_with("lipId"));
                set_tex(self, "lip", 403, id, "LipTex", mod_ref, true);
            }
            T::FacePaint(slot) => {
                let s = slot.min(1);
                self.card.custom.face.paint_id[s] = id;
                let suf = if s == 0 { "paintId.0" } else { "paintId.1" };
                self.card.uar_info.retain(|u| !u.property.ends_with(suf));
                let tex_key = if s == 0 { "face_paint_0" } else { "face_paint_1" };
                set_tex(self, tex_key, 405, id, "PaintTex", mod_ref, true);
            }
        }

        if !self.is_loading_assets {
            self.loaded_card.custom.face = self.card.custom.face.clone();
        }
        self.mesh_dirty = true;
    }

    fn draw_item_picker_window(&mut self, ctx: &egui::Context) {
        let Some(target) = self.item_picker.active_target else {
            return;
        };
        self.item_picker.ensure_loaded(&self.cache_dir);
        let (cur_id, cur_mod) = self.current_picker_item_info(target);
        let (sel, thumb_reqs) = self.item_picker.draw_window(ctx, cur_id, cur_mod.as_deref());
        for tr in thumb_reqs {
            if self.abdata_dir.exists() {
                self.request_seq += 1;
                self.backend
                    .send_texture(self.request_seq, &tr.cache_key, tr.cat_no, tr.item_id, "ThumbTex", tr.mod_ref);
            }
        }
        if let Some(s) = sel {
            self.apply_item_picker_selection(s);
        }
    }

    fn ksox_overlay_path(&self, key: &str) -> Option<String> {
        self.card
            .ksox_coord_cached_paths
            .get(&(self.coord_idx, key.to_string()))
            .or_else(|| self.card.ksox_cached_paths.get(key))
            .cloned()
    }

    fn set_ksox_overlay_paths(&mut self, keys: &[&str], path: Option<String>) {
        for &k in keys {
            if self.eye_overlay_per_outfit {
                if let Some(p) = &path {
                    self.card.ksox_coord_cached_paths.insert((self.coord_idx, k.to_string()), p.clone());
                } else {
                    self.card.ksox_coord_cached_paths.remove(&(self.coord_idx, k.to_string()));
                }
            } else {
                if let Some(p) = &path {
                    self.card.ksox_cached_paths.insert(k.to_string(), p.clone());
                } else {
                    self.card.ksox_cached_paths.remove(k);
                    self.card.ksox_coord_cached_paths.remove(&(self.coord_idx, k.to_string()));
                }
            }
            self.overlay_preview_cache.remove(k);
        }
        if !self.is_loading_assets {
            self.loaded_card.ksox_cached_paths = self.card.ksox_cached_paths.clone();
            self.loaded_card.ksox_coord_cached_paths = self.card.ksox_coord_cached_paths.clone();
        }
        self.mesh_dirty = true;
    }

    fn draw_face_tab(&mut self, ui: &mut egui::Ui) {
        use crate::item_picker::ItemPickerTarget as PT;
        self.ensure_eyeline_catalog_loaded();
        self.item_picker.ensure_loaded(&self.cache_dir);
        ui.label(RichText::new("Face & Eyes Parameters").strong().size(14.5));
        let mut face_changed = false;
        let mut abm_changed = false;
        let mut hair_or_body_changed = false;
        let mut picker_to_open: Option<PT> = None;
        let mut copy_eye_lr: Option<(usize, usize)> = None; // (src, dst)
        let mut overlay_action: Option<(Vec<&'static str>, u8)> = None; // (keys, 0=load, 1=clear, 2=export)

        let adv_color = Color32::from_rgb(245, 200, 100);
        let coord_idx = self.coord_idx;
        let show_adv = self.advanced_chara_edit;
        let active_picker = self.item_picker.active_target;

        // Helper for Koikatsu-style 0..100 integer slider (SliderUnlocker-safe, never clamps out-of-range!) + Reset button
        let draw_kk_shape_slider = |ui: &mut egui::Ui, label: &str, val: &mut f32, default_v: f32| -> bool {
            let mut ch = false;
            let avail = ui.available_width();
            let slider_w = (avail - 210.0).clamp(56.0, 120.0);
            let label_w = (avail - slider_w - 104.0).max(68.0);
            ui.horizontal(|ui| {
                ui.add_sized(
                    [label_w, 18.0],
                    egui::Label::new(RichText::new(label).size(11.5)).truncate(),
                )
                .on_hover_text(label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().slider_width = slider_w;
                    if ui
                        .add(egui::Button::new(RichText::new("Reset").size(10.5)).min_size(egui::vec2(38.0, 18.0)))
                        .clicked()
                    {
                        *val = default_v;
                        ch = true;
                    }
                    let mut pct = (*val * 100.0).round() as i32;
                    let lo = pct.min(0).min(-100);
                    let hi = pct.max(100).max(200);
                    let slider_range = if pct < 0 || pct > 100 { lo..=hi } else { 0..=100 };
                    if ui
                        .add(egui::Slider::new(&mut pct, slider_range).clamping(egui::SliderClamping::Never))
                        .changed()
                    {
                        *val = pct as f32 / 100.0;
                        ch = true;
                    }
                });
            });
            ch
        };

        // Helper for KKABMX yellow-text slider (100 = 1.0, SliderUnlocker-safe) + Reset button
        let draw_abm_single_slider = |ui: &mut egui::Ui,
                                      label: &str,
                                      abm: &mut HashMap<String, Vec<crate::card::AbmBoneModifier>>,
                                      bone: &str,
                                      field: AbmField|
         -> bool {
            let mut cur = get_abm_bone_value(abm, bone, coord_idx, field);
            let mut ch = false;
            let avail = ui.available_width();
            let slider_w = (avail - 210.0).clamp(56.0, 120.0);
            let label_w = (avail - slider_w - 104.0).max(68.0);
            ui.horizontal(|ui| {
                ui.add_sized(
                    [label_w, 18.0],
                    egui::Label::new(RichText::new(label).size(11.5).color(adv_color)).truncate(),
                )
                .on_hover_text(label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().slider_width = slider_w;
                    if ui
                        .add(egui::Button::new(RichText::new("Reset").size(10.5)).min_size(egui::vec2(38.0, 18.0)))
                        .clicked()
                    {
                        cur = 1.0;
                        ch = true;
                    }
                    let mut pct = (cur * 100.0).round() as i32;
                    let lo = pct.min(0);
                    let hi = pct.max(200);
                    let slider_range = if pct < 0 || pct > 200 { lo..=hi } else { 0..=200 };
                    if ui
                        .add(egui::Slider::new(&mut pct, slider_range).clamping(egui::SliderClamping::Never))
                        .changed()
                    {
                        cur = pct as f32 / 100.0;
                        ch = true;
                    }
                });
            });
            if ch {
                set_abm_bone_value(abm, bone, coord_idx, field, cur);
            }
            ch
        };

        let draw_abm_side_row = |ui: &mut egui::Ui, side_map: &mut HashMap<&'static str, u8>, key: &'static str| -> u8 {
            let side = side_map.entry(key).or_insert(0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Side to edit").size(11.0).color(adv_color));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.radio_value(side, 2, "Right");
                    ui.radio_value(side, 1, "Left");
                    ui.radio_value(side, 0, "Both");
                });
            });
            *side
        };

        let draw_abm_pair_slider = |ui: &mut egui::Ui,
                                    label: &str,
                                    abm: &mut HashMap<String, Vec<crate::card::AbmBoneModifier>>,
                                    bone_l: &str,
                                    bone_r: &str,
                                    side: u8,
                                    field: AbmField|
         -> bool {
            let mut cur = get_abm_pair_value(abm, bone_l, bone_r, coord_idx, side, field);
            let mut ch = false;
            let avail = ui.available_width();
            let slider_w = (avail - 210.0).clamp(56.0, 120.0);
            let label_w = (avail - slider_w - 104.0).max(68.0);
            ui.horizontal(|ui| {
                ui.add_sized(
                    [label_w, 18.0],
                    egui::Label::new(RichText::new(label).size(11.5).color(adv_color)).truncate(),
                )
                .on_hover_text(label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().slider_width = slider_w;
                    if ui
                        .add(egui::Button::new(RichText::new("Reset").size(10.5)).min_size(egui::vec2(38.0, 18.0)))
                        .clicked()
                    {
                        cur = 1.0;
                        ch = true;
                    }
                    let mut pct = (cur * 100.0).round() as i32;
                    let lo = pct.min(0);
                    let hi = pct.max(200);
                    let slider_range = if pct < 0 || pct > 200 { lo..=hi } else { 0..=200 };
                    if ui
                        .add(egui::Slider::new(&mut pct, slider_range).clamping(egui::SliderClamping::Never))
                        .changed()
                    {
                        cur = pct as f32 / 100.0;
                        ch = true;
                    }
                });
            });
            if ch {
                set_abm_pair_value(abm, bone_l, bone_r, coord_idx, side, field, cur);
            }
            ch
        };

        // Helper for Koikatsu-style Item Picker button row
        let draw_picker_row = |ui: &mut egui::Ui, label: &str, target: PT, current_name: &str| -> bool {
            let is_open = active_picker == Some(target);
            let mut clicked = false;
            let avail = ui.available_width();
            let btn_w = (avail * 0.48).clamp(105.0, 150.0);
            let label_w = (avail - btn_w - 10.0).max(68.0);
            ui.horizontal(|ui| {
                ui.add_sized(
                    [label_w, 20.0],
                    egui::Label::new(RichText::new(label).size(11.5)).truncate(),
                )
                .on_hover_text(label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let btn = egui::Button::new(
                        RichText::new(format!("{current_name} ▸")).size(11.0).color(if is_open {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(220, 226, 240)
                        }),
                    )
                    .fill(if is_open {
                        Color32::from_rgb(190, 65, 125)
                    } else {
                        Color32::from_rgb(38, 44, 60)
                    })
                    .min_size(egui::vec2(btn_w, 20.0));
                    if ui.add(btn).clicked() {
                        clicked = true;
                    }
                });
            });
            clicked
        };

        let head_lbl = self.item_picker.label_for(100, self.card.custom.face.head_id, None);
        let detail_lbl = self.item_picker.label_for(400, self.card.custom.face.detail_id, None);
        let brow_lbl = self.item_picker.label_for(406, self.card.custom.face.eyebrow_id, None);
        let el_up_lbl = self.item_picker.label_for(412, self.card.custom.face.eyeline_up_id, None);
        let el_dn_lbl = self.item_picker.label_for(413, self.card.custom.face.eyeline_down_id, None);
        let sclera_lbl = self.item_picker.label_for(407, self.card.custom.face.white_id, None);
        let hl_up_lbl = self.item_picker.label_for(410, self.card.custom.face.hl_up_id, None);
        let hl_dn_lbl = self.item_picker.label_for(411, self.card.custom.face.hl_down_id, None);
        let iris_idx = if self.iris_edit_side == 2 { 1 } else { 0 };
        let eye_type_lbl = self.item_picker.label_for(408, self.card.custom.face.pupil[iris_idx].id, None);
        let eye_grad_lbl = self.item_picker.label_for(409, self.card.custom.face.pupil[iris_idx].grad_mask_id, None);
        let nose_lbl = self.item_picker.label_for(414, self.card.custom.face.nose_id, None);
        let lipline_lbl = self.item_picker.label_for(404, self.card.custom.face.lip_line_id, None);
        let mole_lbl = self.item_picker.label_for(415, self.card.custom.face.mole_id, None);
        let eyeshadow_lbl = self.item_picker.label_for(401, self.card.custom.face.eyeshadow_id, None);
        let cheek_lbl = self.item_picker.label_for(402, self.card.custom.face.cheek_id, None);
        let lip_lbl = self.item_picker.label_for(403, self.card.custom.face.lip_id, None);
        let paint0_lbl = self.item_picker.label_for(405, self.card.custom.face.paint_id[0], None);
        let paint1_lbl = self.item_picker.label_for(405, self.card.custom.face.paint_id[1], None);

        // Pre-fetch KSOX overlay paths for section 12
        let eye_over_key = match self.eye_over_side {
            1 => "eyeoverl",
            2 => "eyeoverr",
            _ => "eyeover",
        };
        let eye_under_key = match self.eye_under_side {
            1 => "eyeunderl",
            2 => "eyeunderr",
            _ => "eyeunder",
        };
        let ksox_eye_over_p = self.ksox_overlay_path(eye_over_key).or_else(|| self.ksox_overlay_path("eyeover"));
        let ksox_eye_under_p = self.ksox_overlay_path(eye_under_key).or_else(|| self.ksox_overlay_path("eyeunder"));
        let ksox_lash_p = self.ksox_overlay_path("eyelineover");
        let ksox_brow_p = self.ksox_overlay_path("eyebrowover");

        egui::ScrollArea::vertical().show(ui, |ui| {
            // === 1. General (matches Koikatsu General tab) ===
            draw_icon_collapsing_section(
                ui,
                "General",
                egui::include_image!("../assets/icons/uix/face.svg"),
                None,
                false,
                |ui| {
                    if draw_picker_row(ui, "Face Type", PT::HeadType, &head_lbl) {
                        picker_to_open = Some(PT::HeadType);
                    }
                    if ui
                        .add_sized([ui.available_width().min(260.0), 22.0], egui::Button::new(RichText::new("Reset Face Type To Default Face").size(11.0)))
                        .clicked()
                    {
                        for v in &mut self.card.custom.face.shape_value_face {
                            *v = 0.5;
                        }
                        face_changed = true;
                    }
                    ui.add_space(3.0);
                    for idx in 0..=5 {
                        if let Some(val) = self.card.custom.face.shape_value_face.get_mut(idx) {
                            face_changed |= draw_kk_shape_slider(ui, FACE_SHAPE_NAMES[idx], val, 0.5);
                        }
                    }
                    ui.add_space(4.0);
                    if draw_picker_row(ui, "Face Overlay Type", PT::FaceDetail, &detail_lbl) {
                        picker_to_open = Some(PT::FaceDetail);
                    }
                    face_changed |= draw_kk_shape_slider(
                        ui,
                        "Face Overlay Strength",
                        &mut self.card.custom.face.detail_power,
                        0.0,
                    );
                });

            // === 2. Head (KKABMX — shown only when Advanced chara edit is enabled) ===
            if show_adv {
                draw_icon_collapsing_section(
                    ui,
                    "Head",
                    egui::include_image!("../assets/icons/uix/head.svg"),
                    Some(adv_color),
                    false,
                    |ui| {
                        let abm = &mut self.card.abm_bone_data;
                        abm_changed |= draw_abm_single_slider(ui, "Head Scale", abm, "cf_J_FaceBase", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Head Position", abm, "cf_J_FaceBase", AbmField::Length);
                        abm_changed |= draw_abm_single_slider(ui, "Head + Neck Scale", abm, "cf_s_head", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Upper Head Scale", abm, "cf_J_FaceUp_ty", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Upper Front Head Scale", abm, "cf_J_FaceUp_tz", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Lower Head Scale 1", abm, "cf_J_FaceLow_sx", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Lower Head Scale 2", abm, "cf_J_FaceLow_tz", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Head Collision Scale", abm, "cf_hit_head", AbmField::UniformScale);
                    });
            }

            // === 3. Ears ===
            draw_icon_collapsing_section(
                ui,
                "Ears",
                egui::include_image!("../assets/icons/uix/ear.svg"),
                None,
                false,
                |ui| {
                    for idx in 47..=51 {
                        if let Some(val) = self.card.custom.face.shape_value_face.get_mut(idx) {
                            face_changed |= draw_kk_shape_slider(ui, FACE_SHAPE_NAMES[idx], val, 0.5);
                        }
                    }
                    if show_adv {
                        ui.separator();
                        let s_base = draw_abm_side_row(ui, &mut self.abm_side_sel, "ears_base");
                        abm_changed |= draw_abm_pair_slider(ui, "Ear Scale", &mut self.card.abm_bone_data, "cf_J_EarBase_ry_L", "cf_J_EarBase_ry_R", s_base, AbmField::UniformScale);
                        abm_changed |= draw_abm_pair_slider(ui, "Ear Offset", &mut self.card.abm_bone_data, "cf_J_EarBase_ry_L", "cf_J_EarBase_ry_R", s_base, AbmField::Length);
                        ui.separator();
                        let s_up = draw_abm_side_row(ui, &mut self.abm_side_sel, "ears_up");
                        abm_changed |= draw_abm_pair_slider(ui, "Upper Ear Scale", &mut self.card.abm_bone_data, "cf_J_EarUp_L", "cf_J_EarUp_R", s_up, AbmField::UniformScale);
                        ui.separator();
                        let s_low = draw_abm_side_row(ui, &mut self.abm_side_sel, "ears_low");
                        abm_changed |= draw_abm_pair_slider(ui, "Lower Ear Scale", &mut self.card.abm_bone_data, "cf_J_EarLow_L", "cf_J_EarLow_R", s_low, AbmField::UniformScale);
                    }
                });

            // === 4. Jaw ===
            draw_icon_collapsing_section(
                ui,
                "Jaw",
                egui::include_image!("../assets/icons/uix/chin.svg"),
                None,
                false,
                |ui| {
                    for idx in 6..=13 {
                        if let Some(val) = self.card.custom.face.shape_value_face.get_mut(idx) {
                            face_changed |= draw_kk_shape_slider(ui, FACE_SHAPE_NAMES[idx], val, 0.5);
                        }
                    }
                    if show_adv {
                        ui.separator();
                        let abm = &mut self.card.abm_bone_data;
                        abm_changed |= draw_abm_single_slider(ui, "Jaw Scale", abm, "cf_J_Chin_Base", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Chin Scale", abm, "cf_J_ChinLow", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Chin Tip Scale", abm, "cf_J_ChinTip_Base", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Mouth Cavity Scale", abm, "cf_J_MouthCavity", AbmField::UniformScale);
                    }
                });

            // === 5. Cheeks ===
            draw_icon_collapsing_section(
                ui,
                "Cheeks",
                egui::include_image!("../assets/icons/uix/cheek-blush.svg"),
                None,
                false,
                |ui| {
                    for idx in 14..=18 {
                        if let Some(val) = self.card.custom.face.shape_value_face.get_mut(idx) {
                            face_changed |= draw_kk_shape_slider(ui, FACE_SHAPE_NAMES[idx], val, 0.5);
                        }
                    }
                    face_changed |= draw_kk_shape_slider(
                        ui,
                        "Cheek Gloss",
                        &mut self.card.custom.face.cheek_gloss_power,
                        0.0,
                    );
                    if show_adv {
                        ui.separator();
                        abm_changed |= draw_abm_single_slider(ui, "Cheek Scale", &mut self.card.abm_bone_data, "cf_J_CheekUpBase", AbmField::UniformScale);
                        ui.separator();
                        let s_cb = draw_abm_side_row(ui, &mut self.abm_side_sel, "cheekbone");
                        abm_changed |= draw_abm_pair_slider(ui, "Cheekbone Scale", &mut self.card.abm_bone_data, "cf_J_CheekUp2_L", "cf_J_CheekUp2_R", s_cb, AbmField::UniformScale);
                        ui.separator();
                        let s_uc = draw_abm_side_row(ui, &mut self.abm_side_sel, "cheek_up");
                        abm_changed |= draw_abm_pair_slider(ui, "Upper Cheek Scale", &mut self.card.abm_bone_data, "cf_J_CheekUp_s_L", "cf_J_CheekUp_s_R", s_uc, AbmField::UniformScale);
                        ui.separator();
                        let s_lc = draw_abm_side_row(ui, &mut self.abm_side_sel, "cheek_low");
                        abm_changed |= draw_abm_pair_slider(ui, "Lower Cheek Scale", &mut self.card.abm_bone_data, "cf_J_CheekLow_s_L", "cf_J_CheekLow_s_R", s_lc, AbmField::UniformScale);
                    }
                });

            // === 6. Eyebrows ===
            draw_icon_collapsing_section(
                ui,
                "Eyebrows",
                egui::include_image!("../assets/icons/uix/eyebrow.svg"),
                None,
                false,
                |ui| {
                    for idx in 19..=23 {
                        if let Some(val) = self.card.custom.face.shape_value_face.get_mut(idx) {
                            face_changed |= draw_kk_shape_slider(ui, FACE_SHAPE_NAMES[idx], val, 0.5);
                        }
                    }
                    ui.add_space(4.0);
                    if draw_picker_row(ui, "Eyebrow Type", PT::Eyebrow, &brow_lbl) {
                        picker_to_open = Some(PT::Eyebrow);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Eyebrow Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.eyebrow_color);
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Eyebrows Show Through Hair").size(11.0));
                        face_changed |= ui.radio_value(&mut self.card.custom.face.foreground_eyebrow, 0, "Config").changed();
                        face_changed |= ui.radio_value(&mut self.card.custom.face.foreground_eyebrow, 1, "No").changed();
                        face_changed |= ui.radio_value(&mut self.card.custom.face.foreground_eyebrow, 2, "Yes").changed();
                    });
                    ui.add_space(3.0);
                    let btn_w = ui.available_width().min(260.0);
                    if ui
                        .add_sized([btn_w, 21.0], egui::Button::new(RichText::new("Copy Eyebrow Color To Hair And Pubic Hair").size(10.5)))
                        .clicked()
                    {
                        let col = self.card.custom.face.eyebrow_color;
                        for hp in &mut self.card.custom.hair.parts {
                            hp.base_color = col;
                        }
                        self.card.custom.body.underhair_color = col;
                        hair_or_body_changed = true;
                        face_changed = true;
                    }
                    if ui
                        .add_sized([btn_w, 21.0], egui::Button::new(RichText::new("Copy Hair Color To Eyebrows").size(10.5)))
                        .clicked()
                    {
                        if let Some(hp) = self.card.custom.hair.parts.first() {
                            self.card.custom.face.eyebrow_color = hp.base_color;
                            face_changed = true;
                        }
                    }
                    if ui
                        .add_sized([btn_w, 21.0], egui::Button::new(RichText::new("Copy Pubic Hair Color To Eyebrows").size(10.5)))
                        .clicked()
                    {
                        self.card.custom.face.eyebrow_color = self.card.custom.body.underhair_color;
                        face_changed = true;
                    }
                    if show_adv {
                        ui.separator();
                        let s_bm = draw_abm_side_row(ui, &mut self.abm_side_sel, "brow_main");
                        abm_changed |= draw_abm_pair_slider(ui, "Eyebrow Scale", &mut self.card.abm_bone_data, "cf_J_Mayu_L", "cf_J_Mayu_R", s_bm, AbmField::UniformScale);
                        ui.separator();
                        let s_bi = draw_abm_side_row(ui, &mut self.abm_side_sel, "brow_mid");
                        abm_changed |= draw_abm_pair_slider(ui, "Inner Eyebrow Scale", &mut self.card.abm_bone_data, "cf_J_MayuMid_s_L", "cf_J_MayuMid_s_R", s_bi, AbmField::UniformScale);
                        ui.separator();
                        let s_bo = draw_abm_side_row(ui, &mut self.abm_side_sel, "brow_tip");
                        abm_changed |= draw_abm_pair_slider(ui, "Outer Eyebrow Scale", &mut self.card.abm_bone_data, "cf_J_MayuTip_s_L", "cf_J_MayuTip_s_R", s_bo, AbmField::UniformScale);
                    }
                });

            // === 7. Upper Eyelashes (KKABMX — shown only when Advanced chara edit is enabled) ===
            if show_adv {
                draw_icon_collapsing_section(
                    ui,
                    "Upper Eyelashes",
                    egui::include_image!("../assets/icons/uix/eyelashes.svg"),
                    Some(adv_color),
                    false,
                    |ui| {
                        let pairs = [
                            ("ulash_1", "Upper Eyelashes Scale 1", "cf_J_Eye01_s_L", "cf_J_Eye01_s_R"),
                            ("ulash_2", "Upper Eyelashes Scale 2", "cf_J_Eye02_s_L", "cf_J_Eye02_s_R"),
                            ("ulash_3", "Upper Eyelashes Scale 3", "cf_J_Eye03_s_L", "cf_J_Eye03_s_R"),
                            ("ulash_4", "Upper Eyelashes Scale 4", "cf_J_Eye04_s_L", "cf_J_Eye04_s_R"),
                            ("ulash_5", "Upper Eyelashes Scale 5", "cf_J_Eye05_s_L", "cf_J_Eye05_s_R"),
                        ];
                        for (i, (key, label, bl, br)) in pairs.iter().enumerate() {
                            if i > 0 {
                                ui.separator();
                            }
                            let side = draw_abm_side_row(ui, &mut self.abm_side_sel, key);
                            abm_changed |= draw_abm_pair_slider(ui, label, &mut self.card.abm_bone_data, bl, br, side, AbmField::UniformScale);
                        }
                    });

                // === 8. Lower Eyelashes (KKABMX) ===
                draw_icon_collapsing_section(
                    ui,
                    "Lower Eyelashes",
                    egui::include_image!("../assets/icons/uix/false-eyelashes.svg"),
                    Some(adv_color),
                    false,
                    |ui| {
                        let pairs = [
                            ("llash_1", "Lower Eyelashes Scale 1", "cf_J_Eye06_s_L", "cf_J_Eye06_s_R"),
                            ("llash_2", "Lower Eyelashes Scale 2", "cf_J_Eye07_s_L", "cf_J_Eye07_s_R"),
                            ("llash_3", "Lower Eyelashes Scale 3", "cf_J_Eye08_s_L", "cf_J_Eye08_s_R"),
                        ];
                        for (i, (key, label, bl, br)) in pairs.iter().enumerate() {
                            if i > 0 {
                                ui.separator();
                            }
                            let side = draw_abm_side_row(ui, &mut self.abm_side_sel, key);
                            abm_changed |= draw_abm_pair_slider(ui, label, &mut self.card.abm_bone_data, bl, br, side, AbmField::UniformScale);
                        }
                    });
            }

            // === 9. Eyes (exact match to Koikatsu Eyes tab) ===
            draw_icon_collapsing_section(
                ui,
                "Eyes",
                egui::include_image!("../assets/icons/uix/eye.svg"),
                None,
                true,
                |ui| {
                    for idx in 24..=37 {
                        if let Some(val) = self.card.custom.face.shape_value_face.get_mut(idx) {
                            face_changed |= draw_kk_shape_slider(ui, FACE_SHAPE_NAMES[idx], val, 0.5);
                        }
                    }
                    ui.add_space(4.0);
                    if draw_picker_row(ui, "Upper Eyeliner Type", PT::EyelineUp, &el_up_lbl) {
                        picker_to_open = Some(PT::EyelineUp);
                    }
                    if draw_picker_row(ui, "Lower Eyeliner Type", PT::EyelineDown, &el_dn_lbl) {
                        picker_to_open = Some(PT::EyelineDown);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Eyeliner Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.eyeline_color);
                    });
                    if draw_kk_shape_slider(ui, "Eye Open Max", &mut self.eye_open, 1.0) {
                        self.eye_open = self.eye_open.clamp(0.0, 1.0);
                        self.card.status.eyes_open_max = self.eye_open;
                        face_changed = true;
                    }
                    let mut disable_blink = !self.auto_blink;
                    if ui.checkbox(&mut disable_blink, "Disable Character Blinking").changed() {
                        self.auto_blink = !disable_blink;
                        self.card.status.eyes_blink = self.auto_blink;
                        face_changed = true;
                    }
                });

            // === 10. Eyes 2 (KKABMX — shown only when Advanced chara edit is enabled) ===
            if show_adv {
                draw_icon_collapsing_section(
                    ui,
                    "Eyes 2",
                    egui::include_image!("../assets/icons/uix/eye-cog.svg"),
                    Some(adv_color),
                    false,
                    |ui| {
                        abm_changed |= draw_abm_single_slider(ui, "Both Eyeballs Scale", &mut self.card.abm_bone_data, "cf_J_Eye_tz", AbmField::UniformScale);
                        ui.separator();
                        let s_eb1 = draw_abm_side_row(ui, &mut self.abm_side_sel, "eyeball_1");
                        abm_changed |= draw_abm_pair_slider(ui, "Eyeball Scale 1", &mut self.card.abm_bone_data, "cf_J_Eye_rz_L", "cf_J_Eye_rz_R", s_eb1, AbmField::UniformScale);
                        ui.separator();
                        let s_eb2 = draw_abm_side_row(ui, &mut self.abm_side_sel, "eyeball_2");
                        abm_changed |= draw_abm_pair_slider(ui, "Eyeball Scale 2", &mut self.card.abm_bone_data, "cf_J_Eye_tx_L", "cf_J_Eye_tx_R", s_eb2, AbmField::UniformScale);
                    });
            }

            // === 11. Iris (matches 11iris.png) ===
            draw_icon_collapsing_section(
                ui,
                "Iris",
                egui::include_image!("../assets/icons/uix/pupil-response.svg"),
                None,
                false,
                |ui| {
                    if draw_picker_row(ui, "Sclera Type", PT::Sclera, &sclera_lbl) {
                        picker_to_open = Some(PT::Sclera);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Color of Eye Whites 1").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.white_base_color);
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Color of Eye Whites 2").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.white_sub_color);
                    });
                    ui.separator();
                    if draw_picker_row(ui, "Upper Highlight Type", PT::HighlightUp, &hl_up_lbl) {
                        picker_to_open = Some(PT::HighlightUp);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Upper Highlight Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.hl_up_color);
                    });
                    if draw_picker_row(ui, "Lower Highlight Type", PT::HighlightDown, &hl_dn_lbl) {
                        picker_to_open = Some(PT::HighlightDown);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Lower Highlight Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.hl_down_color);
                    });
                    face_changed |= draw_kk_shape_slider(ui, "Upper Highlight Vertical", &mut self.card.custom.face.hl_up_y, 0.5);
                    face_changed |= draw_kk_shape_slider(ui, "Lower Highlight Vertical", &mut self.card.custom.face.hl_down_y, 0.5);
                    ui.separator();
                    face_changed |= draw_kk_shape_slider(ui, "Iris Spacing", &mut self.card.custom.face.pupil_x, 0.5);
                    face_changed |= draw_kk_shape_slider(ui, "Iris Vertical Position", &mut self.card.custom.face.pupil_y, 0.5);
                    face_changed |= draw_kk_shape_slider(ui, "Iris Width", &mut self.card.custom.face.pupil_width, 0.5);
                    face_changed |= draw_kk_shape_slider(ui, "Iris Height", &mut self.card.custom.face.pupil_height, 0.5);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Irises Show Through Hair").size(11.0));
                        face_changed |= ui.radio_value(&mut self.card.custom.face.foreground_eyes, 0, "Config").changed();
                        face_changed |= ui.radio_value(&mut self.card.custom.face.foreground_eyes, 1, "No").changed();
                        face_changed |= ui.radio_value(&mut self.card.custom.face.foreground_eyes, 2, "Yes").changed();
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Eye To Edit").size(11.0));
                        ui.radio_value(&mut self.iris_edit_side, 0, "Both");
                        ui.radio_value(&mut self.iris_edit_side, 1, "Left");
                        ui.radio_value(&mut self.iris_edit_side, 2, "Right");
                    });
                    let side = self.iris_edit_side;
                    if draw_picker_row(ui, "Eye Type", PT::EyeType(side), &eye_type_lbl) {
                        picker_to_open = Some(PT::EyeType(side));
                    }
                    let mut c1 = self.card.custom.face.pupil[iris_idx].base_color;
                    let mut c2 = self.card.custom.face.pupil[iris_idx].sub_color;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Iris Color 1").size(11.5));
                        if edit_srgb_rgba(ui, &mut c1) {
                            if side == 0 || side == 1 {
                                self.card.custom.face.pupil[0].base_color = c1;
                            }
                            if side == 0 || side == 2 {
                                self.card.custom.face.pupil[1].base_color = c1;
                            }
                            face_changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Iris Color 2").size(11.5));
                        if edit_srgb_rgba(ui, &mut c2) {
                            if side == 0 || side == 1 {
                                self.card.custom.face.pupil[0].sub_color = c2;
                            }
                            if side == 0 || side == 2 {
                                self.card.custom.face.pupil[1].sub_color = c2;
                            }
                            face_changed = true;
                        }
                    });
                    if draw_picker_row(ui, "Eye Gradient Type", PT::EyeGradient(side), &eye_grad_lbl) {
                        picker_to_open = Some(PT::EyeGradient(side));
                    }
                    let mut gb = self.card.custom.face.pupil[iris_idx].grad_blend;
                    if draw_kk_shape_slider(ui, "Eye Gradient Strength", &mut gb, 0.5) {
                        if side == 0 || side == 1 {
                            self.card.custom.face.pupil[0].grad_blend = gb;
                        }
                        if side == 0 || side == 2 {
                            self.card.custom.face.pupil[1].grad_blend = gb;
                        }
                        face_changed = true;
                    }
                    let mut go = self.card.custom.face.pupil[iris_idx].grad_offset_y;
                    if draw_kk_shape_slider(ui, "Eye Gradient Vertical", &mut go, 0.5) {
                        if side == 0 || side == 1 {
                            self.card.custom.face.pupil[0].grad_offset_y = go;
                        }
                        if side == 0 || side == 2 {
                            self.card.custom.face.pupil[1].grad_offset_y = go;
                        }
                        face_changed = true;
                    }
                    let mut gs = self.card.custom.face.pupil[iris_idx].grad_scale;
                    if draw_kk_shape_slider(ui, "Eye Gradient Size", &mut gs, 0.5) {
                        if side == 0 || side == 1 {
                            self.card.custom.face.pupil[0].grad_scale = gs;
                        }
                        if side == 0 || side == 2 {
                            self.card.custom.face.pupil[1].grad_scale = gs;
                        }
                        face_changed = true;
                    }
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Copy Left Eye To Right").size(10.5)).clicked() {
                            copy_eye_lr = Some((0, 1));
                        }
                        if ui.button(RichText::new("Copy Right Eye To Left").size(10.5)).clicked() {
                            copy_eye_lr = Some((1, 0));
                        }
                    });
                });

            // === 12. Eye Overlays (matches 12eyeoverlay.png & 12eyeoverlay-2.png) ===
            draw_icon_collapsing_section(
                ui,
                "Eye Overlays",
                egui::include_image!("../assets/icons/uix/layers.svg"),
                None,
                false,
                |ui| {
                    ui.checkbox(&mut self.eye_overlay_per_outfit, "Use different overlays per outfit");
                    ui.separator();

                    let draw_overlay_slot = |ui: &mut egui::Ui,
                                             title: &str,
                                             cur_path: Option<&str>,
                                             keys: Vec<&'static str>,
                                             action_out: &mut Option<(Vec<&'static str>, u8)>| {
                        ui.label(RichText::new(title).size(11.0).strong());
                        let status_txt = cur_path
                            .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
                            .unwrap_or("None");
                        ui.label(RichText::new(format!("Texture: {status_txt}")).size(10.0).color(Color32::from_rgb(160, 172, 195)));
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Load new texture").size(10.5)).clicked() {
                                *action_out = Some((keys.clone(), 0));
                            }
                            if ui.add_enabled(cur_path.is_some(), egui::Button::new(RichText::new("Clear").size(10.5))).clicked() {
                                *action_out = Some((keys.clone(), 1));
                            }
                            if ui.add_enabled(cur_path.is_some(), egui::Button::new(RichText::new("Export").size(10.5))).clicked() {
                                *action_out = Some((keys, 2));
                            }
                        });
                    };

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Eye to edit").size(11.0));
                        ui.radio_value(&mut self.eye_over_side, 0, "Both");
                        ui.radio_value(&mut self.eye_over_side, 1, "Left");
                        ui.radio_value(&mut self.eye_over_side, 2, "Right");
                    });
                    let over_keys = match self.eye_over_side {
                        1 => vec!["eyeoverl"],
                        2 => vec!["eyeoverr"],
                        _ => vec!["eyeover", "eyeoverl", "eyeoverr"],
                    };
                    draw_overlay_slot(
                        ui,
                        "Iris overlay texture (On top of original iris)",
                        ksox_eye_over_p.as_deref(),
                        over_keys,
                        &mut overlay_action,
                    );
                    ui.separator();

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Eye to edit").size(11.0));
                        ui.radio_value(&mut self.eye_under_side, 0, "Both");
                        ui.radio_value(&mut self.eye_under_side, 1, "Left");
                        ui.radio_value(&mut self.eye_under_side, 2, "Right");
                    });
                    let under_keys = match self.eye_under_side {
                        1 => vec!["eyeunderl"],
                        2 => vec!["eyeunderr"],
                        _ => vec!["eyeunder", "eyeunderl", "eyeunderr"],
                    };
                    draw_overlay_slot(
                        ui,
                        "Iris underlay texture (Before coloring and effects)",
                        ksox_eye_under_p.as_deref(),
                        under_keys,
                        &mut overlay_action,
                    );
                    ui.separator();
                    draw_overlay_slot(
                        ui,
                        "Eyelashes override texture",
                        ksox_lash_p.as_deref(),
                        vec!["eyelineover"],
                        &mut overlay_action,
                    );
                    ui.separator();
                    draw_overlay_slot(
                        ui,
                        "Eyebrow override texture",
                        ksox_brow_p.as_deref(),
                        vec!["eyebrowover"],
                        &mut overlay_action,
                    );
                });

            // === 13. Nose (matches 13nose.png) ===
            draw_icon_collapsing_section(
                ui,
                "Nose",
                egui::include_image!("../assets/icons/uix/nose.svg"),
                None,
                false,
                |ui| {
                    for idx in 38..=40 {
                        if let Some(val) = self.card.custom.face.shape_value_face.get_mut(idx) {
                            face_changed |= draw_kk_shape_slider(ui, FACE_SHAPE_NAMES[idx], val, 0.5);
                        }
                    }
                    ui.add_space(4.0);
                    if draw_picker_row(ui, "Nose Type", PT::Nose, &nose_lbl) {
                        picker_to_open = Some(PT::Nose);
                    }
                    if show_adv {
                        ui.separator();
                        let abm = &mut self.card.abm_bone_data;
                        abm_changed |= draw_abm_single_slider(ui, "Nose Scale", abm, "cf_J_NoseBase_rx", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Nose Tip Scale", abm, "cf_J_Nose_tip", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Nose Bridge Scale 1", abm, "cf_J_NoseBridge_rx", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Nose Bridge Scale 2", abm, "cf_J_NoseBridge_ty", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Glasses Accessory Scale", abm, "cf_J_megane_rx_ear", AbmField::UniformScale);
                    }
                });

            // === 14. Mouth (matches 14mouth.png) ===
            draw_icon_collapsing_section(
                ui,
                "Mouth",
                egui::include_image!("../assets/icons/uix/mouth.svg"),
                None,
                false,
                |ui| {
                    let mp_idx = (self.mouth_ptn.max(0) as usize).min(crate::rig::MOUTH_PATTERNS.len() - 1);
                    let mp_label = format!("{mp_idx:02}: {}", crate::rig::MOUTH_PATTERNS[mp_idx].name);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Mouth Pattern").size(11.5));
                        egui::ComboBox::from_id_salt("face_mouth_ptn_combo")
                            .selected_text(mp_label)
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                for (i, mp) in crate::rig::MOUTH_PATTERNS.iter().enumerate() {
                                    let lbl = format!("{i:02}: {}", mp.name);
                                    if ui.selectable_value(&mut self.mouth_ptn, i as i32, lbl).changed() {
                                        self.card.status.mouth_ptn = self.mouth_ptn;
                                        face_changed = true;
                                    }
                                }
                            });
                    });
                    face_changed |= draw_kk_shape_slider(ui, "Mouth Open", &mut self.mouth_open, 0.0);
                    self.mouth_open = self.mouth_open.clamp(0.0, 1.0);
                    self.card.status.mouth_open_max = self.mouth_open;
                    ui.separator();
                    for idx in 41..=46 {
                        if let Some(val) = self.card.custom.face.shape_value_face.get_mut(idx) {
                            face_changed |= draw_kk_shape_slider(ui, FACE_SHAPE_NAMES[idx], val, 0.5);
                        }
                    }
                    ui.add_space(4.0);
                    if draw_picker_row(ui, "Lip Line Type", PT::LipLine, &lipline_lbl) {
                        picker_to_open = Some(PT::LipLine);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Lip Line Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.lip_line_color);
                    });
                    face_changed |= draw_kk_shape_slider(ui, "Lip Gloss", &mut self.card.custom.face.lip_gloss_power, 0.0);
                    ui.checkbox(&mut self.card.custom.face.double_tooth, "Enable Fangs")
                        .changed()
                        .then(|| face_changed = true);
                });

            // === 15. Mouth 2 (KKABMX — shown only when Advanced chara edit is enabled) ===
            if show_adv {
                draw_icon_collapsing_section(
                    ui,
                    "Mouth 2",
                    egui::include_image!("../assets/icons/uix/lips.svg"),
                    Some(adv_color),
                    false,
                    |ui| {
                        abm_changed |= draw_abm_single_slider(ui, "Mouth Scale 1", &mut self.card.abm_bone_data, "cf_J_MouthBase_rx", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Mouth Scale 2", &mut self.card.abm_bone_data, "cf_J_MouthBase_ty", AbmField::UniformScale);
                        ui.separator();
                        let s_ms = draw_abm_side_row(ui, &mut self.abm_side_sel, "mouth_side");
                        abm_changed |= draw_abm_pair_slider(ui, "Mouth Side Scale", &mut self.card.abm_bone_data, "cf_J_Mouth_L", "cf_J_Mouth_R", s_ms, AbmField::UniformScale);
                        ui.separator();
                        abm_changed |= draw_abm_single_slider(ui, "Upper Lip Scale", &mut self.card.abm_bone_data, "cf_J_Mouthup", AbmField::UniformScale);
                        abm_changed |= draw_abm_single_slider(ui, "Lower Lip Scale", &mut self.card.abm_bone_data, "cf_J_MouthLow", AbmField::UniformScale);
                    });
            }

            // === 16. Mole (matches 16mole.png) ===
            draw_icon_collapsing_section(
                ui,
                "Mole",
                egui::include_image!("../assets/icons/uix/face-freckles.svg"),
                None,
                false,
                |ui| {
                    if draw_picker_row(ui, "Mole Type", PT::Mole, &mole_lbl) {
                        picker_to_open = Some(PT::Mole);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Mole Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.mole_color);
                    });
                    face_changed |= draw_kk_shape_slider(ui, "Mole Horizontal Position", &mut self.card.custom.face.mole_layout[0], 0.5);
                    face_changed |= draw_kk_shape_slider(ui, "Mole Vertical Position", &mut self.card.custom.face.mole_layout[1], 0.4);
                    face_changed |= draw_kk_shape_slider(ui, "Mole Size", &mut self.card.custom.face.mole_layout[3], 0.5);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Presets:").size(10.5));
                        for (lbl, x, y, s) in [
                            ("Under Eye L", 0.34f32, 0.52f32, 0.25f32),
                            ("Under Eye R", 0.66, 0.52, 0.25),
                            ("Cheek L", 0.30, 0.42, 0.25),
                            ("Cheek R", 0.70, 0.42, 0.25),
                            ("Near Lip", 0.60, 0.28, 0.25),
                        ] {
                            if ui.small_button(lbl).clicked() {
                                self.card.custom.face.mole_layout = [x, y, 0.0, s];
                                face_changed = true;
                            }
                        }
                    });
                });

            // === 17. Makeup (matches 17makeup.png) ===
            draw_icon_collapsing_section(
                ui,
                "Makeup",
                egui::include_image!("../assets/icons/uix/blush.svg"),
                None,
                false,
                |ui| {
                    if draw_picker_row(ui, "Eyeshadow Type", PT::Eyeshadow, &eyeshadow_lbl) {
                        picker_to_open = Some(PT::Eyeshadow);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Eye Shadow Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.eyeshadow_color);
                    });
                    ui.separator();
                    if draw_picker_row(ui, "Cheek Type", PT::Cheek, &cheek_lbl) {
                        picker_to_open = Some(PT::Cheek);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Cheek Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.cheek_color);
                    });
                    ui.separator();
                    if draw_picker_row(ui, "Lip Type", PT::Lip, &lip_lbl) {
                        picker_to_open = Some(PT::Lip);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Lip Color").size(11.5));
                        face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.lip_color);
                    });
                    for slot in 0..2 {
                        ui.separator();
                        let num = if slot == 0 { "01" } else { "02" };
                        let plbl = if slot == 0 { &paint0_lbl } else { &paint1_lbl };
                        if draw_picker_row(ui, &format!("Paint Type {num}"), PT::FacePaint(slot), plbl) {
                            picker_to_open = Some(PT::FacePaint(slot));
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Paint Color {num}")).size(11.5));
                            face_changed |= edit_srgb_rgba(ui, &mut self.card.custom.face.paint_color[slot]);
                        });
                        face_changed |= draw_kk_shape_slider(ui, &format!("Horizontal Position {num}"), &mut self.card.custom.face.paint_layout[slot][0], 0.5);
                        face_changed |= draw_kk_shape_slider(ui, &format!("Vertical Position {num}"), &mut self.card.custom.face.paint_layout[slot][1], 0.5);
                        face_changed |= draw_kk_shape_slider(ui, &format!("Rotate {num}"), &mut self.card.custom.face.paint_layout[slot][2], 0.5);
                        face_changed |= draw_kk_shape_slider(ui, &format!("Size {num}"), &mut self.card.custom.face.paint_layout[slot][3], 0.5);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("Preset Positions {num}:")).size(10.5));
                            for (pid, pname) in [
                                (0i32, "Cheek R"),
                                (1, "Cheek L"),
                                (2, "Forehead"),
                                (3, "Nose"),
                                (4, "Chin"),
                                (5, "Full"),
                            ] {
                                if ui.selectable_label(self.card.custom.face.paint_layout_id[slot] == pid, pname).clicked() {
                                    self.card.custom.face.paint_layout_id[slot] = pid;
                                    self.card.custom.face.paint_layout[slot] = [0.5, 0.5, 0.5, 0.5];
                                    face_changed = true;
                                }
                            }
                        });
                    }
                });
        });

        if let Some(target) = picker_to_open {
            self.item_picker.open(target);
        }

        if let Some((src, dst)) = copy_eye_lr {
            self.card.custom.face.pupil[dst] = self.card.custom.face.pupil[src].clone();
            if let Some(rig) = &mut self.rig {
                let (sk, dk) = if src == 0 { ("eye_l", "eye_r") } else { ("eye_r", "eye_l") };
                if let Some(p) = rig.face_textures.get(sk).cloned() {
                    rig.face_textures.insert(dk.to_string(), p);
                }
                let (sg, dg) = if src == 0 { ("eye_grad_l", "eye_grad_r") } else { ("eye_grad_r", "eye_grad_l") };
                if let Some(p) = rig.face_textures.get(sg).cloned() {
                    rig.face_textures.insert(dg.to_string(), p);
                }
            }
            face_changed = true;
        }

        if let Some((keys, act)) = overlay_action {
            match act {
                0 => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("PNG Image", &["png"])
                        .pick_file()
                    {
                        self.set_ksox_overlay_paths(&keys, Some(path.to_string_lossy().into_owned()));
                    }
                }
                1 => {
                    self.set_ksox_overlay_paths(&keys, None);
                }
                2 => {
                    let existing = keys.iter().find_map(|k| self.ksox_overlay_path(k));
                    if let Some(src) = existing {
                        if let Some(dst) = rfd::FileDialog::new()
                            .add_filter("PNG Image", &["png"])
                            .set_file_name("overlay.png")
                            .save_file()
                        {
                            let _ = std::fs::copy(&src, &dst);
                        }
                    }
                }
                _ => {}
            }
        }

        if face_changed || abm_changed || hair_or_body_changed {
            if !self.is_loading_assets {
                self.loaded_card.custom.face = self.card.custom.face.clone();
                self.loaded_card.status.eyes_open_max = self.card.status.eyes_open_max;
                self.loaded_card.status.eyes_blink = self.card.status.eyes_blink;
                if abm_changed {
                    self.loaded_card.abm_bone_data = self.card.abm_bone_data.clone();
                }
                if hair_or_body_changed {
                    self.loaded_card.custom.hair = self.card.custom.hair.clone();
                    self.loaded_card.custom.body = self.card.custom.body.clone();
                }
            }
            self.mesh_dirty = true;
        }
    }

    fn draw_body_tab(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Body Parameters").strong().size(14.5));
        let mut changed = false;
        let mut nip_tex_changed = false;
        ui.horizontal(|ui| {
            ui.label("Skin Main:");
            changed |= edit_srgb_rgba(ui, &mut self.card.custom.body.skin_main_color);
            ui.label("Shadow:");
            changed |= edit_srgb_rgba(ui, &mut self.card.custom.body.skin_sub_color);
        });
        if !self.available_uncensors.is_empty() {
            let mut uncensor_changed = false;
            ui.horizontal(|ui| {
                ui.label("Uncensor Body:");
                let cur_label = match self.uncensor_override.as_deref() {
                    None => {
                        if let Some(cg) = &self.card.uncensor_body_guid {
                            self.available_uncensors
                                .iter()
                                .find(|u| u.guid.eq_ignore_ascii_case(cg))
                                .map(|u| format!("Auto ({})", u.name))
                                .unwrap_or_else(|| "Auto (Default)".to_string())
                        } else {
                            "Auto (Default)".to_string()
                        }
                    }
                    Some("vanilla") => "Vanilla (Censored)".to_string(),
                    Some(g) => self
                        .available_uncensors
                        .iter()
                        .find(|u| u.guid == g)
                        .map(|u| u.name.clone())
                        .unwrap_or_else(|| g.to_string()),
                };
                egui::ComboBox::from_id_salt("body_uncensor_combo")
                    .selected_text(cur_label)
                    .width(155.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_value(&mut self.uncensor_override, None, "Auto (Card / Default)").changed() {
                            uncensor_changed = true;
                        }
                        if ui
                            .selectable_value(
                                &mut self.uncensor_override,
                                Some("vanilla".to_string()),
                                "Vanilla (Censored)",
                            )
                            .changed()
                        {
                            uncensor_changed = true;
                        }
                        for u in &self.available_uncensors {
                            if ui
                                .selectable_value(&mut self.uncensor_override, Some(u.guid.clone()), &u.name)
                                .changed()
                            {
                                uncensor_changed = true;
                            }
                        }
                    });
            });
            if uncensor_changed {
                self.trigger_backend_extract();
            }
        }
        ui.add_space(4.0);
        ui.group(|ui| {
            ui.label(RichText::new("Nipples & Bust Physics").strong().size(12.5));
            ui.horizontal(|ui| {
                ui.label("Nip Type:");
                let nip_names = [
                    "Type 1", "Type 2", "Type 3", "Type 4", "Type 5", "Type 6", "Type 7",
                ];
                let cur = nip_names
                    .get(self.card.custom.body.nip_id.clamp(0, 6) as usize)
                    .copied()
                    .unwrap_or("Type 1");
                egui::ComboBox::from_id_salt("nip_type_combo")
                    .selected_text(cur)
                    .width(96.0)
                    .show_ui(ui, |ui| {
                        for (idx, lbl) in nip_names.iter().enumerate() {
                            if ui.selectable_value(&mut self.card.custom.body.nip_id, idx as i32, *lbl).changed() {
                                nip_tex_changed = true;
                                changed = true;
                            }
                        }
                    });
                ui.label("Color:");
                changed |= edit_srgb_rgba(ui, &mut self.card.custom.body.nip_color);
            });
            changed |= ui.add(egui::Slider::new(&mut self.card.custom.body.areola_size, 0.0..=1.0).text("Areola Size")).changed();
            changed |= ui.add(egui::Slider::new(&mut self.card.custom.body.nip_gloss_power, 0.0..=1.0).text("Nip Gloss")).changed();
            changed |= ui.add(egui::Slider::new(&mut self.card.custom.body.bust_softness, 0.0..=1.0).text("Bust Softness")).changed();
            changed |= ui.add(egui::Slider::new(&mut self.card.custom.body.bust_weight, 0.0..=1.0).text("Bust Weight")).changed();
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (idx, name) in BODY_SHAPE_NAMES.iter().enumerate() {
                if let Some(val) = self.card.custom.body.shape_value_body.get_mut(idx) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(*name).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let range = if *val < 0.0 || *val > 1.0 {
                                val.min(-1.0)..=val.max(2.0)
                            } else {
                                0.0..=1.0
                            };
                            changed |= ui.add(egui::Slider::new(val, range).fixed_decimals(2)).changed();
                        });
                    });
                }
            }
        });
        if changed {
            if !self.is_loading_assets {
                self.loaded_card.custom.body = self.card.custom.body.clone();
                if let Some(rig) = &self.rig {
                    let (head_y, height_ratio) = rig.estimate_character_metrics(&self.loaded_card, self.loaded_coord_idx);
                    self.char_head_y = head_y;
                    self.char_height_ratio = height_ratio;
                }
            }
            self.mesh_dirty = true;
        }
        if nip_tex_changed {
            if self.abdata_dir.exists() && self.rig.is_some() {
                self.request_seq += 1;
                let nid = self.card.custom.body.nip_id;
                let mod_ref = self
                    .card
                    .uar_info
                    .iter()
                    .find(|u| u.property == "ChaFileBody.nipId" || u.property.ends_with("ChaFileBody.nipId"))
                    .map(|u| crate::backend::ModSlotRef {
                        mod_id: u.mod_id.clone(),
                        slot: u.slot,
                        category: u.category_no,
                    });
                self.backend.send_texture(self.request_seq, "nip", 423, nid, "NipTex", mod_ref);
            } else {
                self.trigger_backend_extract();
            }
        }
    }

    fn draw_hair_tab(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Hair Style & Colors").strong().size(14.5));
        ui.separator();
        let part_names = ["Back Hair", "Front Hair", "Side Hair", "Extension"];
        let mut changed = false;
        for (i, hp) in self.card.custom.hair.parts.iter_mut().enumerate() {
            let label = part_names.get(i).copied().unwrap_or("Hair");
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{label} (ID: {})", hp.id)).strong());
                });
                ui.horizontal(|ui| {
                    ui.label("Base:");
                    changed |= edit_srgb_rgba(ui, &mut hp.base_color);
                    ui.label("Root:");
                    changed |= edit_srgb_rgba(ui, &mut hp.start_color);
                    ui.label("Tip:");
                    changed |= edit_srgb_rgba(ui, &mut hp.end_color);
                });
                changed |= ui.add(egui::Slider::new(&mut hp.length, 0.0..=1.0).text("Length")).changed();
            });
        }
        if changed {
            if !self.is_loading_assets {
                self.loaded_card.custom.hair = self.card.custom.hair.clone();
            }
            self.mesh_dirty = true;
        }
    }

    fn draw_outfit_tab(&mut self, ui: &mut egui::Ui) {
        let cname = COORDINATE_NAMES.get(self.coord_idx).copied().unwrap_or("Outfit");
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Outfit — {cname}")).strong().size(14.5));
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Shoes:").size(12.0).color(Color32::from_rgb(165, 175, 198)));
            let mut st = self.shoes_type;
            ui.selectable_value(&mut st, 0, "Indoors");
            ui.selectable_value(&mut st, 1, "Outdoors");
            if st != self.shoes_type {
                self.set_shoes_type(st);
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Copy Clothes...").clicked() {
                self.open_copy_clothes_modal();
            }
            if ui.button("Copy Accessories...").clicked() {
                self.open_copy_accessories_modal();
            }
        });
        ui.separator();
        let mut changed = false;
        let mut requested_shoes: Option<u8> = None;
        let coord_idx = self.coord_idx;
        let active_shoes_type = self.shoes_type;
        let body_snap = crate::card::PushupBodySliders::from_body_custom(&self.card.custom.body);

        let _ = self.ensure_item_catalog();
        let (cloth_names, sub_names, acc_names) = {
            let cat = self.item_catalog.as_ref().expect("catalog initialized");
            let mut cnames = [const { String::new() }; 9];
            for (slot, dst) in cnames.iter_mut().enumerate() {
                *dst = cat.cloth_name(&self.card, coord_idx, slot);
            }
            let snames = [
                cat.sub_part_name(&self.card, coord_idx, 0),
                cat.sub_part_name(&self.card, coord_idx, 1),
                cat.sub_part_name(&self.card, coord_idx, 2),
            ];
            let acc_len = self
                .card
                .coordinates
                .get(coord_idx)
                .map(|c| c.accessories.len())
                .unwrap_or(0);
            let anames: Vec<String> = (0..acc_len)
                .map(|slot| cat.acc_name(&self.card, coord_idx, slot))
                .collect();
            (cnames, snames, anames)
        };

        // Pushup section (KK_Pushup compatible controls: Type Bra/Top, Enabled, Firmness..Flatten Nipples, Advanced)
        let pushup_status = self
            .rig
            .as_ref()
            .map(|r| r.effective_bust_state(&self.loaded_card, coord_idx, &self.clothes_state, self.shoes_type).active_source)
            .unwrap_or("None");
        egui::CollapsingHeader::new(
            RichText::new(format!("Pushup (Active: {pushup_status})"))
                .strong()
                .size(13.0)
                .color(Color32::from_rgb(255, 130, 185)),
        )
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Type:");
                ui.selectable_value(&mut self.pushup_ui_is_top, false, "Bra");
                ui.selectable_value(&mut self.pushup_ui_is_top, true, "Top");
            });
            let map = if self.pushup_ui_is_top {
                &mut self.card.pushup.top
            } else {
                &mut self.card.pushup.bra
            };
            let cfg = map.entry(coord_idx).or_insert_with(|| {
                let mut d = crate::card::PushupClothConfig::default();
                d.adv = body_snap.clone();
                d
            });
            changed |= ui.checkbox(&mut cfg.enabled, "Enabled").changed();

            let pct_slider = |ui: &mut egui::Ui, label: &str, v: &mut f32, def: f32| -> bool {
                let mut c = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).size(11.8));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Reset").clicked() {
                            *v = def;
                            c = true;
                        }
                        let mut pct = (*v * 100.0).round();
                        if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).fixed_decimals(0)).changed() {
                            *v = (pct / 100.0).clamp(0.0, 1.0);
                            c = true;
                        }
                    });
                });
                c
            };

            changed |= pct_slider(ui, "Firmness", &mut cfg.firmness, 0.90);
            changed |= pct_slider(ui, "Lift", &mut cfg.lift, 0.60);
            changed |= pct_slider(ui, "Push Together", &mut cfg.push_together, 0.55);
            changed |= pct_slider(ui, "Squeeze", &mut cfg.squeeze, 0.60);
            changed |= pct_slider(ui, "Center Nipples", &mut cfg.center_nipples, 0.50);
            changed |= ui.checkbox(&mut cfg.flatten_nipples, "Flatten Nipples").changed();
            ui.separator();
            changed |= ui.checkbox(&mut cfg.use_advanced, "Advanced Mode").changed();
            ui.horizontal(|ui| {
                if ui.button("Copy Body").clicked() {
                    cfg.adv = body_snap.clone();
                    changed = true;
                }
                if ui.button("Copy Basic").clicked() {
                    let mut out = body_snap.clone();
                    out.softness = (body_snap.softness * (1.0 - cfg.firmness * 0.92)).clamp(0.04, 1.0);
                    out.weight = (body_snap.weight * (1.0 - cfg.lift * 0.55)).clamp(0.0, 1.0);
                    out.vertical_position = (body_snap.vertical_position
                        + cfg.lift * (1.0 - body_snap.vertical_position) * 0.32
                        + (cfg.lift - 0.5) * 0.06)
                        .clamp(0.0, 1.0);
                    out.vertical_angle = (body_snap.vertical_angle + (cfg.lift - 0.5) * 0.24).clamp(0.0, 1.0);
                    out.horizontal_angle = (body_snap.horizontal_angle
                        - cfg.push_together * 0.30
                        + (cfg.center_nipples - 0.5) * 0.14)
                        .clamp(0.0, 1.0);
                    out.horizontal_position = (body_snap.horizontal_position - cfg.push_together * 0.28).clamp(0.0, 1.0);
                    out.depth = (body_snap.depth + cfg.squeeze * 0.22).clamp(0.0, 1.0);
                    out.roundness = (body_snap.roundness - cfg.squeeze * 0.15).clamp(0.0, 1.0);
                    if cfg.flatten_nipples {
                        out.areola_depth = out.areola_depth.min(0.15);
                        out.nipple_depth = 0.0;
                    }
                    cfg.adv = out;
                    changed = true;
                }
            });
            if cfg.use_advanced {
                changed |= pct_slider(ui, "Size", &mut cfg.adv.size, body_snap.size);
                changed |= pct_slider(ui, "Vertical Pos", &mut cfg.adv.vertical_position, body_snap.vertical_position);
                changed |= pct_slider(ui, "Horiz Angle", &mut cfg.adv.horizontal_angle, body_snap.horizontal_angle);
                changed |= pct_slider(ui, "Horiz Pos", &mut cfg.adv.horizontal_position, body_snap.horizontal_position);
                changed |= pct_slider(ui, "Vertical Angle", &mut cfg.adv.vertical_angle, body_snap.vertical_angle);
                changed |= pct_slider(ui, "Depth", &mut cfg.adv.depth, body_snap.depth);
                changed |= pct_slider(ui, "Roundness", &mut cfg.adv.roundness, body_snap.roundness);
                changed |= pct_slider(ui, "Softness", &mut cfg.adv.softness, body_snap.softness);
                changed |= pct_slider(ui, "Weight", &mut cfg.adv.weight, body_snap.weight);
                changed |= pct_slider(ui, "Areola Depth", &mut cfg.adv.areola_depth, body_snap.areola_depth);
                changed |= pct_slider(ui, "Nipple Width", &mut cfg.adv.nipple_width, body_snap.nipple_width);
                changed |= pct_slider(ui, "Nipple Depth", &mut cfg.adv.nipple_depth, body_snap.nipple_depth);
            }
        });

        ui.separator();
        if let Some(coord) = self.card.coordinates.get_mut(self.coord_idx) {
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, cp) in coord.parts.iter_mut().enumerate() {
                    let sname = CLOTH_SLOT_NAMES.get(i).copied().unwrap_or("Part");
                    let resolved_name = cloth_names
                        .get(i)
                        .map(|s| s.as_str())
                        .filter(|s| !s.is_empty() && *s != "None");
                    let title = if let Some(rn) = resolved_name {
                        format!("{sname}: {rn}")
                    } else if cp.id > 0 {
                        format!("{sname}: ID {}", cp.id)
                    } else {
                        format!("{sname}: None")
                    };
                    let shoe_slot_type = match i {
                        7 => Some(0u8),
                        8 => Some(1u8),
                        _ => None,
                    };
                    let is_active_shoe = shoe_slot_type == Some(active_shoes_type);
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(title).strong().size(12.5));
                            if let Some(st) = shoe_slot_type {
                                if is_active_shoe {
                                    ui.label(
                                        RichText::new("[Active]")
                                            .strong()
                                            .size(11.0)
                                            .color(Color32::from_rgb(130, 225, 165)),
                                    );
                                } else if ui.small_button("Use").clicked() {
                                    requested_shoes = Some(st);
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                for ci in cp.color_info.iter_mut().take(3).rev() {
                                    changed |= edit_srgb_rgba(ui, &mut ci.base_color);
                                }
                            });
                        });
                        if i == 0 {
                            for (si, lbl) in [(0usize, "Part A"), (1, "Part B"), (2, "Part C")] {
                                let sn = sub_names.get(si).map(|s| s.as_str()).unwrap_or("None");
                                if sn != "None" {
                                    ui.horizontal(|ui| {
                                        ui.add_space(10.0);
                                        ui.label(
                                            RichText::new(format!("{lbl}: {sn}"))
                                                .size(11.3)
                                                .color(Color32::from_rgb(180, 195, 225)),
                                        );
                                        if si == 2 {
                                            if let Some(c3) = cp.color_info.get_mut(3) {
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    changed |= edit_srgb_rgba(ui, &mut c3.base_color);
                                                });
                                            }
                                        }
                                    });
                                }
                            }
                        }
                        for (ci_idx, ci) in cp.color_info.iter_mut().take(3).enumerate() {
                            if ci.pattern > 0 {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("Pat {} #{}", ci_idx + 1, ci.pattern)).size(11.5));
                                    changed |= edit_srgb_rgba(ui, &mut ci.pattern_color);
                                    ui.label(RichText::new("W").size(11.0));
                                    changed |= ui.add(egui::DragValue::new(&mut ci.tiling[0]).speed(0.01).range(0.0..=1.0).fixed_decimals(2)).changed();
                                    ui.label(RichText::new("H").size(11.0));
                                    changed |= ui.add(egui::DragValue::new(&mut ci.tiling[1]).speed(0.01).range(0.0..=1.0).fixed_decimals(2)).changed();
                                });
                            }
                        }
                        if cp.embleme_id > 0 || cp.embleme_id_2 > 0 {
                            ui.label(
                                RichText::new(format!("Emblem: #{} / #{}", cp.embleme_id, cp.embleme_id_2))
                                    .size(11.0)
                                    .color(Color32::from_rgb(160, 175, 205)),
                            );
                        }
                    });
                }
                let active_acc: Vec<_> = coord
                    .accessories
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| a.acc_type > 120 && a.id >= 0)
                    .collect();
                if !active_acc.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Accessories").strong());
                    for (slot, ap) in active_acc {
                        let aname = acc_names
                            .get(slot)
                            .map(|s| s.as_str())
                            .filter(|s| !s.is_empty() && *s != "None");
                        let label = if let Some(an) = aname {
                            format!("{:02}: {an} ({})", slot + 1, ap.parent_key)
                        } else {
                            format!("{:02}: [{}] ID {} ({})", slot + 1, accessory_type_name(ap.acc_type), ap.id, ap.parent_key)
                        };
                        ui.label(RichText::new(label).size(11.8));
                    }
                }
            });
        }
        if let Some(st) = requested_shoes {
            self.set_shoes_type(st);
        }
        if changed {
            if !self.is_loading_assets {
                self.loaded_card.pushup = self.card.pushup.clone();
                self.loaded_card.coordinates = self.card.coordinates.clone();
            }
            self.mesh_dirty = true;
        }
    }

    fn draw_info_tab(&mut self, ui: &mut egui::Ui) {
        let p = &self.card.parameter;
        ui.label(RichText::new("Character Profile").strong().size(14.5));
        ui.separator();
        ui.label(format!("Name: {}", p.full_name()));
        ui.label(format!("Nickname: {}", p.nickname));
        ui.label(format!("Birthday: {}/{}", p.birth_month, p.birth_day));
        let blood = match p.blood_type {
            0 => "A",
            1 => "B",
            2 => "O",
            3 => "AB",
            _ => "Unknown",
        };
        ui.label(format!("Blood Type: {blood}  |  Sex: {}", if p.sex == 0 { "Male" } else { "Female" }));
        ui.label(format!("Personality ID: {}  |  Club ID: {}", p.personality, p.club_activities));
        ui.label(format!("Voice Pitch: {:.2}", p.voice_rate));
        ui.label(format!("Card Format: {} ({})", self.card.marker, self.card.version));
        if !p.attributes.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("Traits:").strong());
            ui.horizontal_wrapped(|ui| {
                for attr in &p.attributes {
                    ui.label(
                        RichText::new(format!(" {attr} "))
                            .background_color(Color32::from_rgb(38, 46, 68))
                            .size(11.5),
                    );
                }
            });
        }
    }

    fn draw_settings_tab(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Assets & Renderer Settings").strong().size(14.5));
        ui.separator();
        ui.label("Koikatsu abdata folder:");
        let mut ab_str = self.abdata_dir.to_string_lossy().into_owned();
        if ui.text_edit_singleline(&mut ab_str).changed() {
            self.abdata_dir = PathBuf::from(ab_str);
        }
        ui.horizontal(|ui| {
            if ui.button("Browse abdata...").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.abdata_dir = dir;
                    if let Some(parent) = self.abdata_dir.parent() {
                        let coord_dir = parent.join("UserData").join("coordinate");
                        if coord_dir.exists()
                            && !self
                                .costume_browser
                                .folders
                                .iter()
                                .any(|(_, p)| CardDatabase::normalize_path_key(p) == CardDatabase::normalize_path_key(&coord_dir))
                        {
                            self.costume_browser.folders.push(("Coordinate".to_string(), coord_dir));
                            self.costume_browser.selected_folder = self.costume_browser.folders.len() - 1;
                            self.scan_browser(CatalogKind::Coordinates);
                        }
                    }
                    self.backend = BackendWorker::spawn(
                        self.python_exe.clone(),
                        self.script_path.clone(),
                        self.abdata_dir.clone(),
                        self.cache_dir.clone(),
                    );
                    self.trigger_backend_extract();
                }
            }
            if ui.button("Reload Assets").clicked() {
                self.backend = BackendWorker::spawn(
                    self.python_exe.clone(),
                    self.script_path.clone(),
                    self.abdata_dir.clone(),
                    self.cache_dir.clone(),
                );
                self.trigger_backend_extract();
            }
        });
        ui.add_space(8.0);
        ui.label("Python executable:");
        ui.text_edit_singleline(&mut self.python_exe);
        ui.add_space(8.0);
        ui.label("Static Background Color:");
        edit_srgb_rgb(ui, &mut self.static_bg_color);
        ui.add_space(8.0);
        ui.checkbox(&mut self.show_camera_presets, "Show Camera 1-5 Overlay");
        ui.add_space(4.0);
        ui.checkbox(
            &mut self.reset_outfit_on_card_switch,
            "Reset to 1st Outfit on Card Switch",
        );
        ui.add_space(4.0);
        ui.checkbox(&mut self.advanced_costumes, "Advanced costumes")
            .on_hover_text("Ask which clothes and accessories to apply when clicking a costume card");
        ui.add_space(4.0);
        ui.checkbox(&mut self.advanced_filters, "Advanced filters")
            .on_hover_text("Show approximate hair/eye color, bust size, clothes & accessories count filters in the Cards Filters panel");
        ui.add_space(4.0);
        ui.checkbox(&mut self.advanced_chara_edit, "Advanced chara edit")
            .on_hover_text("Show advanced ABMX bone scale/offset sliders and extra sections (Head, Upper/Lower Eyelashes, Eyes 2) in the Face editor");
        ui.add_space(4.0);
        if ui
            .checkbox(&mut self.enable_breast_physics, "Enable Breast Physics")
            .changed()
        {
            if !self.enable_breast_physics {
                self.db_solver.reset_breast();
            }
            self.mesh_dirty = true;
        }
        ui.add_space(4.0);
        if ui
            .checkbox(&mut self.config_brow_through_hair, "Eyebrows Show Through Hair (Config)")
            .changed()
        {
            self.mesh_dirty = true;
        }
        if ui
            .checkbox(&mut self.config_eyes_through_hair, "Irises Show Through Hair (Config)")
            .changed()
        {
            self.mesh_dirty = true;
        }
        ui.add_space(4.0);
        if ui
            .checkbox(&mut self.enable_hair_physics, "Enable Hair Soft Physics")
            .changed()
        {
            if !self.enable_hair_physics {
                self.db_solver.reset_hair();
            }
            self.mesh_dirty = true;
        }
        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new("Screenshot & Recording").strong().size(13.0));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Screenshot target:").size(11.5));
            for (target, label) in [
                (ScreenshotTarget::Folder, "Folder"),
                (ScreenshotTarget::Clipboard, "Clipboard"),
                (ScreenshotTarget::Both, "Both"),
            ] {
                let active = self.screenshot_target == target;
                let btn = egui::Button::new(RichText::new(label).size(11.5).color(if active {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(175, 185, 210)
                }))
                .fill(if active {
                    Color32::from_rgb(210, 74, 134)
                } else {
                    Color32::from_rgb(32, 37, 52)
                });
                if ui.add(btn).clicked() {
                    self.screenshot_target = target;
                }
            }
        });
        if ui.small_button("Open Captures Folder").clicked() {
            self.open_captures_folder();
        }
        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new("Config File (Auto-Saved)").strong().size(13.0));
        ui.label(
            RichText::new(self.config_path.to_string_lossy())
                .size(10.5)
                .color(Color32::from_rgb(145, 160, 185)),
        );
        ui.horizontal(|ui| {
            if ui.button("Save Now").clicked() {
                self.save_config_now();
            }
            if ui.button("Reset Defaults").clicked() {
                self.apply_config_defaults();
            }
        });
        if !self.config_status_msg.is_empty() {
            ui.label(
                RichText::new(&self.config_status_msg)
                    .size(10.5)
                    .color(Color32::from_rgb(120, 215, 160)),
            );
        }
    }

    fn draw_right_panel(&mut self, ctx: &egui::Context) {
        if !self.right_panel_open {
            return;
        }
        egui::SidePanel::right("control_panel")
            .exact_width(250.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(18, 21, 31, 242))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(38, 44, 62)))
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(feather_icon(
                            egui::include_image!("../assets/icons/feather/sliders.svg"),
                            14.0,
                            Color32::from_rgb(255, 110, 170),
                        ));
                        ui.label(RichText::new("Control Panel").strong().size(13.5).color(Color32::from_rgb(255, 110, 170)));
                    });
                    ui.separator();

                    // Clothing State Quick Presets + Floating Menu Toggle
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Clothing State").size(12.0).color(Color32::from_rgb(165, 175, 198)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.toggle_value(&mut self.show_cloth_state_menu, "States Menu");
                        });
                    });
                    ui.horizontal(|ui| {
                        let is_clothed = self.clothes_state == [0; 9];
                        let is_under = self.clothes_state[0] == 3
                            && self.clothes_state[1] == 3
                            && self.clothes_state[2] == 0
                            && self.clothes_state[3] == 0;
                        let is_naked = self.clothes_state == [3; 9];
                        if ui.selectable_label(is_clothed, "Clothed").clicked() {
                            self.clothes_state = [0; 9];
                            self.mesh_dirty = true;
                        }
                        if ui.selectable_label(is_under, "Underwear").clicked() {
                            self.clothes_state = [3, 3, 0, 0, 3, 3, 0, 3, 3];
                            self.mesh_dirty = true;
                        }
                        if ui.selectable_label(is_naked, "Naked").clicked() {
                            self.clothes_state = [3; 9];
                            self.mesh_dirty = true;
                        }
                    });
                    if ui.small_button("Pushup Options...").clicked() {
                        self.active_tab = NavTab::Outfit;
                        self.left_panel_open = true;
                    }

                    // Shoe Type
                    ui.label(RichText::new("Displayed Shoe Type").size(12.0).color(Color32::from_rgb(165, 175, 198)));
                    ui.horizontal(|ui| {
                        let mut st = self.shoes_type;
                        ui.selectable_value(&mut st, 0, "Indoors");
                        ui.selectable_value(&mut st, 1, "Outdoors");
                        if st != self.shoes_type {
                            self.set_shoes_type(st);
                        }
                    });

                    // Accessories
                    ui.horizontal(|ui| {
                        ui.add(feather_icon(
                            egui::include_image!("../assets/icons/feather/eye.svg"),
                            12.5,
                            Color32::from_rgb(165, 175, 198),
                        ));
                        ui.label(RichText::new("Show Accessories").size(12.0).color(Color32::from_rgb(165, 175, 198)));
                    });
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut self.show_acc_main, "Main").changed() {
                            self.mesh_dirty = true;
                        }
                        if ui.checkbox(&mut self.show_acc_sub, "Sub").changed() {
                            self.mesh_dirty = true;
                        }
                    });

                    ui.separator();

                    // Expression
                    ui.horizontal(|ui| {
                        ui.add(feather_icon(
                            egui::include_image!("../assets/icons/feather/smile.svg"),
                            12.5,
                            Color32::from_rgb(165, 175, 198),
                        ));
                        ui.label(RichText::new("Expression").size(12.0).color(Color32::from_rgb(165, 175, 198)));
                    });
                    let eye_opts = ["Default", "Smile", "Gentle", "Wink L", "Wink R"];
                    egui::ComboBox::from_label("Eyes")
                        .selected_text(eye_opts.get(self.eyes_ptn as usize).copied().unwrap_or("Default"))
                        .show_ui(ui, |ui| {
                            for (i, n) in eye_opts.iter().enumerate() {
                                if ui.selectable_value(&mut self.eyes_ptn, i as i32, *n).changed() {
                                    self.mesh_dirty = true;
                                }
                            }
                        });

                    if ui.add(egui::Slider::new(&mut self.eye_open, 0.0..=1.0).text("Eye Open")).changed() {
                        self.mesh_dirty = true;
                    }
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.auto_blink, "Auto Blink");
                        if ui.checkbox(&mut self.enable_part_anim, "Ear / Hair Anim").changed() {
                            self.mesh_dirty = true;
                        }
                    });

                    let mp_idx = (self.mouth_ptn.max(0) as usize).min(crate::rig::MOUTH_PATTERNS.len() - 1);
                    let mp_label = format!("{mp_idx:02}: {}", crate::rig::MOUTH_PATTERNS[mp_idx].name);
                    egui::ComboBox::from_label("Mouth")
                        .selected_text(mp_label)
                        .show_ui(ui, |ui| {
                            for (i, mp) in crate::rig::MOUTH_PATTERNS.iter().enumerate() {
                                let lbl = format!("{i:02}: {}", mp.name);
                                if ui.selectable_value(&mut self.mouth_ptn, i as i32, lbl).changed() {
                                    self.card.status.mouth_ptn = self.mouth_ptn;
                                    self.mesh_dirty = true;
                                }
                            }
                        });
                    if ui.add(egui::Slider::new(&mut self.mouth_open, 0.0..=1.0).text("Mouth Open")).changed() {
                        self.card.status.mouth_open_max = self.mouth_open;
                        self.mesh_dirty = true;
                    }

                    ui.separator();

                    // Gaze & Pose
                    let gaze_opts = ["Camera", "Front", "Left", "Right"];
                    egui::ComboBox::from_label("Gaze")
                        .selected_text(gaze_opts[self.gaze_mode])
                        .show_ui(ui, |ui| {
                            for (i, n) in gaze_opts.iter().enumerate() {
                                if ui.selectable_value(&mut self.gaze_mode, i, *n).changed() {
                                    self.mesh_dirty = true;
                                }
                            }
                        });

                    let head_opts = ["Front", "Follow Cam", "Left", "Right"];
                    egui::ComboBox::from_label("Head")
                        .selected_text(head_opts[self.head_dir_mode])
                        .show_ui(ui, |ui| {
                            for (i, n) in head_opts.iter().enumerate() {
                                if ui.selectable_value(&mut self.head_dir_mode, i, *n).changed() {
                                    self.mesh_dirty = true;
                                }
                            }
                        });

                    let pose_opts = ["Standard", "Idle", "Hands on Hips", "Cute Tilt", "T-Pose"];
                    egui::ComboBox::from_label("Pose")
                        .selected_text(pose_opts[self.pose_idx])
                        .show_ui(ui, |ui| {
                            for (i, n) in pose_opts.iter().enumerate() {
                                if ui.selectable_value(&mut self.pose_idx, i, *n).changed() {
                                    self.active_anim = None;
                                    self.active_anim_key = None;
                                    self.active_studio_pose = None;
                                    self.active_pose_path = None;
                                    self.mesh_dirty = true;
                                }
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.animate_pose, "Animate Pose");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let btn = egui::Button::new(
                                RichText::new("Pose Browser")
                                    .size(11.0)
                                    .color(if self.pose_browser_open {
                                        Color32::WHITE
                                    } else {
                                        Color32::from_rgb(255, 165, 205)
                                    }),
                            )
                            .fill(if self.pose_browser_open {
                                Color32::from_rgb(215, 72, 138)
                            } else {
                                Color32::from_rgb(42, 30, 48)
                            })
                            .stroke(Stroke::new(1.0, Color32::from_rgb(215, 72, 138)))
                            .corner_radius(CornerRadius::same(5));
                            if ui
                                .add(btn)
                                .on_hover_text("Open floating multi-column pose & animation picker")
                                .clicked()
                            {
                                self.pose_browser_open = !self.pose_browser_open;
                            }
                        });
                    });

                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(
                        RichText::new("Koikatsu Animations & Studio Poses")
                            .size(11.5)
                            .color(Color32::from_rgb(175, 195, 225)),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.small_button("Expanded...").on_hover_text("Open floating multi-column pose window").clicked() {
                                self.pose_browser_open = true;
                            }
                            if ui.small_button("Refresh").clicked() && self.abdata_dir.exists() {
                                self.anim_catalog_requested = true;
                                self.request_seq += 1;
                                self.backend.send_list_animations(self.request_seq);
                                self.anim_loading_status = "Scanning abdata/UserData...".into();
                            }
                            if ui.small_button("Clear").on_hover_text("Clear active clip / .dat pose").clicked() {
                                self.active_anim = None;
                                self.active_anim_key = None;
                                self.active_studio_pose = None;
                                self.active_pose_path = None;
                                self.pending_anim_seek_norm = None;
                                self.anim_loading_status.clear();
                                self.mesh_dirty = true;
                            }
                        });

                        if !self.anim_loading_status.is_empty() {
                            ui.label(
                                RichText::new(&self.anim_loading_status)
                                    .size(10.5)
                                    .color(Color32::from_rgb(155, 175, 200)),
                            );
                        }

                        ui.horizontal(|ui| {
                            let clips_lbl = format!("Clips ({})", self.anim_catalog.len());
                            let poses_lbl = format!(".dat Poses ({})", self.studio_pose_files.len());
                            if ui.selectable_label(!self.anim_tab_poses, clips_lbl).clicked() {
                                self.anim_tab_poses = false;
                            }
                            if ui.selectable_label(self.anim_tab_poses, poses_lbl).clicked() {
                                self.anim_tab_poses = true;
                            }
                        });

                        let list_frame = egui::Frame::NONE
                            .fill(Color32::from_rgb(20, 24, 34))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(44, 52, 72)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(6, 4));

                        if !self.anim_tab_poses {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Cat:").size(11.0));
                                let cur_cat = self
                                    .anim_categories
                                    .get(self.anim_cat_idx)
                                    .cloned()
                                    .unwrap_or_else(|| "All".to_string());
                                egui::ComboBox::from_id_salt("kk_anim_cat")
                                    .width(172.0)
                                    .height(260.0)
                                    .truncate()
                                    .selected_text(cur_cat)
                                    .show_ui(ui, |ui| {
                                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                        for (i, c) in self.anim_categories.iter().enumerate() {
                                            ui.selectable_value(&mut self.anim_cat_idx, i, c);
                                        }
                                    });
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Filter:").size(11.0));
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.anim_search)
                                        .desired_width(142.0)
                                        .hint_text("Search clip..."),
                                );
                                if !self.anim_search.is_empty() && ui.small_button("×").clicked() {
                                    self.anim_search.clear();
                                }
                            });

                            let sel_cat = self
                                .anim_categories
                                .get(self.anim_cat_idx)
                                .map(String::as_str)
                                .unwrap_or("All");
                            let q_anim = self.anim_search.trim().to_ascii_lowercase();
                            let filtered_anims: Vec<usize> = self
                                .anim_catalog
                                .iter()
                                .enumerate()
                                .filter(|(_, entry)| {
                                    if sel_cat != "All" && entry.category != sel_cat {
                                        return false;
                                    }
                                    if !q_anim.is_empty()
                                        && !entry.name.to_ascii_lowercase().contains(&q_anim)
                                        && !entry.name_raw.to_ascii_lowercase().contains(&q_anim)
                                        && !entry.category.to_ascii_lowercase().contains(&q_anim)
                                        && !entry.clip.to_ascii_lowercase().contains(&q_anim)
                                    {
                                        return false;
                                    }
                                    true
                                })
                                .map(|(i, _)| i)
                                .collect();

                            let mut picked_clip: Option<(String, String)> = None;
                            list_frame.show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                if filtered_anims.is_empty() {
                                    ui.label(
                                        RichText::new(if self.anim_catalog.is_empty() {
                                            "No clips loaded"
                                        } else {
                                            "No matches"
                                        })
                                        .size(11.0)
                                        .color(Color32::from_rgb(130, 140, 160)),
                                    );
                                } else {
                                    let row_h = 20.0;
                                    egui::ScrollArea::vertical()
                                        .id_salt("kk_anim_list_scroll")
                                        .max_height(175.0)
                                        .auto_shrink([false, false])
                                        .show_rows(ui, row_h, filtered_anims.len(), |ui, range| {
                                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                            for &idx in &filtered_anims[range] {
                                                let entry = &self.anim_catalog[idx];
                                                let is_sel = self
                                                    .active_anim_key
                                                    .as_ref()
                                                    .map(|(b, c)| b == &entry.bundle && c == &entry.clip)
                                                    .unwrap_or(false);
                                                let label = if sel_cat == "All" {
                                                    format!("{} · {}", entry.name, entry.category)
                                                } else {
                                                    entry.name.clone()
                                                };
                                                let resp = ui.add_sized(
                                                    [ui.available_width(), row_h - 2.0],
                                                    egui::SelectableLabel::new(
                                                        is_sel,
                                                        RichText::new(label).size(11.0),
                                                    ),
                                                );
                                                if resp.clicked() {
                                                    picked_clip = Some((entry.bundle.clone(), entry.clip.clone()));
                                                }
                                                resp.on_hover_text(format!(
                                                    "{}\n[{}]\n{}: {}",
                                                    entry.name, entry.category, entry.bundle, entry.clip
                                                ));
                                            }
                                        });
                                }
                            });
                            if let Some((b, c)) = picked_clip {
                                self.active_studio_pose = None;
                                self.active_pose_path = None;
                                self.request_anim_entry(&b, &c, None);
                            }

                            if let Some(anim) = self.active_anim.clone() {
                                let dur = anim.duration.max(0.01);
                                ui.horizontal(|ui| {
                                    let play_lbl = if self.anim_playing { "Pause" } else { "Play" };
                                    if ui.small_button(play_lbl).clicked() {
                                        self.anim_playing = !self.anim_playing;
                                        self.mesh_dirty = true;
                                    }
                                    ui.checkbox(&mut self.anim_loop, "Loop");
                                    ui.add(
                                        egui::DragValue::new(&mut self.anim_speed)
                                            .range(0.1..=2.5)
                                            .speed(0.05)
                                            .suffix("x"),
                                    );
                                });
                                if ui
                                    .add(
                                        egui::Slider::new(&mut self.anim_time, 0.0..=dur)
                                            .text(format!("/ {dur:.2}s"))
                                            .fixed_decimals(2),
                                    )
                                    .changed()
                                {
                                    self.mesh_dirty = true;
                                }
                            }
                        } else {
                            ui.horizontal(|ui| {
                                if ui.small_button("Load .dat Pose...").clicked() {
                                    if let Some(p) = rfd::FileDialog::new()
                                        .add_filter("Koikatsu Studio Pose", &["dat"])
                                        .pick_file()
                                    {
                                        self.apply_studio_pose_from_path(&p);
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Filter:").size(11.0));
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.pose_search)
                                        .desired_width(142.0)
                                        .hint_text("Filter .dat pose..."),
                                );
                                if !self.pose_search.is_empty() && ui.small_button("×").clicked() {
                                    self.pose_search.clear();
                                }
                            });
                            let q_pose = self.pose_search.trim().to_ascii_lowercase();
                            let filtered_poses: Vec<usize> = self
                                .studio_pose_files
                                .iter()
                                .enumerate()
                                .filter(|(_, pe)| {
                                    if !q_pose.is_empty()
                                        && !pe.name.to_ascii_lowercase().contains(&q_pose)
                                        && !pe.name_raw.to_ascii_lowercase().contains(&q_pose)
                                        && !pe.folder.to_ascii_lowercase().contains(&q_pose)
                                    {
                                        return false;
                                    }
                                    true
                                })
                                .map(|(i, _)| i)
                                .collect();

                            let mut picked_pose: Option<PathBuf> = None;
                            list_frame.show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                if filtered_poses.is_empty() {
                                    ui.label(
                                        RichText::new(if self.studio_pose_files.is_empty() {
                                            "No .dat poses found"
                                        } else {
                                            "No matches"
                                        })
                                        .size(11.0)
                                        .color(Color32::from_rgb(130, 140, 160)),
                                    );
                                } else {
                                    let row_h = 20.0;
                                    egui::ScrollArea::vertical()
                                        .id_salt("kk_pose_list_scroll")
                                        .max_height(175.0)
                                        .auto_shrink([false, false])
                                        .show_rows(ui, row_h, filtered_poses.len(), |ui, range| {
                                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                            for &idx in &filtered_poses[range] {
                                                let pe = &self.studio_pose_files[idx];
                                                let is_sel = self
                                                    .active_pose_path
                                                    .as_ref()
                                                    .map(|p| p == &pe.path)
                                                    .unwrap_or(false);
                                                let lbl = if pe.folder.is_empty() {
                                                    pe.name.clone()
                                                } else {
                                                    format!("{} · {}", pe.name, pe.folder)
                                                };
                                                let resp = ui.add_sized(
                                                    [ui.available_width(), row_h - 2.0],
                                                    egui::SelectableLabel::new(
                                                        is_sel,
                                                        RichText::new(lbl).size(11.0),
                                                    ),
                                                );
                                                if resp.clicked() {
                                                    picked_pose = Some(PathBuf::from(&pe.path));
                                                }
                                                resp.on_hover_text(if pe.folder.is_empty() {
                                                    pe.name.clone()
                                                } else {
                                                    format!("{}/{}", pe.folder, pe.name)
                                                });
                                            }
                                        });
                                }
                            });
                            if let Some(p) = picked_pose {
                                self.apply_studio_pose_from_path(&p);
                            }
                        }
                    });

                    ui.separator();

                    // Koikatsu Light Settings & Shading
                    ui.horizontal(|ui| {
                        ui.add(feather_icon(
                            egui::include_image!("../assets/icons/feather/sun.svg"),
                            12.5,
                            Color32::from_rgb(165, 175, 198),
                        ));
                        ui.label(RichText::new("Light & Shading").size(12.0).color(Color32::from_rgb(165, 175, 198)));
                    });
                    let shadow_types = [
                        "Soft Linear",
                        "Sharp Cel",
                        "S-Curve",
                        "Deep Banded",
                        "Deep & Smooth",
                        "High-Key Cel",
                        "Flat / None",
                    ];
                    egui::ComboBox::from_label("Shadow Type")
                        .selected_text(shadow_types.get(self.shadow_type).copied().unwrap_or("Deep & Smooth"))
                        .show_ui(ui, |ui| {
                            for (i, n) in shadow_types.iter().enumerate() {
                                ui.selectable_value(&mut self.shadow_type, i, *n);
                            }
                        });
                    ui.add(egui::Slider::new(&mut self.shadow_density, 0.0..=100.0).fixed_decimals(0).text("Shadow Density"));
                    ui.add(egui::Slider::new(&mut self.outline_density, 0.0..=100.0).fixed_decimals(0).text("Outline Density"));
                    ui.add(egui::Slider::new(&mut self.outline_thickness, 0.0..=100.0).fixed_decimals(0).text("Outline Width"));
                    ui.add(egui::Slider::new(&mut self.light_xy[0], -1.6..=1.6).text("Light X"));
                    ui.add(egui::Slider::new(&mut self.light_xy[1], -1.0..=1.2).text("Light Y"));
                    ui.add(egui::Slider::new(&mut self.rim_strength, 0.0..=1.5).text("Rim Light"));
                    if ui
                        .add(egui::Button::image_and_text(
                            feather_icon(
                                egui::include_image!("../assets/icons/feather/rotate-ccw.svg"),
                                12.0,
                                Color32::from_rgb(200, 210, 230),
                            ),
                            RichText::new("Reset Light").size(12.0),
                        ))
                        .clicked()
                    {
                        self.light_xy = [0.60, 0.25];
                        self.shadow_type = 4;
                        self.shadow_density = 74.0;
                        self.outline_density = 100.0;
                        self.outline_thickness = 31.0;
                    }

                    ui.separator();

                    // Background
                    ui.horizontal(|ui| {
                        ui.add(feather_icon(
                            egui::include_image!("../assets/icons/feather/image.svg"),
                            12.5,
                            Color32::from_rgb(165, 175, 198),
                        ));
                        ui.label(RichText::new("Background").size(12.0).color(Color32::from_rgb(165, 175, 198)));
                    });
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.bg_mode, BgMode::Image, "Image");
                        ui.radio_value(&mut self.bg_mode, BgMode::Static, "Static");
                    });
                    if self.bg_mode == BgMode::Image && !self.bg_paths.is_empty() {
                        ui.horizontal(|ui| {
                            if ui
                                .add(egui::Button::image(feather_icon(
                                    egui::include_image!("../assets/icons/feather/chevron-left.svg"),
                                    13.0,
                                    Color32::WHITE,
                                )))
                                .clicked()
                            {
                                self.bg_index = if self.bg_index == 0 { self.bg_paths.len() - 1 } else { self.bg_index - 1 };
                            }
                            ui.label(format!("{:03} / {:03}", self.bg_index + 1, self.bg_paths.len()));
                            if ui
                                .add(egui::Button::image(feather_icon(
                                    egui::include_image!("../assets/icons/feather/chevron-right.svg"),
                                    13.0,
                                    Color32::WHITE,
                                )))
                                .clicked()
                            {
                                self.bg_index = (self.bg_index + 1) % self.bg_paths.len();
                            }
                        });
                    }
                });
            });
    }

    fn draw_viewport(&mut self, ctx: &egui::Context, render_state: &eframe::egui_wgpu::RenderState, t: f32) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let ppp = ctx.pixels_per_point();
                let w = ((rect.width() * ppp).round() as u32).max(64);
                let h = ((rect.height() * ppp).round() as u32).max(64);

                // Draw background behind the transparent 3D render target
                if self.bg_mode == BgMode::Image {
                    if let Some(bg_path) = self.bg_paths.get(self.bg_index).cloned() {
                        if !self.bg_tex_cache.contains_key(&bg_path) {
                            match image::open(&bg_path) {
                                Ok(img) => {
                                    let rgba = img.to_rgba8();
                                    let size = [rgba.width() as usize, rgba.height() as usize];
                                    let cimg = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                                    let tex = ctx.load_texture(bg_path.to_string_lossy(), cimg, egui::TextureOptions::LINEAR);
                                    self.bg_tex_cache.insert(bg_path.clone(), tex);
                                }
                                Err(e) => {
                                    crate::logger::warn_once(
                                        format!("bg_open:{}", bg_path.display()),
                                        "bg",
                                        format!("failed loading background {}: {e}", bg_path.display()),
                                    );
                                }
                            }
                        }
                        if let Some(tex) = self.bg_tex_cache.get(&bg_path) {
                            // Cover-crop background preserving aspect ratio
                            let tsz = tex.size_vec2();
                            let uv = cover_uv(rect.size(), tsz);
                            ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
                        }
                    }
                } else {
                    let c = Color32::from_rgb(
                        (self.static_bg_color[0] * 255.0) as u8,
                        (self.static_bg_color[1] * 255.0) as u8,
                        (self.static_bg_color[2] * 255.0) as u8,
                    );
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, c);
                }

                // Render 3D scene into offscreen texture & draw over background
                let tex_id = self.renderer.ensure_target(render_state, w, h);
                let outline_world_w = self.outline_thickness * 0.000045;
                self.renderer.render(
                    &self.camera,
                    self.light_xy,
                    outline_world_w,
                    self.outline_density * 0.01,
                    self.shadow_density * 0.01,
                    self.shadow_type,
                    self.rim_strength,
                    t,
                );
                self.capture_viewport_frame(w, h, t);

                ui.painter().image(
                    tex_id,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );

                // Bottom-center floating Capture Pill (Shot + Rec) — drawn after GPU readback so it never appears in captures
                {
                    let is_recording = self.video_recorder.is_some() || self.pending_start_rec;
                    let rec_label = if let Some(rec) = &self.video_recorder {
                        let secs = rec.elapsed_secs() as u64;
                        format!("■ {:02}:{:02} ({}f)", secs / 60, secs % 60, rec.frame_count())
                    } else if self.pending_start_rec {
                        "■ ...".to_string()
                    } else {
                        "● Rec".to_string()
                    };
                    let rec_bg = if is_recording {
                        Color32::from_rgb(192, 40, 60)
                    } else {
                        Color32::from_rgb(38, 30, 46)
                    };
                    let rec_fg = if is_recording {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(245, 130, 148)
                    };
                    let shot_tip = match self.screenshot_target {
                        ScreenshotTarget::Folder => "Save viewport screenshot to captures/ (F12)",
                        ScreenshotTarget::Clipboard => "Copy viewport screenshot to clipboard (F12)",
                        ScreenshotTarget::Both => "Save screenshot to captures/ and copy to clipboard (F12)",
                    };
                    let mut hit_shot = false;
                    let mut hit_rec = false;
                    egui::Area::new(egui::Id::new("viewport_capture_bar"))
                        .pivot(egui::Align2::CENTER_BOTTOM)
                        .fixed_pos(egui::pos2(rect.center().x, rect.bottom() - 12.0))
                        .show(ctx, |ui| {
                            egui::Frame::NONE
                                .fill(Color32::from_rgba_unmultiplied(16, 20, 30, 215))
                                .stroke(Stroke::new(
                                    1.0,
                                    if is_recording {
                                        Color32::from_rgb(235, 86, 108)
                                    } else {
                                        Color32::from_rgb(56, 70, 102)
                                    },
                                ))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if ui
                                            .add(
                                                egui::Button::image_and_text(
                                                    feather_icon(
                                                        egui::include_image!("../assets/icons/feather/camera.svg"),
                                                        13.5,
                                                        Color32::from_rgb(220, 230, 248),
                                                    ),
                                                    RichText::new("Shot").size(12.0).color(Color32::WHITE),
                                                )
                                                .fill(Color32::from_rgb(30, 40, 62)),
                                            )
                                            .on_hover_text(shot_tip)
                                            .clicked()
                                        {
                                            hit_shot = true;
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(&rec_label).size(12.0).color(rec_fg),
                                                )
                                                .fill(rec_bg),
                                            )
                                            .on_hover_text(if is_recording {
                                                "Stop recording and save MP4 (F11)"
                                            } else {
                                                "Record viewport video (MP4 @ 30 FPS) to captures/ (F11)"
                                            })
                                            .clicked()
                                        {
                                            hit_rec = true;
                                        }
                                    });
                                });
                        });
                    if hit_shot {
                        self.pending_screenshot = true;
                        ctx.request_repaint();
                    }
                    if hit_rec {
                        self.toggle_recording(t);
                        ctx.request_repaint();
                    }
                }
                if let Some((msg, is_err, exp_t)) = self.capture_toast.clone() {
                    if t >= exp_t {
                        self.capture_toast = None;
                    } else {
                        let mut open_dir = false;
                        egui::Area::new(egui::Id::new("capture_toast_pill"))
                            .fixed_pos(egui::pos2(rect.left() + 12.0, (rect.bottom() - 42.0).max(rect.top() + 48.0)))
                            .show(ctx, |ui| {
                                egui::Frame::NONE
                                    .fill(if is_err {
                                        Color32::from_rgba_unmultiplied(125, 32, 44, 232)
                                    } else {
                                        Color32::from_rgba_unmultiplied(18, 26, 38, 228)
                                    })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if is_err {
                                            Color32::from_rgb(240, 96, 112)
                                        } else {
                                            Color32::from_rgb(76, 175, 140)
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 5))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&msg).size(11.5).color(Color32::WHITE));
                                            if !is_err && msg.starts_with("Saved ") && !msg.starts_with("Saved Camera") {
                                                if ui.small_button("Open Folder").clicked() {
                                                    open_dir = true;
                                                }
                                            }
                                        });
                                    });
                            });
                        if open_dir {
                            self.open_captures_folder();
                        }
                    }
                }

                if self.is_loading_assets {
                    egui::Area::new(egui::Id::new("loading_spinner_overlay"))
                        .pivot(egui::Align2::CENTER_CENTER)
                        .fixed_pos(rect.center())
                        .interactable(false)
                        .show(ctx, |ui| {
                            egui::Frame::NONE
                                .fill(Color32::from_rgba_unmultiplied(14, 18, 28, 220))
                                .stroke(Stroke::new(1.0, Color32::from_rgb(76, 92, 130)))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(egui::Margin::symmetric(18, 14))
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.add(
                                            egui::Spinner::new()
                                                .size(38.0)
                                                .color(Color32::from_rgb(245, 114, 178)),
                                        );
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new("Loading assets...")
                                                .size(12.5)
                                                .color(Color32::from_rgb(228, 232, 245)),
                                        );
                                    });
                                });
                        });
                }

                // Mouse orbit / pan / zoom interaction
                let resp = ui.interact(rect, ui.id().with("viewport_drag"), egui::Sense::drag());
                if resp.dragged_by(egui::PointerButton::Primary) {
                    let d = resp.drag_delta();
                    self.camera.yaw += d.x * 0.008;
                    self.camera.pitch = (self.camera.pitch + d.y * 0.007).clamp(-1.35, 1.35);
                    self.active_cam_preset = None;
                    let drag_speed = (d.x * d.x + d.y * d.y).sqrt();
                    if drag_speed > 2.0 && self.enable_breast_physics {
                        self.db_solver.add_breast_impulse(d.x, d.y);
                        self.mesh_dirty = true;
                    }
                    if self.head_dir_mode == 1 || self.gaze_mode == 0 {
                        self.mesh_dirty = true;
                    }
                }
                if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
                    let d = resp.drag_delta();
                    let screen_right = Vec3::new(-self.camera.yaw.cos(), 0.0, self.camera.yaw.sin());
                    self.camera.target -= screen_right * (d.x * 0.0018 * self.camera.distance);
                    self.camera.target.y += d.y * 0.0018 * self.camera.distance;
                    self.active_cam_preset = None;
                    if self.head_dir_mode == 1 || self.gaze_mode == 0 {
                        self.mesh_dirty = true;
                    }
                }
                if resp.hovered() {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 0.1 {
                        self.camera.distance = (self.camera.distance * (1.0 - scroll * 0.0015)).clamp(0.06, 8.0);
                        self.active_cam_preset = None;
                        if self.head_dir_mode == 1 || self.gaze_mode == 0 {
                            self.mesh_dirty = true;
                        }
                    }
                }

                // Floating Clothing State Menu (top-right of viewport, matching Koikatsu!)
                if self.show_cloth_state_menu {
                    let state_pos = egui::pos2(rect.right() - 156.0, rect.top() + 12.0);
                    egui::Area::new(egui::Id::new("cloth_state_overlay"))
                        .fixed_pos(state_pos)
                        .show(ctx, |ui| {
                            egui::Frame::NONE
                                .fill(Color32::from_rgba_unmultiplied(16, 20, 30, 210))
                                .stroke(Stroke::new(1.0, Color32::from_rgb(56, 70, 102)))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width(136.0);
                                    let slots = [
                                        (0usize, "Top"),
                                        (1, "Bottom"),
                                        (2, "Bra"),
                                        (3, "Underwear"),
                                        (4, "Gloves"),
                                        (5, "Pantyhose"),
                                        (6, "Legwear"),
                                        (7, "Shoes"),
                                    ];
                                    for (idx, label) in slots {
                                        let slot_idx = if idx == 7 && self.shoes_type == 1 { 8 } else { idx };
                                        let has_part = self
                                            .rig
                                            .as_ref()
                                            .map(|r| r.slot_has_part(slot_idx, self.shoes_type))
                                            .unwrap_or(true);
                                        let has_shift = self
                                            .rig
                                            .as_ref()
                                            .map(|r| r.slot_has_shift(slot_idx, self.shoes_type))
                                            .unwrap_or(false);
                                        let has_hang = self
                                            .rig
                                            .as_ref()
                                            .map(|r| r.slot_has_hang(slot_idx, self.shoes_type))
                                            .unwrap_or(false);
                                        // Clamp invalid intermediate state when item lacks Shift or Hang variant
                                        if self.clothes_state[slot_idx] == 1 && !has_shift {
                                            self.clothes_state[slot_idx] = if has_hang { 2 } else { 0 };
                                            self.mesh_dirty = true;
                                        } else if self.clothes_state[slot_idx] == 2 && !has_hang {
                                            self.clothes_state[slot_idx] = 0;
                                            self.mesh_dirty = true;
                                        }
                                        let st = self.clothes_state[slot_idx];
                                        let st_label = if !has_part {
                                            "None"
                                        } else {
                                            match st {
                                                0 => "On",
                                                1 => "Shift",
                                                2 => "Hang",
                                                _ => "Off",
                                            }
                                        };
                                        let fill = if !has_part {
                                            Color32::from_rgb(28, 31, 42)
                                        } else {
                                            match st {
                                                0 => Color32::from_rgb(30, 58, 102),
                                                1 => Color32::from_rgb(166, 76, 134),
                                                2 => Color32::from_rgb(138, 88, 172),
                                                _ => Color32::from_rgb(38, 42, 56),
                                            }
                                        };
                                        let btn = egui::Button::new(
                                            RichText::new(format!("{label}: {st_label}"))
                                                .size(11.8)
                                                .color(if has_part {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgb(115, 122, 140)
                                                }),
                                        )
                                        .min_size(Vec2::new(134.0, 22.0))
                                        .fill(fill);
                                        if ui.add_enabled(has_part, btn).clicked() {
                                            let next = match st {
                                                0 => {
                                                    if has_shift {
                                                        1
                                                    } else if has_hang {
                                                        2
                                                    } else {
                                                        3
                                                    }
                                                }
                                                1 => {
                                                    if has_hang {
                                                        2
                                                    } else {
                                                        3
                                                    }
                                                }
                                                2 => 3,
                                                _ => 0,
                                            };
                                            if idx == 7 {
                                                self.clothes_state[7] = next;
                                                self.clothes_state[8] = next;
                                            } else {
                                                self.clothes_state[slot_idx] = next;
                                            }
                                            self.mesh_dirty = true;
                                        }
                                    }
                                    // Quick Indoor / Outdoor shoes switcher inside States Menu
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        for (st_val, st_lbl) in [(0u8, "Indoors"), (1u8, "Outdoors")] {
                                            let active = self.shoes_type == st_val;
                                            let btn = egui::Button::new(
                                                RichText::new(st_lbl).size(11.0).color(if active {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgb(165, 175, 198)
                                                }),
                                            )
                                            .min_size(Vec2::new(66.0, 20.0))
                                            .fill(if active {
                                                Color32::from_rgb(200, 68, 126)
                                            } else {
                                                Color32::from_rgb(38, 42, 56)
                                            });
                                            if ui.add(btn).clicked() {
                                                self.set_shoes_type(st_val);
                                            }
                                        }
                                    });
                                    // Body visibility toggle
                                    let b_label = if self.body_visible { "Body: Visible" } else { "Body: Hidden" };
                                    let b_btn = egui::Button::new(RichText::new(b_label).size(11.8).color(Color32::WHITE))
                                        .min_size(Vec2::new(134.0, 22.0))
                                        .fill(if self.body_visible { Color32::from_rgb(30, 58, 102) } else { Color32::from_rgb(38, 42, 56) });
                                    if ui.add(b_btn).clicked() {
                                        self.body_visible = !self.body_visible;
                                        self.mesh_dirty = true;
                                    }
                                    ui.add_space(3.0);
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add(egui::Button::new(RichText::new("Accs On").size(11.0)).min_size(Vec2::new(64.0, 21.0)))
                                            .clicked()
                                        {
                                            self.show_acc_main = true;
                                            self.show_acc_sub = true;
                                            self.mesh_dirty = true;
                                        }
                                        if ui
                                            .add(egui::Button::new(RichText::new("Accs Off").size(11.0)).min_size(Vec2::new(64.0, 21.0)))
                                            .clicked()
                                        {
                                            self.show_acc_main = false;
                                            self.show_acc_sub = false;
                                            self.mesh_dirty = true;
                                        }
                                    });
                                });
                        });
                }

                // Floating Camera Presets 1..5 with per-camera Save icon (hidden by default; toggle in Settings)
                if self.show_camera_presets {
                    let cam_area_pos = egui::pos2(rect.right() - 154.0, rect.bottom() - 182.0);
                    egui::Area::new(egui::Id::new("camera_presets_overlay"))
                        .fixed_pos(cam_area_pos)
                        .show(ctx, |ui| {
                            egui::Frame::NONE
                                .fill(Color32::from_rgba_unmultiplied(16, 20, 30, 210))
                                .stroke(Stroke::new(1.0, Color32::from_rgb(56, 70, 102)))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width(128.0);
                                    for i in 0..5 {
                                        let active = self.active_cam_preset == Some(i);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let btn = egui::Button::image_and_text(
                                                feather_icon(
                                                    egui::include_image!("../assets/icons/feather/camera.svg"),
                                                    12.5,
                                                    Color32::WHITE,
                                                ),
                                                RichText::new(format!("Camera {}", i + 1))
                                                    .size(12.0)
                                                    .color(Color32::WHITE),
                                            )
                                            .min_size(Vec2::new(96.0, 26.0))
                                            .fill(if active {
                                                Color32::from_rgb(45, 130, 215)
                                            } else {
                                                Color32::from_rgb(30, 54, 96)
                                            });
                                            if ui
                                                .add(btn)
                                                .on_hover_text(format!("Load Camera {}", i + 1))
                                                .clicked()
                                            {
                                                let p = &self.camera_presets[i];
                                                let hr = self.char_height_ratio;
                                                self.camera.target = Vec3::new(p.target.x, p.target.y * hr, p.target.z * hr);
                                                self.camera.yaw = p.yaw;
                                                self.camera.pitch = p.pitch;
                                                self.camera.distance = (p.distance * hr).clamp(0.06, 8.0);
                                                self.camera.fov_deg = p.fov_deg;
                                                self.active_cam_preset = Some(i);
                                                if self.head_dir_mode == 1 || self.gaze_mode == 0 {
                                                    self.mesh_dirty = true;
                                                }
                                            }
                                            let save_btn = egui::Button::image(feather_icon(
                                                egui::include_image!("../assets/icons/feather/save.svg"),
                                                12.5,
                                                Color32::from_rgb(215, 225, 245),
                                            ))
                                            .min_size(Vec2::new(26.0, 26.0))
                                            .fill(Color32::from_rgb(44, 52, 74));
                                            if ui
                                                .add(save_btn)
                                                .on_hover_text(format!("Save current view to Camera {}", i + 1))
                                                .clicked()
                                            {
                                                let scale = self.char_height_ratio.max(0.1);
                                                self.camera_presets[i] = CameraState {
                                                    target: Vec3::new(
                                                        self.camera.target.x,
                                                        self.camera.target.y / scale,
                                                        self.camera.target.z / scale,
                                                    ),
                                                    yaw: self.camera.yaw,
                                                    pitch: self.camera.pitch,
                                                    distance: self.camera.distance / scale,
                                                    fov_deg: self.camera.fov_deg,
                                                };
                                                self.active_cam_preset = Some(i);
                                                self.capture_toast = Some((
                                                    format!("Saved Camera {}", i + 1),
                                                    false,
                                                    t + 2.5,
                                                ));
                                            }
                                        });
                                    }
                                });
                        });
                }
            });
    }

    fn draw_console(&mut self, ctx: &egui::Context, t: f32) {
        if !self.console_open {
            return;
        }
        let (entries, warn_n, err_n) = crate::logger::snapshot();
        let filter_q = self.console_filter.trim().to_ascii_lowercase();
        let filtered: Vec<&crate::logger::LogEntry> = entries
            .iter()
            .filter(|e| {
                let level_ok = match self.console_min_level {
                    1 => e.level >= crate::logger::Level::Warn,
                    2 => e.level >= crate::logger::Level::Error,
                    _ => true,
                };
                if !level_ok {
                    return false;
                }
                if filter_q.is_empty() {
                    return true;
                }
                e.msg.to_ascii_lowercase().contains(&filter_q)
                    || e.tag.to_ascii_lowercase().contains(&filter_q)
            })
            .collect();

        let mut open = self.console_open;
        let screen = ctx.screen_rect();
        egui::Window::new(format!("Console (~)  —  W:{warn_n}  E:{err_n}"))
            .id(egui::Id::new("dev_console_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([screen.width().clamp(520.0, 920.0), 270.0])
            .default_pos([12.0, (screen.height() - 290.0).max(56.0)])
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(13, 16, 24, 240))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(56, 66, 94)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (lvl, label) in [(0u8, "All"), (1, "Warn+"), (2, "Err")] {
                        let active = self.console_min_level == lvl;
                        let bg = if active {
                            Color32::from_rgb(76, 96, 140)
                        } else {
                            Color32::from_rgb(28, 33, 48)
                        };
                        if ui
                            .add(egui::Button::new(RichText::new(label).size(11.5).color(Color32::WHITE)).fill(bg))
                            .clicked()
                        {
                            self.console_min_level = lvl;
                        }
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.console_filter)
                            .desired_width(170.0)
                            .hint_text("Filter tag / message..."),
                    );
                    ui.checkbox(&mut self.console_auto_scroll, "Auto-scroll");
                    let copy_txt = if t < self.console_copied_until { "Copied" } else { "Copy" };
                    if ui.button(copy_txt).clicked() {
                        let dump = filtered
                            .iter()
                            .map(|e| format!("{} {} [{}] {}", e.time, e.level.label(), e.tag, e.msg))
                            .collect::<Vec<_>>()
                            .join("\n");
                        ctx.copy_text(dump);
                        self.console_copied_until = t + 1.5;
                    }
                    if ui.button("Clear").clicked() {
                        crate::logger::clear_ui();
                    }
                });

                if let Some(lp) = crate::logger::log_path() {
                    ui.label(
                        RichText::new(format!("File: {}  ({} shown / {} buffered)", lp.display(), filtered.len(), entries.len()))
                            .size(10.5)
                            .monospace()
                            .color(Color32::from_rgb(132, 144, 172)),
                    );
                }
                ui.separator();

                let row_h = 17.0;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .stick_to_bottom(self.console_auto_scroll)
                    .show_rows(ui, row_h, filtered.len(), |ui, row_range| {
                        for idx in row_range {
                            let e = filtered[idx];
                            let col = match e.level {
                                crate::logger::Level::Info => Color32::from_rgb(196, 206, 224),
                                crate::logger::Level::Warn => Color32::from_rgb(245, 196, 81),
                                crate::logger::Level::Error => Color32::from_rgb(248, 113, 113),
                            };
                            ui.label(
                                RichText::new(format!("{} {} [{}] {}", e.time, e.level.label(), e.tag, e.msg))
                                    .size(11.5)
                                    .monospace()
                                    .color(col),
                            );
                        }
                    });
            });
        self.console_open = open;
    }

    fn draw_pose_browser_window(&mut self, ctx: &egui::Context) {
        if !self.pose_browser_open {
            return;
        }
        let mut open = self.pose_browser_open;
        let mut picked_clip: Option<(String, String)> = None;
        let mut picked_pose: Option<PathBuf> = None;
        let mut trigger_refresh = false;
        let mut trigger_clear = false;
        let mut trigger_load_dat = false;

        egui::Window::new("Pose & Animation Browser")
            .id(egui::Id::new("pose_browser_floating_win"))
            .open(&mut open)
            .resizable(true)
            .collapsible(false)
            .default_size(Vec2::new(780.0, 560.0))
            .min_size(Vec2::new(460.0, 320.0))
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(Color32::from_rgba_unmultiplied(18, 22, 32, 248))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(56, 66, 92)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                // Top mode + actions + layout bar (wraps cleanly on narrow windows, never overlaps)
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    let clips_lbl = format!("Clips ({})", self.anim_catalog.len());
                    let poses_lbl = format!(".dat Poses ({})", self.studio_pose_files.len());
                    if ui
                        .selectable_label(!self.anim_tab_poses, RichText::new(clips_lbl).size(12.5).strong())
                        .clicked()
                    {
                        self.anim_tab_poses = false;
                    }
                    if ui
                        .selectable_label(self.anim_tab_poses, RichText::new(poses_lbl).size(12.5).strong())
                        .clicked()
                    {
                        self.anim_tab_poses = true;
                    }
                    ui.separator();
                    if ui.small_button("Refresh").clicked() {
                        trigger_refresh = true;
                    }
                    if self.anim_tab_poses && ui.small_button("Load .dat...").clicked() {
                        trigger_load_dat = true;
                    }
                    if ui.small_button("Clear").clicked() {
                        trigger_clear = true;
                    }
                    ui.separator();
                    ui.label(RichText::new("Cols:").size(11.0).color(Color32::from_rgb(165, 178, 205)));
                    let col_txt = if self.pose_browser_columns == 0 {
                        "Auto".to_string()
                    } else {
                        self.pose_browser_columns.to_string()
                    };
                    egui::ComboBox::from_id_salt("pose_browser_cols_cb")
                        .width(62.0)
                        .selected_text(col_txt)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.pose_browser_columns, 0, "Auto");
                            for n in 2..=6 {
                                ui.selectable_value(&mut self.pose_browser_columns, n, format!("{n} cols"));
                            }
                        });
                    ui.checkbox(&mut self.pose_browser_show_preview_slots, "Preview Slots")
                        .on_hover_text("Show card preview frames (ready for pose thumbnails)");
                });

                ui.add_space(4.0);

                // Category/Folder + Search filter row (responsive & wrapping)
                let total_count = if !self.anim_tab_poses {
                    self.anim_catalog.len()
                } else {
                    self.studio_pose_files.len()
                };
                let win_w = ui.available_width();
                let combo_w = (win_w * 0.34).clamp(130.0, 220.0);
                let search_w = (win_w * 0.34).clamp(130.0, 220.0);

                let mut filtered_indices: Vec<usize> = Vec::new();
                if !self.anim_tab_poses {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        ui.label(RichText::new("Category:").size(11.5));
                        let cur_cat = self
                            .anim_categories
                            .get(self.anim_cat_idx)
                            .cloned()
                            .unwrap_or_else(|| "All".to_string());
                        egui::ComboBox::from_id_salt("pose_browser_anim_cat")
                            .width(combo_w)
                            .height(300.0)
                            .truncate()
                            .selected_text(cur_cat)
                            .show_ui(ui, |ui| {
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                for (i, c) in self.anim_categories.iter().enumerate() {
                                    ui.selectable_value(&mut self.anim_cat_idx, i, c);
                                }
                            });
                        ui.label(RichText::new("Search:").size(11.5));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.anim_search)
                                .desired_width(search_w)
                                .hint_text("Search clip name, category, id..."),
                        );
                        if !self.anim_search.is_empty() && ui.small_button("×").clicked() {
                            self.anim_search.clear();
                        }
                    });

                    let sel_cat = self
                        .anim_categories
                        .get(self.anim_cat_idx)
                        .map(String::as_str)
                        .unwrap_or("All");
                    let q = self.anim_search.trim().to_ascii_lowercase();
                    for (i, entry) in self.anim_catalog.iter().enumerate() {
                        if sel_cat != "All" && entry.category != sel_cat {
                            continue;
                        }
                        if !q.is_empty()
                            && !entry.name.to_ascii_lowercase().contains(&q)
                            && !entry.name_raw.to_ascii_lowercase().contains(&q)
                            && !entry.category.to_ascii_lowercase().contains(&q)
                            && !entry.clip.to_ascii_lowercase().contains(&q)
                        {
                            continue;
                        }
                        filtered_indices.push(i);
                    }
                } else {
                    let mut folders: BTreeSet<String> = BTreeSet::new();
                    for pe in &self.studio_pose_files {
                        if !pe.folder.is_empty() {
                            folders.insert(pe.folder.clone());
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        ui.label(RichText::new("Folder:").size(11.5));
                        let cur_f = if self.pose_browser_folder.is_empty() {
                            "All Folders".to_string()
                        } else {
                            self.pose_browser_folder.clone()
                        };
                        egui::ComboBox::from_id_salt("pose_browser_dat_folder")
                            .width(combo_w)
                            .height(300.0)
                            .truncate()
                            .selected_text(cur_f)
                            .show_ui(ui, |ui| {
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                ui.selectable_value(&mut self.pose_browser_folder, String::new(), "All Folders");
                                for f in &folders {
                                    ui.selectable_value(&mut self.pose_browser_folder, f.clone(), f);
                                }
                            });
                        ui.label(RichText::new("Search:").size(11.5));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.pose_search)
                                .desired_width(search_w)
                                .hint_text("Filter .dat pose name or folder..."),
                        );
                        if !self.pose_search.is_empty() && ui.small_button("×").clicked() {
                            self.pose_search.clear();
                        }
                    });

                    let q = self.pose_search.trim().to_ascii_lowercase();
                    for (i, pe) in self.studio_pose_files.iter().enumerate() {
                        if !self.pose_browser_folder.is_empty() && pe.folder != self.pose_browser_folder {
                            continue;
                        }
                        if !q.is_empty()
                            && !pe.name.to_ascii_lowercase().contains(&q)
                            && !pe.name_raw.to_ascii_lowercase().contains(&q)
                            && !pe.folder.to_ascii_lowercase().contains(&q)
                        {
                            continue;
                        }
                        filtered_indices.push(i);
                    }
                }

                // Status line (own row so it never collides with playback controls)
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("Showing {} / {}", filtered_indices.len(), total_count))
                            .size(10.5)
                            .color(Color32::from_rgb(138, 150, 175)),
                    );
                    if !self.anim_loading_status.is_empty() {
                        ui.separator();
                        ui.label(
                            RichText::new(&self.anim_loading_status)
                                .size(10.5)
                                .color(Color32::from_rgb(170, 200, 235)),
                        );
                    }
                });

                // Dedicated playback controls row when an animation clip is active
                if let Some(anim) = self.active_anim.clone() {
                    let dur = anim.duration.max(0.01);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        let play_lbl = if self.anim_playing { "Pause" } else { "Play" };
                        if ui.small_button(play_lbl).clicked() {
                            self.anim_playing = !self.anim_playing;
                            self.mesh_dirty = true;
                        }
                        ui.checkbox(&mut self.anim_loop, "Loop");
                        ui.add(
                            egui::DragValue::new(&mut self.anim_speed)
                                .range(0.1..=2.5)
                                .speed(0.05)
                                .suffix("x"),
                        );
                        if ui
                            .add(
                                egui::Slider::new(&mut self.anim_time, 0.0..=dur)
                                    .text(format!("/ {dur:.2}s"))
                                    .fixed_decimals(2),
                            )
                            .changed()
                        {
                            self.mesh_dirty = true;
                        }
                    });
                }

                ui.separator();

                // Virtualized multi-column tile grid (handles 4,600+ clips at 60+ FPS)
                let avail_w = (ui.available_width() - 14.0).max(200.0);
                let cols = if self.pose_browser_columns == 0 {
                    let target_w = if self.pose_browser_show_preview_slots { 168.0 } else { 188.0 };
                    ((avail_w / target_w).floor() as usize).clamp(2, 6)
                } else {
                    self.pose_browser_columns.clamp(2, 6)
                };
                let gap = 8.0;
                let tile_w = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(105.0);
                let preview_h = if self.pose_browser_show_preview_slots { 68.0 } else { 0.0 };
                let tile_h = if self.pose_browser_show_preview_slots {
                    preview_h + 46.0
                } else {
                    44.0
                };
                let row_h = tile_h + gap;
                let row_count = filtered_indices.len().div_ceil(cols);

                if filtered_indices.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(if total_count == 0 {
                                "No poses or animations loaded yet"
                            } else {
                                "No poses match the current filter"
                            })
                            .size(13.0)
                            .color(Color32::from_rgb(135, 145, 168)),
                        );
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("pose_browser_grid_scroll")
                        .auto_shrink([false, false])
                        .show_rows(ui, row_h, row_count, |ui, row_range| {
                            for row in row_range {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    let start = row * cols;
                                    let end = (start + cols).min(filtered_indices.len());
                                    for &idx in &filtered_indices[start..end] {
                                        let (title, subtitle, tooltip, badge, preview_key, is_sel) =
                                            if !self.anim_tab_poses {
                                                let e = &self.anim_catalog[idx];
                                                let sel = self
                                                    .active_anim_key
                                                    .as_ref()
                                                    .is_some_and(|(b, c)| b == &e.bundle && c == &e.clip);
                                                (
                                                    e.name.as_str(),
                                                    e.category.as_str(),
                                                    format!("{}\n[{}]\n{}: {}", e.name, e.category, e.bundle, e.clip),
                                                    "CLIP",
                                                    format!("clip:{}::{}", e.bundle, e.clip),
                                                    sel,
                                                )
                                            } else {
                                                let pe = &self.studio_pose_files[idx];
                                                let sel = self
                                                    .active_pose_path
                                                    .as_deref()
                                                    .is_some_and(|p| p == pe.path);
                                                let sub = if pe.folder.is_empty() {
                                                    "Studio Pose"
                                                } else {
                                                    pe.folder.as_str()
                                                };
                                                let tip = if pe.folder.is_empty() {
                                                    pe.name.clone()
                                                } else {
                                                    format!("{}/{}", pe.folder, pe.name)
                                                };
                                                (
                                                    pe.name.as_str(),
                                                    sub,
                                                    tip,
                                                    ".DAT",
                                                    format!("dat:{}", pe.path),
                                                    sel,
                                                )
                                            };

                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(tile_w, tile_h),
                                            egui::Sense::click(),
                                        );
                                        let hovered = resp.hovered();
                                        let bg = if is_sel {
                                            Color32::from_rgb(66, 30, 56)
                                        } else if hovered {
                                            Color32::from_rgb(33, 39, 56)
                                        } else {
                                            Color32::from_rgb(24, 29, 41)
                                        };
                                        let border = if is_sel {
                                            Stroke::new(1.6, Color32::from_rgb(240, 96, 165))
                                        } else if hovered {
                                            Stroke::new(1.0, Color32::from_rgb(115, 130, 170))
                                        } else {
                                            Stroke::new(1.0, Color32::from_rgb(44, 52, 74))
                                        };
                                        let p = ui.painter();
                                        p.rect(rect, CornerRadius::same(7), bg, border, egui::StrokeKind::Inside);

                                        let mut text_top = rect.top() + 6.0;
                                        if self.pose_browser_show_preview_slots {
                                            let prev_rect = egui::Rect::from_min_max(
                                                egui::pos2(rect.left() + 5.0, rect.top() + 5.0),
                                                egui::pos2(rect.right() - 5.0, rect.top() + 5.0 + preview_h),
                                            );
                                            if let Some(tex_id) = self.pose_previews.get(&preview_key) {
                                                p.image(
                                                    tex_id,
                                                    prev_rect,
                                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                                    Color32::WHITE,
                                                );
                                            } else {
                                                p.rect(
                                                    prev_rect,
                                                    CornerRadius::same(5),
                                                    Color32::from_rgb(16, 20, 30),
                                                    Stroke::new(1.0, Color32::from_rgb(36, 43, 62)),
                                                    egui::StrokeKind::Inside,
                                                );
                                                p.text(
                                                    prev_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    badge,
                                                    egui::FontId::proportional(11.0),
                                                    if is_sel {
                                                        Color32::from_rgb(245, 130, 185)
                                                    } else {
                                                        Color32::from_rgb(76, 88, 118)
                                                    },
                                                );
                                            }
                                            text_top = prev_rect.bottom() + 4.0;
                                        }

                                        let text_rect = egui::Rect::from_min_max(
                                            egui::pos2(rect.left() + 7.0, text_top),
                                            egui::pos2(rect.right() - 7.0, rect.bottom() - 4.0),
                                        );
                                        let mut child_ui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(text_rect)
                                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                                        );
                                        child_ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                        child_ui.add(
                                            egui::Label::new(
                                                RichText::new(title)
                                                    .size(11.5)
                                                    .strong()
                                                    .color(if is_sel {
                                                        Color32::WHITE
                                                    } else {
                                                        Color32::from_rgb(225, 232, 246)
                                                    }),
                                            )
                                            .selectable(false),
                                        );
                                        child_ui.add(
                                            egui::Label::new(
                                                RichText::new(subtitle)
                                                    .size(10.0)
                                                    .color(if is_sel {
                                                        Color32::from_rgb(235, 175, 205)
                                                    } else {
                                                        Color32::from_rgb(130, 144, 172)
                                                    }),
                                            )
                                            .selectable(false),
                                        );

                                        if resp.clicked() {
                                            if !self.anim_tab_poses {
                                                let e = &self.anim_catalog[idx];
                                                picked_clip = Some((e.bundle.clone(), e.clip.clone()));
                                            } else {
                                                let pe = &self.studio_pose_files[idx];
                                                picked_pose = Some(PathBuf::from(&pe.path));
                                            }
                                        }
                                        resp.on_hover_text(tooltip);
                                    }
                                });
                                ui.add_space(gap);
                            }
                        });
                }
            });

        self.pose_browser_open = open;

        if trigger_refresh && self.abdata_dir.exists() {
            self.anim_catalog_requested = true;
            self.request_seq += 1;
            self.backend.send_list_animations(self.request_seq);
            self.anim_loading_status = "Scanning abdata/UserData...".into();
        }
        if trigger_clear {
            self.active_anim = None;
            self.active_anim_key = None;
            self.active_studio_pose = None;
            self.active_pose_path = None;
            self.pending_anim_seek_norm = None;
            self.anim_loading_status.clear();
            self.mesh_dirty = true;
        }
        if trigger_load_dat {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("Koikatsu Studio Pose", &["dat"])
                .pick_file()
            {
                self.apply_studio_pose_from_path(&p);
            }
        }
        if let Some((b, c)) = picked_clip {
            self.active_studio_pose = None;
            self.active_pose_path = None;
            self.request_anim_entry(&b, &c, None);
        }
        if let Some(p) = picked_pose {
            self.apply_studio_pose_from_path(&p);
        }
    }
}

fn cover_uv(viewport: Vec2, tex_size: Vec2) -> egui::Rect {
    let va = viewport.x / viewport.y.max(1.0);
    let ta = tex_size.x / tex_size.y.max(1.0);
    if va > ta {
        let h = ta / va;
        let pad = (1.0 - h) * 0.5;
        egui::Rect::from_min_max(egui::pos2(0.0, pad), egui::pos2(1.0, 1.0 - pad))
    } else {
        let w = va / ta;
        let pad = (1.0 - w) * 0.5;
        egui::Rect::from_min_max(egui::pos2(pad, 0.0), egui::pos2(1.0 - pad, 1.0))
    }
}

impl eframe::App for KoiRustsuApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let wants_kb = ctx.wants_keyboard_input();
        let toggle_console = ctx.input_mut(|i| {
            let pressed_tick = i.key_pressed(egui::Key::Backtick);
            if pressed_tick && !wants_kb {
                i.events.retain(|ev| {
                    !matches!(ev, egui::Event::Text(s) if matches!(s.as_str(), "`" | "~" | "ё" | "Ё"))
                });
                true
            } else {
                false
            }
        });
        if toggle_console {
            self.console_open = !self.console_open;
        } else if self.console_open && !wants_kb && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.console_open = false;
        }

        self.poll_backend(ctx);
        self.poll_browser_scans(ctx);

        let t = self.start_time.elapsed().as_secs_f32();
        if !wants_kb {
            let (hit_shot, hit_rec) = ctx.input(|i| (i.key_pressed(egui::Key::F12), i.key_pressed(egui::Key::F11)));
            if hit_shot {
                self.pending_screenshot = true;
                ctx.request_repaint();
            }
            if hit_rec {
                self.toggle_recording(t);
                ctx.request_repaint();
            }
        }
        let anim_dt = if self.last_anim_step_t > 0.0 {
            (t - self.last_anim_step_t).clamp(0.0, 0.05)
        } else {
            0.0
        };
        self.last_anim_step_t = t;
        if let Some(anim) = &self.active_anim {
            if self.anim_playing {
                self.anim_time += anim_dt * self.anim_speed;
                if anim.duration > 1e-4 {
                    if self.anim_loop {
                        self.anim_time = self.anim_time.rem_euclid(anim.duration);
                    } else if self.anim_time >= anim.duration {
                        self.anim_time = anim.duration;
                        self.anim_playing = false;
                    }
                }
                self.mesh_dirty = true;
                ctx.request_repaint();
            }
        }
        if !self.anim_catalog_requested && self.abdata_dir.exists() {
            self.anim_catalog_requested = true;
            self.backend.send_list_animations(self.request_seq);
        }
        let has_part_anim = self.enable_part_anim
            && self.rig.as_ref().is_some_and(|r| r.parts.values().any(|p| p.anim_clip.is_some()));
        if self.animate_pose || self.auto_blink || has_part_anim || (self.rig.is_some() && !self.db_solver.is_settled()) {
            self.mesh_dirty = true;
            ctx.request_repaint();
        } else if self.is_loading_assets || self.video_recorder.is_some() || self.pending_start_rec || self.pending_screenshot {
            ctx.request_repaint();
        }
        if self.mesh_dirty {
            self.rebuild_scene_meshes(t);
        }

        self.draw_top_bar(ctx);
        self.draw_left_panel(ctx);
        self.draw_right_panel(ctx);
        self.draw_pose_browser_window(ctx);
        self.draw_tag_editor_modal(ctx);
        self.draw_advanced_costume_modal(ctx);
        self.draw_copy_clothes_modal(ctx);
        self.draw_copy_accessories_modal(ctx);
        self.draw_item_picker_window(ctx);
        self.draw_console(ctx, t);

        if let Some(rs) = frame.wgpu_render_state() {
            self.draw_viewport(ctx, rs, t);
        }
        self.sync_config_autosave(t);
    }

    fn on_exit(&mut self) {
        if let Some(rec) = self.video_recorder.take() {
            let _ = rec.finish();
        }
        let cur = self.capture_config();
        if cur != self.last_saved_config || !self.config_path.exists() {
            let _ = cur.save_atomic(&self.config_path);
        }
    }
}

fn srgb_to_linear_f32(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_f32(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Edit a Koikatsu sRGB `[f32; 4]` (0..1) color in egui without double-gamma shift.
/// NEVER call `ui.color_edit_button_rgba_unmultiplied` directly on card sRGB colors because
/// egui interprets `[f32; 4]` as LINEAR RGB while `renderer.rs` applies `srgb_to_linear` again!
fn edit_srgb_rgba(ui: &mut egui::Ui, srgb: &mut [f32; 4]) -> bool {
    let mut lin = [
        srgb_to_linear_f32(srgb[0]),
        srgb_to_linear_f32(srgb[1]),
        srgb_to_linear_f32(srgb[2]),
        srgb[3].clamp(0.0, 1.0),
    ];
    if ui.color_edit_button_rgba_unmultiplied(&mut lin).changed() {
        srgb[0] = linear_to_srgb_f32(lin[0]);
        srgb[1] = linear_to_srgb_f32(lin[1]);
        srgb[2] = linear_to_srgb_f32(lin[2]);
        srgb[3] = lin[3].clamp(0.0, 1.0);
        true
    } else {
        false
    }
}

/// Edit an sRGB `[f32; 3]` (0..1) color in egui without double-gamma shift.
fn edit_srgb_rgb(ui: &mut egui::Ui, srgb: &mut [f32; 3]) -> bool {
    let mut lin = [
        srgb_to_linear_f32(srgb[0]),
        srgb_to_linear_f32(srgb[1]),
        srgb_to_linear_f32(srgb[2]),
    ];
    if ui.color_edit_button_rgb(&mut lin).changed() {
        srgb[0] = linear_to_srgb_f32(lin[0]);
        srgb[1] = linear_to_srgb_f32(lin[1]);
        srgb[2] = linear_to_srgb_f32(lin[2]);
        true
    } else {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AbmField {
    UniformScale,
    Length,
}

fn get_abm_bone_value(
    abm: &HashMap<String, Vec<crate::card::AbmBoneModifier>>,
    bone: &str,
    coord_idx: usize,
    field: AbmField,
) -> f32 {
    let Some(m) = abm.get(bone).and_then(|v| v.get(coord_idx).or_else(|| v.first())) else {
        return 1.0;
    };
    match field {
        AbmField::UniformScale => (m.scale[0] + m.scale[1] + m.scale[2]) / 3.0,
        AbmField::Length => m.length,
    }
}

fn set_abm_bone_value(
    abm: &mut HashMap<String, Vec<crate::card::AbmBoneModifier>>,
    bone: &str,
    coord_idx: usize,
    field: AbmField,
    val: f32,
) {
    let entry = abm
        .entry(bone.to_string())
        .or_insert_with(|| vec![crate::card::AbmBoneModifier::default()]);
    if entry.is_empty() {
        entry.push(crate::card::AbmBoneModifier::default());
    }
    let idx = if entry.len() > 1 && coord_idx < entry.len() {
        coord_idx
    } else {
        0
    };
    let m = &mut entry[idx];
    match field {
        AbmField::UniformScale => m.scale = [val, val, val],
        AbmField::Length => m.length = val,
    }
}

fn get_abm_pair_value(
    abm: &HashMap<String, Vec<crate::card::AbmBoneModifier>>,
    bone_l: &str,
    bone_r: &str,
    coord_idx: usize,
    side: u8,
    field: AbmField,
) -> f32 {
    match side {
        1 => get_abm_bone_value(abm, bone_l, coord_idx, field),
        2 => get_abm_bone_value(abm, bone_r, coord_idx, field),
        _ => {
            let l = get_abm_bone_value(abm, bone_l, coord_idx, field);
            let r = get_abm_bone_value(abm, bone_r, coord_idx, field);
            (l + r) * 0.5
        }
    }
}

fn set_abm_pair_value(
    abm: &mut HashMap<String, Vec<crate::card::AbmBoneModifier>>,
    bone_l: &str,
    bone_r: &str,
    coord_idx: usize,
    side: u8,
    field: AbmField,
    val: f32,
) {
    match side {
        1 => set_abm_bone_value(abm, bone_l, coord_idx, field, val),
        2 => set_abm_bone_value(abm, bone_r, coord_idx, field, val),
        _ => {
            set_abm_bone_value(abm, bone_l, coord_idx, field, val);
            set_abm_bone_value(abm, bone_r, coord_idx, field, val);
        }
    }
}

fn draw_icon_collapsing_section(
    ui: &mut egui::Ui,
    title: &str,
    icon: egui::ImageSource<'static>,
    title_color: Option<Color32>,
    default_open: bool,
    add_body: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.make_persistent_id(format!("face_sec_{title}"));
    let tint = title_color.unwrap_or(Color32::from_rgb(218, 224, 240));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let header_res = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let toggle_res = state.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
        let icon_res = ui.add(
            egui::Image::new(icon)
                .fit_to_exact_size(egui::vec2(18.0, 18.0))
                .tint(tint)
                .sense(egui::Sense::click()),
        );
        let mut rt = RichText::new(title).strong().size(12.5);
        if let Some(c) = title_color {
            rt = rt.color(c);
        }
        let lbl_res = ui.add(egui::Label::new(rt).selectable(false).sense(egui::Sense::click()));
        if (icon_res.clicked() || lbl_res.clicked()) && !toggle_res.clicked() {
            state.toggle(ui);
        }
        if icon_res.hovered() || lbl_res.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    });
    state.show_body_indented(&header_res.response, ui, add_body);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_config_roundtrips_to_separate_json_file() {
        let tmp_path = std::env::temp_dir().join("koirustsu_test_config_roundtrip.json");
        let _ = std::fs::remove_file(&tmp_path);
        let mut cfg = AppConfig::default();
        assert!(!cfg.advanced_chara_edit, "advanced_chara_edit must be hidden by default");
        cfg.abdata_dir = r"D:\Games\Koikatsu\abdata".to_string();
        cfg.bg_mode = BgMode::Static;
        cfg.static_bg_color = [0.22, 0.33, 0.44];
        cfg.shadow_density = 62.5;
        cfg.outline_thickness = 18.0;
        cfg.enable_hair_physics = false;
        cfg.advanced_chara_edit = true;
        cfg.pose_browser_columns = 4;
        cfg.pose_browser_show_preview_slots = false;

        cfg.save_atomic(&tmp_path).expect("save config.json");
        assert!(tmp_path.exists());

        let loaded = AppConfig::load(&tmp_path).expect("load config.json");
        assert_eq!(loaded, cfg);

        // Partial/legacy JSON with missing new fields must load cleanly via #[serde(default)]
        std::fs::write(&tmp_path, r#"{"shadow_density": 42.0, "pose_browser_columns": 99}"#).unwrap();
        let partial = AppConfig::load(&tmp_path).expect("load partial config");
        assert!((partial.shadow_density - 42.0).abs() < 1e-4);
        assert_eq!(partial.pose_browser_columns, 6, "out-of-range columns should clamp to 6");
        assert!(partial.enable_breast_physics, "missing fields must fall back to defaults");
        assert!(!partial.advanced_chara_edit, "missing advanced_chara_edit must default to false");

        let _ = std::fs::remove_file(&tmp_path);
    }

    #[test]
    fn abm_bone_helpers_edit_single_and_paired_sides() {
        let mut abm: HashMap<String, Vec<crate::card::AbmBoneModifier>> = HashMap::new();
        assert!((get_abm_bone_value(&abm, "cf_J_FaceBase", 0, AbmField::UniformScale) - 1.0).abs() < 1e-6);
        set_abm_bone_value(&mut abm, "cf_J_FaceBase", 0, AbmField::UniformScale, 1.25);
        set_abm_bone_value(&mut abm, "cf_J_FaceBase", 0, AbmField::Length, 0.85);
        assert!((get_abm_bone_value(&abm, "cf_J_FaceBase", 0, AbmField::UniformScale) - 1.25).abs() < 1e-6);
        assert!((get_abm_bone_value(&abm, "cf_J_FaceBase", 0, AbmField::Length) - 0.85).abs() < 1e-6);

        // Paired Left/Right editing
        set_abm_pair_value(&mut abm, "cf_J_EarUp_L", "cf_J_EarUp_R", 0, 1, AbmField::UniformScale, 1.4);
        set_abm_pair_value(&mut abm, "cf_J_EarUp_L", "cf_J_EarUp_R", 0, 2, AbmField::UniformScale, 0.8);
        assert!((get_abm_pair_value(&abm, "cf_J_EarUp_L", "cf_J_EarUp_R", 0, 1, AbmField::UniformScale) - 1.4).abs() < 1e-6);
        assert!((get_abm_pair_value(&abm, "cf_J_EarUp_L", "cf_J_EarUp_R", 0, 2, AbmField::UniformScale) - 0.8).abs() < 1e-6);
        assert!((get_abm_pair_value(&abm, "cf_J_EarUp_L", "cf_J_EarUp_R", 0, 0, AbmField::UniformScale) - 1.1).abs() < 1e-6);

        // Both resets both sides
        set_abm_pair_value(&mut abm, "cf_J_EarUp_L", "cf_J_EarUp_R", 0, 0, AbmField::UniformScale, 1.0);
        assert!((get_abm_bone_value(&abm, "cf_J_EarUp_L", 0, AbmField::UniformScale) - 1.0).abs() < 1e-6);
        assert!((get_abm_bone_value(&abm, "cf_J_EarUp_R", 0, AbmField::UniformScale) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn srgb_linear_color_picker_roundtrip_is_exact() {
        // Yellow-orange sRGB (1.0, 0.72, 0.0) and blue (0.0, 0.45, 1.0) must roundtrip without double-gamma shift
        for &c in &[0.0f32, 0.02, 0.04045, 0.15, 0.45, 0.72, 0.9, 1.0] {
            let lin = srgb_to_linear_f32(c);
            let back = linear_to_srgb_f32(lin);
            assert!((back - c).abs() < 1e-5, "sRGB roundtrip mismatch for {c}: got {back}");
        }
    }
}
