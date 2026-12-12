//! Edit Session — encapsulates all per-note editing state.
//!
//! Extracted from `Tab` to separate edit-session concerns from UI/tab concerns.
//! Moved to `nexus-service` in F1/B4 (change of address, not of behavior):
//! this is a pure refactor; behavior must remain identical.

use crate::completion::CompletionState;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// Represents the editing session for a single note.
#[derive(Clone, Debug)]
pub struct EditSession {
    /// The text being edited (source of truth for Edit mode)
    pub working_text: String,
    /// Text as of last successful save (mirrors disk)
    pub saved_text: String,
    /// Text already submitted to SaveWorker but not yet confirmed on disk
    pub pending_save: Option<String>,
    /// When the last keystroke occurred (for autosave debounce)
    pub last_change: Option<Instant>,
    /// Last time a recovery draft was written (for 2 second debounce)
    pub last_recovery: Option<Instant>,
    /// Recovery draft path stored on disk (if any)
    pub recovery_draft: Option<PathBuf>,
    /// External version detected on disk (for conflict UI)
    pub external_version: Option<String>,
    /// Conflict context if a save-time conflict was detected
    pub conflict: Option<ConflictContext>,
    /// Synchronization state with Reader mode (cursor/viewport)
    pub reader_sync: EditorReaderSync,
    /// Active autocomplete popup state (`[[` wiki links / `#` tags)
    pub completion: CompletionState,
}

impl EditSession {
    /// Creates a new edit session with the given initial text.
    pub fn new(initial_text: String) -> Self {
        Self {
            working_text: initial_text.clone(),
            saved_text: initial_text,
            pending_save: None,
            last_change: None,
            last_recovery: None,
            recovery_draft: None,
            external_version: None,
            conflict: None,
            reader_sync: EditorReaderSync::default(),
            completion: CompletionState::default(),
        }
    }

    /// Applies a new working text (from editor input).
    /// Returns true if the text actually changed.
    pub fn apply_edit(&mut self, new_text: String) -> bool {
        if self.working_text == new_text {
            return false;
        }
        self.working_text = new_text;
        self.last_change = Some(Instant::now());
        true
    }

    /// Marks the current working text as saved (disk confirmed).
    ///
    /// When a *stale* success arrives — an earlier write confirmed while a
    /// newer one is still in flight — only `saved_text` moves: the pending
    /// marker for the newer text must survive, otherwise the in-flight save
    /// becomes invisible to the tab (waiters stop early, a later error would
    /// leave `is_pending` blocking the retry forever).
    pub fn mark_saved(&mut self, saved_text: String, _mtime: SystemTime) {
        let stale = self
            .pending_save
            .as_ref()
            .is_some_and(|pending| *pending != saved_text);
        self.saved_text = saved_text;
        if !stale {
            self.pending_save = None;
            self.external_version = None;
            self.conflict = None;
        }
        // recovery draft removal is handled by caller
    }

    /// Marks a save as pending (submitted to SaveWorker).
    pub fn mark_pending(&mut self, text: String) {
        self.pending_save = Some(text);
    }

    /// Records an external version detected on disk.
    pub fn detect_external_change(&mut self, disk_text: String, _mtime: SystemTime) {
        if self.external_version.is_none() && disk_text != self.working_text {
            self.external_version = Some(disk_text);
        }
    }

    /// Prepares conflict resolution by storing context.
    pub fn prepare_conflict(&mut self, ctx: ConflictContext) {
        self.conflict = Some(ctx);
    }

    /// Clears conflict state after resolution.
    pub fn clear_conflict(&mut self) {
        self.conflict = None;
        self.external_version = None;
    }

    /// Returns true if there are unsaved changes.
    pub fn is_dirty(&self) -> bool {
        self.working_text != self.saved_text
    }

    /// Returns the duration since the last edit, if any.
    pub fn dirty_since(&self) -> Option<Duration> {
        self.last_change.map(|t| t.elapsed())
    }

    /// Returns true if the session has been dirty longer than `threshold`.
    pub fn is_stale(&self, threshold: Duration) -> bool {
        self.dirty_since().map(|d| d > threshold).unwrap_or(false)
    }

    /// Returns the text that should be saved next (working_text).
    pub fn text_to_save(&self) -> &str {
        &self.working_text
    }

    /// Returns the text currently on disk (saved_text).
    pub fn text_on_disk(&self) -> &str {
        &self.saved_text
    }

    /// Returns the pending save text if a save is in flight.
    pub fn pending_text(&self) -> Option<&str> {
        self.pending_save.as_deref()
    }

    /// Checks if the given text matches the pending save.
    pub fn is_pending(&self, text: &str) -> bool {
        self.pending_save.as_deref() == Some(text)
    }

    /// Returns the conflict context if a save-time conflict was detected.
    pub fn conflict(&self) -> Option<&ConflictContext> {
        self.conflict.as_ref()
    }

    /// Returns the last recovery write timestamp.
    pub fn last_recovery(&self) -> Option<Instant> {
        self.last_recovery
    }

    /// Records that a recovery draft was written at this instant.
    pub fn mark_recovery_written(&mut self, now: Instant) {
        self.last_recovery = Some(now);
        self.recovery_draft = None;
    }

    /// Records a recovery draft path.
    pub fn set_recovery_draft(&mut self, path: PathBuf) {
        self.recovery_draft = Some(path);
    }

    /// Clears the recovery draft.
    pub fn clear_recovery(&mut self) {
        self.recovery_draft = None;
    }
}

/// Conflict context captured when a save-time conflict is detected.
#[derive(Clone, Debug)]
pub struct ConflictContext {
    pub rel: String,
    pub local_text: String, // current working_text
    pub saved_text: String, // last known disk (saved_text)
    pub disk_text: String,  // freshly loaded from disk
    pub disk_mtime: SystemTime,
    pub local_mtime: Option<SystemTime>, // when local edits began
    pub recovery_text: Option<String>,   // from .nexus/recovery/
}

impl ConflictContext {
    /// The common ancestor for three-way merge (prefer saved_text, fallback to recovery).
    pub fn merge_base(&self) -> &str {
        self.recovery_text.as_deref().unwrap_or(&self.saved_text)
    }
}

/// Synchronization state between Edit and Read modes.
#[derive(Clone, Debug, Default)]
pub struct EditorReaderSync {
    /// Maps editor character offset → (line_no, block_idx, inline_offset)
    pub char_to_block_map: Vec<CharBlockMapping>,
    /// Current viewport in Read mode (first visible line, last visible line)
    pub read_viewport: Option<(usize, usize)>,
    /// Current cursor/selection in Edit mode
    pub edit_cursor: Option<CursorState>,
}

#[derive(Clone, Debug)]
pub struct CursorState {
    pub primary: usize,           // character offset in working_text
    pub secondary: Option<usize>, // for selection (anchor)
}

#[derive(Clone, Debug)]
pub struct CharBlockMapping {
    pub char_range: Range<usize>, // in editor text
    pub line_no: usize,           // source line
    pub block_idx: usize,         // index in blocks vec
    pub inline_offset: usize,     // char offset within block
}

/// Returns the character offset of a line number in text.
/// Used for scroll positioning across mode toggles.
pub fn char_offset_of_line(text: &str, line_no: usize) -> usize {
    text.lines()
        .take(line_no)
        .map(|l| l.len() + 1) // +1 for newline
        .sum()
}
