use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub use nexus_core::theme_types::{accent_count, ThemeMode};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

impl Default for WorkspaceState {
    fn default() -> Self {
        Self {
            last_note: None,
            expanded: Vec::new(),
            favorites: Vec::new(),
            recent_notes: Vec::new(),
            sidebar: "files".to_string(),
            left_open: true,
            right_open: true,
            read_mode: false,
        }
    }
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
            theme: ThemeMode::Light,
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
        if settings.accent >= accent_count() {
            settings.accent = 0;
        }
        settings
    }

    /// Saves settings atomically. Errors are returned so callers can surface
    /// them instead of silently believing preferences were persisted.
    pub fn save(&self) -> std::io::Result<()> {
        let path = settings_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(tmp, path)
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
        if let Err(err) = self.save() {
            eprintln!("NEXUS: falha ao salvar configurações: {err}");
        }
    }

    pub fn workspace(&self, root: &Path) -> WorkspaceState {
        self.vaults
            .get(&root.to_string_lossy().to_string())
            .cloned()
            .unwrap_or_default()
    }
}

pub fn now_secs() -> u64 {
    nexus_core::clock::now_secs()
}

/// Display timestamp in the machine's timezone.
pub fn format_timestamp(seconds: u64) -> String {
    nexus_core::clock::timestamp(seconds)
}

pub fn mtime_of(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

// Trait implementation for SettingsRepository
use crate::SettingsRepository;

impl SettingsRepository for Settings {
    fn save(&self) {
        if let Err(err) = Settings::save(self) {
            eprintln!("NEXUS: falha ao salvar configurações: {err}");
        }
    }
    fn touch_recent(&mut self, root: &Path) {
        Settings::touch_recent(self, root);
    }
    fn forget_recent(&mut self, root: &Path) {
        Settings::forget_recent(self, root);
    }
    fn workspace(&self, root: &Path) -> WorkspaceState {
        Settings::workspace(self, root)
    }
    fn theme(&self) -> ThemeMode {
        self.theme
    }
    fn accent(&self) -> usize {
        self.accent
    }
    fn font_size(&self) -> f32 {
        self.font_size
    }
    fn reading_size(&self) -> f32 {
        self.reading_size
    }
    fn autosave_ms(&self) -> u64 {
        self.autosave_ms
    }
    fn last_vault(&self) -> Option<&str> {
        self.last_vault.as_deref()
    }
    fn recent_vaults(&self) -> &[String] {
        &self.recent_vaults
    }
    fn onboarding_seen(&self) -> bool {
        self.onboarding_seen
    }
    fn set_theme(&mut self, theme: ThemeMode) {
        self.theme = theme;
    }
    fn set_accent(&mut self, accent: usize) {
        self.accent = accent;
    }
    fn set_font_size(&mut self, size: f32) {
        self.font_size = size;
    }
    fn set_reading_size(&mut self, size: f32) {
        self.reading_size = size;
    }
    fn set_autosave_ms(&mut self, ms: u64) {
        self.autosave_ms = ms;
    }
    fn set_last_vault(&mut self, vault: Option<String>) {
        self.last_vault = vault;
    }
    fn set_onboarding_seen(&mut self, seen: bool) {
        self.onboarding_seen = seen;
    }
}

impl SettingsRepository for Box<dyn SettingsRepository> {
    fn save(&self) {
        (**self).save();
    }
    fn touch_recent(&mut self, root: &Path) {
        (**self).touch_recent(root);
    }
    fn forget_recent(&mut self, root: &Path) {
        (**self).forget_recent(root);
    }
    fn workspace(&self, root: &Path) -> WorkspaceState {
        (**self).workspace(root)
    }
    fn theme(&self) -> ThemeMode {
        (**self).theme()
    }
    fn accent(&self) -> usize {
        (**self).accent()
    }
    fn font_size(&self) -> f32 {
        (**self).font_size()
    }
    fn reading_size(&self) -> f32 {
        (**self).reading_size()
    }
    fn autosave_ms(&self) -> u64 {
        (**self).autosave_ms()
    }
    fn last_vault(&self) -> Option<&str> {
        (**self).last_vault()
    }
    fn recent_vaults(&self) -> &[String] {
        (**self).recent_vaults()
    }
    fn onboarding_seen(&self) -> bool {
        (**self).onboarding_seen()
    }
    fn set_theme(&mut self, theme: ThemeMode) {
        (**self).set_theme(theme);
    }
    fn set_accent(&mut self, accent: usize) {
        (**self).set_accent(accent);
    }
    fn set_font_size(&mut self, size: f32) {
        (**self).set_font_size(size);
    }
    fn set_reading_size(&mut self, size: f32) {
        (**self).set_reading_size(size);
    }
    fn set_autosave_ms(&mut self, ms: u64) {
        (**self).set_autosave_ms(ms);
    }
    fn set_last_vault(&mut self, vault: Option<String>) {
        (**self).set_last_vault(vault);
    }
    fn set_onboarding_seen(&mut self, seen: bool) {
        (**self).set_onboarding_seen(seen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trait_check_settings_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Settings>();
    }

    #[test]
    fn trait_check_workspacestate_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<WorkspaceState>();
    }

    #[test]
    fn new_workspaces_start_with_both_panels_open() {
        let workspace = WorkspaceState::default();
        assert!(workspace.left_open);
        assert!(workspace.right_open);
        assert_eq!(workspace.sidebar, "files");
    }

    #[test]
    fn new_settings_use_the_light_theme() {
        assert_eq!(Settings::default().theme, ThemeMode::Light);
    }

    #[test]
    fn trait_check_dyn_settings_repo_send_sync() {
        // Box<dyn SettingsRepository> must be Send + Sync
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Box<dyn crate::repository::SettingsRepository>>();
    }
}
