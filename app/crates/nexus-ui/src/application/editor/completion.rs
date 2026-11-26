//! Autocomplete for the markdown editor.
//!
//! Detects completion triggers at the cursor (`[[` for wiki links, `#` for tags),
//! builds a filtered list of suggestions from the vault index, and applies the
//! chosen completion by replacing the trigger text in the editor buffer.

use nexus_storage::index::Index;

/// What triggered the completion popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionKind {
    /// `[[` — suggests note titles, inserts `[[Title]]`.
    WikiLink,
    /// `#` — suggests existing tags, inserts `#tag`.
    Tag,
}

/// One selectable completion row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    /// Text shown in the popup.
    pub label: String,
    /// Secondary information (folder for notes, usage count for tags).
    pub detail: String,
    /// Text inserted into the editor when chosen.
    pub insert: String,
}

/// Full state of the active completion popup for one edit session.
#[derive(Clone, Debug, Default)]
pub struct CompletionState {
    pub active: bool,
    /// Set when the user pressed Escape: the popup stays closed until the
    /// query changes or the trigger disappears.
    pub dismissed: bool,
    pub kind: Option<CompletionKind>,
    /// Character index where the trigger starts (`[` of `[[` or `#`).
    pub trigger_start: usize,
    /// Character index of the cursor (end of the typed query).
    pub cursor: usize,
    /// Query typed after the trigger.
    pub query: String,
    /// Index of the selected row.
    pub selected: usize,
    /// Available suggestions.
    pub items: Vec<CompletionItem>,
    /// Caret position to apply on the next frame (set by mouse selection).
    pub pending_cursor: Option<usize>,
}

impl CompletionState {
    /// Hides the popup but remembers the query so it does not immediately
    /// reopen on the next frame.
    pub fn dismiss(&mut self) {
        self.active = false;
        self.dismissed = true;
        self.items.clear();
        self.selected = 0;
    }

    /// Fully resets the state (used when no trigger is present).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn move_up(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = self.selected.saturating_sub(1);
    }

    pub fn move_down(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = (self.selected + 1).min(self.items.len() - 1);
    }

    pub fn selected_item(&self) -> Option<&CompletionItem> {
        self.items.get(self.selected)
    }
}

/// Detects a completion trigger immediately before `cursor` in `text`.
///
/// Returns `(kind, trigger_start_char_index, query)` when the cursor sits
/// inside an unclosed `[[...]]` or after a `#word` at a word boundary.
pub fn detect_trigger(text: &str, cursor: usize) -> Option<(CompletionKind, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    if cursor > chars.len() {
        return None;
    }
    let prefix = &chars[..cursor];

    // Wiki link: nearest unclosed `[[` before the cursor.
    if prefix.len() >= 2 {
        for i in (0..=prefix.len() - 2).rev() {
            if prefix[i] == '[' && prefix[i + 1] == '[' {
                let after: String = prefix[i + 2..].iter().collect();
                if !after.contains("]]") {
                    return Some((CompletionKind::WikiLink, i, after));
                }
                // The nearest `[[` is already closed; do not look further back.
                break;
            }
        }
    }

    // Tag: nearest `#` at a word boundary, with a query that has no whitespace.
    if let Some(i) = prefix.iter().rposition(|&c| c == '#') {
        let after: String = prefix[i + 1..].iter().collect();
        let boundary = i == 0
            || prefix[i - 1].is_whitespace()
            || matches!(prefix[i - 1], '(' | '[' | '{' | '>' | '#' | '\'' | '"');
        if boundary && !after.chars().any(|c| c.is_whitespace() || c == '#') {
            return Some((CompletionKind::Tag, i, after));
        }
    }

    None
}

/// Builds completion items for a trigger, filtering by `query`.
pub fn build_items(
    index: Option<&Index>,
    kind: CompletionKind,
    query: &str,
    limit: usize,
) -> Vec<CompletionItem> {
    let q = query.to_lowercase();
    let mut items = Vec::new();

    match kind {
        CompletionKind::WikiLink => {
            // Support `[[title|alias` — match on the title part only.
            let (title_query, alias) = match query.split_once('|') {
                Some((t, a)) => (t.to_lowercase(), Some(a)),
                None => (q.clone(), None),
            };
            if let Some(index) = index {
                let mut notes: Vec<_> = index
                    .entries
                    .values()
                    .filter(|note| {
                        title_query.is_empty()
                            || note.title.to_lowercase().contains(&title_query)
                            || note.rel.to_lowercase().contains(&title_query)
                    })
                    .collect();
                notes.sort_by(|a, b| {
                    let a_starts = a.title.to_lowercase().starts_with(&title_query);
                    let b_starts = b.title.to_lowercase().starts_with(&title_query);
                    b_starts.cmp(&a_starts).then_with(|| a.title.cmp(&b.title))
                });
                for note in notes.into_iter().take(limit) {
                    let insert = match alias {
                        Some(a) => format!("[[{}|{}]]", note.title, a),
                        None => format!("[[{}]]", note.title),
                    };
                    let detail = note
                        .rel
                        .rsplit_once('/')
                        .map(|(dir, _)| dir.to_string())
                        .unwrap_or_else(|| "Raiz do vault".to_string());
                    items.push(CompletionItem {
                        label: note.title.clone(),
                        detail,
                        insert,
                    });
                }
            }
        }
        CompletionKind::Tag => {
            if let Some(index) = index {
                let mut tags = index.all_tags();
                tags.retain(|(tag, _)| q.is_empty() || tag.to_lowercase().contains(&q));
                for (tag, count) in tags.into_iter().take(limit) {
                    items.push(CompletionItem {
                        label: format!("#{}", tag),
                        detail: format!("{} {}", count, if count == 1 { "nota" } else { "notas" }),
                        insert: format!("#{}", tag),
                    });
                }
            }
        }
    }

    items
}

/// Applies a completion by replacing `[trigger_start..cursor]` with the
/// chosen insert text. Returns the new text and the cursor position after it.
pub fn apply_completion(
    text: &str,
    trigger_start: usize,
    cursor: usize,
    insert: &str,
) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let mut out: String = chars[..trigger_start].iter().collect();
    out.push_str(insert);
    out.extend(chars[cursor..].iter());
    let new_cursor = trigger_start + insert.chars().count();
    (out, new_cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_wiki_link_trigger() {
        let (kind, start, query) = detect_trigger("Veja [[nota", 11).unwrap();
        assert_eq!(kind, CompletionKind::WikiLink);
        assert_eq!(start, 5);
        assert_eq!(query, "nota");
    }

    #[test]
    fn ignores_closed_wiki_link() {
        assert!(detect_trigger("Veja [[nota]] e ", 15).is_none());
    }

    #[test]
    fn detects_tag_trigger_at_word_boundary() {
        let (kind, start, query) = detect_trigger("texto #importante", 17).unwrap();
        assert_eq!(kind, CompletionKind::Tag);
        assert_eq!(start, 6);
        assert_eq!(query, "importante");
    }

    #[test]
    fn ignores_tag_inside_word() {
        assert!(detect_trigger("email#tag", 9).is_none());
    }

    #[test]
    fn applies_completion_replacing_trigger() {
        let (text, cursor) = apply_completion("Veja [[nota", 5, 11, "[[Nota completa]]");
        assert_eq!(text, "Veja [[Nota completa]]");
        assert_eq!(cursor, 22);
    }

    #[test]
    fn handles_wiki_alias_query() {
        let (kind, start, query) = detect_trigger("[[Nota|alias", 12).unwrap();
        assert_eq!(kind, CompletionKind::WikiLink);
        assert_eq!(start, 0);
        assert_eq!(query, "Nota|alias");
    }
}
