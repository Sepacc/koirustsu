#![allow(dead_code)]
//! Embedded SQLite card catalog database (`cache/cards.db`) for fast mtime-cached indexing,
//! thumbnails, custom tags, alias labels, and folder/trait metadata + filter query engine.

use crate::card::{peek_card_meta, peek_coordinate_meta};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogKind {
    Cards,
    Coordinates,
}

impl CatalogKind {
    fn table_name(self) -> &'static str {
        match self {
            CatalogKind::Cards => "cards",
            CatalogKind::Coordinates => "coordinates",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterState {
    Include,
    Exclude,
}

#[derive(Debug, Clone)]
pub struct CardEntry {
    pub path: PathBuf,
    pub path_key: String,
    pub rel_dir: String,
    pub dir_parts: Vec<String>,
    pub name: String,
    pub alias: String,
    pub nickname: String,
    pub traits: Vec<String>,
    pub user_tags: Vec<String>,
    pub thumb_png: Vec<u8>,
    pub hair_rgb: i32,
    pub eye_rgb: i32,
    pub eye_rgb_r: i32,
    pub bust_size: f32,
    pub clothes_count: i32,
    pub acc_count: i32,
}

pub const COLOR_BUCKETS: [(&str, &str, [u8; 3]); 11] = [
    ("black", "Black", [32, 32, 38]),
    ("white", "White", [235, 238, 244]),
    ("blonde", "Blonde", [242, 214, 108]),
    ("brown", "Brown", [136, 86, 56]),
    ("red", "Red", [214, 58, 64]),
    ("orange", "Orange", [236, 134, 58]),
    ("pink", "Pink", [242, 136, 186]),
    ("purple", "Purple", [150, 96, 210]),
    ("blue", "Blue", [74, 134, 232]),
    ("cyan", "Cyan", [72, 206, 214]),
    ("green", "Green", [86, 186, 106]),
];

pub const BUST_BUCKET_NAMES: [&str; 5] = ["Flat", "Small", "Med", "Large", "Huge"];
pub const BUST_BUCKET_SHORT: [&str; 5] = ["F", "S", "M", "L", "H"];
pub const HAIR_CUSTOM_BUCKET: (&str, &str, [u8; 3]) = ("custom", "Custom", [112, 96, 146]);

pub fn classify_rgb_bucket(rgb: i32) -> Option<&'static str> {
    if rgb == -2 {
        return Some("custom");
    }
    if rgb < 0 {
        return None;
    }
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let v = max;
    let s = if max > 1e-4 { delta / max } else { 0.0 };
    if v < 0.22 {
        return Some("black");
    }
    if s < 0.14 {
        return Some(if v < 0.36 { "black" } else { "white" });
    }
    let mut h = if delta < 1e-4 {
        0.0
    } else if (max - r).abs() < 1e-5 {
        60.0 * (((g - b) / delta) % 6.0)
    } else if (max - g).abs() < 1e-5 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    let bucket = if h >= 335.0 || h < 15.0 {
        if s < 0.55 && v > 0.65 {
            "pink"
        } else if v < 0.48 && s < 0.65 {
            "brown"
        } else {
            "red"
        }
    } else if h < 42.0 {
        if v < 0.56 {
            "brown"
        } else if h >= 30.0 && s < 0.65 && v > 0.72 {
            "blonde"
        } else {
            "orange"
        }
    } else if h < 68.0 {
        if v < 0.50 { "brown" } else { "blonde" }
    } else if h < 165.0 {
        "green"
    } else if h < 200.0 {
        "cyan"
    } else if h < 255.0 {
        "blue"
    } else if h < 305.0 {
        "purple"
    } else if v > 0.62 {
        "pink"
    } else {
        "purple"
    };
    Some(bucket)
}

pub fn bust_bucket_of(bust: f32) -> Option<u8> {
    if bust < 0.0 {
        return None;
    }
    Some(if bust < 0.25 {
        0
    } else if bust < 0.45 {
        1
    } else if bust < 0.65 {
        2
    } else if bust < 0.85 {
        3
    } else {
        4
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CountFilterMode {
    #[default]
    Any,
    Min,
    Max,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdvancedCardFilter {
    pub hair_color: Option<String>,
    pub eye_color: Option<String>,
    pub bust_bucket: Option<u8>,
    pub clothes_mode: CountFilterMode,
    pub clothes_val: i32,
    pub acc_mode: CountFilterMode,
    pub acc_val: i32,
}

impl Default for AdvancedCardFilter {
    fn default() -> Self {
        Self {
            hair_color: None,
            eye_color: None,
            bust_bucket: None,
            clothes_mode: CountFilterMode::Any,
            clothes_val: 0,
            acc_mode: CountFilterMode::Any,
            acc_val: 0,
        }
    }
}

impl AdvancedCardFilter {
    pub fn is_empty(&self) -> bool {
        self.hair_color.is_none()
            && self.eye_color.is_none()
            && self.bust_bucket.is_none()
            && self.clothes_mode == CountFilterMode::Any
            && self.acc_mode == CountFilterMode::Any
    }

    pub fn active_count(&self) -> usize {
        self.hair_color.is_some() as usize
            + self.eye_color.is_some() as usize
            + self.bust_bucket.is_some() as usize
            + (self.clothes_mode != CountFilterMode::Any) as usize
            + (self.acc_mode != CountFilterMode::Any) as usize
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn matches_card(&self, card: &CardEntry) -> bool {
        if let Some(ref hc) = self.hair_color {
            if classify_rgb_bucket(card.hair_rgb) != Some(hc.as_str()) {
                return false;
            }
        }
        if let Some(ref ec) = self.eye_color {
            let m_l = classify_rgb_bucket(card.eye_rgb) == Some(ec.as_str());
            let m_r = classify_rgb_bucket(card.eye_rgb_r) == Some(ec.as_str());
            if !m_l && !m_r {
                return false;
            }
        }
        if let Some(bb) = self.bust_bucket {
            if bust_bucket_of(card.bust_size) != Some(bb) {
                return false;
            }
        }
        match self.clothes_mode {
            CountFilterMode::Any => {}
            CountFilterMode::Min => {
                if card.clothes_count < 0 || card.clothes_count < self.clothes_val {
                    return false;
                }
            }
            CountFilterMode::Max => {
                if card.clothes_count < 0 || card.clothes_count > self.clothes_val {
                    return false;
                }
            }
        }
        match self.acc_mode {
            CountFilterMode::Any => {}
            CountFilterMode::Min => {
                if card.acc_count < 0 || card.acc_count < self.acc_val {
                    return false;
                }
            }
            CountFilterMode::Max => {
                if card.acc_count < 0 || card.acc_count > self.acc_val {
                    return false;
                }
            }
        }
        true
    }
}

impl CardEntry {
    pub fn display_name(&self) -> &str {
        if !self.alias.trim().is_empty() {
            &self.alias
        } else {
            &self.name
        }
    }
}

#[derive(Debug, Clone)]
pub struct FolderTile {
    pub name: String,
    pub rel_path: String,
    pub card_count: usize,
    pub preview_card_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct CardFilterSpec {
    pub text_terms: Vec<String>,
    pub exclude_terms: Vec<String>,
    pub include_tags: Vec<String>,
    pub exclude_tags: Vec<String>,
    pub include_folders: Vec<String>,
    pub exclude_folders: Vec<String>,
    pub advanced: AdvancedCardFilter,
}

impl CardFilterSpec {
    pub fn is_empty(&self) -> bool {
        self.text_terms.is_empty()
            && self.exclude_terms.is_empty()
            && self.include_tags.is_empty()
            && self.exclude_tags.is_empty()
            && self.include_folders.is_empty()
            && self.exclude_folders.is_empty()
            && self.advanced.is_empty()
    }

    pub fn from_query_and_pills(
        query: &str,
        tag_filters: &HashMap<String, FilterState>,
        folder_filters: &HashMap<String, FilterState>,
    ) -> Self {
        let mut spec = Self::default();
        for tok in split_query_tokens(query) {
            if tok.is_empty() {
                continue;
            }
            let (neg, body) = if let Some(rest) = tok.strip_prefix('-') {
                (true, rest)
            } else {
                (false, tok.as_str())
            };
            if body.is_empty() {
                continue;
            }
            if let Some(tag) = body.strip_prefix('#') {
                let t = tag.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    if neg {
                        spec.exclude_tags.push(t);
                    } else {
                        spec.include_tags.push(t);
                    }
                }
            } else if let Some(tag) = strip_prefix_ci(body, "tag:") {
                let t = tag.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    if neg {
                        spec.exclude_tags.push(t);
                    } else {
                        spec.include_tags.push(t);
                    }
                }
            } else if let Some(fld) = strip_prefix_ci(body, "folder:")
                .or_else(|| strip_prefix_ci(body, "dir:"))
                .or_else(|| body.strip_prefix('@'))
            {
                let f = fld.trim().to_ascii_lowercase();
                if !f.is_empty() {
                    if neg {
                        spec.exclude_folders.push(f);
                    } else {
                        spec.include_folders.push(f);
                    }
                }
            } else {
                let term = body.to_ascii_lowercase();
                if neg {
                    spec.exclude_terms.push(term);
                } else {
                    spec.text_terms.push(term);
                }
            }
        }

        for (tag, st) in tag_filters {
            let t = tag.trim().to_ascii_lowercase();
            if t.is_empty() {
                continue;
            }
            match st {
                FilterState::Include => spec.include_tags.push(t),
                FilterState::Exclude => spec.exclude_tags.push(t),
            }
        }
        for (fld, st) in folder_filters {
            let f = fld.trim().to_ascii_lowercase();
            if f.is_empty() {
                continue;
            }
            match st {
                FilterState::Include => spec.include_folders.push(f),
                FilterState::Exclude => spec.exclude_folders.push(f),
            }
        }
        spec
    }

    pub fn matches_card(&self, card: &CardEntry) -> bool {
        let card_has_tag = |needle: &str| -> bool {
            card.user_tags.iter().any(|t| {
                t.eq_ignore_ascii_case(needle) || contains_ascii_ci(t, needle)
            }) || card.traits.iter().any(|t| t.eq_ignore_ascii_case(needle))
        };
        let card_in_folder = |needle: &str| -> bool {
            card.rel_dir.eq_ignore_ascii_case(needle)
                || card.dir_parts.iter().any(|p| contains_ascii_ci(p, needle))
        };

        for inc_t in &self.include_tags {
            if !card_has_tag(inc_t) {
                return false;
            }
        }
        for exc_t in &self.exclude_tags {
            if card_has_tag(exc_t) {
                return false;
            }
        }
        for inc_f in &self.include_folders {
            if !card_in_folder(inc_f) {
                return false;
            }
        }
        for exc_f in &self.exclude_folders {
            if card_in_folder(exc_f) {
                return false;
            }
        }

        let matches_term = |term: &str| -> bool {
            contains_ascii_ci(&card.name, term)
                || (!card.alias.is_empty() && contains_ascii_ci(&card.alias, term))
                || (!card.nickname.is_empty() && contains_ascii_ci(&card.nickname, term))
                || (!card.rel_dir.is_empty() && contains_ascii_ci(&card.rel_dir, term))
                || card.user_tags.iter().any(|t| contains_ascii_ci(t, term))
                || card.traits.iter().any(|t| contains_ascii_ci(t, term))
                || contains_ascii_ci(&card.path_key, term)
        };

        for term in &self.text_terms {
            if !matches_term(term) {
                return false;
            }
        }
        for exc in &self.exclude_terms {
            if matches_term(exc) {
                return false;
            }
        }
        if !self.advanced.matches_card(card) {
            return false;
        }
        true
    }
}

#[inline]
fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let nb = needle_lower.as_bytes();
    if nb.is_empty() {
        return true;
    }
    let hb = haystack.as_bytes();
    if nb.len() > hb.len() {
        return false;
    }
    let first = nb[0];
    let first_upper = first.to_ascii_uppercase();
    let end = hb.len() - nb.len();
    let mut i = 0;
    while i <= end {
        let b = hb[i];
        if (b == first || b == first_upper) && hb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
            return true;
        }
        i += 1;
    }
    false
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn split_query_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn list_direct_subfolders(
    _root_dir: &Path,
    current_subpath: &str,
    cards: &[CardEntry],
    exclude_folders: &[String],
) -> Vec<FolderTile> {
    let depth = current_subpath.split('/').filter(|s| !s.is_empty()).count();
    let prefix_slash = if current_subpath.is_empty() {
        String::new()
    } else {
        format!("{current_subpath}/")
    };

    // Single O(N) pass: empty directories (count == 0) are always hidden, so only folders
    // containing at least one indexed card can appear as tiles (zero filesystem syscalls!).
    let mut agg: BTreeMap<&str, (usize, &PathBuf)> = BTreeMap::new();
    for c in cards {
        if c.dir_parts.len() <= depth {
            continue;
        }
        if !current_subpath.is_empty() && !c.rel_dir.starts_with(&prefix_slash) {
            continue;
        }
        let child_name = c.dir_parts[depth].as_str();
        agg.entry(child_name)
            .and_modify(|(cnt, _)| *cnt += 1)
            .or_insert((1, &c.path));
    }

    let mut tiles = Vec::with_capacity(agg.len());
    for (name_s, (count, preview_path)) in agg {
        let rel_path = if current_subpath.is_empty() {
            name_s.to_string()
        } else {
            format!("{current_subpath}/{name_s}")
        };
        if !exclude_folders.is_empty()
            && exclude_folders
                .iter()
                .any(|ef| contains_ascii_ci(name_s, ef) || rel_path.eq_ignore_ascii_case(ef))
        {
            continue;
        }
        tiles.push(FolderTile {
            name: name_s.to_string(),
            rel_path,
            card_count: count,
            preview_card_path: Some(preview_path.clone()),
        });
    }
    tiles
}

pub struct CardDatabase {
    db_path: PathBuf,
    read_conn: Mutex<Option<Connection>>,
}

impl CardDatabase {
    pub fn open(db_path: PathBuf) -> rusqlite::Result<Self> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let db = Self {
            db_path,
            read_conn: Mutex::new(None),
        };
        let conn = db.connect()?;
        Self::init_schema(&conn)?;
        if let Ok(mut guard) = db.read_conn.lock() {
            *guard = Some(conn);
        }
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.db_path
    }

    fn connect(&self) -> rusqlite::Result<Connection> {
        let conn = Connection::open(&self.db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA mmap_size = 268435456;
             PRAGMA busy_timeout = 3000;",
        )?;
        Ok(conn)
    }

    /// Fetch a single card/coordinate PNG thumbnail blob on demand by normalized `path_key`.
    pub fn load_thumb_png(&self, kind: CatalogKind, path_key: &str) -> Option<Vec<u8>> {
        let table = kind.table_name();
        let sql = format!("SELECT thumb_png FROM {table} WHERE path = ?1");
        if let Ok(mut guard) = self.read_conn.lock() {
            if guard.is_none() {
                *guard = self.connect().ok();
            }
            if let Some(conn) = guard.as_ref() {
                if let Ok(mut stmt) = conn.prepare_cached(&sql) {
                    return stmt
                        .query_row(params![path_key], |r| r.get::<_, Vec<u8>>(0))
                        .optional()
                        .ok()
                        .flatten();
                }
            }
        }
        let conn = self.connect().ok()?;
        let mut stmt = conn.prepare_cached(&sql).ok()?;
        stmt.query_row(params![path_key], |r| r.get::<_, Vec<u8>>(0))
            .optional()
            .ok()
            .flatten()
    }

    /// Batch-fetch PNG thumbnail blobs for a list of `path_key`s in one locked connection.
    pub fn load_thumbs_batch(&self, kind: CatalogKind, path_keys: &[String]) -> HashMap<String, Vec<u8>> {
        let mut out = HashMap::with_capacity(path_keys.len());
        if path_keys.is_empty() {
            return out;
        }
        let table = kind.table_name();
        let sql = format!("SELECT thumb_png FROM {table} WHERE path = ?1");
        if let Ok(mut guard) = self.read_conn.lock() {
            if guard.is_none() {
                *guard = self.connect().ok();
            }
            if let Some(conn) = guard.as_ref() {
                if let Ok(mut stmt) = conn.prepare_cached(&sql) {
                    for pk in path_keys {
                        if let Ok(Some(blob)) = stmt
                            .query_row(params![pk], |r| r.get::<_, Vec<u8>>(0))
                            .optional()
                        {
                            out.insert(pk.clone(), blob);
                        }
                    }
                }
            }
        }
        out
    }

    fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS cards (
                path TEXT PRIMARY KEY,
                orig_path TEXT NOT NULL DEFAULT '',
                folder_root TEXT NOT NULL,
                rel_dir TEXT NOT NULL,
                name TEXT NOT NULL,
                nickname TEXT NOT NULL DEFAULT '',
                sex INTEGER NOT NULL DEFAULT 1,
                traits TEXT NOT NULL DEFAULT '',
                mtime_ns INTEGER NOT NULL,
                size_bytes INTEGER NOT NULL,
                thumb_png BLOB NOT NULL,
                scan_gen INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_cards_root_dir ON cards(folder_root, rel_dir);
            CREATE TABLE IF NOT EXISTS coordinates (
                path TEXT PRIMARY KEY,
                orig_path TEXT NOT NULL DEFAULT '',
                folder_root TEXT NOT NULL,
                rel_dir TEXT NOT NULL,
                name TEXT NOT NULL,
                nickname TEXT NOT NULL DEFAULT '',
                sex INTEGER NOT NULL DEFAULT 1,
                traits TEXT NOT NULL DEFAULT '',
                mtime_ns INTEGER NOT NULL,
                size_bytes INTEGER NOT NULL,
                thumb_png BLOB NOT NULL,
                scan_gen INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_coords_root_dir ON coordinates(folder_root, rel_dir);
            CREATE TABLE IF NOT EXISTS card_aliases (
                path TEXT PRIMARY KEY,
                alias TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS card_tags (
                path TEXT NOT NULL,
                tag TEXT NOT NULL COLLATE NOCASE,
                PRIMARY KEY (path, tag)
            );
            CREATE INDEX IF NOT EXISTS idx_card_tags_tag ON card_tags(tag);",
        )?;
        // Non-destructive column migration for advanced card filter metadata
        for table in ["cards", "coordinates"] {
            for col_def in [
                "hair_rgb INTEGER NOT NULL DEFAULT -1",
                "eye_rgb INTEGER NOT NULL DEFAULT -1",
                "eye_rgb_r INTEGER NOT NULL DEFAULT -1",
                "bust_size REAL NOT NULL DEFAULT -1.0",
                "clothes_count INTEGER NOT NULL DEFAULT -1",
                "acc_count INTEGER NOT NULL DEFAULT -1",
                "meta_ver INTEGER NOT NULL DEFAULT 0",
            ] {
                let _ = conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {col_def}"), []);
            }
        }
        Ok(())
    }

    pub fn normalize_path_key(p: &Path) -> String {
        p.to_string_lossy().replace('/', "\\").to_ascii_lowercase()
    }

    fn rel_dir_parts(root: &Path, file: &Path) -> String {
        let rel = file.parent().and_then(|par| par.strip_prefix(root).ok());
        let mut parts = Vec::new();
        if let Some(rp) = rel {
            for c in rp.components() {
                let s = c.as_os_str().to_string_lossy().into_owned();
                if !s.is_empty() && s != "." {
                    parts.push(s);
                }
            }
        }
        parts.join("/")
    }

    fn file_stamp(path: &Path) -> Option<(i64, i64)> {
        let meta = std::fs::metadata(path).ok()?;
        let size = meta.len() as i64;
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);
        Some((mtime_ns, size))
    }

    /// Incrementally index `root_dir` into SQLite (`mtime`+`size` cached) and return entries sorted cleanly.
    pub fn sync_and_load_folder(&self, root_dir: &Path, max_cards: usize) -> rusqlite::Result<Vec<CardEntry>> {
        self.sync_and_load_kind(CatalogKind::Cards, root_dir, max_cards)
    }

    pub fn sync_and_load_coordinates(&self, root_dir: &Path, max_cards: usize) -> rusqlite::Result<Vec<CardEntry>> {
        self.sync_and_load_kind(CatalogKind::Coordinates, root_dir, max_cards)
    }

    pub fn sync_and_load_kind(&self, kind: CatalogKind, root_dir: &Path, max_cards: usize) -> rusqlite::Result<Vec<CardEntry>> {
        let mut conn = self.connect()?;
        let root_key = Self::normalize_path_key(root_dir);
        let table = kind.table_name();

        // Walk directories & capture (path, mtime_ns, size_bytes) in a single pass using DirEntry::metadata()
        let mut pngs: Vec<(PathBuf, i64, i64)> = Vec::new();
        let mut stack = vec![root_dir.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_dir() {
                    stack.push(entry.path());
                } else if ft.is_file() {
                    let p = entry.path();
                    if p.extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.eq_ignore_ascii_case("png"))
                        .unwrap_or(false)
                    {
                        let stamp = entry.metadata().ok().map(|meta| {
                            let size = meta.len() as i64;
                            let mtime_ns = meta
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                .map(|d| d.as_nanos() as i64)
                                .unwrap_or(0);
                            (mtime_ns, size)
                        });
                        if let Some((mtime_ns, size_bytes)) = stamp {
                            pngs.push((p, mtime_ns, size_bytes));
                        }
                    }
                }
            }
        }
        pngs.sort_by(|a, b| a.0.cmp(&b.0));

        const CARD_META_VER: i32 = 3;
        let mut existing: HashMap<String, (i64, i64, i32, String, String)> = HashMap::new();
        {
            let sql = format!(
                "SELECT path, mtime_ns, size_bytes, meta_ver, rel_dir, orig_path FROM {table} WHERE folder_root = ?1"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![&root_key], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i32>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?;
            for row in rows.flatten() {
                existing.insert(row.0, (row.1, row.2, row.3, row.4, row.5));
            }
        }

        let mut seen: HashSet<String> = HashSet::with_capacity(pngs.len().min(max_cards));
        let mut to_touch: Vec<(String, String, String)> = Vec::new();
        let mut to_parse: Vec<(PathBuf, String, String, String, i64, i64)> = Vec::new();

        for (p, mtime_ns, size_bytes) in pngs.into_iter().take(max_cards) {
            let pkey = Self::normalize_path_key(&p);
            let orig_path = p.to_string_lossy().into_owned();
            let rel_dir = Self::rel_dir_parts(root_dir, &p);
            seen.insert(pkey.clone());

            if let Some((em, es, emv, erel, eorig)) = existing.get(&pkey) {
                let meta_ok = *em == mtime_ns
                    && *es == size_bytes
                    && (kind != CatalogKind::Cards || *emv >= CARD_META_VER);
                if meta_ok {
                    if *erel != rel_dir || *eorig != orig_path {
                        to_touch.push((pkey, rel_dir, orig_path));
                    }
                    continue;
                }
            }
            to_parse.push((p, pkey, orig_path, rel_dir, mtime_ns, size_bytes));
        }

        let removed: Vec<String> = existing
            .keys()
            .filter(|k| !seen.contains(*k))
            .cloned()
            .collect();

        // Parse new/changed PNG cards in parallel across CPU cores!
        type ParsedMetaRow = (
            String, String, String, i64, i64,
            String, String, i32, String, Vec<u8>,
            i32, i32, i32, f64, i32, i32,
        );
        let parsed_upserts: Vec<ParsedMetaRow> = if to_parse.is_empty() {
            Vec::new()
        } else {
            let n_workers = std::thread::available_parallelism()
                .map(|n| n.get().clamp(2, 12))
                .unwrap_or(4)
                .min(to_parse.len());
            let next_idx = AtomicUsize::new(0);
            let to_parse_ref = &to_parse;
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..n_workers)
                    .map(|_| {
                        let next_ref = &next_idx;
                        scope.spawn(move || {
                            let mut local = Vec::new();
                            loop {
                                let i = next_ref.fetch_add(1, Ordering::Relaxed);
                                if i >= to_parse_ref.len() {
                                    break;
                                }
                                let (p, pkey, orig_path, rel_dir, mtime_ns, size_bytes) = &to_parse_ref[i];
                                let meta_opt = match kind {
                                    CatalogKind::Cards => peek_card_meta(p).map(|s| {
                                        (
                                            s.name,
                                            s.nickname,
                                            s.sex,
                                            s.traits.join("\n"),
                                            s.thumb_png,
                                            s.hair_rgb,
                                            s.eye_rgb,
                                            s.eye_rgb_r,
                                            s.bust_size as f64,
                                            s.clothes_count,
                                            s.acc_count,
                                        )
                                    }),
                                    CatalogKind::Coordinates => peek_coordinate_meta(p).map(|s| {
                                        (
                                            s.name,
                                            String::new(),
                                            1,
                                            String::new(),
                                            s.thumb_png,
                                            -1,
                                            -1,
                                            -1,
                                            -1.0f64,
                                            -1,
                                            -1,
                                        )
                                    }),
                                };
                                if let Some((
                                    name,
                                    nickname,
                                    sex,
                                    traits_joined,
                                    thumb_png,
                                    hair_rgb,
                                    eye_rgb,
                                    eye_rgb_r,
                                    bust_size,
                                    clothes_count,
                                    acc_count,
                                )) = meta_opt
                                {
                                    local.push((
                                        pkey.clone(),
                                        orig_path.clone(),
                                        rel_dir.clone(),
                                        *mtime_ns,
                                        *size_bytes,
                                        name,
                                        nickname,
                                        sex,
                                        traits_joined,
                                        thumb_png,
                                        hair_rgb,
                                        eye_rgb,
                                        eye_rgb_r,
                                        bust_size,
                                        clothes_count,
                                        acc_count,
                                    ));
                                }
                            }
                            local
                        })
                    })
                    .collect();
                let mut all = Vec::with_capacity(to_parse.len());
                for h in handles {
                    if let Ok(v) = h.join() {
                        all.extend(v);
                    }
                }
                all
            })
        };

        // Only open a write transaction when there are actual inserts, updates, or deletions!
        if !to_touch.is_empty() || !parsed_upserts.is_empty() || !removed.is_empty() {
            let scan_gen = std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(1);
            let tx = conn.transaction()?;
            if !to_touch.is_empty() {
                let touch_sql = format!(
                    "UPDATE {table} SET scan_gen = ?2, rel_dir = ?3, orig_path = ?4 WHERE path = ?1"
                );
                let mut stmt_touch = tx.prepare_cached(&touch_sql)?;
                for (pkey, rel_dir, orig_path) in &to_touch {
                    stmt_touch.execute(params![pkey, scan_gen, rel_dir, orig_path])?;
                }
            }
            if !parsed_upserts.is_empty() {
                let upsert_sql = format!(
                    "INSERT INTO {table} (path, orig_path, folder_root, rel_dir, name, nickname, sex, traits, mtime_ns, size_bytes, thumb_png, scan_gen, hair_rgb, eye_rgb, eye_rgb_r, bust_size, clothes_count, acc_count, meta_ver)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
                     ON CONFLICT(path) DO UPDATE SET
                       orig_path = excluded.orig_path,
                       folder_root = excluded.folder_root,
                       rel_dir = excluded.rel_dir,
                       name = excluded.name,
                       nickname = excluded.nickname,
                       sex = excluded.sex,
                       traits = excluded.traits,
                       mtime_ns = excluded.mtime_ns,
                       size_bytes = excluded.size_bytes,
                       thumb_png = excluded.thumb_png,
                       scan_gen = excluded.scan_gen,
                       hair_rgb = excluded.hair_rgb,
                       eye_rgb = excluded.eye_rgb,
                       eye_rgb_r = excluded.eye_rgb_r,
                       bust_size = excluded.bust_size,
                       clothes_count = excluded.clothes_count,
                       acc_count = excluded.acc_count,
                       meta_ver = excluded.meta_ver"
                );
                let mut stmt_upsert = tx.prepare_cached(&upsert_sql)?;
                for (
                    pkey,
                    orig_path,
                    rel_dir,
                    mtime_ns,
                    size_bytes,
                    name,
                    nickname,
                    sex,
                    traits_joined,
                    thumb_png,
                    hair_rgb,
                    eye_rgb,
                    eye_rgb_r,
                    bust_size,
                    clothes_count,
                    acc_count,
                ) in &parsed_upserts
                {
                    stmt_upsert.execute(params![
                        pkey,
                        orig_path,
                        &root_key,
                        rel_dir,
                        name,
                        nickname,
                        sex,
                        traits_joined,
                        mtime_ns,
                        size_bytes,
                        thumb_png,
                        scan_gen,
                        hair_rgb,
                        eye_rgb,
                        eye_rgb_r,
                        bust_size,
                        clothes_count,
                        acc_count,
                        CARD_META_VER
                    ])?;
                }
            }
            if !removed.is_empty() {
                let del_sql = format!("DELETE FROM {table} WHERE path = ?1");
                let mut stmt_del = tx.prepare_cached(&del_sql)?;
                for rk in &removed {
                    stmt_del.execute(params![rk])?;
                }
            }
            tx.commit()?;
        }

        self.load_folder(&conn, kind, root_dir)
    }

    pub fn load_folder_cached(&self, root_dir: &Path) -> rusqlite::Result<Vec<CardEntry>> {
        self.load_kind_cached(CatalogKind::Cards, root_dir)
    }

    pub fn load_coordinates_cached(&self, root_dir: &Path) -> rusqlite::Result<Vec<CardEntry>> {
        self.load_kind_cached(CatalogKind::Coordinates, root_dir)
    }

    pub fn load_kind_cached(&self, kind: CatalogKind, root_dir: &Path) -> rusqlite::Result<Vec<CardEntry>> {
        if let Ok(mut guard) = self.read_conn.lock() {
            if guard.is_none() {
                *guard = self.connect().ok();
            }
            if let Some(conn) = guard.as_ref() {
                return self.load_folder(conn, kind, root_dir);
            }
        }
        let conn = self.connect()?;
        self.load_folder(&conn, kind, root_dir)
    }

    fn load_folder(&self, conn: &Connection, kind: CatalogKind, root_dir: &Path) -> rusqlite::Result<Vec<CardEntry>> {
        let root_key = Self::normalize_path_key(root_dir);
        let table = kind.table_name();

        let mut aliases: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = conn.prepare_cached("SELECT path, alias FROM card_aliases WHERE alias != ''")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows.flatten() {
                aliases.insert(row.0, row.1);
            }
        }

        let mut tags_map: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut stmt = conn.prepare_cached("SELECT path, tag FROM card_tags ORDER BY tag COLLATE NOCASE")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows.flatten() {
                tags_map.entry(row.0).or_default().push(row.1);
            }
        }

        // Do NOT fetch `thumb_png` blobs here (saves reading 200+ MB from SQLite on every folder switch!).
        // Thumbnails are loaded lazily on demand for visible viewport tiles via `load_thumb_png` / `load_thumbs_batch`.
        let mut out = Vec::new();
        let sql = format!(
            "SELECT path, orig_path, rel_dir, name, nickname, traits,
                    hair_rgb, eye_rgb, eye_rgb_r, bust_size, clothes_count, acc_count
             FROM {table}
             WHERE folder_root = ?1
             ORDER BY rel_dir ASC, name COLLATE NOCASE ASC"
        );
        let mut stmt = conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(params![&root_key], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i32>(6)?,
                r.get::<_, i32>(7)?,
                r.get::<_, i32>(8)?,
                r.get::<_, f64>(9)? as f32,
                r.get::<_, i32>(10)?,
                r.get::<_, i32>(11)?,
            ))
        })?;
        for row in rows.flatten() {
            let (
                pkey,
                orig_path,
                rel_dir,
                name,
                nickname,
                traits_raw,
                hair_rgb,
                eye_rgb,
                eye_rgb_r,
                bust_size,
                clothes_count,
                acc_count,
            ) = row;
            let full_path = if !orig_path.is_empty() {
                PathBuf::from(&orig_path)
            } else {
                root_dir.join(&rel_dir)
            };
            let dir_parts: Vec<String> = rel_dir
                .split('/')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            let traits: Vec<String> = traits_raw
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            let alias = aliases.remove(&pkey).unwrap_or_default();
            let user_tags = tags_map.remove(&pkey).unwrap_or_default();
            out.push(CardEntry {
                path: full_path,
                path_key: pkey,
                rel_dir,
                dir_parts,
                name,
                alias,
                nickname,
                traits,
                user_tags,
                thumb_png: Vec::new(),
                hair_rgb,
                eye_rgb,
                eye_rgb_r,
                bust_size,
                clothes_count,
                acc_count,
            });
        }
        Ok(out)
    }

    pub fn set_alias(&self, card_path: &Path, alias: &str) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let pkey = Self::normalize_path_key(card_path);
        let trimmed = alias.trim();
        if trimmed.is_empty() {
            conn.execute("DELETE FROM card_aliases WHERE path = ?1", params![&pkey])?;
        } else {
            conn.execute(
                "INSERT INTO card_aliases (path, alias) VALUES (?1, ?2)
                 ON CONFLICT(path) DO UPDATE SET alias = excluded.alias",
                params![&pkey, trimmed],
            )?;
        }
        Ok(())
    }

    pub fn get_alias(&self, card_path: &Path) -> rusqlite::Result<String> {
        let conn = self.connect()?;
        let pkey = Self::normalize_path_key(card_path);
        let res: Option<String> = conn
            .query_row(
                "SELECT alias FROM card_aliases WHERE path = ?1",
                params![&pkey],
                |r| r.get(0),
            )
            .optional()?;
        Ok(res.unwrap_or_default())
    }

    pub fn add_tag(&self, card_path: &Path, tag: &str) -> rusqlite::Result<bool> {
        let clean = tag.trim().trim_start_matches('#').trim();
        if clean.is_empty() {
            return Ok(false);
        }
        let conn = self.connect()?;
        let pkey = Self::normalize_path_key(card_path);
        conn.execute(
            "INSERT OR IGNORE INTO card_tags (path, tag) VALUES (?1, ?2)",
            params![&pkey, clean],
        )?;
        Ok(true)
    }

    pub fn remove_tag(&self, card_path: &Path, tag: &str) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let pkey = Self::normalize_path_key(card_path);
        conn.execute(
            "DELETE FROM card_tags WHERE path = ?1 AND tag = ?2 COLLATE NOCASE",
            params![&pkey, tag.trim()],
        )?;
        Ok(())
    }

    pub fn clear_tags(&self, card_path: &Path) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let pkey = Self::normalize_path_key(card_path);
        conn.execute("DELETE FROM card_tags WHERE path = ?1", params![&pkey])?;
        Ok(())
    }

    pub fn list_all_tags(&self) -> rusqlite::Result<Vec<String>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare("SELECT DISTINCT tag FROM card_tags ORDER BY tag COLLATE NOCASE")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut set = BTreeSet::new();
        let mut out = Vec::new();
        for t in rows.flatten() {
            if set.insert(t.to_ascii_lowercase()) {
                out.push(t);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_card(name: &str, alias: &str, rel_dir: &str, tags: &[&str]) -> CardEntry {
        let p = PathBuf::from(format!("C:\\cards\\{rel_dir}\\{name}.png"));
        CardEntry {
            path_key: CardDatabase::normalize_path_key(&p),
            path: p,
            rel_dir: rel_dir.to_string(),
            dir_parts: rel_dir.split('/').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect(),
            name: name.to_string(),
            alias: alias.to_string(),
            nickname: String::new(),
            traits: vec![],
            user_tags: tags.iter().map(|s| s.to_string()).collect(),
            thumb_png: vec![],
            hair_rgb: -1,
            eye_rgb: -1,
            eye_rgb_r: -1,
            bust_size: -1.0,
            clothes_count: -1,
            acc_count: -1,
        }
    }

    #[test]
    fn advanced_filter_matches_colors_bust_and_counts() {
        let mut c = dummy_card("Mina", "", "", &[]);
        c.hair_rgb = (130 << 16) | (70 << 8) | 185; // purple
        c.eye_rgb = (220 << 16) | (60 << 8) | 55;   // red
        c.eye_rgb_r = (60 << 16) | (120 << 8) | 230; // blue (heterochromia)
        c.bust_size = 0.72; // Large (3)
        c.clothes_count = 7;
        c.acc_count = 12;

        let mut f = AdvancedCardFilter::default();
        f.hair_color = Some("purple".to_string());
        f.eye_color = Some("blue".to_string()); // matches right eye!
        f.bust_bucket = Some(3);
        f.clothes_mode = CountFilterMode::Min;
        f.clothes_val = 5;
        f.acc_mode = CountFilterMode::Max;
        f.acc_val = 20;
        assert!(f.matches_card(&c));

        f.hair_color = Some("blonde".to_string());
        assert!(!f.matches_card(&c));

        c.hair_rgb = -2; // custom / hidden / accessory hair
        f.hair_color = Some("custom".to_string());
        assert!(f.matches_card(&c));
        f.hair_color = Some("black".to_string());
        assert!(!f.matches_card(&c));
    }

    #[test]
    fn card_db_stores_tags_aliases_and_syncs() {
        let tmp = std::env::temp_dir().join("koirustsu_test_db");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let db = CardDatabase::open(tmp.join("cards.db")).unwrap();

        let p1 = Path::new(r"c:\HDD\code\gemini antigrav\koikatsu\koiRUSTsu\Lazy.png");
        if p1.exists() {
            db.set_alias(p1, "Best Girl Emi").unwrap();
            db.add_tag(p1, "favorite").unwrap();
            db.add_tag(p1, "Uniform").unwrap();
            let list = db.sync_and_load_folder(p1.parent().unwrap(), 50).unwrap();
            let lazy = list.iter().find(|e| e.path.ends_with("Lazy.png")).expect("Lazy.png should be indexed");
            assert_eq!(lazy.alias, "Best Girl Emi");
            assert_eq!(lazy.display_name(), "Best Girl Emi");
            assert!(lazy.user_tags.iter().any(|t| t.eq_ignore_ascii_case("favorite")));
            assert!(lazy.user_tags.iter().any(|t| t.eq_ignore_ascii_case("uniform")));

            let list2 = db.sync_and_load_folder(p1.parent().unwrap(), 50).unwrap();
            let lazy2 = list2.iter().find(|e| e.path.ends_with("Lazy.png")).unwrap();
            assert_eq!(lazy2.alias, "Best Girl Emi");
            assert_eq!(lazy2.user_tags.len(), 2);

            db.remove_tag(p1, "favorite").unwrap();
            let tags = db.list_all_tags().unwrap();
            assert!(!tags.iter().any(|t| t.eq_ignore_ascii_case("favorite")));
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn search_filter_handles_tags_folders_and_exclusions() {
        let c1 = dummy_card("Earth-chan", "Planet Girl", "[Community]/Anon11", &["anime", "mod"]);
        let c2 = dummy_card("Emi", "", "[BetterRepack]/School", &["anime", "uniform"]);
        let c3 = dummy_card("Kit", "", "[Community]/Anon11", &["furry", "mod"]);

        let f1 = CardFilterSpec::from_query_and_pills(
            "#anime -#uniform folder:Community",
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(f1.matches_card(&c1));
        assert!(!f1.matches_card(&c2));
        assert!(!f1.matches_card(&c3));

        let f2 = CardFilterSpec::from_query_and_pills(
            "#mod -folder:Anon11",
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(!f2.matches_card(&c1));
        assert!(!f2.matches_card(&c3));

        let f3 = CardFilterSpec::from_query_and_pills("planet", &HashMap::new(), &HashMap::new());
        assert!(f3.matches_card(&c1));
        assert!(!f3.matches_card(&c2));

        // Non-ASCII (Cyrillic/CJK) tokens must never panic on prefix byte slicing
        for q in ["при", "привет", "-тест", "кавамото мина", "日本語"] {
            let f = CardFilterSpec::from_query_and_pills(q, &HashMap::new(), &HashMap::new());
            let _ = f.matches_card(&c1);
        }
    }

    #[test]
    fn coordinate_db_syncs_folder_if_present() {
        let coord_dir = Path::new(r"E:\koikatsu\UserData\coordinate");
        if !coord_dir.exists() {
            return;
        }
        let tmp = std::env::temp_dir().join("koirustsu_test_coord_db");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let db = CardDatabase::open(tmp.join("cards.db")).unwrap();
        let entries = db.sync_and_load_coordinates(coord_dir, 500).unwrap();
        assert!(!entries.is_empty(), "Expected coordinate entries from E:\\koikatsu\\UserData\\coordinate");
        assert!(entries.iter().any(|e| !e.rel_dir.is_empty()), "Expected nested Female subfolder coordinates");
        let cached = db.load_coordinates_cached(coord_dir).unwrap();
        assert_eq!(cached.len(), entries.len());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
