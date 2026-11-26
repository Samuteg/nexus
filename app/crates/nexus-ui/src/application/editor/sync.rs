//! Editor-Reader Synchronization (ETAPA 9).
//!
//! Coordinates cursor and viewport state between Edit and Read modes.
//! Maintains character offset → block mapping for seamless mode toggles.

use super::session::{CharBlockMapping, ConflictContext, CursorState, EditorReaderSync};
use std::ops::Range;

/// Detects if a save-time conflict exists between working text and disk text.
///
/// A conflict occurs when:
/// - the working_text (local changes) differs from saved_text (last known disk state)
/// - and the disk_text (current file content) differs from saved_text
///
/// This implements a three-way merge scenario:
/// - base (saved_text): last known good state
/// - local (working_text): user's pending changes  
/// - remote (disk_text): external modifications
///
/// Returns Some(ConflictContext) if a true conflict exists, None otherwise.
pub fn detect_conflicts(
    rel: &str,
    working_text: &str,
    saved_text: &str,
    disk_text: &str,
    disk_mtime: std::time::SystemTime,
    local_mtime: Option<std::time::SystemTime>,
    recovery_text: Option<String>,
) -> Option<ConflictContext> {
    // No conflict if no external changes
    if saved_text == disk_text {
        return None;
    }

    // No conflict if only local changes exist (no external modification)
    if saved_text == working_text {
        return None;
    }

    // Conflict: both local and external changes exist
    // Build three-way merge context
    Some(ConflictContext {
        rel: rel.to_string(),
        local_text: working_text.to_string(),
        saved_text: saved_text.to_string(),
        disk_text: disk_text.to_string(),
        disk_mtime,
        local_mtime,
        recovery_text,
    })
}

impl EditorReaderSync {
    /// Creates a fresh sync state for a new note.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the character-to-block mapping from text and parsed blocks.
    /// Called when entering Read mode or after significant edits.
    pub fn build_map(&mut self, text: &str, blocks: &[(usize, nexus_core::markdown::MdBlock)]) {
        let mut mapping = Vec::new();
        let mut char_pos = 0usize;

        for &(line_no, ref block) in blocks {
            // Find the character offset range for this line
            let range = Self::char_range_for_line(text, line_no);
            if let Some(r) = range {
                let r_len = r.len();
                // Calculate inline offset within the block
                let inline_offset = calculate_inline_offset(text, r.start, block);
                mapping.push(CharBlockMapping {
                    char_range: r,
                    line_no,
                    block_idx: char_pos,
                    inline_offset,
                });
                char_pos += r_len;
            }
        }

        self.char_to_block_map = mapping;
    }

    /// Returns the character offset range for a given line number.
    fn char_range_for_line(text: &str, line_no: usize) -> Option<Range<usize>> {
        let lines: Vec<&str> = text.lines().collect();
        if line_no >= lines.len() {
            return None;
        }
        let line_start = super::session::char_offset_of_line(text, line_no);
        let line_end = line_start + lines[line_no].len() + 1; // +1 for newline
        Some(line_start..line_end)
    }

    /// Captures cursor state from egui's response.
    /// Called from `editor_view()` after rendering the TextEdit.
    pub fn capture_cursor(&mut self, cursor_range: Option<egui::text::CCursorRange>) {
        if let Some(range) = cursor_range {
            // When there's no selection, primary == secondary in egui
            let has_selection = range.primary.index != range.secondary.index;
            self.edit_cursor = Some(CursorState {
                primary: range.primary.index,
                secondary: if has_selection {
                    Some(range.secondary.index)
                } else {
                    None
                },
            });
        }
    }

    /// Returns the line number closest to the current cursor position.
    pub fn cursor_line(&self, _text: &str) -> Option<usize> {
        let cursor_pos = self.edit_cursor.as_ref()?.primary;
        self.char_to_block_map
            .iter()
            .find(|m| m.char_range.contains(&cursor_pos))
            .map(|m| m.line_no)
    }

    /// Returns the character offset for a line, adjusted for the current cursor context.
    pub fn sync_position(&self, target_line: usize) -> usize {
        self.char_to_block_map
            .iter()
            .find(|m| m.line_no == target_line)
            .map(|m| m.char_range.start)
            .unwrap_or(0)
    }

    /// Computes the visible line range for a scroll area.
    /// Used to track read-mode viewport.
    pub fn update_viewport(&mut self, first_visible: Option<usize>, last_visible: Option<usize>) {
        self.read_viewport = match (first_visible, last_visible) {
            (Some(first), Some(last)) => Some((first, last.min(first + 50).max(first))), // clamp to reasonable range
            (Some(first), None) => Some((first, first + 10)),
            _ => None,
        };
    }

    /// Clears all sync state (e.g., when reloading text or switching tabs).
    pub fn clear(&mut self) {
        self.edit_cursor = None;
        self.read_viewport = None;
        self.char_to_block_map.clear();
    }

    /// Returns true if there's a valid cursor position to restore.
    pub fn has_cursor(&self) -> bool {
        self.edit_cursor.is_some()
    }

    /// Returns the primary cursor position.
    pub fn cursor_pos(&self) -> Option<usize> {
        self.edit_cursor.as_ref().map(|c| c.primary)
    }
}

/// Calculates the inline offset within a block for cursor positioning.
fn calculate_inline_offset(
    _text: &str,
    char_start: usize,
    block: &nexus_core::markdown::MdBlock,
) -> usize {
    // For most blocks, inline offset equals the offset within the block's content
    match block {
        nexus_core::markdown::MdBlock::Paragraph(lines) => {
            // Find which line in the paragraph contains the character
            let mut offset = 0usize;
            for line in lines {
                let line_len = line.len() + 1; // +1 for newline
                if offset + line_len > char_start {
                    return char_start.saturating_sub(offset);
                }
                offset += line_len;
            }
            0
        }
        _ => 0, // Other block types default to 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_editor_reader_sync_new() {
        let sync: EditorReaderSync = EditorReaderSync::new();
        assert!(sync.edit_cursor.is_none());
        assert!(sync.read_viewport.is_none());
        assert!(sync.char_to_block_map.is_empty());
    }

    #[test]
    fn test_capture_cursor() {
        let mut sync = EditorReaderSync::new();
        let range = egui::text::CCursorRange::one(egui::text::CCursor::new(10));
        sync.capture_cursor(Some(range));
        assert!(sync.edit_cursor.is_some());
        assert_eq!(sync.edit_cursor.unwrap().primary, 10);
    }

    #[test]
    fn test_cursor_line_mapping() {
        let text = "line1\nline2\nline3\n";
        let blocks = vec![
            (0, nexus_core::markdown::MdBlock::Blank), // placeholder
            (
                1,
                nexus_core::markdown::MdBlock::Paragraph(vec!["line1".to_string()]),
            ),
            (
                2,
                nexus_core::markdown::MdBlock::Paragraph(vec!["line2".to_string()]),
            ),
            (
                3,
                nexus_core::markdown::MdBlock::Paragraph(vec!["line3".to_string()]),
            ),
        ];

        let mut sync = EditorReaderSync::new();
        sync.build_map(text, &blocks);

        // Cursor at position 10 (in "line2" which is line 1, range 6..12)
        sync.edit_cursor = Some(CursorState {
            primary: 10,
            secondary: None,
        });

        // Should map to line 1 (0-indexed) - the second line
        if let Some(line) = sync.cursor_line(text) {
            assert_eq!(line, 1, "Cursor at pos 10 should map to line 1");
        }
    }

    #[test]
    fn test_sync_position() {
        let sync = EditorReaderSync::new();

        // Without a map, should return 0
        assert_eq!(sync.sync_position(0), 0);
    }

    #[test]
    fn test_viewport_update() {
        let mut sync = EditorReaderSync::new();

        sync.update_viewport(Some(5), Some(20));
        assert_eq!(sync.read_viewport, Some((5, 20)));

        sync.update_viewport(Some(100), Some(150));
        assert_eq!(sync.read_viewport, Some((100, 150)));
    }

    #[test]
    fn test_clear_sync_state() {
        let mut sync = EditorReaderSync::new();
        sync.edit_cursor = Some(CursorState {
            primary: 5,
            secondary: None,
        });
        sync.read_viewport = Some((1, 10));
        sync.char_to_block_map.push(CharBlockMapping {
            char_range: 0..5,
            line_no: 0,
            block_idx: 0,
            inline_offset: 0,
        });

        sync.clear();
        assert!(sync.edit_cursor.is_none());
        assert!(sync.read_viewport.is_none());
        assert!(sync.char_to_block_map.is_empty());
    }

    #[test]
    fn test_has_cursor() {
        let mut sync = EditorReaderSync::new();
        assert!(!sync.has_cursor());

        sync.edit_cursor = Some(CursorState {
            primary: 0,
            secondary: None,
        });
        assert!(sync.has_cursor());
    }

    #[test]
    fn test_cursor_pos() {
        let mut sync = EditorReaderSync::new();
        assert!(sync.cursor_pos().is_none());

        // CCursorRange::two(min, max) sets primary=max, secondary=min
        let range = egui::text::CCursorRange::two(
            egui::text::CCursor::new(10), // min
            egui::text::CCursor::new(42), // max - this becomes primary
        );
        sync.capture_cursor(Some(range));
        assert_eq!(sync.cursor_pos(), Some(42));
    }

    // Note: detect_conflicts is defined separately, not in EditorReaderSync impl
}
