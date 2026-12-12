//! Conflict Resolution Use Case.
//!
//! Handles three-way merge conflicts that occur during save operations.
//! Coordinates between the editor session and user interaction for resolution.
//!
//! Moved to `nexus-service` in F1/B5 (change of address, not of behavior).
//!
//! # Resolution Strategies
//!
//! - **Local**: Use the user's pending changes (losing external modifications)
//! - **External**: Use the disk version (losing local changes)
//! - **Merged**: Three-way merge of both branches

use crate::editor_session::ConflictContext;

/// Resolution strategy chosen by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionChoice {
    /// Keep local changes, overwrite disk
    Local,
    /// Use external (disk) version, discard local
    External,
    /// Perform three-way merge
    Merged,
}

/// Result of conflict resolution.
#[derive(Debug, Clone)]
pub struct ResolutionResult {
    /// The resolved text to use
    pub resolved_text: String,
    /// The chosen resolution strategy
    pub choice: ResolutionChoice,
}

/// Use case: Resolve a save-time conflict via three-way merge.
///
/// Coordinates between detecting the conflict, presenting options to the user,
/// and applying the resolution to restore save consistency.
pub struct ConflictResolver {
    _marker: std::marker::PhantomData<()>,
}

impl ConflictResolver {
    /// Creates a new ConflictResolver instance.
    pub fn new() -> Self {
        Self {
            _marker: std::marker::PhantomData,
        }
    }

    /// Prompts user with conflict details.
    ///
    /// Returns the conflict information for UI presentation.
    pub fn prompt_user(&self, ctx: &ConflictContext) -> ConflictResolutionPrompt {
        ConflictResolutionPrompt {
            rel: ctx.rel.clone(),
            base_text: ctx.merge_base().to_string(),
            local_text: ctx.local_text.clone(),
            external_text: ctx.disk_text.clone(),
            base_lines: ctx.merge_base().lines().count(),
            local_lines: ctx.local_text.lines().count(),
            external_lines: ctx.disk_text.lines().count(),
        }
    }

    /// Resolves using only local (user's pending) changes.
    ///
    /// Used when the user wants to keep their work and overwrite external changes.
    pub fn resolve_with_local(&self, ctx: &ConflictContext) -> ResolutionResult {
        ResolutionResult {
            resolved_text: ctx.local_text.clone(),
            choice: ResolutionChoice::Local,
        }
    }

    /// Resolves using external (disk) version.
    ///
    /// Used when the user wants to discard local changes and keep the external version.
    pub fn resolve_with_external(&self, ctx: &ConflictContext) -> ResolutionResult {
        ResolutionResult {
            resolved_text: ctx.disk_text.clone(),
            choice: ResolutionChoice::External,
        }
    }

    /// Performs three-way merge of local and external changes.
    ///
    /// Uses the merge base (saved_text or recovery_text) as the common ancestor.
    /// Lines changed in only one branch are kept; conflicting lines are marked.
    pub fn resolve_three_way(&self, ctx: &ConflictContext) -> ResolutionResult {
        let base = ctx.merge_base();
        let merged = three_way_merge(base, &ctx.local_text, &ctx.disk_text);
        ResolutionResult {
            resolved_text: merged,
            choice: ResolutionChoice::Merged,
        }
    }

    /// Applies the resolution to a conflict context.
    ///
    /// Returns the resolved text and whether to clear conflict state.
    pub fn apply_resolution(
        &self,
        ctx: &ConflictContext,
        choice: ResolutionChoice,
    ) -> ResolutionResult {
        match choice {
            ResolutionChoice::Local => self.resolve_with_local(ctx),
            ResolutionChoice::External => self.resolve_with_external(ctx),
            ResolutionChoice::Merged => self.resolve_three_way(ctx),
        }
    }
}

impl Default for ConflictResolver {
    fn default() -> Self {
        Self::new()
    }
}

/// Information for presenting conflict resolution to the user.
pub struct ConflictResolutionPrompt {
    pub rel: String,
    pub base_text: String,
    pub local_text: String,
    pub external_text: String,
    pub base_lines: usize,
    pub local_lines: usize,
    pub external_lines: usize,
}

impl ConflictResolutionPrompt {
    /// Returns the difference in lines between local and base.
    pub fn local_changes(&self) -> usize {
        self.local_lines.abs_diff(self.base_lines)
    }

    /// Returns the difference in lines between external and base.
    pub fn external_changes(&self) -> usize {
        self.external_lines.abs_diff(self.base_lines)
    }

    /// Returns true if there are overlapping changes.
    pub fn has_conflict(&self) -> bool {
        self.local_changes() > 0 && self.external_changes() > 0
    }
}

/// Performs a simple three-way merge.
///
/// Uses the merge base as the common ancestor. If both local and external
/// have changes relative to base, produces a merge with conflict markers.
fn three_way_merge(base: &str, local: &str, external: &str) -> String {
    // Quick path: if local and external are the same, return either
    if local == external {
        return local.to_string();
    }

    // Quick path: if only one side has changes, return that side
    if base == external && base != local {
        return local.to_string();
    }
    if base == local && base != external {
        return external.to_string();
    }

    // If base is empty, both have changes - mark as conflict
    if base.is_empty() {
        if local == external {
            return local.to_string();
        }
        return format!(
            "<<<<<<< LOCAL\n{}\n=======\n{}\n>>>>>>> EXTERNAL",
            local, external
        );
    }

    // Compare line by line
    let base_lines: Vec<&str> = base.lines().collect();
    let local_lines: Vec<&str> = local.lines().collect();
    let external_lines: Vec<&str> = external.lines().collect();

    let mut result = String::new();
    let mut b_idx = 0;
    let mut l_idx = 0;
    let mut e_idx = 0;

    while b_idx < base_lines.len() || l_idx < local_lines.len() || e_idx < external_lines.len() {
        let curr_base = base_lines.get(b_idx);
        let curr_local = local_lines.get(l_idx);
        let curr_external = external_lines.get(e_idx);

        match (curr_base, curr_local, curr_external) {
            // All three agree - output the line
            (Some(&bl), Some(&ll), Some(&el)) if bl == ll && ll == el => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(bl);
                b_idx += 1;
                l_idx += 1;
                e_idx += 1;
            }
            // Base and local agree, external differs
            (Some(&bl), Some(&ll), Some(&el)) if bl == ll => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(el);
                b_idx += 1;
                l_idx += 1;
                e_idx += 1;
            }
            // Base and external agree: this is a local-only change, so keep
            // the local line. The previous implementation pushed `el` here,
            // silently dropping every local-only edit in a mixed merge.
            (Some(&bl), Some(&ll), Some(&el)) if bl == el => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(ll);
                b_idx += 1;
                l_idx += 1;
                e_idx += 1;
            }
            // Both sides made the same change - no conflict
            (Some(&_bl), Some(&ll), Some(&el)) if ll == el => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(ll);
                b_idx += 1;
                l_idx += 1;
                e_idx += 1;
            }
            // Conflict: both sides changed differently
            (Some(&bl), Some(&ll), Some(&el)) if bl != ll && bl != el && ll != el => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str("<<<<<<< LOCAL");
                result.push('\n');
                result.push_str(ll);
                result.push_str("\n=======");
                result.push('\n');
                result.push_str(el);
                result.push_str("\n>>>>>>> EXTERNAL");
                l_idx += 1;
                e_idx += 1;
            }
            // End of base, remaining local lines
            (None, Some(&ll), Some(_)) => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(ll);
                l_idx += 1;
            }
            // End of base, only local remains
            (None, Some(&ll), None) => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(ll);
                l_idx += 1;
            }
            // End of base, only external remains
            (None, None, Some(&el)) => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(el);
                e_idx += 1;
            }
            // Handle remaining differences when lengths differ
            (Some(_), Some(&ll), None) if l_idx < local_lines.len() => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(ll);
                l_idx += 1;
            }
            (Some(_), None, Some(&el)) if e_idx < external_lines.len() => {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str(el);
                e_idx += 1;
            }
            // Default: advance whichever has remaining content
            _ => {
                if l_idx < local_lines.len() {
                    if !result.is_empty() {
                        result.push('\n');
                    }
                    result.push_str(local_lines[l_idx]);
                    l_idx += 1;
                } else if e_idx < external_lines.len() {
                    if !result.is_empty() {
                        result.push('\n');
                    }
                    result.push_str(external_lines[e_idx]);
                    e_idx += 1;
                } else if b_idx < base_lines.len() {
                    b_idx += 1;
                }
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_conflict_resolver_new() {
        let _resolver = ConflictResolver::new();
        // Should compile and run
    }

    #[test]
    fn test_resolve_with_local() {
        let ctx = ConflictContext {
            rel: "test.md".to_string(),
            local_text: "local content".to_string(),
            saved_text: "base content".to_string(),
            disk_text: "external content".to_string(),
            disk_mtime: std::time::SystemTime::UNIX_EPOCH,
            local_mtime: None,
            recovery_text: None,
        };

        let resolver = ConflictResolver::new();
        let result = resolver.resolve_with_local(&ctx);
        assert_eq!(result.resolved_text, "local content");
        assert_eq!(result.choice, ResolutionChoice::Local);
    }

    #[test]
    fn test_resolve_with_external() {
        let ctx = ConflictContext {
            rel: "test.md".to_string(),
            local_text: "local content".to_string(),
            saved_text: "base content".to_string(),
            disk_text: "external content".to_string(),
            disk_mtime: std::time::SystemTime::UNIX_EPOCH,
            local_mtime: None,
            recovery_text: None,
        };

        let resolver = ConflictResolver::new();
        let result = resolver.resolve_with_external(&ctx);
        assert_eq!(result.resolved_text, "external content");
        assert_eq!(result.choice, ResolutionChoice::External);
    }

    #[test]
    fn test_three_way_merge_no_conflict() {
        let base = "line1\nline2\nline3";
        let local = "line1\nline2 NEW\nline3";
        let external = "line1\nline2\nline3";

        let merged = three_way_merge(base, local, external);
        // Local modified, external same as base -> should return local
        assert!(merged.contains("NEW"));
    }

    #[test]
    fn test_three_way_merge_keeps_local_only_lines_in_mixed_merge() {
        // Neither side matches the whole text, so the line-by-line path runs.
        let base = "a\nb\nc\nd";
        let local = "a\nB-local\nc\nD-local";
        let external = "A-external\nb\nc\nd";

        let merged = three_way_merge(base, local, external);
        assert_eq!(merged, "A-external\nB-local\nc\nD-local");
    }

    #[test]
    fn test_three_way_merge_same_sides() {
        let base = "line1\nline2";
        let local = "line1\nline2 NEW";
        let external = "line1\nline2 NEW";

        let merged = three_way_merge(base, local, external);
        assert_eq!(merged, local);
    }

    #[test]
    fn test_merge_base_uses_recovery_text() {
        let ctx = ConflictContext {
            rel: "test.md".to_string(),
            local_text: "local".to_string(),
            saved_text: "saved".to_string(),
            disk_text: "disk".to_string(),
            disk_mtime: std::time::SystemTime::UNIX_EPOCH,
            local_mtime: None,
            recovery_text: Some("recovery".to_string()),
        };

        assert_eq!(ctx.merge_base(), "recovery");
    }

    #[test]
    fn test_prompt_user_creates_valid_prompt() {
        // Create a scenario with line count differences to show conflict
        let ctx = ConflictContext {
            rel: "test.md".to_string(),
            local_text: "line1\nline2\nNEW LINE LOCAL".to_string(), // 3 lines
            saved_text: "line1\nline2".to_string(),                 // 2 lines (base)
            disk_text: "line1\nEXTERNAL LINE\nline2".to_string(),   // 3 lines
            disk_mtime: std::time::SystemTime::UNIX_EPOCH,
            local_mtime: None,
            recovery_text: None,
        };

        let resolver = ConflictResolver::new();
        let prompt = resolver.prompt_user(&ctx);

        assert_eq!(prompt.rel, "test.md");
        assert_eq!(prompt.local_text, "line1\nline2\nNEW LINE LOCAL");
        assert_eq!(prompt.external_text, "line1\nEXTERNAL LINE\nline2");
        // Local modified 1 line from base, external modified 1 line from base
        assert!(
            prompt.has_conflict(),
            "Should detect conflict when both sides differ from base"
        );
    }

    #[test]
    fn test_three_way_merge_empty_base() {
        let base = "";
        let local = "local content";
        let external = "external content";

        let merged = three_way_merge(base, local, external);
        assert!(merged.contains("<<<<<<< LOCAL"));
        assert!(merged.contains(">>>>>>> EXTERNAL"));
    }
}
