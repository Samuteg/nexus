use crate::app::{Command, Dialog, NexusApp, ViewMode};
use crate::application::editor::{completion, session::ConflictContext};
use crate::application::use_cases::{ConflictResolver, ResolutionChoice};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui::widgets;
use egui::{
    pos2, Align, Align2, Color32, FontFamily, Frame, Id, Layout, Margin, RichText, Rounding,
    ScrollArea, Sense, Stroke, Ui, Vec2,
};
use nexus_core::markdown::{self, InlineStyle, LinkTarget, MdBlock};
use std::path::{Component, Path, PathBuf};

pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();

    if app.tabs.is_empty() {
        let clicked = widgets::empty_state(
            ui,
            Icon::File,
            "Nenhuma nota aberta",
            "Abra uma nota pela barra lateral, pela busca ou pela paleta de comandos.",
            Some("Nova nota"),
            &p,
        )
        .map(|r| r.clicked())
        .unwrap_or(false);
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

    let mut bar = EditorBar {
        app,
        p: &p,
        title: &title,
        mode,
        dirty,
    };
    bar.render(ui);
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
    match mode {
        ViewMode::Edit => editor_view(app, ui, idx),
        ViewMode::Read => reader_view(app, ui, idx, &rel, &p, scroll_to),
    }
}

// ------------------------------------------------------------------ tabs

fn tab_strip(app: &mut NexusApp, ui: &mut Ui, p: &Palette) {
    ScrollArea::horizontal()
        .id_salt(Id::new("nexus_tab_strip"))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for i in 0..app.tabs.len() {
                    let (title, dirty, active) = {
                        let t = &app.tabs[i];
                        (t.title(), t.dirty(), Some(i) == app.active)
                    };
                    let font = theme::font(12.0, theme::medium());
                    let galley =
                        ui.painter()
                            .layout_no_wrap(title.clone(), font.clone(), Color32::WHITE);
                    let width = (galley.size().x + 50.0).clamp(110.0, 220.0);
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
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
                    ui.painter().text(
                        pos2(rect.left() + 10.0, rect.center().y),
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
                }
                if widgets::icon_button(ui, Icon::Plus, 14.0, p.muted, "Nova nota  Ctrl+N")
                    .clicked()
                {
                    app.run_command(Command::NewNote);
                }
            });
        });
}

// ------------------------------------------------------------------ top bar

/// Bundled context for the editor header so the render helper stays under
/// clippy's `too_many_arguments` limit.
struct EditorBar<'a> {
    app: &'a mut NexusApp,
    p: &'a Palette,
    title: &'a str,
    mode: ViewMode,
    dirty: bool,
}

impl<'a> EditorBar<'a> {
    fn render(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let can_back = self.app.history_pos > 0;
            let can_forward = self.app.history_pos + 1 < self.app.history.len();
            if widgets::icon_button(
                ui,
                Icon::ArrowLeft,
                15.0,
                if can_back { self.p.muted } else { self.p.faint },
                "Voltar  Alt+←",
            )
            .clicked()
            {
                self.app.go_back();
            }
            if widgets::icon_button(
                ui,
                Icon::ArrowRight,
                15.0,
                if can_forward {
                    self.p.muted
                } else {
                    self.p.faint
                },
                "Avançar  Alt+→",
            )
            .clicked()
            {
                self.app.go_forward();
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(self.title)
                    .font(theme::font(14.0, theme::semibold()))
                    .color(self.p.strong),
            );
            if self.dirty {
                ui.label(
                    RichText::new("●")
                        .font(theme::font(9.0, theme::proportional()))
                        .color(self.p.warning),
                )
                .on_hover_text(
                    "Alterações não salvas — o salvamento automático entra em instantes.",
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (icon, tip) = if self.mode == ViewMode::Edit {
                    (Icon::Book, "Modo leitura  Ctrl+E")
                } else {
                    (Icon::Pencil, "Modo edição  Ctrl+E")
                };
                if widgets::icon_button(ui, icon, 15.0, self.p.muted, tip).clicked() {
                    self.app.run_command(Command::ToggleMode);
                }
                let save_color = if self.dirty {
                    self.p.accent
                } else {
                    self.p.faint
                };
                if widgets::icon_button(ui, Icon::Save, 15.0, save_color, "Salvar agora  Ctrl+S")
                    .clicked()
                {
                    self.app.run_command(Command::Save);
                }
            });
        });
    }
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

fn editor_view(app: &mut NexusApp, ui: &mut Ui, idx: usize) {
    let Some(rel) = app.tabs.get(idx).map(|t| t.rel.clone()) else {
        return;
    };
    let scroll_to = app.tabs.get(idx).and_then(|t| t.scroll_to_line);

    // 1. Keyboard navigation for an open completion popup. This runs *before*
    //    the TextEdit so consumed keys never insert a newline or move the caret.
    let mut completion_applied = false;
    let mut pending_cursor: Option<usize>;
    {
        let tab = &mut app.tabs[idx];
        let mut completion = tab.session.completion.clone();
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
        tab.session.completion = completion;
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
                let editor_id = Id::new(("nexus_editor", tab.rel.clone()));
                let mut resp = egui::TextEdit::multiline(&mut tab.session.working_text)
                    .code_editor()
                    .desired_rows(26)
                    .desired_width(ui.available_width())
                    .id(editor_id)
                    .show(ui);

                // Apply a caret set by a completion (or by scroll_to_line).
                let override_cursor = pending_cursor.or_else(|| {
                    scroll_to.and_then(|line| char_index_of_line(&tab.session.working_text, line))
                });
                let need_store = override_cursor.is_some();
                if let Some(ccursor_index) = override_cursor {
                    let ccursor = egui::text::CCursor::new(ccursor_index);
                    resp.state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(ccursor)));
                }

                // Capture the caret for completion detection.
                if let Some(range) = resp.state.cursor.char_range() {
                    let cursor = range.primary.index;
                    let anchor = resp
                        .galley
                        .pos_from_ccursor(egui::text::CCursor::new(cursor))
                        .translate(resp.galley_pos.to_vec2())
                        .left_top();
                    caret = Some((cursor, anchor, resp.response.id));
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
            };
            if let Some(rect) = target {
                ui.scroll_to_rect(rect, Some(Align::Min));
            }
            changed = resp_changed;
        });

    // 3. Detect a trigger and refresh suggestions.
    let mut popup_anchor = None;
    if let Some((cursor, anchor, _editor_id)) = caret {
        let text = app.tabs[idx].session.working_text.clone();
        let mut completion = app.tabs[idx].session.completion.clone();
        match completion::detect_trigger(&text, cursor) {
            Some((kind, start, query)) => {
                let suppressed = completion.dismissed
                    && completion.query == query
                    && completion.kind == Some(kind);
                if !suppressed {
                    let rebuild = completion.query != query
                        || completion.kind != Some(kind)
                        || !completion.active;
                    if rebuild {
                        let items = completion::build_items(app.index.as_ref(), kind, &query, 12);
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
            None => completion.reset(),
        }
        app.tabs[idx].session.completion = completion;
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
        let mut completion = tab.session.completion.clone();
        let picked = crate::ui::completion::show(
            ui.ctx(),
            Id::new(("nexus_completion", rel.clone())),
            &p,
            &mut completion,
            anchor,
        );
        if let Some(i) = picked {
            if let Some(item) = completion.items.get(i).cloned() {
                let (new_text, new_cursor) = completion::apply_completion(
                    &tab.session.working_text,
                    completion.trigger_start,
                    completion.cursor,
                    &item.insert,
                );
                tab.session.working_text = new_text;
                completion.pending_cursor = Some(new_cursor);
                completion.dismiss();
                completion_applied = true;
            }
        }
        tab.session.completion = completion;
    }

    if completion_applied && !changed {
        app.mark_changed(idx);
    }
}

// ------------------------------------------------------------------ reader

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
    let rel = rel.to_string();
    let mut scrolled = false;

    ScrollArea::vertical()
        .id_salt(Id::new(("nexus_reader", rel.clone())))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(820.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    for (line_no, block) in blocks.iter() {
                        let jumps_here = scroll_to == Some(*line_no) && !scrolled;
                        if jumps_here {
                            ui.scroll_to_cursor(Some(Align::Min));
                            scrolled = true;
                        }
                        render_block(app, ui, p, &rel, *line_no, block);
                    }
                });
            });
            ui.add_space(24.0);
        });

    if scrolled {
        if let Some(tab) = app.tabs.get_mut(idx) {
            tab.scroll_to_line = None;
        }
    }
}

fn render_block(
    app: &mut NexusApp,
    ui: &mut Ui,
    p: &Palette,
    rel: &str,
    line_no: usize,
    block: &MdBlock,
) {
    match block {
        MdBlock::Blank => {
            ui.add_space(7.0);
        }
        MdBlock::Heading { level, text } => {
            let size = match level {
                1 => 26.0,
                2 => 21.0,
                3 => 17.5,
                4 => 15.5,
                5 => 14.0,
                _ => 13.5,
            };
            ui.add_space(if *level <= 2 { 8.0 } else { 4.0 });
            let spans = markdown::parse_inline(text);
            render_inline(
                app,
                ui,
                p,
                rel,
                &spans,
                TextStyle {
                    size,
                    family: theme::proportional(),
                    heading: true,
                },
            );
            if *level <= 2 {
                ui.add_space(2.0);
            }
        }
        MdBlock::Paragraph(lines) => {
            let joined = lines.join(" ");
            // Check if this paragraph is a task item
            let trimmed = joined.trim_start();
            let is_task = trimmed.starts_with("- [ ] ")
                || trimmed.starts_with("- [x] ")
                || trimmed.starts_with("- [X] ")
                || trimmed.starts_with("* [ ] ")
                || trimmed.starts_with("* [x] ")
                || trimmed.starts_with("* [X] ");

            let spans = if is_task {
                markdown::parse_task_inline(&joined)
            } else {
                markdown::parse_inline(&joined)
            };
            render_inline(
                app,
                ui,
                p,
                rel,
                &spans,
                TextStyle {
                    size: p_font(app),
                    family: theme::reading(),
                    heading: false,
                },
            );
            ui.add_space(3.0);
        }
        MdBlock::Code { lang, lines } => {
            let title = if lang.is_empty() {
                None
            } else {
                Some(lang.as_str())
            };
            Frame::none()
                .fill(p.code_bg)
                .stroke(Stroke::new(1.0_f32, p.border_soft))
                .rounding(Rounding::same(7.0))
                .inner_margin(Margin::symmetric(12.0, 10.0))
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    if let Some(lang) = title {
                        ui.label(
                            RichText::new(lang)
                                .font(theme::font(10.0, theme::mono()))
                                .color(p.faint),
                        );
                    }
                    ScrollArea::vertical()
                        .max_height(320.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for code_line in lines {
                                ui.label(
                                    RichText::new(code_line.as_str())
                                        .font(theme::font(12.0, theme::mono()))
                                        .color(p.text),
                                );
                            }
                        });
                });
            ui.add_space(4.0);
        }
        MdBlock::Quote { lines, .. } => {
            for quote_line in lines {
                let spans = markdown::parse_inline(quote_line);
                ui.horizontal(|ui| {
                    let height = 18.0;
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(3.0, height), Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        Rounding::same(2.0),
                        p.accent.gamma_multiply(0.7),
                    );
                    ui.add_space(6.0);
                    render_inline(
                        app,
                        ui,
                        p,
                        rel,
                        &spans,
                        TextStyle {
                            size: p_font(app) - 0.5,
                            family: theme::reading(),
                            heading: false,
                        },
                    );
                });
            }
            ui.add_space(3.0);
        }
        MdBlock::Bullet { indent, text, task } => {
            ui.horizontal(|ui| {
                ui.add_space(*indent as f32 * 14.0 + 4.0);
                match task {
                    Some(done) => {
                        let mut checked = *done;
                        let cb = {
                            let old = ui.visuals().interact_cursor;
                            ui.visuals_mut().interact_cursor = Some(egui::CursorIcon::PointingHand);
                            let cb = ui.add(egui::Checkbox::new(&mut checked, ""));
                            ui.visuals_mut().interact_cursor = old;
                            cb
                        };
                        if cb.changed() && checked != *done {
                            app.toggle_task_any(rel, line_no);
                        }
                        let spans = markdown::parse_inline(text);
                        render_inline(
                            app,
                            ui,
                            p,
                            rel,
                            &spans,
                            TextStyle {
                                size: p_font(app),
                                family: theme::reading(),
                                heading: false,
                            },
                        );
                    }
                    None => {
                        ui.painter().circle_filled(
                            pos2(ui.cursor().min.x + 4.0, ui.cursor().center().y),
                            2.6,
                            p.accent.gamma_multiply(0.8),
                        );
                        ui.add_space(10.0);
                        let spans = markdown::parse_inline(text);
                        render_inline(
                            app,
                            ui,
                            p,
                            rel,
                            &spans,
                            TextStyle {
                                size: p_font(app),
                                family: theme::reading(),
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
                ui.add_space(*indent as f32 * 14.0 + 4.0);
                ui.label(
                    RichText::new(format!("{marker}."))
                        .font(theme::font(p_font(app), theme::reading()))
                        .color(p.accent),
                );
                ui.add_space(2.0);
                let spans = markdown::parse_inline(text);
                render_inline(
                    app,
                    ui,
                    p,
                    rel,
                    &spans,
                    TextStyle {
                        size: p_font(app),
                        family: theme::reading(),
                        heading: false,
                    },
                );
            });
        }
        MdBlock::Table { header, rows } => {
            let id = Id::new(("nexus_table", line_no));
            egui::Grid::new(id)
                .striped(true)
                .spacing([16.0, 5.0])
                .show(ui, |ui| {
                    for cell in header {
                        let spans = markdown::parse_inline(cell);
                        render_inline(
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
                        );
                    }
                    ui.end_row();
                    for row in rows {
                        for cell in row {
                            let spans = markdown::parse_inline(cell);
                            render_inline(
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
                .rect_filled(rect, Rounding::same(1.0), p.border);
            ui.add_space(4.0);
        }
        MdBlock::Frontmatter(props) => {
            Frame::none()
                .fill(p.quote_bg)
                .stroke(Stroke::new(1.0_f32, p.border_soft))
                .rounding(Rounding::same(7.0))
                .inner_margin(Margin::same(10.0))
                .show(ui, |ui| {
                    egui::Grid::new(Id::new("nexus_frontmatter"))
                        .spacing([14.0, 3.0])
                        .show(ui, |ui| {
                            for (key, value) in props {
                                ui.label(
                                    RichText::new(format!("{key}:"))
                                        .font(theme::font(11.0, theme::mono()))
                                        .color(p.faint),
                                );
                                ui.label(
                                    RichText::new(value.as_str())
                                        .font(theme::font(11.5, theme::proportional()))
                                        .color(p.muted),
                                );
                                ui.end_row();
                            }
                        });
                });
            ui.add_space(4.0);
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

fn render_inline(
    app: &mut NexusApp,
    ui: &mut Ui,
    p: &Palette,
    rel: &str,
    spans: &[markdown::InlineSpan],
    style: TextStyle,
) {
    ui.horizontal_wrapped(|ui| {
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
                let label = RichText::new(text).size(size).color(p.accent).underline();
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
                let label = RichText::new(text).size(size).color(p.accent).underline();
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
                        .italics()
                        .color(p.faint),
                );
                return;
            }
        }
    }

    let mut rt = RichText::new(text)
        .size(size)
        .font(theme::font(
            size,
            if heading { theme::semibold() } else { family },
        ))
        .color(if heading { p.strong } else { p.text });
    if *bold {
        rt = rt.font(theme::font(size + 0.4, theme::semibold()));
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
    use super::{char_index_of_line, resolve_in};
    use std::fs;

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
}
