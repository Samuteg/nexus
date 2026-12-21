//! View + elemento do editor (F-01..F-07).
//!
//! Construção própria sobre o GPUI (spec §4.4): um `Element` customizado que
//! molda/pinta só as linhas visíveis por frame, com o `EntityInputHandler`
//! por trás (IME). Toda edição passa por um funil único
//! ([`EditorView::apply_replacement`]) que: constrói o texto novo, chama o
//! `apply_edit` do `nexus-service` (delta obrigatório), espelha o delta na
//! cópia do serviço (`OpenNote`) e reprocessa só os highlights invalidados
//! via `highlights_in_range`. Undo/redo mora aqui (pilha de deltas inversos).

pub mod buffer;
pub mod code_highlight;
pub mod completion;
pub mod highlight;
pub mod layout;
pub mod read_clean;

use crate::icons::Icon;
use crate::session_ui::{
    autosave_due, recovery_decision, recovery_write_due, RecoveryDecision, TabBanners,
};
use crate::theme::{Theme, FONT_MONO, FONT_SANS, FONT_SERIF};
use buffer::{spliced, Buffer, UndoRecord};
use completion::CompletionPopup;
use gpui::prelude::*;
use gpui::{
    actions, div, fill, point, px, size, App, Bounds, ClipboardItem, Context, CursorStyle, Element,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, FontWeight,
    GlobalElementId, Hsla, InteractiveElement, IntoElement, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, Pixels, Point, Render,
    ScrollDelta, ScrollEvent, Style, TextAlign, TextRun, UTF16Selection, Window, WrappedLine,
};
use layout::{visual_rows, LineIndex, WrapCache};
use nexus_core::markdown::{callout_head, CalloutType, HighlightSpan, MdBlock, TableAlignment};
use nexus_service::conflict::ResolutionChoice;
use nexus_service::editor_cache::ReaderCache;
use nexus_service::events::ServiceEvent;
use nexus_service::service::{apply_edit, detect_completion, EditOutcome, OpenNote};
use nexus_service::service::{EditorService, ServiceError};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

actions!(
    nexus_editor,
    [
        Backspace,
        Delete,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        Up,
        Down,
        SelectUp,
        SelectDown,
        Home,
        End,
        SelectHome,
        SelectEnd,
        PageUp,
        PageDown,
        SelectAll,
        UndoAction,
        RedoAction,
        SaveAction,
        PasteAction,
        CopyAction,
        CutAction,
        EnterAction,
        TabAction,
        DismissAction,
        ToggleReadAction,
        BoldAction,
        ItalicAction,
        LinkAction,
    ]
);

pub const KEY_CONTEXT: &str = "NexusGpuiEditor";
const PAD_X: f32 = 16.0;
const FONT_SIZE_PX: f32 = 15.0;
const LINE_HEIGHT_PX: f32 = 22.0;

/// Altura de linha para uma fonte de leitura dada (fatia 10): proporção
/// histórica 22/15 do editor GPUI, aplicada ao `reading_size` clampado.
fn line_height_for(body_px: f32) -> f32 {
    body_px * LINE_HEIGHT_PX / FONT_SIZE_PX
}

/// Envolve `range` (bytes) com `before`/`after` e devolve o texto novo + o
/// intervalo, em bytes, do trecho envolvido (sem os marcadores). Com seleção
/// vazia insere os marcadores juntos e o intervalo é o vão entre eles —
/// comportamento do egui (`wrap_selection_*` lá, aqui em bytes). Veio da
/// fatia 8 junto do antigo find na nota; a formatação por seleção fica.
pub fn wrap_selection(
    text: &str,
    range: Range<usize>,
    before: &str,
    after: &str,
) -> (String, Range<usize>) {
    let start = range.start.min(text.len());
    let end = range.end.min(text.len()).max(start);
    let mut out = String::with_capacity(text.len() + before.len() + after.len());
    out.push_str(&text[..start]);
    out.push_str(before);
    out.push_str(&text[start..end]);
    out.push_str(after);
    out.push_str(&text[end..]);
    let inner_start = start + before.len();
    (out, inner_start..inner_start + (end - start))
}

// ---------------------------------------------------------- leitura visual
//
// Fatia A do polimento visual (referências Obsidian/Joplin): coluna de
// leitura limitada e centrada, hierarquia real de títulos e ritmo de
// parágrafo — SEM tocar o modo Edição (grade uniforme de
// `line_height_for` intacta lá). Decisões registradas:
// - Altura VARIÁVEL por linha na leitura: `PaintedLine.top` já era o
//   acúmulo em y; cada linha guarda sua `height_px` e paint/mouse usam
//   a altura DA linha (não uma grade uniforme) — clique em link/task
//   continua exato porque o topo é o mesmo número nos dois lados.
// - Coluna: a origem x do texto é calculada UMA vez por prepaint
//   (`read_text_origin`) e guardada em `PaintedInfo`/`PrepaintState`;
//   mouse, IME, cursor e paint só leem o valor guardado.
// - Serifada NÃO adotada: as referências (Obsidian/Joplin) usam sans
//   por padrão e a casca inteira é Inter; a Source Serif 4 embarcada
//   fica como candidata a preferência nas Settings, não como corpo fixo.
// - Limitação: a normalização do scroll (roda do mouse) e o
//   `ensure_cursor_visible` seguem aproximados na leitura (altura
//   uniforme da primeira linha pintada); quem manda no clique é o
//   `top` acumulado do prepaint, que é exato.

/// Largura máxima da coluna de texto no modo leitura (px).
const READ_COLUMN_MAX_PX: f32 = 760.0;
/// Altura de linha do corpo na leitura: ~1.6× a fonte (ritmo de livro).
const READ_LINE_HEIGHT_FACTOR: f32 = 1.6;
/// Recuo do texto de citação na leitura (o filete mora à esquerda dele).
const QUOTE_INDENT_PX: f32 = 14.0;

fn read_body_line_px(body_px: f32) -> f32 {
    body_px * READ_LINE_HEIGHT_FACTOR
}

/// Origem x do texto (offset desde a borda esquerda do elemento): no
/// modo Edição é `PAD_X + gutter`; na leitura soma a sobra que centra
/// a coluna de no máximo [`READ_COLUMN_MAX_PX`] na viewport.
fn read_text_origin(viewport_w: f32, gutter_w: f32, read_mode: bool) -> f32 {
    let base = PAD_X + gutter_w;
    if !read_mode {
        return base;
    }
    let avail = (viewport_w - 2.0 * PAD_X - gutter_w).max(0.0);
    base + ((avail - READ_COLUMN_MAX_PX) / 2.0).max(0.0)
}

/// Largura útil do texto: desconta paddings/gutter e, na leitura,
/// trava no teto da coluna.
fn read_wrap_width(viewport_w: f32, gutter_w: f32, read_mode: bool) -> f32 {
    let avail = viewport_w - 2.0 * PAD_X - gutter_w;
    let capped = if read_mode {
        avail.min(READ_COLUMN_MAX_PX)
    } else {
        avail
    };
    capped.max(10.0)
}

/// Escala tipográfica dos títulos na leitura, sobre a fonte do corpo.
fn heading_font_scale(level: u8) -> f32 {
    match level {
        1 => 1.7,
        2 => 1.4,
        3 => 1.2,
        _ => 1.08,
    }
}

/// (fonte px, altura de linha px, respiro ANTES do título px) de um
/// título de leitura sobre o corpo dado.
fn read_heading_metrics(body_px: f32, level: u8) -> (f32, f32, f32) {
    let font_px = body_px * heading_font_scale(level);
    let (line_factor, gap_em) = match level {
        1 => (1.2, 1.6),
        2 => (1.25, 1.2),
        3 => (1.3, 0.8),
        _ => (1.4, 0.6),
    };
    (font_px, font_px * line_factor, body_px * gap_em)
}

/// Fim (byte no DISPLAY) do marcador de lista no início da linha
/// projetada: recuo + `- `/`* `/`+ ` ou `N. `. `None` fora de lista.
fn list_marker_end(display: &str) -> Option<usize> {
    let indent = display.len() - display.trim_start().len();
    let rest = &display[indent..];
    if rest.starts_with("- ") || rest.starts_with("* ") || rest.starts_with("+ ") {
        return Some(indent + 2);
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && rest[digits..].starts_with(". ") {
        return Some(indent + digits + 2);
    }
    None
}

/// Pinta o marcador de lista na cor de acento (leitura): parte o run
/// que cobre a fronteira marcador/texto, sem tocar mais nada.
fn style_list_marker(runs: &mut Vec<TextRun>, display: &str, color: Hsla) {
    let Some(end) = list_marker_end(display) else {
        return;
    };
    let mut out: Vec<TextRun> = Vec::with_capacity(runs.len() + 1);
    let mut off = 0usize;
    for run in runs.drain(..) {
        let start = off;
        off += run.len;
        if end <= start {
            out.push(run);
        } else if end >= off {
            let mut marked = run;
            marked.color = color;
            out.push(marked);
        } else {
            // Fronteira dentro do run: marcador acentuado + resto intacto.
            let mut marked = run.clone();
            marked.len = end - start;
            marked.color = color;
            out.push(marked);
            let mut rest = run;
            rest.len -= end - start;
            out.push(rest);
        }
    }
    *runs = out;
}

/// Linha de topo do scroll ao ENTRAR no modo leitura (fatia 14, sync
/// leitura↔edição do §2.6): a leitura abre mostrando a linha do cursor
/// (com duas linhas de contexto acima, sem passar do fim). Ao voltar
/// para a edição, o `scroll_line` compartilhado já é a primeira linha
/// visível da leitura — nada a converter, Buffer intacto nos dois sentidos.
fn sync_target_line(cursor_line: usize, total_lines: usize) -> usize {
    let last = total_lines.saturating_sub(1);
    cursor_line.saturating_sub(2).min(last)
}

struct ImeSnapshot {
    range: Range<usize>,
    removed: String,
    selection_before: Range<usize>,
    reversed_before: bool,
}

#[derive(Clone)]
struct PaintedLine {
    /// Índice da linha LÓGICA (para o gutter: um número por linha lógica).
    line_ix: usize,
    start_byte: usize,
    /// Bytes moldados: na leitura limpa é o comprimento do DISPLAY; na
    /// edição, o da fonte. Quem precisa de offset da fonte traduz via
    /// `clean` (nos demais casos os dois são iguais).
    shaped_len: usize,
    top: f32,
    wrapped: Arc<WrappedLine>,
    clean: Option<Arc<read_clean::CleanLine>>,
    /// Altura de UMA linha visual desta linha lógica (px): uniforme no
    /// modo Edição; na leitura varia por tipo (título maior, corpo com
    /// ritmo 1.6). Paint e hit-test leem daqui, nunca da grade global.
    height_px: f32,
    /// Recuo horizontal do texto desta linha (citação na leitura).
    indent_x: f32,
    /// Largura disponível moldada (wrap − recuo), para os fundos de bloco.
    width_px: f32,
    /// Fundo contínuo da linha inteira (código/citação/tabela na leitura).
    bg: Option<Hsla>,
    /// Filete esquerdo de 3px (citação na leitura).
    bar: Option<Hsla>,
    /// Deslocamento horizontal da barra desde `text_x` (callout aninhado
    /// recua a barra); −4 = filete padrão colado na coluna do texto.
    bar_dx: f32,
    /// Ícone da linha de título de callout (leitura), pintado à esquerda.
    title_icon: Option<Icon>,
    icon_color: Option<Hsla>,
    /// Chevron de fold do título: `Some(true)` aberto, `Some(false)` fechado.
    fold_open: Option<bool>,
    /// O fundo abraça o conteúdo moldado (bloco matemático centrado) em
    /// vez de nascer na coluna do texto.
    bg_hug: bool,
    /// Linha de regra horizontal (`---`): o paint desenha o filete fino.
    rule: bool,
}

impl PaintedLine {
    /// Comprimento da linha na fonte (para limites em offsets da fonte).
    fn source_len(&self) -> usize {
        self.clean
            .as_ref()
            .map_or(self.shaped_len, |c| c.source_len)
    }

    fn display_to_source(&self, rel: usize) -> usize {
        match &self.clean {
            Some(c) => c.display_to_source(rel),
            None => rel.min(self.shaped_len),
        }
    }

    fn source_to_display(&self, rel: usize) -> usize {
        match &self.clean {
            Some(c) => c.source_to_display(rel),
            None => rel.min(self.shaped_len),
        }
    }
}

#[derive(Default)]
struct PaintedInfo {
    bounds: Option<Bounds<Pixels>>,
    lines: Vec<PaintedLine>,
    cursor_bounds: Option<Bounds<Pixels>>,
    /// Origem x do texto no último prepaint (coluna centrada na leitura):
    /// mouse/IME/cursor somam ISTO + o recuo da linha, nunca PAD_X solto.
    /// (A altura por linha mora em cada `PaintedLine.height_px`.)
    text_x: f32,
}

#[derive(Default)]
struct LayoutState {
    lines: LineIndex,
    wrap: WrapCache,
    scroll_line: usize,
    scroll_sub_px: f32,
    viewport_w: f32,
    viewport_h: f32,
    painted: PaintedInfo,
    /// Cache dos rótulos do gutter moldados: (número, linha ativa?) → linha.
    /// Sem ele, cada frame remoldaria ~40 números; o cache do text_system
    /// ajudaria, mas este nem chega lá. Teto de 4096 entradas (limpa tudo).
    gutter_cache: std::collections::HashMap<(String, bool), Arc<gpui::WrappedLine>>,
    /// Cache de tokens por cerca: chave (início,fim do conteúdo) →
    /// (hash do conteúdo, tokens absolutos). Sem ele, cada linha visível de
    /// uma cerca longa retokenizaria o bloco inteiro por frame — como o
    /// `CodeGalleyCache` do egui, que guarda por digest do bloco.
    code_tokens: std::collections::HashMap<(usize, usize), (u64, Vec<code_highlight::Token>)>,
}

/// Tokens absolutos da cerca que cobre a linha, via cache do `LayoutState`.
/// Fora de cerca (ou cerca sem conteúdo) devolve vazio e os runs seguem como
/// antes (mono+fundo pelo kind Code).
fn code_tokens_for_line(
    text: &str,
    spans: &[HighlightSpan],
    line_start: usize,
    line_end: usize,
    cache: &mut std::collections::HashMap<(usize, usize), (u64, Vec<code_highlight::Token>)>,
) -> Vec<code_highlight::Token> {
    let Some(block) = code_highlight::fence_block_for_range(text, spans, line_start, line_end)
    else {
        return Vec::new();
    };
    if block.content.is_empty() {
        return Vec::new();
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text[block.content.clone()].hash(&mut hasher);
    let hash = hasher.finish();
    let key = (block.content.start, block.content.end);
    let tokens = match cache.get(&key) {
        Some((cached_hash, cached)) if *cached_hash == hash => cached.clone(),
        _ => {
            let fresh = code_highlight::tokens_for_block(text, &block);
            if cache.len() > 64 {
                cache.clear();
            }
            cache.insert(key, (hash, fresh.clone()));
            fresh
        }
    };
    tokens
        .into_iter()
        .filter(|t| t.range.start < line_end && t.range.end > line_start)
        .collect()
}

/// Estado persistido do salvamento (F3); `Dirty` e derivado de
/// `text != saved_text` em `save_state_label`.
#[derive(Clone, PartialEq, Debug)]
pub enum SaveState {
    Saved,
    Saving,
    Error(String),
}

pub struct EditorView {
    focus_handle: FocusHandle,
    buffer: Buffer,
    /// Texto de trabalho ja editado: unica copia integral estacionaria no
    /// frontend (F3). `OpenNote.text` fica vazio entre edicoes (ver
    /// `apply_replacement`); `saved_text` compartilha esta alocacao via Rc
    /// ate divergir na primeira edicao/salvamento.
    text: Rc<String>,
    note: OpenNote,
    service: Rc<RefCell<EditorService>>,
    /// Completion sobre o índice real do serviço (§3.8.1), cacheada por
    /// revisão do índice — sem índice falso no frontend.
    completion_cache: completion::CompletionCache,
    theme: Theme,
    file_name: String,
    rel: String,
    saved_text: Rc<String>,
    save_state: SaveState,
    embedded: bool,
    read_mode: bool,
    reader: ReaderCache,
    read_blocks: Rc<Vec<(usize, MdBlock)>>,
    layout: RefCell<LayoutState>,
    undo_stack: Vec<UndoRecord>,
    redo_stack: Vec<UndoRecord>,
    completion: Option<CompletionPopup>,
    completion_dismissed_start: Option<usize>,
    is_selecting: bool,
    goal_x: Option<f32>,
    ime_snapshot: Option<ImeSnapshot>,
    metrics_enabled: bool,
    /// Fonte de leitura corrente (px, `Settings.reading_size`, fatia 10):
    /// campo simples da vista — lido sem borrow do layout em todo o
    /// hit-test/pintura. Default histórico do GPUI: 15px.
    body_px: f32,
    /// Ações de clique do modo leitura (fatia 14) aguardando a casca:
    /// o editor não abre aba/diálogo/URL — só enfileira, e o
    /// `WorkspaceView` drena a cada render (`poll_service`).
    pending_read_actions: Vec<ReadClickAction>,
    /// Fold de callout na sessão (leitura): linha do título → aberto?
    /// Sem registro, vale o marcador do fonte (`+` aberto, `-` fechado,
    /// sem marcador sempre aberto). Não persiste no arquivo.
    callout_fold: std::collections::HashMap<usize, bool>,
    /// Banners de sessão (§3.5, fatia 15): classificação pura em
    /// `session_ui`; a casca pinta os da aba ativa e executa os botões
    /// chamando os métodos de sessão desta vista.
    banners: TabBanners,
    /// Texto submetido ao `save_async` e ainda não confirmado — o evento
    /// `SaveFinished` não carrega o texto, então é esta cópia que vira
    /// `saved_text` na confirmação (o usuário pode seguir digitando).
    pending_save_text: Option<String>,
    /// Última mudança do texto de trabalho (funil interno): relógio do
    /// debounce de autosave e da escrita do journal de recovery.
    last_change_at: Option<Instant>,
    /// Última escrita do journal de recovery nesta aba (throttle de 2 s).
    last_recovery_at: Option<Instant>,
}

/// Resultado de um tick de autosave (fatia 15): submeteu ao worker, ou nada
/// a fazer (limpo, em voo, ou dentro do intervalo configurado).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutosaveOutcome {
    Idle,
    Submitted,
}

/// Ação de um clique no modo leitura, executada pela casca (fatia 14, §2.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadClickAction {
    /// Wiki clicado: a casca resolve (abre) ou abre o diálogo Link.
    Wiki { target: String },
    /// URL externa: a casca abre no sistema.
    Url(String),
    /// Chip de tag dos metadados: a casca abre a busca `#tag`.
    Tag(String),
}

/// Divide o texto recem-lido em (trabalho, base salva) compartilhando a
/// mesma alocacao: clonar o `Rc` nao copia os bytes da nota.
/// Contexto imutavel da moldagem de uma linha (evita funcao com 8 args).
struct WrapCtx<'a> {
    text: &'a str,
    marked: &'a Option<Range<usize>>,
    note: &'a OpenNote,
    theme: &'a Theme,
    body_px: f32,
}

fn text_pair(text: String) -> (Rc<String>, Rc<String>) {
    let shared = Rc::new(text);
    (shared.clone(), shared)
}

impl EditorView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        focus_handle: FocusHandle,
        mut note: OpenNote,
        service: Rc<RefCell<EditorService>>,
        theme: Theme,
        file_name: String,
        rel: String,
        metrics_enabled: bool,
        embedded: bool,
    ) -> Self {
        let (text, saved_text) = text_pair(std::mem::take(&mut note.text));
        let mut layout = LayoutState::default();
        layout.lines.rebuild(&text);
        Self {
            focus_handle,
            buffer: Buffer::default(),
            text,
            note,
            service,
            completion_cache: completion::CompletionCache::new(),
            theme,
            file_name,
            rel,
            saved_text,
            save_state: SaveState::Saved,
            embedded,
            read_mode: false,
            reader: ReaderCache::new(),
            read_blocks: Rc::new(Vec::new()),
            layout: RefCell::new(layout),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            completion: None,
            completion_dismissed_start: None,
            is_selecting: false,
            goal_x: None,
            ime_snapshot: None,
            metrics_enabled,
            body_px: FONT_SIZE_PX,
            pending_read_actions: Vec::new(),
            callout_fold: std::collections::HashMap::new(),
            banners: TabBanners::default(),
            pending_save_text: None,
            last_change_at: None,
            last_recovery_at: None,
        }
    }

    pub fn metrics(&self, kind: &str, started: Instant, extra: String) {
        if self.metrics_enabled {
            eprintln!(
                "NEXUS_GPUI_METRICS {kind}_us={} {extra}",
                started.elapsed().as_micros()
            );
        }
    }

    fn dirty(&self) -> bool {
        // Atalho: sem divergencia desde a abertura/save os dois Rc apontam
        // para a mesma alocacao (e nada foi copiado para comparar).
        !Rc::ptr_eq(&self.text, &self.saved_text) && *self.text != *self.saved_text
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty()
    }

    pub fn is_read_mode(&self) -> bool {
        self.read_mode
    }

    /// Contagem de palavras do texto de trabalho (status bar §2.2).
    pub fn word_count(&self) -> usize {
        self.text.split_whitespace().count()
    }

    /// Linha (zero-based) do cursor no texto de trabalho — o painel
    /// Estrutura marca com ela o título "no cursor" (sidebar v2).
    pub fn cursor_line(&self) -> usize {
        let cursor = self.buffer.cursor().min(self.text.len());
        self.text[..cursor].matches('\n').count()
    }

    /// Troca os tokens visuais (comando "Alternar tema" da palette, fatia 9):
    /// as cores são relidas a cada prepaint de `self.theme`, então basta
    /// guardar e redesenhar — layout/buffers não dependem da paleta.
    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// Fonte de leitura (`Settings.reading_size`, §2.10): troca o corpo e
    /// re-molda tudo — caches de wrap e do gutter limpos, sem tocar no
    /// texto nem na seleção.
    pub fn set_reading_size(&mut self, reading_px: f32, cx: &mut Context<Self>) {
        let value = crate::settings::clamp_reading_size(reading_px);
        if (value - self.body_px).abs() < f32::EPSILON {
            return;
        }
        self.body_px = value;
        {
            let mut state = self.layout.borrow_mut();
            state.wrap.clear();
            state.gutter_cache.clear();
        }
        cx.notify();
    }

    /// Fonte de leitura corrente (px).
    #[allow(dead_code)] // consumido pelos testes da casca
    pub fn reading_size(&self) -> f32 {
        self.body_px
    }

    fn body_line_px(&self) -> f32 {
        line_height_for(self.body_px)
    }

    pub fn set_read_mode(&mut self, read: bool, cx: &mut Context<Self>) {
        let was_read = self.read_mode;
        self.read_mode = read;
        if read {
            self.buffer.marked = None;
            self.completion = None;
            if !was_read {
                // Sync de scroll (§2.6): a leitura abre na linha do cursor;
                // o scroll_line compartilhado devolve a mesma linha ao
                // voltar para a edição. Cursor/seleção nunca são tocados.
                let (cursor_line, total) = {
                    let state = self.layout.borrow();
                    (
                        state.lines.line_of_byte(self.buffer.cursor()),
                        state.lines.line_count(),
                    )
                };
                let mut state = self.layout.borrow_mut();
                state.scroll_line = sync_target_line(cursor_line, total);
                state.scroll_sub_px = 0.0;
            }
        }
        if read != was_read {
            // A chave do WrapCache não guarda o tamanho da fonte (a
            // moldagem da leitura usa tamanhos por tipo de linha); ao
            // alternar, remolda tudo no tamanho do modo que entra.
            self.layout.borrow_mut().wrap.clear();
        }
        cx.notify();
    }

    /// Ações de clique do modo leitura acumuladas desde o último dreno
    /// (a casca consome um lote por render).
    pub fn take_read_actions(&mut self) -> Vec<ReadClickAction> {
        std::mem::take(&mut self.pending_read_actions)
    }

    /// Salta o cursor (e a rolagem) para o início da linha `line`
    /// (zero-based) — é o clique do Outline (§2.4). A conversão
    /// linha→byte é do frontend (contrato §3.8.4): usa o `LineIndex`
    /// mantido incrementalmente, com o fim do texto para linha além do fim.
    /// Funciona também em modo leitura (não é edição: só move a vista).
    pub fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let byte = self
            .layout
            .borrow()
            .lines
            .starts
            .get(line)
            .copied()
            .unwrap_or_else(|| crate::panels::byte_offset_of_line(&self.text, line));
        self.buffer.set_cursor(&self.text, byte);
        self.buffer.marked = None;
        self.completion = None;
        self.goal_x = None;
        self.ensure_cursor_visible(window.text_system());
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    pub fn save_state_label(&self) -> String {
        match &self.save_state {
            SaveState::Saving => "Saving".to_string(),
            SaveState::Error(msg) => format!("Error: {msg}"),
            SaveState::Saved => {
                if self.dirty() {
                    "Dirty".to_string()
                } else {
                    "Saved".to_string()
                }
            }
        }
    }

    /// Aplica UM evento já drenado pela casca (dono único da fila quando
    /// embutido) ao `save_state` desta nota. `IndexStateChanged` é dos
    /// painéis e `VaultChanged` resolve as abas no shell (F4 fatia 5).
    /// `RecoveryAvailable` lê o journal pelo serviço (fatia 15).
    pub fn on_service_event(&mut self, event: &ServiceEvent) {
        match event {
            ServiceEvent::SaveFinished {
                rel,
                success,
                error,
            } => {
                if rel == &self.rel {
                    if *success {
                        // O evento não carrega o texto: quem confirma a base
                        // é o texto submetido ao save_async (a pessoa pode
                        // ter digitado mais durante a escrita — `saved_text`
                        // espelha o disco, o trabalho segue sujo se divergir).
                        if let Some(submitted) = self.pending_save_text.take() {
                            self.saved_text = Rc::new(submitted);
                        }
                        self.banners.save_error = None;
                        self.banners.clear_external_notice();
                        self.save_state = SaveState::Saved;
                    } else {
                        self.pending_save_text = None;
                        let message = error
                            .clone()
                            .unwrap_or_else(|| "falha ao salvar".to_string());
                        self.banners.save_error = Some(message.clone());
                        self.save_state = SaveState::Error(message);
                    }
                }
            }
            ServiceEvent::ExternalChangeDetected { rel } => {
                if rel == &self.rel {
                    // Classificação da fatia 15: sujo = conflito (3 escolhas),
                    // limpo = aviso externo (carregar/manter).
                    if self.banners.notice_external(self.dirty())
                        == crate::session_ui::ExternalBanner::Conflict
                    {
                        self.save_state =
                            SaveState::Error("conflito externo detectado".to_string());
                    }
                }
                if self.metrics_enabled {
                    eprintln!("NEXUS_GPUI_METRICS events_external rel={rel}");
                }
            }
            ServiceEvent::RecoveryAvailable { rel } => {
                if rel == &self.rel {
                    self.check_recovery_now();
                }
            }
            ServiceEvent::IndexStateChanged { .. } | ServiceEvent::VaultChanged { .. } => {}
        }
    }

    /// Drena `poll_events` do servico (compartilhado entre abas) e traduz o
    /// que for desta nota para `save_state` (F3: barra de estado).
    ///
    /// Embutido na casca, NÃO drena: a fila é do `WorkspaceView` (fatia 5),
    /// que distribui cada evento uma vez — drenar aqui roubaria o
    /// `VaultChanged` das abas. Fora da casca (spike), mantém o dreno local.
    pub fn poll_service_events(&mut self) {
        if self.embedded {
            return;
        }
        let events = self.service.borrow_mut().poll_events();
        for event in &events {
            self.on_service_event(event);
        }
    }

    /// Aponta a aba para o novo `rel` depois de renomear/mover pelo serviço
    /// (fatia 5): o texto vivo e a base salva não mudam — o arquivo é o
    /// mesmo, só mudou de caminho — então sujo/salvo seguem corretos.
    pub fn retarget(&mut self, rel: &str, file_name: &str, cx: &mut Context<Self>) {
        self.rel = rel.to_string();
        self.file_name = file_name.to_string();
        cx.notify();
    }

    /// Largura do wrap descontando paddings E a coluna do gutter (que só
    /// existe no modo Edição, como no egui): texto, cursor e mouse
    /// concordam em pixels nos dois modos.
    fn wrap_width(&self) -> Pixels {
        let state = self.layout.borrow();
        let w = state.viewport_w;
        let gutter = if self.read_mode {
            0.0
        } else {
            layout::gutter_width(state.lines.line_count())
        };
        drop(state);
        let total_pad = 2.0 * PAD_X + gutter;
        let w = if w > total_pad {
            // Mesma coluna do prepaint (teto de 760px na leitura).
            read_wrap_width(w, gutter, self.read_mode)
        } else {
            800.0
        };
        px(w.max(10.0))
    }

    /// Molda (ou reaproveita do cache) a linha lógica pedida.
    fn wrapped_for(
        &self,
        line_ix: usize,
        wrap_width: Pixels,
        text_system: &gpui::WindowTextSystem,
    ) -> Option<Arc<WrappedLine>> {
        let mut state = self.layout.borrow_mut();
        Self::wrapped_in_state(
            WrapCtx {
                text: &self.text,
                marked: &self.buffer.marked,
                note: &self.note,
                theme: &self.theme,
                body_px: self.body_px,
            },
            &mut state,
            line_ix,
            wrap_width,
            text_system,
        )
    }

    fn wrapped_in_state(
        ctx: WrapCtx,
        state: &mut LayoutState,
        line_ix: usize,
        wrap_width: Pixels,
        text_system: &gpui::WindowTextSystem,
    ) -> Option<Arc<WrappedLine>> {
        let text = ctx.text;
        let range = state.lines.content_range(line_ix, text.len());
        let shaped_end = if text[range.clone()].ends_with('\r') {
            range.end - 1
        } else {
            range.end
        };
        let shaped_len = shaped_end - range.start;
        let code_tokens = code_tokens_for_line(
            text,
            ctx.note.highlights(),
            range.start,
            shaped_end,
            &mut state.code_tokens,
        );
        let runs = highlight::runs_for_line(
            range.start,
            shaped_len,
            ctx.note.highlights(),
            ctx.marked.clone(),
            ctx.theme,
            &code_tokens,
        );
        state.wrap.get_or_shape(
            line_ix,
            &text[range.start..shaped_end],
            &runs,
            px(ctx.body_px),
            wrap_width,
            text_system,
        )
    }

    fn shaped_len_of(&self, line_ix: usize) -> usize {
        let state = self.layout.borrow();
        let range = state.lines.content_range(line_ix, self.text.len());
        let mut len = range.end - range.start;
        if len > 0 && self.text.as_bytes().get(range.end - 1) == Some(&b'\r') {
            len -= 1;
        }
        len
    }

    /// (linha lógica, linha visual, x do cursor) para o cursor atual.
    fn cursor_visual(&self, text_system: &gpui::WindowTextSystem) -> Option<(usize, usize, f32)> {
        let cursor = self.buffer.cursor();
        let line_ix = self.layout.borrow().lines.line_of_byte(cursor);
        let wrapped = self.wrapped_for(line_ix, self.wrap_width(), text_system)?;
        let start = self.layout.borrow().lines.starts[line_ix];
        let local = (cursor - start).min(self.shaped_len_of(line_ix));
        let pos = wrapped.position_for_index(local, px(self.body_line_px()))?;
        Some((
            line_ix,
            (f32::from(pos.y) / self.body_line_px()) as usize,
            f32::from(pos.x),
        ))
    }

    fn ensure_cursor_visible(&self, text_system: &gpui::WindowTextSystem) {
        let Some((line_ix, row, _x)) = self.cursor_visual(text_system) else {
            return;
        };
        let wrap_w = self.wrap_width();
        let mut state = self.layout.borrow_mut();
        if line_ix < state.scroll_line {
            state.scroll_line = line_ix;
            state.scroll_sub_px = row as f32 * self.body_line_px();
            return;
        }
        if line_ix == state.scroll_line {
            let top = row as f32 * self.body_line_px();
            if top < state.scroll_sub_px {
                state.scroll_sub_px = top;
            }
            return;
        }
        let viewport_h = state.viewport_h;
        if viewport_h <= 0.0 {
            return;
        }
        // Longe demais: salta direto (moldar o caminho inteiro é o preço do
        // Ctrl+End; o cache paga isso uma vez só).
        if line_ix - state.scroll_line > 200 {
            state.scroll_line = line_ix;
            state.scroll_sub_px = row as f32 * self.body_line_px();
            return;
        }
        // Perto: avança linha a linha até a linha do cursor caber.
        let mut top = -(state.scroll_sub_px);
        let mut lx = state.scroll_line;
        while lx < line_ix {
            let rows = Self::wrapped_in_state(
                WrapCtx {
                    text: &self.text,
                    marked: &self.buffer.marked,
                    note: &self.note,
                    theme: &self.theme,
                    body_px: self.body_px,
                },
                &mut state,
                lx,
                wrap_w,
                text_system,
            )
            .map(|w| visual_rows(&w))
            .unwrap_or(1);
            top += rows as f32 * self.body_line_px();
            lx += 1;
        }
        top += row as f32 * self.body_line_px();
        while top >= viewport_h && state.scroll_line < line_ix {
            let scroll_line = state.scroll_line;
            let rows = Self::wrapped_in_state(
                WrapCtx {
                    text: &self.text,
                    marked: &self.buffer.marked,
                    note: &self.note,
                    theme: &self.theme,
                    body_px: self.body_px,
                },
                &mut state,
                scroll_line,
                wrap_w,
                text_system,
            )
            .map(|w| visual_rows(&w))
            .unwrap_or(1);
            let advance = rows as f32 * self.body_line_px() - state.scroll_sub_px;
            state.scroll_line += 1;
            state.scroll_sub_px = 0.0;
            top -= advance;
        }
    }

    /// Funil único de edição. `record_undo` grava o inverso e limpa o redo.
    fn apply_replacement(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        new_cursor: usize,
        record_undo: bool,
        need_visible: Option<&gpui::WindowTextSystem>,
    ) -> EditOutcome {
        self.apply_replacement_inner(
            range,
            replacement,
            new_cursor,
            record_undo,
            None,
            need_visible,
        )
    }

    /// `apply_replacement` com o `UndoRecord` já construído por quem chama
    /// (troca do documento inteiro: UM registro só — um desfazer volta ao
    /// texto anterior inteiro).
    #[allow(clippy::too_many_arguments)]
    fn apply_replacement_inner(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        new_cursor: usize,
        record_undo: bool,
        prebuilt_record: Option<UndoRecord>,
        need_visible: Option<&gpui::WindowTextSystem>,
    ) -> EditOutcome {
        let t0 = Instant::now();
        let range = range.start.min(self.text.len())..range.end.min(self.text.len());
        let removed = self.text[range.clone()].to_string();
        let new_text = spliced(&self.text, &range, replacement);
        let t_splice = t0.elapsed();
        let t_svc = Instant::now();
        let highlights_before: &[HighlightSpan] = self.note.highlights();
        let outcome = apply_edit(&self.text, &new_text, highlights_before, new_cursor);
        let svc_dur = t_svc.elapsed();

        let delta = outcome.delta.clone();
        // O texto novo mora em `self.note.text` só durante o reprocesso dos
        // highlights (a fronteira lê o texto dali); em seguida ele volta para
        // a nossa alocação única via `Rc`, sem cópia integral estacionária.
        self.note.text = new_text;
        if !outcome.invalidated_highlights.is_empty() {
            let map = |old: usize| -> usize {
                if old <= delta.range.start {
                    old
                } else if old >= delta.range.end {
                    old + delta.insertion.len() - (delta.range.end - delta.range.start)
                } else {
                    delta.range.start + delta.insertion.len()
                }
            };
            let lo = outcome
                .invalidated_highlights
                .iter()
                .map(|r| r.start)
                .min()
                .unwrap_or(0);
            let hi = outcome
                .invalidated_highlights
                .iter()
                .map(|r| r.end)
                .max()
                .unwrap_or(0);
            let _ = self.note.highlights_in_range(map(lo)..map(hi));
        }

        if record_undo {
            let record = prebuilt_record.unwrap_or(UndoRecord {
                range: range.clone(),
                removed: removed.clone(),
                inserted: replacement.to_string(),
                selection_before: self.buffer.selection.clone(),
                reversed_before: self.buffer.reversed,
            });
            self.undo_stack.push(record);
            if self.undo_stack.len() > 200 {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
        let t_note = t_svc.elapsed();
        self.text = Rc::new(std::mem::take(&mut self.note.text));
        // Toda mutação pelo funil (inclusive undo/redo) rearma o debounce de
        // autosave e o journal de recovery (fatia 15).
        self.last_change_at = Some(Instant::now());
        self.buffer.set_cursor(&self.text, outcome.selection_byte);
        let t_lines = Instant::now();
        {
            let mut state = self.layout.borrow_mut();
            state
                .lines
                .splice_edit(&range, replacement, &removed, &self.text);
            let last = state.lines.line_count().saturating_sub(1);
            if state.scroll_line > last {
                state.scroll_line = last;
            }
        }
        let lines_dur = t_lines.elapsed();
        let t_rest = Instant::now();
        self.refresh_completion();
        if let Some(ts) = need_visible {
            self.ensure_cursor_visible(ts);
        }
        let rest_dur = t_rest.elapsed();
        if self.metrics_enabled {
            eprintln!(
                "NEXUS_GPUI_METRICS phases_us splice={} svc={} note={} lines={} rest={} total={}",
                t_splice.as_micros(),
                svc_dur.as_micros(),
                t_note.as_micros().saturating_sub(svc_dur.as_micros()),
                lines_dur.as_micros(),
                rest_dur.as_micros(),
                t0.elapsed().as_micros()
            );
        }
        self.metrics(
            "apply_edit",
            t0,
            format!("len={} range={range:?}", self.text.len()),
        );
        outcome
    }

    fn replace_selection(
        &mut self,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_mode {
            return;
        }
        let range = self.buffer.selection.clone();
        let cursor = range.start + replacement.len();
        self.apply_replacement(
            range.clone(),
            replacement,
            cursor,
            true,
            Some(window.text_system()),
        );
        self.buffer.marked = None;
        self.goal_x = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn move_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_mode {
            return;
        }
        self.buffer.set_cursor(&self.text, offset);
        self.goal_x = None;
        self.refresh_completion();
        self.ensure_cursor_visible(window.text_system());
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_mode {
            return;
        }
        let anchor = if self.buffer.reversed {
            self.buffer.selection.end
        } else {
            self.buffer.selection.start
        };
        let offset = offset.min(self.text.len());
        if offset < anchor {
            self.buffer.set_selection(&self.text, offset..anchor, true);
        } else {
            self.buffer.set_selection(&self.text, anchor..offset, false);
        }
        self.goal_x = None;
        self.refresh_completion();
        self.ensure_cursor_visible(window.text_system());
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn do_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_mode {
            return;
        }
        let Some(rec) = self.undo_stack.pop() else {
            return;
        };
        let inserted_range = rec.range.start..rec.range.start + rec.inserted.len();
        let sel = rec.selection_before.clone();
        let rev = rec.reversed_before;
        self.apply_replacement(
            inserted_range,
            &rec.removed,
            sel.start,
            false,
            Some(window.text_system()),
        );
        self.buffer.set_selection(&self.text, sel, rev);
        self.buffer.marked = None;
        self.redo_stack.push(rec);
        self.goal_x = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn do_redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_mode {
            return;
        }
        let Some(rec) = self.redo_stack.pop() else {
            return;
        };
        let removed_range = rec.range.start..rec.range.start + rec.removed.len();
        let cursor = rec.range.start + rec.inserted.len();
        self.apply_replacement(
            removed_range,
            &rec.inserted,
            cursor,
            false,
            Some(window.text_system()),
        );
        self.buffer.marked = None;
        self.undo_stack.push(rec);
        self.goal_x = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn refresh_completion(&mut self) {
        if self.buffer.marked.is_some() {
            self.completion = None;
            return;
        }
        let cursor = self.buffer.cursor();
        // Pré-checagem por linha: o popup do spike é por linha lógica. Sem
        // `[[` nem `#` na linha do cursor, nem chamamos o serviço — a busca
        // dele varre o prefixo inteiro e custaria ~dezenas de ms por tecla
        // numa nota de 13 MB (medido no bench F-08).
        let line_start = self.text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let line_prefix = &self.text[line_start..cursor];
        if !line_prefix.contains("[[") && !line_prefix.contains('#') {
            self.completion = None;
            return;
        }
        let Some(trigger) = detect_completion(&self.text, cursor) else {
            self.completion = None;
            return;
        };
        if self.completion_dismissed_start == Some(trigger.replace_range.start) {
            self.completion = None;
            return;
        }
        // F4 fatia 4a: itens do índice REAL do serviço (títulos do
        // `graph_snapshot` + tags), cacheados por revisão do índice —
        // o `completion_index` falso do spike foi aposentado (§3.8.1).
        let items = {
            let service = self.service.borrow();
            self.completion_cache.items(&service, &trigger, 8)
        };
        if items.is_empty() {
            self.completion = None;
            return;
        }
        let selected = self
            .completion
            .as_ref()
            .filter(|p| p.trigger_start == trigger.replace_range.start)
            .map(|p| p.selected.min(items.len() - 1))
            .unwrap_or(0);
        self.completion = Some(CompletionPopup {
            trigger_start: trigger.replace_range.start,
            items,
            selected,
        });
    }

    fn accept_completion(
        &mut self,
        at: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(popup) = self.completion.clone() else {
            return;
        };
        let Some(item) = at
            .and_then(|i| popup.items.get(i))
            .or_else(|| popup.selected_item())
            .cloned()
        else {
            return;
        };
        let cursor = item.replace_range.start + item.insert_text.len();
        self.apply_replacement(
            item.replace_range.clone(),
            &item.insert_text,
            cursor,
            true,
            Some(window.text_system()),
        );
        self.completion = None;
        self.completion_dismissed_start = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn dismiss_completion(&mut self, cx: &mut Context<Self>) {
        if let Some(popup) = &self.completion {
            self.completion_dismissed_start = Some(popup.trigger_start);
        }
        self.completion = None;
        cx.notify();
    }

    // ---- ações de teclado ----

    fn on_backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_mode {
            return;
        }
        if !self.buffer.selection.is_empty() {
            self.replace_selection("", window, cx);
            return;
        }
        let cursor = self.buffer.cursor();
        let prev = self.buffer.previous_boundary(&self.text, cursor);
        if prev < cursor {
            self.apply_replacement(prev..cursor, "", prev, true, Some(window.text_system()));
            self.after_text_change(window, cx);
        } else {
            window.play_system_bell();
        }
    }

    fn on_delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_mode {
            return;
        }
        if !self.buffer.selection.is_empty() {
            self.replace_selection("", window, cx);
            return;
        }
        let cursor = self.buffer.cursor();
        let next = self.buffer.next_boundary(&self.text, cursor);
        if next > cursor {
            self.apply_replacement(cursor..next, "", cursor, true, Some(window.text_system()));
            self.after_text_change(window, cx);
        } else {
            window.play_system_bell();
        }
    }

    fn after_text_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.marked = None;
        self.goal_x = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn on_left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if !self.buffer.selection.is_empty() {
            self.move_to(self.buffer.selection.start, window, cx);
        } else {
            self.move_to(
                self.buffer
                    .previous_boundary(&self.text, self.buffer.cursor()),
                window,
                cx,
            );
        }
    }

    fn on_right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if !self.buffer.selection.is_empty() {
            self.move_to(self.buffer.selection.end, window, cx);
        } else {
            self.move_to(
                self.buffer.next_boundary(&self.text, self.buffer.cursor()),
                window,
                cx,
            );
        }
    }

    fn on_word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(
            self.buffer
                .previous_word_boundary(&self.text, self.buffer.cursor()),
            window,
            cx,
        );
    }

    fn on_word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(
            self.buffer
                .next_word_boundary(&self.text, self.buffer.cursor()),
            window,
            cx,
        );
    }

    fn on_select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(
            self.buffer
                .previous_boundary(&self.text, self.buffer.cursor()),
            window,
            cx,
        );
    }

    fn on_select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(
            self.buffer.next_boundary(&self.text, self.buffer.cursor()),
            window,
            cx,
        );
    }

    fn on_select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(
            self.buffer
                .previous_word_boundary(&self.text, self.buffer.cursor()),
            window,
            cx,
        );
    }

    fn on_select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(
            self.buffer
                .next_word_boundary(&self.text, self.buffer.cursor()),
            window,
            cx,
        );
    }

    fn visual_row_range(
        &self,
        line_ix: usize,
        row: usize,
        window: &Window,
    ) -> Option<(usize, usize)> {
        let wrapped = self.wrapped_for(line_ix, self.wrap_width(), window.text_system())?;
        let start_byte = self.layout.borrow().lines.starts[line_ix];
        let shaped_len = self.shaped_len_of(line_ix);
        let at = |x: f32, y: f32| -> usize {
            match wrapped.closest_index_for_position(point(px(x), px(y)), px(self.body_line_px())) {
                Ok(i) | Err(i) => i.min(shaped_len),
            }
        };
        let y = row as f32 * self.body_line_px();
        Some((
            start_byte + at(0.0, y),
            start_byte + at(99999.0, y + self.body_line_px() / 2.0),
        ))
    }

    fn on_home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.buffer.cursor();
        let line_ix = self.layout.borrow().lines.line_of_byte(cursor);
        let fallback = self.layout.borrow().lines.starts[line_ix];
        if let Some((row_start, _)) = self
            .cursor_visual(window.text_system())
            .and_then(|(l, r, _)| self.visual_row_range(l, r, window))
        {
            self.move_to(row_start, window, cx);
        } else {
            self.move_to(fallback, window, cx);
        }
    }

    fn on_end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, row_end)) = self
            .cursor_visual(window.text_system())
            .and_then(|(l, r, _)| self.visual_row_range(l, r, window))
        {
            self.move_to(row_end, window, cx);
        }
    }

    fn on_select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((row_start, _)) = self
            .cursor_visual(window.text_system())
            .and_then(|(l, r, _)| self.visual_row_range(l, r, window))
        {
            self.select_to(row_start, window, cx);
        }
    }

    fn on_select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, row_end)) = self
            .cursor_visual(window.text_system())
            .and_then(|(l, r, _)| self.visual_row_range(l, r, window))
        {
            self.select_to(row_end, window, cx);
        }
    }

    fn vertical_move(
        &mut self,
        dir: i32,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !extend && self.completion.is_some() {
            if dir < 0 {
                if let Some(p) = &mut self.completion {
                    p.move_up();
                }
            } else if let Some(p) = &mut self.completion {
                p.move_down();
            }
            cx.notify();
            return;
        }
        let ts = window.text_system();
        let Some((line_ix, row, x)) = self.cursor_visual(ts) else {
            return;
        };
        let goal = *self.goal_x.get_or_insert(x);
        let wrap_w = self.wrap_width();
        let target: usize = if dir < 0 {
            if row > 0 {
                self.byte_at_visual(line_ix, row - 1, goal, window)
            } else if line_ix > 0 {
                let prev = line_ix - 1;
                let rows = self
                    .wrapped_for(prev, wrap_w, ts)
                    .map(|w| visual_rows(&w))
                    .unwrap_or(1);
                self.byte_at_visual(prev, rows - 1, goal, window)
            } else {
                0
            }
        } else if row + 1
            < self
                .wrapped_for(line_ix, wrap_w, ts)
                .map(|w| visual_rows(&w))
                .unwrap_or(1)
        {
            self.byte_at_visual(line_ix, row + 1, goal, window)
        } else {
            let count = self.layout.borrow().lines.line_count();
            if line_ix + 1 < count {
                self.byte_at_visual(line_ix + 1, 0, goal, window)
            } else {
                self.text.len()
            }
        };
        if extend {
            self.select_to(target, window, cx);
        } else {
            self.move_to(target, window, cx);
        }
        self.goal_x = Some(goal);
        let _ = wrap_w;
    }

    fn byte_at_visual(&self, line_ix: usize, row: usize, x_px: f32, window: &Window) -> usize {
        let Some(wrapped) = self.wrapped_for(line_ix, self.wrap_width(), window.text_system())
        else {
            return self.layout.borrow().lines.starts[line_ix];
        };
        let start = self.layout.borrow().lines.starts[line_ix];
        let y = row as f32 * self.body_line_px();
        let local = match wrapped
            .closest_index_for_position(point(px(x_px), px(y)), px(self.body_line_px()))
        {
            Ok(i) | Err(i) => i.min(self.shaped_len_of(line_ix)),
        };
        start + local
    }

    fn on_up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(-1, false, window, cx);
    }
    fn on_down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(1, false, window, cx);
    }
    fn on_select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(-1, true, window, cx);
    }
    fn on_select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(1, true, window, cx);
    }

    fn on_page(&mut self, dir: i32, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.layout.borrow();
        let visible = (state.viewport_h / self.body_line_px()).max(1.0) as i64;
        let line_ix = state.lines.line_of_byte(self.buffer.cursor()) as i64;
        let count = state.lines.line_count() as i64;
        let start_byte_cursor = self.buffer.cursor() - state.lines.starts[line_ix as usize];
        drop(state);
        let target_line = (line_ix + dir as i64 * visible).clamp(0, count - 1) as usize;
        let st = self.layout.borrow();
        let start = st.lines.starts[target_line];
        let len = st.lines.content_range(target_line, self.text.len());
        drop(st);
        self.move_to(
            start + start_byte_cursor.min(len.end - len.start),
            window,
            cx,
        );
    }

    fn on_page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.on_page(-1, window, cx);
    }
    fn on_page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.on_page(1, window, cx);
    }

    fn on_select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer
            .set_selection(&self.text, 0..self.text.len(), false);
        self.goal_x = None;
        self.ensure_cursor_visible(window.text_system());
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn on_undo(&mut self, _: &UndoAction, window: &mut Window, cx: &mut Context<Self>) {
        self.do_undo(window, cx);
    }
    fn on_redo(&mut self, _: &RedoAction, window: &mut Window, cx: &mut Context<Self>) {
        self.do_redo(window, cx);
    }

    /// Grava já pelo serviço (o mesmo caminho do Ctrl+S, síncrono de
    /// propósito — fatia 15): sucesso vira a base salva; conflito/IO viram
    /// `SaveState::Error` + banner (conflito/externo ou erro com retry) e a
    /// mensagem volta para quem chamou (painel de Tarefas mostra na tela).
    /// Save assíncrono em voo é drenado antes (flush), para o worker não
    /// terminar com texto velho por cima do síncrono.
    pub(crate) fn save_now(&mut self) -> Result<(), String> {
        if self.pending_save_text.is_some() {
            self.flush_saves();
        }
        self.save_state = SaveState::Saving;
        let was_dirty = self.dirty();
        let result = self
            .service
            .borrow_mut()
            .save(&self.rel, &self.text, &self.saved_text);
        match result {
            Ok(()) => {
                self.saved_text = self.text.clone();
                self.save_state = SaveState::Saved;
                self.banners.save_error = None;
                self.banners.clear_external_notice();
                Ok(())
            }
            Err(ServiceError::ConflictDetected { disk_text, .. }) => {
                self.banners.notice_external(was_dirty);
                let message = "conflito externo: o disco mudou (não sobrescrevi)".to_string();
                self.save_state = SaveState::Error(message.clone());
                eprintln!(
                    "NEXUS_GPUI_METRICS conflict disk_len={} local_len={}",
                    disk_text.len(),
                    self.text.len()
                );
                Err(message)
            }
            Err(e) => {
                let message = crate::shell::service_error_message(&e);
                self.banners.save_error = Some(message.clone());
                self.save_state = SaveState::Error(format!("falha ao salvar: {message}"));
                eprintln!("NEXUS_GPUI_METRICS save_error={e:?}");
                Err(format!("falha ao salvar: {message}"))
            }
        }
    }

    /// Banners de sessão desta aba (§3.5): a casca pinta os da aba ativa.
    pub(crate) fn banners(&self) -> &TabBanners {
        &self.banners
    }

    /// Submete o texto corrente ao `save_async` do serviço. Pré-condição:
    /// sem save em voo. Conflito imediato do serviço vira banner
    /// (conflito/externo pela classificação); fila fechada/IO viram o
    /// banner de erro com retry — nunca silencioso.
    fn submit_save_async(&mut self) -> Result<(), String> {
        debug_assert!(self.pending_save_text.is_none());
        let text = (*self.text).clone();
        match self
            .service
            .borrow_mut()
            .save_async(&self.rel, &text, &self.saved_text)
        {
            Ok(()) => {
                self.pending_save_text = Some(text);
                self.save_state = SaveState::Saving;
                Ok(())
            }
            Err(ServiceError::ConflictDetected { .. }) => {
                self.banners.notice_external(self.dirty());
                let message = "conflito externo: o disco mudou (não sobrescrevi)".to_string();
                self.save_state = SaveState::Error(message.clone());
                Err(message)
            }
            Err(e) => {
                let message = crate::shell::service_error_message(&e);
                self.banners.save_error = Some(message.clone());
                self.save_state = SaveState::Error(format!("falha ao salvar: {message}"));
                Err(format!("falha ao salvar: {message}"))
            }
        }
    }

    /// Enfileira gravação se houver texto sujo e nenhum save em voo
    /// (autosave já disparado, preparação de flush no fechar/sair).
    /// `Ok(true)` = submeteu agora.
    pub(crate) fn submit_pending_if_dirty(&mut self) -> Result<bool, String> {
        if self.pending_save_text.is_some() || !self.dirty() {
            return Ok(false);
        }
        self.submit_save_async()?;
        Ok(true)
    }

    /// Tick de autosave (fatia 15): chamado pela casca no relógio dela; o
    /// instante é injetado para o debounce ser testável sem dormir. Erro de
    /// submissão desarma a próxima tentativa até a próxima edição ou ação
    /// explícita (nada de laço de retry a cada tick; o banner fica).
    pub(crate) fn autosave_tick(
        &mut self,
        now: Instant,
        interval_ms: u64,
    ) -> Result<AutosaveOutcome, String> {
        if self.pending_save_text.is_some()
            || !autosave_due(self.dirty(), self.last_change_at, now, interval_ms)
        {
            return Ok(AutosaveOutcome::Idle);
        }
        match self.submit_save_async() {
            Ok(()) => Ok(AutosaveOutcome::Submitted),
            Err(message) => {
                self.last_change_at = None;
                Err(message)
            }
        }
    }

    /// Tick do journal de recovery: escreve o rascunho sujo pelo serviço
    /// quando o texto parou e o throttle de 2 s deixou (nunca por
    /// keystroke). Falha de escrita é silenciosa aqui — o banner de erro de
    /// save não deve nascer de um best-effort de journal (o egui também
    /// ignora) — mas fica métrica no stderr.
    pub(crate) fn recovery_tick(&mut self, now: Instant) -> bool {
        if !recovery_write_due(
            self.dirty(),
            self.last_change_at,
            self.last_recovery_at,
            now,
        ) {
            return false;
        }
        match self.service.borrow().write_recovery(&self.rel, &self.text) {
            Ok(()) => {
                self.last_recovery_at = Some(now);
                true
            }
            Err(e) => {
                eprintln!(
                    "NEXUS_GPUI_METRICS recovery_write_error rel={} err={e:?}",
                    self.rel
                );
                false
            }
        }
    }

    /// Aplica UM desfecho de `flush()` do serviço a esta aba (a casca chama
    /// em lote no fechar/sair; aqui só o `rel` desta nota interessa).
    pub(crate) fn apply_flush_result(
        &mut self,
        rel: &str,
        result: Result<(), ServiceError>,
    ) -> Result<(), String> {
        if rel != self.rel {
            return Ok(());
        }
        match result {
            Ok(()) => {
                if let Some(submitted) = self.pending_save_text.take() {
                    self.saved_text = Rc::new(submitted);
                }
                self.banners.save_error = None;
                self.banners.clear_external_notice();
                self.save_state = SaveState::Saved;
                Ok(())
            }
            Err(ServiceError::ConflictDetected { .. }) => {
                self.pending_save_text = None;
                self.banners.notice_external(self.dirty());
                let message = "conflito externo: o disco mudou (não sobrescrevi)".to_string();
                self.save_state = SaveState::Error(message.clone());
                Err(message)
            }
            Err(e) => {
                self.pending_save_text = None;
                let message = crate::shell::service_error_message(&e);
                self.banners.save_error = Some(message.clone());
                self.save_state = SaveState::Error(format!("falha ao salvar: {message}"));
                Err(format!("falha ao salvar: {message}"))
            }
        }
    }

    /// Drena o `flush()` do serviço aplicando só os desfechos desta aba
    /// (os de outras abas chegam também como `SaveFinished` no poll).
    /// Devolve `(rel, resultado)` convertidos para exibição.
    pub(crate) fn flush_saves(&mut self) -> Vec<(String, Result<(), String>)> {
        let results = self.service.borrow_mut().flush();
        let mut out = Vec::new();
        for (rel, result) in results {
            let expected = rel == self.rel;
            let applied = self.apply_flush_result(&rel, result);
            if expected {
                out.push((rel, applied));
            }
        }
        out
    }

    /// Flush antes de fechar a aba (fatia 15, como o `close_tab` do egui
    /// que enfileira o sujo): submete o que estiver sujo e drena a fila.
    /// Conflito/erro devolvem `Err` COM a aba intacta (banner já montado
    /// nela) — quem chama não remove a aba.
    pub(crate) fn flush_before_close(&mut self) -> Result<(), String> {
        loop {
            if self.pending_save_text.is_none() {
                if !self.dirty() {
                    return Ok(());
                }
                self.submit_save_async()?;
            }
            // A chamada é síncrona: ninguém digita durante o flush, então
            // `saved_text` converge para `text` numa volta (ou o `?` sai
            // com o erro honesto do serviço).
            for (_, result) in self.flush_saves() {
                result?;
            }
        }
    }

    /// Troca o texto inteiro POR FORA do funil de edição registrado:
    /// resolução de conflito, carregar externo e restaurar recovery.
    /// Sem `UndoRecord` — e as pilhas são limpas de propósito, porque um
    /// registro antigo referencia offsets do texto anterior; fingir que
    /// Ctrl+Z desfaz a troca corromperia o documento. Cursor/seleção caem
    /// no mesmo byte (aparado à fronteira do texto novo), sem perder o
    /// lugar de forma arbitrária.
    fn replace_text_outside_funnel(&mut self, new_text: &str) {
        let cursor = buffer::floor_boundary(new_text, self.buffer.cursor().min(new_text.len()));
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.completion = None;
        self.buffer.marked = None;
        self.apply_replacement_inner(0..self.text.len(), new_text, cursor, false, None, None);
        self.buffer.set_cursor(&self.text, cursor);
    }

    /// Resolve o conflito registrado no serviço pela escolha do usuário
    /// (Local/Merged gravam lá; External adota o disco). O texto resultante
    /// entra por fora do funil (sem undo — ver
    /// `replace_text_outside_funnel`) e vira a nova base salva, porque o
    /// serviço já o colocou no disco. Sem conflito ativo no serviço, o
    /// banner é velho: limpa e devolve o erro honesto.
    pub(crate) fn resolve_conflict_choice(
        &mut self,
        choice: ResolutionChoice,
    ) -> Result<String, String> {
        let local = (*self.text).clone();
        let result = {
            self.service
                .borrow_mut()
                .resolve_conflict(&self.rel, choice, &local)
        };
        match result {
            Ok(resolved) => {
                self.replace_text_outside_funnel(&resolved);
                self.saved_text = self.text.clone();
                self.pending_save_text = None;
                self.last_change_at = None;
                self.banners.clear_external_notice();
                self.banners.save_error = None;
                self.save_state = SaveState::Saved;
                Ok(resolved)
            }
            Err(e @ ServiceError::NoActiveConflict { .. }) => {
                self.banners.conflict = false;
                Err(crate::shell::service_error_message(&e))
            }
            Err(e) => Err(crate::shell::service_error_message(&e)),
        }
    }

    /// Carrega a versão do disco (banner externo): relê pelo serviço
    /// (`open_note`), troca o texto por fora do funil e adota o disco como
    /// base salva. Erro de leitura vira banner de erro com retry.
    pub(crate) fn load_external_version(&mut self) -> Result<(), String> {
        let result = {
            self.service
                .borrow()
                .open_note(&self.rel)
                .map(|note| note.text)
        };
        match result {
            Ok(disk) => {
                self.replace_text_outside_funnel(&disk);
                self.saved_text = self.text.clone();
                self.pending_save_text = None;
                self.last_change_at = None;
                self.banners.clear_external_notice();
                self.banners.save_error = None;
                self.save_state = SaveState::Saved;
                Ok(())
            }
            Err(e) => {
                let message = crate::shell::service_error_message(&e);
                self.banners.save_error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Mantém a versão local diante do aviso externo: só dispensa o
    /// banner. A base salva NÃO muda — a próxima tentativa de save diverge
    /// do disco e o serviço registra o conflito (banner de três escolhas),
    /// sem sobrescrever nada por baixo.
    pub(crate) fn keep_external_version(&mut self) {
        self.banners.external = false;
    }

    /// Lê o journal de recovery pelo serviço e monta (ou não) o banner:
    /// diferente do disco e do trabalho = oferece; igual ao salvo =
    /// obsoleto, descarta no serviço sem banner.
    pub(crate) fn check_recovery_now(&mut self) {
        let journal = self.service.borrow().check_recovery(&self.rel);
        match recovery_decision(journal.as_deref(), &self.saved_text, &self.text) {
            RecoveryDecision::Offer(draft) => self.banners.recovery = Some(draft),
            RecoveryDecision::Obsolete => {
                let _ = self.service.borrow_mut().discard_recovery(&self.rel);
                self.banners.recovery = None;
            }
            RecoveryDecision::None => {}
        }
    }

    /// Restaura o rascunho do journal como texto SUJO, por fora do funil:
    /// NÃO salva sozinho (o save vem do próximo gesto/autosave no
    /// intervalo, como uma digitação) e o journal continua no disco até o
    /// save confirmado (o serviço limpa) ou um descarte explícito.
    pub(crate) fn restore_recovery(&mut self) -> Result<(), String> {
        let Some(draft) = self.banners.recovery.take() else {
            return Err("não há rascunho de recovery para restaurar".to_string());
        };
        self.replace_text_outside_funnel(&draft);
        self.banners.save_error = None;
        Ok(())
    }

    /// Descarta o journal no serviço; o banner só sai com a confirmação —
    /// erro devolve a mensagem e o banner fica para tentar de novo.
    pub(crate) fn discard_recovery(&mut self) -> Result<(), String> {
        match self.service.borrow_mut().discard_recovery(&self.rel) {
            Ok(()) => {
                self.banners.recovery = None;
                Ok(())
            }
            Err(e) => Err(crate::shell::service_error_message(&e)),
        }
    }

    /// Botão "Tentar salvar de novo" do banner de erro: save síncrono já,
    /// pelo mesmo caminho do Ctrl+S.
    pub(crate) fn retry_save(&mut self) -> Result<(), String> {
        self.banners.save_error = None;
        self.save_now()
    }

    /// Dev (`--session`, fatia 15): anexa texto sujo pelo funil interno,
    /// sem salvação — a casca completa o cenário (disco externo/save_now).
    pub(crate) fn seed_demo_dirty_text(&mut self, extra: &str) {
        let new_text = format!("{}{extra}", self.text);
        let cursor = self.buffer.cursor().min(new_text.len());
        self.apply_replacement_inner(0..self.text.len(), &new_text, cursor, false, None, None);
    }

    /// Dev (`--session=save-error`): banner de erro montado sem mexer no
    /// disco, com o autosave desarmado para a captura não apagar o banner
    /// antes do `--shot`.
    pub(crate) fn seed_demo_save_error(&mut self, message: &str) {
        self.banners.save_error = Some(message.to_string());
        self.save_state = SaveState::Error(message.to_string());
        self.last_change_at = None;
    }

    /// Conclui/reabre a tarefa da linha `line` (zero-based) pelo painel de
    /// Tarefas (F4 fatia 7): mesmo funil do checkbox F-07 (`toggle_task` do
    /// core sobre o texto vivo, cursor preservado, undo gravado) e o
    /// salvamento imediato pelo serviço — sem escrita direta no arquivo.
    /// Ação explícita do painel não é bloqueada pelo modo leitura (espelha
    /// o `toggle_task_any` do egui). Linha que não é tarefa: erro honesto.
    pub fn toggle_task_line(&mut self, line: usize, cx: &mut Context<Self>) -> Result<(), String> {
        let Some((range, new_line)) = nexus_core::markdown::toggle_task(&self.text, line) else {
            return Err(
                "Essa linha não é uma tarefa — a lista pode estar desatualizada.".to_string(),
            );
        };
        let cursor = self.buffer.cursor();
        self.apply_replacement(range, &new_line, cursor, true, None);
        self.buffer.set_cursor(&self.text, cursor);
        let result = self.save_now();
        cx.notify();
        result
    }

    /// Insere um trecho no cursor substituindo a seleção (palette:
    /// inserir tabela/callout): funil único com UM undo, cursor ao fim
    /// do trecho inserido.
    pub fn insert_snippet(&mut self, snippet: &str, cx: &mut Context<Self>) {
        let range = self.buffer.selection.clone();
        let cursor = range.start + snippet.len();
        self.apply_replacement(range, snippet, cursor, true, None);
        self.buffer.set_cursor(&self.text, cursor);
        cx.notify();
    }

    /// Texto vivo da aba (painel de Propriedades, fatia 12): o frontmatter
    /// é relido daqui a cada render, nunca de uma cópia do disco.
    pub fn working_text(&self) -> &str {
        &self.text
    }

    /// Aplica o texto novo de UM gesto de propriedade (decisão §3.4) pelo
    /// funil único: documento inteiro trocado com UM `UndoRecord` — um
    /// Ctrl+Z desfaz a operação inteira — e `save_now` em seguida, como o
    /// salvamento imediato do egui ao editar o frontmatter. Texto igual ao
    /// atual é no-op sem undo nem save. O cursor é preservado por byte,
    /// aparado para uma fronteira de char do texto novo.
    pub fn apply_property_text(
        &mut self,
        new_text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if new_text == self.text.as_str() {
            return Ok(());
        }
        let (full, record) = crate::properties::whole_document_edit(
            &self.text,
            new_text,
            self.buffer.selection.clone(),
            self.buffer.reversed,
        );
        let cursor = buffer::floor_boundary(&full, self.buffer.cursor().min(full.len()));
        self.apply_replacement_inner(0..self.text.len(), &full, cursor, true, Some(record), None);
        self.buffer.set_cursor(&self.text, cursor);
        let result = self.save_now();
        cx.notify();
        result
    }

    fn on_save(&mut self, _: &SaveAction, _window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.save_now();
        self.poll_service_events();
        cx.notify();
    }

    fn on_paste(&mut self, _: &PasteAction, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_selection(&text, window, cx);
        }
    }

    fn on_copy(&mut self, _: &CopyAction, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.buffer.selection.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.text[self.buffer.selection.clone()].to_string(),
            ));
        }
    }

    fn on_cut(&mut self, _: &CutAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_mode {
            return;
        }
        if !self.buffer.selection.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.text[self.buffer.selection.clone()].to_string(),
            ));
            self.replace_selection("", window, cx);
        }
    }

    fn on_enter(&mut self, _: &EnterAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_mode {
            return;
        }
        if self.completion.is_some() {
            self.accept_completion(None, window, cx);
        } else {
            self.replace_selection("\n", window, cx);
        }
    }

    fn on_tab(&mut self, _: &TabAction, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_selection("  ", window, cx);
    }

    fn on_dismiss(&mut self, _: &DismissAction, _window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_completion(cx);
    }

    fn on_toggle_read(
        &mut self,
        _: &ToggleReadAction,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = !self.read_mode;
        self.set_read_mode(next, cx);
    }

    // ---- formatação por seleção (fatia 8, §2.5) ----

    /// Ctrl+B/Ctrl+I/Ctrl+K fiéis ao egui: `wrap_selection` sobre a seleção.
    /// Com seleção, ela continua selecionada por dentro dos marcadores; sem
    /// seleção, os marcadores entram juntos e o cursor fica no vão entre
    /// eles (onde o usuário digita o texto/link) — igual ao egui.
    fn apply_format(
        &mut self,
        before: &str,
        after: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_mode {
            return;
        }
        let range = self.buffer.selection.clone();
        let selected = self.text[range.clone()].to_string();
        let (_, inner) = wrap_selection(&self.text, range.clone(), before, after);
        let replacement = format!("{before}{selected}{after}");
        self.apply_replacement(
            range,
            &replacement,
            inner.start,
            true,
            Some(window.text_system()),
        );
        self.buffer.set_selection(&self.text, inner, false);
        self.buffer.marked = None;
        self.goal_x = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn on_bold(&mut self, _: &BoldAction, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_format("**", "**", window, cx);
    }

    fn on_italic(&mut self, _: &ItalicAction, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_format("_", "_", window, cx);
    }

    fn on_link(&mut self, _: &LinkAction, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_format("[", "]()", window, cx);
    }

    /// Linha de metadados do modo leitura (fatia 14, §2.6): chips de tag
    /// do índice (§3.1 `note_meta`, clicáveis como no egui — a casca abre
    /// a busca) e a data do disco à direita. Sem tags nem data, nada é
    /// pintado (sem aba ativa nem se chama este caminho).
    fn render_metadata_row(&mut self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let meta = self.service.borrow().note_meta(&self.rel)?;
        let date = meta.mtime.and_then(read_clean::disk_date);
        if meta.tags.is_empty() && date.is_none() {
            return None;
        }
        let mut chips = div().flex().flex_wrap().gap(px(6.0));
        for tag in &meta.tags {
            let tag_click = tag.clone();
            chips = chips.child(
                div()
                    .id(ElementId::Name(format!("read-meta-tag-{tag}").into()))
                    .cursor(CursorStyle::PointingHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _window, cx| {
                            this.pending_read_actions
                                .push(ReadClickAction::Tag(tag_click.clone()));
                            cx.notify();
                        }),
                    )
                    .child(crate::widgets::tag_chip(tag, theme)),
            );
        }
        // Card de Propriedades do cabeçalho da leitura (Fatia B): mesma
        // origem da coluna de texto centrada, borda `border_soft`, fundo
        // `card`, tags em pílula (tag_chip) e a data à direita no card.
        let margin = read_text_origin(self.layout.borrow().viewport_w, 0.0, true);
        let mut card = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(theme.border_soft)
            .bg(theme.card)
            .px(px(12.0))
            .py(px(8.0))
            .child(chips)
            .child(div().flex_1());
        if let Some(date) = date {
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(crate::icons::Icon::Clock.element(11.0, theme.faint))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.muted)
                            .child(date),
                    ),
            );
        }
        Some(div().px(px(margin)).pt(px(10.0)).pb(px(2.0)).child(card))
    }

    // ---- mouse / scroll ----

    fn index_for_mouse(&self, position: Point<Pixels>) -> usize {
        let state = self.layout.borrow();
        let Some(bounds) = &state.painted.bounds else {
            return self.buffer.cursor();
        };
        if state.painted.lines.is_empty() {
            return self.buffer.cursor();
        }
        let y_rel = f32::from(position.y) - f32::from(bounds.top());
        let x_rel = f32::from(position.x) - f32::from(bounds.left()) - state.painted.text_x;
        let first = &state.painted.lines[0];
        if y_rel < first.top {
            return first.start_byte;
        }
        for line in &state.painted.lines {
            let rows = visual_rows(&line.wrapped) as f32 * line.height_px;
            if y_rel < line.top + rows {
                let local_y = (y_rel - line.top).max(0.0);
                let idx = match line.wrapped.closest_index_for_position(
                    point(px(x_rel - line.indent_x), px(local_y)),
                    px(line.height_px),
                ) {
                    Ok(i) | Err(i) => i.min(line.shaped_len),
                };
                // idx é offset do display moldado; traduz para a fonte.
                return line.start_byte + line.display_to_source(idx);
            }
        }
        let last = state.painted.lines.last().expect("checked non-empty");
        last.start_byte + last.display_to_source(last.shaped_len)
    }

    /// Clique simples no modo leitura (fatia 14): checkbox alterna a tarefa
    /// pelo funil do painel; wiki/URL enfileiram para a casca executar
    /// (o editor não abre aba nem navegador). Clique fora de qualquer
    /// alvo é no-op — seleção de texto continua bloqueada na leitura.
    fn handle_read_click(&mut self, byte: usize, cx: &mut Context<Self>) {
        let line_ix = self.layout.borrow().lines.line_of_byte(byte);
        let (start, line_src) = {
            let state = self.layout.borrow();
            let range = state.lines.content_range(line_ix, self.text.len());
            let start = range.start;
            (start, self.text[range].to_string())
        };
        let local = byte.saturating_sub(start).min(line_src.len());
        // Título de callout com marcador de fold: o clique alterna
        // recolher/abrir (estado só da sessão, ver `callout_fold`).
        {
            let lines: Vec<&str> = self.text.split('\n').collect();
            let stack = callout_stack_for_line(&self.read_blocks, &lines, line_ix);
            if let Some(cl) = stack.last().filter(|c| c.is_title && c.fold.is_some()) {
                let next = !callout_is_open(&self.callout_fold, cl);
                let start_line = cl.start_line;
                self.callout_fold.insert(start_line, next);
                cx.notify();
                return;
            }
        }
        if read_clean::task_checkbox_at(&line_src, local).is_some() {
            // O erro de save mora no save_state da aba (barra de estado).
            let _ = self.toggle_task_line(line_ix, cx);
            return;
        }
        // Bloco de imagem no Read é só o alt: nada clicável nele.
        if matches!(
            read_line_block(&self.read_blocks, line_ix, &[]),
            Some(LineBlock::Image { .. })
        ) {
            return;
        }
        if let Some(span) = read_clean::link_at(&read_clean::link_spans(&line_src), local) {
            match &span.kind {
                read_clean::ReadLinkKind::Wiki { target } => {
                    self.pending_read_actions.push(ReadClickAction::Wiki {
                        target: target.clone(),
                    });
                }
                read_clean::ReadLinkKind::Url(url) => {
                    self.pending_read_actions
                        .push(ReadClickAction::Url(url.clone()));
                }
                read_clean::ReadLinkKind::Image { .. } => {}
            }
        }
        cx.notify();
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_mode {
            if event.click_count == 1 && !event.modifiers.shift {
                let idx = self.index_for_mouse(event.position);
                self.handle_read_click(idx, cx);
            }
            return;
        }
        self.is_selecting = true;
        window.request_virtual_keyboard();
        let idx = self.index_for_mouse(event.position);
        // F-07: clique simples sobre o checkbox alterna a tarefa (e não move
        // o cursor nem inicia seleção).
        let toggle = if event.click_count == 1 && !event.modifiers.shift {
            highlight::task_toggle_at(&self.text, self.note.highlights(), idx)
        } else {
            None
        };
        if let Some((range, next)) = toggle {
            let cursor = self.buffer.cursor();
            self.apply_replacement(
                range.clone(),
                next,
                cursor,
                true,
                Some(window.text_system()),
            );
            self.buffer.set_cursor(&self.text, cursor);
            self.is_selecting = false;
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        if event.click_count >= 2 {
            let word = self.buffer.word_at(&self.text, idx);
            self.buffer.set_selection(&self.text, word, false);
            self.goal_x = None;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        } else if event.modifiers.shift {
            self.select_to(idx, window, cx);
        } else {
            self.move_to(idx, window, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let idx = self.index_for_mouse(event.position);
            self.select_to(idx, window, cx);
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let delta_px = match event.delta {
            ScrollDelta::Pixels(p) => -f32::from(p.y),
            ScrollDelta::Lines(p) => -p.y * self.body_line_px() * 2.0,
        };
        let mut state = self.layout.borrow_mut();
        let count = state.lines.line_count();
        // Normalização aproximada na leitura (alturas variáveis): usa a
        // altura da primeira linha pintada; o acúmulo exato é o do
        // prepaint, e o scroll só escolhe por onde ele começa.
        let line_h = state
            .painted
            .lines
            .first()
            .map(|l| l.height_px)
            .filter(|h| *h > 0.0)
            .unwrap_or_else(|| self.body_line_px());
        state.scroll_sub_px += delta_px;
        while state.scroll_sub_px >= line_h && state.scroll_line + 1 < count {
            state.scroll_line += 1;
            state.scroll_sub_px -= line_h;
        }
        while state.scroll_sub_px < 0.0 && state.scroll_line > 0 {
            state.scroll_line -= 1;
            state.scroll_sub_px += line_h;
        }
        if state.scroll_sub_px < 0.0 {
            state.scroll_sub_px = 0.0;
        }
        if state.scroll_sub_px >= line_h {
            state.scroll_sub_px = line_h - 0.01;
        }
        drop(state);
        cx.notify();
    }

    /// Para o modo `--bench` do spike: vai ao fim do texto e digita `n`
    /// caracteres (edição no pior caso de varredura UTF-8/higlight).
    pub fn bench_type(
        &mut self,
        text_system: &gpui::WindowTextSystem,
        cx: &mut Context<Self>,
        n: usize,
    ) {
        self.buffer.set_cursor(&self.text, self.text.len());
        self.ensure_cursor_visible(text_system);
        for _ in 0..n {
            let cursor = self.buffer.cursor();
            let t0 = Instant::now();
            self.apply_replacement(cursor..cursor, "x", cursor + 1, false, Some(text_system));
            self.metrics("bench_key", t0, String::new());
        }
        cx.notify();
    }

    fn commit_ime_undo(&mut self, inserted_range: Range<usize>, inserted_text: &str) {
        if let Some(snap) = self.ime_snapshot.take() {
            let _ = inserted_range;
            self.undo_stack.push(UndoRecord {
                range: snap.range,
                removed: snap.removed,
                inserted: inserted_text.to_string(),
                selection_before: snap.selection_before,
                reversed_before: snap.reversed_before,
            });
            if self.undo_stack.len() > 200 {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
    }
}

impl Focusable for EditorView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Linha pintada descoberta no prepaint (para hit-test/IME).
fn position_for_byte(painted: &PaintedInfo, byte: usize) -> Option<Point<Pixels>> {
    let bounds = painted.bounds.as_ref()?;
    for line in &painted.lines {
        if byte >= line.start_byte && byte <= line.start_byte + line.source_len() {
            let local = line.source_to_display((byte - line.start_byte).min(line.source_len()));
            let pos = line.wrapped.position_for_index(local, px(line.height_px))?;
            return Some(point(
                bounds.left() + px(painted.text_x + line.indent_x) + pos.x,
                bounds.top() + px(line.top) + pos.y,
            ));
        }
    }
    None
}

fn row_byte_range(
    wrapped: &WrappedLine,
    row: usize,
    shaped_len: usize,
    line_height_px: f32,
) -> (usize, usize) {
    let at = |x: f32, y: f32| -> usize {
        match wrapped.closest_index_for_position(point(px(x), px(y)), px(line_height_px)) {
            Ok(i) | Err(i) => i.min(shaped_len),
        }
    };
    let y = row as f32 * line_height_px;
    let start = at(0.0, y);
    let end = at(99999.0, y + line_height_px / 2.0);
    (start, end.max(start))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum ReadKind {
    Code,
    Quote,
    /// Título com o nível (`#`=1 … `######`=6) para a escala tipográfica.
    Heading(u8),
    Frontmatter,
}

/// Bloco especial da linha no modo leitura (fatia 14), por NÚMERO de
/// linha (o índice dos blocos é linha, não byte): tabela e imagem ganham
/// tratamento próprio no shaping por linha lógica.
#[derive(Clone, Debug, PartialEq)]
enum LineBlock {
    /// `row`: 0 = cabeçalho, 1 = separador, 2+ = linhas de dados.
    Table {
        header: bool,
        separator: bool,
        row: usize,
        /// Alinhamento por coluna (da linha separadora) e largura limpa
        /// máxima de cada coluna — para a projeção preenchida da leitura.
        alignments: Vec<TableAlignment>,
        widths: Vec<usize>,
    },
    Image {
        alt: String,
    },
    /// Régua horizontal (`---`): vira um filete fino no paint.
    Rule,
}

fn read_line_block(
    blocks: &[(usize, MdBlock)],
    line_ix: usize,
    table_aligns: &[Vec<TableAlignment>],
) -> Option<LineBlock> {
    for (i, (start, block)) in blocks.iter().enumerate() {
        let end = blocks.get(i + 1).map(|(s, _)| *s).unwrap_or(usize::MAX);
        if line_ix < *start || line_ix >= end {
            continue;
        }
        return match block {
            MdBlock::Table { header, rows } => {
                let mut widths: Vec<usize> = Vec::new();
                let mut grow = |cells: &[String]| {
                    for (ci, cell) in cells.iter().enumerate() {
                        let w = read_clean::CleanLine::project(cell)
                            .display
                            .trim()
                            .chars()
                            .count();
                        if widths.len() <= ci {
                            widths.resize(ci + 1, 0);
                        }
                        widths[ci] = widths[ci].max(w);
                    }
                };
                grow(header);
                for row in rows {
                    grow(row);
                }
                Some(LineBlock::Table {
                    header: line_ix == *start,
                    separator: line_ix == *start + 1,
                    row: line_ix - *start,
                    alignments: table_aligns.get(i).cloned().unwrap_or_default(),
                    widths,
                })
            }
            MdBlock::Image { alt, .. } => Some(LineBlock::Image { alt: alt.clone() }),
            MdBlock::Rule => Some(LineBlock::Rule),
            _ => None,
        };
    }
    None
}

fn read_kind_for_line(blocks: &[(usize, MdBlock)], line_ix: usize) -> Option<ReadKind> {
    // Os índices dos blocos são NÚMEROS DE LINHA (parse_blocks do core),
    // não offsets em bytes — comparar com byte offset nunca casava
    // além das primeiras linhas (defeito latente desde a F3, que a
    // escala de títulos da Fatia A expôs).
    for (i, (start, block)) in blocks.iter().enumerate() {
        let end = blocks.get(i + 1).map(|(s, _)| *s).unwrap_or(usize::MAX);
        if line_ix >= *start && line_ix < end {
            return match block {
                MdBlock::Code { .. } => Some(ReadKind::Code),
                MdBlock::Quote { .. } => Some(ReadKind::Quote),
                MdBlock::Heading { level, .. } => Some(ReadKind::Heading(*level)),
                MdBlock::Frontmatter(_) => Some(ReadKind::Frontmatter),
                _ => None,
            };
        }
    }
    None
}

/// Linha de um callout na leitura: tipo/nível resolvidos (aninhado incluso)
/// para pintar barra, fundo, ícone e título por tipo.
#[derive(Clone, Debug, PartialEq)]
struct CalloutLine {
    ty: CalloutType,
    depth: usize,
    is_title: bool,
    /// Rótulo exibido: título do autor ou o tipo capitalizado (padrão Obsidian).
    title: String,
    fold: Option<bool>,
    start_line: usize,
}

fn callout_display_title(ty: CalloutType, custom: &Option<String>) -> String {
    if let Some(t) = custom {
        return t.clone();
    }
    let canonical = ty.canonical();
    let mut chars = canonical.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Ícone SVG por tipo de callout (sem emoji, tokens do tema tingem).
fn callout_icon(ty: CalloutType) -> Icon {
    match ty {
        CalloutType::Note => Icon::Pencil,
        CalloutType::Info => Icon::Info,
        CalloutType::Tip => Icon::Lightbulb,
        CalloutType::Success => Icon::Check,
        CalloutType::Warning => Icon::Warning,
        CalloutType::Danger => Icon::OctagonAlert,
        CalloutType::Question => Icon::HelpCircle,
        CalloutType::Example => Icon::ListTree,
        CalloutType::Quote => Icon::QuoteMark,
        CalloutType::Abstract => Icon::FileText,
        CalloutType::Todo => Icon::ListChecks,
        CalloutType::Bug => Icon::Bug,
        CalloutType::Failure => Icon::OctagonX,
    }
}

/// Cor da barra/título e fundo translúcido do tipo, dos tokens do tema
/// (nenhuma cor nova de callout é inventada: reusam-se positive/warning/
/// danger/info/accent_text/muted do tema).
fn callout_colors(theme: &Theme, ty: CalloutType) -> (Hsla, Hsla) {
    let base = match ty {
        CalloutType::Note | CalloutType::Abstract => theme.info,
        CalloutType::Info => theme.accent_text,
        CalloutType::Tip | CalloutType::Success => theme.positive,
        CalloutType::Warning | CalloutType::Question => theme.warning,
        CalloutType::Danger | CalloutType::Bug | CalloutType::Failure => theme.danger,
        CalloutType::Example | CalloutType::Todo => theme.accent,
        CalloutType::Quote => theme.muted,
    };
    let mut bg = base;
    bg.a *= 0.12;
    (base, bg)
}

/// Profundidade de citação de uma linha-fonte (`>` + espaço opcional).
fn quote_depth_of(line: &str) -> usize {
    let mut depth = 0usize;
    let mut rest = line.trim_start();
    while let Some(r) = rest.strip_prefix('>') {
        depth += 1;
        rest = r.strip_prefix(' ').unwrap_or(r);
    }
    depth
}

/// Pilha de callouts (externo → interno) que contêm a linha: o primeiro é
/// o bloco `MdBlock::Callout` do core; internos são detectados relendo as
/// linhas-fonte com `callout_head` do core (sem parser paralelo novo).
fn callout_stack_for_line(
    blocks: &[(usize, MdBlock)],
    lines: &[&str],
    line_ix: usize,
) -> Vec<CalloutLine> {
    for (i, (start, block)) in blocks.iter().enumerate() {
        let (ty, title, fold) = match block {
            MdBlock::Callout {
                ty, title, fold, ..
            } => (*ty, title.clone(), *fold),
            _ => continue,
        };
        let end = blocks.get(i + 1).map(|(s, _)| *s).unwrap_or(lines.len());
        if line_ix < *start || line_ix >= end {
            continue;
        }
        let outer_depth = lines
            .get(*start)
            .and_then(|l| callout_head(l))
            .map(|h| h.depth)
            .unwrap_or(1);
        let mut stack = vec![CalloutLine {
            ty,
            depth: outer_depth,
            is_title: line_ix == *start,
            title: callout_display_title(ty, &title),
            fold,
            start_line: *start,
        }];
        if line_ix == *start {
            return stack;
        }
        for (off, src) in lines[(*start + 1)..=line_ix].iter().enumerate() {
            let ln = *start + 1 + off;
            let src = *src;
            if let Some(head) = callout_head(src) {
                if head.depth > stack.last().expect("pilha").depth {
                    let is_title = ln == line_ix;
                    stack.push(CalloutLine {
                        ty: head.ty,
                        depth: head.depth,
                        is_title,
                        title: callout_display_title(head.ty, &head.title),
                        fold: head.fold,
                        start_line: ln,
                    });
                    if is_title {
                        return stack;
                    }
                    continue;
                }
            }
            let d = quote_depth_of(src);
            while stack.len() > 1 && d < stack.last().expect("pilha").depth {
                stack.pop();
            }
            if ln == line_ix {
                if let Some(top) = stack.last_mut() {
                    top.is_title = false;
                }
                return stack;
            }
        }
        return stack;
    }
    Vec::new()
}

fn callout_is_open(overrides: &std::collections::HashMap<usize, bool>, line: &CalloutLine) -> bool {
    overrides
        .get(&line.start_line)
        .copied()
        .unwrap_or(line.fold.unwrap_or(true))
}

/// A linha é corpo de algum callout recolhido da pilha (título nunca é)? O
/// prepaint pula essas linhas na leitura (fold de sessão).
fn line_in_collapsed_callout(
    stack: &[CalloutLine],
    overrides: &std::collections::HashMap<usize, bool>,
) -> bool {
    stack
        .iter()
        .any(|cl| !cl.is_title && !callout_is_open(overrides, cl))
}

/// Papel de uma linha dentro de bloco matemático/mermaid na leitura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MathMermaidLine {
    /// Linha de `$$` (abre/fecha por linha própria).
    MathDelim,
    MathBody,
    /// Abertura ```mermaid: vira o rótulo "Mermaid" (sem motor gráfico).
    MermaidHeader,
    MermaidBody,
    /// Fecho ```mermaid.
    MermaidDelim,
}

fn math_mermaid_for_line(
    blocks: &[(usize, MdBlock)],
    lines: &[&str],
    line_ix: usize,
) -> Option<MathMermaidLine> {
    for (i, (start, block)) in blocks.iter().enumerate() {
        let end = blocks.get(i + 1).map(|(s, _)| *s).unwrap_or(lines.len());
        if line_ix < *start || line_ix >= end {
            continue;
        }
        return match block {
            MdBlock::Math { .. } => {
                let opener = lines.get(*start).copied().unwrap_or("").trim_start();
                let has_delim_lines =
                    opener.starts_with("```") || (opener.starts_with("$$") && end - *start > 1);
                if has_delim_lines && (line_ix == *start || line_ix == end - 1) {
                    Some(MathMermaidLine::MathDelim)
                } else {
                    // Corpo — ou $$…$$ numa linha só, cuja limpeza esconde
                    // os cifrões.
                    Some(MathMermaidLine::MathBody)
                }
            }
            MdBlock::Mermaid { .. } => {
                if line_ix == *start {
                    Some(MathMermaidLine::MermaidHeader)
                } else if line_ix == end - 1 {
                    Some(MathMermaidLine::MermaidDelim)
                } else {
                    Some(MathMermaidLine::MermaidBody)
                }
            }
            _ => None,
        };
    }
    None
}

/// A linha cai num bloco de lista (bullet/ordenada)? É o que autoriza
/// pintar o marcador em acento na leitura — código com `- ` no começo
/// do conteúdo não é lista e fica intocado.
fn read_is_list_line(blocks: &[(usize, MdBlock)], line_ix: usize) -> bool {
    for (i, (start, block)) in blocks.iter().enumerate() {
        let end = blocks.get(i + 1).map(|(s, _)| *s).unwrap_or(usize::MAX);
        if line_ix >= *start && line_ix < end {
            return matches!(block, MdBlock::Bullet { .. } | MdBlock::Ordered { .. });
        }
    }
    false
}

/// Estilo do modo leitura (F3) sobre os blocos do ReaderCache: codigo em
/// mono com fundo, citacao muda com fundo, titulo em negrito. O restante
/// (negrito, links, tarefas) continua dos highlights do servico.
fn apply_read_block_style(
    runs: &mut [TextRun],
    blocks: &[(usize, MdBlock)],
    line_ix: usize,
    theme: &Theme,
) {
    match read_kind_for_line(blocks, line_ix) {
        Some(ReadKind::Code) => {
            for run in runs.iter_mut() {
                run.font.family = FONT_MONO.into();
                if run.background_color.is_none() {
                    run.background_color = Some(theme.code_bg);
                }
            }
        }
        Some(ReadKind::Quote) => {
            for run in runs.iter_mut() {
                run.color = theme.muted;
                run.background_color = Some(theme.quote_bg);
            }
        }
        Some(ReadKind::Heading(_)) => {
            // O tamanho é do shaping (ver prepaint); aqui vão peso e tinta.
            for run in runs.iter_mut() {
                run.font.weight = FontWeight::BOLD;
                run.color = theme.strong;
            }
        }
        Some(ReadKind::Frontmatter) | None => {}
    }
}

struct EditorElement {
    view: Entity<EditorView>,
}

struct PrepaintState {
    lines: Vec<PaintedLine>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    /// Rótulos do gutter já moldados: (topo relativo px, linha do número).
    gutter: Vec<(f32, Arc<gpui::WrappedLine>)>,
    /// Altura de linha da fonte de leitura corrente (fatia 10).
    line_height_px: f32,
    /// Origem x do texto deste prepaint (coluna da leitura centrada).
    text_x: f32,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.0).into();
        style.size.height = gpui::relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let view = self.view.read(cx);
        let t0 = Instant::now();
        let mut state = view.layout.borrow_mut();
        // Gutter só no modo Edição (como no egui); na leitura a coluna some
        // e o wrap volta a descontar só os paddings.
        let gutter_w = if view.read_mode {
            0.0
        } else {
            layout::gutter_width(state.lines.line_count())
        };
        let viewport_w_px = f32::from(bounds.size.width);
        let text_x = read_text_origin(viewport_w_px, gutter_w, view.read_mode);
        let wrap_w = px(read_wrap_width(viewport_w_px, gutter_w, view.read_mode));
        state.viewport_w = f32::from(bounds.size.width);
        state.viewport_h = f32::from(bounds.size.height);
        let count = state.lines.line_count();
        if state.scroll_line >= count {
            state.scroll_line = count.saturating_sub(1);
            state.scroll_sub_px = 0.0;
        }
        let ts = window.text_system().clone();
        // Linhas-fonte e comentários do texto todo (leitura): callout/math/
        // mermaid/comentário se resolvem por linha a partir daqui.
        let source_lines: Vec<&str> = view.text.split('\n').collect();
        let all_comment_ranges: Vec<Range<usize>> = if view.read_mode {
            nexus_core::markdown::comment_ranges(&view.text)
        } else {
            Vec::new()
        };
        let table_aligns: Vec<Vec<TableAlignment>> = if view.read_mode {
            nexus_core::markdown::table_alignments(&view.text, &view.read_blocks)
        } else {
            Vec::new()
        };
        let mut painted_lines: Vec<PaintedLine> = Vec::new();
        let mut y = -state.scroll_sub_px;
        let mut line_ix = state.scroll_line;
        while line_ix < count {
            let range = state.lines.content_range(line_ix, view.text.len());
            let shaped_end = if view.text[range.clone()].ends_with('\r') {
                range.end - 1
            } else {
                range.end
            };
            let shaped_len = shaped_end - range.start;
            // Leitura limpa (F4): no modo leitura moldamos o texto PROJETADO
            // (sintaxe escondida, ver read_clean), exceto em blocos de código
            // e frontmatter, que ficam opacos como na fonte. O texto da aba
            // não muda — só o shaping. Display vazio (linha só de marcadores)
            // cai de volta para a fonte, para nunca moldar string vazia aqui.
            let source_slice = &view.text[range.start..shaped_end];
            // Fatia 14: tabela/imagem como blocos próprios na leitura,
            // sustentados pela linha lógica (sem shaping por bloco novo):
            // pipes some e a separação vira linha vazia; imagem vira o alt.
            let line_block = if view.read_mode {
                read_line_block(&view.read_blocks, line_ix, &table_aligns)
            } else {
                None
            };
            let mut display_owned: Option<String> = None;
            let read_kind = if view.read_mode {
                read_kind_for_line(&view.read_blocks, line_ix)
            } else {
                None
            };
            let callout_stack: Vec<CalloutLine> = if view.read_mode {
                callout_stack_for_line(&view.read_blocks, &source_lines, line_ix)
            } else {
                Vec::new()
            };
            let callout_line = callout_stack.last().cloned();
            let mm_line = if view.read_mode {
                math_mermaid_for_line(&view.read_blocks, &source_lines, line_ix)
            } else {
                None
            };
            // Fold de callout (sessão) e linha inteira dentro de comentário
            // de bloco: some da leitura (altura zero, sem moldar).
            if view.read_mode {
                let content_start =
                    range.start + (source_slice.len() - source_slice.trim_start().len());
                let fully_commented = shaped_len > 0
                    && all_comment_ranges
                        .iter()
                        .any(|r| r.start <= content_start && shaped_end <= r.end);
                if line_in_collapsed_callout(&callout_stack, &view.callout_fold) || fully_commented
                {
                    line_ix += 1;
                    continue;
                }
            }
            let clean: Option<Arc<read_clean::CleanLine>> = if view.read_mode {
                // Título de callout / delimitadores math-mermaid / rótulo
                // mermaid: linha substituída no shaping (mermaid não tem
                // motor gráfico no stack — bloco bonito com o código, sem
                // diagrama fingido).
                if matches!(
                    mm_line,
                    Some(MathMermaidLine::MathDelim | MathMermaidLine::MermaidDelim)
                ) {
                    display_owned = Some(" ".to_string());
                    None
                } else if matches!(mm_line, Some(MathMermaidLine::MermaidHeader)) {
                    display_owned = Some("Mermaid".to_string());
                    None
                } else if let Some(cl) = callout_line.as_ref().filter(|c| c.is_title) {
                    display_owned = Some(cl.title.clone());
                    None
                } else if matches!(mm_line, Some(MathMermaidLine::MermaidBody)) {
                    None
                } else {
                    match &line_block {
                        Some(LineBlock::Image { alt }) => {
                            display_owned = Some(read_clean::image_block_display(alt));
                            None
                        }
                        Some(LineBlock::Rule) => {
                            // O filete é desenhado no paint; aqui um espaço.
                            display_owned = Some(" ".to_string());
                            None
                        }
                        Some(LineBlock::Table {
                            separator: true, ..
                        }) => {
                            display_owned = Some(" ".to_string());
                            None
                        }
                        Some(LineBlock::Table {
                            alignments, widths, ..
                        }) => {
                            let projected = read_clean::CleanLine::project_table_padded(
                                source_slice,
                                alignments,
                                widths,
                            );
                            if projected.display.is_empty() {
                                None
                            } else {
                                Some(Arc::new(projected))
                            }
                        }
                        None => {
                            if matches!(read_kind, Some(ReadKind::Code | ReadKind::Frontmatter)) {
                                None
                            } else {
                                // Parte da linha dentro de comentário de bloco
                                // (início/fim) some junto via ranges do core.
                                let content_start = range.start
                                    + (source_slice.len() - source_slice.trim_start().len());
                                let extra: Vec<Range<usize>> = all_comment_ranges
                                    .iter()
                                    .filter_map(|r| {
                                        let s = r.start.max(content_start);
                                        let e = r.end.min(shaped_end);
                                        if s < e {
                                            Some((s - range.start)..(e - range.start))
                                        } else {
                                            None
                                        }
                                    })
                                    .collect();
                                let projected = if extra.is_empty() {
                                    read_clean::CleanLine::project(source_slice)
                                } else {
                                    read_clean::CleanLine::project_with(source_slice, &extra)
                                };
                                if projected.display.is_empty()
                                    && !projected.hidden_ranges().is_empty()
                                {
                                    // Linha só de marcadores (ex.: `>` vazio da
                                    // citação): um espaço, nunca a fonte crua.
                                    display_owned = Some(" ".to_string());
                                    None
                                } else if projected.hidden_ranges().is_empty()
                                    || projected.display.is_empty()
                                {
                                    None
                                } else {
                                    Some(Arc::new(projected))
                                }
                            }
                        }
                    }
                }
            } else {
                None
            };
            let code_tokens = code_tokens_for_line(
                &view.text,
                view.note.highlights(),
                range.start,
                shaped_end,
                &mut state.code_tokens,
            );
            let mut runs = if let Some(clean) = &clean {
                let source_runs = highlight::runs_for_line(
                    range.start,
                    shaped_len,
                    view.note.highlights(),
                    None,
                    &view.theme,
                    &code_tokens,
                );
                highlight::runs_for_clean_line(clean, &source_runs, &view.theme)
            } else if let Some(owned) = &display_owned {
                // Linha substituída no shaping (imagem/separador de tabela):
                // um run só, no estilo do egui para o alt.
                let is_image = matches!(line_block, Some(LineBlock::Image { .. }));
                vec![TextRun {
                    len: owned.len(),
                    font: if is_image {
                        gpui::font(FONT_SANS).italic()
                    } else {
                        gpui::font(FONT_SANS)
                    },
                    color: if is_image {
                        view.theme.faint
                    } else {
                        view.theme.text
                    },
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }]
            } else {
                highlight::runs_for_line(
                    range.start,
                    shaped_len,
                    view.note.highlights(),
                    view.buffer.marked.clone(),
                    &view.theme,
                    &code_tokens,
                )
            };
            if view.read_mode {
                apply_read_block_style(&mut runs, &view.read_blocks, line_ix, &view.theme);
            }
            if matches!(line_block, Some(LineBlock::Table { header: true, .. })) {
                for run in runs.iter_mut() {
                    run.font.weight = FontWeight::BOLD;
                }
            }
            if view.read_mode {
                // Título de callout na cor do tipo (semibold); corpo segue
                // com os estilos inline da fonte. Math em serifada com
                // fundo; mermaid como código destacado com rótulo.
                if let Some(cl) = callout_line.as_ref().filter(|c| c.is_title) {
                    let (tc, _) = callout_colors(&view.theme, cl.ty);
                    for run in runs.iter_mut() {
                        run.color = tc;
                        run.font.weight = FontWeight::SEMIBOLD;
                    }
                }
                match mm_line {
                    Some(MathMermaidLine::MathBody) => {
                        for run in runs.iter_mut() {
                            run.font.family = FONT_SERIF.into();
                            if run.background_color.is_none() {
                                run.background_color = Some(view.theme.code_bg);
                            }
                        }
                    }
                    Some(MathMermaidLine::MermaidHeader) => {
                        for run in runs.iter_mut() {
                            run.font.weight = FontWeight::SEMIBOLD;
                            run.color = view.theme.accent_text;
                            run.background_color = Some(view.theme.accent_soft);
                        }
                    }
                    Some(MathMermaidLine::MermaidBody) => {
                        for run in runs.iter_mut() {
                            run.font.family = FONT_MONO.into();
                            if run.background_color.is_none() {
                                run.background_color = Some(view.theme.code_bg);
                            }
                        }
                    }
                    _ => {}
                }
            }
            let display_slice: &str = match (&clean, &display_owned) {
                (Some(c), _) => c.display.as_str(),
                (None, Some(s)) => s.as_str(),
                (None, None) => source_slice,
            };
            // Leitura (Fatia A): métricas por tipo de linha — fonte e
            // altura próprias do título, ritmo 1.6 no corpo, fundos de
            // bloco e filete de citação. No modo Edição tudo continua
            // exatamente como antes (fonte/altura uniformes, sem fundo).
            let (
                font_px,
                line_h,
                gap_before,
                indent_x,
                bg,
                bar,
                bar_dx,
                title_icon,
                icon_color,
                fold_open,
                bg_hug,
                rule,
            ) = if view.read_mode {
                let (font_px, line_h, gap_before) = match read_kind {
                    Some(ReadKind::Heading(level)) => {
                        let (f, l, g) = read_heading_metrics(view.body_px, level);
                        (f, l, g)
                    }
                    _ => (view.body_px, read_body_line_px(view.body_px), 0.0),
                };
                let indent_x = if let Some(cl) = &callout_line {
                    QUOTE_INDENT_PX * cl.depth as f32 + if cl.is_title { 12.0 } else { 0.0 }
                } else if matches!(read_kind, Some(ReadKind::Quote)) {
                    QUOTE_INDENT_PX
                } else {
                    0.0
                };
                let (bg, bar, rule) = if let Some(cl) = &callout_line {
                    let (bar_color, tint) = callout_colors(&view.theme, cl.ty);
                    (Some(tint), Some(bar_color), false)
                } else if matches!(
                    mm_line,
                    Some(MathMermaidLine::MathBody | MathMermaidLine::MathDelim)
                ) {
                    (Some(view.theme.code_bg), None, false)
                } else if matches!(mm_line, Some(MathMermaidLine::MermaidHeader)) {
                    (Some(view.theme.accent_soft), None, false)
                } else if matches!(
                    mm_line,
                    Some(MathMermaidLine::MermaidBody | MathMermaidLine::MermaidDelim)
                ) {
                    (Some(view.theme.code_bg), None, false)
                } else {
                    match read_kind {
                        Some(ReadKind::Code) => (Some(view.theme.code_bg), None, false),
                        Some(ReadKind::Quote) => {
                            (Some(view.theme.quote_bg), Some(view.theme.accent), false)
                        }
                        Some(ReadKind::Heading(_)) | Some(ReadKind::Frontmatter) | None => {
                            match &line_block {
                                Some(LineBlock::Table { header: true, .. }) => {
                                    (Some(view.theme.accent_soft), None, false)
                                }
                                Some(LineBlock::Table {
                                    row,
                                    separator: false,
                                    ..
                                }) if *row >= 3
                                    && row % 2 == 1
                                    && !source_slice.trim().is_empty() =>
                                {
                                    (Some(view.theme.panel), None, false)
                                }
                                Some(LineBlock::Rule) => (None, None, true),
                                _ => (None, None, false),
                            }
                        }
                    }
                };
                let bar_dx = callout_line
                    .as_ref()
                    .map(|cl| QUOTE_INDENT_PX * (cl.depth as f32 - 1.0) - 4.0)
                    .unwrap_or(-4.0);
                let title_icon = callout_line
                    .as_ref()
                    .filter(|c| c.is_title)
                    .map(|cl| callout_icon(cl.ty));
                let icon_color = if title_icon.is_some() { bar } else { None };
                let fold_open = callout_line
                    .as_ref()
                    .filter(|c| c.is_title && c.fold.is_some())
                    .map(|cl| callout_is_open(&view.callout_fold, cl));
                let bg_hug = matches!(
                    mm_line,
                    Some(MathMermaidLine::MathBody | MathMermaidLine::MathDelim)
                );
                (
                    font_px, line_h, gap_before, indent_x, bg, bar, bar_dx, title_icon, icon_color,
                    fold_open, bg_hug, rule,
                )
            } else {
                // Edição: citação ganha a mesma barra/recuo da leitura
                // (o mapeamento de clique usa o indent_x da linha).
                let qdepth = quote_depth_of(source_slice);
                let (indent_x, bg, bar) = if qdepth > 0 {
                    (
                        QUOTE_INDENT_PX * qdepth as f32,
                        Some(view.theme.quote_bg),
                        Some(view.theme.accent),
                    )
                } else {
                    (0.0, None, None)
                };
                (
                    view.body_px,
                    view.body_line_px(),
                    0.0,
                    indent_x,
                    bg,
                    bar,
                    -4.0,
                    None,
                    None,
                    None,
                    false,
                    false,
                )
            };
            if view.read_mode && read_is_list_line(&view.read_blocks, line_ix) {
                style_list_marker(&mut runs, display_slice, view.theme.accent_text);
            }
            // Respiro antes de título (nunca na primeira linha do documento).
            if line_ix > 0 {
                y += gap_before;
            }
            let avail_w = (f32::from(wrap_w) - indent_x).max(10.0);
            let Some(wrapped) = state.wrap.get_or_shape(
                line_ix,
                display_slice,
                &runs,
                px(font_px),
                px(avail_w),
                &ts,
            ) else {
                break;
            };
            let rows_h = visual_rows(&wrapped) as f32 * line_h;
            // Bloco matemático centrado: o recuo nasce da largura moldada
            // e o fundo abraça só o conteúdo (bg_hug no paint).
            let (indent_x, width_px) = if matches!(
                mm_line,
                Some(MathMermaidLine::MathBody | MathMermaidLine::MathDelim)
            ) {
                let w = f32::from(wrapped.width());
                (((avail_w - w) / 2.0).max(0.0), w)
            } else {
                (indent_x, avail_w)
            };
            painted_lines.push(PaintedLine {
                line_ix,
                start_byte: range.start,
                shaped_len: display_slice.len(),
                top: y,
                wrapped,
                clean: clean.clone(),
                height_px: line_h,
                indent_x,
                width_px,
                bg,
                bar,
                bar_dx,
                title_icon,
                icon_color,
                fold_open,
                bg_hug,
                rule,
            });
            y += rows_h;
            if y >= state.viewport_h + line_h {
                break;
            }
            line_ix += 1;
        }

        // Gutter (fatia 8): um número por linha LÓGICA visível, moldado com
        // cache próprio e sincronizado ao scroll fractional (os topos já
        // vêm de `line.top`, que carrega `-scroll_sub_px`). A linha do
        // cursor vai em accent_text, as demais em faint — como no egui.
        let mut gutter_lines: Vec<(f32, Arc<gpui::WrappedLine>)> = Vec::new();
        if gutter_w > 0.0 {
            let active_ix = state.lines.line_of_byte(view.buffer.cursor());
            let rows: Vec<(usize, f32, usize)> = painted_lines
                .iter()
                .map(|l| (l.line_ix, l.top, visual_rows(&l.wrapped)))
                .collect();
            for label in layout::gutter_labels(&rows) {
                let text = label.line_no.to_string();
                let active = label.line_no - 1 == active_ix;
                let key = (text.clone(), active);
                let shaped = match state.gutter_cache.get(&key) {
                    Some(cached) => Some(cached.clone()),
                    None => {
                        let run = TextRun {
                            len: text.len(),
                            font: gpui::font(FONT_MONO),
                            color: if active {
                                view.theme.accent_text
                            } else {
                                view.theme.faint
                            },
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let shaped = ts
                            .shape_text(
                                gpui::SharedString::from(text.clone()),
                                px(12.0),
                                &[run],
                                None,
                                None,
                            )
                            .ok()
                            .and_then(|mut lines| lines.drain(..).next())
                            .map(Arc::new);
                        if let Some(shaped) = &shaped {
                            if state.gutter_cache.len() > 4096 {
                                state.gutter_cache.clear();
                            }
                            state.gutter_cache.insert(key, shaped.clone());
                        }
                        shaped
                    }
                };
                if let Some(shaped) = shaped {
                    gutter_lines.push((label.top, shaped));
                }
            }
        }

        // Cursor e seleção (coordenadas da janela, a partir do bounds).
        let selection_range = if view.read_mode {
            0..0
        } else {
            view.buffer.selection.clone()
        };
        let mut selection_quads = Vec::new();
        let mut cursor_quad = None;
        let mut cursor_bounds_local: Option<Bounds<Pixels>> = None;
        for line in &painted_lines {
            let rows = visual_rows(&line.wrapped);
            for row in 0..rows {
                let (row_start, row_end) =
                    row_byte_range(&line.wrapped, row, line.shaped_len, line.height_px);
                // row_start/row_end são offsets do DISPLAY (leitura limpa);
                // seleção/cursor vivem em offsets da FONTE: traduz na fronteira.
                let abs_start = line.start_byte + line.display_to_source(row_start);
                let abs_end = line.start_byte + line.display_to_source(row_end);
                let row_top = bounds.top() + px(line.top + row as f32 * line.height_px);
                let line_x = text_x + line.indent_x;
                if !selection_range.is_empty()
                    && abs_end > selection_range.start
                    && abs_start < selection_range.end
                {
                    let seg_start = selection_range.start.max(abs_start);
                    let seg_end = selection_range.end.min(abs_end);
                    let x0 = line
                        .wrapped
                        .position_for_index(
                            line.source_to_display(seg_start - line.start_byte),
                            px(line.height_px),
                        )
                        .map(|p| p.x)
                        .unwrap_or(px(0.0));
                    let x1 = line
                        .wrapped
                        .position_for_index(
                            line.source_to_display(seg_end - line.start_byte),
                            px(line.height_px),
                        )
                        .map(|p| p.x)
                        .unwrap_or(px(0.0));
                    selection_quads.push(fill(
                        Bounds::new(
                            point(bounds.left() + px(line_x) + x0, row_top),
                            size((x1 - x0).max(px(1.0)), px(line.height_px)),
                        ),
                        view.theme.selection,
                    ));
                }
                if selection_range.is_empty() && !view.read_mode {
                    let cursor = view.buffer.cursor();
                    if cursor >= abs_start
                        && cursor <= abs_end.min(line.start_byte + line.source_len())
                    {
                        let local = line
                            .source_to_display((cursor - line.start_byte).min(line.source_len()));
                        if let Some(pos) =
                            line.wrapped.position_for_index(local, px(line.height_px))
                        {
                            // position_for_index já devolve y da fila visual.
                            if (f32::from(pos.y) / line.height_px) as usize == row {
                                let x = bounds.left() + px(line_x) + pos.x;
                                let top = bounds.top() + px(line.top) + pos.y;
                                cursor_quad = Some(fill(
                                    Bounds::new(point(x, top), size(px(2.0), px(line.height_px))),
                                    view.theme.accent,
                                ));
                                cursor_bounds_local = Some(Bounds::new(
                                    point(px(line_x) + pos.x, px(line.top) + pos.y),
                                    size(px(2.0), px(line.height_px)),
                                ));
                            }
                        }
                    }
                }
            }
        }
        state.painted = PaintedInfo {
            bounds: Some(bounds),
            lines: painted_lines.clone(),
            cursor_bounds: cursor_bounds_local,
            text_x,
        };
        let n_lines = painted_lines.len();
        drop(state);
        view.metrics(
            "prepaint",
            t0,
            format!("visible_lines={n_lines} len={}", view.text.len()),
        );
        PrepaintState {
            lines: painted_lines,
            cursor: cursor_quad,
            selection: selection_quads,
            gutter: gutter_lines,
            line_height_px: view.body_line_px(),
            text_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.view.read(cx).focus_handle.clone();
        let rule_color = self.view.read(cx).theme.faint;
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        for quad in prepaint.selection.drain(..) {
            window.paint_quad(quad);
        }
        // Gutter: números alinhados à direita, 8px antes da coluna do texto,
        // no topo da primeira fila visual da linha lógica (como no egui).
        for (top, label) in prepaint.gutter.drain(..) {
            let right = bounds.left() + px(prepaint.text_x - 8.0);
            let origin = point(right - label.width(), bounds.top() + px(top));
            let _ = label.paint(
                origin,
                px(prepaint.line_height_px),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        let lines = std::mem::take(&mut prepaint.lines);
        for line in &lines {
            let origin = point(
                bounds.left() + px(prepaint.text_x + line.indent_x),
                bounds.top() + px(line.top),
            );
            let block_h = px(line.height_px * visual_rows(&line.wrapped) as f32);
            // Fundo contínuo do bloco (código/citação/tabela) e filetes:
            // o shaping por linha não tem moldura arredondada por run,
            // então o bloco é um quad por linha lógica, sob o texto.
            if let Some(bg) = line.bg {
                let pad = if line.bar.is_some() { 4.0 } else { 6.0 };
                let bx = if line.bg_hug {
                    origin.x - px(pad)
                } else {
                    origin.x - px(line.indent_x + pad)
                };
                let bw = if line.bg_hug {
                    px(line.width_px + 2.0 * pad)
                } else {
                    px(line.indent_x + line.width_px + 2.0 * pad)
                };
                window.paint_quad(fill(
                    Bounds::new(point(bx, origin.y), size(bw, block_h)),
                    bg,
                ));
                let bar_x = bounds.left() + px(prepaint.text_x + line.bar_dx);
                if let Some(bar) = line.bar {
                    window.paint_quad(fill(
                        Bounds::new(point(bar_x, origin.y), size(px(3.0), block_h)),
                        bar,
                    ));
                }
                // Ícone do tipo (título de callout) e chevron de fold (SVG
                // do sistema, tingido na cor do tipo).
                if let Some(icon) = line.title_icon {
                    if let Some(color) = line.icon_color.or(line.bar) {
                        let ib = Bounds::new(
                            point(bar_x + px(8.0), origin.y + (block_h - px(14.0)) / 2.0),
                            size(px(14.0), px(14.0)),
                        );
                        let _ = window.paint_svg(
                            ib,
                            gpui::SharedString::from(format!("callout-{icon:?}")),
                            Some(icon.svg_data().as_bytes()),
                            gpui::TransformationMatrix::unit(),
                            color,
                            cx,
                        );
                    }
                }
                if let Some(open) = line.fold_open {
                    let icon = if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    };
                    let color = line.icon_color.or(line.bar).unwrap_or(rule_color);
                    let right = origin.x + px(line.width_px) + px(2.0);
                    let ib = Bounds::new(
                        point(right - px(18.0), origin.y + (block_h - px(14.0)) / 2.0),
                        size(px(14.0), px(14.0)),
                    );
                    let _ = window.paint_svg(
                        ib,
                        gpui::SharedString::from(format!("callout-fold-{icon:?}")),
                        Some(icon.svg_data().as_bytes()),
                        gpui::TransformationMatrix::unit(),
                        color,
                        cx,
                    );
                }
            }
            if line.rule {
                window.paint_quad(fill(
                    Bounds::new(
                        point(origin.x, origin.y + block_h / 2.0),
                        size(px(line.width_px), px(1.0)),
                    ),
                    rule_color,
                ));
            }
            let _ = line.wrapped.paint_background(
                origin,
                px(line.height_px),
                TextAlign::Left,
                None,
                window,
                cx,
            );
            let _ = line.wrapped.paint(
                origin,
                px(line.height_px),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        if focus_handle.is_focused(window) {
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        }
    }
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll_service_events();
        if self.read_mode {
            self.read_blocks = self.reader.blocks(&self.rel, &self.text);
        }
        let theme = self.theme.clone();
        let dirty = self.dirty();
        let mut header_left = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().text_size(px(13.0)).child(self.file_name.clone()));
        if dirty {
            header_left = header_left.child(
                div()
                    .text_size(px(12.0))
                    .child("●")
                    .text_color(theme.warning),
            );
        }
        let state_label = self.save_state_label();
        let state_color = if state_label.starts_with("Error") {
            theme.danger
        } else if state_label == "Dirty" {
            theme.warning
        } else {
            theme.muted
        };
        header_left = header_left.child(
            div()
                .text_size(px(12.0))
                .text_color(state_color)
                .child(state_label),
        );

        let mut root = div()
            .id("nexus-gpui-editor-root")
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(FONT_SANS)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle(cx))
            .cursor(if self.read_mode {
                CursorStyle::Arrow
            } else {
                CursorStyle::IBeam
            })
            .on_action(cx.listener(Self::on_backspace))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_word_left))
            .on_action(cx.listener(Self::on_word_right))
            .on_action(cx.listener(Self::on_select_left))
            .on_action(cx.listener(Self::on_select_right))
            .on_action(cx.listener(Self::on_select_word_left))
            .on_action(cx.listener(Self::on_select_word_right))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_select_up))
            .on_action(cx.listener(Self::on_select_down))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_end))
            .on_action(cx.listener(Self::on_select_home))
            .on_action(cx.listener(Self::on_select_end))
            .on_action(cx.listener(Self::on_page_up))
            .on_action(cx.listener(Self::on_page_down))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_enter))
            .on_action(cx.listener(Self::on_tab))
            .on_action(cx.listener(Self::on_dismiss))
            .on_action(cx.listener(Self::on_toggle_read))
            .on_action(cx.listener(Self::on_bold))
            .on_action(cx.listener(Self::on_italic))
            .on_action(cx.listener(Self::on_link))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll(cx.listener(Self::on_scroll));
        if !self.embedded {
            root = root.child(
                div()
                    .h(px(38.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(12.0))
                    .bg(theme.panel)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(header_left)
                    .child(div().text_size(px(12.0)).text_color(theme.faint).child(
                        "Ctrl+S salvar · Ctrl+Z desfazer · [[ completion · Ctrl+E ler/editar",
                    )),
            );
        }

        let mut container = div()
            .relative()
            .flex_1()
            .w_full()
            .child(EditorElement { view: cx.entity() });

        if let Some(popup) = self.completion.clone() {
            let cursor_bounds = self.layout.borrow().painted.cursor_bounds;
            if let Some(cb) = cursor_bounds {
                let viewport = window.viewport_size();
                let popup_w = 330.0;
                let popup_h = (popup.items.len() as f32 * item_height()) + 8.0;
                let mut x = f32::from(cb.left()) + 2.0;
                let max_x = (f32::from(viewport.width) - popup_w - 8.0).max(8.0);
                if x > max_x {
                    x = max_x;
                }
                let header_h = if self.embedded { 0.0 } else { 38.0 };
                let mut y = f32::from(cb.bottom()) + 6.0;
                // cb é relativo ao elemento (abaixo do header); o viewport é
                // da janela: compensa o header e, se não couber, abre acima.
                let win_bottom = y + header_h + popup_h;
                if win_bottom > f32::from(viewport.height) - 8.0 {
                    y = (f32::from(cb.top()) - popup_h - 6.0).max(4.0);
                }
                let mut popup_div = div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(popup_w))
                    .bg(theme.panel)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(8.0))
                    .p(px(4.0))
                    .flex()
                    .flex_col();
                for (i, item) in popup.items.iter().enumerate() {
                    let selected = i == popup.selected;
                    popup_div = popup_div.child(
                        div()
                            .id(ElementId::Name(format!("nexus-completion-{i}").into()))
                            .w_full()
                            .h(px(item_height()))
                            .px(px(8.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .rounded(px(5.0))
                            .bg(if selected {
                                theme.accent_soft
                            } else {
                                theme.panel
                            })
                            .text_size(px(13.0))
                            .child(item.label.clone())
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.faint)
                                    .child(item.insert_text.clone()),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, window, cx| {
                                    this.accept_completion(Some(i), window, cx);
                                }),
                            ),
                    );
                }
                container = container.child(popup_div);
            }
        }

        if self.read_mode {
            if let Some(meta_row) = self.render_metadata_row(&theme, cx) {
                root = root.child(meta_row);
            }
        }
        root = root.child(container);
        root
    }
}

fn item_height() -> f32 {
    30.0
}

impl EntityInputHandler for EditorView {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let state = self.layout.borrow();
        let range = state.lines.offset_from_utf16(&self.text, range_utf16.start)
            ..state.lines.offset_from_utf16(&self.text, range_utf16.end);
        let range = range.start.min(range.end)..range.end.max(range.start);
        *actual_range = Some(state.lines.range_to_utf16(&self.text, &range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let state = self.layout.borrow();
        Some(UTF16Selection {
            range: state
                .lines
                .range_to_utf16(&self.text, &self.buffer.selection),
            reversed: self.buffer.reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_mode {
            return;
        }
        let range = {
            let state = self.layout.borrow();
            state.lines.offset_from_utf16(&self.text, range_utf16.start)
                ..state.lines.offset_from_utf16(&self.text, range_utf16.end)
        };
        self.buffer.set_selection(&self.text, range, false);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(*self.layout.borrow().lines.utf16_prefix.last().unwrap_or(&0))
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let state = self.layout.borrow();
        self.buffer
            .marked
            .as_ref()
            .map(|m| state.lines.range_to_utf16(&self.text, m))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(marked) = self.buffer.marked.clone() {
            let range = marked.clone();
            let inserted = self.text[marked].to_string();
            self.commit_ime_undo(range, &inserted);
        }
        self.buffer.marked = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_mode {
            return;
        }
        let (range, was_marked) = {
            let state = self.layout.borrow();
            let resolved = range_utf16
                .as_ref()
                .map(|r| {
                    state.lines.offset_from_utf16(&self.text, r.start)
                        ..state.lines.offset_from_utf16(&self.text, r.end)
                })
                .or(self.buffer.marked.clone())
                .unwrap_or_else(|| self.buffer.selection.clone());
            (resolved, self.buffer.marked.is_some())
        };
        let cursor = range.start + new_text.len();
        self.apply_replacement(
            range.clone(),
            new_text,
            cursor,
            !was_marked,
            Some(window.text_system()),
        );
        if was_marked {
            let inserted = new_text.to_string();
            self.commit_ime_undo(range.clone(), &inserted);
        }
        self.buffer.marked = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_mode {
            return;
        }
        let range = {
            let state = self.layout.borrow();
            range_utf16
                .as_ref()
                .map(|r| {
                    state.lines.offset_from_utf16(&self.text, r.start)
                        ..state.lines.offset_from_utf16(&self.text, r.end)
                })
                .or(self.buffer.marked.clone())
                .unwrap_or_else(|| self.buffer.selection.clone())
        };
        if self.buffer.marked.is_none() {
            self.ime_snapshot = Some(ImeSnapshot {
                range: range.clone(),
                removed: self.text[range.clone()].to_string(),
                selection_before: self.buffer.selection.clone(),
                reversed_before: self.buffer.reversed,
            });
        }
        let cursor = range.start + new_text.len();
        self.apply_replacement(
            range.clone(),
            new_text,
            cursor,
            false,
            Some(window.text_system()),
        );
        if !new_text.is_empty() {
            self.buffer.marked = Some(range.start..range.start + new_text.len());
        } else {
            self.buffer.marked = None;
        }
        if let Some(sel16) = new_selected_range_utf16 {
            let state = self.layout.borrow();
            let ins_start16 = state.lines.offset_to_utf16(&self.text, range.start);
            let ins_len16 = new_text.encode_utf16().count();
            let a = ins_start16 + sel16.start.min(ins_len16);
            let b = ins_start16 + sel16.end.min(ins_len16);
            let sel = state.lines.offset_from_utf16(&self.text, a)
                ..state.lines.offset_from_utf16(&self.text, b);
            drop(state);
            self.buffer.set_selection(&self.text, sel, false);
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = {
            let state = self.layout.borrow();
            state.lines.offset_from_utf16(&self.text, range_utf16.start)
                ..state.lines.offset_from_utf16(&self.text, range_utf16.end)
        };
        let _ = bounds;
        let state = self.layout.borrow();
        let painted = &state.painted;
        let start = position_for_byte(painted, range.start)?;
        let end = position_for_byte(painted, range.end)?;
        Some(Bounds::from_corners(
            point(start.x.min(end.x), start.y.min(end.y)),
            point(
                start.x.max(end.x),
                (start.y.max(end.y)) + px(self.body_line_px()),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let range = {
            let state = self.layout.borrow();
            state.lines.offset_from_utf16(&self.text, range_utf16.start)
                ..state.lines.offset_from_utf16(&self.text, range_utf16.end)
        };
        let state = self.layout.borrow();
        let painted = &state.painted;
        let Some(element_bounds) = painted.bounds else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for line in &painted.lines {
            let rows = visual_rows(&line.wrapped);
            for row in 0..rows {
                let (rs, re) = row_byte_range(&line.wrapped, row, line.shaped_len, line.height_px);
                let abs_start = line.start_byte + line.display_to_source(rs);
                let abs_end = line.start_byte + line.display_to_source(re);
                if abs_end <= range.start || abs_start >= range.end {
                    continue;
                }
                let seg_start = range.start.max(abs_start);
                let seg_end = range.end.min(abs_end);
                let x0 = line
                    .wrapped
                    .position_for_index(
                        line.source_to_display(seg_start - line.start_byte),
                        px(line.height_px),
                    )
                    .map(|p| p.x)
                    .unwrap_or(px(0.0));
                let x1 = line
                    .wrapped
                    .position_for_index(
                        line.source_to_display(seg_end - line.start_byte),
                        px(line.height_px),
                    )
                    .map(|p| p.x)
                    .unwrap_or(px(0.0));
                out.push(Bounds::new(
                    point(
                        element_bounds.left() + px(painted.text_x + line.indent_x) + x0,
                        element_bounds.top() + px(line.top + row as f32 * line.height_px),
                    ),
                    size((x1 - x0).max(px(1.0)), px(line.height_px)),
                ));
            }
        }
        out
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let byte = self.index_for_mouse(point);
        let state = self.layout.borrow();
        Some(state.lines.offset_to_utf16(&self.text, byte))
    }
}

/// Liga as teclas do Linux (Ctrl+…) ao contexto do editor.
pub fn key_bindings() -> Vec<KeyBinding> {
    use gpui::KeyBinding as KB;
    let ctx = Some(KEY_CONTEXT);
    vec![
        KB::new("ctrl-a", SelectAll, ctx),
        KB::new("ctrl-z", UndoAction, ctx),
        KB::new("ctrl-y", RedoAction, ctx),
        KB::new("ctrl-shift-z", RedoAction, ctx),
        KB::new("ctrl-s", SaveAction, ctx),
        KB::new("ctrl-v", PasteAction, ctx),
        KB::new("ctrl-c", CopyAction, ctx),
        KB::new("ctrl-x", CutAction, ctx),
        KB::new("backspace", Backspace, ctx),
        KB::new("delete", Delete, ctx),
        KB::new("left", Left, ctx),
        KB::new("right", Right, ctx),
        KB::new("ctrl-left", WordLeft, ctx),
        KB::new("ctrl-right", WordRight, ctx),
        KB::new("shift-left", SelectLeft, ctx),
        KB::new("shift-right", SelectRight, ctx),
        KB::new("ctrl-shift-left", SelectWordLeft, ctx),
        KB::new("ctrl-shift-right", SelectWordRight, ctx),
        KB::new("up", Up, ctx),
        KB::new("down", Down, ctx),
        KB::new("shift-up", SelectUp, ctx),
        KB::new("shift-down", SelectDown, ctx),
        KB::new("home", Home, ctx),
        KB::new("end", End, ctx),
        KB::new("shift-home", SelectHome, ctx),
        KB::new("shift-end", SelectEnd, ctx),
        KB::new("pageup", PageUp, ctx),
        KB::new("pagedown", PageDown, ctx),
        KB::new("enter", EnterAction, ctx),
        KB::new("tab", TabAction, ctx),
        KB::new("escape", DismissAction, ctx),
        KB::new("ctrl-e", ToggleReadAction, ctx),
        KB::new("ctrl-b", BoldAction, ctx),
        KB::new("ctrl-i", ItalicAction, ctx),
        KB::new("ctrl-k", LinkAction, ctx),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn line_height_scales_with_reading_size() {
        // Fatia 10: a altura de linha acompanha a fonte de leitura na
        // proporção histórica 22/15 (15px -> 22px como sempre foi).
        assert!((line_height_for(15.0) - 22.0).abs() < 0.001);
        assert!((line_height_for(30.0) - 44.0).abs() < 0.001);
        assert!((line_height_for(16.5) - 24.2).abs() < 0.001);
    }

    // ---- wrap_selection (formatação Ctrl+B/I/K): casos do egui em bytes,
    // migrados do antigo `find.rs` quando o módulo de find saiu ----

    #[test]
    fn wrap_selection_with_empty_cursor_selects_the_inserted_slot() {
        let (text, range) = wrap_selection("Olá mundo", 5..5, "**", "**");
        assert_eq!(text, "Olá ****mundo");
        assert_eq!(range, 7..7);
        assert_eq!(&text[range.clone()], "");
    }

    #[test]
    fn wrap_selection_preserves_a_multiline_selection() {
        let (text, range) = wrap_selection("linha um\nlinha dois\n", 0..19, "**", "**");
        assert_eq!(text, "**linha um\nlinha dois**\n");
        assert_eq!(range, 2..21);
        assert_eq!(&text[range.clone()], "linha um\nlinha dois");
    }

    #[test]
    fn wrap_selection_counts_accented_bytes_not_chars() {
        let text = "Ávila é aquí";
        let start = text.find("aqu").unwrap();
        let (out, range) = wrap_selection(text, start..start + 3, "[", "]()");
        assert_eq!(out, "Ávila é [aqu]()í");
        assert_eq!(&out[range.clone()], "aqu");
        assert_eq!(range, (start + 1)..(start + 4));
    }

    #[test]
    fn read_column_caps_at_760_and_centers_only_in_read_mode() {
        // Fatia A: viewport larga centra a coluna de 760px; a edição
        // continua ocupando tudo (origem = PAD_X + gutter, sem teto).
        assert!(
            (read_text_origin(1200.0, 0.0, true) - (16.0 + (1200.0 - 32.0 - 760.0) / 2.0)).abs()
                < 0.001
        );
        assert!((read_wrap_width(1200.0, 0.0, true) - 760.0).abs() < 0.001);
        assert!(
            (read_text_origin(700.0, 0.0, true) - 16.0).abs() < 0.001,
            "viewport menor que a coluna: sem sobra"
        );
        assert!((read_wrap_width(700.0, 0.0, true) - 668.0).abs() < 0.001);
        assert!((read_text_origin(1200.0, 40.0, false) - 56.0).abs() < 0.001);
        assert!((read_wrap_width(1200.0, 40.0, false) - 1128.0).abs() < 0.001);
        assert!(
            (read_wrap_width(0.0, 0.0, true) - 10.0).abs() < 0.001,
            "viewport 0 não quebra"
        );
    }

    #[test]
    fn read_rhythm_and_heading_scale() {
        // Corpo da leitura: 1.6× a fonte (15px -> 24px), sem tocar a
        // grade da edição (22px, provado em line_height_scales_*).
        assert!((read_body_line_px(15.0) - 24.0).abs() < 0.001);
        assert!((read_body_line_px(20.0) - 32.0).abs() < 0.001);
        let (h1_font, h1_line, h1_gap) = read_heading_metrics(15.0, 1);
        let (h2_font, _h2_line, h2_gap) = read_heading_metrics(15.0, 2);
        let (h3_font, _h3_line, h3_gap) = read_heading_metrics(15.0, 3);
        let (h4_font, _h4_line, h4_gap) = read_heading_metrics(15.0, 4);
        assert!(
            (h1_font - 25.5).abs() < 0.001 && h1_line > h1_font && (h1_gap - 24.0).abs() < 0.001
        );
        assert!(
            h1_font > h2_font && h2_font > h3_font && h3_font > h4_font,
            "escala decrescente"
        );
        assert!(
            h1_gap > h2_gap && h2_gap > h3_gap && h3_gap > h4_gap && h4_gap > 0.0,
            "respiro antes do título decresce"
        );
        // H4–H6 dividem o mesmo degrau (§2.6 da fatia: ~1.05–1.1×).
        assert_eq!(read_heading_metrics(15.0, 5).0, h4_font);
        assert_eq!(read_heading_metrics(15.0, 6).0, h4_font);
    }

    #[test]
    fn list_marker_bounds_and_accent_split() {
        assert_eq!(list_marker_end("- item"), Some(2));
        assert_eq!(list_marker_end("  * item"), Some(4));
        assert_eq!(list_marker_end("12. item"), Some(4));
        assert_eq!(list_marker_end("texto comum"), None);
        assert_eq!(
            list_marker_end("2024 foi um ano"),
            None,
            "número sem ponto não é marcador ordenado"
        );
        // O run único é partido na fronteira: só o marcador muda de cor.
        let theme = Theme::dark();
        let mut runs = vec![TextRun {
            len: 9,
            font: gpui::font(FONT_SANS),
            color: theme.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        style_list_marker(&mut runs, "- **item**", theme.accent_text);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].len, 2);
        assert_eq!(runs[0].color, theme.accent_text);
        assert_eq!(runs[1].len, 7);
        assert_eq!(runs[1].color, theme.text);
    }

    #[test]
    fn read_kind_matches_by_line_number_not_byte_offset() {
        // Regressão da Fatia A: os blocos são indexados por linha; um
        // título na linha 40 casava por byte nas linhas de baixo.
        let blocks: Vec<(usize, MdBlock)> = vec![
            (0, MdBlock::Frontmatter(vec![])),
            (
                3,
                MdBlock::Heading {
                    level: 1,
                    text: "T".into(),
                },
            ),
            (
                4,
                MdBlock::Code {
                    lang: String::new(),
                    lines: vec!["x".into()],
                },
            ),
            (
                6,
                MdBlock::Quote {
                    depth: 1,
                    lines: vec!["citacao".into()],
                },
            ),
        ];
        assert_eq!(read_kind_for_line(&blocks, 0), Some(ReadKind::Frontmatter));
        assert_eq!(read_kind_for_line(&blocks, 3), Some(ReadKind::Heading(1)));
        assert_eq!(read_kind_for_line(&blocks, 5), Some(ReadKind::Code));
        assert_eq!(read_kind_for_line(&blocks, 6), Some(ReadKind::Quote));
        assert_eq!(read_kind_for_line(&blocks, 99), Some(ReadKind::Quote));
        assert!(read_is_list_line(
            &[(
                2,
                MdBlock::Bullet {
                    indent: 0,
                    text: "item".into(),
                    task: None,
                }
            )],
            2
        ));
        assert!(!read_is_list_line(&blocks, 4));
    }

    #[test]
    fn read_line_block_classifies_rule() {
        let blocks: Vec<(usize, MdBlock)> = vec![
            (3, MdBlock::Rule),
            (4, MdBlock::Paragraph(vec!["depois".into()])),
        ];
        assert_eq!(read_line_block(&blocks, 3, &[]), Some(LineBlock::Rule));
        assert_eq!(read_line_block(&blocks, 4, &[]), None);
    }

    #[test]
    fn sync_target_line_opens_read_at_cursor_with_context() {
        // Fatia 14 (§2.6): entrar na leitura mostra a linha do cursor com
        // duas de contexto, sem passar do fim; nota de 1 linha não quebra.
        assert_eq!(sync_target_line(0, 100), 0);
        assert_eq!(sync_target_line(1, 100), 0);
        assert_eq!(sync_target_line(2, 100), 0);
        assert_eq!(sync_target_line(50, 100), 48);
        assert_eq!(sync_target_line(99, 100), 97);
        assert_eq!(
            sync_target_line(150, 100),
            99,
            "cursor além do fim: última linha"
        );
        assert_eq!(sync_target_line(0, 1), 0);
        assert_eq!(sync_target_line(5, 0), 0, "total vazio não entra em pânico");
    }

    #[test]
    fn read_line_block_classifies_table_and_image_by_line() {
        let blocks: Vec<(usize, MdBlock)> = vec![
            (0, MdBlock::Paragraph(vec!["intro".into()])),
            (
                2,
                MdBlock::Table {
                    header: vec!["A".into(), "B".into()],
                    rows: vec![vec!["1".into(), "2".into()]],
                },
            ),
            (
                5,
                MdBlock::Image {
                    alt: "foto".into(),
                    target: "img/1.png".into(),
                    width: None,
                },
            ),
            (6, MdBlock::Paragraph(vec!["depois".into()])),
        ];
        assert_eq!(read_line_block(&blocks, 0, &[]), None);
        assert_eq!(
            read_line_block(&blocks, 2, &[]),
            Some(LineBlock::Table {
                header: true,
                separator: false,
                row: 0,
                alignments: Vec::new(),
                widths: vec![1, 1],
            })
        );
        assert_eq!(
            read_line_block(&blocks, 3, &[]),
            Some(LineBlock::Table {
                header: false,
                separator: true,
                row: 1,
                alignments: Vec::new(),
                widths: vec![1, 1],
            })
        );
        assert_eq!(
            read_line_block(&blocks, 4, &[]),
            Some(LineBlock::Table {
                header: false,
                separator: false,
                row: 2,
                alignments: Vec::new(),
                widths: vec![1, 1],
            }),
            "linha da única linha de dados"
        );
        assert_eq!(
            read_line_block(&blocks, 5, &[]),
            Some(LineBlock::Image { alt: "foto".into() })
        );
        assert_eq!(read_line_block(&blocks, 6, &[]), None);
        assert_eq!(read_line_block(&blocks, 99, &[]), None);
    }

    #[test]
    fn text_pair_shares_one_allocation_at_open() {
        // Dedup F3 (condicionante do G1): trabalho e base salva nascem
        // apontando para a MESMA alocação — uma copia integral so'.
        let (work, saved) = text_pair("nota grande 🐴\nsegunda linha".to_string());
        assert!(Rc::ptr_eq(&work, &saved));
        assert_eq!(&*work, &*saved);
    }

    #[test]
    fn clean_read_projection_preserves_text_cursor_and_selection() {
        // Leitura limpa (F4) é projeção de leitura: projetar cada linha não
        // toca o texto-fonte nem o cursor/seleção do Buffer — é essa a
        // preservação que o toggle leitura<->edição promete (set_read_mode
        // só liga a projeção no prepaint; o Buffer nem sabe dela).
        let text = "# Título\n\ncorpo **negrito** e [[nota]] aqui";
        let mut buffer = buffer::Buffer::default();
        buffer.set_selection(text, 11..16, false);
        let displays: Vec<String> = text
            .split('\n')
            .map(|line| read_clean::CleanLine::project(line).display)
            .collect();
        assert_eq!(displays[0], "Título");
        assert_eq!(displays[2], "corpo negrito e nota aqui");
        assert_eq!(buffer.selection, 11..16);
        assert_eq!(buffer.cursor(), 16);
        assert_eq!(&text[buffer.selection.clone()], "corpo");
        assert_eq!(text, "# Título\n\ncorpo **negrito** e [[nota]] aqui");
    }

    #[test]
    fn editing_working_copy_never_mutates_saved_base() {
        let (mut work, saved) = text_pair("antes".to_string());
        let edited = buffer::spliced(&work, &(0..5), "depois");
        work = Rc::new(edited);
        assert!(!Rc::ptr_eq(&work, &saved));
        assert_eq!(&*saved, "antes");
        assert_eq!(&*work, "depois");
        // Salvar volta a compartilhar a alocacao, sem copia integral.
        let saved = work.clone();
        assert!(Rc::ptr_eq(&work, &saved));
    }

    // ---- fatia 15: sessão (§3.5) sobre vault real temporário ----
    //
    // A vista é montada num `#[gpui::test]` (sem janela): o serviço real
    // grava/lê o disco, o editor aplica as escolhas ao Buffer de verdade.
    // O gesto físico (clique nos botões do banner) é da sessão manual.

    fn session_vault(tag: &str, disk: &str) -> (Rc<RefCell<EditorService>>, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("nexus-gpui-sessao-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("nota.md"), disk).unwrap();
        let settings = dir.with_extension("settings.json");
        let service = EditorService::new_with_settings_path(
            nexus_storage::vault::Vault::open(dir.clone()).unwrap(),
            settings,
        );
        (Rc::new(RefCell::new(service)), dir)
    }

    fn session_view(
        cx: &mut gpui::TestAppContext,
        tag: &str,
        disk: &str,
    ) -> (
        Entity<EditorView>,
        Rc<RefCell<EditorService>>,
        std::path::PathBuf,
    ) {
        let (service, dir) = session_vault(tag, disk);
        let note = service.borrow().open_note("nota.md").unwrap();
        let svc = service.clone();
        let view = cx.new(|cx| {
            EditorView::new(
                cx.focus_handle(),
                note,
                svc,
                Theme::dark(),
                "nota.md".to_string(),
                "nota.md".to_string(),
                false,
                true,
            )
        });
        (view, service, dir)
    }

    fn disk_text(dir: &std::path::Path) -> String {
        std::fs::read_to_string(dir.join("nota.md")).unwrap()
    }

    fn overwrite_disk(service: &Rc<RefCell<EditorService>>, text: &str) {
        service.borrow_mut().vault().save("nota.md", text).unwrap();
    }

    #[gpui::test]
    async fn resolve_conflict_three_choices_apply_outside_funnel(cx: &mut gpui::TestAppContext) {
        for (tag, choice) in [
            ("local", ResolutionChoice::Local),
            ("external", ResolutionChoice::External),
            ("merged", ResolutionChoice::Merged),
        ] {
            let (view, service, dir) = session_view(cx, tag, "base 🐴\n");
            let resolved = view.update(cx, |v, _cx| {
                v.seed_demo_dirty_text("minha linha\n");
                v.buffer.set_cursor(&v.text, 3);
                overwrite_disk(&service, "base 🐴\nexterna\n");
                assert!(v.save_now().is_err(), "save divergente conflita");
                assert!(
                    v.banners().conflict,
                    "sujo + divergência = banner de conflito"
                );
                v.resolve_conflict_choice(choice)
                    .expect("conflito registrado")
            });
            view.read_with(cx, |v, _cx| {
                assert_eq!(v.working_text(), resolved, "{tag}");
                assert_eq!(
                    v.saved_text.as_str(),
                    resolved.as_str(),
                    "{tag}: serviço gravou, base acompanha"
                );
                assert!(!v.is_dirty(), "{tag}");
                assert!(!v.banners().conflict, "{tag}: banner sai após resolver");
                assert_eq!(v.buffer.cursor(), 3, "{tag}: cursor preservado por byte");
                assert!(
                    v.undo_stack.is_empty() && v.redo_stack.is_empty(),
                    "{tag}: resolução não finge undo"
                );
            });
            assert_eq!(disk_text(&dir), resolved, "{tag}: disco = resolvido");
            match choice {
                ResolutionChoice::Local => {
                    assert!(resolved.contains("minha linha") && !resolved.contains("externa"));
                }
                ResolutionChoice::External => {
                    assert!(resolved.contains("externa") && !resolved.contains("minha linha"));
                }
                ResolutionChoice::Merged => {
                    assert!(resolved.contains("minha linha") && resolved.contains("externa"));
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[gpui::test]
    async fn external_notice_keep_then_conflict_and_load_adopts_disk(
        cx: &mut gpui::TestAppContext,
    ) {
        // Manter: limpo vira aviso externo; manter não muda a base, e a
        // próxima edição/save cai no conflito (sem sobrescrever por baixo).
        let (view, service, dir) = session_view(cx, "keep", "base\n");
        view.update(cx, |v, _cx| {
            overwrite_disk(&service, "base\nexterna\n");
            assert!(v.save_now().is_err());
            assert!(
                v.banners().external && !v.banners().conflict,
                "limpo + divergência = aviso externo"
            );
            v.keep_external_version();
            assert!(!v.banners().external);
            assert_eq!(&*v.saved_text, "base\n", "manter preserva a base antiga");
            v.seed_demo_dirty_text("minha\n");
            assert!(v.save_now().is_err());
            assert!(v.banners().conflict, "próxima edição conflita");
        });
        assert_eq!(disk_text(&dir), "base\nexterna\n", "nada foi sobrescrito");
        let _ = std::fs::remove_dir_all(&dir);

        // Carregar: adota o disco pelo serviço, limpo, sem banner.
        let (view, service, dir) = session_view(cx, "load", "base\n");
        view.update(cx, |v, _cx| {
            overwrite_disk(&service, "base\nexterna\n");
            assert!(v.save_now().is_err());
            assert!(v.banners().external);
            v.load_external_version().unwrap();
            assert_eq!(v.working_text(), "base\nexterna\n");
            assert_eq!(&*v.saved_text, "base\nexterna\n");
            assert!(!v.is_dirty());
            assert!(!v.banners().external && !v.banners().conflict);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    async fn recovery_restore_is_dirty_without_saving_and_discard_clears_journal(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, service, dir) = session_view(cx, "rec", "disco\n");
        // Journal igual ao disco: obsoleto — descarta sem banner.
        service
            .borrow()
            .write_recovery("nota.md", "disco\n")
            .unwrap();
        view.update(cx, |v, _cx| {
            v.check_recovery_now();
            assert!(v.banners().recovery.is_none());
        });
        assert_eq!(service.borrow().check_recovery("nota.md"), None);

        service
            .borrow()
            .write_recovery("nota.md", "rascunho 🐴\n")
            .unwrap();
        view.update(cx, |v, _cx| {
            v.check_recovery_now();
            assert_eq!(v.banners().recovery.as_deref(), Some("rascunho 🐴\n"));
            v.restore_recovery().unwrap();
            assert_eq!(v.working_text(), "rascunho 🐴\n");
            assert!(v.is_dirty(), "restaurado nasce sujo");
            assert_eq!(&*v.saved_text, "disco\n", "base continua a do disco");
            assert!(v.banners().recovery.is_none());
        });
        assert_eq!(disk_text(&dir), "disco\n", "restaurar NÃO salva sozinho");
        assert_eq!(
            service.borrow().check_recovery("nota.md").as_deref(),
            Some("rascunho 🐴\n"),
            "journal só sai no save confirmado ou no descarte"
        );

        // Descartar numa vista nova sobre o mesmo journal: journal some,
        // texto de trabalho intacto.
        let note = service.borrow().open_note("nota.md").unwrap();
        let svc = service.clone();
        let view2 = cx.new(|cx| {
            EditorView::new(
                cx.focus_handle(),
                note,
                svc,
                Theme::dark(),
                "nota.md".to_string(),
                "nota.md".to_string(),
                false,
                true,
            )
        });
        view2.update(cx, |v, _cx| {
            v.check_recovery_now();
            assert!(v.banners().recovery.is_some());
            v.discard_recovery().unwrap();
            assert!(v.banners().recovery.is_none());
            assert_eq!(v.working_text(), "disco\n");
            assert!(!v.is_dirty());
        });
        assert_eq!(service.borrow().check_recovery("nota.md"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    async fn autosave_tick_submits_only_after_interval_and_flush_close_persists(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, _service, dir) = session_view(cx, "auto", "base\n");
        let t0 = view.update(cx, |v, _cx| {
            v.seed_demo_dirty_text("digitado\n");
            v.last_change_at.unwrap()
        });
        assert_eq!(
            view.update(cx, |v, _cx| v
                .autosave_tick(t0 + Duration::from_millis(400), 900)),
            Ok(AutosaveOutcome::Idle),
            "dentro do intervalo não dispara"
        );
        assert_eq!(disk_text(&dir), "base\n");
        assert_eq!(
            view.update(cx, |v, _cx| v
                .autosave_tick(t0 + Duration::from_millis(900), 900)),
            Ok(AutosaveOutcome::Submitted),
            "intervalo completo submete ao save_async"
        );
        assert_eq!(
            view.update(cx, |v, _cx| v
                .autosave_tick(t0 + Duration::from_millis(60_000), 900)),
            Ok(AutosaveOutcome::Idle),
            "em voo não duplica"
        );
        // Fechar a aba drena a gravação em vez de perdê-la.
        view.update(cx, |v, _cx| v.flush_before_close().unwrap());
        assert_eq!(disk_text(&dir), "base\ndigitado\n");
        view.read_with(cx, |v, _cx| {
            assert!(!v.is_dirty());
            assert!(v.pending_save_text.is_none());
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    async fn flush_before_close_conflict_keeps_disk_and_marks_banner(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, service, dir) = session_view(cx, "flushconf", "base\n");
        let result = view.update(cx, |v, _cx| {
            v.seed_demo_dirty_text("minha\n");
            overwrite_disk(&service, "base\nexterna\n");
            v.flush_before_close()
        });
        assert!(result.is_err(), "fechar com conflito não finge sucesso");
        view.read_with(cx, |v, _cx| {
            assert!(
                v.banners().conflict,
                "aba fica aberta com o banner de conflito"
            );
            assert_eq!(v.working_text(), "base\nminha\n");
        });
        assert_eq!(disk_text(&dir), "base\nexterna\n", "disco intocado");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui::test]
    async fn save_error_banner_retries_after_io_recovers(cx: &mut gpui::TestAppContext) {
        let (view, _service, dir) = session_view(cx, "ioerr", "base\n");
        view.update(cx, |v, _cx| {
            v.seed_demo_dirty_text("digitado\n");
        });
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        }
        let result = view.update(cx, |v, _cx| v.save_now());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        assert!(result.is_err(), "save com IO negado falha");
        view.read_with(cx, |v, _cx| {
            assert!(
                v.banners().save_error.is_some(),
                "falha vira banner de erro com retry, nunca silenciosa"
            );
            assert!(matches!(v.save_state, SaveState::Error(_)));
        });
        view.update(cx, |v, _cx| v.retry_save().unwrap());
        view.read_with(cx, |v, _cx| {
            assert!(v.banners().save_error.is_none());
            assert!(!v.is_dirty());
        });
        assert_eq!(disk_text(&dir), "base\ndigitado\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
