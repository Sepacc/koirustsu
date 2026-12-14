#![allow(dead_code)]
//! Persistent background Python asset extractor bridge (no console window, pipe JSON IPC).

use crate::card::KoikatsuCard;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize)]
pub struct ModSlotRef {
    pub mod_id: String,
    pub slot: i32,
    pub category: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractCardRequest {
    pub seq: u64,
    pub head_id: i32,
    pub hair: [i32; 4],
    pub clothes: [i32; 9],
    pub sub_parts: [i32; 3],
    pub accessories: Vec<AccReq>,
    pub hair_mods: [Option<ModSlotRef>; 4],
    pub cloth_mods: [Option<ModSlotRef>; 9],
    pub sub_part_mods: [Option<ModSlotRef>; 3],
    pub face_mods: HashMap<String, ModSlotRef>,
    pub pattern_mods: HashMap<i32, ModSlotRef>,
    pub emblem_mods: HashMap<i32, ModSlotRef>,
    pub eyebrow_id: i32,
    pub white_id: i32,
    pub eye_l_id: i32,
    pub eye_r_id: i32,
    pub eye_grad_l_id: i32,
    pub eye_grad_r_id: i32,
    pub hl_up_id: i32,
    pub hl_down_id: i32,
    pub eyeline_up_id: i32,
    pub eyeline_down_id: i32,
    pub cheek_id: i32,
    pub nose_id: i32,
    pub eyeshadow_id: i32,
    pub lip_id: i32,
    pub lip_line_id: i32,
    pub gloss_id: i32,
    pub nip_id: i32,
    pub detail_id: i32,
    pub body_detail_id: i32,
    pub body_paint_id: [i32; 2],
    pub face_paint_id: [i32; 2],
    pub mole_id: i32,
    pub sunburn_id: i32,
    pub underhair_id: i32,
    pub patterns: Vec<i32>,
    pub emblems: Vec<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncensor_body: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccReq {
    pub slot: usize,
    #[serde(rename = "type")]
    pub acc_type: i32,
    pub id: i32,
    pub mod_ref: Option<ModSlotRef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractTextureRequest {
    pub action: String,
    pub seq: u64,
    pub key: String,
    pub cat_no: i32,
    pub item_id: i32,
    pub tex_col: String,
    pub mod_ref: Option<ModSlotRef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListAnimationsRequest {
    pub action: String,
    pub seq: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractAnimationRequest {
    pub action: String,
    pub seq: u64,
    pub bundle: String,
    pub clip: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AnimCatalogEntry {
    pub name: String,
    #[serde(default)]
    pub name_raw: String,
    pub category: String,
    pub bundle: String,
    pub clip: String,
    #[serde(default)]
    pub group: i32,
    #[serde(default)]
    pub cat_id: i32,
    #[serde(default)]
    pub no: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PoseFileEntry {
    pub name: String,
    #[serde(default)]
    pub name_raw: String,
    pub folder: String,
    pub path: String,
    #[serde(default)]
    pub group: i32,
    #[serde(default)]
    pub category: i32,
    #[serde(default)]
    pub no: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StudioBoneEntry {
    pub bone: String,
    #[serde(default)]
    pub group: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PartPaths {
    pub key: String,
    pub meta: String,
    pub bin: String,
    #[serde(default)]
    pub hide_bot: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BasePaths {
    pub meta: String,
    pub bin: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UncensorEntry {
    pub guid: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtractResponse {
    pub ok: bool,
    #[serde(default)]
    pub seq: u64,
    pub base: BasePaths,
    pub catalog: String,
    #[serde(default)]
    pub parts: HashMap<String, PartPaths>,
    #[serde(default)]
    pub textures: HashMap<String, String>,
    #[serde(default)]
    pub uncensors: Vec<UncensorEntry>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

pub enum BackendMsg {
    Ready(ExtractResponse),
    TextureReady { seq: u64, key: String, path: Option<String> },
    AnimationsListed {
        seq: u64,
        animations: Vec<AnimCatalogEntry>,
        studio_bones: HashMap<i32, StudioBoneEntry>,
        poses: Vec<PoseFileEntry>,
    },
    AnimationExtracted {
        seq: u64,
        bundle: String,
        clip: String,
        path: Option<String>,
        error: Option<String>,
    },
    Error(String),
}

pub fn build_request(card: &KoikatsuCard, coord_idx: usize, seq: u64) -> ExtractCardRequest {
    let find_uar = |prop_suffix: &str, cat_filter: Option<i32>| -> Option<ModSlotRef> {
        card.uar_info
            .iter()
            .find(|u| {
                (u.property == prop_suffix || u.property.ends_with(prop_suffix))
                    && cat_filter
                        .map(|c| u.category_no == 0 || u.category_no == c)
                        .unwrap_or(true)
            })
            .map(|u| ModSlotRef {
                mod_id: u.mod_id.clone(),
                slot: u.slot,
                category: u.category_no,
            })
    };
    let find_uar_any = |suffixes: &[&str], cat_filter: Option<i32>| -> Option<ModSlotRef> {
        for s in suffixes {
            if let Some(m) = find_uar(s, cat_filter) {
                return Some(m);
            }
        }
        None
    };

    let mut hair = [0i32; 4];
    for (i, hp) in card.custom.hair.parts.iter().take(4).enumerate() {
        hair[i] = hp.id;
    }
    let hair_mods = [
        find_uar("ChaFileHair.HairBack", Some(101)),
        find_uar("ChaFileHair.HairFront", Some(102)),
        find_uar("ChaFileHair.HairSide", Some(103)),
        find_uar("ChaFileHair.HairOption", Some(104)),
    ];

    let coord = card.coordinates.get(coord_idx).or_else(|| card.coordinates.first());
    let mut clothes = [0i32; 9];
    let mut sub_parts = [0i32; 3];
    let mut accessories = Vec::new();
    let mut patterns = Vec::new();
    let mut emblems = Vec::new();
    let mut cloth_mods: [Option<ModSlotRef>; 9] = Default::default();
    let mut sub_part_mods: [Option<ModSlotRef>; 3] = Default::default();
    let mut pattern_mods: HashMap<i32, ModSlotRef> = HashMap::new();
    let mut emblem_mods: HashMap<i32, ModSlotRef> = HashMap::new();
    let outfit_prefix = format!("outfit{coord_idx}.");

    let cloth_prop_names: [&[&str]; 9] = [
        &["ChaFileClothes.ClothesTop"],
        &["ChaFileClothes.ClothesBot"],
        &["ChaFileClothes.ClothesBra"],
        &["ChaFileClothes.ClothesShorts"],
        &["ChaFileClothes.ClothesGloves"],
        &["ChaFileClothes.ClothesPants", "ChaFileClothes.ClothesPanst"],
        &["ChaFileClothes.ClothesSocks"],
        &["ChaFileClothes.ClothesShoesInner"],
        &["ChaFileClothes.ClothesShoesOuter"],
    ];
    for (i, pnames) in cloth_prop_names.iter().enumerate() {
        for pname in *pnames {
            let full = format!("{outfit_prefix}{pname}");
            if let Some(m) = find_uar(&full, None) {
                cloth_mods[i] = Some(m);
                break;
            }
        }
    }
    for (i, suffixes) in [
        &["ChaFileClothes.ClothesJacketSubA", "ChaFileClothes.ClothesSailorSubA", "ChaFileClothes.ClothesSubParts0"][..],
        &["ChaFileClothes.ClothesJacketSubB", "ChaFileClothes.ClothesSailorSubB", "ChaFileClothes.ClothesSubParts1"][..],
        &["ChaFileClothes.ClothesJacketSubC", "ChaFileClothes.ClothesSailorSubC", "ChaFileClothes.ClothesSubParts2"][..],
    ]
    .iter()
    .enumerate()
    {
        for pname in *suffixes {
            let full = format!("{outfit_prefix}{pname}");
            if let Some(m) = find_uar(&full, None) {
                sub_part_mods[i] = Some(m);
                break;
            }
        }
    }

    let cloth_pat_prefixes = [
        "ChaFileClothes.ClothesTopPattern",
        "ChaFileClothes.ClothesBotPattern",
        "ChaFileClothes.ClothesBraPattern",
        "ChaFileClothes.ClothesShortsPattern",
        "ChaFileClothes.ClothesGlovesPattern",
        "ChaFileClothes.ClothesPantsPattern",
        "ChaFileClothes.ClothesSocksPattern",
        "ChaFileClothes.ClothesShoesInnerPattern",
        "ChaFileClothes.ClothesShoesOuterPattern",
    ];
    let cloth_emb_prefixes = [
        "ChaFileClothes.ClothesTopEmblem",
        "ChaFileClothes.ClothesBotEmblem",
        "ChaFileClothes.ClothesBraEmblem",
        "ChaFileClothes.ClothesShortsEmblem",
        "ChaFileClothes.ClothesGlovesEmblem",
        "ChaFileClothes.ClothesPantsEmblem",
        "ChaFileClothes.ClothesSocksEmblem",
        "ChaFileClothes.ClothesShoesInnerEmblem",
        "ChaFileClothes.ClothesShoesOuterEmblem",
    ];

    if let Some(c) = coord {
        for (i, cp) in c.parts.iter().take(9).enumerate() {
            clothes[i] = cp.id;
            for (ci_idx, ci) in cp.color_info.iter().enumerate() {
                if ci.pattern > 0 {
                    let mod_ref = cloth_pat_prefixes
                        .get(i)
                        .and_then(|pref| find_uar(&format!("{outfit_prefix}{pref}{ci_idx}"), Some(430)));
                    if ci.pattern < 100_000_000 || mod_ref.is_some() {
                        if !patterns.contains(&ci.pattern) {
                            patterns.push(ci.pattern);
                        }
                        if let Some(m) = mod_ref {
                            pattern_mods.insert(ci.pattern, m);
                        }
                    }
                }
            }
            if cp.embleme_id > 0 {
                if !emblems.contains(&cp.embleme_id) {
                    emblems.push(cp.embleme_id);
                }
                if let Some(pref) = cloth_emb_prefixes.get(i) {
                    let prop = format!("{outfit_prefix}{pref}");
                    if let Some(m) = find_uar(&prop, Some(431)) {
                        emblem_mods.insert(cp.embleme_id, m);
                    }
                }
            }
            if cp.embleme_id_2 > 0 {
                if !emblems.contains(&cp.embleme_id_2) {
                    emblems.push(cp.embleme_id_2);
                }
                if let Some(pref) = cloth_emb_prefixes.get(i) {
                    let prop = format!("{outfit_prefix}{pref}2");
                    if let Some(m) = find_uar(&prop, Some(431)) {
                        emblem_mods.insert(cp.embleme_id_2, m);
                    }
                }
            }
        }
        for (i, sp) in c.sub_parts_id.iter().take(3).enumerate() {
            sub_parts[i] = *sp;
        }
        // Pre-index outfit accessory UAR entries by slot once: O(N + M) instead of O(N * M)!
        let mut acc_uar_preferred: HashMap<usize, ModSlotRef> = HashMap::new();
        let mut acc_uar_fallback: HashMap<usize, ModSlotRef> = HashMap::new();
        let acc_base_prefix = format!("{outfit_prefix}accessory");
        for u in &card.uar_info {
            if let Some(rest) = u.property.strip_prefix(&acc_base_prefix) {
                if let Some(dot) = rest.find('.') {
                    if let Ok(slot_num) = rest[..dot].parse::<usize>() {
                        let mref = ModSlotRef {
                            mod_id: u.mod_id.clone(),
                            slot: u.slot,
                            category: u.category_no,
                        };
                        if u.property.ends_with(".id") || u.property.ends_with("PartsInfo.id") {
                            acc_uar_preferred.entry(slot_num).or_insert(mref);
                        } else {
                            acc_uar_fallback.entry(slot_num).or_insert(mref);
                        }
                    }
                }
            }
        }
        for (slot, ap) in c.accessories.iter().enumerate() {
            let mod_ref = acc_uar_preferred
                .remove(&slot)
                .or_else(|| acc_uar_fallback.remove(&slot));
            if ap.acc_type > 120 && (ap.id >= 0 || mod_ref.is_some()) {
                accessories.push(AccReq {
                    slot,
                    acc_type: ap.acc_type,
                    id: ap.id,
                    mod_ref,
                });
            }
        }
    }

    let mut face_mods = HashMap::new();
    for (key, props, cat_opt) in [
        ("head", &["ChaFileFace.headId"][..], Some(100)),
        ("eyebrow", &["ChaFileFace.eyebrowId", "ChaFileMakeup.eyebrowId"][..], Some(406)),
        ("white", &["ChaFileFace.whiteId", "ChaFileFace.eyeWType"][..], Some(407)),
        ("eye_l", &["ChaFileFace.Pupil1", "ChaFileFace.pupil0"][..], Some(408)),
        ("eye_r", &["ChaFileFace.Pupil2", "ChaFileFace.pupil1"][..], Some(408)),
        ("eye_grad_l", &["ChaFileFace.PupilGradient1", "ChaFileFace.pupilGrad0"][..], Some(409)),
        ("eye_grad_r", &["ChaFileFace.PupilGradient2", "ChaFileFace.pupilGrad1"][..], Some(409)),
        ("hl_up", &["ChaFileFace.hlUpId"][..], Some(410)),
        ("hl_down", &["ChaFileFace.hlDownId"][..], Some(411)),
        ("eyeline_up", &["ChaFileFace.eyelineUpId"][..], Some(412)),
        ("eyeline_down", &["ChaFileFace.eyelineDownId"][..], Some(413)),
        ("cheek", &["ChaFileMakeup.cheekId"][..], Some(402)),
        ("nose", &["ChaFileFace.noseId"][..], Some(414)),
        ("eyeshadow", &["ChaFileMakeup.eyeshadowId"][..], Some(401)),
        ("lip", &["ChaFileMakeup.lipId"][..], Some(403)),
        ("lip_line", &["ChaFileFace.lipLineId"][..], Some(404)),
        ("face_detail", &["ChaFileFace.detailId"][..], Some(400)),
        ("body_detail", &["ChaFileBody.detailId"][..], Some(420)),
        ("hair_gloss", &["ChaFileHair.glossId"][..], Some(433)),
        ("nip", &["ChaFileBody.nipId"][..], Some(423)),
        ("body_paint_0", &["ChaFileBody.PaintID1", "ChaFileBody.paintId0", "ChaFileBody.Paint1"][..], Some(421)),
        ("body_paint_1", &["ChaFileBody.PaintID2", "ChaFileBody.paintId1", "ChaFileBody.Paint2"][..], Some(421)),
        ("face_paint_0", &["ChaFileMakeup.PaintID1", "ChaFileFace.PaintID1", "ChaFileMakeup.paintId0"][..], Some(405)),
        ("face_paint_1", &["ChaFileMakeup.PaintID2", "ChaFileFace.PaintID2", "ChaFileMakeup.paintId1"][..], Some(405)),
        ("mole", &["ChaFileFace.moleId"][..], Some(415)),
        ("sunburn", &["ChaFileBody.sunburnId"][..], Some(422)),
        ("underhair", &["ChaFileBody.underhairId"][..], Some(424)),
    ] {
        if let Some(m) = find_uar_any(props, cat_opt) {
            face_mods.insert(key.to_string(), m);
        }
    }

    ExtractCardRequest {
        seq,
        head_id: card.custom.face.head_id,
        hair,
        clothes,
        sub_parts,
        accessories,
        hair_mods,
        cloth_mods,
        sub_part_mods,
        face_mods,
        pattern_mods,
        emblem_mods,
        eyebrow_id: card.custom.face.eyebrow_id,
        white_id: card.custom.face.white_id,
        eye_l_id: card.custom.face.pupil[0].id,
        eye_r_id: card.custom.face.pupil[1].id,
        eye_grad_l_id: card.custom.face.pupil[0].grad_mask_id,
        eye_grad_r_id: card.custom.face.pupil[1].grad_mask_id,
        hl_up_id: card.custom.face.hl_up_id,
        hl_down_id: card.custom.face.hl_down_id,
        eyeline_up_id: card.custom.face.eyeline_up_id,
        eyeline_down_id: card.custom.face.eyeline_down_id,
        cheek_id: card.custom.face.cheek_id,
        nose_id: card.custom.face.nose_id,
        eyeshadow_id: card.custom.face.eyeshadow_id,
        lip_id: card.custom.face.lip_id,
        lip_line_id: card.custom.face.lip_line_id,
        gloss_id: card.custom.hair.gloss_id,
        nip_id: card.custom.body.nip_id,
        detail_id: card.custom.face.detail_id,
        body_detail_id: card.custom.body.detail_id,
        body_paint_id: card.custom.body.paint_id,
        face_paint_id: card.custom.face.paint_id,
        mole_id: card.custom.face.mole_id,
        sunburn_id: card.custom.body.sunburn_id,
        underhair_id: card.custom.body.underhair_id,
        patterns,
        emblems,
        uncensor_body: card.uncensor_body_guid.clone(),
    }
}

enum BackendCmd {
    Card(ExtractCardRequest),
    Texture(ExtractTextureRequest),
    ListAnimations(ListAnimationsRequest),
    ExtractAnimation(ExtractAnimationRequest),
}

pub struct BackendWorker {
    req_tx: Sender<BackendCmd>,
    pub res_rx: Receiver<BackendMsg>,
}

impl BackendWorker {
    pub fn spawn(
        python_exe: String,
        script_path: PathBuf,
        abdata_dir: PathBuf,
        cache_dir: PathBuf,
    ) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<BackendCmd>();
        let (res_tx, res_rx) = mpsc::channel::<BackendMsg>();

        std::thread::spawn(move || {
            let mut child: Option<Child> = None;
            let mut stdin_pipe = None;
            let mut stdout_reader = None;

            let mut backlog = std::collections::VecDeque::new();
            loop {
                let mut cmd_item = match backlog.pop_front() {
                    Some(c) => c,
                    None => match req_rx.recv() {
                        Ok(c) => c,
                        Err(_) => break,
                    },
                };
                if matches!(cmd_item, BackendCmd::Card(_)) {
                    while let Ok(newer) = req_rx.try_recv() {
                        if matches!(newer, BackendCmd::Card(_)) {
                            cmd_item = newer;
                        } else {
                            backlog.push_back(newer);
                        }
                    }
                }

                if !abdata_dir.exists() {
                    let msg = format!("abdata not found: {}", abdata_dir.display());
                    crate::logger::error("backend", &msg);
                    let _ = res_tx.send(BackendMsg::Error(msg));
                    continue;
                }
                if !script_path.exists() {
                    let msg = format!("Backend script missing: {}", script_path.display());
                    crate::logger::error("backend", &msg);
                    let _ = res_tx.send(BackendMsg::Error(msg));
                    continue;
                }

                let need_spawn = child
                    .as_mut()
                    .map(|c| c.try_wait().ok().flatten().is_some())
                    .unwrap_or(true);
                if need_spawn {
                    let _ = std::fs::create_dir_all(&cache_dir);
                    let mut cmd = Command::new(&python_exe);
                    cmd.arg(&script_path)
                        .arg("--abdata")
                        .arg(&abdata_dir)
                        .arg("--cache")
                        .arg(&cache_dir)
                        .arg("--mode")
                        .arg("server")
                        .env("PYTHONIOENCODING", "utf-8")
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped());
                    #[cfg(windows)]
                    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

                    match cmd.spawn() {
                        Ok(mut c) => {
                            stdin_pipe = c.stdin.take();
                            stdout_reader = c.stdout.take().map(BufReader::new);
                            if let Some(serr) = c.stderr.take() {
                                std::thread::spawn(move || {
                                    let reader = BufReader::new(serr);
                                    for line in reader.lines().map_while(Result::ok) {
                                        let trimmed = line.trim();
                                        if !trimmed.is_empty() {
                                            crate::logger::warn("python", trimmed);
                                        }
                                    }
                                });
                            }
                            child = Some(c);
                        }
                        Err(e) => {
                            let msg = format!("Python spawn error: {e}");
                            crate::logger::error("backend", &msg);
                            let _ = res_tx.send(BackendMsg::Error(msg));
                            continue;
                        }
                    }
                }

                if let (Some(sin), Some(sout)) = (&mut stdin_pipe, &mut stdout_reader) {
                    let line = match &cmd_item {
                        BackendCmd::Card(r) => serde_json::to_string(r),
                        BackendCmd::Texture(r) => serde_json::to_string(r),
                        BackendCmd::ListAnimations(r) => serde_json::to_string(r),
                        BackendCmd::ExtractAnimation(r) => serde_json::to_string(r),
                    };
                    let Ok(line) = line else {
                        continue;
                    };
                    if writeln!(sin, "{line}").is_err() || sin.flush().is_err() {
                        child = None;
                        crate::logger::error("backend", "Backend pipe closed");
                        let _ = res_tx.send(BackendMsg::Error("Backend pipe closed".into()));
                        continue;
                    }
                    let mut resp_line = String::new();
                    match sout.read_line(&mut resp_line) {
                        Ok(n) if n > 0 => {
                            let trimmed = resp_line.trim();
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
                                let act = v.get("action").and_then(|a| a.as_str());
                                if act == Some("extract_texture") {
                                    let seq = v.get("seq").and_then(|s| s.as_u64()).unwrap_or(0);
                                    let key = v.get("key").and_then(|s| s.as_str()).unwrap_or("").to_string();
                                    let path = v.get("path").and_then(|s| s.as_str()).map(|s| s.to_string());
                                    if path.is_none() {
                                        crate::logger::warn("backend", format!("texture not found: {key}"));
                                    }
                                    let _ = res_tx.send(BackendMsg::TextureReady { seq, key, path });
                                    continue;
                                } else if act == Some("list_animations") {
                                    let seq = v.get("seq").and_then(|s| s.as_u64()).unwrap_or(0);
                                    let animations: Vec<AnimCatalogEntry> = v
                                        .get("animations")
                                        .cloned()
                                        .and_then(|x| serde_json::from_value(x).ok())
                                        .unwrap_or_default();
                                    let raw_sb: HashMap<String, StudioBoneEntry> = v
                                        .get("studio_bones")
                                        .cloned()
                                        .and_then(|x| serde_json::from_value(x).ok())
                                        .unwrap_or_default();
                                    let studio_bones = raw_sb
                                        .into_iter()
                                        .filter_map(|(k, val)| k.parse::<i32>().ok().map(|id| (id, val)))
                                        .collect();
                                    let poses: Vec<PoseFileEntry> = v
                                        .get("poses")
                                        .cloned()
                                        .and_then(|x| serde_json::from_value(x).ok())
                                        .unwrap_or_default();
                                    let _ = res_tx.send(BackendMsg::AnimationsListed {
                                        seq,
                                        animations,
                                        studio_bones,
                                        poses,
                                    });
                                    continue;
                                } else if act == Some("extract_animation") {
                                    let seq = v.get("seq").and_then(|s| s.as_u64()).unwrap_or(0);
                                    let bundle = v.get("bundle").and_then(|s| s.as_str()).unwrap_or("").to_string();
                                    let clip = v.get("clip").and_then(|s| s.as_str()).unwrap_or("").to_string();
                                    let path = v.get("path").and_then(|s| s.as_str()).map(|s| s.to_string());
                                    let error = v.get("error").and_then(|s| s.as_str()).map(|s| s.to_string());
                                    let _ = res_tx.send(BackendMsg::AnimationExtracted {
                                        seq,
                                        bundle,
                                        clip,
                                        path,
                                        error,
                                    });
                                    continue;
                                } else if v.get("ok").and_then(|o| o.as_bool()) == Some(false) {
                                    let msg = v
                                        .get("error")
                                        .and_then(|e| e.as_str())
                                        .unwrap_or("Unknown backend error")
                                        .to_string();
                                    crate::logger::error("backend", &msg);
                                    let _ = res_tx.send(BackendMsg::Error(msg));
                                    continue;
                                }
                            }
                            match serde_json::from_str::<ExtractResponse>(trimmed) {
                                Ok(resp) if resp.ok => {
                                    let _ = res_tx.send(BackendMsg::Ready(resp));
                                }
                                Ok(resp) => {
                                    let msg = resp.error.unwrap_or_else(|| "Unknown backend error".into());
                                    crate::logger::error("backend", &msg);
                                    let _ = res_tx.send(BackendMsg::Error(msg));
                                }
                                Err(e) => {
                                    let msg = format!("Backend JSON error: {e}");
                                    crate::logger::error("backend", &msg);
                                    let _ = res_tx.send(BackendMsg::Error(msg));
                                }
                            }
                        }
                        _ => {
                            child = None;
                            crate::logger::error("backend", "Backend EOF");
                            let _ = res_tx.send(BackendMsg::Error("Backend EOF".into()));
                        }
                    }
                }
            }

            if let Some(mut c) = child {
                let _ = c.kill();
            }
        });

        Self { req_tx, res_rx }
    }

    pub fn send(&self, req: ExtractCardRequest) {
        let _ = self.req_tx.send(BackendCmd::Card(req));
    }

    pub fn send_texture(
        &self,
        seq: u64,
        key: &str,
        cat_no: i32,
        item_id: i32,
        tex_col: &str,
        mod_ref: Option<ModSlotRef>,
    ) {
        let _ = self.req_tx.send(BackendCmd::Texture(ExtractTextureRequest {
            action: "extract_texture".to_string(),
            seq,
            key: key.to_string(),
            cat_no,
            item_id,
            tex_col: tex_col.to_string(),
            mod_ref,
        }));
    }

    pub fn send_list_animations(&self, seq: u64) {
        let _ = self.req_tx.send(BackendCmd::ListAnimations(ListAnimationsRequest {
            action: "list_animations".to_string(),
            seq,
        }));
    }

    pub fn send_extract_animation(&self, seq: u64, bundle: &str, clip: &str) {
        let _ = self.req_tx.send(BackendCmd::ExtractAnimation(ExtractAnimationRequest {
            action: "extract_animation".to_string(),
            seq,
            bundle: bundle.to_string(),
            clip: clip.to_string(),
        }));
    }
}

pub fn find_project_paths() -> (PathBuf, PathBuf) {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent();
        for _ in 0..5 {
            if let Some(d) = dir {
                candidates.push(d.to_path_buf());
                dir = d.parent();
            }
        }
    }
    candidates.push(PathBuf::from("c:/HDD/code/gemini antigrav/koikatsu/koiRUSTsu"));

    let script = candidates
        .iter()
        .map(|base| base.join("python/kk_backend.py"))
        .find(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("python/kk_backend.py"));
    let script = std::fs::canonicalize(&script).unwrap_or(script);
    let cache = script
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.join("cache"))
        .unwrap_or_else(|| PathBuf::from("cache"));
    let cache = std::fs::canonicalize(&cache).unwrap_or(cache);
    (script, cache)
}
