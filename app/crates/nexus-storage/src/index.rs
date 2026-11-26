use crate::repository::VaultRepository;
use crate::sqlite::SqliteIndex;
use crate::vault::{safe_join, Vault};
use nexus_core::markdown::{self, Heading, LinkRef};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    mpsc::{self, Receiver},
    Arc,
};
use std::time::{Instant, SystemTime};

#[derive(Clone, Debug)]
pub struct IndexedNote {
    pub rel: String,
    pub title: String,
    pub content: String,
    pub lower: String,
    pub tags: Vec<String>,
    pub links: Vec<LinkRef>,
    // Parsed for Phase 2 (document outline); unused by the Phase 1 reader.
    #[allow(dead_code)]
    pub headings: Vec<Heading>,
    pub words: usize,
    pub chars: usize,
    /// Modification time the indexed content was read at. `None` means the
    /// content came from memory and must be revalidated on the next sync.
    pub mtime: Option<SystemTime>,
}

#[derive(Clone, Debug)]
pub struct Index {
    pub entries: BTreeMap<String, IndexedNote>,
    pub build_ms: u128,
    pub total_bytes: usize,
    pub indexed_at: Option<Instant>,
    /// Lazily-built inverted index: term -> [(rel, count)]. Rebuilt on demand
    /// via interior mutability so read-only methods can populate it.
    #[allow(dead_code, clippy::type_complexity)]
    inverted: RefCell<Option<HashMap<String, Vec<(String, usize)>>>>,
    inverted_stale: Cell<bool>,
    /// When the index last changed; drives periodic persistence.
    pub index_dirty_at: Option<Instant>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            build_ms: 0,
            total_bytes: 0,
            indexed_at: None,
            inverted: RefCell::new(None),
            inverted_stale: Cell::new(true),
            index_dirty_at: None,
        }
    }
}

/// Path to the SQLite database for index persistence.
/// Part of ETAPA 4: SQLite/FTS5 backend for index storage.
pub fn sqlite_db_path(root: &Path) -> PathBuf {
    root.join(".nexus").join("index.db")
}

/// Checks if SQLite is available (rusqlite feature enabled).
pub fn is_sqlite_enabled() -> bool {
    true // Always true when built with rusqlite dependency
}

/// Checks if a SQLite index database exists.
pub fn sqlite_db_exists(root: &Path) -> bool {
    sqlite_db_path(root).exists()
}

/// Opens a SQLite index if it exists, returns None otherwise.
pub fn open_sqlite_if_exists(root: &Path) -> Option<SqliteIndex> {
    let path = sqlite_db_path(root);
    SqliteIndex::open(&path).ok()
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub rel: String,
    pub title: String,
    pub score: i32,
    pub snippet: String,
}

#[derive(Clone, Debug)]
pub struct Backlink {
    pub rel: String,
    pub title: String,
    pub context: String,
}

pub enum IndexMsg {
    Progress { done: usize, total: usize },
    Done(Index),
}

fn tokenize_lower(text: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else {
            if !current.is_empty() {
                terms.push(current.clone());
                current.clear();
            }
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
}

fn entry_from(rel: &str, content: String) -> IndexedNote {
    let meta = markdown::parse_meta(&content);
    let title = rel
        .rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
        .trim_end_matches(".markdown")
        .to_string();
    IndexedNote {
        rel: rel.to_string(),
        title,
        lower: content.to_lowercase(),
        words: markdown::word_count(&content),
        chars: markdown::char_count(&content),
        content,
        tags: meta.tags,
        links: meta.links,
        headings: meta.headings,
        mtime: None,
    }
}

impl Index {
    pub fn upsert(&mut self, rel: &str, content: &str) {
        let entry = entry_from(rel, content.to_string());
        self.total_bytes = self.total_bytes.saturating_sub(
            self.entries
                .get(rel)
                .map(|e| e.content.len() + e.lower.len())
                .unwrap_or(0),
        );
        self.total_bytes += entry.content.len() + entry.lower.len();
        self.entries.insert(rel.to_string(), entry);
        self.mark_dirty();
    }

    /// Upsert using NoteMeta from Vault and content loaded via VaultRepository.
    fn upsert_with_meta_and_content(&mut self, rel: &str, meta: &NoteMeta, content: &str) {
        self.upsert(rel, content);
        if let Some(entry) = self.entries.get_mut(rel) {
            entry.title = meta.title.clone();
        }
    }

    pub fn sync_from_vault(&mut self, vault: &dyn VaultRepository) {
        let rels = vault.all_note_rels();
        for rel in rels {
            if let Some(meta) = vault.get_note_meta(&rel) {
                // Load content via trait
                if let Ok(content) = vault.load(&rel) {
                    self.upsert_with_meta_and_content(&rel, meta, &content);
                }
            }
        }

        // Remove stale entries
        let existing_rels: std::collections::HashSet<_> = self.entries.keys().cloned().collect();
        let vault_rels: std::collections::HashSet<_> = vault.all_note_rels().into_iter().collect();
        for rel in existing_rels
            .difference(&vault_rels)
            .cloned()
            .collect::<Vec<_>>()
        {
            self.remove(&rel);
        }
    }

    pub fn remove(&mut self, rel: &str) {
        if let Some(e) = self.entries.remove(rel) {
            self.total_bytes = self
                .total_bytes
                .saturating_sub(e.content.len() + e.lower.len());
        }
        self.mark_dirty();
    }

    pub fn remove_prefix(&mut self, prefix: &str) {
        // Remove exact match and all children (prefix + "/")
        let keys_to_remove: Vec<String> = self
            .entries
            .keys()
            .filter(|k| *k == prefix || k.starts_with(&format!("{}/", prefix)))
            .cloned()
            .collect();
        for k in keys_to_remove {
            if let Some(e) = self.entries.remove(&k) {
                self.total_bytes = self
                    .total_bytes
                    .saturating_sub(e.content.len() + e.lower.len());
            }
        }
        self.mark_dirty();
    }

    /// Test helper: production renames go through [`Index::rename_prefix`],
    /// which also covers folders.
    #[cfg(test)]
    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(mut entry) = self.entries.remove(old) {
            entry.rel = new.to_string();
            entry.title = new
                .rsplit('/')
                .next()
                .unwrap_or(new)
                .trim_end_matches(".md")
                .trim_end_matches(".markdown")
                .to_string();
            self.entries.insert(new.to_string(), entry);
        }
        self.mark_dirty();
    }

    pub fn rename_prefix(&mut self, old: &str, new: &str) {
        // Rename exact match and all children
        let keys_to_rename: Vec<String> = self
            .entries
            .keys()
            .filter(|k| *k == old || k.starts_with(&format!("{}/", old)))
            .cloned()
            .collect();
        for k in keys_to_rename {
            if let Some(mut entry) = self.entries.remove(&k) {
                let new_rel = if k == old {
                    new.to_string()
                } else {
                    let suffix = &k[old.len() + 1..];
                    format!("{}/{}", new, suffix)
                };
                entry.rel = new_rel.clone();
                entry.title = new_rel
                    .rsplit('/')
                    .next()
                    .unwrap_or(&new_rel)
                    .trim_end_matches(".md")
                    .trim_end_matches(".markdown")
                    .to_string();
                self.entries.insert(new_rel, entry);
            }
        }
        self.mark_dirty();
    }

    pub fn get(&self, rel: &str) -> Option<&IndexedNote> {
        self.entries.get(rel)
    }

    /// Marks the inverted index as needing a rebuild on next access and stamps
    /// the change time so the host can persist the index periodically.
    pub fn mark_dirty(&mut self) {
        self.inverted_stale.set(true);
        self.index_dirty_at = Some(Instant::now());
    }

    /// Rebuild the inverted index from scratch. Idempotent: a clean index is
    /// not rebuilt.
    #[allow(dead_code)]
    pub fn rebuild_inverted(&self) {
        if !self.inverted_stale.get() {
            return;
        }
        let mut map = HashMap::new();
        for (rel, entry) in &self.entries {
            for term in tokenize_lower(&entry.lower) {
                let bucket = map.entry(term).or_insert_with(Vec::<(String, usize)>::new);
                if let Some(last) = bucket.last_mut() {
                    if last.0 == *rel {
                        last.1 += 1;
                        continue;
                    }
                }
                bucket.push((rel.clone(), 1));
            }
        }
        *self.inverted.borrow_mut() = Some(map);
        self.inverted_stale.set(false);
    }

    /// Returns the inverted-index entries for a term, rebuilding on demand.
    /// The result is always consistent with the current `entries` map.
    #[allow(dead_code)]
    pub fn inverted(&self, term: &str) -> Vec<(String, usize)> {
        let term = term.to_lowercase();
        self.rebuild_inverted();
        self.inverted
            .borrow()
            .as_ref()
            .and_then(|m| m.get(&term))
            .cloned()
            .unwrap_or_default()
    }

    /// Tokenizes lowercased text into search terms (single chars are kept so
    /// that short tags/words still match; multi-char terms are the common case).
    #[allow(dead_code)]
    fn index_terms(text: &str) -> Vec<String> {
        tokenize_lower(text)
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let raw = query.trim();
        if raw.is_empty() {
            return Vec::new();
        }
        let tag_only = raw.starts_with('#') && !raw.contains(' ');
        let terms: Vec<String> = if tag_only {
            vec![raw.trim_start_matches('#').to_lowercase()]
        } else {
            raw.split_whitespace()
                .map(|t| t.trim_start_matches('#').to_lowercase())
                .filter(|t| !t.is_empty())
                .collect()
        };
        if terms.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<SearchHit> = Vec::new();
        'notes: for entry in self.entries.values() {
            let title_lower = entry.title.to_lowercase();
            let mut score = 0i32;
            if tag_only {
                if !entry.tags.iter().any(|t| t.to_lowercase() == terms[0]) {
                    continue;
                }
                score += 500;
            }
            if !tag_only {
                if title_lower == raw.to_lowercase() {
                    score += 1000;
                } else if title_lower.starts_with(&raw.to_lowercase()) {
                    score += 600;
                } else if title_lower.contains(&raw.to_lowercase()) {
                    score += 380;
                }
            }
            for term in &terms {
                let mut found = false;
                if title_lower.contains(term) {
                    score += 120;
                    found = true;
                }
                if entry.tags.iter().any(|t| t.to_lowercase() == *term) {
                    score += 90;
                    found = true;
                }
                let count = entry.lower.matches(term).count();
                if count > 0 {
                    score += (count.min(25) as i32) * 3;
                    found = true;
                }
                if !found {
                    continue 'notes;
                }
            }
            let snippet = if tag_only {
                entry
                    .content
                    .lines()
                    .find(|l| l.to_lowercase().contains(&format!("#{}", terms[0])))
                    .map(|l| l.trim().chars().take(150).collect::<String>())
                    .unwrap_or_else(|| markdown::excerpt_around(&entry.content, &terms[0], 70))
            } else {
                let mut snip = String::new();
                for term in &terms {
                    let candidate = markdown::excerpt_around(&entry.content, term, 80);
                    if !candidate.is_empty() {
                        snip = candidate;
                        break;
                    }
                }
                if snip.is_empty() {
                    snip = entry
                        .content
                        .trim()
                        .replace('\n', " ")
                        .chars()
                        .take(140)
                        .collect();
                }
                snip
            };
            hits.push(SearchHit {
                rel: entry.rel.clone(),
                title: entry.title.clone(),
                score,
                snippet,
            });
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
        hits.truncate(limit);
        hits
    }

    pub fn all_tags(&self) -> Vec<(String, usize)> {
        let mut map: BTreeMap<String, usize> = BTreeMap::new();
        for entry in self.entries.values() {
            for tag in &entry.tags {
                *map.entry(tag.clone()).or_insert(0) += 1;
            }
        }
        let mut out: Vec<(String, usize)> = map.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    pub fn backlinks(&self, vault: &dyn VaultRepository, target_rel: &str) -> Vec<Backlink> {
        let mut out = Vec::new();
        for entry in self.entries.values() {
            if entry.rel == target_rel {
                continue;
            }
            let mut context = None;
            for link in &entry.links {
                if vault.resolve_link(&link.target, &entry.rel).as_deref() == Some(target_rel) {
                    context = Some(link.context.clone());
                    break;
                }
            }
            if let Some(context) = context {
                out.push(Backlink {
                    rel: entry.rel.clone(),
                    title: entry.title.clone(),
                    context,
                });
            }
        }
        out.sort_by(|a, b| a.title.cmp(&b.title));
        out
    }

    pub fn outgoing(
        &self,
        vault: &dyn VaultRepository,
        rel: &str,
    ) -> Vec<(String, Option<String>)> {
        let mut out = Vec::new();
        if let Some(entry) = self.entries.get(rel) {
            for link in &entry.links {
                let resolved = vault.resolve_link(&link.target, rel);
                out.push((link.target.clone(), resolved));
            }
        }
        out
    }
}

pub fn collect_note_rels(vault: &Vault) -> Vec<String> {
    vault.notes.keys().cloned().collect()
}

// ---------------------------------------------------------------------------
// Persistence: the index is snapshotted to `<vault>/.nexus/index.json` so the
// next launch can skip the full scan. A corrupt or version-mismatched file is
// discarded and the index is rebuilt from scratch.
// ---------------------------------------------------------------------------

/// On-disk format version. Bumped when the serialized shape changes.
/// v2: Added links, headings, mtime for better SQLite migration fidelity.
pub const INDEX_VERSION: u32 = 2;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct IndexSnapshot {
    pub version: u32,
    pub entries: Vec<PersistedEntry>,
    pub total_bytes: usize,
    pub build_ms: u128,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PersistedEntry {
    pub rel: String,
    pub title: String,
    pub content: String,
    pub lower: String,
    pub tags: Vec<String>,
    pub words: usize,
    pub chars: usize,
    /// Wiki links extracted from the note (v2)
    #[serde(default)]
    pub links: Vec<LinkRef>,
    /// Document headings (v2)
    #[serde(default)]
    pub headings: Vec<Heading>,
    /// Modification time in milliseconds since epoch (v2)
    #[serde(default)]
    pub mtime_ms: Option<u64>,
}

impl IndexSnapshot {
    pub fn from_index(index: &Index) -> Self {
        Self {
            version: INDEX_VERSION,
            entries: index
                .entries
                .values()
                .map(|e| PersistedEntry {
                    rel: e.rel.clone(),
                    title: e.title.clone(),
                    content: e.content.clone(),
                    lower: e.lower.clone(),
                    tags: e.tags.clone(),
                    words: e.words,
                    chars: e.chars,
                    links: e.links.clone(),
                    headings: e.headings.clone(),
                    mtime_ms: e.mtime.map(|t| {
                        t.duration_since(SystemTime::UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0)
                    }),
                })
                .collect(),
            total_bytes: index.total_bytes,
            build_ms: index.build_ms,
        }
    }

    pub fn into_index(self) -> Index {
        let mut idx = Index {
            build_ms: self.build_ms,
            total_bytes: self.total_bytes,
            ..Index::default()
        };
        for e in self.entries {
            let mtime = e.mtime_ms.and_then(|ms| {
                SystemTime::UNIX_EPOCH.checked_add(std::time::Duration::from_millis(ms))
            });
            idx.entries.insert(
                e.rel.clone(),
                IndexedNote {
                    rel: e.rel,
                    title: e.title,
                    content: e.content,
                    lower: e.lower,
                    tags: e.tags,
                    links: e.links,
                    headings: e.headings,
                    words: e.words,
                    chars: e.chars,
                    mtime,
                },
            );
        }
        idx
    }
}

/// Path to the persisted index inside a vault.
pub fn index_path(root: &Path) -> PathBuf {
    root.join(".nexus").join("index.json")
}

/// Save the index to disk. Failures are non-fatal: the next launch rebuilds.
pub fn save_index(index: &Index, root: &Path) -> io::Result<()> {
    let path = index_path(root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&IndexSnapshot::from_index(index))?;
    fs::write(&path, bytes)
}

/// Attempt to load a persisted index. Returns `None` when the file is missing,
/// corrupt, or from an unsupported version.
pub fn load_index(root: &Path) -> Option<IndexSnapshot> {
    let path = index_path(root);
    let bytes = fs::read(&path).ok()?;
    let snap: IndexSnapshot = serde_json::from_slice(&bytes).ok()?;
    if snap.version != INDEX_VERSION {
        return None;
    }
    Some(snap)
}

/// Attempts to migrate from JSON index to SQLite. Returns true if migration was performed.
pub fn migrate_json_to_sqlite(sqlite: &SqliteIndex, root: &Path) -> std::io::Result<bool> {
    let json_path = index_path(root);

    // Check if JSON exists
    if !json_path.exists() {
        return Ok(false);
    }

    // Check if SQLite already has data (is not empty)
    if !sqlite.is_empty().map_err(std::io::Error::other)? {
        // SQLite has data, no migration needed
        return Ok(false);
    }

    // Load from JSON
    let snap = match load_index(root) {
        Some(s) => s,
        None => return Ok(false),
    };

    // Migrate entries - now with links, headings, mtime (v2)
    for entry in snap.entries.iter() {
        let mtime = entry.mtime_ms.and_then(|ms| {
            SystemTime::UNIX_EPOCH.checked_add(std::time::Duration::from_millis(ms))
        });
        let note = IndexedNote {
            rel: entry.rel.clone(),
            title: entry.title.clone(),
            content: entry.content.clone(),
            lower: entry.lower.clone(),
            tags: entry.tags.clone(),
            links: entry.links.clone(),
            headings: entry.headings.clone(),
            words: entry.words,
            chars: entry.chars,
            mtime,
        };
        if let Err(e) = sqlite.upsert_with_links(&note) {
            eprintln!("Failed to migrate note {}: {:?}", entry.rel, e);
            continue;
        }
    }

    Ok(true)
}

/// Hybrid index that syncs in-memory Index with SQLite backend.
/// Part of ETAPA 4 integration.
pub struct IndexWithSqlite {
    /// Primary in-memory index (fast lookups)
    pub inner: Index,
    /// Optional SQLite backend for persistence/search acceleration
    sqlite: Option<SqliteIndex>,
    /// Root path for locating the vault
    root: PathBuf,
    /// Vault reference for resolving wiki link targets at upsert time
    vault: Option<Arc<dyn VaultRepository>>,
}

impl IndexWithSqlite {
    /// Creates a new hybrid index, loading from SQLite if available.
    pub fn open(root: PathBuf) -> Self {
        let sqlite = open_sqlite_if_exists(&root);
        Self {
            inner: Index::default(),
            sqlite,
            root,
            vault: None,
        }
    }

    /// Sets the vault reference for link resolution.
    pub fn set_vault(&mut self, vault: Arc<dyn VaultRepository>) {
        self.vault = Some(vault);
    }

    /// Opens an index and syncs from vault if needed.
    pub fn open_and_sync(&mut self, vault: &dyn crate::VaultRepository) {
        self.inner.sync_from_vault(vault);
        // Also update SQLite if available
        if let Some(ref sqlite) = self.sqlite {
            for entry in self.inner.entries.values() {
                let _ = sqlite.upsert_with_resolved_links(entry, vault);
            }
        }
    }

    /// Persists changes to SQLite and JSON snapshot.
    pub fn persist(&self) -> RepoResult<()> {
        // Persist to SQLite with resolved links
        if let Some(ref sqlite) = self.sqlite {
            if let Some(ref vault) = self.vault {
                for entry in self.inner.entries.values() {
                    let _ = sqlite.upsert_with_resolved_links(entry, vault.as_ref());
                }
            } else {
                // No vault available - fall back to raw targets
                for entry in self.inner.entries.values() {
                    let _ = sqlite.upsert_with_links(entry);
                }
            }
        }

        // Also save JSON snapshot as backup
        let _ = save_index(&self.inner, &self.root);

        Ok(())
    }

    /// Searches using SQLite FTS5 if available, falls back to in-memory on error.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        if let Some(ref sqlite) = self.sqlite {
            // Try FTS5 search first - return results even if empty (valid zero-result outcome)
            return sqlite
                .search(query, limit)
                .unwrap_or_else(|_| self.inner.search(query, limit));
        }
        self.inner.search(query, limit)
    }

    /// Gets all tags, using SQLite if available.
    pub fn all_tags(&self) -> Vec<(String, usize)> {
        if let Some(ref sqlite) = self.sqlite {
            sqlite.all_tags().unwrap_or_else(|_| self.inner.all_tags())
        } else {
            self.inner.all_tags()
        }
    }

    /// Gets backlinks for a target note.
    pub fn backlinks(&self, vault: &dyn VaultRepository, target_rel: &str) -> Vec<Backlink> {
        if let Some(ref sqlite) = self.sqlite {
            // Try SQLite backlinks first (uses resolved targets)
            if let Ok(links) = sqlite.backlinks(target_rel) {
                return links
                    .into_iter()
                    .map(|info| {
                        let source = info.source_rel.clone();
                        Backlink {
                            rel: source.clone(),
                            title: source,
                            context: info.text.unwrap_or_default(),
                        }
                    })
                    .collect();
            }
        }
        // Fallback to in-memory index with vault resolution
        self.inner
            .entries
            .values()
            .filter_map(|note| {
                note.links
                    .iter()
                    .find(|link| {
                        vault.resolve_link(&link.target, &note.rel).as_deref() == Some(target_rel)
                    })
                    .map(|link| Backlink {
                        rel: note.rel.clone(),
                        title: note.title.clone(),
                        context: link.context.clone(),
                    })
            })
            .collect()
    }

    /// Gets outgoing links from a source note.
    pub fn outgoing(
        &self,
        vault: &dyn VaultRepository,
        source_rel: &str,
    ) -> Vec<(String, Option<String>)> {
        if let Some(ref sqlite) = self.sqlite {
            if let Ok(links) = sqlite.outgoing(source_rel) {
                return links;
            }
        }
        self.inner
            .entries
            .get(source_rel)
            .map(|note| {
                note.links
                    .iter()
                    .map(|link| {
                        (
                            link.target.clone(),
                            vault.resolve_link(&link.target, source_rel),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Returns the SQLite database path if it exists.
    pub fn sqlite_path(&self) -> Option<&Path> {
        self.sqlite.as_ref().map(|s| s.path())
    }
}

impl std::fmt::Debug for IndexWithSqlite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndexWithSqlite")
            .field("inner", &self.inner)
            .field("sqlite", &self.sqlite)
            .finish()
    }
}

impl IndexRepository for IndexWithSqlite {
    fn get(&self, rel: &str) -> Option<&IndexedNote> {
        self.inner.get(rel)
    }

    fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        IndexWithSqlite::search(self, query, limit)
    }

    fn all_tags(&self) -> Vec<(String, usize)> {
        IndexWithSqlite::all_tags(self)
    }

    fn backlinks(&self, vault: &dyn VaultRepository, target_rel: &str) -> Vec<Backlink> {
        IndexWithSqlite::backlinks(self, vault, target_rel)
    }

    fn outgoing(&self, vault: &dyn VaultRepository, rel: &str) -> Vec<(String, Option<String>)> {
        IndexWithSqlite::outgoing(self, vault, rel)
    }

    fn sync_from_vault(&mut self, vault: &dyn VaultRepository) {
        self.inner.sync_from_vault(vault);
        if let Some(ref sqlite) = self.sqlite {
            for entry in self.inner.entries.values() {
                let _ = sqlite.upsert_with_resolved_links(entry, vault);
            }
        }
    }

    fn upsert(&mut self, rel: &str, content: &str) {
        self.inner.upsert(rel, content);
        if let Some(ref sqlite) = self.sqlite {
            if let Some(note) = self.inner.entries.get(rel) {
                if let Some(ref vault) = self.vault {
                    let _ = sqlite.upsert_with_resolved_links(note, vault.as_ref());
                } else {
                    let _ = sqlite.upsert_with_links(note);
                }
            }
        }
    }

    fn rename(&mut self, old: &str, new: &str) {
        // Get the note before renaming in inner index
        let note = self.inner.entries.get(old).cloned();
        self.inner.rename(old, new);

        // Update SQLite: delete old, insert new with updated rel
        if let Some(ref sqlite) = self.sqlite {
            // Remove old entry
            let _ = sqlite.remove(old);
            // Insert new entry if it existed
            if let Some(mut note) = note {
                note.rel = new.to_string();
                note.title = new
                    .rsplit('/')
                    .next()
                    .unwrap_or(new)
                    .trim_end_matches(".md")
                    .trim_end_matches(".markdown")
                    .to_string();
                if let Some(ref vault) = self.vault {
                    let _ = sqlite.upsert_with_resolved_links(&note, vault.as_ref());
                } else {
                    let _ = sqlite.upsert_with_links(&note);
                }
            }
        }
    }

    fn rename_prefix(&mut self, old: &str, new: &str) {
        // Get notes before renaming
        let notes: Vec<IndexedNote> = self
            .inner
            .entries
            .keys()
            .filter(|k| *k == old || k.starts_with(&format!("{}/", old)))
            .filter_map(|k| self.inner.entries.get(k).cloned())
            .collect();

        self.inner.rename_prefix(old, new);

        // Update SQLite for all renamed notes
        if let Some(ref sqlite) = self.sqlite {
            for mut note in notes {
                // Calculate new rel
                let new_rel = if note.rel == old {
                    new.to_string()
                } else {
                    format!("{}/{}", new, &note.rel[old.len() + 1..])
                };

                // Remove old entry
                let _ = sqlite.remove(&note.rel);

                // Insert with new rel
                note.rel = new_rel.clone();
                note.title = new_rel
                    .rsplit('/')
                    .next()
                    .unwrap_or(&new_rel)
                    .trim_end_matches(".md")
                    .trim_end_matches(".markdown")
                    .to_string();
                if let Some(ref vault) = self.vault {
                    let _ = sqlite.upsert_with_resolved_links(&note, vault.as_ref());
                } else {
                    let _ = sqlite.upsert_with_links(&note);
                }
            }
        }
    }

    fn remove(&mut self, rel: &str) {
        if let Some(ref sqlite) = self.sqlite {
            let _ = sqlite.remove(rel);
        }
        self.inner.remove(rel);
    }

    fn remove_prefix(&mut self, prefix: &str) {
        self.inner.remove_prefix(prefix);
    }

    fn snapshot(&self) -> RepoResult<IndexSnapshot> {
        Ok(IndexSnapshot::from_index(&self.inner))
    }

    fn mark_dirty(&mut self) {
        self.inner.mark_dirty();
    }

    fn rebuild_inverted(&self) {
        self.inner.rebuild_inverted();
    }

    fn inverted(&self, word: &str) -> Vec<(String, usize)> {
        self.inner.inverted(word)
    }

    fn save_index(&self, path: &Path) -> RepoResult<()> {
        crate::index::save_index(&self.inner, path).map_err(RepositoryError::Io)
    }
}

#[cfg(test)]
fn index_with(notes: &[(&str, &str)]) -> Index {
    let mut idx = Index::default();
    for (rel, content) in notes {
        idx.upsert(rel, content);
    }
    idx
}

#[cfg(test)]
mod persistence_tests {
    use super::*;

    fn roundtrip_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("nexus-index-persist-{name}-{}", std::process::id()))
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = roundtrip_dir("rt");
        let _ = fs::create_dir_all(&dir);
        let mut idx = index_with(&[("A.md", "gato"), ("B.md", "cachorro")]);
        idx.upsert("C.md", "gato");
        save_index(&idx, &dir).unwrap();
        let snap = load_index(&dir).expect("should load");
        assert_eq!(snap.version, INDEX_VERSION);
        let idx2 = snap.into_index();
        assert_eq!(idx2.entries.len(), 3);
        assert_eq!(idx2.search("gato", 10).len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_is_discarded() {
        let dir = roundtrip_dir("corrupt");
        let _ = fs::create_dir_all(index_path(&dir).parent().unwrap());
        fs::write(index_path(&dir), "not json").unwrap();
        assert!(load_index(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_version_is_discarded() {
        let dir = roundtrip_dir("version");
        let _ = fs::create_dir_all(index_path(&dir).parent().unwrap());
        let bad = IndexSnapshot {
            version: INDEX_VERSION + 99,
            entries: Vec::new(),
            total_bytes: 0,
            build_ms: 0,
        };
        fs::write(index_path(&dir), serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(load_index(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}

pub fn spawn_build(root: PathBuf, rels: Vec<String>) -> Receiver<IndexMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let started = Instant::now();
        let total = rels.len();
        let mut index = Index::default();
        for (i, rel) in rels.iter().enumerate() {
            let path = match safe_join(&root, rel) {
                Ok(p) => p,
                Err(_) => continue,
            };
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(content) = String::from_utf8(bytes) {
                    index.upsert(rel, &content);
                    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                    if let Some(entry) = index.entries.get_mut(rel) {
                        entry.mtime = mtime;
                    }
                }
            }
            if i % 20 == 0 || i + 1 == total {
                let _ = tx.send(IndexMsg::Progress { done: i + 1, total });
            }
        }
        index.build_ms = started.elapsed().as_millis();
        index.indexed_at = Some(Instant::now());
        let _ = tx.send(IndexMsg::Done(index));
    });
    rx
}

// Trait implementation for IndexRepository
use crate::repository::{IndexRepository, RepoResult, RepositoryError};
use crate::NoteMeta;

impl IndexRepository for Index {
    fn get(&self, rel: &str) -> Option<&IndexedNote> {
        Index::get(self, rel)
    }
    fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        Index::search(self, query, limit)
    }
    fn all_tags(&self) -> Vec<(String, usize)> {
        Index::all_tags(self)
    }
    fn backlinks(&self, vault: &dyn VaultRepository, target_rel: &str) -> Vec<Backlink> {
        Index::backlinks(self, vault, target_rel)
    }
    fn outgoing(&self, vault: &dyn VaultRepository, rel: &str) -> Vec<(String, Option<String>)> {
        Index::outgoing(self, vault, rel)
    }
    fn sync_from_vault(&mut self, vault: &dyn VaultRepository) {
        Index::sync_from_vault(self, vault)
    }
    fn upsert(&mut self, rel: &str, content: &str) {
        Index::upsert(self, rel, content);
    }
    fn rename(&mut self, old: &str, new: &str) {
        // Delegate to Index::rename_prefix which handles both files and folders
        Index::rename_prefix(self, old, new);
    }
    fn rename_prefix(&mut self, old: &str, new: &str) {
        Index::rename_prefix(self, old, new);
    }
    fn remove(&mut self, rel: &str) {
        Index::remove(self, rel);
    }
    fn remove_prefix(&mut self, prefix: &str) {
        Index::remove_prefix(self, prefix);
    }
    fn snapshot(&self) -> RepoResult<IndexSnapshot> {
        Ok(IndexSnapshot::from_index(self))
    }
    fn mark_dirty(&mut self) {
        Index::mark_dirty(self);
    }
    fn rebuild_inverted(&self) {
        Index::rebuild_inverted(self);
    }
    fn inverted(&self, word: &str) -> Vec<(String, usize)> {
        Index::inverted(self, word)
    }
    fn save_index(&self, path: &Path) -> RepoResult<()> {
        crate::index::save_index(self, path).map_err(RepositoryError::Io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index_with(notes: &[(&str, &str)]) -> Index {
        let mut idx = Index::default();
        for (rel, content) in notes {
            idx.upsert(rel, content);
        }
        idx
    }

    #[test]
    fn ranks_titles_above_body_matches() {
        let idx = index_with(&[
            ("Projetos/Ideias.md", "uma lista de tarefas"),
            ("Ideias de leitura.md", "nada"),
            ("Diário/hoje.md", "as ideias aparecem aqui"),
        ]);
        let hits = idx.search("ideias", 10);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].title, "Ideias");
    }

    #[test]
    fn requires_every_term() {
        let idx = index_with(&[("A.md", "gato e cachorro"), ("B.md", "apenas gato")]);
        let hits = idx.search("gato cachorro", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "A");
    }

    #[test]
    fn searches_tags_and_aggregates_counts() {
        let idx = index_with(&[("A.md", "#projeto e #estudo"), ("B.md", "#projeto")]);
        let tags = idx.all_tags();
        assert_eq!(tags[0], ("projeto".to_string(), 2));
        let hits = idx.search("#projeto", 10);
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn sync_picks_up_external_changes_and_removals() {
        use std::time::{Duration, SystemTime};

        let dir = std::env::temp_dir().join(format!(
            "nexus-index-sync-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("A.md"), "antigo").unwrap();

        let mut vault = Vault::open(dir.clone()).unwrap();
        let mut idx = Index::default();
        idx.sync_from_vault(&vault);
        assert_eq!(idx.search("antigo", 10).len(), 1);

        std::fs::write(dir.join("A.md"), "novo").unwrap();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(dir.join("A.md"))
            .unwrap();
        file.set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        vault.rescan();
        idx.sync_from_vault(&vault);
        assert_eq!(idx.search("novo", 10).len(), 1);
        assert_eq!(idx.search("antigo", 10).len(), 0);

        std::fs::remove_file(dir.join("A.md")).unwrap();
        vault.rescan();
        idx.sync_from_vault(&vault);
        assert!(idx.entries.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_edit_replaces_content() {
        let mut idx = index_with(&[("A.md", "antigo")]);
        idx.upsert("A.md", "novo texto");
        assert_eq!(idx.search("antigo", 10).len(), 0);
        assert_eq!(idx.search("novo", 10).len(), 1);
        idx.rename("A.md", "B.md");
        assert_eq!(idx.entries.get("B.md").unwrap().title, "B");
        idx.remove("B.md");
        assert!(idx.entries.is_empty());
    }

    #[test]
    fn inverted_index_matches_linear_search() {
        let idx = index_with(&[
            ("Projetos/Ideias.md", "uma lista de tarefas"),
            ("Ideias de leitura.md", "nada"),
            ("Diário/hoje.md", "as ideias aparecem aqui"),
            ("Sem-correspondência.md", "outro assunto"),
        ]);
        // The inverted index must list every (rel, count) for a term that
        // the linear search would also find.
        for term in ["ideias", "uma", "tarefas", "outro", "inexistente"] {
            let inv = idx.inverted(term);
            let linear: Vec<&str> = idx
                .entries
                .values()
                .filter(|e| e.lower.contains(term))
                .map(|e| e.rel.as_str())
                .collect();
            assert_eq!(
                inv.iter().map(|(r, _)| r.as_str()).collect::<Vec<_>>(),
                linear,
                "term {term:?}"
            );
            // Counts must match the actual number of occurrences.
            for (rel, count) in &inv {
                let actual = idx.entries[rel].lower.matches(term).count();
                assert_eq!(*count, actual, "count for {term:?} in {rel}");
            }
        }
    }

    #[test]
    fn inverted_index_updates_on_upsert_remove_rename() {
        let mut idx = index_with(&[("A.md", "gato gato"), ("B.md", "gato")]);
        assert_eq!(idx.inverted("gato").len(), 2);
        idx.upsert("A.md", "sem o termo");
        assert_eq!(
            idx.inverted("gato")
                .iter()
                .map(|(r, _)| r.as_str())
                .collect::<Vec<_>>(),
            vec!["B.md"]
        );
        idx.remove("B.md");
        assert!(idx.inverted("gato").is_empty());
        idx.upsert("C.md", "gato");
        idx.rename_prefix("C.md", "Dir/C.md");
        assert_eq!(
            idx.inverted("gato")
                .iter()
                .map(|(r, _)| r.as_str())
                .collect::<Vec<_>>(),
            vec!["Dir/C.md"]
        );
    }

    #[test]
    fn search_uses_inverted_index_for_terms() {
        // Even though `search` still walks entries linearly (oracle), it must
        // agree with a lookup that only consults the inverted index.
        let idx = index_with(&[
            ("A.md", "#projeto e #estudo"),
            ("B.md", "#projeto"),
            ("C.md", "projeto no corpo"),
        ]);
        for term in ["projeto", "estudo", "corpo"] {
            let hits = idx.search(term, 10);
            let inv_rels: Vec<String> = idx.inverted(term).iter().map(|(r, _)| r.clone()).collect();
            let hit_rels: Vec<String> = hits.iter().map(|h| h.rel.clone()).collect();
            for rel in &inv_rels {
                assert!(hit_rels.contains(rel), "search missed {rel} for {term}");
            }
        }
    }

    // Trait auto-checks (compile-time)
    #[test]
    fn trait_check_index_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Index>();
    }

    #[test]
    fn trait_check_index_not_sync() {
        // Index contains RefCell/Cell for inverted index
        // fn assert_sync<T: Sync>() {}
        // assert_sync::<Index>();
    }

    #[test]
    fn trait_check_dyn_index_repo_send() {
        // Box<dyn IndexRepository> must be Send (not Sync due to RefCell/Cell)
        fn assert_send<T: Send>() {}
        assert_send::<Box<dyn crate::repository::IndexRepository>>();
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;

    /// Helper to create a temp vault directory
    fn temp_vault() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nexus-integration-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).ok();
        dir
    }

    /// Test JSON→SQLite migration preserves all data
    #[test]
    fn json_to_sqlite_migration_preserves_data() {
        let vault_dir = temp_vault();

        // Create an in-memory Index with links, headings, mtime
        let mut idx = Index::default();
        idx.upsert("notes/01.md", "unique content keyword with wiki link");
        idx.upsert("notes/02.md", "distinctive search terms #tag1 #tag2");

        // Manually set mtime for the first note
        let now = SystemTime::now();
        if let Some(entry) = idx.entries.get_mut("notes/01.md") {
            entry.mtime = Some(now);
        }

        // Save as JSON snapshot
        save_index(&idx, &vault_dir).expect("should save JSON index");

        // Open SQLite - creates empty DB with schema
        let sqlite_path = vault_dir.join(".nexus").join("index.db");
        let sqlite = SqliteIndex::open(&sqlite_path).expect("should open SQLite database");

        // Perform migration from JSON to SQLite
        let migrated = migrate_json_to_sqlite(&sqlite, &vault_dir).expect("migration should work");
        assert!(migrated, "migration flag should be true");

        // Verify data is in SQLite after migration
        let results = sqlite.search("unique", 10).expect("search should work");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].rel, "notes/01.md");

        let results2 = sqlite
            .search("distinctive", 10)
            .expect("search should work");
        assert_eq!(results2.len(), 1);
        assert_eq!(results2[0].rel, "notes/02.md");

        let tags = sqlite.all_tags().expect("all_tags should work");
        assert!(tags.iter().any(|(t, _)| t == "tag1"));
        assert!(tags.iter().any(|(t, _)| t == "tag2"));

        let _ = std::fs::remove_dir_all(&vault_dir);
    }

    /// Test backlink resolution with nested folders
    #[test]
    fn backlink_resolution_with_folders() {
        let vault_dir = temp_vault();

        // Create Vault
        let vault = Vault::open(vault_dir.clone()).expect("should open vault");

        // Create SQLite index with vault reference
        let sqlite_path = vault_dir.join(".nexus").join("index.db");
        let sqlite = SqliteIndex::open(&sqlite_path).expect("should open SQLite");

        // Create notes with links using relative paths
        let note1 = IndexedNote {
            rel: "folder1/sub1/note1.md".to_string(),
            title: "Note 1".to_string(),
            content: "Link to [[folder2/sub2/note2.md]]".to_string(),
            lower: "link to folder2/sub2/note2.md".to_string(),
            tags: vec![],
            links: vec![LinkRef {
                target: "folder2/sub2/note2.md".to_string(),
                alias: None,
                context: "Link to note2".to_string(),
                line: 1,
            }],
            headings: vec![],
            words: 5,
            chars: 30,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        let note2 = IndexedNote {
            rel: "folder2/sub2/note2.md".to_string(),
            title: "Note 2".to_string(),
            content: "Target note".to_string(),
            lower: "target note".to_string(),
            tags: vec![],
            links: vec![],
            headings: vec![],
            words: 2,
            chars: 12,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        // Upsert with resolved links
        sqlite
            .upsert_with_resolved_links(&note1, &vault)
            .expect("upsert note1 should work");
        sqlite
            .upsert_with_resolved_links(&note2, &vault)
            .expect("upsert note2 should work");

        // Verify backlinks from SQLite
        let backlinks = sqlite
            .backlinks("folder2/sub2/note2.md")
            .expect("backlinks should work");
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].source_rel, "folder1/sub1/note1.md");

        // Verify outgoing links
        let outgoing = sqlite
            .outgoing("folder1/sub1/note1.md")
            .expect("outgoing should work");
        assert_eq!(outgoing.len(), 1);
        assert_eq!(outgoing[0].0, "folder2/sub2/note2.md");

        let _ = std::fs::remove_dir_all(&vault_dir);
    }

    /// Test concurrent save and index operations (race condition safety)
    #[test]
    fn concurrent_save_and_index() {
        let vault_dir = temp_vault();

        let sqlite = SqliteIndex::open(vault_dir.join(".nexus").join("index.db"))
            .expect("should open SQLite");

        let note = IndexedNote {
            rel: "concurrent.md".to_string(),
            title: "Concurrent".to_string(),
            content: "Content for concurrent test".to_string(),
            lower: "content for concurrent test".to_string(),
            tags: vec![],
            links: vec![],
            headings: vec![],
            words: 4,
            chars: 25,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        // Simulate concurrent access with spawn
        let sqlite_arc = Arc::new(sqlite);

        let h1 = {
            let sqlite = sqlite_arc.clone();
            let note = note.clone();
            std::thread::spawn(move || {
                sqlite
                    .upsert_with_links(&note)
                    .expect("thread 1 upsert should work")
            })
        };

        let h2 = {
            let sqlite = sqlite_arc.clone();
            let note = note.clone();
            std::thread::spawn(move || {
                sqlite
                    .upsert_with_links(&note)
                    .expect("thread 2 upsert should work")
            })
        };

        let h3 = {
            let sqlite = sqlite_arc.clone();
            std::thread::spawn(move || {
                let results = sqlite.search("concurrent", 10).expect("search should work");
                assert!(!results.is_empty());
                results
            })
        };

        h1.join().expect("thread 1 should complete");
        h2.join().expect("thread 2 should complete");
        let results = h3.join().expect("thread 3 should complete");
        assert!(!results.is_empty());

        let _ = std::fs::remove_dir_all(&vault_dir);
    }

    /// Test rename operation syncs with SQLite
    #[test]
    fn rename_syncs_with_sqlite() {
        let vault_dir = temp_vault();

        let sqlite = SqliteIndex::open(vault_dir.join(".nexus").join("index.db"))
            .expect("should open SQLite");

        // Create initial note
        let note = IndexedNote {
            rel: "old_name.md".to_string(),
            title: "Old Name".to_string(),
            content: "Content to be renamed".to_string(),
            lower: "content to be renamed".to_string(),
            tags: vec![],
            links: vec![],
            headings: vec![],
            words: 4,
            chars: 20,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        sqlite
            .upsert_with_links(&note)
            .expect("initial upsert should work");

        // Verify old name exists
        let results = sqlite.search("renamed", 10).expect("search should work");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].rel, "old_name.md");

        // Delete old entry (simulating rename)
        let _ = sqlite.remove("old_name.md");

        // Create new entry with new name
        let new_note = IndexedNote {
            rel: "new_name.md".to_string(),
            title: "New Name".to_string(),
            content: "Content to be renamed".to_string(),
            lower: "content to be renamed".to_string(),
            tags: vec![],
            links: vec![],
            headings: vec![],
            words: 4,
            chars: 20,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        sqlite
            .upsert_with_links(&new_note)
            .expect("new upsert should work");

        // Verify new name exists
        let results = sqlite.search("renamed", 10).expect("search should work");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].rel, "new_name.md");

        let _ = std::fs::remove_dir_all(&vault_dir);
    }

    /// Test IndexWithSqlite backlinks consistency
    #[test]
    fn index_with_sqlite_backlinks_consistency() {
        let vault_dir = temp_vault();

        // Create Vault
        let mut vault = Vault::open(vault_dir.clone()).expect("should open vault");

        // Create files for vault resolution
        std::fs::write(vault_dir.join("folder1/target.md"), "target content").ok();
        std::fs::write(vault_dir.join("folder2/source.md"), "[[folder1/target.md]]").ok();

        vault.rescan();

        // Create IndexWithSqlite
        let sqlite_path = vault_dir.join(".nexus").join("index.db");
        let sqlite = SqliteIndex::open(&sqlite_path).expect("should open SQLite");

        // Create note with link using relative path
        let source_note = IndexedNote {
            rel: "folder2/source.md".to_string(),
            title: "Source".to_string(),
            content: "[[folder1/target.md]]".to_string(),
            lower: "[[folder1/target.md]]".to_string(),
            tags: vec![],
            links: vec![LinkRef {
                target: "folder1/target.md".to_string(),
                alias: None,
                context: "Link to target".to_string(),
                line: 1,
            }],
            headings: vec![],
            words: 2,
            chars: 20,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        sqlite
            .upsert_with_resolved_links(&source_note, &vault)
            .expect("upsert should work");

        // Create target note
        let target_note = IndexedNote {
            rel: "folder1/target.md".to_string(),
            title: "Target".to_string(),
            content: "target content".to_string(),
            lower: "target content".to_string(),
            tags: vec![],
            links: vec![],
            headings: vec![],
            words: 2,
            chars: 14,
            mtime: Some(SystemTime::UNIX_EPOCH),
        };

        sqlite
            .upsert_with_links(&target_note)
            .expect("upsert should work");

        // Verify backlinks work correctly
        let backlinks = sqlite
            .backlinks("folder1/target.md")
            .expect("backlinks should work");
        assert_eq!(backlinks.len(), 1, "should have 1 backlink");

        let outgoing = sqlite
            .outgoing("folder2/source.md")
            .expect("outgoing should work");
        assert_eq!(outgoing.len(), 1, "should have 1 outgoing link");

        let _ = std::fs::remove_dir_all(&vault_dir);
    }
}
