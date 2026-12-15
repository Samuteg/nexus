//! Settings (§2.10, fatia 10) — modelo puro da tela.
//!
//! Espelha `nexus-ui/ui/settings_ui.rs` e `nexus-storage/settings.rs` como
//! lógica própria do GPUI: as 3 abas (Aparência/Editor/Geral), os drafts
//! das pastas com commit ao perder o foco (Enter/troca de aba aqui) e
//! reversão do inválido, as faixas dos DragValues do egui e a detecção de
//! reduced-motion (`theme.rs::prefers_reduced_motion`: env `NEXUS_*` +
//! KDE/GNOME). A pintura e o despacho moram no `shell.rs`; a persistência é
//! só pelo serviço (§3.6) — este módulo nunca escreve disco.

use nexus_storage::settings::{valid_folder_segment, Settings};
use std::sync::OnceLock;

/// Aba da tela de Settings (índices iguais aos do egui).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Editor,
    General,
}

impl SettingsTab {
    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Appearance => "Aparência",
            SettingsTab::Editor => "Editor",
            SettingsTab::General => "Geral",
        }
    }

    /// Nome das flags dev (`--settings=<nome>`), como `--palette=<aba>`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "appearance" | "aparencia" => Some(SettingsTab::Appearance),
            "editor" => Some(SettingsTab::Editor),
            "general" | "geral" => Some(SettingsTab::General),
            _ => None,
        }
    }

    pub fn cycle(self, next: bool) -> Self {
        let all = [
            SettingsTab::Appearance,
            SettingsTab::Editor,
            SettingsTab::General,
        ];
        let i = all.iter().position(|t| *t == self).unwrap_or(0);
        let n = all.len();
        all[if next { (i + 1) % n } else { (i + n - 1) % n }]
    }
}

/// Campo de pasta editável na aba Geral (como o `SettingsFolderField`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderField {
    Daily,
    Templates,
}

impl FolderField {
    pub fn label(self) -> &'static str {
        match self {
            FolderField::Daily => "Pasta da nota de hoje",
            FolderField::Templates => "Pasta de templates",
        }
    }
}

/// Erro visível do campo, com o texto exato do toast do egui.
pub const FOLDER_ERROR: &str = "Pasta inválida: use um nome simples, sem / ou ..";

/// Commit de um campo de pasta: a MESMA regra do storage
/// (`valid_folder_segment`) que o egui usa no `folder_field` — segmento
/// único aparado, sem `/`, `\` ou `..`. Inválido devolve o erro visível e
/// NADA é gravado (a casca reverte o draft, como o egui).
pub fn commit_folder(typed: &str) -> Result<String, String> {
    valid_folder_segment(typed).ok_or_else(|| FOLDER_ERROR.to_string())
}

/// Estado vivo da tela: aba, drafts das pastas (o texto digitado mora
/// aqui, como no egui) e o erro já tentado por campo.
#[derive(Clone, Debug)]
pub struct SettingsUiState {
    pub tab: SettingsTab,
    pub daily_draft: String,
    pub templates_draft: String,
    pub daily_cursor: usize,
    pub templates_cursor: usize,
    pub daily_error: Option<String>,
    pub templates_error: Option<String>,
    /// Campo com o teclado enquanto a tela está aberta (`None` = nenhum).
    pub active_field: Option<FolderField>,
}

impl SettingsUiState {
    pub fn new(settings: &Settings) -> Self {
        let mut s = Self {
            tab: SettingsTab::Appearance,
            daily_draft: settings.daily_folder.clone(),
            templates_draft: settings.templates_folder.clone(),
            daily_cursor: 0,
            templates_cursor: 0,
            daily_error: None,
            templates_error: None,
            active_field: None,
        };
        s.daily_cursor = s.daily_draft.len();
        s.templates_cursor = s.templates_draft.len();
        s
    }

    /// Drafts voltam aos valores persistidos (abrir a tela / Esc): digitação
    /// não confirmada se perde, como o draft revertido do egui.
    pub fn resync(&mut self, settings: &Settings) {
        self.daily_draft = settings.daily_folder.clone();
        self.templates_draft = settings.templates_folder.clone();
        self.daily_cursor = self.daily_draft.len();
        self.templates_cursor = self.templates_draft.len();
        self.daily_error = None;
        self.templates_error = None;
        self.active_field = None;
    }

    pub fn draft(&self, field: FolderField) -> &str {
        match field {
            FolderField::Daily => &self.daily_draft,
            FolderField::Templates => &self.templates_draft,
        }
    }

    pub fn draft_mut(&mut self, field: FolderField) -> (&mut String, &mut usize) {
        match field {
            FolderField::Daily => (&mut self.daily_draft, &mut self.daily_cursor),
            FolderField::Templates => (&mut self.templates_draft, &mut self.templates_cursor),
        }
    }

    pub fn error(&self, field: FolderField) -> Option<&str> {
        match field {
            FolderField::Daily => self.daily_error.as_deref(),
            FolderField::Templates => self.templates_error.as_deref(),
        }
    }

    pub fn set_error(&mut self, field: FolderField, error: Option<String>) {
        match field {
            FolderField::Daily => self.daily_error = error,
            FolderField::Templates => self.templates_error = error,
        }
    }

    /// Confirma um campo contra `settings` (a cópia viva do serviço):
    /// válido grava aparado e limpa o erro; inválido marca o erro visível,
    /// reverte o draft para o valor persistido e devolve o campo — nada
    /// escrito em valor inválido.
    pub fn commit_one(
        &mut self,
        field: FolderField,
        settings: &mut Settings,
    ) -> Result<(), FolderField> {
        let committed = match field {
            FolderField::Daily => settings.daily_folder.clone(),
            FolderField::Templates => settings.templates_folder.clone(),
        };
        match commit_folder(self.draft(field)) {
            Ok(value) => {
                match field {
                    FolderField::Daily => settings.daily_folder = value.clone(),
                    FolderField::Templates => settings.templates_folder = value,
                }
                let (draft, cursor) = self.draft_mut(field);
                // O valor recém-gravado vira o committed visual.
                *draft = match field {
                    FolderField::Daily => settings.daily_folder.clone(),
                    FolderField::Templates => settings.templates_folder.clone(),
                };
                *cursor = draft.len();
                self.set_error(field, None);
                Ok(())
            }
            Err(message) => {
                let (draft, cursor) = self.draft_mut(field);
                *draft = committed;
                *cursor = draft.len();
                self.set_error(field, Some(message));
                Err(field)
            }
        }
    }

    /// Confirma os dois campos (sair da aba Geral / Enter): cada um no seu
    /// estado; devolve o primeiro inválido, se houver.
    pub fn commit_all(&mut self, settings: &mut Settings) -> Result<(), FolderField> {
        let daily = self.commit_one(FolderField::Daily, settings);
        let templates = self.commit_one(FolderField::Templates, settings);
        daily.and(templates)
    }
}

// ---------------------------------------------------------------------------
// Faixas dos DragValues do egui (settings_ui.rs), como funções puras.

pub const FONT_SIZE_RANGE: (f32, f32) = (10.0, 24.0);
pub const READING_SIZE_RANGE: (f32, f32) = (10.0, 30.0);
pub const AUTOSAVE_MS_RANGE: (u64, u64) = (300, 10_000);

pub fn clamp_font_size(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1)
    } else {
        15.0
    }
}

pub fn clamp_reading_size(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(READING_SIZE_RANGE.0, READING_SIZE_RANGE.1)
    } else {
        16.5
    }
}

pub fn clamp_autosave_ms(v: u64) -> u64 {
    v.clamp(AUTOSAVE_MS_RANGE.0, AUTOSAVE_MS_RANGE.1)
}

/// Passo dos botões −/+ (o DragValue do egui arrasta; aqui cada clique anda
/// um passo dentro da mesma faixa).
pub fn step_font_size(v: f32, dir: i32) -> f32 {
    clamp_font_size(v + dir as f32 * 0.5)
}

pub fn step_reading_size(v: f32, dir: i32) -> f32 {
    clamp_reading_size(v + dir as f32 * 0.5)
}

pub fn step_autosave_ms(v: u64, dir: i32) -> u64 {
    let next = v as i64 + dir as i64 * 100;
    clamp_autosave_ms(next.max(0) as u64)
}

// ---------------------------------------------------------------------------
// Tabela campo -> efeito (relatório da fatia 10; o teste trava o declarado).

/// `(campo, status, nota)` — o que cada campo FAZ de verdade nesta fatia.
#[allow(dead_code)] // consumido pelos testes / gate de animações futuras
pub const FIELD_STATUS: &[(&str, &str, &str)] = &[
    (
        "theme",
        "aplicado ao vivo + persistido",
        "Escuro/Claro retokenizam a casca, as abas e a tela na hora",
    ),
    (
        "accent",
        "aplicado ao vivo + persistido",
        "4 acentos; texto do acento pela regra AA portada",
    ),
    (
        "font_size",
        "aplicado ao vivo + persistido",
        "escala os textos da casca (base 15, faixa 10–24)",
    ),
    (
        "reading_size",
        "aplicado ao vivo + persistido",
        "re-molda o editor (caches de wrap/gutter limpos)",
    ),
    (
        "autosave_ms",
        "aplicado ao vivo + persistido",
        "debounce no intervalo: save_async + journal de recovery; flush no fechar/sair (fatia 15)",
    ),
    (
        "daily_folder",
        "persistido",
        "validado como segmento único; inválido não grava nada",
    ),
    (
        "templates_folder",
        "persistido",
        "validado como segmento único; inválido não grava nada",
    ),
    (
        "daily_template",
        "persistido; tela pendente",
        "o combó do egui ficou fora do escopo nomeado da fatia 10",
    ),
    (
        "reduced_motion",
        "detecção portada; sem superfície animada hoje",
        "env NEXUS_REDUCED_MOTION + KDE/GNOME; o toast da casca não anima no GPUI",
    ),
];

// ---------------------------------------------------------------------------
// Reduced-motion (porte de `theme.rs::prefers_reduced_motion` do egui).

/// Valores do override `NEXUS_REDUCED_MOTION` que optam explicitamente.
#[allow(dead_code)] // consumido pelos testes / gate de animações futuras
pub fn env_override_says_reduced(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// Parse da seção `[KDE]` de um `kdeglobals` (fatorado para teste).
#[allow(dead_code)] // consumido pelos testes / gate de animações futuras
pub fn kde_globals_text_disables_animations(text: &str) -> bool {
    let mut in_kde_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_kde_section = line.eq_ignore_ascii_case("[KDE]");
            continue;
        }
        if !in_kde_section {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim().eq_ignore_ascii_case("AnimationDuration") && value.trim() == "0" {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "linux")]
#[allow(dead_code)] // consumido pelos testes / gate de animações futuras
fn kde_globals_disables_animations() -> bool {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|path| std::path::Path::new(path).is_absolute())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
        });
    let Some(dir) = dir else {
        return false;
    };
    match std::fs::read_to_string(dir.join("kdeglobals")) {
        Ok(text) => kde_globals_text_disables_animations(&text),
        Err(_) => false,
    }
}

/// Programa helper com prazo compartilhado (como no egui): helper lento ou
/// quebrado nunca segura a abertura; o resultado é simplesmente descartado.
#[cfg(target_os = "linux")]
#[allow(dead_code)] // consumido pelos testes / gate de animações futuras
fn probe_stdout(program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(150);
    let program = program.to_owned();
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("nexus-motion-probe".to_owned())
        .spawn(move || {
            let mut command = std::process::Command::new(&program);
            command
                .args(&args)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let _ = tx.send(command.output());
        })
        .ok()?;
    let remaining = deadline.checked_duration_since(std::time::Instant::now())?;
    match rx.recv_timeout(remaining) {
        Ok(Ok(output)) if output.status.success() => Some(output.stdout),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
#[allow(dead_code)] // consumido pelos testes / gate de animações futuras
fn desktop_prefers_reduced_motion() -> bool {
    // GNOME/GTK: o mesmo switch de "reduzir animações" dos apps.
    if let Some(output) = probe_stdout(
        "gsettings",
        &["get", "org.gnome.desktop.interface", "enable-animations"],
    ) {
        if output.trim_ascii() == b"false" {
            return true;
        }
    }
    // KDE Plasma: AnimationDuration=0 na seção [KDE] (ferramenta ou arquivo).
    if kde_globals_disables_animations() {
        return true;
    }
    // XFCE não é sondado (sem chave estável), como no egui: NEXUS_REDUCED_MOTION=1.
    false
}

#[cfg(not(target_os = "linux"))]
fn desktop_prefers_reduced_motion() -> bool {
    // O pin GPUI da F4 é Linux; macOS/Windows ficam para quem portar o probe.
    false
}

/// O sistema pede menos movimento? (override do env vence e nem sonda; o
/// resultado é cacheado uma vez, como no egui). Hoje nenhuma superfície da
/// casca GPUI anima (o toast aparece estático), então o efeito prático é
/// nulo até haver animação para desligar — a detecção fica portada e
/// testada pelas regras puras acima.
#[allow(dead_code)] // consumido pelos testes / gate de animações futuras
pub fn prefers_reduced_motion() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| {
        if let Ok(value) = std::env::var("NEXUS_REDUCED_MOTION") {
            if env_override_says_reduced(&value) {
                return true;
            }
        }
        desktop_prefers_reduced_motion()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_segment_accepts_simple_names() {
        assert_eq!(commit_folder("Templates").unwrap(), "Templates");
        assert_eq!(commit_folder("  Meu Diário  ").unwrap(), "Meu Diário");
        assert_eq!(commit_folder("Diarios").unwrap(), "Diarios");
    }

    #[test]
    fn folder_segment_rejects_separator_dotdot_and_empty() {
        for bad in [
            "a/b",
            "a\\b",
            "..",
            "../x",
            "",
            "   ",
            "/abs",
            "pasta..aninhada",
        ] {
            assert_eq!(
                commit_folder(bad),
                Err(FOLDER_ERROR.to_string()),
                "entrada inválida: {bad:?}"
            );
        }
    }

    fn settings_with_folders() -> Settings {
        Settings {
            daily_folder: "Diário".to_string(),
            templates_folder: "Templates".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn commit_all_writes_only_valid_values_and_reverts_invalid_drafts() {
        let mut settings = settings_with_folders();
        let mut state = SettingsUiState::new(&settings);
        state.daily_draft = "Diarios".to_string();
        state.templates_draft = "a/b".to_string();

        let err = state.commit_all(&mut settings).unwrap_err();
        assert_eq!(err, FolderField::Templates);
        // Válido gravou; inválido não escreveu nada e o draft reverteu.
        assert_eq!(settings.daily_folder, "Diarios");
        assert_eq!(settings.templates_folder, "Templates");
        assert_eq!(state.templates_draft, "Templates");
        assert_eq!(state.error(FolderField::Templates), Some(FOLDER_ERROR));
        assert_eq!(state.error(FolderField::Daily), None);
    }

    #[test]
    fn commit_all_valid_updates_both_and_clears_errors() {
        let mut settings = settings_with_folders();
        let mut state = SettingsUiState::new(&settings);
        state.daily_error = Some(FOLDER_ERROR.to_string());
        state.daily_draft = "  Hoje  ".to_string();
        state.templates_draft = "Modelos".to_string();

        state.commit_all(&mut settings).unwrap();
        assert_eq!(settings.daily_folder, "Hoje");
        assert_eq!(settings.templates_folder, "Modelos");
        assert_eq!(state.daily_draft, "Hoje");
        assert_eq!(state.daily_cursor, state.daily_draft.len());
        assert_eq!(state.error(FolderField::Daily), None);
    }

    #[test]
    fn resync_restores_drafts_from_committed_settings() {
        let settings = settings_with_folders();
        let mut state = SettingsUiState::new(&settings);
        state.daily_draft = "digitado sem confirmar".to_string();
        state.daily_error = Some(FOLDER_ERROR.to_string());
        state.resync(&settings);
        assert_eq!(state.daily_draft, "Diário");
        assert_eq!(state.daily_error, None);
    }

    #[test]
    fn clamps_and_steps_match_the_egui_drag_ranges() {
        assert_eq!(clamp_font_size(5.0), 10.0);
        assert_eq!(clamp_font_size(99.0), 24.0);
        assert_eq!(clamp_font_size(f32::NAN), 15.0);
        assert_eq!(step_font_size(24.0, 1), 24.0);
        assert_eq!(step_font_size(10.0, -1), 10.0);
        assert_eq!(step_font_size(15.0, 1), 15.5);

        assert_eq!(clamp_reading_size(8.0), 10.0);
        assert_eq!(clamp_reading_size(40.0), 30.0);
        assert_eq!(clamp_reading_size(f32::INFINITY), 16.5);
        assert_eq!(step_reading_size(30.0, 1), 30.0);

        assert_eq!(clamp_autosave_ms(0), 300);
        assert_eq!(clamp_autosave_ms(99_999), 10_000);
        assert_eq!(step_autosave_ms(300, -1), 300);
        assert_eq!(step_autosave_ms(900, 1), 1_000);
        assert_eq!(step_autosave_ms(10_000, 1), 10_000);
    }

    #[test]
    fn settings_tabs_cycle_and_parse_dev_names() {
        assert_eq!(
            SettingsTab::from_name("appearance"),
            Some(SettingsTab::Appearance)
        );
        assert_eq!(SettingsTab::from_name("editor"), Some(SettingsTab::Editor));
        assert_eq!(SettingsTab::from_name("geral"), Some(SettingsTab::General));
        assert_eq!(SettingsTab::from_name("xyz"), None);
        assert_eq!(SettingsTab::Appearance.cycle(true), SettingsTab::Editor);
        assert_eq!(SettingsTab::General.cycle(true), SettingsTab::Appearance);
        assert_eq!(SettingsTab::Appearance.cycle(false), SettingsTab::General);
    }

    #[test]
    fn field_status_declares_autosave_and_daily_template_honestly() {
        let autosave = FIELD_STATUS
            .iter()
            .find(|(campo, _, _)| *campo == "autosave_ms")
            .expect("autosave_ms na tabela");
        assert!(
            autosave.1.contains("aplicado ao vivo") && !autosave.1.contains("pendente"),
            "disparo do autosave ligado na fatia 15: {}",
            autosave.1
        );
        let template = FIELD_STATUS
            .iter()
            .find(|(campo, _, _)| *campo == "daily_template")
            .expect("daily_template na tabela");
        assert!(
            template.1.contains("tela pendente"),
            "daily_template sem tela declarado: {}",
            template.1
        );
        // Nenhum campo finge efeito que não tem: todo status é um dos três.
        for (campo, status, _) in FIELD_STATUS {
            assert!(
                [
                    "aplicado ao vivo + persistido",
                    "persistido",
                    "persistido; tela pendente",
                    "detecção portada; sem superfície animada hoje"
                ]
                .contains(status),
                "{campo}: status inesperado {status}"
            );
        }
    }

    #[test]
    fn reduced_motion_env_override_parsing() {
        for value in ["1", "true", "TRUE", " Yes ", "on", "ON", "yes"] {
            assert!(env_override_says_reduced(value), "{value:?} deveria optar");
        }
        for value in [
            "0", "false", "no", "off", "", "   ", "maybe", "2", "enabled",
        ] {
            assert!(
                !env_override_says_reduced(value),
                "{value:?} não deveria optar"
            );
        }
    }

    #[test]
    fn kde_globals_animation_duration_parsing() {
        let with_zero = "[General]\nfoo=bar\n\n[KDE]\nAnimationDuration=0\n";
        assert!(kde_globals_text_disables_animations(with_zero));

        let messy = "[kde]\n# comment\n  animationduration = 0  \n";
        assert!(kde_globals_text_disables_animations(messy));

        for text in [
            "[KDE]\nAnimationDuration=200\n",
            "[KDE]\nAnimationDuration=\n",
            "[General]\nAnimationDuration=0\n",
            "",
        ] {
            assert!(
                !kde_globals_text_disables_animations(text),
                "não deveria optar: {text:?}"
            );
        }
    }
}
