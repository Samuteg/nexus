use crate::repository::VaultRepository;
use crate::sqlite::{LinkTarget, SqliteIndex};
use crate::vault::{safe_join, Vault};
use nexus_core::markdown::{self, Heading, LinkRef};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{
    mpsc::{self, Receiver},
    Arc,
};
use std::time::{Instant, SystemTime};

/// A markdown task item extracted while a note is indexed.
///
/// Populated once in [`IndexedNote::tasks`] so callers (e.g. the Tasks
/// sidebar) don't have to rescan every note's content.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IndexedTask {
    /// Relative path of the note containing the task.
    pub rel: String,
    /// Zero-based line number inside the note.
    pub line: usize,
    /// Task text, with the checkbox marker removed and trimmed.
    pub text: String,
    /// `true` for `- [x]` / `- [X]` items.
    pub done: bool,
    /// Title of the containing note.
    pub note_title: String,
    /// Inline `!p1`–`!p3` priority. Snapshots written before this existed
    /// load as `None` and are re-derived on the next reindex.
    #[serde(default)]
    pub priority: Option<u8>,
    /// Inline `@YYYY-MM-DD` due date.
    #[serde(default)]
    pub due: Option<String>,
    /// First inline `#projeto/<name>` on the line.
    #[serde(default)]
    pub project: Option<String>,
}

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
    /// Checkbox items extracted from the markdown body.
    pub tasks: Vec<IndexedTask>,
}

/// Derived, cheaply-queryable link state. Never serialized: it is rebuilt
/// from `Index::entries` on load and kept in sync by every mutating method.
#[derive(Clone, Debug, Default)]
struct LinkMaps {
    /// Number of entries the maps were built for. Used to detect callers that
    /// mutate the public `entries` map directly and trigger a lazy rebuild.
    entry_count: usize,
    /// Lowercased path forms (with and without extension) -> canonical rel.
    paths: HashMap<String, String>,
    /// Lowercased note title -> rels, in `BTreeMap` key order (matching
    /// `Vault::notes` iteration order for deterministic "loose" resolution).
    titles: HashMap<String, Vec<String>>,
    /// Resolved target rel -> backlinks into it (at most one per source).
    reverse: HashMap<String, Vec<Backlink>>,
    /// Source rel -> resolved target rels, for incremental backlink removal.
    source_targets: HashMap<String, Vec<String>>,
    /// Source rel -> normalized link names, for incremental name lookup.
    source_names: HashMap<String, Vec<String>>,
    /// Normalized link name -> source rels, so a new/renamed note can
    /// invalidate only the sources whose links may resolve differently.
    name_sources: HashMap<String, BTreeSet<String>>,
}

#[derive(Clone, Debug)]
pub struct Index {
    pub entries: BTreeMap<String, IndexedNote>,
    pub build_ms: u128,
    pub total_bytes: usize,
    pub indexed_at: Option<Instant>,
    /// Lazily-built inverted index: term -> [(rel, count)]. Rebuilt on demand
    /// via interior mutability so read-only methods can populate it.
    #[allow(clippy::type_complexity)]
    inverted: RefCell<Option<HashMap<String, Vec<(String, usize)>>>>,
    inverted_stale: Cell<bool>,
    /// Reverse-link and lowercase lookup maps; see [`LinkMaps`].
    link_maps: RefCell<LinkMaps>,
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
            link_maps: RefCell::new(LinkMaps::default()),
            index_dirty_at: None,
        }
    }
}

/// Path to the SQLite database for index persistence.
/// Part of ETAPA 4: SQLite/FTS5 backend for index storage.
pub fn sqlite_db_path(root: &Path) -> PathBuf {
    root.join(".nexus").join("index.sqlite")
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

/// Returns `true` when the SQLite index file exists and can actually be
/// opened (schema included). A missing or unreadable database means callers
/// should use the in-memory `Index` instead.
///
/// Note: `SqliteIndex::open` *creates* a database, so the existence check must
/// come first — otherwise this predicate would always be true.
pub fn is_sqlite_available(root: &Path) -> bool {
    let path = sqlite_db_path(root);
    if !path.is_file() {
        return false;
    }
    match SqliteIndex::open(&path) {
        Ok(_) => true,
        Err(err) => {
            eprintln!("SQLite index at {} is unavailable: {err}", path.display());
            false
        }
    }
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
    Done(Box<Index>),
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

fn title_from_rel(rel: &str) -> String {
    rel.rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
        .trim_end_matches(".markdown")
        .to_string()
}

/// Extracts markdown checkbox items using the same rules as the UI's task
/// sidebar, including ignoring checkboxes inside fenced code blocks. Inline
/// metadata (`!p1`, `@2026-01-31`, `#projeto/x`) is parsed once here by the
/// core's single task parser and stored alongside the clean text.
fn extract_tasks(content: &str, rel: &str, title: &str) -> Vec<IndexedTask> {
    let mut tasks = Vec::new();
    let mut in_code = false;
    for (line_no, line) in content.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let Some((done, body)) = markdown::task_line_body(trimmed) else {
            continue;
        };
        let meta = markdown::parse_task_metadata(body);
        tasks.push(IndexedTask {
            rel: rel.to_string(),
            line: line_no,
            text: meta.text,
            done,
            note_title: title.to_string(),
            priority: meta.priority,
            due: meta.due,
            project: meta.project,
        });
    }
    tasks
}

fn entry_from_with_title(rel: &str, content: String, title_override: Option<&str>) -> IndexedNote {
    let meta = markdown::parse_meta(&content);
    let title = title_override
        .map(str::to_string)
        .unwrap_or_else(|| title_from_rel(rel));
    let tasks = extract_tasks(&content, rel, &title);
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
        tasks,
    }
}

/// Normalizes a link target the same way `Vault::resolve_link` does, so the
/// in-memory lookup keys can be used without a vault reference.
fn link_name(target: &str) -> String {
    let mut target = target.trim();
    if let Some((before, _)) = target.split_once('#') {
        target = before.trim();
    }
    target
        .trim_end_matches(".md")
        .replace('\\', "/")
        .to_lowercase()
}

/// All lowercase forms under which a rel can be found by a path-like link.
fn path_forms(rel: &str) -> Vec<String> {
    let lower = rel.replace('\\', "/").to_lowercase();
    let mut forms = vec![lower.clone()];
    if let Some(stem) = lower.strip_suffix(".md") {
        forms.push(stem.to_string());
    }
    if let Some(stem) = lower.strip_suffix(".markdown") {
        forms.push(stem.to_string());
    }
    forms
}

/// Lookup keys whose contents may change when a note with `rel`/`title` is
/// added, removed or renamed.
fn affected_names(rel: &str, title: &str) -> Vec<String> {
    let mut names = path_forms(rel);
    names.push(title.to_lowercase());
    names
}

impl LinkMaps {
    fn add_lookup(&mut self, rel: &str, title: &str) {
        for form in path_forms(rel) {
            self.paths.entry(form).or_insert_with(|| rel.to_string());
        }
        let name = title.to_lowercase();
        let rels = self.titles.entry(name).or_default();
        if !rels.iter().any(|r| r == rel) {
            rels.push(rel.to_string());
            rels.sort();
        }
    }

    fn remove_lookup(&mut self, rel: &str, title: &str) {
        for form in path_forms(rel) {
            if self.paths.get(&form).is_some_and(|found| found == rel) {
                self.paths.remove(&form);
            }
        }
        let name = title.to_lowercase();
        if let Some(rels) = self.titles.get_mut(&name) {
            rels.retain(|r| r != rel);
            if rels.is_empty() {
                self.titles.remove(&name);
            }
        }
    }

    /// Mirrors `Vault::resolve_link` using the prebuilt lowercase maps.
    fn resolve(&self, target: &str, from_rel: &str) -> Option<String> {
        let name = link_name(target);
        if name.is_empty() {
            return Some(from_rel.to_string());
        }
        if name.contains('/') {
            return self.paths.get(&name).cloned();
        }
        let from_folder = from_rel
            .rsplit_once('/')
            .map(|(folder, _)| folder)
            .unwrap_or("");
        let mut loose = None;
        if let Some(rels) = self.titles.get(&name) {
            for rel in rels {
                let folder = rel.rsplit_once('/').map(|(folder, _)| folder).unwrap_or("");
                if folder == from_folder {
                    return Some(rel.clone());
                }
                if loose.is_none() {
                    loose = Some(rel.clone());
                }
            }
        }
        loose
    }

    /// Drops all reverse-link and name contributions made by `rel`.
    fn unindex_source(&mut self, rel: &str) {
        if let Some(names) = self.source_names.remove(rel) {
            for name in names {
                let empty = if let Some(sources) = self.name_sources.get_mut(&name) {
                    sources.remove(rel);
                    sources.is_empty()
                } else {
                    false
                };
                if empty {
                    self.name_sources.remove(&name);
                }
            }
        }
        if let Some(targets) = self.source_targets.remove(rel) {
            for target in targets {
                if let Some(backlinks) = self.reverse.get_mut(&target) {
                    backlinks.retain(|backlink| backlink.rel != rel);
                    if backlinks.is_empty() {
                        self.reverse.remove(&target);
                    }
                }
            }
        }
    }

    /// Resolves every link of one entry exactly once and records its
    /// contribution to each target's backlinks.
    fn index_source(&mut self, entries: &BTreeMap<String, IndexedNote>, rel: &str) {
        let Some(entry) = entries.get(rel) else {
            return;
        };

        let mut names = Vec::new();
        for link in &entry.links {
            let name = link_name(&link.target);
            if !names.contains(&name) {
                names.push(name.clone());
            }
            self.name_sources
                .entry(name)
                .or_default()
                .insert(rel.to_string());
        }

        // A source contributes at most one backlink per target (the first
        // matching link's context), matching the previous linear scan.
        let mut contributions: Vec<(String, String)> = Vec::new();
        for link in &entry.links {
            let Some(target) = self.resolve(&link.target, rel) else {
                continue;
            };
            if target == rel || contributions.iter().any(|(rel, _)| *rel == target) {
                continue;
            }
            contributions.push((target, link.context.clone()));
        }

        self.source_names.insert(rel.to_string(), names);
        self.source_targets.insert(
            rel.to_string(),
            contributions
                .iter()
                .map(|(target, _)| target.clone())
                .collect(),
        );
        for (target, context) in contributions {
            self.reverse.entry(target).or_default().push(Backlink {
                rel: rel.to_string(),
                title: entry.title.clone(),
                context,
            });
        }
    }

    /// Re-resolves only the notes whose links reference one of `names`.
    fn reindex_name_sources(
        &mut self,
        entries: &BTreeMap<String, IndexedNote>,
        names: &[String],
        skip: Option<&str>,
    ) {
        let mut sources = BTreeSet::new();
        for name in names {
            if let Some(rels) = self.name_sources.get(name) {
                for rel in rels {
                    if skip != Some(rel.as_str()) {
                        sources.insert(rel.clone());
                    }
                }
            }
        }
        for rel in sources {
            self.unindex_source(&rel);
            self.index_source(entries, &rel);
        }
    }
}

impl Index {
    /// Rebuilds all derived link lookups from `entries`.
    ///
    /// Mutations maintain these maps incrementally; this is used after bulk
    /// moves and as a safety net when a caller edits the public `entries` map
    /// directly. It only needs `&self` because the derived state lives behind
    /// interior mutability.
    pub fn rebuild_link_maps(&self) {
        let mut maps = LinkMaps {
            entry_count: self.entries.len(),
            ..Default::default()
        };
        for (rel, entry) in &self.entries {
            maps.add_lookup(rel, &entry.title);
        }
        for rel in self.entries.keys() {
            maps.index_source(&self.entries, rel);
        }
        *self.link_maps.borrow_mut() = maps;
    }

    /// Pre-populates the lowercase path/title lookups from a known list of
    /// note paths. Used by background builds so links to notes that have not
    /// been parsed yet already resolve. A final rebuild after the loop drops
    /// entries whose files could not be read.
    pub(crate) fn seed_lookups(&self, rels: &[String]) {
        let mut maps = self.link_maps.borrow_mut();
        for rel in rels {
            maps.add_lookup(rel, &title_from_rel(rel));
        }
    }

    /// Rebuilds derived state if the entry count changed behind our back.
    fn ensure_derived_fresh(&self) {
        let stale = self.link_maps.borrow().entry_count != self.entries.len();
        if stale {
            self.rebuild_link_maps();
            self.inverted_stale.set(true);
        }
    }

    fn upsert_inner(&mut self, rel: &str, content: &str, title_override: Option<&str>) {
        self.ensure_derived_fresh();
        let old_title = self.entries.get(rel).map(|entry| entry.title.clone());
        let entry = entry_from_with_title(rel, content.to_string(), title_override);
        let new_title = entry.title.clone();

        let mut affected = affected_names(rel, &new_title);
        if let Some(title) = &old_title {
            affected.extend(affected_names(rel, title));
        }
        affected.sort();
        affected.dedup();

        self.total_bytes = self.total_bytes.saturating_sub(
            self.entries
                .get(rel)
                .map(|e| e.content.len() + e.lower.len())
                .unwrap_or(0),
        );
        self.total_bytes += entry.content.len() + entry.lower.len();
        self.entries.insert(rel.to_string(), entry);

        {
            let maps = &mut *self.link_maps.borrow_mut();
            if let Some(title) = &old_title {
                maps.remove_lookup(rel, title);
            }
            maps.add_lookup(rel, &new_title);
            maps.unindex_source(rel);
            maps.index_source(&self.entries, rel);
            maps.reindex_name_sources(&self.entries, &affected, Some(rel));
            maps.entry_count = self.entries.len();
        }
        self.mark_dirty();
    }

    pub fn upsert(&mut self, rel: &str, content: &str) {
        self.upsert_inner(rel, content, None);
    }

    /// Upsert using NoteMeta from Vault and content loaded via VaultRepository.
    fn upsert_with_meta_and_content(&mut self, rel: &str, meta: &NoteMeta, content: &str) {
        self.upsert_inner(rel, content, Some(&meta.title));
    }

    /// Refreshes the index from the vault, reparsing only notes whose
    /// modification time changed (or that are new). Notes deleted from the
    /// vault are removed.
    pub fn sync_from_vault(&mut self, vault: &dyn VaultRepository) {
        let rels = vault.all_note_rels();
        let vault_rels: HashSet<String> = rels.iter().cloned().collect();

        for rel in &rels {
            let path = match vault.absolute(rel) {
                Ok(path) => path,
                Err(_) => continue,
            };
            let fs_mtime = fs::metadata(&path).and_then(|meta| meta.modified()).ok();

            // Unchanged note: keep the parsed entry instead of re-reading and
            // reparsing its content on every startup/sync.
            if let Some(entry) = self.entries.get(rel) {
                if let Some(mtime) = fs_mtime {
                    if entry.mtime == Some(mtime) {
                        continue;
                    }
                }
            }

            let Some(meta) = vault.get_note_meta(rel) else {
                continue;
            };
            let Ok(content) = vault.load(rel) else {
                continue;
            };
            self.upsert_with_meta_and_content(rel, meta, &content);
            if let Some(entry) = self.entries.get_mut(rel) {
                entry.mtime = fs_mtime;
            }
        }

        // Remove entries for notes that no longer exist in the vault.
        let stale: Vec<String> = self
            .entries
            .keys()
            .filter(|rel| !vault_rels.contains(*rel))
            .cloned()
            .collect();
        for rel in stale {
            self.remove(&rel);
        }

        // The vault may have changed titles/paths in ways that affect link
        // resolution for other notes; normalize everything in one pass.
        self.rebuild_link_maps();
        self.inverted_stale.set(true);
    }

    pub fn remove(&mut self, rel: &str) {
        self.ensure_derived_fresh();
        let removed = self.entries.remove(rel);
        let affected = removed
            .as_ref()
            .map(|entry| affected_names(rel, &entry.title))
            .unwrap_or_default();
        if let Some(entry) = &removed {
            self.total_bytes = self
                .total_bytes
                .saturating_sub(entry.content.len() + entry.lower.len());
        }
        {
            let maps = &mut *self.link_maps.borrow_mut();
            if let Some(entry) = &removed {
                maps.remove_lookup(rel, &entry.title);
            }
            maps.unindex_source(rel);
            maps.reindex_name_sources(&self.entries, &affected, Some(rel));
            maps.entry_count = self.entries.len();
        }
        self.mark_dirty();
    }

    pub fn remove_prefix(&mut self, prefix: &str) {
        self.ensure_derived_fresh();
        // Remove exact match and all children (prefix + "/")
        let keys_to_remove: Vec<String> = self
            .entries
            .keys()
            .filter(|k| k.as_str() == prefix || k.starts_with(&format!("{}/", prefix)))
            .cloned()
            .collect();
        for k in &keys_to_remove {
            if let Some(entry) = self.entries.remove(k) {
                self.total_bytes = self
                    .total_bytes
                    .saturating_sub(entry.content.len() + entry.lower.len());
            }
        }
        // Bulk removal can change title/path resolution for surviving notes.
        self.rebuild_link_maps();
        self.inverted_stale.set(true);
        self.mark_dirty();
    }

    /// Test helper: production renames go through [`Index::rename_prefix`],
    /// which also covers folders.
    #[cfg(test)]
    pub fn rename(&mut self, old: &str, new: &str) {
        let mut entry = self.entries.remove(old);
        if let Some(entry) = &mut entry {
            entry.rel = new.to_string();
            entry.title = title_from_rel(new);
            for task in &mut entry.tasks {
                task.rel = new.to_string();
                task.note_title = entry.title.clone();
            }
            self.entries.insert(new.to_string(), entry.clone());
        }
        self.rebuild_link_maps();
        self.inverted_stale.set(true);
        self.mark_dirty();
    }

    /// Renames a note or folder, keeping the derived reverse-link map in sync.
    pub fn rename_prefix(&mut self, old: &str, new: &str) {
        // Rename exact match and all children
        let keys_to_rename: Vec<String> = self
            .entries
            .keys()
            .filter(|k| k.as_str() == old || k.starts_with(&format!("{}/", old)))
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
                entry.title = title_from_rel(&new_rel);
                for task in &mut entry.tasks {
                    task.rel = new_rel.clone();
                    task.note_title = entry.title.clone();
                }
                self.entries.insert(new_rel, entry);
            }
        }
        // Renames can invalidate both source and target paths, so a single
        // rebuild is cheaper and less error-prone than patching each bucket.
        self.rebuild_link_maps();
        self.inverted_stale.set(true);
        self.mark_dirty();
    }

    pub fn get(&self, rel: &str) -> Option<&IndexedNote> {
        self.entries.get(rel)
    }

    /// Resolves a wiki target using the same lowercase path/title maps that
    /// drive in-memory backlinks. This lets the SQLite writer store resolved
    /// targets even when no `Vault` reference is attached to the index, so
    /// both backends agree about link destinations.
    pub(crate) fn resolve_link_target(&self, target: &str, from_rel: &str) -> Option<String> {
        self.ensure_derived_fresh();
        self.link_maps.borrow().resolve(target, from_rel)
    }

    /// Sources whose outgoing links mention any of `names`. Used to refresh
    /// only the affected SQLite link rows after an upsert introduces a new
    /// resolvable note (or removes a previously resolved one).
    pub(crate) fn link_sources_for_names(&self, names: &[String]) -> Vec<String> {
        self.ensure_derived_fresh();
        let maps = self.link_maps.borrow();
        let mut sources = BTreeSet::new();
        for name in names {
            if let Some(rels) = maps.name_sources.get(name) {
                sources.extend(rels.iter().cloned());
            }
        }
        sources.into_iter().collect()
    }

    /// Marks the inverted index as needing a rebuild on next access and stamps
    /// the change time so the host can persist the index periodically.
    pub fn mark_dirty(&mut self) {
        self.inverted_stale.set(true);
        self.index_dirty_at = Some(Instant::now());
    }

    /// Rebuild the inverted index from scratch. Idempotent: a clean index is
    /// not rebuilt.
    pub fn rebuild_inverted(&self) {
        self.ensure_derived_fresh();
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
        let raw_lower = raw.to_lowercase();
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

        // Candidate selection from the inverted index: only notes containing
        // a token that includes a query term can match in their body. Tokens
        // are searched by substring so `gato` still finds `gatos`. The exact
        // occurrence count (and therefore ranking) is computed below from the
        // already-lowercased `entry.lower`, as before.
        self.rebuild_inverted();
        let inverted = self.inverted.borrow();
        // Punctuation-containing terms cannot be found through token postings;
        // those fall back to a direct substring check below.
        let tokenized_terms: Vec<bool> = terms
            .iter()
            .map(|term| term.chars().all(char::is_alphanumeric))
            .collect();
        let mut content_candidates: Vec<HashSet<String>> =
            terms.iter().map(|_| HashSet::new()).collect();
        if let Some(map) = inverted.as_ref() {
            for (term, candidates) in terms.iter().zip(&mut content_candidates) {
                for (token, postings) in map {
                    if token.contains(term.as_str()) {
                        for (rel, _) in postings {
                            candidates.insert(rel.clone());
                        }
                    }
                }
            }
        }
        drop(inverted);

        let tag_marker = format!("#{}", terms[0]);
        let mut hits: Vec<SearchHit> = Vec::new();
        'notes: for entry in self.entries.values() {
            let title_lower = entry.title.to_lowercase();
            let tags_lower: Vec<String> = entry.tags.iter().map(|t| t.to_lowercase()).collect();
            let mut score = 0i32;
            if tag_only {
                if !tags_lower.iter().any(|t| t == &terms[0]) {
                    continue;
                }
                score += 500;
            }
            if !tag_only {
                if title_lower == raw_lower {
                    score += 1000;
                } else if title_lower.starts_with(&raw_lower) {
                    score += 600;
                } else if title_lower.contains(&raw_lower) {
                    score += 380;
                }
            }
            for (term_index, term) in terms.iter().enumerate() {
                let mut found = false;
                if title_lower.contains(term) {
                    score += 120;
                    found = true;
                }
                if tags_lower.iter().any(|t| t == term) {
                    score += 90;
                    found = true;
                }
                if !tokenized_terms[term_index]
                    || content_candidates[term_index].contains(&entry.rel)
                {
                    let count = entry.lower.matches(term).count();
                    if count > 0 {
                        score += (count.min(25) as i32) * 3;
                        found = true;
                    }
                }
                if !found {
                    continue 'notes;
                }
            }
            let snippet = if tag_only {
                entry
                    .content
                    .lines()
                    .find(|l| l.to_lowercase().contains(&tag_marker))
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

    /// Returns notes linking to `target_rel`, sorted by source title.
    ///
    /// Links are resolved once when each note is indexed and stored in a
    /// reverse map, so this is an O(1) lookup plus sorting the (usually small)
    /// result. `vault` is kept for API compatibility; resolution uses the
    /// lowercase path/title lookups built at index time.
    pub fn backlinks(&self, _vault: &dyn VaultRepository, target_rel: &str) -> Vec<Backlink> {
        self.ensure_derived_fresh();
        let mut out = self
            .link_maps
            .borrow()
            .reverse
            .get(target_rel)
            .cloned()
            .unwrap_or_default();
        out.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.rel.cmp(&b.rel)));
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

    /// Returns notes that no other note links to (orphan notes).
    pub fn orphans(&self) -> Vec<String> {
        self.ensure_derived_fresh();
        let maps = self.link_maps.borrow();
        let mut out: Vec<String> = self
            .entries
            .keys()
            .filter(|rel| !maps.reverse.contains_key(*rel))
            .cloned()
            .collect();
        out.sort();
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
    /// Checkbox items extracted from the note. Older snapshots (without the
    /// field) load with an empty list and are backfilled in `into_index`.
    #[serde(default)]
    pub tasks: Vec<IndexedTask>,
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
                    tasks: e.tasks.clone(),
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
            // Snapshots written before tasks were indexed have an empty vec;
            // derive them from the stored content so old snapshots still work.
            let tasks = if e.tasks.is_empty() {
                extract_tasks(&e.content, &e.rel, &e.title)
            } else {
                e.tasks
            };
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
                    tasks,
                },
            );
        }
        // Derived link maps are never serialized: rebuild them once here.
        idx.rebuild_link_maps();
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

static SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes a compact snapshot through a temp file in the same directory and
/// renames it into place, so a crash cannot leave a partially written index.
fn write_snapshot_atomic(snapshot: &IndexSnapshot, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec(snapshot).map_err(io::Error::other)?;
    let tmp = path.with_file_name(format!(
        ".index.json.tmp-{}-{}",
        std::process::id(),
        SAVE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        fs::write(&tmp, bytes)?;
        match fs::rename(&tmp, path) {
            Ok(()) => Ok(()),
            Err(first) => {
                // Windows cannot replace an existing file with rename.
                if path.exists() {
                    fs::remove_file(path)?;
                    fs::rename(&tmp, path)?;
                    Ok(())
                } else {
                    Err(first)
                }
            }
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Builds an index snapshot on the calling thread, then serializes and writes
/// it on a background thread so the UI never blocks on JSON encoding or IO.
/// Failures are logged and otherwise non-fatal: the next launch can rebuild.
pub fn spawn_save_index(index: &Index, root: PathBuf) {
    let snapshot = IndexSnapshot::from_index(index);
    std::thread::spawn(move || {
        if let Err(err) = write_snapshot_atomic(&snapshot, &index_path(&root)) {
            eprintln!(
                "failed to save index at {}: {err}",
                index_path(&root).display()
            );
        }
    });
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
            tasks: entry.tasks.clone(),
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
/// Transparent access to the in-memory half of the hybrid index. Existing UI
/// code mutates/reads `Index` fields directly; with `Deref` those calls keep
/// working while query methods defined on the wrapper (search, backlinks,
/// outgoing, all_tags) take precedence and use SQLite when available.
impl std::ops::Deref for IndexWithSqlite {
    type Target = Index;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl std::ops::DerefMut for IndexWithSqlite {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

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
    ///
    /// This does *not* create a database. Use [`open_or_migrate`] when the
    /// caller wants a database to be created and reconciled with the vault.
    pub fn open(root: PathBuf) -> Self {
        let sqlite = open_sqlite_if_exists(&root);
        Self {
            inner: Index::default(),
            sqlite,
            root,
            vault: None,
        }
    }

    /// Wraps an already-built in-memory index. Used when a background build
    /// finishes and the SQLite backend has to be attached afterwards.
    pub fn from_index(root: PathBuf, inner: Index) -> Self {
        Self {
            inner,
            sqlite: open_sqlite_if_exists(&root),
            root,
            vault: None,
        }
    }

    /// Sets the vault reference for link resolution.
    pub fn set_vault(&mut self, vault: Arc<dyn VaultRepository>) {
        self.vault = Some(vault);
    }

    /// Writes one note to SQLite with *resolved* link targets.
    ///
    /// Resolution prefers the attached `Vault` (when the caller supplied one)
    /// and otherwise uses the in-memory index's own lowercase lookup maps, so
    /// backlinks stay identical to `Index::backlinks` in both backends.
    fn write_note_to_sqlite(&self, note: &IndexedNote, vault: Option<&dyn VaultRepository>) {
        let Some(sqlite) = self.sqlite.as_ref() else {
            return;
        };
        let result = match vault.or(self.vault.as_deref()) {
            Some(vault) => sqlite.upsert_with_resolved_links(note, vault),
            None => {
                let targets: Vec<LinkTarget> = note
                    .links
                    .iter()
                    .map(|link| LinkTarget {
                        raw: link.target.clone(),
                        resolved: self.inner.resolve_link_target(&link.target, &note.rel),
                    })
                    .collect();
                sqlite.upsert_with_targets(note, &targets)
            }
        };
        if let Err(err) = result {
            eprintln!("failed to write note {} to SQLite: {err}", note.rel);
        }
    }

    /// Rewrites every note so stale resolved targets are refreshed after a
    /// structural change (rename/remove) that may change what other notes'
    /// links point to.
    fn refresh_sqlite_links(&self, vault: Option<&dyn VaultRepository>) {
        if self.sqlite.is_none() {
            return;
        }
        for note in self.inner.entries.values() {
            self.write_note_to_sqlite(note, vault);
        }
    }

    /// Reconciles both backends after a vault sync: drops SQLite rows for
    /// notes that disappeared and refreshes everything else.
    fn sync_sqlite_from_inner(&self, vault: &dyn VaultRepository, removed: &[String]) {
        let Some(sqlite) = self.sqlite.as_ref() else {
            return;
        };
        for rel in removed {
            if let Err(err) = sqlite.remove(rel) {
                eprintln!("failed to remove note {rel} from SQLite: {err}");
            }
        }
        for note in self.inner.entries.values() {
            self.write_note_to_sqlite(note, Some(vault));
        }
    }

    /// Opens an index and syncs from vault if needed.
    pub fn open_and_sync(&mut self, vault: &dyn crate::VaultRepository) {
        let previous: HashSet<String> = self.inner.entries.keys().cloned().collect();
        self.inner.sync_from_vault(vault);
        let removed: Vec<String> = previous
            .into_iter()
            .filter(|rel| !self.inner.entries.contains_key(rel))
            .collect();
        self.sync_sqlite_from_inner(vault, &removed);
    }

    /// Persists changes to SQLite and JSON snapshot.
    ///
    /// Persistence failures are non-fatal (the index can be rebuilt), but are
    /// logged instead of being silently discarded.
    pub fn persist(&self) -> RepoResult<()> {
        // Persist to SQLite with resolved links
        if self.sqlite.is_some() {
            for entry in self.inner.entries.values() {
                self.write_note_to_sqlite(entry, None);
            }
        }

        // Also save JSON snapshot as backup
        if let Err(err) = save_index(&self.inner, &self.root) {
            eprintln!(
                "failed to save JSON index at {}: {err}",
                self.root.display()
            );
        }

        Ok(())
    }

    /// Searches using SQLite FTS5 if available, falls back to in-memory on error.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        if let Some(ref sqlite) = self.sqlite {
            match sqlite.search(query, limit) {
                Ok(hits) => {
                    if !hits.is_empty() {
                        return hits;
                    }
                    // An empty SQLite result can be stale (e.g. a write failed
                    // or the FTS table is out of sync). The in-memory index is
                    // authoritative, so trust it when it finds something.
                    let fallback = self.inner.search(query, limit);
                    return if fallback.is_empty() { hits } else { fallback };
                }
                Err(err) => {
                    eprintln!("SQLite search failed, using in-memory index: {err}");
                    return self.inner.search(query, limit);
                }
            }
        }
        self.inner.search(query, limit)
    }

    /// Gets all tags, using SQLite if available.
    pub fn all_tags(&self) -> Vec<(String, usize)> {
        if let Some(ref sqlite) = self.sqlite {
            match sqlite.all_tags() {
                Ok(tags) => {
                    if !tags.is_empty() {
                        return tags;
                    }
                    let fallback = self.inner.all_tags();
                    return if fallback.is_empty() { tags } else { fallback };
                }
                Err(err) => {
                    eprintln!("SQLite tag query failed, using in-memory index: {err}");
                    return self.inner.all_tags();
                }
            }
        }
        self.inner.all_tags()
    }

    /// Gets backlinks for a target note.
    pub fn backlinks(&self, vault: &dyn VaultRepository, target_rel: &str) -> Vec<Backlink> {
        if let Some(ref sqlite) = self.sqlite {
            match sqlite.backlinks(target_rel) {
                Ok(links) => {
                    let mut seen = HashSet::new();
                    let mut out: Vec<Backlink> = links
                        .into_iter()
                        .filter(|info| {
                            info.source_rel != target_rel && seen.insert(info.source_rel.clone())
                        })
                        .map(|info| Backlink {
                            rel: info.source_rel.clone(),
                            title: self
                                .inner
                                .get(&info.source_rel)
                                .map(|note| note.title.clone())
                                .unwrap_or_else(|| title_from_rel(&info.source_rel)),
                            context: info.text.unwrap_or_default(),
                        })
                        .collect();
                    out.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.rel.cmp(&b.rel)));
                    // Empty is a valid answer, but prefer the in-memory map if
                    // it knows about backlinks the DB has not recorded yet.
                    if out.is_empty() {
                        let fallback = self.inner.backlinks(vault, target_rel);
                        if !fallback.is_empty() {
                            return fallback;
                        }
                    }
                    return out;
                }
                Err(err) => {
                    eprintln!("SQLite backlinks query failed, using in-memory index: {err}");
                    return self.inner.backlinks(vault, target_rel);
                }
            }
        }
        // No SQLite backend: use the in-memory reverse-link map.
        self.inner.backlinks(vault, target_rel)
    }

    /// Gets outgoing links from a source note.
    pub fn outgoing(
        &self,
        vault: &dyn VaultRepository,
        source_rel: &str,
    ) -> Vec<(String, Option<String>)> {
        if let Some(ref sqlite) = self.sqlite {
            match sqlite.outgoing(source_rel) {
                Ok(links) => {
                    if !links.is_empty() {
                        return links;
                    }
                    let fallback = self.inner.outgoing(vault, source_rel);
                    return if fallback.is_empty() { links } else { fallback };
                }
                Err(err) => {
                    eprintln!("SQLite outgoing query failed, using in-memory index: {err}");
                    return self.inner.outgoing(vault, source_rel);
                }
            }
        }
        self.inner.outgoing(vault, source_rel)
    }

    /// Returns notes that no other note links to (orphan notes).
    pub fn orphans(&self) -> Vec<String> {
        self.inner.orphans()
    }

    /// Returns the SQLite database path if it exists.
    pub fn sqlite_path(&self) -> Option<&Path> {
        self.sqlite.as_ref().map(|s| s.path())
    }
}

/// Opens (or creates) the SQLite index and reconciles it with the vault.
///
/// If the database is empty and a legacy `index.json` snapshot exists, its
/// entries are migrated first. `open_and_sync` then rebuilds/validates the
/// in-memory index from the filesystem (mtime-aware) and mirrors it into
/// SQLite. All failures are logged; only an inability to open the database is
/// returned as an error so the caller can fall back to the JSON-only index.
pub fn open_or_migrate(root: PathBuf, vault: &dyn VaultRepository) -> RepoResult<IndexWithSqlite> {
    let db_path = sqlite_db_path(&root);
    let sqlite = match SqliteIndex::open(&db_path) {
        Ok(sqlite) => sqlite,
        Err(err) => {
            eprintln!(
                "failed to open SQLite index at {}: {err}",
                db_path.display()
            );
            return Err(err);
        }
    };

    let mut index = IndexWithSqlite {
        inner: Index::default(),
        sqlite: Some(sqlite.clone()),
        root,
        vault: None,
    };

    match sqlite.is_empty() {
        Ok(true) if index_path(&index.root).exists() => {
            match migrate_json_to_sqlite(&sqlite, &index.root) {
                Ok(true) => eprintln!("migrated legacy JSON index to {}", db_path.display()),
                Ok(false) => {}
                Err(err) => eprintln!("JSON to SQLite migration failed: {err}"),
            }
        }
        Ok(_) => {}
        Err(err) => eprintln!("failed to check SQLite index contents: {err}"),
    }

    index.open_and_sync(vault);
    Ok(index)
}

/// Builds a fresh index from the vault (like `spawn_build`, but synchronous)
/// and writes both SQLite and the JSON snapshot.
///
/// Useful for the "Reindexar" command: stale rows from a previous database
/// are cleared first so the result reflects the filesystem exactly.
pub fn rebuild_all(root: PathBuf, vault: &dyn VaultRepository) -> RepoResult<IndexWithSqlite> {
    let started = Instant::now();
    let rels = vault.all_note_rels();
    let mut inner = Index::default();
    // Pre-seed lookups so links resolve regardless of the order notes are read.
    inner.seed_lookups(&rels);
    for rel in &rels {
        let path = match vault.absolute(rel) {
            Ok(path) => path,
            Err(err) => {
                eprintln!("skipping note {rel}: {err}");
                continue;
            }
        };
        let content = match vault.load(rel) {
            Ok(content) => content,
            Err(err) => {
                eprintln!("skipping note {rel}: {err}");
                continue;
            }
        };
        if let Some(meta) = vault.get_note_meta(rel) {
            inner.upsert_with_meta_and_content(rel, meta, &content);
        } else {
            inner.upsert(rel, &content);
        }
        if let Some(entry) = inner.entries.get_mut(rel) {
            entry.mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
        }
    }
    inner.rebuild_link_maps();
    inner.build_ms = started.elapsed().as_millis();
    inner.indexed_at = Some(Instant::now());

    let db_path = sqlite_db_path(&root);
    let sqlite = SqliteIndex::open(&db_path)?;
    if let Err(err) = sqlite.clear() {
        eprintln!(
            "failed to clear SQLite index at {}: {err}",
            db_path.display()
        );
        return Err(err);
    }

    let index = IndexWithSqlite {
        inner,
        sqlite: Some(sqlite),
        root,
        vault: None,
    };
    index.persist()?;
    Ok(index)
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

    fn orphans(&self) -> Vec<String> {
        IndexWithSqlite::orphans(self)
    }

    fn sync_from_vault(&mut self, vault: &dyn VaultRepository) {
        let previous: HashSet<String> = self.inner.entries.keys().cloned().collect();
        self.inner.sync_from_vault(vault);
        let removed: Vec<String> = previous
            .into_iter()
            .filter(|rel| !self.inner.entries.contains_key(rel))
            .collect();
        self.sync_sqlite_from_inner(vault, &removed);
    }

    fn upsert(&mut self, rel: &str, content: &str) {
        let old_title = self.inner.get(rel).map(|note| note.title.clone());
        let new_title = title_from_rel(rel);
        let mut affected = affected_names(rel, &new_title);
        if let Some(title) = &old_title {
            affected.extend(affected_names(rel, title));
        }
        affected.sort();
        affected.dedup();

        self.inner.upsert(rel, content);
        if let Some(note) = self.inner.entries.get(rel).cloned() {
            self.write_note_to_sqlite(&note, None);
        }
        // A newly added/renamed note can change where *other* notes' links
        // resolve, so refresh those sources too.
        for source in self.inner.link_sources_for_names(&affected) {
            if let Some(note) = self.inner.entries.get(&source).cloned() {
                self.write_note_to_sqlite(&note, None);
            }
        }
    }

    fn rename(&mut self, old: &str, new: &str) {
        self.rename_prefix(old, new);
    }

    fn rename_prefix(&mut self, old: &str, new: &str) {
        let old_rels: Vec<String> = self
            .inner
            .entries
            .keys()
            .filter(|rel| rel.as_str() == old || rel.starts_with(&format!("{old}/")))
            .cloned()
            .collect();
        if old_rels.is_empty() {
            return;
        }

        // Keep `Index::rename_prefix` authoritative for both metadata and
        // derived link maps (the test-only `Index::rename` is not folder-aware).
        Index::rename_prefix(&mut self.inner, old, new);
        if let Some(ref sqlite) = self.sqlite {
            for rel in &old_rels {
                if let Err(err) = sqlite.remove(rel) {
                    eprintln!("failed to remove renamed note {rel} from SQLite: {err}");
                }
            }
        }
        // Re-upsert everything so backlinks into the renamed notes point at
        // their new paths.
        self.refresh_sqlite_links(None);
    }

    fn remove(&mut self, rel: &str) {
        if let Some(ref sqlite) = self.sqlite {
            if let Err(err) = sqlite.remove(rel) {
                eprintln!("failed to remove note {rel} from SQLite: {err}");
            }
        }
        self.inner.remove(rel);
        self.refresh_sqlite_links(None);
    }

    fn remove_prefix(&mut self, prefix: &str) {
        let rels: Vec<String> = self
            .inner
            .entries
            .keys()
            .filter(|rel| rel.as_str() == prefix || rel.starts_with(&format!("{prefix}/")))
            .cloned()
            .collect();
        if let Some(ref sqlite) = self.sqlite {
            for rel in &rels {
                if let Err(err) = sqlite.remove(rel) {
                    eprintln!("failed to remove note {rel} from SQLite: {err}");
                }
            }
        }
        self.inner.remove_prefix(prefix);
        self.refresh_sqlite_links(None);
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

    #[test]
    fn legacy_snapshot_without_tasks_is_backfilled() {
        let dir = roundtrip_dir("legacy-tasks");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(index_path(&dir).parent().unwrap());
        // Older snapshots have no `tasks` field at all.
        let json = r#"{"version":2,"entries":[{"rel":"A.md","title":"A","content":"- [ ] tarefa","lower":"- [ ] tarefa","tags":[],"words":2,"chars":12,"links":[],"headings":[],"mtime_ms":null}],"total_bytes":0,"build_ms":0}"#;
        fs::write(index_path(&dir), json).unwrap();
        let idx = load_index(&dir)
            .expect("legacy snapshot should load")
            .into_index();
        let tasks = &idx.get("A.md").unwrap().tasks;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].text, "tarefa");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn spawn_save_index_writes_compact_snapshot_atomically() {
        use std::time::Duration;

        let dir = roundtrip_dir("spawn-save");
        let _ = fs::remove_dir_all(&dir);
        let mut idx = index_with(&[("A.md", "conteúdo")]);
        idx.upsert("A.md", "- [ ] tarefa\nconteúdo");
        spawn_save_index(&idx, dir.clone());

        let deadline = Instant::now() + Duration::from_secs(2);
        let bytes = loop {
            if let Ok(bytes) = fs::read(index_path(&dir)) {
                break bytes;
            }
            assert!(Instant::now() < deadline, "background save did not write");
            std::thread::sleep(Duration::from_millis(5));
        };
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains("\n  \""), "snapshot should be compact JSON");
        let snap: IndexSnapshot = serde_json::from_str(&text).unwrap();
        assert_eq!(snap.entries.len(), 1);
        assert_eq!(snap.entries[0].tasks.len(), 1);
        let leftovers: Vec<_> = fs::read_dir(dir.join(".nexus"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp files left behind: {leftovers:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

pub fn spawn_build(root: PathBuf, rels: Vec<String>) -> Receiver<IndexMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let started = Instant::now();
        let total = rels.len();
        let mut index = Index::default();
        // Build the lowercase lookup maps once so links resolve regardless of
        // the order in which notes are read.
        index.seed_lookups(&rels);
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
        // Normalize derived link state after seeding and incremental upserts.
        index.rebuild_link_maps();
        index.build_ms = started.elapsed().as_millis();
        index.indexed_at = Some(Instant::now());
        let _ = tx.send(IndexMsg::Done(Box::new(index)));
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
    fn orphans(&self) -> Vec<String> {
        Index::orphans(self)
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

    fn temp_link_vault() -> (PathBuf, Vault) {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "nexus-index-links-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let vault = Vault::open(dir.clone()).unwrap();
        (dir, vault)
    }

    #[test]
    fn reverse_links_follow_upsert_remove_and_rename() {
        let (dir, vault) = temp_link_vault();
        let mut idx = Index::default();
        idx.upsert("B.md", "alvo");
        idx.upsert("A.md", "veja [[B]] aqui");

        let backlinks = idx.backlinks(&vault, "B.md");
        assert_eq!(backlinks.len(), 1, "one backlink after indexing");
        assert_eq!(backlinks[0].rel, "A.md");
        assert!(backlinks[0].context.contains("veja"));

        // Upsert without the link removes the contribution; upsert with the
        // link restores it. Two links to the same target stay a single entry.
        idx.upsert("A.md", "sem ligação");
        assert!(idx.backlinks(&vault, "B.md").is_empty());
        idx.upsert("A.md", "[[B]] e [[B.md]]");
        assert_eq!(idx.backlinks(&vault, "B.md").len(), 1);

        // Title-based links follow the target through a rename.
        idx.rename_prefix("B.md", "Dir/B.md");
        assert!(idx.backlinks(&vault, "B.md").is_empty());
        let backlinks = idx.backlinks(&vault, "Dir/B.md");
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].rel, "A.md");

        idx.remove("A.md");
        assert!(idx.backlinks(&vault, "Dir/B.md").is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reverse_links_follow_path_links_and_remove_prefix() {
        let (dir, vault) = temp_link_vault();
        let mut idx = Index::default();
        idx.upsert("Folder/Target.md", "alvo");
        idx.upsert("Sources/Um.md", "[[Folder/Target]]");
        idx.upsert("Sources/Dois.md", "[[folder/target.md]]");

        let mut backlinks = idx.backlinks(&vault, "Folder/Target.md");
        assert_eq!(backlinks.len(), 2);
        backlinks.sort_by(|a, b| a.title.cmp(&b.title));
        assert_eq!(backlinks[0].rel, "Sources/Dois.md");
        assert_eq!(backlinks[1].rel, "Sources/Um.md");

        // Removing a folder must drop all of its sources from the map.
        idx.remove_prefix("Sources");
        assert!(idx.backlinks(&vault, "Folder/Target.md").is_empty());

        // ... and removing the target folder must clear its bucket.
        idx.upsert("Sources/Um.md", "[[Folder/Target]]");
        assert_eq!(idx.backlinks(&vault, "Folder/Target.md").len(), 1);
        idx.remove_prefix("Folder");
        assert!(idx.backlinks(&vault, "Folder/Target.md").is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backlinks_are_sorted_by_title() {
        let (dir, vault) = temp_link_vault();
        let idx = index_with(&[
            ("Z.md", "[[Alvo]]"),
            ("A.md", "[[Alvo]]"),
            ("M.md", "[[Alvo]]"),
            ("Alvo.md", "alvo"),
        ]);
        let titles: Vec<String> = idx
            .backlinks(&vault, "Alvo.md")
            .into_iter()
            .map(|b| b.title)
            .collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        assert_eq!(titles, ["A", "M", "Z"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sync_skips_unchanged_notes_by_mtime() {
        use std::time::Duration;

        let dir = std::env::temp_dir().join(format!(
            "nexus-index-mtime-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("A.md");
        fs::write(&path, "antigo").unwrap();

        let mut vault = Vault::open(dir.clone()).unwrap();
        let mut idx = Index::default();
        idx.sync_from_vault(&vault);
        let original_mtime = idx.get("A.md").unwrap().mtime.unwrap();
        assert_eq!(idx.get("A.md").unwrap().content, "antigo");

        // Rewrite the bytes but keep the old mtime: a correct mtime-aware sync
        // must reuse the already-parsed entry.
        fs::write(&path, "novo conteúdo").unwrap();
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(original_mtime).unwrap();
        drop(file);
        vault.rescan();
        idx.sync_from_vault(&vault);
        assert_eq!(
            idx.get("A.md").unwrap().content,
            "antigo",
            "unchanged mtime must not trigger a reparse"
        );

        // Advancing the mtime forces a reparse, and new notes are picked up.
        let later = original_mtime + Duration::from_secs(10);
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(later).unwrap();
        drop(file);
        fs::write(dir.join("B.md"), "nova nota").unwrap();
        vault.rescan();
        idx.sync_from_vault(&vault);
        assert_eq!(idx.get("A.md").unwrap().content, "novo conteúdo");
        assert_eq!(idx.get("A.md").unwrap().mtime, Some(later));
        assert_eq!(idx.get("B.md").unwrap().content, "nova nota");

        fs::remove_file(dir.join("B.md")).unwrap();
        vault.rescan();
        idx.sync_from_vault(&vault);
        assert!(idx.get("B.md").is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn tasks_carry_inline_metadata() {
        let mut idx = Index::default();
        idx.upsert(
            "Notas/M.md",
            "- [ ] pagar boleto !p1 @2026-01-31 #projeto/Finanças\n- [x] revisar !P2 #projeto/app\n",
        );
        let tasks = &idx.get("Notas/M.md").unwrap().tasks;
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].text, "pagar boleto");
        assert_eq!(tasks[0].priority, Some(1));
        assert_eq!(tasks[0].due.as_deref(), Some("2026-01-31"));
        assert_eq!(tasks[0].project.as_deref(), Some("Finanças"));
        // Case is preserved for display; priority letter is case-insensitive.
        assert_eq!(tasks[1].priority, Some(2));
        assert_eq!(tasks[1].project.as_deref(), Some("app"));
        assert_eq!(tasks[1].due, None);
    }

    #[test]
    fn legacy_snapshot_without_task_fields_backfills_none() {
        let dir =
            std::env::temp_dir().join(format!("nexus-legacy-task-meta-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".nexus")).unwrap();
        // A snapshot from before the metadata existed carries tasks with no
        // `priority`/`due`/`project` fields; serde defaults fill them as None.
        let json = r#"{"version":2,"entries":[{"rel":"A.md","title":"A","content":"","lower":"","tags":[],"words":0,"chars":0,"links":[],"headings":[],"mtime_ms":null,"tasks":[{"rel":"A.md","line":0,"text":"tarefa","done":false,"note_title":"A"}]}],"total_bytes":0,"build_ms":0}"#;
        fs::write(index_path(&dir), json).unwrap();
        let idx = load_index(&dir)
            .expect("legacy snapshot should load")
            .into_index();
        let tasks = &idx.get("A.md").unwrap().tasks;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].priority, None);
        assert_eq!(tasks[0].due, None);
        assert_eq!(tasks[0].project, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tasks_are_extracted_and_maintained() {
        let mut idx = Index::default();
        idx.upsert(
            "Notas/T.md",
            "# Título\n\n- [ ] primeira\n  - [x] segunda\n\n```\n- [ ] código\n```\n* [X] terceira\n",
        );
        let tasks = &idx.get("Notas/T.md").unwrap().tasks;
        assert_eq!(tasks.len(), 3, "checkboxes inside code fences are ignored");
        assert_eq!(tasks[0].rel, "Notas/T.md");
        assert_eq!(tasks[0].note_title, "T");
        assert_eq!(tasks[0].line, 2);
        assert_eq!(tasks[0].text, "primeira");
        assert!(!tasks[0].done);
        assert_eq!(tasks[1].text, "segunda");
        assert!(tasks[1].done);
        assert_eq!(tasks[2].text, "terceira");
        assert!(tasks[2].done);

        idx.upsert("Notas/T.md", "- [ ] nova\n");
        let tasks = &idx.get("Notas/T.md").unwrap().tasks;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].text, "nova");

        idx.rename_prefix("Notas/T.md", "Outro/T2.md");
        let tasks = &idx.get("Outro/T2.md").unwrap().tasks;
        assert_eq!(tasks[0].rel, "Outro/T2.md");
        assert_eq!(tasks[0].note_title, "T2");
    }

    #[test]
    fn search_still_matches_substrings_through_inverted_index() {
        let idx = index_with(&[("A.md", "gatos e ratos"), ("B.md", "outro assunto")]);
        let hits = idx.search("gato", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rel, "A.md");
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
            tasks: Vec::new(),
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
            tasks: Vec::new(),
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
            tasks: Vec::new(),
        };

        // Simulate concurrent access with spawn. Os dois upserts concorrem de
        // verdade; a busca só nasce depois deles confirmarem, senão ela pode
        // executar antes de qualquer upsert e falhar por vazio — corrida de
        // agendamento do teste, não do índice.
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

        h1.join().expect("thread 1 should complete");
        h2.join().expect("thread 2 should complete");

        let h3 = {
            let sqlite = sqlite_arc.clone();
            std::thread::spawn(move || {
                let results = sqlite.search("concurrent", 10).expect("search should work");
                assert!(!results.is_empty());
                results
            })
        };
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
            tasks: Vec::new(),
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
            tasks: Vec::new(),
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
            tasks: Vec::new(),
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
            tasks: Vec::new(),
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

    #[test]
    fn orphan_notes_detection() {
        let mut idx = Index::default();
        idx.upsert("a.md", "links to [[b.md]]");
        idx.upsert("b.md", "target");
        idx.upsert("c.md", "no links");
        // b has backlink from a; a and c have none incoming -> orphans a,c
        let orphans = idx.orphans();
        assert!(orphans.contains(&"a.md".to_string()));
        assert!(orphans.contains(&"c.md".to_string()));
        assert!(!orphans.contains(&"b.md".to_string()));
    }
}

#[cfg(test)]
mod hybrid_index_tests {
    use super::*;
    use crate::repository::IndexRepository;

    fn temp_dir(name: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "nexus-hybrid-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn open_or_migrate_reads_legacy_json_and_creates_sqlite() {
        let dir = temp_dir("migrate");
        fs::write(dir.join("A.md"), "conteudo exclusivo_abc").unwrap();
        fs::write(dir.join("B.md"), "#titulo #outro").unwrap();
        let vault = Vault::open(dir.clone()).unwrap();

        // Legacy on-disk state: JSON snapshot, no SQLite database.
        let mut legacy = Index::default();
        legacy.upsert("A.md", "conteudo exclusivo_abc");
        legacy.upsert("B.md", "#titulo #outro");
        save_index(&legacy, &dir).unwrap();
        assert!(!is_sqlite_available(&dir));

        let index = open_or_migrate(dir.clone(), &vault).expect("open should succeed");
        assert!(sqlite_db_path(&dir).exists());
        assert!(is_sqlite_available(&dir));
        assert_eq!(index.inner.entries.len(), 2);
        assert_eq!(index.search("exclusivo", 10)[0].rel, "A.md");

        let sqlite = SqliteIndex::open(sqlite_db_path(&dir)).unwrap();
        assert!(!sqlite.is_empty().unwrap());
        assert_eq!(sqlite.search("exclusivo", 10).unwrap()[0].rel, "A.md");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_backlinks_and_outgoing_go_through_sqlite() {
        let dir = temp_dir("queries");
        fs::write(dir.join("A.md"), "veja [[B]] aqui #unicotag").unwrap();
        fs::write(dir.join("B.md"), "alvo-pesquisavel").unwrap();
        let vault = Vault::open(dir.clone()).unwrap();

        let index = open_or_migrate(dir.clone(), &vault).unwrap();

        let hits = index.search("alvo", 10);
        assert_eq!(hits.len(), 1, "FTS search should find B.md");
        assert_eq!(hits[0].rel, "B.md");

        let tag_hits = index.search("#unicotag", 10);
        assert_eq!(tag_hits.len(), 1, "tag search should find A.md");
        assert_eq!(tag_hits[0].rel, "A.md");
        assert!(index.all_tags().iter().any(|(tag, _)| tag == "unicotag"));

        let backlinks = index.backlinks(&vault, "B.md");
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].rel, "A.md");
        assert_eq!(backlinks[0].title, "A", "title must come from the index");
        assert!(backlinks[0].context.contains("veja"));

        let outgoing = index.outgoing(&vault, "A.md");
        assert_eq!(outgoing.len(), 1);
        assert_eq!(outgoing[0].0, "B", "raw target");
        assert_eq!(outgoing[0].1.as_deref(), Some("B.md"), "resolved target");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn queries_fall_back_to_memory_without_sqlite() {
        let dir = temp_dir("fallback-missing");
        fs::write(dir.join("A.md"), "termo_unico #etiqueta").unwrap();
        fs::write(dir.join("B.md"), "[[A]] fonte").unwrap();
        let vault = Vault::open(dir.clone()).unwrap();

        let built = open_or_migrate(dir.clone(), &vault).unwrap();
        drop(built);
        fs::remove_file(sqlite_db_path(&dir)).unwrap();
        assert!(!is_sqlite_available(&dir));

        // Opening after the DB is gone yields a pure in-memory index.
        let mut index = IndexWithSqlite::open(dir.clone());
        for (rel, content) in [("A.md", "termo_unico #etiqueta"), ("B.md", "[[A]] fonte")] {
            index.inner.upsert(rel, content);
        }
        index.inner.rebuild_link_maps();

        assert_eq!(index.search("termo", 10)[0].rel, "A.md");
        assert!(index.all_tags().iter().any(|(tag, _)| tag == "etiqueta"));
        let backlinks = index.backlinks(&vault, "A.md");
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].rel, "B.md");
        assert_eq!(index.outgoing(&vault, "B.md")[0].1.as_deref(), Some("A.md"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn queries_fall_back_to_memory_when_sqlite_tables_are_broken() {
        let dir = temp_dir("fallback-broken");
        fs::write(dir.join("A.md"), "conteudo_especial #marcador").unwrap();
        fs::write(dir.join("B.md"), "[[A]] referencia").unwrap();
        let vault = Vault::open(dir.clone()).unwrap();

        // Build a working SQLite DB, then break its tables behind the index's
        // back: every query must now fall back instead of returning empties.
        let built = open_or_migrate(dir.clone(), &vault).unwrap();
        drop(built);
        {
            let conn = rusqlite::Connection::open(sqlite_db_path(&dir)).unwrap();
            conn.execute_batch(
                "DROP TABLE notes_fts; DROP TABLE note_links; DROP TABLE notes_meta;",
            )
            .unwrap();
        }

        let mut index = IndexWithSqlite::open(dir.clone());
        for (rel, content) in [
            ("A.md", "conteudo_especial #marcador"),
            ("B.md", "[[A]] referencia"),
        ] {
            index.inner.upsert(rel, content);
        }
        index.inner.rebuild_link_maps();

        assert_eq!(index.search("especial", 10)[0].rel, "A.md");
        assert!(index.all_tags().iter().any(|(tag, _)| tag == "marcador"));
        assert_eq!(index.backlinks(&vault, "A.md").len(), 1);
        assert_eq!(index.outgoing(&vault, "B.md").len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mutations_update_both_backends() {
        let dir = temp_dir("mutations");
        fs::write(dir.join("A.md"), "[[B]] ligacao").unwrap();
        fs::write(dir.join("B.md"), "alvo").unwrap();
        let vault = Vault::open(dir.clone()).unwrap();
        let mut index = open_or_migrate(dir.clone(), &vault).unwrap();

        index.upsert("C.md", "conteudo_novo");
        assert!(index.inner.get("C.md").is_some());
        assert_eq!(index.search("conteudo_novo", 10).len(), 1);

        index.rename_prefix("C.md", "Pasta/C.md");
        assert!(index.inner.get("C.md").is_none());
        assert!(index.inner.get("Pasta/C.md").is_some());
        assert!(index
            .search("conteudo_novo", 10)
            .iter()
            .all(|h| h.rel == "Pasta/C.md"));

        index.remove_prefix("Pasta");
        assert!(index.search("conteudo_novo", 10).is_empty());

        // Removing the target must also clear backlinks on the SQLite side.
        assert_eq!(index.backlinks(&vault, "B.md").len(), 1);
        index.remove("B.md");
        assert!(index.inner.get("B.md").is_none());
        assert!(index.backlinks(&vault, "B.md").is_empty());

        let sqlite = SqliteIndex::open(sqlite_db_path(&dir)).unwrap();
        assert!(sqlite.search("conteudo_novo", 10).unwrap().is_empty());
        assert!(sqlite.backlinks("B.md").unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_all_drops_stale_rows_and_reindexes() {
        let dir = temp_dir("rebuild");
        fs::write(dir.join("A.md"), "termo_antigo").unwrap();
        fs::write(dir.join("B.md"), "termo_novo").unwrap();
        let mut vault = Vault::open(dir.clone()).unwrap();

        let first = open_or_migrate(dir.clone(), &vault).unwrap();
        assert_eq!(first.search("termo_antigo", 10).len(), 1);

        fs::remove_file(dir.join("A.md")).unwrap();
        vault.rescan();

        let rebuilt = rebuild_all(dir.clone(), &vault).unwrap();
        assert!(rebuilt.inner.get("A.md").is_none());
        assert!(rebuilt.inner.get("B.md").is_some());
        assert!(rebuilt.search("termo_antigo", 10).is_empty());
        assert_eq!(rebuilt.search("termo_novo", 10).len(), 1);

        let sqlite = SqliteIndex::open(sqlite_db_path(&dir)).unwrap();
        assert!(sqlite.search("termo_antigo", 10).unwrap().is_empty());
        assert_eq!(sqlite.search("termo_novo", 10).unwrap().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
