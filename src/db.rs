#![allow(dead_code)]
//! Embedded SQLite card catalog database (`cache/cards.db`) for fast mtime-cached indexing,
//! thumbnails, custom tags, alias labels, and folder/trait metadata + filter query engine.

use crate::card::{peek_card_meta, peek_coordinate_meta};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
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
}

impl CardFilterSpec {
    pub fn is_empty(&self) -> bool {
        self.text_terms.is_empty()
            && self.exclude_terms.is_empty()
            && self.include_tags.is_empty()
            && self.exclude_tags.is_empty()
            && self.include_folders.is_empty()
            && self.exclude_folders.is_empty()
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
                let tl = t.to_ascii_lowercase();
                tl == needle || tl.contains(needle)
            }) || card.traits.iter().any(|t| t.to_ascii_lowercase() == needle)
        };
        let card_in_folder = |needle: &str| -> bool {
            card.rel_dir.to_ascii_lowercase() == needle
                || card.dir_parts.iter().any(|p| p.to_ascii_lowercase().contains(needle))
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
            card.name.to_ascii_lowercase().contains(term)
                || card.alias.to_ascii_lowercase().contains(term)
                || card.nickname.to_ascii_lowercase().contains(term)
                || card.rel_dir.to_ascii_lowercase().contains(term)
                || card.user_tags.iter().any(|t| t.to_ascii_lowercase().contains(term))
                || card.traits.iter().any(|t| t.to_ascii_lowercase().contains(term))
                || card.path.to_string_lossy().to_ascii_lowercase().contains(term)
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
        true
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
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
    root_dir: &Path,
    current_subpath: &str,
    cards: &[CardEntry],
    exclude_folders: &[String],
) -> Vec<FolderTile> {
    let cur_dir = if current_subpath.is_empty() {
        root_dir.to_path_buf()
    } else {
        let mut p = root_dir.to_path_buf();
        for seg in current_subpath.split('/').filter(|s| !s.is_empty()) {
            p.push(seg);
        }
        p
    };

    let depth = current_subpath.split('/').filter(|s| !s.is_empty()).count();
    let prefix_slash = if current_subpath.is_empty() {
        String::new()
    } else {
        format!("{current_subpath}/")
    };

    let mut names = BTreeSet::new();
    if let Ok(rd) = std::fs::read_dir(&cur_dir) {
        for entry in rd.flatten() {
            if entry.path().is_dir() {
                let n = entry.file_name().to_string_lossy().into_owned();
                if !n.is_empty() {
                    names.insert(n);
                }
            }
        }
    }
    for c in cards {
        if (current_subpath.is_empty() || c.rel_dir == current_subpath || c.rel_dir.starts_with(&prefix_slash))
            && c.dir_parts.len() > depth
        {
            names.insert(c.dir_parts[depth].clone());
        }
    }

    let mut tiles = Vec::new();
    for name in names {
        let nl = name.to_ascii_lowercase();
        let rel_path = if current_subpath.is_empty() {
            name.clone()
        } else {
            format!("{current_subpath}/{name}")
        };
        let rpl = rel_path.to_ascii_lowercase();
        if exclude_folders.iter().any(|ef| nl.contains(ef) || rpl == *ef) {
            continue;
        }
        let child_prefix = format!("{rel_path}/");
        let mut count = 0usize;
        let mut preview = None;
        for c in cards {
            if c.rel_dir == rel_path || c.rel_dir.starts_with(&child_prefix) {
                count += 1;
                if preview.is_none() {
                    preview = Some(c.path.clone());
                }
            }
        }
        if count == 0 {
            continue;
        }
        tiles.push(FolderTile {
            name,
            rel_path,
            card_count: count,
            preview_card_path: preview,
        });
    }
    tiles
}

pub struct CardDatabase {
    db_path: PathBuf,
}

impl CardDatabase {
    pub fn open(db_path: PathBuf) -> rusqlite::Result<Self> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let db = Self { db_path };
        let conn = db.connect()?;
        Self::init_schema(&conn)?;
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
             PRAGMA busy_timeout = 3000;",
        )?;
        Ok(conn)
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

        let mut pngs = Vec::new();
        let mut stack = vec![root_dir.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.is_file()
                    && p.extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.eq_ignore_ascii_case("png"))
                        .unwrap_or(false)
                {
                    pngs.push(p);
                }
            }
        }
        pngs.sort();

        let scan_gen = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(1);

        let mut existing: HashMap<String, (i64, i64)> = HashMap::new();
        {
            let sql = format!("SELECT path, mtime_ns, size_bytes FROM {table} WHERE folder_root = ?1");
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![&root_key], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
            })?;
            for row in rows.flatten() {
                existing.insert(row.0, (row.1, row.2));
            }
        }

        {
            let tx = conn.transaction()?;
            let touch_sql = format!(
                "UPDATE {table} SET scan_gen = ?2, rel_dir = ?3, orig_path = ?4 WHERE path = ?1"
            );
            let mut stmt_touch = tx.prepare_cached(&touch_sql)?;
            let upsert_sql = format!(
                "INSERT INTO {table} (path, orig_path, folder_root, rel_dir, name, nickname, sex, traits, mtime_ns, size_bytes, thumb_png, scan_gen)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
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
                   scan_gen = excluded.scan_gen"
            );
            let mut stmt_upsert = tx.prepare_cached(&upsert_sql)?;

            for p in pngs.into_iter().take(max_cards) {
                let pkey = Self::normalize_path_key(&p);
                let orig_path = p.to_string_lossy().into_owned();
                let Some((mtime_ns, size_bytes)) = Self::file_stamp(&p) else {
                    continue;
                };
                let rel_dir = Self::rel_dir_parts(root_dir, &p);
                if existing.get(&pkey).copied() == Some((mtime_ns, size_bytes)) {
                    stmt_touch.execute(params![&pkey, scan_gen, &rel_dir, &orig_path])?;
                } else {
                    let meta_opt = match kind {
                        CatalogKind::Cards => peek_card_meta(&p).map(|s| {
                            (s.name, s.nickname, s.sex, s.traits.join("\n"), s.thumb_png)
                        }),
                        CatalogKind::Coordinates => peek_coordinate_meta(&p).map(|s| {
                            (s.name, String::new(), 1, String::new(), s.thumb_png)
                        }),
                    };
                    if let Some((name, nickname, sex, traits_joined, thumb_png)) = meta_opt {
                        stmt_upsert.execute(params![
                            &pkey,
                            &orig_path,
                            &root_key,
                            &rel_dir,
                            &name,
                            &nickname,
                            sex,
                            &traits_joined,
                            mtime_ns,
                            size_bytes,
                            &thumb_png,
                            scan_gen
                        ])?;
                    }
                }
            }
            drop(stmt_touch);
            drop(stmt_upsert);
            let del_sql = format!("DELETE FROM {table} WHERE folder_root = ?1 AND scan_gen != ?2");
            tx.execute(&del_sql, params![&root_key, scan_gen])?;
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
        let conn = self.connect()?;
        self.load_folder(&conn, kind, root_dir)
    }

    fn load_folder(&self, conn: &Connection, kind: CatalogKind, root_dir: &Path) -> rusqlite::Result<Vec<CardEntry>> {
        let root_key = Self::normalize_path_key(root_dir);
        let table = kind.table_name();

        let mut aliases: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT path, alias FROM card_aliases WHERE alias != ''")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows.flatten() {
                aliases.insert(row.0, row.1);
            }
        }

        let mut tags_map: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT path, tag FROM card_tags ORDER BY tag COLLATE NOCASE")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows.flatten() {
                tags_map.entry(row.0).or_default().push(row.1);
            }
        }

        let mut out = Vec::new();
        let sql = format!(
            "SELECT path, orig_path, rel_dir, name, nickname, traits, thumb_png
             FROM {table}
             WHERE folder_root = ?1
             ORDER BY rel_dir ASC, name COLLATE NOCASE ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![&root_key], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Vec<u8>>(6)?,
            ))
        })?;
        for row in rows.flatten() {
            let (pkey, orig_path, rel_dir, name, nickname, traits_raw, thumb_png) = row;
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
            let alias = aliases.get(&pkey).cloned().unwrap_or_default();
            let user_tags = tags_map.get(&pkey).cloned().unwrap_or_default();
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
                thumb_png,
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
        }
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
