use crate::app::{Command, Dialog, NexusApp, Sidebar, ViewMode};
use crate::application::editor::completion::{self, CompletionItem, CompletionKind};
use crate::application::editor::session::CharBlockMapping;
use crate::application::editor::session::ConflictContext;
use crate::application::use_cases::{ConflictResolver, ResolutionChoice};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui::{code_highlight, widgets};
use egui::text::{Galley, LayoutJob, LayoutSection, TextFormat, TextWrapping};
use egui::{
    pos2, Align, Align2, Color32, FontFamily, FontId, Frame, Id, Layout, Margin, RichText,
    Rounding, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use nexus_core::markdown::{self, HighlightKind, InlineStyle, LinkTarget, MdBlock, TableAlignment};
use nexus_storage::index::Index;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

const FIND_CACHE_ID: &str = "nexus_editor_find";
const COMPLETION_CACHE_ID: &str = "nexus_editor_completion";
const SYNC_CACHE_ID: &str = "nexus_editor_sync";
/// Reserved space to the left of the editor where line numbers are painted.
const GUTTER_WIDTH: f32 = 44.0;
/// Left inset of the reading page, so the note sits as a page and not a panel.
const PAGE_INSET: f32 = 88.0;

fn editor_id(rel: &str) -> Id {
    Id::new(("nexus_editor", rel.to_string()))
}

fn find_id() -> Id {
    Id::new(FIND_CACHE_ID)
}

fn digest_of_text(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

// -------------------------------------------------------- syntax highlighting

fn highlight_cache_id(rel: &str) -> Id {
    Id::new(("nexus_highlight", rel.to_string()))
}

/// Everything besides the text that changes the highlighted galley's pixels.
/// The `LayoutJob` itself is rebuilt only when one of these changes.
#[derive(Clone, PartialEq)]
struct HighlightStyleKey {
    dark: bool,
    accent: Color32,
    accent_text: Color32,
    text: Color32,
    strong: Color32,
    muted: Color32,
    info: Color32,
    positive: Color32,
    warning: Color32,
    code_bg: Color32,
    font_size_bits: u32,
    pixels_per_point_bits: u32,
}

impl HighlightStyleKey {
    fn new(p: &Palette, font: &FontId, pixels_per_point: f32) -> Self {
        Self {
            dark: p.dark,
            accent: p.accent,
            accent_text: p.accent_text,
            text: p.text,
            strong: p.strong,
            muted: p.muted,
            info: p.info,
            positive: p.positive,
            warning: p.warning,
            code_bg: p.code_bg,
            font_size_bits: font.size.to_bits(),
            pixels_per_point_bits: pixels_per_point.to_bits(),
        }
    }
}

#[derive(Clone)]
struct HighlightCache {
    digest: u64,
    wrap_width_bits: u32,
    style: HighlightStyleKey,
    galley: Arc<Galley>,
}

fn highlight_format(kind: HighlightKind, p: &Palette, font: &FontId) -> TextFormat {
    let mut format = TextFormat::simple(font.clone(), p.text);
    match kind {
        HighlightKind::Plain => {}
        HighlightKind::Heading => format.color = p.accent_text,
        HighlightKind::Bold => format.color = p.strong,
        HighlightKind::Italic => {
            format.color = p.text;
            format.italics = true;
        }
        HighlightKind::Code => {
            format.color = p.info;
            format.background = p.code_bg;
        }
        HighlightKind::WikiLink | HighlightKind::Link => {
            format.color = p.accent_text;
            format.underline = Stroke::new(1.0_f32, p.accent);
        }
        HighlightKind::Tag => format.color = p.warning,
        HighlightKind::Task => format.color = p.positive,
        HighlightKind::Quote => format.color = p.muted,
    }
    format
}

/// Builds a layout job whose glyph metrics are identical to the plain-text
/// layout: same font, same wrap width, same defaults. Only colours change, so
/// egui's caret mapping (which uses the returned galley) stays in sync.
fn highlight_layout_job(text: &str, wrap_width: f32, p: &Palette, font: &FontId) -> LayoutJob {
    let mut job = LayoutJob {
        text: text.to_string(),
        wrap: TextWrapping {
            max_width: wrap_width,
            ..Default::default()
        },
        ..Default::default()
    };
    let spans = markdown::highlight_ranges(text);
    if spans.is_empty() {
        job.sections.push(LayoutSection {
            leading_space: 0.0,
            byte_range: 0..0,
            format: TextFormat::simple(font.clone(), p.text),
        });
        return job;
    }
    for span in spans {
        if span.byte_range.is_empty() {
            continue;
        }
        job.sections.push(LayoutSection {
            leading_space: 0.0,
            byte_range: span.byte_range,
            format: highlight_format(span.kind, p, font),
        });
    }
    job
}

/// The `TextEdit::layouter` callback: caches the laid-out galley per text
/// digest so a stationary editor does no highlighting or layout work per frame.
fn highlighted_galley(
    ui: &Ui,
    text: &str,
    wrap_width: f32,
    cache_id: Id,
    p: &Palette,
    font: &FontId,
) -> Arc<Galley> {
    let digest = digest_of_text(text);
    let wrap_width_bits = wrap_width.to_bits();
    let style = HighlightStyleKey::new(p, font, ui.ctx().pixels_per_point());
    if let Some(cache) = ui.ctx().data(|d| d.get_temp::<HighlightCache>(cache_id)) {
        if cache.digest == digest
            && cache.wrap_width_bits == wrap_width_bits
            && cache.style == style
        {
            return cache.galley;
        }
    }
    let job = highlight_layout_job(text, wrap_width, p, font);
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            cache_id,
            HighlightCache {
                digest,
                wrap_width_bits,
                style,
                galley: Arc::clone(&galley),
            },
        )
    });
    galley
}

#[derive(Clone)]
struct CodeGalleyCache {
    digest: u64,
    lang: String,
    wrap_width_bits: u32,
    style: HighlightStyleKey,
    galley: Arc<Galley>,
}

/// Lays out one fenced code block with syntax colours. The galley is cached by
/// (block id, text, language, theme and wrap width), so scrolling a long note
/// does not retokenise every code block each frame.
fn code_galley(
    ui: &Ui,
    block_id: Id,
    lang: &str,
    text: &str,
    wrap_width: f32,
    p: &Palette,
) -> Arc<Galley> {
    let font = theme::font(12.0, theme::mono());
    let digest = digest_of_text(text);
    let wrap_width_bits = wrap_width.to_bits();
    let style = HighlightStyleKey::new(p, &font, ui.ctx().pixels_per_point());
    let cache_id = Id::new(("nexus.code_highlight", block_id));
    if let Some(cache) = ui.ctx().data(|d| d.get_temp::<CodeGalleyCache>(cache_id)) {
        if cache.digest == digest
            && cache.lang == lang
            && cache.wrap_width_bits == wrap_width_bits
            && cache.style == style
        {
            return cache.galley;
        }
    }
    let job = code_highlight::layout_job(lang, text, wrap_width, p, &font);
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            cache_id,
            CodeGalleyCache {
                digest,
                lang: lang.to_string(),
                wrap_width_bits,
                style,
                galley: Arc::clone(&galley),
            },
        )
    });
    galley
}

/// Pairs each *source* line number with the screen position of its first
/// visual row. Wrapped continuation rows have no line number.
///
/// `(row_min_y, row_height, ends_with_newline)` mirrors `epaint::text::Row`.
fn gutter_rows(rows: &[(f32, f32, bool)], galley_pos_y: f32) -> Vec<(usize, f32, f32)> {
    let mut line = 1usize;
    let mut at_line_start = true;
    let mut labels = Vec::new();
    for &(min_y, height, ends_with_newline) in rows {
        if at_line_start {
            labels.push((line, min_y + galley_pos_y, height));
        }
        if ends_with_newline {
            line += 1;
            at_line_start = true;
        } else {
            at_line_start = false;
        }
    }
    labels
}

/// Replaces `range` (character indices) with `before + selection + after` and
/// returns the new text plus the character range of the wrapped selection.
fn wrap_selection(
    text: &str,
    range: Range<usize>,
    before: &str,
    after: &str,
) -> (String, Range<usize>) {
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    let start = range.start.min(total);
    let end = range.end.min(total).max(start);
    let mut out = String::with_capacity(text.len() + before.len() + after.len());
    out.extend(chars[..start].iter());
    out.push_str(before);
    out.extend(chars[start..end].iter());
    out.push_str(after);
    out.extend(chars[end..].iter());
    let selected_start = start + before.chars().count();
    (out, selected_start..selected_start + (end - start))
}

/// True when the note editor (or its in-note find field) owns the keyboard.
/// `app.rs` uses this to leave Ctrl+F to the in-note find bar instead of
/// opening the vault-wide search on top of it.
pub fn has_editor_focus(ctx: &egui::Context, rel: &str) -> bool {
    ctx.memory(|m| m.has_focus(editor_id(rel)) || m.has_focus(find_id()))
}

pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();

    if app.tabs.is_empty() {
        let available = ui.available_size();
        let mut clicked = false;
        ui.allocate_ui_with_layout(available, Layout::top_down(Align::Center), |ui| {
            // Center the invitation in the editor instead of leaving it at the
            // top edge; keep a modest top allowance for the shared tab row.
            ui.add_space(((available.y - 190.0) * 0.5 - 52.0).max(8.0));
            ui.set_max_width(420.0);
            clicked = widgets::empty_state(
                ui,
                Icon::File,
                "Nenhuma nota aberta",
                "Crie uma nota ou abra um documento pela barra lateral ou pela busca.",
                Some("Nova nota"),
                &p,
            )
            .is_some_and(|response| response.clicked());
        });
        if clicked {
            app.run_command(Command::NewNote);
        }
        return;
    }

    tab_strip(app, ui, &p);
    ui.add_space(2.0);

    let Some(idx) = app.active else { return };
    if idx >= app.tabs.len() {
        return;
    }
    let (title, mode, rel, dirty, recovery, external, error, scroll_to, conflict) = {
        let t = &app.tabs[idx];
        (
            t.title(),
            t.mode,
            t.rel.clone(),
            t.dirty(),
            t.recovery().map(|s| s.to_string()),
            t.session.external_version.clone(),
            t.error.clone(),
            t.scroll_to_line,
            t.session.conflict.clone(),
        )
    };

    // Ctrl+F inside the note opens the in-note find bar. The global vault
    // search belongs to app.rs; we only consume the key while the editor (or
    // the find field itself) has focus, so the two never fight over it.
    // Ctrl+H opens the same bar but focuses the replace field.
    if ui.memory(|m| m.has_focus(editor_id(&rel)) || m.has_focus(find_id())) {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F)) {
            ui.ctx()
                .data_mut(|d| d.get_temp_mut_or_default::<FindState>(find_id()).open = true);
            ui.memory_mut(|m| m.request_focus(find_id()));
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::H)) {
            ui.ctx().data_mut(|d| {
                let state = d.get_temp_mut_or_default::<FindState>(find_id());
                state.open = true;
            });
            let replace_id = Id::new(("nexus_find_replace", rel.to_string()));
            ui.memory_mut(|m| m.request_focus(replace_id));
        }
    }

    let _ = (title, dirty);
    banners(
        app,
        ui,
        &p,
        idx,
        BannerState {
            recovery: &recovery,
            external: &external,
            error: &error,
            conflict: &conflict,
        },
    );
    find_bar(app, ui, idx, &rel, &p, mode);
    match mode {
        ViewMode::Edit => editor_view(app, ui, idx),
        ViewMode::Read => reader_view(app, ui, idx, &rel, &p, scroll_to),
    }
}

// ------------------------------------------------------------------ tabs

fn tab_strip(app: &mut NexusApp, ui: &mut Ui, p: &Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let can_back = app.history_pos > 0;
        let can_forward = app.history_pos + 1 < app.history.len();
        if widgets::icon_button_enabled(
            ui,
            Icon::ArrowLeft,
            14.0,
            p.muted,
            "Voltar  Alt+←",
            can_back,
        )
        .clicked()
        {
            app.go_back();
        }
        if widgets::icon_button_enabled(
            ui,
            Icon::ArrowRight,
            14.0,
            p.muted,
            "Avançar  Alt+→",
            can_forward,
        )
        .clicked()
        {
            app.go_forward();
        }
        ui.add_space(4.0);
        ScrollArea::horizontal()
            .id_salt(Id::new("nexus_tab_strip"))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for i in 0..app.tabs.len() {
                        let (title, dirty, active) = {
                            let t = &app.tabs[i];
                            let file = t.rel.rsplit('/').next().unwrap_or(&t.rel);
                            let titled = if file.ends_with(".md") {
                                file.to_string()
                            } else {
                                format!("{file}.md")
                            };
                            (titled, t.dirty(), Some(i) == app.active)
                        };
                        let font = theme::font(12.0, theme::medium());
                        let galley = ui.painter().layout_no_wrap(
                            title.clone(),
                            font.clone(),
                            Color32::WHITE,
                        );
                        let width = (galley.size().x + 50.0).clamp(110.0, 220.0);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
                        let fill = if active {
                            p.active
                        } else if resp.hovered() {
                            p.hover
                        } else {
                            Color32::TRANSPARENT
                        };
                        if fill != Color32::TRANSPARENT {
                            ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
                        }
                        if active {
                            let bar = egui::Rect::from_min_size(
                                pos2(rect.left() + 8.0, rect.bottom() - 2.0),
                                Vec2::new(rect.width() - 16.0, 2.0),
                            );
                            ui.painter().rect_filled(bar, Rounding::same(1.0), p.accent);
                        }
                        if active {
                            ui.painter().circle_filled(
                                pos2(rect.left() + 9.0, rect.center().y),
                                3.0,
                                p.accent,
                            );
                        }
                        if resp.has_focus() {
                            widgets::focus_ring(ui, rect, p);
                        }
                        ui.painter().text(
                            pos2(
                                rect.left() + if active { 18.0 } else { 10.0 },
                                rect.center().y,
                            ),
                            Align2::LEFT_CENTER,
                            &title,
                            font,
                            if active { p.strong } else { p.muted },
                        );
                        if dirty {
                            ui.painter().circle_filled(
                                pos2(rect.right() - 24.0, rect.center().y),
                                3.0,
                                p.warning,
                            );
                        }
                        let close_rect = egui::Rect::from_min_size(
                            pos2(rect.right() - 21.0, rect.center().y - 7.0),
                            Vec2::splat(14.0),
                        );
                        let close = ui.allocate_rect(close_rect, Sense::click());
                        if close.hovered() {
                            ui.painter()
                                .circle_filled(close_rect.center(), 7.0, p.hover);
                        }
                        icons::paint_at(
                            ui.painter(),
                            close_rect.center(),
                            9.0,
                            Icon::Close,
                            if close.hovered() { p.strong } else { p.faint },
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            app.active = Some(i);
                            app.refresh_connections(true);
                        }
                        if resp.clicked_by(egui::PointerButton::Middle) || close.clicked() {
                            app.close_tab(i);
                        }
                        resp.on_hover_text(title.as_str());
                        close.on_hover_text("Fechar aba");
                    }
                    if widgets::icon_button(ui, Icon::Plus, 14.0, p.muted, "Nova nota  Ctrl+N")
                        .clicked()
                    {
                        app.run_command(Command::NewNote);
                    }
                });
            });
    });
}

// ------------------------------------------------------------------ banners

fn banner_frame(_p: &Palette, color: Color32) -> Frame {
    Frame::none()
        .fill(color.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(12.0, 9.0))
}

/// Bundled banner state so the render helper stays under clippy's
/// `too_many_arguments` limit.
struct BannerState<'a> {
    recovery: &'a Option<String>,
    external: &'a Option<String>,
    error: &'a Option<String>,
    conflict: &'a Option<ConflictContext>,
}

fn banners(app: &mut NexusApp, ui: &mut Ui, p: &Palette, idx: usize, state: BannerState<'_>) {
    if let Some(err) = state.error {
        banner_frame(p, p.danger).show(ui, |ui| {
            ui.label(
                RichText::new("Falha ao salvar")
                    .font(theme::font(12.0, theme::semibold()))
                    .color(p.danger),
            );
            ui.label(
                RichText::new(err)
                    .font(theme::font(11.5, theme::proportional()))
                    .color(p.text),
            );
            if widgets::ghost_button(ui, "Tentar salvar de novo", p, false).clicked() {
                app.save_tab(idx, false);
            }
        });
        ui.add_space(6.0);
    }
    if let Some(conflict) = state.conflict {
        banner_frame(p, p.warning).show(ui, |ui| {
            ui.label(
                RichText::new("Conflito de salvamento")
                    .font(theme::font(12.0, theme::semibold()))
                    .color(p.warning),
            );
            ui.label(
                RichText::new("O arquivo foi alterado em outro programa ou a última tentativa de salvamento perdeu a corrida.")
                    .font(theme::font(11.5, theme::proportional()))
                    .color(p.text),
            );
            let resolver = ConflictResolver::new();
            let prompt = resolver.prompt_user(conflict);
            ui.horizontal(|ui| {
                if widgets::ghost_button(ui, "Manter minha versão", p, false).clicked() {
                    app.resolve_conflict(idx, ResolutionChoice::Local);
                }
                ui.add_space(6.0);
                if widgets::ghost_button(ui, "Usar versão do disco", p, false).clicked() {
                    app.resolve_conflict(idx, ResolutionChoice::External);
                }
            });
            if prompt.has_conflict() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if widgets::ghost_button(ui, "Fazer merge", p, false).clicked() {
                        app.resolve_conflict(idx, ResolutionChoice::Merged);
                    }
                });
            }
        });
        ui.add_space(6.0);
    } else if state.external.is_some() {
        banner_frame(p, p.warning).show(ui, |ui| {
            ui.label(
                RichText::new("A nota mudou no disco")
                    .font(theme::font(12.0, theme::semibold()))
                    .color(p.warning),
            );
            ui.label(
                RichText::new("Outro programa alterou este arquivo enquanto você editava.")
                    .font(theme::font(11.5, theme::proportional()))
                    .color(p.text),
            );
            ui.horizontal(|ui| {
                if widgets::ghost_button(ui, "Carregar a versão do disco", p, false).clicked() {
                    app.load_external(idx);
                }
                ui.add_space(6.0);
                if widgets::ghost_button(ui, "Manter minha versão", p, false).clicked() {
                    app.keep_external(idx);
                }
            });
        });
        ui.add_space(6.0);
    }
    if state.recovery.is_some() {
        banner_frame(p, p.info).show(ui, |ui| {
            ui.label(
                RichText::new("Rascunho não salvo encontrado")
                    .font(theme::font(12.0, theme::semibold()))
                    .color(p.info),
            );
            ui.label(
                RichText::new(
                    "O NEXUS guardou uma versão escrita pouco antes de um encerramento inesperado.",
                )
                .font(theme::font(11.5, theme::proportional()))
                .color(p.text),
            );
            ui.horizontal(|ui| {
                if widgets::primary_button(ui, "Restaurar versão", p).clicked() {
                    app.restore_recovery(idx);
                }
                ui.add_space(6.0);
                if widgets::ghost_button(ui, "Descartar", p, false).clicked() {
                    app.discard_recovery(idx);
                }
            });
        });
        ui.add_space(6.0);
    }
}

// ------------------------------------------------------------------ editor

/// Character index (not bytes) of the start of `line`, 0-based.
fn char_index_of_line(text: &str, line: usize) -> Option<usize> {
    if line == 0 {
        return Some(0);
    }
    let mut current = 0usize;
    let mut chars = 0usize;
    for ch in text.chars() {
        chars += 1;
        if ch == '\n' {
            current += 1;
            if current == line {
                return Some(chars);
            }
        }
    }
    (current + 1 == line).then_some(chars)
}

/// Character range of `line`. Unlike `session::char_offset_of_line`, this
/// counts characters, so accented text maps to the same offsets egui uses.
fn char_range_of_line(text: &str, line: usize) -> Option<Range<usize>> {
    // `char_index_of_line` treats one line past the last newline as valid,
    // which would create a phantom empty line for text without a trailing \n.
    if line >= text.split('\n').count() {
        return None;
    }
    let start = char_index_of_line(text, line)?;
    let end = char_index_of_line(text, line + 1).unwrap_or_else(|| text.chars().count());
    Some(start..end.max(start))
}

/// Line containing a character offset (egui cursor units).
pub fn line_of_char_index(text: &str, char_index: usize) -> usize {
    let mut line = 0usize;
    for (index, (_, ch)) in text.char_indices().enumerate() {
        if index >= char_index {
            break;
        }
        if ch == '\n' {
            line += 1;
        }
    }
    line
}

/// Correct char-offset map for `EditorReaderSync` (its own `build_map` still
/// uses byte lengths). Kept here so no file outside the editor UI has to change.
fn correct_char_map(text: &str) -> Vec<CharBlockMapping> {
    let lines = text.split('\n').count();
    (0..lines)
        .filter_map(|line| {
            let char_range = char_range_of_line(text, line)?;
            Some(CharBlockMapping {
                char_range,
                line_no: line,
                block_idx: line,
                inline_offset: 0,
            })
        })
        .collect()
}

#[derive(Clone, Default)]
struct SyncMapCache {
    rel: String,
    digest: u64,
}

/// Find bar state, kept in egui memory so it survives tab switches without
/// adding fields to `NexusApp`.
#[derive(Clone, Default)]
struct FindState {
    open: bool,
    query: String,
    case_sensitive: bool,
    replace: String,
    current: usize,
    /// (text digest, query, case sensitivity) the matches were built for.
    match_key: (u64, String, bool),
    /// Non-overlapping matches as (start, end) character ranges.
    matches: Vec<(usize, usize)>,
}

/// Finds `query` in `text` and returns character ranges.
///
/// Lowercasing is done char by char while tracking the original character
/// index, so non-ASCII text never shifts the reported offsets.
fn find_matches(text: &str, query: &str, case_sensitive: bool) -> Vec<(usize, usize)> {
    let raw_query: Vec<char> = query.chars().collect();
    if raw_query.is_empty() {
        return Vec::new();
    }
    let needle: Vec<char> = if case_sensitive {
        raw_query
    } else {
        raw_query.iter().flat_map(|c| c.to_lowercase()).collect()
    };
    if needle.is_empty() {
        return Vec::new();
    }
    let mut haystack = Vec::new();
    let mut original_index = Vec::new();
    for (char_index, ch) in text.chars().enumerate() {
        if case_sensitive {
            haystack.push(ch);
            original_index.push(char_index);
        } else {
            for lower in ch.to_lowercase() {
                haystack.push(lower);
                original_index.push(char_index);
            }
        }
    }
    let mut matches = Vec::new();
    let mut start = 0usize;
    while start + needle.len() <= haystack.len() {
        if haystack[start..start + needle.len()] == needle[..] {
            matches.push((
                original_index[start],
                original_index[start + needle.len() - 1] + 1,
            ));
            start += needle.len();
        } else {
            start += 1;
        }
    }
    matches
}

#[derive(Clone, Default)]
struct CompletionCache {
    entries_len: usize,
    data: completion::CompletionData,
    queries: HashMap<(u8, String), Vec<CompletionItem>>,
}

/// Suggestions backed by pre-lowercased index data and a small query cache.
fn cached_completion_items(
    ctx: &egui::Context,
    index: Option<&Index>,
    kind: CompletionKind,
    query: &str,
    limit: usize,
) -> Vec<CompletionItem> {
    let entries_len = index.map(|i| i.entries.len()).unwrap_or(0);
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<CompletionCache>(Id::new(COMPLETION_CACHE_ID));
        if cache.entries_len != entries_len {
            cache.entries_len = entries_len;
            cache.data = index
                .map(completion::CompletionData::from_index)
                .unwrap_or_default();
            cache.queries.clear();
        }
        let kind_key = match kind {
            CompletionKind::WikiLink => 0,
            CompletionKind::Tag => 1,
        };
        let key = (kind_key, query.to_string());
        if let Some(items) = cache.queries.get(&key) {
            return items.clone();
        }
        let items = completion::items_from_data(&cache.data, kind, query, limit);
        if cache.queries.len() >= 64 {
            cache.queries.clear();
        }
        cache.queries.insert(key, items.clone());
        items
    })
}

/// Replaces a single match range with the replacement text.
/// Range is in character indices (not bytes).
fn replace_range(text: &str, range: Range<usize>, replacement: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let start = range.start;
    let end = range.end;
    if start >= chars.len() || end > chars.len() || start >= end {
        return text.to_string();
    }
    let mut result = String::with_capacity(text.len() + replacement.len());
    for ch in &chars[..start] {
        result.push(*ch);
    }
    result.push_str(replacement);
    for ch in &chars[end..] {
        result.push(*ch);
    }
    result
}

/// Replaces all matches with the replacement text.
/// Matches are processed in reverse order to preserve valid character indices.
fn replace_all(text: &str, matches: &[(usize, usize)], replacement: &str) -> String {
    if matches.is_empty() {
        return text.to_string();
    }
    let mut result = text.to_string();
    for &(start, end) in matches.iter().rev() {
        result = replace_range(&result, start..end, replacement);
    }
    result
}

fn find_bar(app: &mut NexusApp, ui: &mut Ui, idx: usize, rel: &str, p: &Palette, mode: ViewMode) {
    // Find bar only available in Edit mode
    if mode != ViewMode::Edit {
        return;
    }

    let id = find_id();
    let digest = digest_of_text(&app.tabs[idx].session.working_text);
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<FindState>(id).unwrap_or_default());
    if !state.open {
        return;
    }

    let key = (digest, state.query.clone(), state.case_sensitive);
    if state.match_key != key {
        state.matches = find_matches(
            &app.tabs[idx].session.working_text,
            &state.query,
            state.case_sensitive,
        );
        state.match_key = key;
        state.current = 0;
    }

    let focused = ui.memory(|m| m.has_focus(id));
    let alt = ui.input(|i| i.modifiers.alt);
    let mut step = 0isize;
    let mut close = false;
    let mut replace_requested = false;

    if focused {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            step = if ui.input(|i| i.modifiers.shift) {
                -1
            } else {
                1
            };
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close = true;
        }
    }

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Buscar:")
                .font(theme::font(11.5, theme::medium()))
                .color(p.muted),
        );
        let find_id = id;
        ui.add(
            egui::TextEdit::singleline(&mut state.query)
                .id(find_id)
                .desired_width(190.0)
                .hint_text("texto na nota"),
        );

        // Replace field (only shown when open)
        ui.label(
            RichText::new("Substituir:")
                .font(theme::font(11.5, theme::medium()))
                .color(p.muted),
        );
        let replace_id = Id::new(("nexus_find_replace", rel.to_string()));
        ui.add(
            egui::TextEdit::singleline(&mut state.replace)
                .id(replace_id)
                .desired_width(150.0)
                .hint_text("texto para substituir"),
        );

        // Focus on replace field when Ctrl+H is pressed
        if focused && alt && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::H)) {
            ui.memory_mut(|m| m.request_focus(replace_id));
        }

        let count = if state.matches.is_empty() {
            "0 resultados".to_string()
        } else {
            format!("{} / {}", state.current + 1, state.matches.len())
        };
        ui.label(
            RichText::new(count)
                .font(theme::font(11.0, theme::proportional()))
                .color(p.muted),
        );
        if widgets::icon_button(ui, Icon::ArrowLeft, 12.0, p.muted, "Anterior  Shift+Enter")
            .clicked()
        {
            step = -1;
        }
        if widgets::icon_button(ui, Icon::ArrowRight, 12.0, p.muted, "Próximo  Enter").clicked() {
            step = 1;
        }

        // Substituir (Replace) button
        if !state.matches.is_empty() && !state.replace.is_empty() {
            if widgets::icon_button(ui, Icon::ArrowRight, 12.0, p.positive, "Substituir").clicked()
            {
                replace_requested = true;
            }
            if ui
                .add_sized(Vec2::new(80.0, 24.0), egui::Button::new("Substituir tudo"))
                .clicked()
            {
                if let Some(tab) = app.tabs.get_mut(idx) {
                    tab.session.working_text =
                        replace_all(&tab.session.working_text, &state.matches, &state.replace);
                    state.query = String::new();
                    state.replace = String::new();
                    state.matches.clear();
                    app.mark_changed(idx);
                }
            }
        }

        if widgets::icon_button(ui, Icon::Close, 12.0, p.muted, "Fechar busca").clicked() {
            close = true;
        }
    });

    if step != 0 && !state.matches.is_empty() {
        let len = state.matches.len() as isize;
        state.current = ((state.current as isize + step).rem_euclid(len)) as usize;
        let (start, end) = state.matches[state.current];
        app.tabs[idx].match_selection = Some(start..end);
        let line = line_of_char_index(&app.tabs[idx].session.working_text, start);
        app.tabs[idx].scroll_to_line = Some(line);
    }

    // Handle single replace
    if replace_requested && !state.matches.is_empty() {
        if let Some(tab) = app.tabs.get_mut(idx) {
            let (start, end) = state.matches[state.current];
            tab.session.working_text =
                replace_range(&tab.session.working_text, start..end, &state.replace);
            app.mark_changed(idx);
        }
        state.current = 0;
        state.matches = Vec::new();
    }

    if close {
        state.open = false;
        ui.memory_mut(|m| m.request_focus(editor_id(rel)));
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
}

fn editor_view(app: &mut NexusApp, ui: &mut Ui, idx: usize) {
    let Some(rel) = app.tabs.get(idx).map(|t| t.rel.clone()) else {
        return;
    };
    let scroll_to = app.tabs.get(idx).and_then(|t| t.scroll_to_line);
    let match_selection = app.tabs.get_mut(idx).and_then(|t| t.match_selection.take());
    let editor_font = theme::font((app.settings.font_size - 1.0).max(12.0), theme::mono());
    let palette = app.palette.clone();

    // Formatting shortcuts. They only run while this TextEdit owns the
    // keyboard, and never while a completion popup is navigating with Enter.
    // The selection comes from the state the TextEdit stored last frame.
    let mut formatting_selection: Option<Range<usize>> = None;
    let mut suppressed_palette = false;
    {
        let completion_active = app
            .tabs
            .get(idx)
            .is_some_and(|tab| tab.session.completion.active);
        if ui.memory(|m| m.has_focus(editor_id(&rel))) && !completion_active {
            let mut markers: Option<(&'static str, &'static str)> = None;
            ui.input_mut(|input| {
                if input.consume_key(egui::Modifiers::CTRL, egui::Key::B) {
                    markers = Some(("**", "**"));
                } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::I) {
                    markers = Some(("_", "_"));
                } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::K) {
                    markers = Some(("[", "]()"));
                    suppressed_palette = true;
                } else if input.modifiers.ctrl && input.num_presses(egui::Key::K) > 0 {
                    // app.rs consumes Ctrl+K for the command palette before
                    // the editor sees this frame. `num_presses` still reports
                    // it, so the editor can own the shortcut when focused.
                    markers = Some(("[", "]()"));
                    suppressed_palette = true;
                }
            });
            if let Some((before, after)) = markers {
                let state =
                    egui::widgets::text_edit::TextEditState::load(ui.ctx(), editor_id(&rel));
                let range = state
                    .and_then(|state| state.cursor.char_range())
                    .map(|range| {
                        let start = range.primary.index.min(range.secondary.index);
                        let end = range.primary.index.max(range.secondary.index);
                        start..end
                    })
                    .unwrap_or(0..0);
                if let Some(tab) = app.tabs.get_mut(idx) {
                    let (text, selection) =
                        wrap_selection(&tab.session.working_text, range, before, after);
                    tab.session.working_text = text;
                    formatting_selection = Some(selection);
                }
                if suppressed_palette {
                    // Undo the palette app.rs opened with the same key press.
                    app.palette_open = false;
                    app.palette_focus = false;
                }
            }
        }
    }
    let formatting_applied = formatting_selection.is_some();

    // 1. Keyboard navigation for an open completion popup. This runs *before*
    //    the TextEdit so consumed keys never insert a newline or move the caret.
    let mut completion_applied = false;
    let mut pending_cursor: Option<usize>;
    {
        let tab = &mut app.tabs[idx];
        let completion = &mut tab.session.completion;
        pending_cursor = completion.pending_cursor.take();
        if completion.active && !completion.items.is_empty() {
            let mut up = false;
            let mut down = false;
            let mut enter = false;
            let mut tab_key = false;
            let mut esc = false;
            ui.input_mut(|input| {
                up = input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
                down = input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
                enter = input.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
                tab_key = input.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
                esc = input.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
            });
            if esc {
                completion.dismiss();
            } else if up {
                completion.move_up();
            } else if down {
                completion.move_down();
            } else if enter || tab_key {
                if let Some(item) = completion.selected_item().cloned() {
                    let (new_text, new_cursor) = completion::apply_completion(
                        &tab.session.working_text,
                        completion.trigger_start,
                        completion.cursor,
                        &item.insert,
                    );
                    tab.session.working_text = new_text;
                    pending_cursor = Some(new_cursor);
                    completion_applied = true;
                    completion.dismiss();
                }
            }
        }
    }

    // 2. Render the editor and capture the caret position / popup anchor.
    let mut changed = false;
    let mut caret: Option<(usize, egui::Pos2, egui::Id)> = None;
    ScrollArea::vertical()
        .id_salt(Id::new(("nexus_editor_scroll", rel.clone())))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (resp_changed, target) = {
                let Some(tab) = app.tabs.get_mut(idx) else {
                    return;
                };
                let cache_id = highlight_cache_id(&rel);
                let p = &palette;
                let layouter_font = editor_font.clone();
                let mut layouter = move |ui: &Ui, text: &str, wrap_width: f32| {
                    highlighted_galley(ui, text, wrap_width, cache_id, p, &layouter_font)
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space((PAGE_INSET - GUTTER_WIDTH).max(0.0));
                    let (gutter_rect, _) =
                        ui.allocate_exact_size(Vec2::new(GUTTER_WIDTH, 0.0), Sense::hover());
                    let mut resp = egui::TextEdit::multiline(&mut tab.session.working_text)
                        .code_editor()
                        .font(editor_font.clone())
                        .desired_rows(26)
                        .desired_width(ui.available_width())
                        .id(editor_id(&rel))
                        .layouter(&mut layouter)
                        .show(ui);

                    // Apply a caret set by a formatting shortcut, a completion, a find match,
                    // or by scroll_to_line (in that priority order).
                    let override_range = formatting_selection
                        .clone()
                        .map(|range| {
                            egui::text::CCursorRange::two(
                                egui::text::CCursor::new(range.start),
                                egui::text::CCursor::new(range.end),
                            )
                        })
                        .or_else(|| {
                            match_selection.map(|range| {
                                egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(range.start),
                                    egui::text::CCursor::new(range.end),
                                )
                            })
                        })
                        .or_else(|| {
                            pending_cursor
                                .or_else(|| {
                                    scroll_to.and_then(|line| {
                                        char_index_of_line(&tab.session.working_text, line)
                                    })
                                })
                                .map(|index| {
                                    egui::text::CCursorRange::one(egui::text::CCursor::new(index))
                                })
                        });
                    let need_store = override_range.is_some();
                    if let Some(range) = override_range {
                        resp.state.cursor.set_char_range(Some(range));
                    }

                    // Keep the char-offset map aligned with the current text. The
                    // map is what `EditorReaderSync::sync_position()` reads when the
                    // mode is toggled, and its own byte-based builder is wrong for
                    // accented notes.
                    let digest = digest_of_text(&tab.session.working_text);
                    let mut sync_cache = ui.ctx().data_mut(|d| {
                        d.get_temp::<SyncMapCache>(Id::new(SYNC_CACHE_ID))
                            .unwrap_or_default()
                    });
                    if sync_cache.rel != rel || sync_cache.digest != digest {
                        tab.session.reader_sync.char_to_block_map =
                            correct_char_map(&tab.session.working_text);
                        sync_cache.rel = rel.clone();
                        sync_cache.digest = digest;
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(Id::new(SYNC_CACHE_ID), sync_cache));
                    }

                    // Capture the caret for completion detection and mode sync.
                    if let Some(range) = resp.state.cursor.char_range() {
                        tab.session
                            .reader_sync
                            .capture_cursor(range.primary.index, Some(range.secondary.index));
                        let cursor = range.primary.index;
                        let anchor = resp
                            .galley
                            .pos_from_ccursor(egui::text::CCursor::new(cursor))
                            .translate(resp.galley_pos.to_vec2())
                            .left_top();
                        caret = Some((cursor, anchor, resp.response.id));
                    }

                    // Gutter: one label per source line, placed on the first
                    // visual row of that line. Wrapped rows are left blank.
                    let rows: Vec<(f32, f32, bool)> = resp
                        .galley
                        .rows
                        .iter()
                        .map(|row| (row.rect.min.y, row.rect.height(), row.ends_with_newline))
                        .collect();
                    let labels = gutter_rows(&rows, resp.galley_pos.y);
                    let clip_top = resp.text_clip_rect.top().max(ui.clip_rect().top());
                    let clip_bottom = resp.text_clip_rect.bottom().min(ui.clip_rect().bottom());
                    if clip_bottom > clip_top {
                        let clip = egui::Rect::from_min_max(
                            pos2(gutter_rect.min.x, clip_top),
                            pos2(gutter_rect.max.x, clip_bottom),
                        );
                        let painter = ui.painter().with_clip_rect(clip);
                        let active_line = resp.state.cursor.char_range().map(|range| {
                            line_of_char_index(&tab.session.working_text, range.primary.index)
                        });
                        for (line_no, y, height) in labels {
                            if y < clip_top - height || y > clip_bottom {
                                continue;
                            }
                            let color = if active_line == Some(line_no - 1) {
                                palette.accent_text
                            } else {
                                palette.faint
                            };
                            painter.text(
                                pos2(gutter_rect.max.x - 8.0, y + height * 0.5),
                                Align2::RIGHT_CENTER,
                                line_no.to_string(),
                                editor_font.clone(),
                                color,
                            );
                        }
                    }

                    if need_store {
                        resp.state.store(ui.ctx(), resp.response.id);
                    }

                    let target = scroll_to.and_then(|line| {
                        let ccursor = egui::text::CCursor::new(char_index_of_line(
                            &tab.session.working_text,
                            line,
                        )?);
                        Some(
                            resp.galley
                                .pos_from_ccursor(ccursor)
                                .translate(resp.galley_pos.to_vec2()),
                        )
                    });
                    (resp.response.changed(), target)
                })
                .inner
            };
            if let Some(rect) = target {
                ui.scroll_to_rect(rect, Some(Align::Min));
            }
            changed = resp_changed || formatting_applied;
        });

    // 3. Detect a trigger and refresh suggestions.
    let mut popup_anchor = None;
    if let Some((cursor, anchor, _editor_id)) = caret {
        match completion::detect_trigger(&app.tabs[idx].session.working_text, cursor) {
            Some((kind, start, query)) => {
                let tab = &mut app.tabs[idx];
                let completion = &mut tab.session.completion;
                let suppressed = completion.dismissed
                    && completion.query == query
                    && completion.kind == Some(kind);
                if !suppressed {
                    let rebuild = completion.query != query
                        || completion.kind != Some(kind)
                        || !completion.active;
                    if rebuild {
                        let items = cached_completion_items(
                            ui.ctx(),
                            app.index.as_deref(),
                            kind,
                            &query,
                            12,
                        );
                        completion.active = !items.is_empty();
                        completion.dismissed = false;
                        completion.kind = Some(kind);
                        completion.query = query;
                        completion.selected = 0;
                        completion.items = items;
                    }
                }
                completion.trigger_start = start;
                completion.cursor = cursor;
                if completion.active {
                    popup_anchor = Some(anchor);
                }
            }
            None => app.tabs[idx].session.completion.reset(),
        }
    }

    if changed {
        app.mark_changed(idx);
    }
    if scroll_to.is_some() {
        if let Some(tab) = app.tabs.get_mut(idx) {
            tab.scroll_to_line = None;
        }
    }

    // 4. Render the popup. Mouse clicks pick a row; keyboard was handled above.
    if let Some(anchor) = popup_anchor {
        let p = app.palette.clone();
        let tab = &mut app.tabs[idx];
        let picked = crate::ui::completion::show(
            ui.ctx(),
            Id::new(("nexus_completion", rel.clone())),
            &p,
            &mut tab.session.completion,
            anchor,
        );
        if let Some(i) = picked {
            if let Some(item) = tab.session.completion.items.get(i).cloned() {
                let (new_text, new_cursor) = completion::apply_completion(
                    &tab.session.working_text,
                    tab.session.completion.trigger_start,
                    tab.session.completion.cursor,
                    &item.insert,
                );
                tab.session.working_text = new_text;
                tab.session.completion.pending_cursor = Some(new_cursor);
                tab.session.completion.dismiss();
                completion_applied = true;
            }
        }
    }

    if completion_applied && !changed {
        app.mark_changed(idx);
    }
}

// ------------------------------------------------------------------ reader

/// Disk date for the reader header, as `DD/MM/YYYY`. `None` when the index has
/// no wall-clock mtime, so the UI never invents a date.
fn disk_date(mtime: std::time::SystemTime) -> Option<String> {
    let secs = mtime.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    nexus_core::clock::timestamp(secs)
        .split(' ')
        .next()
        .map(str::to_string)
}

fn reader_view(
    app: &mut NexusApp,
    ui: &mut Ui,
    idx: usize,
    rel: &str,
    p: &Palette,
    scroll_to: Option<usize>,
) {
    // Shared through an `Rc`: the reader renders every frame, and reparsing the
    // whole note on each one was the most expensive work the UI did while
    // scrolling. The cache reparses only when the text changes.
    let blocks = app
        .reader_cache
        .blocks(rel, &app.tabs[idx].session.working_text);
    // Tags live in the index (frontmatter + inline #tags). Clone once so the
    // render closure can keep borrowing `app` mutably for links and tasks.
    let tags: Vec<String> = app
        .index
        .as_ref()
        .and_then(|index| index.get(rel))
        .map(|note| note.tags.clone())
        .unwrap_or_default();
    // Disk mtime comes from the same index entry. Without it there is no
    // honest date to show, so the metadata row simply omits the label.
    let updated_on: Option<String> = app
        .index
        .as_ref()
        .and_then(|index| index.get(rel))
        .and_then(|note| note.mtime)
        .and_then(disk_date);
    let mut tag_action: Option<String> = None;
    let alignments = app.reader_cache.alignments().to_vec();
    let highlight_line = {
        let state = ui
            .ctx()
            .data_mut(|d| d.get_temp::<FindState>(find_id()).unwrap_or_default());
        if state.open && !state.matches.is_empty() {
            let current = state.current.min(state.matches.len() - 1);
            Some(line_of_char_index(
                &app.tabs[idx].session.working_text,
                state.matches[current].0,
            ))
        } else {
            None
        }
    };
    let rel = rel.to_string();
    let mut scrolled = false;
    // A target line can fall in the middle of a block (e.g. a paragraph); jump
    // to the last block that starts at or before it.
    let jump_idx =
        scroll_to.and_then(|target| blocks.iter().rposition(|(line_no, _)| *line_no <= target));
    let mut block_positions: Vec<(usize, f32, f32)> = Vec::new();

    let output = ScrollArea::vertical()
        .id_salt(Id::new(("nexus_reader", rel.clone())))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(820.0));
            // Editorial margin: 88 px on a full page, shrinking on narrow
            // windows so the body never collapses into a thin column.
            let inset = PAGE_INSET.min((ui.available_width() * 0.11).max(24.0));
            ui.add_space(6.0);
            if !tags.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(inset);
                    // End the metadata row before the right margin; without
                    // this the date label can run into the context panel when
                    // the window is near 1024 px.
                    ui.set_max_width((ui.available_width() - inset).max(120.0));
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for tag in &tags {
                        if widgets::tag_chip(ui, tag, p)
                            .on_hover_text(format!("Ver tags · #{tag}"))
                            .clicked()
                        {
                            tag_action = Some(tag.clone());
                        }
                    }
                    if let Some(date) = &updated_on {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(date.clone())
                                    .font(theme::font(
                                        theme::font_size::SMALL,
                                        theme::proportional(),
                                    ))
                                    .color(p.muted),
                            );
                            ui.add_space(4.0);
                            let (clock, clock_resp) =
                                ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            icons::paint_at(
                                ui.painter(),
                                clock.center(),
                                11.0,
                                Icon::Clock,
                                p.faint,
                            );
                            clock_resp.on_hover_text("Data da última alteração no disco");
                        });
                    }
                });
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                ui.add_space(inset);
                ui.vertical(|ui| {
                    // Reserve the same margin on the right; without it a long
                    // H1 can run into the context panel at 1024 px.
                    ui.set_max_width((ui.available_width() - inset).max(200.0));
                    let mut block_idx = 0;
                    let mut want_intro = false;
                    while block_idx < blocks.len() {
                        if task_run_at(&blocks, block_idx) {
                            want_intro = false;
                            let start = block_idx;
                            let mut end = start + 1;
                            while end < blocks.len() && is_task_block(&blocks[end].1) {
                                end += 1;
                            }
                            if jump_idx.is_some_and(|jump| (start..end).contains(&jump))
                                && !scrolled
                            {
                                ui.scroll_to_cursor(Some(Align::Min));
                                scrolled = true;
                            }
                            Frame::none()
                                .fill(p.card)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    for idx in start..end {
                                        paint_reader_block(
                                            app,
                                            ui,
                                            p,
                                            &rel,
                                            &blocks,
                                            &alignments,
                                            idx,
                                            highlight_line,
                                            false,
                                            &mut block_positions,
                                        );
                                    }
                                });
                            ui.add_space(8.0);
                            block_idx = end;
                            continue;
                        }

                        let intro =
                            want_intro && matches!(blocks[block_idx].1, MdBlock::Paragraph(_));
                        if jump_idx == Some(block_idx) && !scrolled {
                            ui.scroll_to_cursor(Some(Align::Min));
                            scrolled = true;
                        }
                        paint_reader_block(
                            app,
                            ui,
                            p,
                            &rel,
                            &blocks,
                            &alignments,
                            block_idx,
                            highlight_line,
                            intro,
                            &mut block_positions,
                        );
                        match &blocks[block_idx].1 {
                            MdBlock::Heading { level: 1, .. } => want_intro = true,
                            MdBlock::Blank | MdBlock::Frontmatter(_) => {}
                            _ => want_intro = false,
                        }
                        block_idx += 1;
                    }
                });
            });
            ui.add_space(24.0);
        });

    if tag_action.is_some() {
        app.sidebar = Sidebar::Tags;
        app.right_open = true;
        app.remember_workspace();
    }

    // Record which source lines are on screen so toggling to Edit mode can
    // restore the same position. Scroll-area content coordinates start at
    // `inner_rect.min - offset`, hence the conversion below.
    let content_origin = output.inner_rect.min.y - output.state.offset.y;
    let viewport_top = output.state.offset.y;
    let viewport_bottom = viewport_top + output.inner_rect.height();
    let first_visible = block_positions
        .iter()
        .find(|(_, _, end)| *end - content_origin > viewport_top + 1.0)
        .map(|(line, _, _)| *line);
    let last_visible = block_positions
        .iter()
        .rev()
        .find(|(_, start, _)| *start - content_origin < viewport_bottom - 1.0)
        .map(|(line, _, _)| *line);
    if let Some(tab) = app.tabs.get_mut(idx) {
        tab.session
            .reader_sync
            .update_viewport(first_visible, last_visible);
        if scrolled {
            tab.scroll_to_line = None;
        }
    }
}

fn is_task_block(block: &MdBlock) -> bool {
    matches!(block, MdBlock::Bullet { task: Some(_), .. })
}

fn task_run_at(blocks: &[(usize, MdBlock)], index: usize) -> bool {
    blocks
        .get(index)
        .is_some_and(|(_, block)| is_task_block(block))
}

#[allow(clippy::too_many_arguments)]
fn paint_reader_block(
    app: &mut NexusApp,
    ui: &mut Ui,
    p: &Palette,
    rel: &str,
    blocks: &[(usize, MdBlock)],
    alignments: &[Vec<TableAlignment>],
    block_idx: usize,
    highlight_line: Option<usize>,
    intro: bool,
    block_positions: &mut Vec<(usize, f32, f32)>,
) {
    let Some((line_no, block)) = blocks.get(block_idx) else {
        return;
    };
    let y_start = ui.cursor().min.y;
    let next_line = blocks
        .get(block_idx + 1)
        .map(|(line, _)| *line)
        .unwrap_or(usize::MAX);
    let highlighted = highlight_line
        .map(|line| *line_no <= line && line < next_line)
        .unwrap_or(false);

    let mut render = |ui: &mut Ui| {
        if intro {
            ui.label(
                RichText::new("Uma visão rápida para manter o trabalho em movimento.")
                    .font(theme::font(
                        theme::font_size::SUBTITLE,
                        theme::proportional(),
                    ))
                    .color(p.muted),
            );
            ui.add_space(4.0);
        }
        render_block(app, ui, p, rel, *line_no, block_idx, block, alignments);
    };
    if highlighted {
        Frame::none()
            .fill(p.accent_soft.gamma_multiply(0.35))
            .rounding(Rounding::same(4.0))
            .show(ui, &mut render);
    } else {
        render(ui);
    }
    block_positions.push((*line_no, y_start, ui.cursor().min.y));
}

#[allow(clippy::too_many_arguments)]
fn render_block(
    app: &mut NexusApp,
    ui: &mut Ui,
    p: &Palette,
    rel: &str,
    line_no: usize,
    block_idx: usize,
    block: &MdBlock,
    alignments: &[Vec<TableAlignment>],
) {
    match block {
        MdBlock::Blank => {
            ui.add_space(7.0);
        }
        MdBlock::Heading { level, text } => {
            // Titles are serif (SourceSerif4) and scale with the reading size;
            // the body below stays sans so the hierarchy reads at a glance.
            let base = p_font(app);
            let size = match level {
                1 => (base * 2.1).clamp(36.0, 40.0),
                2 => (base * 1.5).clamp(22.0, 24.0),
                3 => (base * 1.12).max(theme::font_size::TITLE),
                4 => base.max(theme::font_size::BODY),
                5 => base,
                _ => base - 0.5,
            };
            ui.add_space(if *level == 1 {
                12.0
            } else if *level == 2 {
                8.0
            } else {
                4.0
            });
            let spans = app.reader_cache.spans(text);
            render_inline(
                app,
                ui,
                p,
                rel,
                &spans,
                TextStyle {
                    size,
                    family: theme::reading(),
                    heading: true,
                },
            );
            if *level <= 2 {
                ui.add_space(4.0);
            }
        }
        MdBlock::Paragraph(lines) => {
            let joined = markdown::join_paragraph_lines(lines);
            // Check if this paragraph is a task item
            let trimmed = joined.trim_start();
            let is_task = trimmed.starts_with("- [ ] ")
                || trimmed.starts_with("- [x] ")
                || trimmed.starts_with("- [X] ")
                || trimmed.starts_with("* [ ] ")
                || trimmed.starts_with("* [x] ")
                || trimmed.starts_with("* [X] ");

            let spans = if is_task {
                app.reader_cache.task_spans(&joined)
            } else {
                app.reader_cache.spans(&joined)
            };
            render_inline(
                app,
                ui,
                p,
                rel,
                &spans,
                TextStyle {
                    size: p_font(app),
                    family: theme::proportional(),
                    heading: false,
                },
            );
            ui.add_space(4.0);
        }
        MdBlock::Code { lang, lines } => {
            let title = if lang.is_empty() {
                None
            } else {
                Some(lang.as_str())
            };
            // Two code blocks (or the same block re-rendered) used to share the
            // ScrollArea auto-ID and the "Copiar" button scope, which paints the
            // red "Second use of ID" overlay. One stable ID per block occurrence
            // fixes both without relying on a frame counter (which would break
            // scroll position and focus).
            let block_id = Id::new(("nexus.code_block", rel, line_no, block_idx));
            let code_text = markdown::code_block_text(lines);
            let code_lang = lang.as_str();
            ui.push_id(block_id, |ui| {
                Frame::none()
                    .fill(p.code_bg)
                    .stroke(Stroke::new(1.0_f32, p.border_soft))
                    .rounding(Rounding::same(7.0))
                    .inner_margin(Margin::symmetric(12.0, 10.0))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if let Some(lang) = title {
                                ui.label(
                                    RichText::new(lang.to_uppercase())
                                        .font(theme::font(theme::font_size::MICRO, theme::mono()))
                                        .color(p.accent_text),
                                );
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::ghost_button(ui, "Copiar", p, true).clicked() {
                                    ui.output_mut(|o| o.copied_text = code_text.clone());
                                }
                            });
                        });
                        // No inner scroll area: every line grows the reading
                        // page, which is the only scroller. Long lines wrap to
                        // the block width instead of scrolling sideways.
                        let wrap_width = ui.available_width().max(80.0);
                        let galley =
                            code_galley(ui, block_id, code_lang, &code_text, wrap_width, p);
                        ui.add(egui::Label::new(galley));
                    });
            });
            ui.add_space(4.0);
        }
        MdBlock::Quote { lines, .. } => {
            Frame::none()
                .fill(p.quote_bg)
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::symmetric(16.0, 12.0))
                .show(ui, |ui| {
                    for (i, quote_line) in lines.iter().enumerate() {
                        let trimmed = quote_line.trim_start();
                        if trimmed.starts_with('—') || trimmed.starts_with('-') {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(trimmed)
                                    .font(theme::font(theme::font_size::CAPTION, theme::semibold()))
                                    .color(p.accent_text),
                            );
                        } else {
                            let text = if i == 0 && !trimmed.starts_with('“') {
                                format!("“{}", trimmed)
                            } else {
                                trimmed.to_string()
                            };
                            ui.label(
                                RichText::new(text)
                                    .font(theme::font(p_font(app) * 1.22, theme::reading()))
                                    .italics()
                                    .color(p.text),
                            );
                        }
                    }
                });
            ui.add_space(6.0);
        }
        MdBlock::Bullet { indent, text, task } => {
            ui.horizontal(|ui| {
                ui.add_space(*indent as f32 * 16.0 + 4.0);
                match task {
                    Some(done) => {
                        let row = ui.horizontal(|ui| {
                            let mut checked = *done;
                            let cb = {
                                let old = ui.visuals().interact_cursor;
                                ui.visuals_mut().interact_cursor =
                                    Some(egui::CursorIcon::PointingHand);
                                let cb = ui.add(egui::Checkbox::new(&mut checked, ""));
                                ui.visuals_mut().interact_cursor = old;
                                cb
                            };
                            if cb.changed() && checked != *done {
                                app.toggle_task_any(rel, line_no);
                            }
                            let spans = app.reader_cache.spans(text);
                            render_inline(
                                app,
                                ui,
                                p,
                                rel,
                                &spans,
                                TextStyle {
                                    size: p_font(app),
                                    family: theme::proportional(),
                                    heading: false,
                                },
                            );
                            if *done {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("concluído")
                                        .font(theme::font(
                                            theme::font_size::SMALL,
                                            theme::proportional(),
                                        ))
                                        .color(p.accent_text),
                                );
                            }
                        });
                        let _ = row;
                    }
                    None => {
                        ui.painter().circle_filled(
                            pos2(ui.cursor().min.x + 4.0, ui.cursor().center().y),
                            2.6,
                            p.accent.gamma_multiply(0.8),
                        );
                        ui.add_space(10.0);
                        let spans = app.reader_cache.spans(text);
                        render_inline(
                            app,
                            ui,
                            p,
                            rel,
                            &spans,
                            TextStyle {
                                size: p_font(app),
                                family: theme::proportional(),
                                heading: false,
                            },
                        );
                    }
                }
            });
        }
        MdBlock::Ordered {
            indent,
            marker,
            text,
        } => {
            ui.horizontal(|ui| {
                ui.add_space(*indent as f32 * 16.0 + 4.0);
                ui.label(
                    RichText::new(format!("{marker}."))
                        .font(theme::font(p_font(app), theme::proportional()))
                        .color(p.accent),
                );
                ui.add_space(2.0);
                let spans = app.reader_cache.spans(text);
                render_inline(
                    app,
                    ui,
                    p,
                    rel,
                    &spans,
                    TextStyle {
                        size: p_font(app),
                        family: theme::proportional(),
                        heading: false,
                    },
                );
            });
        }
        MdBlock::Table { header, rows } => {
            let id = Id::new(("nexus_table", line_no));
            let table_alignments = alignments.get(block_idx);
            egui::Grid::new(id)
                .striped(true)
                .spacing([16.0, 5.0])
                .show(ui, |ui| {
                    for (column, cell) in header.iter().enumerate() {
                        let spans = app.reader_cache.spans(cell);
                        render_inline_aligned(
                            app,
                            ui,
                            p,
                            rel,
                            &spans,
                            TextStyle {
                                size: p_font(app) - 0.5,
                                family: theme::proportional(),
                                heading: false,
                            },
                            table_alignment_align(table_alignments, column),
                        );
                    }
                    ui.end_row();
                    for row in rows {
                        for (column, cell) in row.iter().enumerate() {
                            let spans = app.reader_cache.spans(cell);
                            render_inline_aligned(
                                app,
                                ui,
                                p,
                                rel,
                                &spans,
                                TextStyle {
                                    size: p_font(app) - 0.5,
                                    family: theme::proportional(),
                                    heading: false,
                                },
                                table_alignment_align(table_alignments, column),
                            );
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(4.0);
        }
        MdBlock::Image { alt, target } => {
            render_image(app, ui, p, rel, alt, target);
        }
        MdBlock::Rule => {
            let width = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, Rounding::same(1.0), p.border_soft);
            ui.add_space(8.0);
        }
        MdBlock::Frontmatter(_) => {
            // Tags are shown as chips above the reader; raw YAML stays hidden.
        }
    }
}

fn p_font(app: &NexusApp) -> f32 {
    // Reading size follows the settings directly for live updates.
    app.settings.reading_size
}

struct TextStyle {
    size: f32,
    family: FontFamily,
    heading: bool,
}

fn table_alignment_align(alignments: Option<&Vec<TableAlignment>>, column: usize) -> Align {
    match alignments.and_then(|row| row.get(column)) {
        Some(TableAlignment::Center) => Align::Center,
        Some(TableAlignment::Right) => Align::Max,
        _ => Align::Min,
    }
}

fn render_inline(
    app: &mut NexusApp,
    ui: &mut Ui,
    p: &Palette,
    rel: &str,
    spans: &[markdown::InlineSpan],
    style: TextStyle,
) {
    render_inline_aligned(app, ui, p, rel, spans, style, Align::Min);
}

/// Same as `render_inline`, with main-axis alignment (used by table columns).
fn render_inline_aligned(
    app: &mut NexusApp,
    ui: &mut Ui,
    p: &Palette,
    rel: &str,
    spans: &[markdown::InlineSpan],
    style: TextStyle,
    align: Align,
) {
    let layout = Layout::left_to_right(Align::Center)
        .with_main_wrap(true)
        .with_main_align(align);
    ui.with_layout(layout, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        for span in spans {
            render_span(app, ui, p, rel, span, &style);
        }
    });
}

fn render_span(
    app: &mut NexusApp,
    ui: &mut Ui,
    p: &Palette,
    rel: &str,
    span: &markdown::InlineSpan,
    style: &TextStyle,
) {
    let size = style.size;
    let family = style.family.clone();
    let heading = style.heading;
    let InlineStyle {
        bold,
        italic,
        strike,
        code,
        highlight,
        tag,
        link,
    } = &span.style;
    let text = span.text.as_str();

    if let Some(target) = link {
        match target {
            LinkTarget::Wiki { target, .. } => {
                let label = RichText::new(text)
                    .size(size)
                    .font(theme::font(size, family.clone()))
                    .color(p.accent)
                    .underline();
                let resp = ui.link(label);
                if resp.clicked() {
                    match app.vault.as_ref().and_then(|v| v.resolve_link(target, rel)) {
                        Some(dst) => app.open_note(&dst),
                        None => {
                            app.dialog = Some(Dialog::Link {
                                target: target.clone(),
                                from: rel.to_string(),
                            });
                        }
                    }
                }
                return;
            }
            LinkTarget::Url(url) => {
                let label = RichText::new(text)
                    .size(size)
                    .font(theme::font(size, family.clone()))
                    .color(p.accent)
                    .underline();
                if ui.link(label).clicked() {
                    app.open_external(url);
                }
                return;
            }
            LinkTarget::Image(_) => {
                // Inline images render as alt text.
                ui.label(
                    RichText::new(format!("[imagem: {text}]"))
                        .size(size - 1.0)
                        .font(theme::font(size - 1.0, family.clone()))
                        .italics()
                        .color(p.faint),
                );
                return;
            }
        }
    }

    let mut rt = RichText::new(text)
        .size(size)
        .font(theme::font(size, family.clone()))
        .color(if heading { p.strong } else { p.text });
    if *bold {
        // SourceSerif4 has no bold cut: grow the serif instead of silently
        // switching a heading to the interface sans.
        let bold_family = if heading {
            family.clone()
        } else {
            theme::semibold()
        };
        rt = rt.font(theme::font(size + 0.4, bold_family));
    }
    if *italic {
        rt = rt.italics();
    }
    if *strike {
        rt = rt.strikethrough();
    }
    if *code {
        rt = rt
            .font(theme::font((size - 1.0).max(11.0), theme::mono()))
            .background_color(p.code_bg)
            .color(p.text);
    }
    if *highlight {
        rt = rt.background_color(p.accent_soft);
    }
    if *tag {
        rt = rt.color(p.accent).font(theme::font(size, theme::medium()));
    }
    ui.label(rt);
}

fn render_image(app: &mut NexusApp, ui: &mut Ui, p: &Palette, rel: &str, alt: &str, target: &str) {
    if target.contains("://") {
        ui.label(
            RichText::new(format!("🖼 {alt} — imagem externa ({target})"))
                .font(theme::font(11.5, theme::proportional()))
                .color(p.faint),
        );
        ui.add_space(4.0);
        return;
    }
    let resolved = resolve_vault_path(app, rel, target);
    let Some(path) = resolved else {
        ui.label(
            RichText::new(format!("🖼 {alt} — arquivo não encontrado"))
                .font(theme::font(11.5, theme::proportional()))
                .color(p.faint),
        );
        ui.add_space(4.0);
        return;
    };
    let key = path.display().to_string();
    let available = ui.available_width().min(640.0);
    if !app.textures.contains_key(&key) {
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let handle = ui.ctx().load_texture(
                    key.clone(),
                    egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                    Default::default(),
                );
                app.textures.insert(key.clone(), handle);
            }
        }
    }
    if let Some(handle) = app.textures.get(&key) {
        ui.add(egui::Image::new(handle).max_size(Vec2::new(available, 460.0)));
    } else {
        ui.label(
            RichText::new(format!("🖼 {alt} — não foi possível carregar a imagem"))
                .font(theme::font(11.5, theme::proportional()))
                .color(p.faint),
        );
    }
    ui.add_space(4.0);
}

/// Tries note-folder-relative and vault-root-relative resolution for attachments.
fn resolve_vault_path(app: &NexusApp, rel: &str, target: &str) -> Option<std::path::PathBuf> {
    let root = app.vault.as_ref()?.root.clone();
    resolve_in(&root, rel, target)
}

/// Resolves an attachment without ever escaping `root`.
///
/// The old version joined the target and trusted `is_file()`, so
/// `![](../../qualquer.png)` read files outside the vault. Now the path is
/// normalized lexically, checked against the root, and — because symlinks can
/// still point outward — confirmed again after canonicalization.
fn resolve_in(root: &Path, rel: &str, target: &str) -> Option<PathBuf> {
    let folder = rel.rsplit_once('/').map(|(f, _)| f).unwrap_or("");
    let clean = target.trim_start_matches(['/', '.']);
    if clean.is_empty() {
        return None;
    }
    let root_norm = lexical_normalize(root);
    let mut candidates = Vec::new();
    if !folder.is_empty() {
        candidates.push(lexical_normalize(&root.join(folder).join(clean)));
    }
    candidates.push(lexical_normalize(&root.join(clean)));

    let root_real = root.canonicalize().ok()?;
    candidates.into_iter().find_map(|candidate| {
        if !candidate.starts_with(&root_norm) {
            return None;
        }
        let real = candidate.canonicalize().ok()?;
        if !real.starts_with(&root_real) || !real.is_file() {
            return None;
        }
        Some(real)
    })
}

/// Resolves `.` and `..` without touching the filesystem.
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        char_index_of_line, char_range_of_line, correct_char_map, disk_date, find_matches,
        gutter_rows, line_of_char_index, replace_all, replace_range, resolve_in, wrap_selection,
    };
    use std::fs;
    use std::time::{Duration, SystemTime};

    fn fixture(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("nexus-img-{name}-{}", std::process::id()));
        let vault = base.join("vault");
        fs::create_dir_all(vault.join("notas")).unwrap();
        fs::write(vault.join("img.png"), b"png").unwrap();
        fs::write(base.join("segredo.png"), b"fora").unwrap();
        (base, vault)
    }

    #[test]
    fn resolves_attachments_inside_the_vault() {
        let (base, vault) = fixture("dentro");
        assert!(resolve_in(&vault, "notas/a.md", "img.png").is_some());
        // Climbing to a parent folder *within* the vault stays valid.
        assert!(resolve_in(&vault, "notas/a.md", "../img.png").is_some());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn refuses_attachments_outside_the_vault() {
        let (base, vault) = fixture("fora");
        assert!(resolve_in(&vault, "notas/a.md", "../../segredo.png").is_none());
        assert!(resolve_in(&vault, "notas/a.md", "../segredo.png").is_none());
        assert!(resolve_in(
            &vault,
            "notas/a.md",
            &base.join("segredo.png").to_string_lossy()
        )
        .is_none());
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_pointing_outside_the_vault() {
        let (base, vault) = fixture("symlink");
        std::os::unix::fs::symlink(base.join("segredo.png"), vault.join("atalho.png")).unwrap();
        assert!(resolve_in(&vault, "a.md", "atalho.png").is_none());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn maps_lines_to_char_indices() {
        let text = "a\nbc\n\nfim";
        assert_eq!(char_index_of_line(text, 0), Some(0));
        assert_eq!(char_index_of_line(text, 1), Some(2));
        assert_eq!(char_index_of_line(text, 2), Some(5));
        assert_eq!(char_index_of_line(text, 3), Some(6));
        assert_eq!(char_index_of_line(text, 9), None);
    }

    #[test]
    fn line_indices_are_chars_not_bytes() {
        let text = "áé\ní";
        assert_eq!(char_index_of_line(text, 1), Some(3));
    }

    #[test]
    fn char_ranges_count_characters_with_accents() {
        let text = "áé\ní\nx";
        // Ranges include the newline, matching EditorReaderSync's convention.
        assert_eq!(char_range_of_line(text, 0), Some(0..3));
        assert_eq!(char_range_of_line(text, 1), Some(3..5));
        assert_eq!(char_range_of_line(text, 2), Some(5..6));
        assert_eq!(char_range_of_line(text, 3), None);
        // A byte-based helper would report 6 for line 1.
        assert_ne!(char_range_of_line(text, 1).unwrap().start, 6);
    }

    #[test]
    fn sync_map_uses_character_offsets() {
        let text = "áé\ní\nx";
        let map = correct_char_map(text);
        assert_eq!(map.len(), 3);
        assert_eq!(map[0].char_range, 0..3);
        assert_eq!(map[1].char_range, 3..5);
        assert_eq!(map[2].char_range, 5..6);
        assert_eq!(map[1].line_no, 1);
        assert_eq!(line_of_char_index(text, 3), 1);
        assert_eq!(line_of_char_index(text, 5), 2);
    }

    #[test]
    fn find_matches_reports_character_ranges() {
        let text = "Ávila café\nmaçã café";
        assert_eq!(find_matches(text, "café", false), vec![(6, 10), (16, 20)]);
        assert_eq!(find_matches(text, "Ávila", true), vec![(0, 5)]);
        assert!(find_matches(text, "ÁVILA", true).is_empty());
        assert_eq!(find_matches(text, "ÁVILA", false), vec![(0, 5)]);
        assert_eq!(line_of_char_index(text, 16), 1);
    }

    #[test]
    fn wrap_selection_with_empty_cursor_selects_the_inserted_slot() {
        let (text, range) = wrap_selection("Olá mundo", 4..4, "**", "**");
        assert_eq!(text, "Olá ****mundo");
        assert_eq!(range, 6..6);
        assert_eq!(&text[6..6], "");
    }

    #[test]
    fn wrap_selection_preserves_a_multiline_selection() {
        let (text, range) = wrap_selection("linha um\nlinha dois\n", 0..19, "**", "**");
        assert_eq!(text, "**linha um\nlinha dois**\n");
        assert_eq!(range, 2..21);
        assert_eq!(&text[2..21], "linha um\nlinha dois");
    }

    #[test]
    fn wrap_selection_counts_accented_characters_not_bytes() {
        // "Ávila é aquí" has twelve characters but fourteen bytes.
        let (text, range) = wrap_selection("Ávila é aquí", 8..11, "[", "]()");
        assert_eq!(text, "Ávila é [aqu]()í");
        assert_eq!(range, 9..12);
        assert_eq!(
            text.chars()
                .skip(range.start)
                .take(range.end - range.start)
                .collect::<String>(),
            "aqu"
        );
    }

    #[test]
    fn gutter_rows_skip_wrapped_continuations_and_number_trailing_empty_row() {
        // (row min y, row height, ends_with_newline). Line 2 occupies two
        // visual rows: only the first one carries the number.
        let rows = [
            (0.0, 18.0, true),   // source line 1
            (18.0, 18.0, false), // first visual row of source line 2
            (36.0, 18.0, true),  // wrapped continuation of line 2
            (54.0, 18.0, false), // trailing empty row after the final newline
        ];
        assert_eq!(
            gutter_rows(&rows, 100.0),
            vec![(1, 100.0, 18.0), (2, 118.0, 18.0), (3, 154.0, 18.0)]
        );
    }

    #[test]
    fn disk_date_formats_dd_mm_yyyy() {
        let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let date = disk_date(mtime).expect("mtime válido deve renderizar data");
        let parts: Vec<&str> = date.split('/').collect();
        assert_eq!(parts.len(), 3, "data deve ter dia/mês/ano");
        assert_eq!(parts[0].len(), 2);
        assert_eq!(parts[1].len(), 2);
        assert_eq!(parts[2].len(), 4);
        assert!(parts
            .iter()
            .all(|part| part.chars().all(|c| c.is_ascii_digit())));
    }

    #[test]
    fn disk_date_omits_pre_epoch_mtime() {
        let mtime = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
        assert_eq!(disk_date(mtime), None, "sem data honesta, sem rótulo");
    }

    #[test]
    fn replace_range_substitutes_correct_range() {
        let text = "hello world";
        assert_eq!(replace_range(text, 0..5, "hi"), "hi world");
        assert_eq!(replace_range(text, 6..11, "there"), "hello there");
    }

    #[test]
    fn replace_range_handles_empty_replacement() {
        let text = "hello world";
        assert_eq!(replace_range(text, 0..5, ""), " world");
        assert_eq!(replace_range(text, 6..11, ""), "hello ");
    }

    #[test]
    fn replace_range_handles_accented_characters() {
        let text = "áé íó";
        assert_eq!(replace_range(text, 0..3, "xy"), "xyíó");
    }

    #[test]
    fn replace_all_replaces_multiple_matches() {
        let text = "cat bat cat";
        let matches = vec![(0, 3), (4, 7), (8, 11)];
        assert_eq!(replace_all(text, &matches, "dog"), "dog dog dog");
    }

    #[test]
    fn replace_all_preserves_order_with_reversal() {
        // Process in reverse order to maintain correct indices
        let text = "a b c d";
        // Replace "a" (0..1), "b" (2..3), "c" (4..5), "d" (6..7)
        let matches = vec![(0, 1), (2, 3), (4, 5), (6, 7)];
        assert_eq!(replace_all(text, &matches, "X"), "X X X X");
    }

    #[test]
    fn replace_all_handles_empty_matches() {
        let text = "hello world";
        assert_eq!(replace_all(text, &[], "replacement"), "hello world");
    }

    #[test]
    fn replace_all_handles_empty_replacement() {
        let text = "hello world";
        let matches = vec![(0, 5)];
        assert_eq!(replace_all(text, &matches, ""), " world");
    }

    #[test]
    fn replace_all_handles_accented_characters() {
        let text = "café café";
        // Matches for "café" at positions 0..4 and 5..9
        let matches = vec![(0, 4), (5, 9)];
        assert_eq!(replace_all(text, &matches, "xí"), "xí xí");
    }
}
