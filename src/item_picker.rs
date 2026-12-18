use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

use crate::backend::ModSlotRef;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemPickerTarget {
    HeadType,
    FaceDetail,
    Eyebrow,
    EyelineUp,
    EyelineDown,
    Sclera,
    HighlightUp,
    HighlightDown,
    EyeType(u8),     // 0=Both, 1=Left, 2=Right
    EyeGradient(u8), // 0=Both, 1=Left, 2=Right
    Nose,
    LipLine,
    Mole,
    Eyeshadow,
    Cheek,
    Lip,
    FacePaint(usize), // 0 or 1
}

impl ItemPickerTarget {
    pub fn cat_no(self) -> i32 {
        match self {
            Self::HeadType => 100,
            Self::FaceDetail => 400,
            Self::Eyeshadow => 401,
            Self::Cheek => 402,
            Self::Lip => 403,
            Self::LipLine => 404,
            Self::FacePaint(_) => 405,
            Self::Eyebrow => 406,
            Self::Sclera => 407,
            Self::EyeType(_) => 408,
            Self::EyeGradient(_) => 409,
            Self::HighlightUp => 410,
            Self::HighlightDown => 411,
            Self::EyelineUp => 412,
            Self::EyelineDown => 413,
            Self::Nose => 414,
            Self::Mole => 415,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::HeadType => "Face Type",
            Self::FaceDetail => "Face Overlay Type",
            Self::Eyebrow => "Eyebrow Type",
            Self::EyelineUp => "Upper Eyeliner Type",
            Self::EyelineDown => "Lower Eyeliner Type",
            Self::Sclera => "Sclera Type",
            Self::HighlightUp => "Upper Highlight Type",
            Self::HighlightDown => "Lower Highlight Type",
            Self::EyeType(0) => "Eye Type (Both)",
            Self::EyeType(1) => "Eye Type (Left)",
            Self::EyeType(_) => "Eye Type (Right)",
            Self::EyeGradient(0) => "Eye Gradient Type (Both)",
            Self::EyeGradient(1) => "Eye Gradient Type (Left)",
            Self::EyeGradient(_) => "Eye Gradient Type (Right)",
            Self::Nose => "Nose Type",
            Self::LipLine => "Lip Line Type",
            Self::Mole => "Mole Type",
            Self::Eyeshadow => "Eyeshadow Type",
            Self::Cheek => "Cheek Type",
            Self::Lip => "Lip Type",
            Self::FacePaint(0) => "Paint Type 01",
            Self::FacePaint(_) => "Paint Type 02",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PickerItem {
    pub cat_no: i32,
    pub id: i32,
    pub name: String,
    pub mod_id: Option<String>,
    pub mod_label: String,
    pub thumb_ab: String,
    pub thumb_tex: String,
    pub main_ab: String,
    pub is_empty: bool,
}

impl PickerItem {
    pub fn pref_key(&self) -> String {
        match &self.mod_id {
            Some(mid) => format!("{}:{}:{}", self.cat_no, mid, self.id),
            None => format!("{}:vanilla:{}", self.cat_no, self.id),
        }
    }

    pub fn thumb_cache_key(&self) -> String {
        format!("picker_thumb:{}", self.pref_key())
    }

    pub fn mod_group_id(&self) -> &str {
        self.mod_id.as_deref().unwrap_or("__vanilla__")
    }

    pub fn to_mod_ref(&self) -> Option<ModSlotRef> {
        self.mod_id.as_ref().map(|mid| ModSlotRef {
            mod_id: mid.clone(),
            category: self.cat_no,
            slot: self.id,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerDisplayMode {
    FilteredList,
    FavoritesOnly,
    HiddenOnly,
    AllItems,
}

impl PickerDisplayMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FilteredList => "Filtered List",
            Self::FavoritesOnly => "Favorites Only",
            Self::HiddenOnly => "Hidden Only",
            Self::AllItems => "All Items",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ItemPickerPrefs {
    pub favorites: BTreeSet<String>,
    pub hidden: BTreeSet<String>,
}

impl ItemPickerPrefs {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn is_favorite(&self, item: &PickerItem) -> bool {
        self.favorites.contains(&item.pref_key())
    }

    pub fn is_hidden(&self, item: &PickerItem) -> bool {
        self.hidden.contains(&item.pref_key())
    }

    pub fn toggle_favorite(&mut self, item: &PickerItem) {
        let k = item.pref_key();
        if !self.favorites.remove(&k) {
            self.favorites.insert(k);
        }
    }

    pub fn toggle_hidden(&mut self, item: &PickerItem) {
        let k = item.pref_key();
        if !self.hidden.remove(&k) {
            self.hidden.insert(k);
        }
    }

    pub fn set_mod_items_favorite(&mut self, items: &[PickerItem], mod_group: &str, fav: bool) {
        for it in items {
            if it.mod_group_id() == mod_group {
                let k = it.pref_key();
                if fav {
                    self.favorites.insert(k);
                } else {
                    self.favorites.remove(&k);
                }
            }
        }
    }

    pub fn set_mod_items_hidden(&mut self, items: &[PickerItem], mod_group: &str, hide: bool) {
        for it in items {
            if it.mod_group_id() == mod_group {
                let k = it.pref_key();
                if hide {
                    self.hidden.insert(k);
                } else {
                    self.hidden.remove(&k);
                }
            }
        }
    }

    pub fn matches_filter(&self, item: &PickerItem, mode: PickerDisplayMode, query_lower: &str) -> bool {
        let vis_ok = match mode {
            PickerDisplayMode::FilteredList => !self.is_hidden(item),
            PickerDisplayMode::FavoritesOnly => self.is_favorite(item),
            PickerDisplayMode::HiddenOnly => self.is_hidden(item),
            PickerDisplayMode::AllItems => true,
        };
        if !vis_ok {
            return false;
        }
        if query_lower.is_empty() {
            return true;
        }
        item.name.to_ascii_lowercase().contains(query_lower)
            || item.mod_label.to_ascii_lowercase().contains(query_lower)
            || item.id.to_string().contains(query_lower)
    }
}

pub struct ThumbRequest {
    pub cache_key: String,
    pub cat_no: i32,
    pub item_id: i32,
    pub mod_ref: Option<ModSlotRef>,
}

pub struct PickerSelection {
    pub target: ItemPickerTarget,
    pub item_id: i32,
    pub mod_ref: Option<ModSlotRef>,
}

pub struct ItemPickerState {
    pub loaded: bool,
    pub categories: HashMap<i32, Vec<PickerItem>>,
    pub active_target: Option<ItemPickerTarget>,
    pub search_query: String,
    pub display_mode: PickerDisplayMode,
    pub prefs: ItemPickerPrefs,
    pub prefs_path: PathBuf,
    pub info_banner: Option<String>,
    pub thumb_textures: HashMap<String, Option<egui::TextureHandle>>,
    pub pending_thumbs: HashSet<String>,
    rand_state: u64,
}

impl ItemPickerState {
    pub fn new(cache_dir: &Path) -> Self {
        let prefs_path = cache_dir.join("item_picker_prefs.json");
        let prefs = ItemPickerPrefs::load(&prefs_path);
        Self {
            loaded: false,
            categories: HashMap::new(),
            active_target: None,
            search_query: String::new(),
            display_mode: PickerDisplayMode::FilteredList,
            prefs,
            prefs_path,
            info_banner: None,
            thumb_textures: HashMap::new(),
            pending_thumbs: HashSet::new(),
            rand_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub fn ensure_loaded(&mut self, cache_dir: &Path) {
        if self.loaded {
            return;
        }
        let cat_path = cache_dir.join("catalog.json");
        let Ok(txt) = std::fs::read_to_string(&cat_path) else {
            return;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else {
            return;
        };

        let face_cats: [i32; 17] = [
            100, 400, 401, 402, 403, 404, 405, 406, 407, 408, 409, 410, 411, 412, 413, 414, 415,
        ];
        for &cat_no in &face_cats {
            let cat_key = cat_no.to_string();
            let mut list: Vec<PickerItem> = v
                .get("categories")
                .and_then(|c| c.get(&cat_key))
                .and_then(|m| m.as_object())
                .map(|obj| {
                    obj.iter()
                        .filter_map(|(k, item)| {
                            let id = k.parse::<i32>().ok()?;
                            let raw_name = item.get("Name").and_then(|x| x.as_str()).unwrap_or("");
                            let name = format_kk_item_name(raw_name, id);
                            let thumb_ab = item.get("ThumbAB").and_then(|x| x.as_str()).unwrap_or("0").to_string();
                            let thumb_tex = item.get("ThumbTex").and_then(|x| x.as_str()).unwrap_or("0").to_string();
                            let main_ab = item.get("MainAB").and_then(|x| x.as_str()).unwrap_or("0").to_string();
                            let is_empty = name == "None" || thumb_tex == "thumb_none";
                            Some(PickerItem {
                                cat_no,
                                id,
                                name,
                                mod_id: None,
                                mod_label: "Vanilla".to_string(),
                                thumb_ab,
                                thumb_tex,
                                main_ab,
                                is_empty,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            list.sort_by(|a, b| (!a.is_empty).cmp(&(!b.is_empty)).then(a.id.cmp(&b.id)));
            self.categories.insert(cat_no, list);
        }

        // Also index sideloader mod items from mod_catalog.json
        let mod_path = cache_dir.join("mod_catalog.json");
        if let Ok(mtxt) = std::fs::read_to_string(&mod_path) {
            if let Ok(mv) = serde_json::from_str::<serde_json::Value>(&mtxt) {
                if let Some(mods_obj) = mv.get("mods").and_then(|m| m.as_object()) {
                    for (mid, cats_val) in mods_obj {
                        let Some(cats_obj) = cats_val.as_object() else {
                            continue;
                        };
                        for &cat_no in &face_cats {
                            let cat_key = cat_no.to_string();
                            let Some(items_obj) = cats_obj.get(&cat_key).and_then(|x| x.as_object()) else {
                                continue;
                            };
                            let list = self.categories.entry(cat_no).or_default();
                            for (k, item) in items_obj {
                                let Ok(id) = k.parse::<i32>() else {
                                    continue;
                                };
                                let raw_name = item.get("Name").and_then(|x| x.as_str()).unwrap_or("");
                                let name = format_kk_item_name(raw_name, id);
                                let thumb_ab = item.get("ThumbAB").and_then(|x| x.as_str()).unwrap_or("0").to_string();
                                let thumb_tex = item.get("ThumbTex").and_then(|x| x.as_str()).unwrap_or("0").to_string();
                                let main_ab = item.get("MainAB").and_then(|x| x.as_str()).unwrap_or("0").to_string();
                                let mod_label = item
                                    .get("zip")
                                    .and_then(|x| x.as_str())
                                    .and_then(|zp| Path::new(zp).file_stem().and_then(|s| s.to_str()))
                                    .unwrap_or(mid.as_str())
                                    .to_string();
                                list.push(PickerItem {
                                    cat_no,
                                    id,
                                    name,
                                    mod_id: Some(mid.clone()),
                                    mod_label,
                                    thumb_ab,
                                    thumb_tex,
                                    main_ab,
                                    is_empty: false,
                                });
                            }
                        }
                    }
                }
            }
        }
        // Sort each category cleanly: Empty first, then vanilla by ID, then mods by label & ID
        for list in self.categories.values_mut() {
            list.sort_by(|a, b| {
                (!a.is_empty)
                    .cmp(&(!b.is_empty))
                    .then(a.mod_id.is_some().cmp(&b.mod_id.is_some()))
                    .then_with(|| a.mod_label.cmp(&b.mod_label))
                    .then(a.id.cmp(&b.id))
            });
        }
        self.loaded = !self.categories.values().all(|v| v.is_empty());
    }

    pub fn open(&mut self, target: ItemPickerTarget) {
        if self.active_target == Some(target) {
            self.active_target = None;
        } else {
            self.active_target = Some(target);
            self.info_banner = None;
        }
    }

    pub fn label_for(&self, cat_no: i32, item_id: i32, mod_id: Option<&str>) -> String {
        if let Some(list) = self.categories.get(&cat_no) {
            if let Some(mid) = mod_id {
                if let Some(it) = list.iter().find(|it| it.id == item_id && it.mod_id.as_deref() == Some(mid)) {
                    return it.name.clone();
                }
            }
            if let Some(it) = list.iter().find(|it| it.id == item_id && it.mod_id.is_none()) {
                return it.name.clone();
            }
            if let Some(it) = list.iter().find(|it| it.id == item_id) {
                return it.name.clone();
            }
        }
        if item_id == 0 && matches!(cat_no, 400 | 401 | 402 | 403 | 404 | 405 | 415) {
            "None".to_string()
        } else {
            format!("Item #{item_id}")
        }
    }

    pub fn on_thumb_ready(&mut self, ctx: &egui::Context, cache_key: String, path: Option<String>) {
        self.pending_thumbs.remove(&cache_key);
        let handle = path.and_then(|p| load_thumb_texture(ctx, &cache_key, Path::new(&p)));
        self.thumb_textures.insert(cache_key, handle);
    }

    fn next_rand(&mut self) -> usize {
        let mut x = self.rand_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rand_state = x;
        x as usize
    }

    pub fn draw_window(
        &mut self,
        ctx: &egui::Context,
        current_id: i32,
        current_mod_id: Option<&str>,
    ) -> (Option<PickerSelection>, Vec<ThumbRequest>) {
        let Some(target) = self.active_target else {
            return (None, Vec::new());
        };
        let cat_no = target.cat_no();
        let mut selection: Option<PickerSelection> = None;
        let mut thumb_reqs: Vec<ThumbRequest> = Vec::new();
        let mut keep_open = true;
        let mut prefs_dirty = false;

        let items_snapshot: Vec<PickerItem> = self.categories.get(&cat_no).cloned().unwrap_or_default();
        let q_lower = self.search_query.trim().to_ascii_lowercase();
        let filtered_indices: Vec<usize> = items_snapshot
            .iter()
            .enumerate()
            .filter(|(_, it)| self.prefs.matches_filter(it, self.display_mode, &q_lower))
            .map(|(i, _)| i)
            .collect();

        let cur_label = self.label_for(cat_no, current_id, current_mod_id);

        let max_win_size = ctx.screen_rect().size() * 0.90;

        egui::Window::new(target.title())
            .id(egui::Id::new("koirustsu_item_picker_v3"))
            .open(&mut keep_open)
            .movable(true)
            .resizable(true)
            .collapsible(false)
            .constrain(true)
            .default_pos(egui::pos2(360.0, 72.0))
            .default_size(Vec2::new(360.0, 480.0))
            .min_width(260.0)
            .min_height(280.0)
            .max_size(max_win_size)
            .show(ctx, |ui| {
                // Top navigation row: Random + Prev / Current Name / Next (strictly bounded so window never auto-expands)
                let top_w = ui.available_width();
                ui.allocate_ui_with_layout(
                    Vec2::new(top_w, 22.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("Random").size(11.0)).min_size(Vec2::new(54.0, 22.0)))
                            .clicked()
                            && !filtered_indices.is_empty()
                        {
                            let r = self.next_rand() % filtered_indices.len();
                            let it = &items_snapshot[filtered_indices[r]];
                            selection = Some(PickerSelection {
                                target,
                                item_id: it.id,
                                mod_ref: it.to_mod_ref(),
                            });
                        }
                        if ui.add(egui::Button::new("◀").min_size(Vec2::new(22.0, 22.0))).clicked()
                            && !filtered_indices.is_empty()
                        {
                            let cur_pos = filtered_indices
                                .iter()
                                .position(|&idx| {
                                    let it = &items_snapshot[idx];
                                    it.id == current_id && it.mod_id.as_deref() == current_mod_id
                                })
                                .unwrap_or(0);
                            let prev_pos = if cur_pos == 0 {
                                filtered_indices.len() - 1
                            } else {
                                cur_pos - 1
                            };
                            let it = &items_snapshot[filtered_indices[prev_pos]];
                            selection = Some(PickerSelection {
                                target,
                                item_id: it.id,
                                mod_ref: it.to_mod_ref(),
                            });
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new("▶").min_size(Vec2::new(22.0, 22.0))).clicked()
                                && !filtered_indices.is_empty()
                            {
                                let cur_pos = filtered_indices
                                    .iter()
                                    .position(|&idx| {
                                        let it = &items_snapshot[idx];
                                        it.id == current_id && it.mod_id.as_deref() == current_mod_id
                                    })
                                    .unwrap_or(0);
                                let next_pos = (cur_pos + 1) % filtered_indices.len();
                                let it = &items_snapshot[filtered_indices[next_pos]];
                                selection = Some(PickerSelection {
                                    target,
                                    item_id: it.id,
                                    mod_ref: it.to_mod_ref(),
                                });
                            }
                            let name_w = (ui.available_width() - 4.0).max(40.0);
                            ui.add_sized(
                                [name_w, 22.0],
                                egui::Label::new(RichText::new(&cur_label).strong().size(11.5)).truncate(),
                            );
                        });
                    },
                );

                if let Some(info) = &self.info_banner {
                    ui.add_space(2.0);
                    egui::Frame::new()
                        .fill(Color32::from_rgb(28, 34, 48))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.label(RichText::new(info).size(10.0).color(Color32::from_rgb(210, 225, 245)));
                        });
                }

                ui.add_space(4.0);

                // Pin bottom Search + Displaying bar BEFORE the ScrollArea so it never pushes Window height
                egui::TopBottomPanel::bottom("item_picker_bottom_bar")
                    .frame(egui::Frame::NONE)
                    .show_separator_line(true)
                    .show_inside(ui, |ui| {
                        ui.add_space(4.0);
                        let bot_w = ui.available_width();
                        ui.allocate_ui_with_layout(
                            Vec2::new(bot_w, 22.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui
                                    .add(egui::Button::new(RichText::new("Reset").size(10.5)).min_size(Vec2::new(46.0, 20.0)))
                                    .clicked()
                                {
                                    self.search_query.clear();
                                }
                                let input_w = (ui.available_width() - 6.0).max(60.0);
                                ui.add_sized(
                                    [input_w, 20.0],
                                    egui::TextEdit::singleline(&mut self.search_query).hint_text("Search..."),
                                );
                            },
                        );
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Displaying:").size(11.0));
                            egui::ComboBox::from_id_salt("item_picker_display_mode")
                                .selected_text(self.display_mode.label())
                                .width(135.0)
                                .show_ui(ui, |ui| {
                                    for mode in [
                                        PickerDisplayMode::FilteredList,
                                        PickerDisplayMode::FavoritesOnly,
                                        PickerDisplayMode::HiddenOnly,
                                        PickerDisplayMode::AllItems,
                                    ] {
                                        ui.selectable_value(&mut self.display_mode, mode, mode.label());
                                    }
                                });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{}/{}", filtered_indices.len(), items_snapshot.len()))
                                        .size(10.5)
                                        .color(Color32::from_rgb(150, 160, 180)),
                                );
                            });
                        });
                    });

                let grid_h = (ui.available_height() - 4.0).max(80.0);
                let avail_w = (ui.available_width() - 16.0).max(160.0);
                let spacing = 6.0;
                let cols = ((avail_w + spacing) / 92.0).floor().clamp(2.0, 8.0) as usize;
                let tile_w = ((avail_w - spacing * (cols as f32 - 1.0)) / cols as f32).floor().max(60.0);
                let tile_h = tile_w + 18.0;
                let num_rows = (filtered_indices.len() + cols - 1) / cols;

                let mut mod_fav_all_action: Option<(String, bool)> = None;
                let mut mod_hide_all_action: Option<(String, bool)> = None;

                egui::ScrollArea::vertical()
                    .id_salt(("item_picker_scroll", cat_no))
                    .max_width(avail_w + 16.0)
                    .max_height(grid_h)
                    .auto_shrink([false, false])
                    .show_rows(ui, tile_h + spacing, num_rows, |ui, row_range| {
                        for row in row_range {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(spacing, spacing);
                                for col in 0..cols {
                                    let flat = row * cols + col;
                                    let Some(&item_idx) = filtered_indices.get(flat) else {
                                        break;
                                    };
                                    let item = &items_snapshot[item_idx];
                                    let is_selected = item.id == current_id
                                        && (item.mod_id.as_deref() == current_mod_id
                                            || (current_mod_id.is_none() && item.mod_id.is_none()));
                                    let is_fav = self.prefs.is_favorite(item);
                                    let is_hid = self.prefs.is_hidden(item);

                                    // Request thumbnail lazily (at most 4 new requests per frame)
                                    let tkey = item.thumb_cache_key();
                                    if !item.is_empty
                                        && !item.thumb_tex.is_empty()
                                        && item.thumb_tex != "0"
                                        && !self.thumb_textures.contains_key(&tkey)
                                        && !self.pending_thumbs.contains(&tkey)
                                        && thumb_reqs.len() < 4
                                    {
                                        self.pending_thumbs.insert(tkey.clone());
                                        thumb_reqs.push(ThumbRequest {
                                            cache_key: tkey.clone(),
                                            cat_no: item.cat_no,
                                            item_id: item.id,
                                            mod_ref: item.to_mod_ref(),
                                        });
                                    }

                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(tile_w, tile_h),
                                        egui::Sense::click(),
                                    );

                                    let bg = if item.is_empty {
                                        Color32::from_rgb(14, 16, 22)
                                    } else if is_selected {
                                        Color32::from_rgb(48, 36, 56)
                                    } else if resp.hovered() {
                                        Color32::from_rgb(38, 44, 60)
                                    } else {
                                        Color32::from_rgb(26, 30, 42)
                                    };
                                    let border = if is_selected {
                                        Stroke::new(2.0, Color32::from_rgb(235, 90, 150))
                                    } else if is_fav {
                                        Stroke::new(1.5, Color32::from_rgb(245, 200, 90))
                                    } else if resp.hovered() {
                                        Stroke::new(1.2, Color32::from_rgb(120, 150, 210))
                                    } else {
                                        Stroke::new(1.0, Color32::from_rgb(52, 60, 80))
                                    };

                                    let p = ui.painter();
                                    p.rect(rect, CornerRadius::same(6), bg, border, egui::StrokeKind::Inside);

                                    let img_rect = egui::Rect::from_min_max(
                                        rect.min + Vec2::new(3.0, 3.0),
                                        egui::pos2(rect.max.x - 3.0, rect.max.y - 19.0),
                                    );
                                    if item.is_empty {
                                        p.text(
                                            img_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "Empty",
                                            egui::FontId::proportional(13.0),
                                            Color32::from_rgb(220, 225, 235),
                                        );
                                    } else if let Some(Some(tex)) = self.thumb_textures.get(&tkey) {
                                        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                                        let tint = if is_hid {
                                            Color32::from_rgba_unmultiplied(180, 180, 180, 140)
                                        } else {
                                            Color32::WHITE
                                        };
                                        p.image(tex.id(), img_rect, uv, tint);
                                    } else {
                                        p.text(
                                            img_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            format!("#{}", item.id),
                                            egui::FontId::proportional(11.5),
                                            Color32::from_rgb(150, 162, 185),
                                        );
                                    }

                                    // Badges: Favorite star & Mod tag
                                    if is_fav {
                                        p.text(
                                            egui::pos2(rect.max.x - 5.0, rect.min.y + 4.0),
                                            egui::Align2::RIGHT_TOP,
                                            "★",
                                            egui::FontId::proportional(12.0),
                                            Color32::from_rgb(250, 210, 80),
                                        );
                                    }
                                    if item.mod_id.is_some() {
                                        let badge_rect = egui::Rect::from_min_size(
                                            egui::pos2(rect.min.x + 4.0, rect.min.y + 4.0),
                                            Vec2::new(26.0, 13.0),
                                        );
                                        p.rect_filled(
                                            badge_rect,
                                            CornerRadius::same(3),
                                            Color32::from_rgba_unmultiplied(20, 26, 40, 200),
                                        );
                                        p.text(
                                            badge_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "MOD",
                                            egui::FontId::proportional(8.5),
                                            Color32::from_rgb(130, 205, 255),
                                        );
                                    }

                                    // Footer label
                                    let label_rect = egui::Rect::from_min_max(
                                        egui::pos2(rect.min.x + 3.0, rect.max.y - 17.0),
                                        egui::pos2(rect.max.x - 3.0, rect.max.y - 2.0),
                                    );
                                    let clip_p = p.with_clip_rect(label_rect);
                                    clip_p.text(
                                        label_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        &item.name,
                                        egui::FontId::proportional(10.0),
                                        if is_hid {
                                            Color32::from_rgb(135, 140, 155)
                                        } else {
                                            Color32::from_rgb(220, 226, 240)
                                        },
                                    );

                                    if resp.clicked() {
                                        selection = Some(PickerSelection {
                                            target,
                                            item_id: item.id,
                                            mod_ref: item.to_mod_ref(),
                                        });
                                    }

                                    resp.on_hover_text(format!(
                                        "{}\nSource: {} (cat {} / id {})",
                                        item.name, item.mod_label, item.cat_no, item.id
                                    ))
                                    .context_menu(|ui| {
                                        ui.set_min_width(215.0);
                                        let fav_txt = if is_fav { "Unfavorite this item" } else { "Favorite this item" };
                                        if ui.button(fav_txt).clicked() {
                                            self.prefs.toggle_favorite(item);
                                            prefs_dirty = true;
                                            ui.close_menu();
                                        }
                                        let fav_list_txt = if is_fav {
                                            "Unfavorite all items from this mod on this list"
                                        } else {
                                            "Favorite all items from this mod on this list"
                                        };
                                        if ui.button(fav_list_txt).clicked() {
                                            self.prefs.set_mod_items_favorite(
                                                &items_snapshot,
                                                item.mod_group_id(),
                                                !is_fav,
                                            );
                                            prefs_dirty = true;
                                            ui.close_menu();
                                        }
                                        let fav_all_txt = if is_fav {
                                            "Unfavorite all items from this mod"
                                        } else {
                                            "Favorite all items from this mod"
                                        };
                                        if ui.button(fav_all_txt).clicked() {
                                            mod_fav_all_action = Some((item.mod_group_id().to_string(), !is_fav));
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        let hide_txt = if is_hid { "Unhide this item" } else { "Hide this item" };
                                        if ui.button(hide_txt).clicked() {
                                            self.prefs.toggle_hidden(item);
                                            prefs_dirty = true;
                                            ui.close_menu();
                                        }
                                        let hide_list_txt = if is_hid {
                                            "Unhide all items from this mod on this list"
                                        } else {
                                            "Hide all items from this mod on this list"
                                        };
                                        if ui.button(hide_list_txt).clicked() {
                                            self.prefs.set_mod_items_hidden(
                                                &items_snapshot,
                                                item.mod_group_id(),
                                                !is_hid,
                                            );
                                            prefs_dirty = true;
                                            ui.close_menu();
                                        }
                                        let hide_all_txt = if is_hid {
                                            "Unhide all items from this mod"
                                        } else {
                                            "Hide all items from this mod"
                                        };
                                        if ui.button(hide_all_txt).clicked() {
                                            mod_hide_all_action = Some((item.mod_group_id().to_string(), !is_hid));
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("Print item info").clicked() {
                                            let msg = format!(
                                                "[Item] {} | cat={} id={} | mod={} | ab={} | thumb={}:{}",
                                                item.name,
                                                item.cat_no,
                                                item.id,
                                                item.mod_label,
                                                item.main_ab,
                                                item.thumb_ab,
                                                item.thumb_tex
                                            );
                                            crate::logger::info("item_picker", msg.clone());
                                            self.info_banner = Some(msg);
                                            ui.close_menu();
                                        }
                                    });
                                }
                            });
                        }
                    });

                if let Some((mg, fav)) = mod_fav_all_action {
                    for list in self.categories.values() {
                        self.prefs.set_mod_items_favorite(list, &mg, fav);
                    }
                    prefs_dirty = true;
                }
                if let Some((mg, hide)) = mod_hide_all_action {
                    for list in self.categories.values() {
                        self.prefs.set_mod_items_hidden(list, &mg, hide);
                    }
                    prefs_dirty = true;
                }
            });

        if prefs_dirty {
            self.prefs.save(&self.prefs_path);
        }
        if !keep_open {
            self.active_target = None;
        }
        (selection, thumb_reqs)
    }
}

pub fn format_kk_item_name(raw: &str, id: i32) -> String {
    let trimmed = raw.trim();
    if trimmed == "なし" || trimmed.eq_ignore_ascii_case("none") {
        return "None".to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("タイプ") {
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
}

fn load_thumb_texture(ctx: &egui::Context, cache_key: &str, path: &Path) -> Option<egui::TextureHandle> {
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let color_image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture(cache_key, color_image, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_items() -> Vec<PickerItem> {
        vec![
            PickerItem {
                cat_no: 415,
                id: 0,
                name: "None".into(),
                mod_id: None,
                mod_label: "Vanilla".into(),
                thumb_ab: "0".into(),
                thumb_tex: "thumb_none".into(),
                main_ab: "0".into(),
                is_empty: true,
            },
            PickerItem {
                cat_no: 415,
                id: 1,
                name: "Mole 1".into(),
                mod_id: Some("mod.alpha".into()),
                mod_label: "Alpha Pack".into(),
                thumb_ab: "a".into(),
                thumb_tex: "t1".into(),
                main_ab: "a".into(),
                is_empty: false,
            },
            PickerItem {
                cat_no: 415,
                id: 2,
                name: "Mole 2".into(),
                mod_id: Some("mod.alpha".into()),
                mod_label: "Alpha Pack".into(),
                thumb_ab: "a".into(),
                thumb_tex: "t2".into(),
                main_ab: "a".into(),
                is_empty: false,
            },
        ]
    }

    #[test]
    fn item_picker_prefs_favorite_hide_and_filter() {
        let items = sample_items();
        let mut prefs = ItemPickerPrefs::default();
        assert!(prefs.matches_filter(&items[1], PickerDisplayMode::FilteredList, ""));
        assert!(!prefs.matches_filter(&items[1], PickerDisplayMode::FavoritesOnly, ""));

        prefs.set_mod_items_favorite(&items, "mod.alpha", true);
        assert!(prefs.is_favorite(&items[1]));
        assert!(prefs.is_favorite(&items[2]));
        assert!(!prefs.is_favorite(&items[0]));
        assert!(prefs.matches_filter(&items[1], PickerDisplayMode::FavoritesOnly, "mole"));

        prefs.toggle_hidden(&items[2]);
        assert!(!prefs.matches_filter(&items[2], PickerDisplayMode::FilteredList, ""));
        assert!(prefs.matches_filter(&items[2], PickerDisplayMode::HiddenOnly, ""));
        assert!(prefs.matches_filter(&items[2], PickerDisplayMode::AllItems, ""));

        let tmp = std::env::temp_dir().join("koirustsu_test_item_picker_prefs.json");
        prefs.save(&tmp);
        let reloaded = ItemPickerPrefs::load(&tmp);
        assert_eq!(reloaded, prefs);
        let _ = std::fs::remove_file(&tmp);
    }
}
