//! Settings e estado de workspace (spec F4 §3.6) — sem toolkit.
//!
//! O dono do arquivo continua sendo `nexus-storage::settings`: o mesmo
//! `Settings`, o mesmo `settings.json` em `data_dir()` e a mesma escrita
//! atômica (`json.tmp` + rename). O serviço guarda uma cópia viva carregada no
//! `new()` para responder `workspace_state`/`recent_notes` sem reler disco a
//! cada chamada, e move o arquivo quando o frontend diz que mudou.
//!
//! `WorkspaceState` é o formato que o egui já persiste por vault
//! (`last_note`, `expanded`, `favorites`, `recent_notes`, `sidebar`,
//! `left_open`, `right_open`, `read_mode`); nada aqui inventa campos.

use crate::service::{EditorService, ServiceError};
use nexus_storage::settings::{self, Settings, WorkspaceState};
use std::path::{Path, PathBuf};

/// Carrega as settings do perfil padrão (mesma chamada do egui).
pub fn load_settings() -> Settings {
    Settings::load()
}

impl EditorService {
    /// Cópia viva das settings carregadas na abertura.
    pub fn settings(&self) -> &Settings {
        self.settings_ref()
    }

    /// Persiste as settings no `settings.json` do serviço.
    ///
    /// Assinatura com `&mut self` (a spec propõe `&self`): o serviço mantém a
    /// cópia viva, e `toggle_favorite`/`push_recent`/`workspace_state` precisam
    /// enxergar o que acabou de ser salvo. O arquivo e o JSON são idênticos aos
    /// que `nexus_storage::Settings::save` grava.
    pub fn save_settings(&mut self, s: &Settings) -> Result<(), ServiceError> {
        self.settings_mut().clone_from(s);
        self.persist_settings()
    }

    /// Estado de workspace do vault (`settings.vaults[<root>]`), default vazio.
    pub fn workspace_state(&self, vault_root: &Path) -> WorkspaceState {
        self.settings_ref().workspace(vault_root)
    }

    /// Guarda o estado de workspace do vault e persiste.
    pub fn remember_workspace(
        &mut self,
        vault_root: &Path,
        state: &WorkspaceState,
    ) -> Result<(), ServiceError> {
        let key = vault_root.to_string_lossy().to_string();
        self.settings_mut().vaults.insert(key, state.clone());
        self.persist_settings()
    }

    /// Alterna o favorito do vault aberto e devolve a lista nova, ordenada
    /// como o egui (só ao inserir) e já persistida.
    pub fn toggle_favorite(&mut self, rel: &str) -> Vec<String> {
        let ws = self.workspace_entry();
        if let Some(pos) = ws.favorites.iter().position(|f| f == rel) {
            ws.favorites.remove(pos);
        } else {
            ws.favorites.push(rel.to_string());
            ws.favorites.sort();
        }
        let list = ws.favorites.clone();
        self.persist_workspace_best_effort();
        list
    }

    /// Notas recentes do vault aberto (mais recente primeiro).
    pub fn recent_notes(&self) -> Vec<String> {
        let key = self.vault().root.to_string_lossy().to_string();
        self.settings_ref()
            .vaults
            .get(&key)
            .map(|ws| ws.recent_notes.clone())
            .unwrap_or_default()
    }

    /// Move `rel` para o topo das recentes do vault aberto (máximo 12, sem
    /// duplicata) e persiste.
    pub fn push_recent(&mut self, rel: &str) {
        let ws = self.workspace_entry();
        ws.recent_notes.retain(|r| r != rel);
        ws.recent_notes.insert(0, rel.to_string());
        ws.recent_notes.truncate(12);
        self.persist_workspace_best_effort();
    }

    // ------------------------------------------------------------ internos

    pub(crate) fn persist_settings(&self) -> Result<(), ServiceError> {
        persist_at(&self.settings_file(), self.settings_ref())
    }

    pub(crate) fn persist_workspace_best_effort(&self) {
        if let Err(err) = self.persist_settings() {
            // Workspace é conveniência: uma falha de escrita não deve derrubar
            // a operação de vault que já deu certo no disco.
            eprintln!("NEXUS: falha ao salvar workspace: {err:?}");
        }
    }

    /// Workspace do vault aberto (cria o default na primeira escrita).
    pub(crate) fn workspace_entry(&mut self) -> &mut WorkspaceState {
        let key = self.vault().root.to_string_lossy().to_string();
        self.settings_mut().vaults.entry(key).or_default()
    }

    /// Marca `rel` como expandido na sidebar do vault aberto.
    #[allow(dead_code)] // consumido pelas operações de vault (§3.3)
    pub(crate) fn workspace_expand(&mut self, rel: &str) {
        if rel.is_empty() {
            return;
        }
        let ws = self.workspace_entry();
        if !ws.expanded.iter().any(|e| e == rel) {
            ws.expanded.push(rel.to_string());
            ws.expanded.sort();
        }
        self.persist_workspace_best_effort();
    }

    /// Reescreve os caminhos guardados no workspace do vault aberto:
    /// `Some(new)` devolve o novo prefixo (rename/move), `None` remove
    /// (lixeira). Cobre favoritos, recentes, expandidos e `last_note`.
    #[allow(dead_code)] // consumido pelas operações de vault (§3.3)
    pub(crate) fn rewrite_workspace_paths(&mut self, old: &str, new: Option<&str>) {
        let ws = self.workspace_entry();
        let map = |path: &str| -> Option<String> {
            if path == old {
                new.map(str::to_string)
            } else if let Some(rest) = path.strip_prefix(&format!("{old}/")) {
                new.map(|n| format!("{n}/{rest}"))
            } else {
                Some(path.to_string())
            }
        };
        ws.last_note = ws.last_note.as_deref().and_then(map);
        ws.expanded = ws.expanded.iter().filter_map(|p| map(p)).collect();
        ws.favorites = ws.favorites.iter().filter_map(|p| map(p)).collect();
        ws.recent_notes = ws.recent_notes.iter().filter_map(|p| map(p)).collect();
        self.persist_workspace_best_effort();
    }
}

/// Escrita atômica no mesmo formato do storage (pretty JSON, tmp + rename).
fn persist_at(path: &Path, settings: &Settings) -> Result<(), ServiceError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ServiceError::Io(e.to_string()))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| ServiceError::Io(format!("settings inválidas: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| ServiceError::Io(e.to_string()))?;
    std::fs::rename(&tmp, path).map_err(|e| ServiceError::Io(e.to_string()))?;
    Ok(())
}

/// Caminho do `settings.json` usado por um serviço sem override (testes).
pub fn default_settings_path() -> PathBuf {
    settings::settings_path()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::theme_types::ThemeMode;
    use nexus_storage::vault::Vault;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "nexus-service-f4w-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn service_with(vault_dir: &Path, settings_path: &Path) -> EditorService {
        let vault = Vault::open(vault_dir.to_path_buf()).unwrap();
        EditorService::new_with_settings_path(vault, settings_path.to_path_buf())
    }

    #[test]
    fn settings_round_trip_uses_the_storage_format() {
        let dir = temp_dir("settings");
        let settings_path = dir.join(".perfil/settings.json");
        std::fs::write(dir.join("nota.md"), "# Nota\n").unwrap();
        let mut service = service_with(&dir, &settings_path);

        let s = Settings {
            theme: ThemeMode::Dark,
            accent: 2,
            font_size: 15.5,
            reading_size: 19.0,
            autosave_ms: 900,
            last_vault: Some(dir.to_string_lossy().to_string()),
            daily_folder: "Diario".into(),
            templates_folder: "Modelos".into(),
            daily_template: Some("Modelos/diaria.md".into()),
            onboarding_seen: true,
            ..Settings::default()
        };
        service.save_settings(&s).unwrap();

        // No mesmo formato do storage: JSON legível pela própria struct.
        let text = std::fs::read_to_string(&settings_path).unwrap();
        let parsed: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.theme, ThemeMode::Dark);
        assert_eq!(parsed.accent, 2);
        assert_eq!(parsed.daily_folder, "Diario");

        // Reabrir o serviço relê o mesmo arquivo.
        let reopened = service_with(&dir, &settings_path);
        assert_eq!(reopened.settings().theme, ThemeMode::Dark);
        assert_eq!(reopened.settings().daily_folder, "Diario");
        assert_eq!(reopened.settings().autosave_ms, 900);
        assert!(reopened.settings().onboarding_seen);
    }

    #[test]
    fn favorites_and_recent_notes_persist_across_services() {
        let dir = temp_dir("fav");
        let settings_path = dir.join(".perfil/settings.json");
        std::fs::write(dir.join("a.md"), "# A\n").unwrap();
        std::fs::write(dir.join("b.md"), "# B\n").unwrap();
        let mut service = service_with(&dir, &settings_path);

        assert_eq!(service.toggle_favorite("b.md"), vec!["b.md".to_string()]);
        assert_eq!(
            service.toggle_favorite("a.md"),
            vec!["a.md".to_string(), "b.md".to_string()]
        );
        assert_eq!(service.toggle_favorite("b.md"), vec!["a.md".to_string()]);

        for i in 0..15 {
            service.push_recent(&format!("n{i}.md"));
        }
        service.push_recent("a.md");
        let recent = service.recent_notes();
        assert_eq!(recent.len(), 12);
        assert_eq!(recent[0], "a.md");

        let reopened = service_with(&dir, &settings_path);
        assert_eq!(reopened.recent_notes(), recent);
        let ws = reopened.workspace_state(&dir);
        assert_eq!(ws.favorites, vec!["a.md".to_string()]);
    }

    #[test]
    fn remember_workspace_round_trips_and_is_keyed_by_vault() {
        let dir = temp_dir("ws");
        let settings_path = dir.join(".perfil/settings.json");
        std::fs::write(dir.join("a.md"), "# A\n").unwrap();
        let mut service = service_with(&dir, &settings_path);

        let state = WorkspaceState {
            last_note: Some("a.md".into()),
            expanded: vec!["Pasta".into()],
            favorites: vec!["a.md".into()],
            recent_notes: vec!["a.md".into()],
            sidebar: "search".into(),
            left_open: false,
            right_open: true,
            read_mode: true,
        };
        service.remember_workspace(&dir, &state).unwrap();
        assert_eq!(service.workspace_state(&dir).sidebar, "search");
        assert!(!service.workspace_state(&dir).left_open);

        let other = temp_dir("ws-other");
        assert_eq!(
            service.workspace_state(&other).sidebar,
            WorkspaceState::default().sidebar
        );

        let reopened = service_with(&dir, &settings_path);
        let restored = reopened.workspace_state(&dir);
        assert_eq!(restored.last_note.as_deref(), Some("a.md"));
        assert_eq!(restored.expanded, vec!["Pasta".to_string()]);
        assert!(restored.read_mode);
        assert!(!restored.left_open);
    }
}
