//! Theme-related types and constants for NEXUS core.
//!
//! Pure Rust, no UI dependencies.

use serde::{Deserialize, Serialize};

/// Supported theme modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
}

/// Accent color definitions: (name, RGB).
/// Used by both core (validation) and UI (rendering).
pub const ACCENTS: [(&str, u32, u32, u32); 4] = [
    ("Violeta", 0x8b, 0x7c, 0xf6),
    ("Azul", 0x5b, 0x9d, 0xff),
    ("Verde-água", 0x2d, 0xd4, 0xbf),
    ("Rosa", 0xf4, 0x72, 0xb6),
];

/// Returns the number of available accents.
pub fn accent_count() -> usize {
    ACCENTS.len()
}
