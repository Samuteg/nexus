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
    /// Folder (single segment, inside the vault) of the daily note.
    pub daily_folder: String,
    /// Folder (single segment) scanned for note templates.
    pub templates_folder: String,
    /// Optional template rel used when a daily note is created.
    pub daily_template: Option<String>,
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
            daily_folder: "Diário".to_string(),
            templates_folder: "Templates".to_string(),
            daily_template: None,
        }
    }
}

/// A folder configured by hand must stay a single safe path segment inside
/// the vault: trimmed, non-empty, no separators and no `..` anywhere.
/// Returns the trimmed value, or `None` when the input must be rejected.
pub fn valid_folder_segment(input: &str) -> Option<String> {
    let trimmed = input.trim();
    let valid = !trimmed.is_empty()
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains("..")
        && !trimmed.starts_with('/');
    if valid {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Same rule with a fallback: a value that arrives invalid (from a hand-edited
/// JSON or a mistyped field) falls back to the given default instead of ever
/// letting the daily note escape the vault.
pub fn normalize_folder_segment(input: &str, fallback: &str) -> String {
    valid_folder_segment(input).unwrap_or_else(|| fallback.to_string())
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
        // A hand-edited settings.json must never move the daily note outside
        // the vault: an invalid folder falls back to the default.
        settings.daily_folder = normalize_folder_segment(&settings.daily_folder, "Diário");
        settings.templates_folder =
            normalize_folder_segment(&settings.templates_folder, "Templates");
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
    fn daily_folder(&self) -> &str {
        &self.daily_folder
    }
    fn templates_folder(&self) -> &str {
        &self.templates_folder
    }
    fn daily_template(&self) -> Option<&str> {
        self.daily_template.as_deref()
    }
    fn set_daily_folder(&mut self, folder: String) {
        let fallback = self.daily_folder.clone();
        self.daily_folder = normalize_folder_segment(&folder, &fallback);
    }
    fn set_templates_folder(&mut self, folder: String) {
        let fallback = self.templates_folder.clone();
        self.templates_folder = normalize_folder_segment(&folder, &fallback);
    }
    fn set_daily_template(&mut self, rel: Option<String>) {
        self.daily_template = rel;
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
    fn daily_folder(&self) -> &str {
        (**self).daily_folder()
    }
    fn templates_folder(&self) -> &str {
        (**self).templates_folder()
    }
    fn daily_template(&self) -> Option<&str> {
        (**self).daily_template()
    }
    fn set_daily_folder(&mut self, folder: String) {
        (**self).set_daily_folder(folder);
    }
    fn set_templates_folder(&mut self, folder: String) {
        (**self).set_templates_folder(folder);
    }
    fn set_daily_template(&mut self, rel: Option<String>) {
        (**self).set_daily_template(rel);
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

    #[test]
    fn new_settings_default_to_diario_and_templates_folders() {
        let settings = Settings::default();
        assert_eq!(settings.daily_folder, "Diário");
        assert_eq!(settings.templates_folder, "Templates");
        assert_eq!(settings.daily_template, None);
    }

    #[test]
    fn legacy_json_without_the_new_fields_loads_with_defaults() {
        // A settings.json written before the daily/template settings existed.
        let legacy = r#"{
            "theme": "light",
            "accent": 0,
            "font_size": 15.0,
            "reading_size": 16.5,
            "autosave_ms": 900,
            "last_vault": null,
            "recent_vaults": [],
            "vaults": {},
            "onboarding_seen": true
        }"#;
        let settings: Settings = serde_json::from_str(legacy).unwrap();
        assert_eq!(settings.daily_folder, "Diário");
        assert_eq!(settings.templates_folder, "Templates");
        assert_eq!(settings.daily_template, None);
        assert!(settings.onboarding_seen);
    }

    #[test]
    fn valid_folder_segment_trims_and_accepts_simple_names() {
        assert_eq!(
            valid_folder_segment("  Meu Diário  "),
            Some("Meu Diário".to_string())
        );
        assert_eq!(valid_folder_segment("Templates"), Some("Templates".into()));
    }

    #[test]
    fn invalid_folder_segment_falls_back_to_default() {
        for bad in [
            "",
            "   ",
            "..",
            "../x",
            "/abs",
            "a/b",
            "a\\b",
            "pasta..aninhada",
        ] {
            assert_eq!(
                normalize_folder_segment(bad, "Diário"),
                "Diário",
                "entrada inválida: {bad:?}"
            );
        }
    }
}
