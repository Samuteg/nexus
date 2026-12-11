use crate::app::{Command, Dialog, NexusApp};
use crate::icons::{self, Icon};
use crate::theme::{self, font_size};
use crate::ui::widgets;
use egui::{Align, Frame, Id, Layout, Margin, RichText, Rounding, Stroke, Ui};
use nexus_core::markdown;

enum Action {
    Open(String),
    ToggleGraph,
    CreateLink {
        target: String,
        from: String,
    },
    EditProperty {
        rel: String,
        key: String,
        value: String,
    },
    RemoveProperty {
        rel: String,
        key: String,
    },
}

/// Edit state for the properties section, kept in egui memory so it survives
/// tab switches without adding fields to `NexusApp`.
#[derive(Clone, Default)]
struct PropsState {
    /// Key of the property currently being edited, if any.
    editing: Option<String>,
    /// Draft value for the property being edited.
    draft: String,
    new_key: String,
    new_value: String,
    error: Option<String>,
}

/// Right panel: note properties, backlinks, outgoing links (with "create" for
/// unresolved ones) and tag-related notes.
pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    let mut action: Option<Action> = None;
    {
        // Shared borrow for the whole rendering pass: no palette or connection
        // clone per frame. Clicks are queued and applied after the borrow ends.
        let view: &NexusApp = app;
        let p = &view.palette;
        ui.set_min_width(ui.available_width().min(285.0));

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("Conexões")
                            .font(theme::font(theme::font_size::SUBTITLE, theme::semibold()))
                            .color(p.strong),
                    );
                    let badge = view
                        .connections
                        .as_ref()
                        .filter(|c| {
                            c.rel == view.active_tab().map(|t| t.rel.as_str()).unwrap_or("")
                        })
                        .map(|c| c.backlinks.len() + c.outgoing.len())
                        .unwrap_or(0);
                    let (rect, _) =
                        ui.allocate_exact_size(egui::Vec2::new(20.0, 16.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rect, Rounding::same(8.0), p.accent_soft);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        badge.to_string(),
                        theme::font(theme::font_size::SMALL, theme::semibold()),
                        p.accent_text,
                    );
                });
                ui.add_space(10.0);

                let Some(tab_idx) = view.active else {
                    widgets::empty_state(
                        ui,
                        Icon::Network,
                        "Nenhuma nota aberta",
                        "Abra uma nota para ver backlinks, links de saída e notas relacionadas.",
                        None,
                        p,
                    );
                    return;
                };
                let Some(tab_rel) = view.tabs.get(tab_idx).map(|t| t.rel.as_str()) else {
                    return;
                };

                ui.add_space(8.0);

                // ------------------------------------------------------------
                // Propriedades do frontmatter, lidas e editadas direto no
                // texto vivo da nota (mesmo com edições não salvas).
                let props_id = Id::new(("nexus_right_props", tab_rel));
                let mut props_state = ui
                    .ctx()
                    .data_mut(|d| d.get_temp::<PropsState>(props_id).unwrap_or_default());
                let (props, _) =
                    markdown::parse_frontmatter(&view.tabs[tab_idx].session.working_text);

                widgets::section_label(ui, "Propriedades", p);
                ui.add_space(4.0);

                if props.is_empty() && props_state.editing.is_none() {
                    ui.label(
                        RichText::new("Nenhuma propriedade ainda")
                            .font(theme::font(font_size::CAPTION, theme::proportional()))
                            .color(p.faint),
                    );
                    ui.add_space(4.0);
                }
                for (key, value) in &props {
                    let editing = props_state.editing.as_deref() == Some(key.as_str());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if editing {
                            let field_id = Id::new(("nexus_right_prop_value", tab_rel, key));
                            let field = ui.add(
                                egui::TextEdit::singleline(&mut props_state.draft)
                                    .id(field_id)
                                    .desired_width(ui.available_width() - 96.0)
                                    .hint_text("valor"),
                            );
                            // O editor comita ao perder o foco ou no Enter;
                            // Esc cancela e vence qualquer commit do mesmo
                            // frame (perder o foco também é perdido no Esc).
                            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let mut commit =
                                (field.lost_focus() || (field.has_focus() && enter)) && !esc;
                            let mut cancel = esc;
                            if widgets::icon_button(
                                ui,
                                Icon::Check,
                                11.0,
                                p.accent,
                                "Salvar  Enter",
                            )
                            .clicked()
                            {
                                commit = true;
                            }
                            if widgets::icon_button(ui, Icon::Close, 11.0, p.muted, "Cancelar  Esc")
                                .clicked()
                            {
                                cancel = true;
                                commit = false;
                            }
                            if cancel {
                                props_state.editing = None;
                                props_state.draft.clear();
                                props_state.error = None;
                            } else if commit {
                                let value = props_state.draft.trim().to_string();
                                if markdown::is_valid_value(&value) {
                                    action = Some(Action::EditProperty {
                                        rel: tab_rel.to_string(),
                                        key: key.clone(),
                                        value,
                                    });
                                    props_state.editing = None;
                                    props_state.draft.clear();
                                    props_state.error = None;
                                } else {
                                    props_state.error = Some(
                                        "Valor inválido: não pode conter quebras de linha".into(),
                                    );
                                }
                            }
                        } else {
                            ui.label(
                                RichText::new(key.as_str())
                                    .font(theme::font(font_size::BUTTON, theme::semibold()))
                                    .color(p.strong),
                            );
                            ui.label(
                                RichText::new(value.as_str())
                                    .font(theme::font(font_size::BUTTON, theme::proportional()))
                                    .color(p.muted),
                            );
                            if widgets::icon_button(ui, Icon::Pencil, 11.0, p.muted, "Editar")
                                .clicked()
                            {
                                props_state.editing = Some(key.clone());
                                props_state.draft = value.clone();
                                props_state.error = None;
                                ui.memory_mut(|m| {
                                    m.request_focus(Id::new((
                                        "nexus_right_prop_value",
                                        tab_rel,
                                        key,
                                    )))
                                });
                            }
                            if widgets::icon_button(
                                ui,
                                Icon::Trash,
                                11.0,
                                p.muted,
                                "Remover propriedade",
                            )
                            .clicked()
                            {
                                action = Some(Action::RemoveProperty {
                                    rel: tab_rel.to_string(),
                                    key: key.clone(),
                                });
                                props_state.editing = None;
                                props_state.draft.clear();
                                props_state.error = None;
                            }
                        }
                    });
                    ui.add_space(2.0);
                }

                // Nova propriedade: chave + valor + botão de adição.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let key_id = Id::new(("nexus_right_prop_new_key", tab_rel));
                    ui.add(
                        egui::TextEdit::singleline(&mut props_state.new_key)
                            .id(key_id)
                            .desired_width(90.0)
                            .hint_text("nova chave"),
                    );
                    let value_id = Id::new(("nexus_right_prop_new_value", tab_rel));
                    let value_field = ui.add(
                        egui::TextEdit::singleline(&mut props_state.new_value)
                            .id(value_id)
                            .desired_width((ui.available_width() - 40.0).max(60.0))
                            .hint_text("valor"),
                    );
                    let mut add = widgets::icon_button(
                        ui,
                        Icon::Plus,
                        11.0,
                        p.accent,
                        "Adicionar propriedade",
                    )
                    .clicked();
                    if value_field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        add = true;
                    }
                    if add {
                        let key = props_state.new_key.trim().to_string();
                        let value = props_state.new_value.trim().to_string();
                        if !markdown::is_valid_key(&key) {
                            props_state.error =
                                Some("Chave inválida: não pode ser vazia nem conter “:”".into());
                        } else if !markdown::is_valid_value(&value) {
                            props_state.error =
                                Some("Valor inválido: não pode conter quebras de linha".into());
                        } else if props
                            .iter()
                            .any(|(k, _)| k.to_lowercase() == key.to_lowercase())
                        {
                            props_state.error =
                                Some("Já existe uma propriedade com essa chave".into());
                        } else {
                            action = Some(Action::EditProperty {
                                rel: tab_rel.to_string(),
                                key,
                                value,
                            });
                            props_state.new_key.clear();
                            props_state.new_value.clear();
                            props_state.error = None;
                        }
                    }
                });
                if let Some(err) = props_state.error.clone() {
                    ui.label(
                        RichText::new(err)
                            .font(theme::font(font_size::CAPTION, theme::proportional()))
                            .color(p.danger),
                    );
                }
                ui.ctx().data_mut(|d| d.insert_temp(props_id, props_state));
                ui.add_space(10.0);
                widgets::divider(ui, p);
                ui.add_space(8.0);

                // ------------------------------------------------------------
                // Properties from the index (frontmatter + counters), borrowed.
                let props = view
                    .index
                    .as_ref()
                    .and_then(|index| index.get(tab_rel))
                    .map(|note| (&note.tags, note.words, note.chars));
                if let Some((tags, words, chars)) = props {
                    let mut shown = false;
                    if !tags.is_empty() {
                        widgets::section_label(ui, "Tags", p);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for tag in tags {
                                widgets::tag_chip(ui, tag, p);
                            }
                        });
                        ui.add_space(10.0);
                        shown = true;
                    }
                    if words > 0 {
                        ui.label(
                            RichText::new(format!("{words} palavras · {chars} caracteres"))
                                .font(theme::font(font_size::CAPTION, theme::proportional()))
                                .color(p.faint),
                        );
                        ui.add_space(10.0);
                        shown = true;
                    }
                    if shown {
                        widgets::divider(ui, p);
                        ui.add_space(8.0);
                    }
                }

                // ------------------------------------------------------------
                // Connections. While the background computation is stale, say
                // so with a real indeterminate indicator (no fake 50% bar).
                let Some(conn) = view.connections.as_ref().filter(|c| c.rel == tab_rel) else {
                    widgets::loading_state(
                        ui,
                        "Calculando conexões…",
                        "As conexões aparecem em instantes.",
                        p,
                    );
                    return;
                };

                let mut any = false;

                if !conn.backlinks.is_empty() {
                    widgets::section_label(
                        ui,
                        &format!("BACKLINKS  ({} notas)", conn.backlinks.len()),
                        p,
                    );
                    ui.add_space(4.0);
                    let nav = widgets::ListNav::new("nexus.right.backlinks");
                    let (selected, activate) = nav.handle(ui, conn.backlinks.len());
                    let focused = nav.focused(ui);
                    for (i, backlink) in conn.backlinks.iter().enumerate() {
                        let is_focused = focused && i == selected;
                        let card = Frame::none()
                            .fill(p.card)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .rounding(Rounding::same(theme::radius::LG + 2.0))
                            .inner_margin(Margin::symmetric(12.0, 8.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.painter().circle_filled(
                                        ui.cursor().min + egui::Vec2::new(3.0, 8.0),
                                        3.0,
                                        p.accent,
                                    );
                                    ui.add_space(8.0);
                                    let btn =
                                        widgets::ghost_button(ui, &backlink.title, p, is_focused);
                                    if is_focused {
                                        widgets::focus_ring(ui, btn.rect, p);
                                    }
                                    if btn.clicked() {
                                        nav.select(ui, i);
                                        action = Some(Action::Open(backlink.rel.clone()));
                                    }
                                });
                                let dir = backlink
                                    .rel
                                    .rsplit_once('/')
                                    .map(|(d, _)| d.replace('/', " / "))
                                    .unwrap_or_default();
                                if !dir.is_empty() {
                                    ui.label(
                                        RichText::new(dir)
                                            .font(theme::font(
                                                font_size::SMALL,
                                                theme::proportional(),
                                            ))
                                            .color(p.muted),
                                    );
                                }
                                if !backlink.context.is_empty() {
                                    let quote = backlink.context.trim().trim_matches('"');
                                    ui.label(
                                        RichText::new(format!("“{quote}”"))
                                            .font(theme::font(
                                                font_size::SMALL,
                                                theme::proportional(),
                                            ))
                                            .color(p.muted),
                                    );
                                }
                            });
                        if is_focused {
                            ui.scroll_to_rect(card.response.rect, None);
                        }
                        ui.add_space(6.0);
                    }
                    if activate {
                        if let Some(backlink) = conn.backlinks.get(selected) {
                            action = Some(Action::Open(backlink.rel.clone()));
                        }
                    }
                    if !conn.outgoing.is_empty() || !conn.related.is_empty() {
                        ui.add_space(8.0);
                        widgets::divider(ui, p);
                        ui.add_space(10.0);
                    } else {
                        ui.add_space(10.0);
                    }
                    any = true;
                }

                if !conn.outgoing.is_empty() {
                    widgets::section_label(
                        ui,
                        &format!("LINKS DE SAÍDA  ({})", conn.outgoing.len()),
                        p,
                    );
                    ui.add_space(4.0);
                    let nav = widgets::ListNav::new("nexus.right.outgoing");
                    let (selected, activate) = nav.handle(ui, conn.outgoing.len());
                    let focused = nav.focused(ui);
                    for (i, (target, resolved)) in conn.outgoing.iter().enumerate() {
                        let label = widgets::note_title(target);
                        let is_focused = focused && i == selected;
                        match resolved {
                            Some(dst) => {
                                ui.horizontal(|ui| {
                                    icons::paint_at(
                                        ui.painter(),
                                        ui.cursor().min + egui::Vec2::new(7.0, 9.0),
                                        11.0,
                                        Icon::ArrowRight,
                                        p.muted,
                                    );
                                    ui.add_space(16.0);
                                    let btn = widgets::ghost_button(ui, &label, p, is_focused);
                                    if is_focused {
                                        widgets::focus_ring(ui, btn.rect, p);
                                        ui.scroll_to_rect(btn.rect, None);
                                    }
                                    if btn.clicked() {
                                        nav.select(ui, i);
                                        action = Some(Action::Open(dst.clone()));
                                    }
                                });
                            }
                            None => {
                                // Broken link: offer to create the note where the
                                // link was written.
                                let row = ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(label.as_str())
                                            .font(theme::font(font_size::BUTTON, theme::medium()))
                                            .color(p.danger),
                                    );
                                    ui.add_space(6.0);
                                    if widgets::subtle_button(ui, "criar", p).clicked() {
                                        nav.select(ui, i);
                                        action = Some(Action::CreateLink {
                                            target: target.clone(),
                                            from: tab_rel.to_string(),
                                        });
                                    }
                                });
                                if is_focused {
                                    widgets::focus_ring(ui, row.response.rect, p);
                                    ui.scroll_to_rect(row.response.rect, None);
                                }
                                if row.response.clicked() {
                                    nav.select(ui, i);
                                }
                            }
                        }
                        ui.add_space(2.0);
                    }
                    if activate {
                        if let Some((target, resolved)) = conn.outgoing.get(selected) {
                            action = match resolved {
                                Some(dst) => Some(Action::Open(dst.clone())),
                                None => Some(Action::CreateLink {
                                    target: target.clone(),
                                    from: tab_rel.to_string(),
                                }),
                            };
                        }
                    }
                    ui.add_space(10.0);
                    any = true;
                }

                if !conn.related.is_empty() {
                    widgets::section_label(ui, "Notas relacionadas", p);
                    ui.add_space(4.0);
                    let nav = widgets::ListNav::new("nexus.right.related");
                    let (selected, activate) = nav.handle(ui, conn.related.len());
                    let focused = nav.focused(ui);
                    for (i, (rel, shared)) in conn.related.iter().enumerate() {
                        let title = widgets::note_title(rel);
                        let is_focused = focused && i == selected;
                        let btn = widgets::ghost_button(ui, &title, p, is_focused);
                        if is_focused {
                            widgets::focus_ring(ui, btn.rect, p);
                            ui.scroll_to_rect(btn.rect, None);
                        }
                        if btn.clicked() {
                            nav.select(ui, i);
                            action = Some(Action::Open(rel.clone()));
                        }
                        ui.label(
                            RichText::new(format!("{shared} tags em comum"))
                                .font(theme::font(font_size::MICRO, theme::proportional()))
                                .color(p.faint),
                        );
                        ui.add_space(4.0);
                    }
                    if activate {
                        if let Some((rel, _)) = conn.related.get(selected) {
                            action = Some(Action::Open(rel.clone()));
                        }
                    }
                    any = true;
                }

                // Notas orfas (globais): nao linkadas por nenhuma outra nota.
                let orphans = view.index.as_ref().map(|i| i.orphans()).unwrap_or_default();
                if !orphans.is_empty() {
                    widgets::section_label(ui, "Notas órfãs", p);
                    ui.add_space(4.0);
                    for rel in &orphans {
                        let title = widgets::note_title(rel);
                        if widgets::ghost_button(ui, &title, p, false).clicked() {
                            action = Some(Action::Open(rel.clone()));
                        }
                        ui.add_space(2.0);
                    }
                    ui.add_space(10.0);
                    any = true;
                }

                ui.add_space(8.0);
                Frame::none()
                    .fill(p.accent_soft)
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(12.0, 10.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Explore as conexões")
                                .font(theme::font(font_size::BUTTON, theme::semibold()))
                                .color(p.strong),
                        );
                        ui.label(
                            RichText::new(
                                "Veja como esta nota se liga ao resto do Vault no Grafo.",
                            )
                            .font(theme::font(font_size::CAPTION, theme::proportional()))
                            .color(p.muted),
                        );
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new("Abrir no Graph →")
                                        .font(theme::font(font_size::CAPTION, theme::medium()))
                                        .color(p.accent_text),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_text("Abrir o grafo  Ctrl+G")
                            .clicked()
                        {
                            action = Some(Action::ToggleGraph);
                        }
                    });

                if !any {
                    widgets::empty_state(
                        ui,
                        Icon::Network,
                        "Sem conexões encontradas",
                        "Use [[links]] entre notas para construir o grafo aqui.",
                        None,
                        p,
                    );
                }
            });
        });
    }

    match action {
        Some(Action::ToggleGraph) => app.run_command(Command::ToggleGraph),
        Some(Action::Open(rel)) => app.open_note(&rel),
        Some(Action::CreateLink { target, from }) => {
            app.dialog = Some(Dialog::Link { target, from });
        }
        Some(Action::EditProperty { rel, key, value }) => {
            app.edit_frontmatter_property(&rel, &key, &value)
        }
        // Valor vazio remove a propriedade (o core trata isso como remoção).
        Some(Action::RemoveProperty { rel, key }) => app.edit_frontmatter_property(&rel, &key, ""),
        None => {}
    }
}
