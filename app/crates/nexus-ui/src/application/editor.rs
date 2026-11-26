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
    use nexus_core::markdown::{self, MdBlock};
    use std::rc::Rc;

    /// Parsed reader blocks cache, keyed by note path and text digest.
    /// Moved from UI layer (nexus-ui/src/app.rs) to application layer for clean separation.
    #[derive(Default)]
    pub struct ReaderCache {
        rel: String,
        digest: u64,
        blocks: Rc<Vec<(usize, MdBlock)>>,
    }

    impl ReaderCache {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn blocks(&mut self, rel: &str, text: &str) -> Rc<Vec<(usize, MdBlock)>> {
            let digest = digest_of(text);
            if self.rel != rel || self.digest != digest {
                let (_, end) = markdown::parse_frontmatter(text);
                self.blocks = Rc::new(markdown::parse_blocks(text, end));
                self.rel = rel.to_string();
                self.digest = digest;
            }
            Rc::clone(&self.blocks)
        }
    }

    fn digest_of(text: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
    }
}

pub mod ui {
    //! UI layer re-exports for editor components.
    // Editor UI rendering remains in nexus-ui/src/ui/editor.rs, utilizing nexus-core and application services.
}
