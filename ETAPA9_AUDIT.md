# ETAPA 9: Editor Interaction & Document Editing — Audit & Gap Analysis

**Status:** Implementation Phase 1 Complete - EditSession Extraction (Refactor Only)

---

## 1. Current Architecture Overview

### 1.1 Layer Separation (Post-ETAPA 8)

```
┌─────────────────────────────────────────────────────────────────────┐
│                        nexus-ui (Application Shell)                │
│  ┌─────────────────────────────────────────────────────────────┐   │
│  │ NexusApp: Tab management, save orchestration, UI commands   │   │
│  │ - Tab { session: EditSession, disk_mtime,                  │   │
│  │       mode (Edit/Read), error, announce_save,             │   │
│  │       counts, counts_text }                               │   │
│  │ - SaveState enum: Saved / Dirty / Saving / Error(String)    │   │
│  │ - Background SaveWorker (mpsc channel, coalesced writes)  │   │
│  │ - ReaderCache (memoized Markdown → MdBlock parsing)       │   │
│  └─────────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────────┘
                               │
                               ▼ (Use Cases)
┌─────────────────────────────────────────────────────────────────────┐
│              nexus-ui/src/application/use_cases/                   │
│  ┌─────────────────────────────────────────────────────────────┐   │
│  │ SaveNote — Three-phase save pattern:                        │   │
│  │   1. submit()    — non-blocking job to SaveWorker           │   │
│  │   2. drain()     — collect completed outcomes               │   │
│  │   3. apply()     — update Index + Vault state on success    │   │
│  └─────────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────────┘
                               │
                               ▼ (Domain / Core)
┌─────────────────────────────────────────────────────────────────────┐
│                      nexus-core (Markdown Engine)                  │
│  - parse_blocks() → Vec<(usize, MdBlock)>  (line-indexed)         │
│  - parse_inline() → Vec<InlineSpan>                                 │
│  - word_count(), char_count()                                       │
│  - toggle_task() → Option<(Range<usize>, String)>                  │
│  - Frontmatter + Wiki-link + Heading extraction                     │
└─────────────────────────────────────────────────────────────────────┘
                               │
                               ▼ (Persistence)
┌─────────────────────────────────────────────────────────────────────┐
│                      nexus-storage (Vault + Index)                 │
│  - Vault: tree scan, atomic write via temp+rename, mtime tracking  │
│  - Index: BTreeMap<rel, IndexedNote>, inverted index, SQLite/FTS5 │
│  - SaveQueue: SaveWorker coalesces jobs per note, reports mtime   │
└─────────────────────────────────────────────────────────────────────┘
```

### 1.2 Key Data Flows (Post-Migration)

| Flow | Path | Notes |
|------|------|-------|
| **Edit → Dirty** | `editor_view()` → `mark_changed()` → `session.last_change` + `SaveState::Dirty` | Triggers autosave timer |
| **Autosave** | `tick()` → `save_tab()` → `SaveWorker.submit()` → `session.pending_save` set | Coalesced by SaveWorker |
| **Save Completion** | `tick()` → `poll_saves()` → `drain()` → `apply_save_outcome()` | Updates `saved_text`, `disk_mtime`, Index |
| **External Change** | `check_external_changes()` → mtime compare → `recovery` or reload | Banner offers Load/Keep |
| **Recovery** | `write_recovery()` (2s debounce, 500ms settled) → `.nexus/recovery/` | Banner on next open |
| **Mode Toggle** | `Command::ToggleMode` → `Tab.mode = Edit/Read` | Reader uses `ReaderCache` |

---

## 2. ETAPA 9 Requirements - Implementation Progress

| Requirement | Current State | Gap |
|-------------|---------------|-----|
| **1. Edit state management** | ✅ Complete: `EditSession` extracted with `working_text`, `saved_text`, `pending_save`, `last_change`, `last_recovery`, `recovery_draft`, `external_version`, `conflict`, `reader_sync` | **Remaining**: Full `EditorReaderSync` contract (cursor/viewport sync) |
| **2. SaveNote integration** | ✅ Complete: Three-phase pattern implemented in `SaveNote` use case, integrated with `EditSession` | **Remaining**: Extended params (`char_range_changed`, `detect_conflicts`) |
| **3. Modified document detection** | ✅ Complete: `dirty()` = `working_text != saved_text`, `SaveState` enum drives UI, `dirty_since()` helper added | **Remaining**: "unsaved changes for X minutes" warning |
| **4. Edit-Reader synchronization** | ⚠️ Partial: `EditorReaderSync` struct defined with placeholder fields | **Remaining**: Capture cursor in `editor_view()`, viewport in `reader_view()`, toggle sync |
| **5. Conflict/consistency handling** | ⚠️ Partial: External change banner (Load/Keep); recovery drafts functional | **Remaining**: Merge strategy, pre-write mtime check in `SaveWorker`, `Conflict` outcome variant |
| **6. Integration regression tests** | ✅ Complete: All 55 tests passing, including edit-state tests updated to use `session.*` fields | **Remaining**: 7 integration tests in Phase 5 (conflict, merge, cursor sync, etc.) |

---

## 3. Detailed Gap Analysis

### 3.1 EditSession Implementation Status (Completed)

**Implemented:**
- Created `nexus-ui/src/application/editor/session.rs` with `EditSession` struct
- Migrated `Tab` fields: `text` → `session.working_text`, `saved_text` → `session.saved_text`, `pending_save` → `session.pending_save`, `change_at` → `session.last_change`
- Added `recovery_draft: Option<PathBuf>` and `external_version: Option<String>` fields
- Added `conflict: Option<ConflictContext>` field (struct defined in session.rs)
- Added `reader_sync: EditorReaderSync` field (struct defined, not yet populated)
- Implemented `EditSession::new()`, `is_dirty()`, `mark_changed()`, `mark_saved()`, `mark_pending()`, `apply_edit()`
- Implemented recovery methods: `recovery_path()`, `mark_recovery_written()`, `check_recovery()` logic

**Tab struct now:**
```rust
pub struct Tab {
    pub rel: String,
    pub mode: ViewMode,
    pub session: EditSession,
    pub disk_mtime: Option<SystemTime>,
    pub scroll_to_line: Option<usize>,
    pub error: Option<String>,
    pub announce_save: bool,
    pub counts: (usize, usize),
    counts_text: String,
}
```

**Test Updates Completed:**
- Updated 20+ test assertions to use `session.working_text`, `session.saved_text`, `session.pending_save`, `session.last_change`
- Updated `wait_for_saves()` helper to check `session.pending_save`
- All 55 tests passing

---

### 3.2 EditorReaderSync (Requirement 4 - Next Phase)

**Current Behavior:**
- Edit mode: `egui::TextEdit::multiline` owns cursor/selection state internally
- Read mode: `ReaderCache.blocks(rel, text)` returns `Rc<Vec<(usize, MdBlock)>>` — re-parses when digest changes
- Mode toggle: `Tab.mode` flips; `ReaderCache` re-parses on next frame if text changed
- Scroll position: `Tab.scroll_to_line` used only for programmatic navigation (search, backlinks)

**Gaps:**
1. **No cursor/selection preservation** when toggling Edit ↔ Read
2. **No scroll sync** — reader always starts at top unless `scroll_to_line` set
3. **Full re-parse** on every text change in Read mode (cache invalidates on digest)
4. **No viewport sync** — can't "preview at cursor position"

**Proposed Contract: `EditorReaderSync`**
```rust
pub struct EditorReaderSync {
    /// Maps editor character offset → (line_no, block_idx, inline_offset)
    pub char_to_block_map: Vec<CharBlockMapping>,
    
    /// Current viewport in Read mode (first visible line, last visible line)
    pub read_viewport: Option<(usize, usize)>,
    
    /// Current cursor/selection in Edit mode
    pub edit_cursor: Option<CursorState>,
}

pub struct CursorState {
    pub primary: CCursor,      // egui's char cursor
    pub secondary: Option<CCursor>, // for selection
}

pub struct CharBlockMapping {
    pub char_range: Range<usize>,     // in editor text
    pub line_no: usize,               // source line
    pub block_idx: usize,             // index in blocks vec
    pub inline_offset: usize,         // char offset within block
}
```

**Integration Points:**
- `editor_view()`: capture `resp.state.cursor` → `EditorReaderSync.edit_cursor`
- `reader_view()`: capture visible range via `ScrollArea` → `read_viewport`
- `Tab`: add `sync: EditorReaderSync` field
- `Command::ToggleMode`: transfer cursor ↔ viewport before mode flip

---

### 3.3 Conflict/Consistency Handling (Requirement 5 - Next Phase)

**Current Behavior:**
- `check_external_changes()` polls mtime every ~1.1s (skips tabs with `pending_save`)
- On mtime mismatch + dirty tab: sets `Tab.external = Some(disk_content)` → banner "Load disk / Keep mine"
- On mtime mismatch + clean tab: silently reloads, updates Index
- Recovery: periodic write of dirty tabs to `.nexus/recovery/{hash}.md` (2s debounce)

**Gaps:**
1. **No merge strategy** — user must choose all-or-nothing
2. **No conflict detection during save** — SaveWorker writes blindly; could overwrite external changes between mtime check and write
3. **No version vectors / logical clocks** — can't detect concurrent edits across devices
4. **Recovery is local-only** — no cloud sync awareness
5. **No "save anyway" with conflict marker insertion** (like Git merge conflicts)

**Proposed Contract: `ConflictResolver`**
```rust
pub enum ConflictStrategy {
    /// User chooses: load external (discard local)
    LoadExternal,
    /// User chooses: keep local (queue save to overwrite)
    KeepLocal,
    /// Attempt 3-way merge using common ancestor (recovery draft or last saved_text)
    AutoMerge { ancestor: String },
    /// Insert conflict markers in text, keep both versions
    MarkConflicts { local: String, remote: String, base: String },
}

pub struct ConflictContext {
    pub rel: String,
    pub local_text: String,      // current Tab.session.working_text
    pub saved_text: String,      // Tab.session.saved_text (last known disk)
    pub disk_text: String,       // freshly loaded from disk
    pub disk_mtime: SystemTime,
    pub local_mtime: Option<SystemTime>, // when local edits began
    pub recovery_text: Option<String>,   // from .nexus/recovery/
}

pub trait ConflictResolver {
    fn detect(&self, ctx: &ConflictContext) -> Option<Conflict>;
    fn resolve(&self, ctx: &ConflictContext, strategy: ConflictStrategy) -> Resolution;
    fn merge_three_way(base: &str, local: &str, remote: &str) -> MergeResult;
}
```

**Integration Points:**
- `SaveWorker`: before write, re-check mtime; if changed, return `SaveOutcome::Conflict`
- `apply_save_outcome()`: on `Conflict`, set `session.conflict` + `session.external_version`
- `EditorBar`: show conflict banner with Merge / Load / Keep options
- `check_external_changes()`: use `ConflictResolver::detect()` instead of raw mtime compare

---

### 3.4 Modified Document Detection (Requirement 3 - Completed)

**Implemented:**
```rust
impl EditSession {
    pub fn dirty(&self) -> bool {
        self.working_text != self.saved_text
    }
    pub fn dirty_since(&self) -> Option<Duration> {
        self.last_change.map(|t| t.elapsed())
    }
    pub fn is_stale(&self, threshold: Duration) -> bool {
        self.dirty_since().map(|d| d > threshold).unwrap_or(false)
    }
}
```

---

## 4. Proposed Contracts Summary

| Contract | Location | Responsibility |
|----------|----------|----------------|
| `EditSession` | `nexus-ui/src/application/editor/session.rs` | ✅ Implemented |
| `EditorReaderSync` | `nexus-ui/src/application/editor/sync.rs` (planned) | Cursor/viewport sync across modes |
| `ConflictResolver` | `nexus-ui/src/application/use_cases/resolve_conflict.rs` (planned) | Detect, present, resolve conflicts |
| `ConflictStrategy` | planned | User-facing resolution options |
| `SaveNoteParams` (extended) | `nexus-ui/src/application/use_cases/save_note.rs` | Incrementural save, conflict detection |
| `SaveOutcome` (extended) | `nexus-storage/src/save_queue.rs` | Conflict outcome variant |
| `SaveWorker` (enhanced) | `nexus-storage/src/save_queue.rs` | Pre-write mtime check, conflict reporting |

---

## 5. Implementation Plan (Phased)

### Phase 1: EditSession Extraction ✅ COMPLETE
1. ✅ Create `nexus-ui/src/application/editor/session.rs` with `EditSession`
2. ✅ Migrate `Tab` fields → `Tab.session: EditSession`
3. ✅ Update `editor_view()`, `save_tab()`, `poll_saves()`, `check_external_changes()` to use `session`
4. ✅ Add `dirty_since()`, `is_stale()` helpers
5. ✅ Update all test assertions to use new session fields
6. ✅ All 55 tests passing

### Phase 2: EditorReaderSync (Medium Risk)
1. Create `nexus-ui/src/application/editor/sync.rs` with `EditorReaderSync`
2. Capture cursor in `editor_view()` via `resp.state.cursor`
3. Capture viewport in `reader_view()` via `ScrollArea` output
4. On `ToggleMode`, transfer state: cursor ↔ nearest block line
5. Add `scroll_to_line` restoration in both directions

### Phase 3: ConflictResolver (High Risk)
1. Create `nexus-ui/src/application/use_cases/resolve_conflict.rs`
2. Implement `ConflictResolver::detect()` using mtime + content hash
3. Implement three-way merge using `saved_text` as base (or recovery draft)
4. Extend `SaveWorker` to re-check mtime before write when `detect_conflicts=true`
5. Add `Conflict` variant to `SaveOutcome`
6. Update `apply_save_outcome()` to handle `Conflict` → set `session.conflict`
7. Add conflict banner in `EditorBar` with Merge/Load/Keep actions

### Phase 4: Incremental Save (Medium Risk)
1. Track `char_range_changed` in `EditSession.apply_edit()` (diff vs previous)
2. Populate `SaveNoteParams.char_range_changed` and `lines_changed`
3. (Optional) Extend `vault::write_note_at` to support range replace (complex; may defer)

### Phase 5: Integration Regression Tests (Requirement 6)
1. **Test: Edit → Autosave → External change → Conflict banner → Merge**
2. **Test: Edit mode cursor at line 50 → Toggle to Read → Viewport at line 50**
3. **Test: Read mode scroll to line 100 → Toggle to Edit → Cursor at line 100**
4. **Test: Rapid typing → Coalesced save → Single disk write → Index updated once**
5. **Test: Dirty tab + shutdown → flush_dirty → Recovery draft written → Restore on reopen**
6. **Test: External delete while tab open → Banner → Load creates new / Keep saves**
7. **Test: Rename note with dirty tab → pending_save cancelled → re-queued with new rel**

---

## 6. Files Modified

| File | Status |
|------|--------|
| `nexus-ui/src/application/editor/session.rs` | Created ✅ |
| `nexus-ui/src/application/editor.rs` | Updated to export `session` module |
| `nexus-ui/src/app.rs` | Migrated to use `session.*` fields |
| `ETAPA9_AUDIT.md` | Created/Updated |

---

## 7. Risk Assessment

| Risk | Likelihood | Impact | Mitigation |
|------|------------|--------|------------|
| Cursor/viewport sync feels janky | Medium | High | Test extensively; fallback to "top of document" |
| Three-way merge loses data | Low | Critical | Use recovery draft as base; unit test merge thoroughly |
| SaveWorker mtime race window | Medium | Medium | Re-check mtime *inside* worker under file lock (or accept tiny window) |
| Performance: char↔block mapping on large notes | Low | Medium | Build lazily; cache in `EditSession`; invalidate on edit |
| Breaking existing autosave/recovery | Low | High | Phase 1 only migrates fields; behavior unchanged |

---

## 8. Acceptance Criteria for ETAPA 9

1. ✅ **Edit Session**: `Tab` delegates all edit-state to `EditSession`; `dirty()`, `mark_changed()`, `save_tab()` work identically
2. ⏳ **Mode Toggle Sync**: Toggle Edit↔Read preserves cursor position (±1 line) and scroll position
3. ⏳ **Conflict Detection**: External change during edit shows banner with **Merge / Load / Keep** options
4. ⏳ **Merge**: Three-way merge (base=saved_text, local=working, remote=disk) produces valid markdown
5. ⏳ **Incremental Params**: `SaveNoteParams` carries `lines_changed` and `char_range_changed`
6. ⏳ **Tests**: All 7 integration tests in Phase 5 pass in CI

---

## 9. Out of Scope for ETAPA 9

- Operational Transform / CRDT for real-time collaboration
- Cloud sync / multi-device conflict resolution
- Incremental disk writes (range replace in file)
- Syntax-aware merge (AST-based)
- Undo/redo across mode toggles (separate feature)

---

## 10. Bug Fixes During Migration

Fixed bug in `write_recovery()`: Original code used `File::create()` which truncated the file after writing content. Removed the unnecessary truncation step.

---

*End of Audit Document — Phase 1 Complete, Ready for ETAPA 9.2 (EditorReaderSync)*