//! Editor Architecture & Markdown Experience (ETAPA 8)
//!
//! This module defines the architectural layout and separation for the editor subsystem:
//! - Domain models for editor state and markdown rendering
//! - Application-level caching (`ReaderCache`) and editor management
//! - Edit session state management (`EditSession`)
//! - Clean separation between UI rendering (egui widgets) and core parsing/domain logic.

pub mod domain {
    //! Domain models for the editor and markdown view.
    pub use nexus_core::markdown::{InlineSpan, InlineStyle, LinkTarget, MdBlock};
}

pub mod completion;
pub mod session;
pub mod sync;

pub mod application {
    //! Application layer services for the editor (caching, state coordination).
    use nexus_core::markdown::{self, InlineSpan, MdBlock, TableAlignment};
    use std::collections::HashMap;
    use std::rc::Rc;

    /// Parsed reader blocks cache, keyed by note path and text digest.
    /// Moved from UI layer (nexus-ui/src/app.rs) to application layer for clean separation.
    ///
    /// Inline spans and table alignments are cached under the same digest: the
    /// reader renders every frame, so reparsing every line of every block was
    /// the most expensive work done while simply scrolling a note.
    #[derive(Default)]
    pub struct ReaderCache {
        rel: String,
        digest: u64,
        blocks: Rc<Vec<(usize, MdBlock)>>,
        alignments: Rc<Vec<Vec<TableAlignment>>>,
        inline: HashMap<(bool, u64), Rc<Vec<InlineSpan>>>,
    }

    impl ReaderCache {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn blocks(&mut self, rel: &str, text: &str) -> Rc<Vec<(usize, MdBlock)>> {
            let digest = digest_of(text);
            if self.rel != rel || self.digest != digest {
                let (_, end) = markdown::parse_frontmatter(text);
                let blocks = markdown::parse_blocks(text, end);
                self.alignments = Rc::new(markdown::table_alignments(text, &blocks));
                self.blocks = Rc::new(blocks);
                self.rel = rel.to_string();
                self.digest = digest;
                self.inline.clear();
            }
            Rc::clone(&self.blocks)
        }

        /// Inline spans for a text fragment, parsed at most once per digest.
        pub fn spans(&mut self, block_text: &str) -> Rc<Vec<InlineSpan>> {
            self.spans_with(block_text, false)
        }

        /// Same as [`Self::spans`] but keeps the task-item marker handling.
        pub fn task_spans(&mut self, block_text: &str) -> Rc<Vec<InlineSpan>> {
            self.spans_with(block_text, true)
        }

        fn spans_with(&mut self, block_text: &str, task: bool) -> Rc<Vec<InlineSpan>> {
            let key = (task, digest_of(block_text));
            if let Some(spans) = self.inline.get(&key) {
                return Rc::clone(spans);
            }
            let spans = Rc::new(if task {
                markdown::parse_task_inline(block_text)
            } else {
                markdown::parse_inline(block_text)
            });
            self.inline.insert(key, Rc::clone(&spans));
            spans
        }

        /// Table alignments by block index (empty for non-table blocks).
        pub fn alignments(&self) -> &[Vec<TableAlignment>] {
            &self.alignments
        }
    }

    fn digest_of(text: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reuses_spans_for_repeated_fragments() {
            let mut cache = ReaderCache::new();
            cache.blocks("nota.md", "# Título\n\ncorpo **negrito**");
            let first = cache.spans("corpo **negrito**");
            let again = cache.spans("corpo **negrito**");
            assert!(Rc::ptr_eq(&first, &again));
            assert!(first.iter().any(|span| span.style.bold));
        }

        #[test]
        fn invalidates_spans_when_the_note_changes() {
            let mut cache = ReaderCache::new();
            cache.blocks("nota.md", "corpo");
            let first = cache.spans("corpo");
            cache.blocks("nota.md", "outro corpo");
            let again = cache.spans("corpo");
            assert!(!Rc::ptr_eq(&first, &again));
        }

        #[test]
        fn task_spans_are_cached_separately_from_plain_spans() {
            let mut cache = ReaderCache::new();
            cache.blocks("nota.md", "- [ ] tarefa");
            let plain = cache.spans("- [ ] tarefa");
            let task = cache.task_spans("- [ ] tarefa");
            assert!(!Rc::ptr_eq(&plain, &task));
            assert!(Rc::ptr_eq(&task, &cache.task_spans("- [ ] tarefa")));
        }
    }
}

pub mod ui {
    //! UI layer re-exports for editor components.
    // Editor UI rendering remains in nexus-ui/src/ui/editor.rs, utilizing nexus-core and application services.
}
