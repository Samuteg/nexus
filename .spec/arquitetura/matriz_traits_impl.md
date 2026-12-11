# Matriz de Traits e Implementações — Nexus Storage

## 1. VaultRepository + VaultFactory → Vault

### Trait: `VaultRepository` (repository.rs:60-84)

**Bounds:** `Send + Sync`

| Method | Return Type | Notes |
|--------|------------|-------|
| `root(&self) -> &Path` | `&Path` | Read-only access to vault root path |
| `name(&self) -> &str` | `&str` | Vault name |
| `tree(&self) -> &[TreeNode]` | `&[TreeNode]` | Tree of notes/folders |
| `notes(&self) -> &BTreeMap<String, NoteMeta>` | `&BTreeMap<String, NoteMeta>` | All note metadata |
| `errors(&self) -> &[String]` | `&[String]` | Error strings |
| `rescan(&mut self)` | `()` | Rescan filesystem |
| `rel_of(&self, path: &Path) -> Option<String>` | `Option<String>` | Relative path from root |
| `load(&self, rel: &str) -> RepoResult<String>` | `RepoResult<String>` | Load note content by relative path |
| `save(&self, rel: &str, content: &str) -> RepoResult<()>` | `RepoResult<()>` | Save note content |
| `save_quick(&self, rel: &str, content: &str) -> RepoResult<()>` | `RepoResult<()>` | Save without fsync |
| `create_note(&mut self, dir_rel: &str, name: &str) -> RepoResult<String>` | `RepoResult<String>` | Create new note, returns relative path |
| `create_folder(&mut self, dir_rel: &str, name: &str) -> RepoResult<String>` | `RepoResult<String>` | Create new folder, returns relative path |
| `rename(&mut self, from: &str, to: &str) -> RepoResult<String>` | `RepoResult<String>` | Rename note/folder |
| `trash(&mut self, rel: &str) -> RepoResult<String>` | `RepoResult<String>` | Move to trash |
| `resolve_link(&self, target: &str, from_rel: &str) -> Option<String>` | `Option<String>` | Resolve wiki link |
| `absolute(&self, rel: &str) -> RepoResult<PathBuf>` | `RepoResult<PathBuf>` | Absolute path from relative |
| `all_note_rels(&self) -> Vec<String>` | `Vec<String>` | All note relative paths |
| `get_note_meta(&self, rel: &str) -> Option<&NoteMeta>` | `Option<&NoteMeta>` | Get note metadata |

### Factory: `VaultFactory` (repository.rs:86-95)

```rust
pub struct VaultFactory;

impl VaultFactory {
    pub fn open(root: std::path::PathBuf) -> RepoResult<Box<dyn VaultRepository>> {
        crate::vault::Vault::open(root)
            .map(|v| Box::new(v) as Box<dyn VaultRepository>)
            .map_err(RepositoryError::Vault)
    }
}
```

### Implementation: `Vault for VaultRepository` (vault.rs:559-617)

**Bounds:** `Vault` is `Send + Sync` (verified by trait tests at vault.rs:756-773)

All 18 trait methods implemented with `RepoResult` error wrapping:

- `root` → `&self.root`
- `name` → `&self.name`
- `tree` → `&self.tree`
- `notes` → `&self.notes`
- `errors` → `&self.errors`
- `rescan` → `Vault::rescan(self)`
- `rel_of` → `Vault::rel_of(self, path)`
- `load` → `Vault::load(self, rel).map_err(|e| RepositoryError::Vault(e))`
- `save` → `Vault::save(self, rel, content).map_err(|e| RepositoryError::Vault(e))`
- `save_quick` → `Vault::save_quick(self, rel, content).map_err(|e| RepositoryError::Vault(e))`
- `create_note` → `Vault::create_note(self, dir_rel, name).map_err(|e| RepositoryError::Vault(e))`
- `create_folder` → `Vault::create_folder(self, dir_rel, name).map_err(|e| RepositoryError::Vault(e))`
- `rename` → `Vault::rename(self, from, to).map_err(|e| RepositoryError::Vault(e))`
- `trash` → `Vault::trash(self, rel).map_err(|e| RepositoryError::Vault(e))`
- `resolve_link` → `Vault::resolve_link(self, target, from_rel)`
- `absolute` → `Vault::absolute(self, rel).map_err(|e| RepositoryError::Vault(e))`
- `all_note_rels` → `Vault::all_note_rels(self)`
- `get_note_meta` → `Vault::get_note_meta(self, rel)`

---

## 2. IndexRepository + IndexFactory → Index

### Trait: `IndexRepository` (repository.rs:101-118)

**Bounds:** `Send` (but `!Sync` — uses `RefCell/Cell` internally)

| Method | Return Type | Notes |
|--------|------------|-------|
| `upsert(&mut self, rel: &str, content: &str)` | `()` | Insert/update indexed note |
| `sync_from_vault(&mut self, vault: &dyn VaultRepository)` | `()` | Sync index from vault |
| `remove(&mut self, rel: &str)` | `()` | Remove note from index |
| `remove_prefix(&mut self, prefix: &str)` | `()` | Remove entries with prefix |
| `rename_prefix(&mut self, from: &str, to: &str)` | `()` | Rename prefix for entries |
| `rename(&mut self, old: &str, new: &str)` | `()` | Rename entry |
| `get(&self, rel: &str) -> Option<&IndexedNote>` | `Option<&IndexedNote>` | Get indexed note |
| `mark_dirty(&mut self)` | `()` | Mark inverted index stale |
| `rebuild_inverted(&self)` | `()` | Rebuild inverted index |
| `inverted(&self, word: &str) -> Vec<(String, usize)>` | `Vec<(String, usize)>` | Lookup term in inverted index |
| `search(&self, query: &str, limit: usize) -> Vec<SearchHit>` | `Vec<SearchHit>` | Search notes |
| `all_tags(&self) -> Vec<(String, usize)>` | `Vec<(String, usize)>` | All tags with counts |
| `backlinks(&self, vault: &dyn VaultRepository, rel: &str) -> Vec<Backlink>` | `Vec<Backlink>` | Backlinks to a note |
| `outgoing(&self, vault: &dyn VaultRepository, rel: &str) -> Vec<(String, Option<String>)` | `Vec<(String, Option<String>)` | Outgoing links from a note |
| `save_index(&self, path: &Path) -> RepoResult<()>` | `RepoResult<()>` | Persist index to disk |
| `snapshot(&self) -> RepoResult<IndexSnapshot>` | `RepoResult<IndexSnapshot>` | Snapshop index state |

### Factory: `IndexFactory` (repository.rs:120-147)

```rust
pub struct IndexFactory;

impl IndexFactory {
    /// Load persisted index from disk. Returns None if missing/corrupt/version mismatch.
    pub fn load_index(root: &Path) -> Option<Box<dyn IndexRepository>> {
        crate::index::load_index(root)
            .map(|snap| Box::new(snap.into_index()) as Box<dyn IndexRepository>)
    }

    /// Load index from snapshot. Returns error if reconstruction fails.
    pub fn load_from_snapshot(snap: IndexSnapshot) -> RepoResult<Box<dyn IndexRepository>> {
        Ok(Box::new(snap.into_index()))
    }

    /// Create a new empty index.
    pub fn new_empty() -> Box<dyn IndexRepository> {
        Box::new(crate::index::Index::default())
    }

    /// Spawn background index build. Returns receiver for progress/done messages.
    pub fn spawn_build(
        root: std::path::PathBuf,
        rels: Vec<String>,
    ) -> std::sync::mpsc::Receiver<IndexMsg> {
        crate::index::spawn_build(root, rels)
    }
}
```

### Implementation: `Index for IndexRepository` (index.rs:637-691)

**Bounds:** `Box<dyn IndexRepository>` is `Send` but not `Sync` (index.rs:862-873 trait tests)

All 16 trait methods implemented:

- `get` → `Index::get(self, rel)`
- `search` → `Index::search(self, query, limit)`
- `all_tags` → `Index::all_tags(self)`
- `backlinks` → `Index::backlinks(self, vault, target_rel)`
- `outgoing` → `Index::outgoing(self, vault, rel)`
- `sync_from_vault` → `Index::sync_from_vault(self, vault)`
- `upsert` → `Index::upsert(self, rel, content)`
- `rename` → `Index::rename_prefix(self, old, new)` (delegates to rename_prefix)
- `rename_prefix` → `Index::rename_prefix(self, old, new)`
- `remove` → `Index::remove(self, rel)`
- `remove_prefix` → `Index::remove_prefix(self, prefix)`
- `snapshot` → `Ok(IndexSnapshot::from_index(self))`
- `mark_dirty` → `Index::mark_dirty(self)`
- `rebuild_inverted` → `Index::rebuild_inverted(self)`
- `inverted` → `Index::inverted(self, word)`
- `save_index` → `crate::index::save_index(self, path).map_err(RepositoryError::Io)`

---

## 3. SaveQueueRepository + SaveQueueFactory → SaveWorker

### Trait: `SaveQueueRepository` (repository.rs:153-158)

**Bounds:** `Send` (but `!Sync` — contains `mpsc::Receiver`)

| Method | Return Type | Notes |
|--------|------------|-------|
| `submit(&self, job: SaveJob)` | `()` | Submit save job |
| `cancel(&self, root: &Path, rel: &str)` | `()` | Cancel queued write |
| `drain(&self) -> Vec<SaveOutcome>` | `Vec<SaveOutcome>` | Drain outcomes without blocking |
| `shutdown_box(self: Box<Self>) -> Vec<SaveOutcome>` | `Vec<SaveOutcome>` | Close queue, wait for worker, return outcomes |

### Factory: `SaveQueueFactory` (repository.rs:160-167)

```rust
pub struct SaveQueueFactory;

impl SaveQueueFactory {
    pub fn spawn() -> Box<dyn SaveQueueRepository> {
        Box::new(crate::save_queue::SaveWorker::spawn())
    }
}
```

### Implementation: `SaveWorker for SaveQueueRepository` (save_queue.rs:118-134)

| Method | Implementation | Notes |
|--------|---------------|-------|
| `submit` | `SaveWorker::submit(self, job)` | Sends job via `tx` channel |
| `cancel` | `SaveWorker::cancel(self, root, rel)` | Inserts path into cancelled set |
| `drain` | `SaveWorker::drain(self)` | `self.rx.try_iter().collect()` |
| `shutdown_box` | `(*self).shutdown()` | Calls `SaveWorker::shutdown(mut self)` |

Also implemented: `SaveQueueRepository for Box<dyn SaveQueueRepository>` (save_queue.rs:136-149) — delegates via double deref `**self`.

### SaveJob (save_queue.rs:19-25)
- `root: PathBuf`
- `rel: String`
- `text: String`
- `sync: bool`

### SaveOutcome (save_queue.rs:28-33)
- `rel: String`
- `text: String`
- `result: RepoResult<Option<SystemTime>>`

---

## 4. SettingsRepository + SettingsFactory → Settings

### Trait: `SettingsRepository` (repository.rs:173-197)

**Bounds:** `Send + Sync`

| Method | Return Type | Notes |
|--------|------------|-------|
| `save(&self)` | `()` | Save settings to disk |
| `touch_recent(&mut self, root: &Path)` | `()` | Add root to recent vaults |
| `forget_recent(&mut self, root: &Path)` | `()` | Remove root from recent vaults |
| `workspace(&self, root: &Path) -> WorkspaceState` | `WorkspaceState` | Get workspace state for root |
| `theme(&self) -> ThemeMode` | `ThemeMode` | Current theme mode |
| `accent(&self) -> usize` | `usize` | Accent index |
| `font_size(&self) -> f32` | `f32` | Font size |
| `reading_size(&self) -> f32` | `f32` | Reading size |
| `autosave_ms(&self) -> u64` | `u64` | Autosave interval in ms |
| `last_vault(&self) -> Option<&str>` | `Option<&str>` | Last vault path |
| `recent_vaults(&self) -> &[String]` | `&[String]` | Recent vaults list |
| `onboarding_seen(&self) -> bool` | `bool` | Onboarding viewed |
| `set_theme(&mut self, theme: ThemeMode)` | `()` | Set theme mode |
| `set_accent(&mut self, accent: usize)` | `()` | Set accent index |
| `set_font_size(&mut self, size: f32)` | `()` | Set font size |
| `set_reading_size(&mut self, size: f32)` | `()` | Set reading size |
| `set_autosave_ms(&mut self, ms: u64)` | `()` | Set autosave interval |
| `set_last_vault(&mut self, vault: Option<String>)` | `()` | Set last vault |
| `set_onboarding_seen(&mut self, seen: bool)` | `()` | Set onboarding seen flag |

### Factory: `SettingsFactory` (repository.rs:199-206)

```rust
pub struct SettingsFactory;

impl SettingsFactory {
    pub fn load() -> Box<dyn SettingsRepository> {
        Box::new(crate::settings::Settings::load())
    }
}
```

### Implementation: `Settings for SettingsRepository` (settings.rs:160-218)

**Bounds:** `Settings` is `Send + Sync` (verified by trait test at settings.rs:285-288)

All 20 trait methods implemented:

- `save` → `Settings::save(self)` — writes to `settings.json`
- `touch_recent` → `Settings::touch_recent(self, root)` — adds root to recent list
- `forget_recent` → `Settings::forget_recent(self, root)` — removes root from recent
- `workspace` → `Settings::workspace(self, root)` — returns `WorkspaceState` or default
- `theme` → `self.theme`
- `accent` → `self.accent`
- `font_size` → `self.font_size`
- `reading_size` → `self.reading_size`
- `autosave_ms` → `self.autosave_ms`
- `last_vault` → `self.last_vault.as_deref()`
- `recent_vaults` → `&self.recent_vaults`
- `onboarding_seen` → `self.onboarding_seen`
- `set_theme` → `self.theme = theme`
- `set_accent` → `self.accent = accent`
- `set_font_size` → `self.font_size = size`
- `set_reading_size` → `self.reading_size = size`
- `set_autosave_ms` → `self.autosave_ms = ms`
- `set_last_vault` → `self.last_vault = vault`
- `set_onboarding_seen` → `self.onboarding_seen = seen`

Also implemented: `SettingsRepository for Box<dyn SettingsRepository>` (settings.rs:220-278) — delegates via double deref `**self`.

---

## Summary of Correspondence Table

| Trait → Impl | Methods | Error handling | Key differences |
|-------------|---------|----------------|-----------------|
| `VaultRepository → Vault` | 18 methods | `RepoResult` wrapping `Vault` errors (`RepositoryError::Vault`) | `Send + Sync`; all I/O errors mapped to `RepositoryError::Vault` |
| `IndexRepository → Index` | 16 methods | `RepoResult`; `save_index` maps `io::Error` → `RepositoryError::Io` | `Send` only (not `Sync`); uses `RefCell/Cell` internally |
| `SaveQueueRepository → SaveWorker` | 4 methods | `Vec<SaveOutcome>` with `RepoResult<Option<SystemTime>>` inside | `Send` only (not `Sync`); `drain` is non-blocking (`try_iter`); `shutdown_box` consumes `Box` |
| `SettingsRepository → Settings` | 20 methods | `()` for most; no `RepoResult` (failures non-fatal, logged/ignored) | `Send + Sync`; `save` writes to disk but doesn't return error |

---

## Error Type Hierarchy

**`RepositoryError`** (repository.rs:17-45):
- `Vault(String)` — vault I/O errors
- `Index(String)` — index errors
- `SaveQueue(String)` — save queue errors  
- `Settings(String)` — settings errors
- `Io(std::io::Error)` — raw I/O errors

**`RepoResult<T>`** (repository.rs:54): `std::result::Result<T, RepositoryError>`

Used by: `VaultRepository.load/save/save_quick/create_note/create_folder/rename/trash/absolute`
Used by: `IndexRepository.save_index/snapshot`
Used by: `SaveQueueRepository` outcomes contain `RepoResult<Option<SystemTime>>`
Not used by: `SettingsRepository` (errors are non-fatal)
