use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceState {
    pub last_note: Option<String>,
    pub expanded: Vec<String>,
    pub favorites: Vec<String>,
    pub recent_notes: Vec<String>,
    pub sidebar: String,
    pub left_open: bool,
    pub right_open: bool,
    pub read_mode: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub accent: usize,
    pub font_size: f32,
    pub reading_size: f32,
    pub autosave_ms: u64,
    pub last_vault: Option<String>,
    pub recent_vaults: Vec<String>,
    pub vaults: BTreeMap<String, WorkspaceState>,
    pub onboarding_seen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            accent: 0,
            font_size: 15.0,
            reading_size: 16.5,
            autosave_ms: 900,
            last_vault: None,
            recent_vaults: Vec::new(),
            vaults: BTreeMap::new(),
            onboarding_seen: false,
        }
    }
}

fn write_probe(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-probe");
    let ok = fs::write(&probe, b"ok").is_ok();
    let _ = fs::remove_file(probe);
    ok
}

/// The application state lives outside the vault, so notes stay portable.
/// Resolved once: the probe touches the disk, and callers run per frame.
pub fn data_dir() -> PathBuf {
    static DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DATA_DIR
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Some(d) = dirs::data_dir() {
                candidates.push(d.join("nexus"));
            }
            if let Some(d) = dirs::cache_dir() {
                candidates.push(d.join("nexus"));
            }
            candidates.push(std::env::temp_dir().join("nexus-data"));
            for candidate in candidates {
                if write_probe(&candidate) {
                    return candidate;
                }
            }
            std::env::temp_dir().join("nexus-data")
        })
        .clone()
}

pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        let path = settings_path();
        let mut settings: Self = match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        // Clamp accent index to valid range
        if settings.accent >= crate::theme::ACCENTS.len() {
            settings.accent = 0;
        }
        settings
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(tmp, path);
            }
        }
    }

    pub fn touch_recent(&mut self, root: &Path) {
        let key = root.to_string_lossy().to_string();
        self.last_vault = Some(key.clone());
        self.recent_vaults.retain(|p| p != &key);
        self.recent_vaults.insert(0, key);
        self.recent_vaults.truncate(10);
    }

    pub fn forget_recent(&mut self, root: &Path) {
        let key = root.to_string_lossy().to_string();
        self.recent_vaults.retain(|p| p != &key);
        if self.last_vault.as_deref() == Some(key.as_str()) {
            self.last_vault = None;
        }
        self.vaults.remove(&key);
        self.save();
    }

    pub fn workspace(&self, root: &Path) -> WorkspaceState {
        self.vaults
            .get(&root.to_string_lossy().to_string())
            .cloned()
            .unwrap_or_default()
    }
}

pub fn now_secs() -> u64 {
    crate::clock::now_secs()
}

/// Display timestamp in the machine's timezone.
pub fn format_timestamp(seconds: u64) -> String {
    crate::clock::timestamp(seconds)
}

pub fn mtime_of(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}
