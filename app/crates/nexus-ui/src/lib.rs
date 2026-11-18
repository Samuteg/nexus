//! UI components for NEXUS: egui-based widgets and panels.

pub mod app;
pub mod icons;
pub mod theme;
pub mod ui;

// Re-export workspace crates for easy access
pub use nexus_core::{clock, markdown, theme_types};
pub use nexus_storage::{index, save_queue, settings, vault};
