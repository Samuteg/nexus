//! Palette de comandos (spec §2.8, fatia 9 da F4) — modelo puro.
//!
//! Espelha `nexus-ui/src/ui/palette.rs::{COMMANDS,build_rows,select_notes,
//! rows_for_tab}`: a tabela de 17 comandos é EXATA (rótulo + atalho), a
//! seleção de notas usa o mesmo cap de candidatos (60) e exibição (12) com
//! ordenação `(lower_title, rel)`, e os links da nota ativa vêm de saída
//! resolvidos + backlinks sem duplicar (quebrados NÃO entram, como no egui).
//! A pintura e o despacho moram no `shell.rs`; aqui fica o testável sem
//! janela, mais o estado vivo (query, aba, ListNav, caches, focos).
//!
//! Precedência de atalho (decisão por fonte, egui `app.rs::handle_shortcuts`):
//! Ctrl+K COM o editor focado é formatação de link (fatia 8); sem foco no
//! editor, Ctrl+K abre a palette. Ctrl+P abre sempre (salvo diálogo/palette
//! abertos, que bloqueiam os atalhos — `shortcuts_blocked`). No GPUI isso sai
//! da precedência de profundidade de contexto: o binding `ctrl-k` do editor
//! (contexto mais fundo) vence o da casca quando o editor está focado.

use crate::list_nav::ListNav;
use crate::widgets::note_title;
use gpui::{FocusHandle, ScrollHandle};
use std::collections::HashSet;

/// Candidatos considerados antes do ranking, e notas realmente exibidas
/// (os mesmos caps do egui: `MATCH_CAP`/`MAX_NOTES`).
pub const MATCH_CAP: usize = 60;
pub const MAX_NOTES: usize = 12;
/// Recentes mostrados com a query vazia (o egui toma os 6 primeiros).
pub const RECENTS_TAKE: usize = 6;

/// Os 17 comandos da palette, na ordem e com os rótulos/atalhos exatos de
/// `nexus-ui/src/ui/palette.rs::COMMANDS` (linhas 70-100).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaletteCommand {
    NewNote,
    NewFolder,
    DailyNote,
    Search,
    Save,
    ToggleMode,
    ToggleTheme,
    CloseTab,
    NextTab,
    PrevTab,
    Reindex,
    ToggleSidebar,
    ToggleRight,
    ToggleGraph,
    ToggleOutline,
    Settings,
    Home,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub command: PaletteCommand,
    pub label: &'static str,
    /// Atalho como no egui (`""` quando o comando não tem atalho próprio).
    pub shortcut: &'static str,
}

impl CommandSpec {
    /// Dica da linha, como o `hint` do egui: `"Comando"` ou `"Comando · <atalho>"`.
    pub fn hint(&self) -> String {
        if self.shortcut.is_empty() {
            "Comando".to_string()
        } else {
            format!("Comando · {}", self.shortcut)
        }
    }

    pub fn lower_label(&self) -> String {
        self.label.to_lowercase()
    }
}

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        command: PaletteCommand::NewNote,
        label: "Nova nota",
        shortcut: "Ctrl+N",
    },
    CommandSpec {
        command: PaletteCommand::NewFolder,
        label: "Nova pasta",
        shortcut: "",
    },
    CommandSpec {
        command: PaletteCommand::DailyNote,
        label: "Nota de hoje",
        shortcut: "Ctrl+Shift+D",
    },
    CommandSpec {
        command: PaletteCommand::Search,
        label: "Buscar em todo o vault",
        shortcut: "Ctrl+F",
    },
    CommandSpec {
        command: PaletteCommand::Save,
        label: "Salvar nota ativa",
        shortcut: "Ctrl+S",
    },
    CommandSpec {
        command: PaletteCommand::ToggleMode,
        label: "Alternar leitura/edição",
        shortcut: "Ctrl+E",
    },
    CommandSpec {
        command: PaletteCommand::ToggleTheme,
        label: "Alternar tema claro/escuro",
        shortcut: "",
    },
    CommandSpec {
        command: PaletteCommand::CloseTab,
        label: "Fechar aba atual",
        shortcut: "Ctrl+W",
    },
    CommandSpec {
        command: PaletteCommand::NextTab,
        label: "Próxima aba",
        shortcut: "Ctrl+Tab",
    },
    CommandSpec {
        command: PaletteCommand::PrevTab,
        label: "Aba anterior",
        shortcut: "",
    },
    CommandSpec {
        command: PaletteCommand::Reindex,
        label: "Reindexar o vault",
        shortcut: "Ctrl+Shift+R",
    },
    CommandSpec {
        command: PaletteCommand::ToggleSidebar,
        label: "Mostrar/ocultar barra lateral",
        shortcut: "Ctrl+/",
    },
    CommandSpec {
        command: PaletteCommand::ToggleRight,
        label: "Mostrar/ocultar painel direito",
        shortcut: "Ctrl+\\",
    },
    CommandSpec {
        command: PaletteCommand::ToggleGraph,
        label: "Abrir grafo",
        shortcut: "Ctrl+G",
    },
    CommandSpec {
        command: PaletteCommand::ToggleOutline,
        label: "Mostrar estrutura da nota",
        shortcut: "Ctrl+Shift+O",
    },
    CommandSpec {
        command: PaletteCommand::Settings,
        label: "Configurações",
        shortcut: "Ctrl+,",
    },
    CommandSpec {
        command: PaletteCommand::Home,
        label: "Voltar à tela inicial",
        shortcut: "",
    },
];

/// Comandos SEM superfície no GPUI ainda (ruling do CTO, fatia 9): a linha
/// aparece na lista exata, mas executar mostra a intenção pendente — nunca
/// finge sucesso. O conjunto é explícito e testado pelo nome. Buscar e
/// painel direito NÃO estão aqui: têm superfície real na casca (painel
/// Search do §2.4 e `panels.open`), então foram ligados de verdade.
/// Configurações saiu na fatia 10 (§2.10) e o grafo na fatia 11 (§2.7):
/// o conjunto pendente está VAZIO — os 17 comandos têm superfície real.
/// Consumido pelo teste do conjunto pendente; o despacho usa o efeito.
#[allow(dead_code)] // só o teste do conjunto (vazio) o lê fora dos testes
pub const PENDING_COMMANDS: &[PaletteCommand] = &[];

/// O que executar um comando significa na casca GPUI (o despacho em si mora
/// no `shell.rs`, que tem as superfícies). `Pending` = sem tela ainda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteEffect {
    OpenNewNote,
    OpenNewFolder,
    OpenDaily,
    SaveActive,
    ToggleMode,
    ToggleTheme,
    CloseTab,
    NextTab,
    PrevTab,
    Reindex,
    ToggleSidebar,
    OpenSearchPanel,
    ToggleRightPanel,
    ToggleOutline,
    GoHome,
    OpenSettings,
    ToggleGraph,
    #[allow(dead_code)] // nenhum comando mapeia mais para cá (conjunto vazio)
    Pending,
}

pub fn effect_for(command: PaletteCommand) -> PaletteEffect {
    use PaletteCommand as C;
    match command {
        C::NewNote => PaletteEffect::OpenNewNote,
        C::NewFolder => PaletteEffect::OpenNewFolder,
        C::DailyNote => PaletteEffect::OpenDaily,
        C::Save => PaletteEffect::SaveActive,
        C::ToggleMode => PaletteEffect::ToggleMode,
        C::ToggleTheme => PaletteEffect::ToggleTheme,
        C::CloseTab => PaletteEffect::CloseTab,
        C::NextTab => PaletteEffect::NextTab,
        C::PrevTab => PaletteEffect::PrevTab,
        C::Reindex => PaletteEffect::Reindex,
        C::ToggleSidebar => PaletteEffect::ToggleSidebar,
        C::Search => PaletteEffect::OpenSearchPanel,
        C::ToggleRight => PaletteEffect::ToggleRightPanel,
        C::ToggleOutline => PaletteEffect::ToggleOutline,
        C::Home => PaletteEffect::GoHome,
        C::Settings => PaletteEffect::OpenSettings,
        C::ToggleGraph => PaletteEffect::ToggleGraph,
    }
}

#[allow(dead_code)] // só o teste do conjunto pendente (vazio) o chama
pub fn is_pending(command: PaletteCommand) -> bool {
    PENDING_COMMANDS.contains(&command)
}

/// Pasta de um rel para a dica da linha (como o `folder_hint` do egui).
pub fn folder_hint(rel: &str) -> String {
    rel.rsplit_once('/')
        .map(|(dir, _)| dir.to_string())
        .unwrap_or_else(|| "Raiz do vault".to_string())
}

/// Linha de nota do índice, com os campos já em lowercase para filtrar sem
/// alocar (como o `NoteRow` do egui).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRowData {
    pub rel: String,
    pub title: String,
    pub hint: String,
    pub lower_title: String,
    pub lower_rel: String,
}

impl NoteRowData {
    pub fn new(rel: &str, title: &str) -> Self {
        Self {
            rel: rel.to_string(),
            title: title.to_string(),
            hint: folder_hint(rel),
            lower_title: title.to_lowercase(),
            lower_rel: rel.to_lowercase(),
        }
    }
}

/// Chave de ranking: o rel desempata para o resultado ser estável (como o
/// `note_key` do egui).
fn note_key(note: &NoteRowData) -> (&str, &str) {
    (note.lower_title.as_str(), note.rel.as_str())
}

/// Primeiros 60 matches na ordem do índice, depois os melhores 12 por
/// `(lower_title, rel)` — porte direto do `select_notes` do egui (`query`
/// já vem trimada e em lowercase, como lá). `select_nth` evita ordenar
/// todos os matches; só o prefixo selecionado é ordenado.
pub fn select_notes<'a>(notes: &'a [NoteRowData], query: &str) -> Vec<&'a NoteRowData> {
    let mut matches: Vec<&NoteRowData> = Vec::new();
    for note in notes {
        if note.lower_title.contains(query) || note.lower_rel.contains(query) {
            matches.push(note);
            if matches.len() == MATCH_CAP {
                break;
            }
        }
    }
    if matches.len() > MAX_NOTES {
        matches.select_nth_unstable_by(MAX_NOTES, |a, b| note_key(a).cmp(&note_key(b)));
        matches.truncate(MAX_NOTES);
    }
    matches.sort_by(|a, b| note_key(a).cmp(&note_key(b)));
    matches
}

/// Links já resolvidos da nota ativa, prontos para virar linhas: destinos
/// dos links de saída resolvidos (em ordem) e `(rel, título)` dos backlinks.
/// A casca monta isto de `connections()` do serviço; quebrados ficam fora
/// (o egui também não os lista).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkData {
    pub outgoing_resolved: Vec<String>,
    pub backlinks: Vec<(String, String)>,
}

/// Uma linha selecionável da palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    Command(PaletteCommand),
    Open(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Note,
    Command,
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteRow {
    pub label: String,
    pub hint: String,
    pub action: PaletteAction,
    pub kind: RowKind,
}

/// Monta as linhas das três abas de uma vez (como o `build_rows` do egui):
/// comandos filtrados pelo rótulo; notas recentes (6) com a query vazia ou
/// `select_notes` com query; links de saída resolvidos e depois backlinks
/// sem repetir destino — links filtram pelo rótulo em lowercase.
pub fn build_rows(
    query: &str,
    notes: &[NoteRowData],
    recents: &[String],
    links: Option<&LinkData>,
) -> Vec<PaletteRow> {
    let query = query.trim().to_lowercase();
    let mut rows: Vec<PaletteRow> = Vec::new();

    for spec in COMMANDS {
        if !query.is_empty() && !spec.lower_label().contains(&query) {
            continue;
        }
        rows.push(PaletteRow {
            label: spec.label.to_string(),
            hint: spec.hint(),
            action: PaletteAction::Command(spec.command),
            kind: RowKind::Command,
        });
    }

    if query.is_empty() {
        for rel in recents.iter().take(RECENTS_TAKE) {
            rows.push(PaletteRow {
                label: note_title(rel),
                hint: folder_hint(rel),
                action: PaletteAction::Open(rel.clone()),
                kind: RowKind::Note,
            });
        }
    } else {
        for note in select_notes(notes, &query) {
            rows.push(PaletteRow {
                label: note.title.clone(),
                hint: note.hint.clone(),
                action: PaletteAction::Open(note.rel.clone()),
                kind: RowKind::Note,
            });
        }
    }

    if let Some(links) = links {
        let mut seen: HashSet<&str> = HashSet::new();
        for dst in &links.outgoing_resolved {
            seen.insert(dst.as_str());
            let row = PaletteRow {
                label: note_title(dst),
                hint: format!("Link de saída · {}", folder_hint(dst)),
                action: PaletteAction::Open(dst.clone()),
                kind: RowKind::Link,
            };
            if query.is_empty() || row.label.to_lowercase().contains(&query) {
                rows.push(row);
            }
        }
        for (rel, title) in &links.backlinks {
            if seen.contains(rel.as_str()) {
                continue;
            }
            let row = PaletteRow {
                label: title.clone(),
                hint: format!("Backlink · {}", folder_hint(rel)),
                action: PaletteAction::Open(rel.clone()),
                kind: RowKind::Link,
            };
            if query.is_empty() || row.label.to_lowercase().contains(&query) {
                rows.push(row);
            }
        }
    }

    rows
}

/// As três abas, na ordem do egui: Notas, Ações, Links.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PaletteTab {
    #[default]
    Notes,
    Commands,
    Links,
}

impl PaletteTab {
    pub fn next(self) -> Self {
        match self {
            PaletteTab::Notes => PaletteTab::Commands,
            PaletteTab::Commands => PaletteTab::Links,
            PaletteTab::Links => PaletteTab::Notes,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            PaletteTab::Notes => PaletteTab::Links,
            PaletteTab::Commands => PaletteTab::Notes,
            PaletteTab::Links => PaletteTab::Commands,
        }
    }

    pub fn kind(self) -> RowKind {
        match self {
            PaletteTab::Notes => RowKind::Note,
            PaletteTab::Commands => RowKind::Command,
            PaletteTab::Links => RowKind::Link,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PaletteTab::Notes => "Notas",
            PaletteTab::Commands => "Ações",
            PaletteTab::Links => "Links",
        }
    }

    /// Cabeçalho de seção da lista, como no `show` do egui.
    pub fn section(self) -> &'static str {
        match self {
            PaletteTab::Notes => "ABRIR NOTA",
            PaletteTab::Commands => "AÇÕES",
            PaletteTab::Links => "LINKS",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "notes" | "notas" => Some(PaletteTab::Notes),
            "actions" | "acoes" | "ações" => Some(PaletteTab::Commands),
            "links" => Some(PaletteTab::Links),
            _ => None,
        }
    }
}

/// Índices das linhas visíveis numa aba, na ordem de exibição (como o
/// `rows_for_tab` do egui).
pub fn rows_for_tab(rows: &[PaletteRow], tab: PaletteTab) -> Vec<usize> {
    let wanted = tab.kind();
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.kind == wanted)
        .map(|(i, _)| i)
        .collect()
}

/// Mensagem de lista vazia, com os textos exatos do `show` do egui.
pub fn empty_message(tab: PaletteTab, query_empty: bool) -> &'static str {
    if !query_empty {
        return "Nada encontrado para essa busca.";
    }
    match tab {
        PaletteTab::Notes => "Nenhuma nota recente — digite para buscar no vault.",
        PaletteTab::Commands => "Nenhuma ação disponível.",
        PaletteTab::Links => "Abra uma nota para ver seus links aqui.",
    }
}

/// Contagem do cabeçalho, como no egui (`"1 resultado"` no singular).
pub fn count_label(visible: usize) -> String {
    if visible == 1 {
        "1 resultado".to_string()
    } else {
        format!("{visible} resultados")
    }
}

/// Estado vivo da palette aberta. A aba SOBREVIVE entre aberturas (o egui
/// guarda o índice fora do reset de abertura); query e seleção zeram ao
/// abrir, como `palette_query.clear()` + `palette_sel = 0` lá.
#[derive(Debug)]
pub struct PaletteState {
    pub query: String,
    pub cursor: usize,
    pub tab: PaletteTab,
    pub nav: ListNav,
    /// Notas do índice pelo snapshot do serviço, cacheadas pela revisão do
    /// índice (o rebuild só acontece quando a revisão muda).
    pub notes: Vec<NoteRowData>,
    pub notes_revision: Option<u64>,
    /// Links da nota ativa, cacheados por (rel, revisão do índice).
    pub links: Option<(String, u64, LinkData)>,
    pub focus: Option<FocusHandle>,
    /// Quem tinha o foco ao abrir; o Esc/click-fora devolve para ele.
    pub return_focus: Option<FocusHandle>,
    pub scroll: ScrollHandle,
}

impl Default for PaletteState {
    fn default() -> Self {
        Self {
            query: String::new(),
            cursor: 0,
            tab: PaletteTab::Notes,
            nav: ListNav::new(),
            notes: Vec::new(),
            notes_revision: None,
            links: None,
            focus: None,
            return_focus: None,
            scroll: ScrollHandle::default(),
        }
    }
}

impl PaletteState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Abertura (Ctrl+P/Ctrl+K): limpa query e seleção, guarda quem volta a
    /// receber o foco no fechamento. A aba atual é mantida, como no egui.
    pub fn reset_for_open(&mut self, return_focus: Option<FocusHandle>) {
        self.query.clear();
        self.cursor = 0;
        self.nav.reset();
        self.return_focus = return_focus;
    }

    /// Fechamento: devolve o handle de retorno (a casca foca nele) e limpa
    /// a query, como o `apply` do egui faz ao fechar.
    pub fn take_return_focus(&mut self) -> Option<FocusHandle> {
        self.query.clear();
        self.cursor = 0;
        self.nav.reset();
        self.return_focus.take()
    }

    /// Tab/Shift+Tab cicla a aba e zera a seleção (o `sel = 0` do egui).
    pub fn cycle_tab(&mut self, forward: bool) {
        self.tab = if forward {
            self.tab.next()
        } else {
            self.tab.prev()
        };
        self.nav.reset();
    }

    pub fn set_tab(&mut self, tab: PaletteTab) {
        if self.tab != tab {
            self.tab = tab;
            self.nav.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(title: &str, rel: &str) -> NoteRowData {
        NoteRowData::new(rel, title)
    }

    #[test]
    fn command_table_is_exactly_the_egui_17() {
        // palette.rs:70-100 do egui: mesmo rótulo, mesmo atalho, mesma ordem.
        let expected: [(&str, &str); 17] = [
            ("Nova nota", "Ctrl+N"),
            ("Nova pasta", ""),
            ("Nota de hoje", "Ctrl+Shift+D"),
            ("Buscar em todo o vault", "Ctrl+F"),
            ("Salvar nota ativa", "Ctrl+S"),
            ("Alternar leitura/edição", "Ctrl+E"),
            ("Alternar tema claro/escuro", ""),
            ("Fechar aba atual", "Ctrl+W"),
            ("Próxima aba", "Ctrl+Tab"),
            ("Aba anterior", ""),
            ("Reindexar o vault", "Ctrl+Shift+R"),
            ("Mostrar/ocultar barra lateral", "Ctrl+/"),
            ("Mostrar/ocultar painel direito", "Ctrl+\\"),
            ("Abrir grafo", "Ctrl+G"),
            ("Mostrar estrutura da nota", "Ctrl+Shift+O"),
            ("Configurações", "Ctrl+,"),
            ("Voltar à tela inicial", ""),
        ];
        assert_eq!(COMMANDS.len(), 17);
        for (spec, (label, shortcut)) in COMMANDS.iter().zip(expected) {
            assert_eq!(spec.label, label);
            assert_eq!(spec.shortcut, shortcut);
        }
        // Dica como a do egui: sem atalho vira só "Comando".
        assert_eq!(COMMANDS[1].hint(), "Comando");
        assert_eq!(COMMANDS[0].hint(), "Comando · Ctrl+N");
    }

    #[test]
    fn pending_set_is_explicit_by_name() {
        // Ruling do CTO (fatia 9) cumprido: nenhum comando pendente.
        // Buscar e painel direito são reais (Search §2.4, `panels.open`),
        // Configurações ganhou tela na fatia 10 (§2.10) e o grafo na
        // fatia 11 (§2.7, Ctrl+G) — o conjunto pendente está vazio.
        let pending_labels: Vec<&str> = COMMANDS
            .iter()
            .filter(|s| is_pending(s.command))
            .map(|s| s.label)
            .collect();
        assert!(pending_labels.is_empty(), "pendentes: {pending_labels:?}");
        for spec in COMMANDS {
            assert_ne!(
                effect_for(spec.command),
                PaletteEffect::Pending,
                "{}",
                spec.label
            );
        }
        assert_eq!(PENDING_COMMANDS.len(), 0);
        assert_eq!(
            effect_for(PaletteCommand::ToggleGraph),
            PaletteEffect::ToggleGraph
        );
        assert_eq!(
            effect_for(PaletteCommand::Settings),
            PaletteEffect::OpenSettings
        );
        // Buscar/painel direito são reais: painel Search e `panels.open`.
        assert_eq!(
            effect_for(PaletteCommand::Search),
            PaletteEffect::OpenSearchPanel
        );
        assert_eq!(
            effect_for(PaletteCommand::ToggleRight),
            PaletteEffect::ToggleRightPanel
        );
    }

    #[test]
    fn command_rows_filter_on_lowercase_label() {
        let rows = build_rows("nova", &[], &[], None);
        let labels: Vec<&str> = rows
            .iter()
            .filter(|r| r.kind == RowKind::Command)
            .map(|r| r.label.as_str())
            .collect();
        assert_eq!(labels, vec!["Nova nota", "Nova pasta"]);
        // Query com caixa/espaços: o build_rows do egui trima e baixa tudo.
        let rows = build_rows("  SALVAR ", &[], &[], None);
        let labels: Vec<&str> = rows
            .iter()
            .filter(|r| r.kind == RowKind::Command)
            .map(|r| r.label.as_str())
            .collect();
        assert_eq!(labels, vec!["Salvar nota ativa"]);
    }

    #[test]
    fn select_notes_caps_candidates_and_sorts_by_lower_title() {
        let notes: Vec<NoteRowData> = (0..100)
            .map(|i| note(&format!("Title {i:03}"), &format!("notes/{i:03}.md")))
            .collect();
        let picked = select_notes(&notes, "title");
        assert_eq!(picked.len(), MAX_NOTES);
        assert_eq!(picked[0].rel, "notes/000.md");
        assert_eq!(picked[11].rel, "notes/011.md");
    }

    #[test]
    fn select_notes_uses_rel_as_a_stable_tie_breaker() {
        let notes = vec![
            note("Same", "b/same.md"),
            note("same", "a/same.md"),
            note("Same", "c/same.md"),
        ];
        let picked = select_notes(&notes, "same");
        let rels: Vec<&str> = picked.iter().map(|n| n.rel.as_str()).collect();
        assert_eq!(rels, vec!["a/same.md", "b/same.md", "c/same.md"]);
    }

    #[test]
    fn select_notes_filters_by_title_and_by_rel() {
        let notes = vec![
            note("Receitas", "cozinha/bolo.md"),
            note("Viagem", "pasta/viagem.md"),
            note("Outra", "receitas-antigas/nota.md"),
        ];
        // Casa pelo título...
        assert_eq!(select_notes(&notes, "viagem")[0].rel, "pasta/viagem.md");
        // ...e pelo rel (mesmo quando o título não casa).
        let by_rel = select_notes(&notes, "bolo");
        assert_eq!(by_rel.len(), 1);
        assert_eq!(by_rel[0].title, "Receitas");
        let by_rel = select_notes(&notes, "receitas-antigas");
        assert_eq!(by_rel.len(), 1);
        assert_eq!(by_rel[0].title, "Outra");
    }

    #[test]
    fn select_notes_first_60_candidates_bound_the_ranking() {
        // Só as 60 primeiras (ordem do índice) disputam as 12 vagas: "Ama"
        // casaria com "m" e ordenaria primeiro ("ama" < "m00"), mas vem
        // depois do corte de candidatos e fica de fora.
        let mut notes: Vec<NoteRowData> = (0..60)
            .map(|i| note(&format!("M{i:02}"), &format!("n{i:02}.md")))
            .collect();
        notes.push(note("Ama", "zzz.md"));
        let picked = select_notes(&notes, "m");
        assert!(picked.iter().all(|n| n.rel != "zzz.md"));
        assert_eq!(picked.len(), MAX_NOTES);
        // Com uma query que só ela casa, ela aparece (não é o rel que a barra).
        let only_ama = select_notes(&notes, "ama");
        assert_eq!(only_ama.len(), 1);
        assert_eq!(only_ama[0].rel, "zzz.md");
    }

    #[test]
    fn empty_query_lists_recents_take_six_as_notes() {
        let recents: Vec<String> = (0..9).map(|i| format!("nota{i}.md")).collect();
        let rows = build_rows("", &[], &recents, None);
        let notes: Vec<&PaletteRow> = rows.iter().filter(|r| r.kind == RowKind::Note).collect();
        assert_eq!(notes.len(), RECENTS_TAKE);
        assert_eq!(notes[0].label, "nota0");
        assert_eq!(notes[0].hint, "Raiz do vault");
        assert_eq!(notes[0].action, PaletteAction::Open("nota0.md".to_string()));
        // Com query, recentes somem e quem manda é o índice.
        let notes_data = vec![note("Alvo", "pasta/alvo.md")];
        let rows = build_rows("alvo", &notes_data, &recents, None);
        let notes: Vec<&PaletteRow> = rows.iter().filter(|r| r.kind == RowKind::Note).collect();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].hint, "pasta");
    }

    #[test]
    fn link_rows_cover_outgoing_and_backlinks_without_duplicates() {
        // Espelho do caso do egui: saída resolvida c, não resolvida fora,
        // backlink c não duplica, backlink b entra; filtro por rótulo.
        let links = LinkData {
            outgoing_resolved: vec!["notes/c.md".to_string()],
            backlinks: vec![
                ("notes/b.md".to_string(), "B".to_string()),
                ("notes/c.md".to_string(), "C".to_string()),
            ],
        };
        let rows = build_rows("", &[], &[], Some(&links));
        let link_rows: Vec<&PaletteRow> = rows.iter().filter(|r| r.kind == RowKind::Link).collect();
        assert_eq!(link_rows.len(), 2, "c aparece uma vez");
        assert_eq!(link_rows[0].label, "c");
        assert_eq!(link_rows[1].label, "B");
        assert!(link_rows[0].hint.contains("Link de saída"));
        assert!(link_rows[1].hint.contains("Backlink"));

        let rows = build_rows("b", &[], &[], Some(&links));
        let link_rows: Vec<&PaletteRow> = rows.iter().filter(|r| r.kind == RowKind::Link).collect();
        assert_eq!(link_rows.len(), 1);
        assert_eq!(link_rows[0].label, "B");
    }

    #[test]
    fn tabs_keep_only_their_own_kind_and_reset_indices() {
        let rows = vec![
            PaletteRow {
                label: "Nota".to_string(),
                hint: String::new(),
                action: PaletteAction::Open("a.md".to_string()),
                kind: RowKind::Note,
            },
            PaletteRow {
                label: "Ação".to_string(),
                hint: String::new(),
                action: PaletteAction::Command(PaletteCommand::Save),
                kind: RowKind::Command,
            },
            PaletteRow {
                label: "Link".to_string(),
                hint: String::new(),
                action: PaletteAction::Open("b.md".to_string()),
                kind: RowKind::Link,
            },
            PaletteRow {
                label: "Outra nota".to_string(),
                hint: String::new(),
                action: PaletteAction::Open("c.md".to_string()),
                kind: RowKind::Note,
            },
        ];
        assert_eq!(rows_for_tab(&rows, PaletteTab::Notes), vec![0, 3]);
        assert_eq!(rows_for_tab(&rows, PaletteTab::Commands), vec![1]);
        assert_eq!(rows_for_tab(&rows, PaletteTab::Links), vec![2]);

        // Ciclar (Tab/Shift+Tab) zera a seleção do ListNav.
        let mut state = PaletteState::new();
        state.nav.select(3);
        state.cycle_tab(true);
        assert_eq!(state.tab, PaletteTab::Commands);
        assert_eq!(state.nav.selected(), 0);
        state.cycle_tab(true);
        assert_eq!(state.tab, PaletteTab::Links);
        state.cycle_tab(true);
        assert_eq!(state.tab, PaletteTab::Notes, "cicla nas três");
        state.cycle_tab(false);
        assert_eq!(state.tab, PaletteTab::Links, "Shift+Tab volta");
    }

    #[test]
    fn open_resets_query_and_selection_but_keeps_tab() {
        let mut state = PaletteState::new();
        state.tab = PaletteTab::Links;
        state.query = "bolo".to_string();
        state.cursor = 4;
        state.nav.select(2);
        state.reset_for_open(None);
        assert!(state.query.is_empty());
        assert_eq!(state.cursor, 0);
        assert_eq!(state.nav.selected(), 0);
        assert_eq!(
            state.tab,
            PaletteTab::Links,
            "a aba persiste entre aberturas"
        );
        // Fechar limpa de novo e devolve o retorno (None quando não havia).
        state.query = "x".to_string();
        assert_eq!(state.take_return_focus(), None);
        assert!(state.query.is_empty());
    }

    #[test]
    fn empty_messages_and_count_label_mirror_the_egui() {
        assert_eq!(
            empty_message(PaletteTab::Notes, true),
            "Nenhuma nota recente — digite para buscar no vault."
        );
        assert_eq!(
            empty_message(PaletteTab::Commands, true),
            "Nenhuma ação disponível."
        );
        assert_eq!(
            empty_message(PaletteTab::Links, true),
            "Abra uma nota para ver seus links aqui."
        );
        assert_eq!(
            empty_message(PaletteTab::Notes, false),
            "Nada encontrado para essa busca."
        );
        assert_eq!(count_label(1), "1 resultado");
        assert_eq!(count_label(0), "0 resultados");
        assert_eq!(count_label(17), "17 resultados");
    }
}
