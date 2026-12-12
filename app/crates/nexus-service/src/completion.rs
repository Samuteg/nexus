//! Autocomplete for the markdown editor.
//!
//! Detects completion triggers at the cursor (`[[` for wiki links, `#` for tags),
//! builds a filtered list of suggestions from the vault index, and applies the
//! chosen completion by replacing the trigger text in the editor buffer.
//!
//! Moved to `nexus-service` in F1/B4 (change of address, not of behavior).

use nexus_storage::index::Index;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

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

/// Byte offset of a character index, or `None` when the index is past the end.
///
/// Toolkit cursors count characters, while string slicing uses bytes. Accented
/// text makes those two units differ, so every conversion goes through here.
pub fn byte_index_of_char(text: &str, char_index: usize) -> Option<usize> {
    let mut count = 0usize;
    for (byte_index, _) in text.char_indices() {
        if count == char_index {
            return Some(byte_index);
        }
        count += 1;
    }
    (count == char_index).then_some(text.len())
}

/// Detects a completion trigger immediately before `cursor` in `text`.
///
/// Returns `(kind, trigger_start_char_index, query)` when the cursor sits
/// inside an unclosed `[[...]]` or after a `#word` at a word boundary.
/// The scan walks backwards from the cursor and never materializes the whole
/// prefix as a `Vec<char>` on every frame.
pub fn detect_trigger(text: &str, cursor: usize) -> Option<(CompletionKind, usize, String)> {
    let byte_cursor = byte_index_of_char(text, cursor)?;
    let prefix = &text[..byte_cursor];

    // Wiki link: nearest unclosed `[[` before the cursor.
    let mut found = None;
    let mut backwards = prefix.char_indices().rev().peekable();
    while let Some((index, ch)) = backwards.next() {
        if ch != '[' {
            continue;
        }
        let Some(&(prev_index, prev_ch)) = backwards.peek() else {
            continue;
        };
        if prev_ch != '[' || prev_index + prev_ch.len_utf8() != index {
            continue;
        }
        let after = &prefix[index + 1..];
        if after.contains("]]") {
            // The nearest `[[` is already closed; do not look further back.
            break;
        }
        found = Some((prev_index, after));
        break;
    }
    if let Some((start, query)) = found {
        return Some((
            CompletionKind::WikiLink,
            prefix[..start].chars().count(),
            query.to_string(),
        ));
    }

    // Tag: nearest `#` at a word boundary, with a query that has no whitespace.
    let (hash_index, _) = prefix.char_indices().rev().find(|(_, ch)| *ch == '#')?;
    let after = &prefix[hash_index + 1..];
    let boundary = hash_index == 0
        || prefix[..hash_index]
            .chars()
            .next_back()
            .map(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '>' | '#' | '\'' | '"'))
            .unwrap_or(false);
    if boundary && !after.chars().any(|c| c.is_whitespace() || c == '#') {
        return Some((
            CompletionKind::Tag,
            prefix[..hash_index].chars().count(),
            after.to_string(),
        ));
    }

    None
}

/// Note data with lowercase fields precomputed once for autocomplete.
#[derive(Clone, Debug)]
pub struct CachedNote {
    pub title: String,
    pub rel: String,
    pub lower_title: String,
    pub lower_rel: String,
    pub folder: String,
}

/// Tag data with the lowercase form precomputed once for autocomplete.
#[derive(Clone, Debug)]
pub struct CachedTag {
    pub tag: String,
    pub lower: String,
    pub count: usize,
}

/// Index-derived data used by [`items_from_data`].
///
/// Building it scans the index once; the UI keeps it in frame memory and only
/// rebuilds it when the entry count changes, so keystrokes never pay for
/// lowercasing every title/rel or cloning every tag again.
#[derive(Clone, Debug, Default)]
pub struct CompletionData {
    pub notes: Vec<CachedNote>,
    pub tags: Vec<CachedTag>,
}

impl CompletionData {
    pub fn from_index(index: &Index) -> Self {
        let notes = index
            .entries
            .values()
            .map(|note| CachedNote {
                lower_title: note.title.to_lowercase(),
                lower_rel: note.rel.to_lowercase(),
                folder: note
                    .rel
                    .rsplit_once('/')
                    .map(|(dir, _)| dir.to_string())
                    .unwrap_or_else(|| "Raiz do vault".to_string()),
                title: note.title.clone(),
                rel: note.rel.clone(),
            })
            .collect();
        let tags = index
            .all_tags()
            .into_iter()
            .map(|(tag, count)| CachedTag {
                lower: tag.to_lowercase(),
                tag,
                count,
            })
            .collect();
        Self { notes, tags }
    }
}

/// Candidate ordering for the bounded top-K selection. The max-heap keeps the
/// *worst* candidate on top: non-prefix matches first, then larger titles.
struct NoteCandidate<'a> {
    starts: bool,
    note: &'a CachedNote,
}

impl PartialEq for NoteCandidate<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for NoteCandidate<'_> {}
impl PartialOrd for NoteCandidate<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NoteCandidate<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .starts
            .cmp(&self.starts)
            .then_with(|| self.note.title.cmp(&other.note.title))
            .then_with(|| self.note.rel.cmp(&other.note.rel))
    }
}

/// Filters precomputed data without sorting the whole index: only `limit`
/// candidates are kept in a heap.
pub fn items_from_data(
    data: &CompletionData,
    kind: CompletionKind,
    query: &str,
    limit: usize,
) -> Vec<CompletionItem> {
    if limit == 0 {
        return Vec::new();
    }
    let mut items = Vec::new();
    match kind {
        CompletionKind::WikiLink => {
            // Support `[[title|alias` — match on the title part only.
            let (title_query, alias) = match query.split_once('|') {
                Some((title, alias)) => (title.to_lowercase(), Some(alias)),
                None => (query.to_lowercase(), None),
            };
            let mut best = BinaryHeap::new();
            for note in data.notes.iter().filter(|note| {
                title_query.is_empty()
                    || note.lower_title.contains(&title_query)
                    || note.lower_rel.contains(&title_query)
            }) {
                best.push(NoteCandidate {
                    starts: note.lower_title.starts_with(&title_query),
                    note,
                });
                if best.len() > limit {
                    best.pop();
                }
            }
            for candidate in best.into_sorted_vec() {
                let note = candidate.note;
                let insert = match alias {
                    Some(alias) => format!("[[{}|{}]]", note.title, alias),
                    None => format!("[[{}]]", note.title),
                };
                items.push(CompletionItem {
                    label: note.title.clone(),
                    detail: note.folder.clone(),
                    insert,
                });
            }
        }
        CompletionKind::Tag => {
            let query = query.to_lowercase();
            // `all_tags()` already returns tags ordered by descending count.
            for tag in data
                .tags
                .iter()
                .filter(|tag| query.is_empty() || tag.lower.contains(&query))
            {
                items.push(CompletionItem {
                    label: format!("#{}", tag.tag),
                    detail: format!(
                        "{} {}",
                        tag.count,
                        if tag.count == 1 { "nota" } else { "notas" }
                    ),
                    insert: format!("#{}", tag.tag),
                });
                if items.len() == limit {
                    break;
                }
            }
        }
    }
    items
}

/// Builds completion items for a trigger, filtering by `query`.
pub fn build_items(
    index: Option<&Index>,
    kind: CompletionKind,
    query: &str,
    limit: usize,
) -> Vec<CompletionItem> {
    let data = index.map(CompletionData::from_index).unwrap_or_default();
    items_from_data(&data, kind, query, limit)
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

    #[test]
    fn detects_wiki_link_after_accented_text() {
        let text = "Árvore [[notação";
        let (kind, start, query) = detect_trigger(text, text.chars().count()).unwrap();
        assert_eq!(kind, CompletionKind::WikiLink);
        assert_eq!(start, 7); // "Árvore " has seven characters
        assert_eq!(query, "notação");
    }

    #[test]
    fn detects_tag_after_accented_text() {
        let text = "café #ideia";
        let (kind, start, query) = detect_trigger(text, text.chars().count()).unwrap();
        assert_eq!(kind, CompletionKind::Tag);
        assert_eq!(start, 5); // "café " has five characters
        assert_eq!(query, "ideia");
    }

    #[test]
    fn maps_char_offsets_to_bytes_with_multibyte_text() {
        assert_eq!(byte_index_of_char("áéx", 0), Some(0));
        assert_eq!(byte_index_of_char("áéx", 1), Some(2));
        assert_eq!(byte_index_of_char("áéx", 2), Some(4));
        assert_eq!(byte_index_of_char("áéx", 3), Some(5));
        assert_eq!(byte_index_of_char("áéx", 4), None);
    }

    #[test]
    fn cached_data_keeps_only_the_best_limit() {
        fn note(title: &str, rel: &str) -> CachedNote {
            CachedNote {
                title: title.to_string(),
                rel: rel.to_string(),
                lower_title: title.to_lowercase(),
                lower_rel: rel.to_lowercase(),
                folder: "Raiz do vault".to_string(),
            }
        }
        let data = CompletionData {
            notes: vec![
                note("Zebra", "z.md"),
                note("Árvore", "a.md"),
                note("outro", "b.md"),
                note("árvore nova", "c.md"),
            ],
            tags: vec![],
        };
        let items = items_from_data(&data, CompletionKind::WikiLink, "árv", 2);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "Árvore");
        assert_eq!(items[1].label, "árvore nova");
        assert_eq!(items[0].insert, "[[Árvore]]");
    }
}
