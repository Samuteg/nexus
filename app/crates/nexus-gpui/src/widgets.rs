//! Widgets mínimos do GPUI (F4, fatia 2 — spec §2.15): o subconjunto de
//! `nexus-ui/src/ui/widgets.rs` que os painéis da fatia 4 consomem —
//! botões, list rows (com foco visível e ícone trailing), section label,
//! divider, kbd, tag chip, empty/loading state e `note_title`.
//!
//! Espelha o egui de propósito: mesmas alturas de linha (48 com subtítulo,
//! 32 sem), mesmo anel de foco (borda accent 1px — no GPUI a borda é sempre
//! 1px, transparente quando sem foco, para o layout não pular), mesma barra
//! accent à esquerda da linha ativa. Clique vem do dono da view
//! (`cx.listener`), como no shell; este módulo não conhece `EditorView`.
//!
//! Ficam para as fatias dos painéis: tooltips com view própria, spinner de
//! `loading_state` (aqui é só ícone+textos), navegação virtualizada e o
//! `ListNav` de foco compartilhado (ver `list_nav.rs`).

use crate::icons::Icon;
use crate::theme::{tsz, Theme};
use gpui::{
    div, px, App, CursorStyle, Div, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Styled, Window,
};

/// Altura de uma linha com subtítulo (espelha o egui: 48).
pub const ROW_HEIGHT_WITH_SUBTITLE: f32 = 48.0;
/// Altura de uma linha de uma linha só (espelha o egui: 32).
pub const ROW_HEIGHT_SINGLE: f32 = 32.0;

fn transparent() -> Hsla {
    gpui::Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    }
    .into()
}

/// Título de uma nota a partir do rel (espelha `widgets::note_title` do egui).
pub fn note_title(rel: &str) -> String {
    rel.rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
        .trim_end_matches(".markdown")
        .to_string()
}

// ------------------------------------------------------------------ buttons

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Ghost,
    Subtle,
    Danger,
}

/// `(fundo, texto, borda)` de um botão — função pura para teste e reuso.
pub fn button_colors(
    kind: ButtonKind,
    theme: &Theme,
    active: bool,
    enabled: bool,
) -> (Hsla, Hsla, Hsla) {
    if !enabled {
        return match kind {
            ButtonKind::Primary | ButtonKind::Danger => (theme.hover, theme.faint, transparent()),
            ButtonKind::Ghost => (transparent(), theme.faint, theme.border_soft),
            ButtonKind::Subtle => (transparent(), theme.faint, transparent()),
        };
    }
    match kind {
        ButtonKind::Primary => (theme.accent, theme.on_accent, transparent()),
        ButtonKind::Danger => (theme.danger, theme.on_accent, transparent()),
        ButtonKind::Ghost => {
            if active {
                (theme.accent_soft, theme.strong, theme.border_soft)
            } else {
                (transparent(), theme.muted, theme.border_soft)
            }
        }
        ButtonKind::Subtle => (transparent(), theme.accent_text, transparent()),
    }
}

fn button_hover_bg(kind: ButtonKind, theme: &Theme, active: bool, enabled: bool) -> Hsla {
    if !enabled {
        return button_colors(kind, theme, active, false).0;
    }
    match kind {
        ButtonKind::Primary => theme.accent,
        ButtonKind::Danger => theme.danger,
        ButtonKind::Ghost if active => theme.accent_soft,
        ButtonKind::Ghost | ButtonKind::Subtle => theme.hover,
    }
}

/// Botão completo dos painéis. Desabilitado não recebe clique.
pub fn button(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    theme: &Theme,
    kind: ButtonKind,
    active: bool,
    enabled: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (bg, fg, border) = button_colors(kind, theme, active, enabled);
    let hover_bg = button_hover_bg(kind, theme, active, enabled);
    let weight = match kind {
        ButtonKind::Primary | ButtonKind::Danger => FontWeight::SEMIBOLD,
        _ => FontWeight::MEDIUM,
    };
    let mut btn = div()
        .id(id)
        .h(px(32.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(tsz(theme, 13.0))
        .font_weight(weight)
        .text_color(fg)
        .child(label.into());
    if enabled {
        btn = btn
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                on_click(ev, window, cx)
            });
    }
    btn
}

pub fn primary_button(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    theme: &Theme,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    button(id, label, theme, ButtonKind::Primary, false, true, on_click)
}

pub fn ghost_button(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    theme: &Theme,
    active: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    button(id, label, theme, ButtonKind::Ghost, active, true, on_click)
}

pub fn subtle_button(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    theme: &Theme,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    button(id, label, theme, ButtonKind::Subtle, false, true, on_click)
}

/// Botão só-ícone (caixa de `size + 10` px, ícone no centro, fundo no hover).
pub fn icon_button(
    id: &'static str,
    icon: Icon,
    size_px: f32,
    color: Hsla,
    theme: &Theme,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let box_px = size_px + 10.0;
    div()
        .id(id)
        .size(px(box_px))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .hover(|s| s.bg(theme.hover))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            on_click(ev, window, cx)
        })
        .child(icon.element(size_px, color))
}

// ------------------------------------------------------------------ labels

/// Rótulo de seção dos painéis (maiúsculas vêm do chamador, como no egui).
pub fn section_label(text: impl Into<gpui::SharedString>, theme: &Theme) -> Div {
    div()
        .text_size(tsz(theme, 11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted)
        .child(text.into())
}

pub fn divider(theme: &Theme) -> Div {
    div().h(px(1.0)).w_full().bg(theme.border_soft)
}

/// Tecla estilizada (dicas de atalho dos rodapés de painel).
pub fn kbd(label: impl Into<gpui::SharedString>, theme: &Theme) -> Div {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(theme.border_soft)
        .bg(theme.panel)
        .text_size(tsz(theme, 11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted)
        .child(label.into())
}

/// Chip de tag (`#nome`), como o do painel Tags e das propriedades.
pub fn tag_chip(tag: &str, theme: &Theme) -> Div {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(10.0))
        .bg(theme.accent_soft)
        .text_size(tsz(theme, 12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.accent_text)
        .child(format!("#{}", tag.trim_start_matches('#')))
}

// ------------------------------------------------------------------ states

/// Estado vazio centrado (ícone, título, corpo), como no egui.
pub fn empty_state(
    icon: Icon,
    title: impl Into<gpui::SharedString>,
    body: impl Into<gpui::SharedString>,
    theme: &Theme,
) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .px(px(16.0))
        .py(px(20.0))
        .child(icon.element(28.0, theme.faint))
        .child(
            div()
                .text_size(tsz(theme, 13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.strong)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(tsz(theme, 12.0))
                .text_color(theme.muted)
                .child(body.into()),
        )
}

/// Estado de carregamento mínimo (ícone + título + corpo).
/// O spinner animado de verdade fica para a fatia do painel que o exibir.
pub fn loading_state(
    title: impl Into<gpui::SharedString>,
    body: impl Into<gpui::SharedString>,
    theme: &Theme,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(14.0))
        .child(Icon::Clock.element(18.0, theme.accent_text))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(tsz(theme, 13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(tsz(theme, 12.0))
                        .text_color(theme.muted)
                        .child(body.into()),
                ),
        )
}

// ------------------------------------------------------------------ list rows

fn row_texts(title: &str, subtitle: Option<&str>, active: bool, theme: &Theme) -> Div {
    let mut col = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .justify_center()
        .child(
            div()
                .text_size(tsz(theme, 13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active { theme.strong } else { theme.text })
                .truncate()
                .child(title.to_string()),
        );
    if let Some(sub) = subtitle {
        col = col.child(
            div()
                .text_size(tsz(theme, 11.0))
                .text_color(theme.faint)
                .truncate()
                .child(sub.to_string()),
        );
    }
    col
}

fn row_bar(active: bool, theme: &Theme, height: f32) -> Div {
    div()
        .w(px(2.5))
        .h(px((height - 12.0).max(4.0)))
        .rounded(px(2.0))
        .bg(if active { theme.accent } else { transparent() })
}

fn row_container(theme: &Theme, active: bool, focused: bool, height: f32) -> Div {
    row_container_indented(theme, active, focused, height, 0.0)
}

fn row_container_indented(
    theme: &Theme,
    active: bool,
    focused: bool,
    height: f32,
    indent_px: f32,
) -> Div {
    // Fatia B: linhas de painel como cards (`card` + `border_soft`),
    // como os blocos de Conexões da referência; ativo mantém o fundo
    // `active` e o focado pelo teclado mantém o anel de acento.
    let mut row = div()
        .h(px(height))
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .pl(px(8.0 + indent_px.max(0.0)))
        .pr(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(if focused {
            theme.accent
        } else {
            theme.border_soft
        });
    if active {
        row = row.bg(theme.active);
    } else {
        row = row.bg(theme.card).hover(|s| s.bg(theme.hover));
    }
    row
}

/// Linha de lista dos painéis (48px com subtítulo, 32px sem).
/// `focused` desenha o anel accent (lista dona do teclado — ver list_nav).
pub fn list_row(
    id: &'static str,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    focused: bool,
    theme: &Theme,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let height = if subtitle.is_some() {
        ROW_HEIGHT_WITH_SUBTITLE
    } else {
        ROW_HEIGHT_SINGLE
    };
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            on_click(ev, window, cx)
        })
        .child(
            row_container(theme, active, focused, height)
                .child(row_bar(active, theme, height))
                .child(row_texts(title, subtitle, active, theme)),
        )
}

/// Linha de lista com id dinâmico e recuo (painéis reais: hits, tags e
/// headings vêm de listas sem tamanho conhecido em tempo de compilação).
/// `indent_px` espelha o recuo por nível do Outline do egui.
#[allow(clippy::too_many_arguments)]
pub fn list_row_dyn(
    id: gpui::ElementId,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    focused: bool,
    indent_px: f32,
    theme: &Theme,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let height = if subtitle.is_some() {
        ROW_HEIGHT_WITH_SUBTITLE
    } else {
        ROW_HEIGHT_SINGLE
    };
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            on_click(ev, window, cx)
        })
        .child(
            row_container_indented(theme, active, focused, height, indent_px)
                .child(row_bar(active, theme, height))
                .child(row_texts(title, subtitle, active, theme)),
        )
}

fn row_badge(text: &str, fg: Hsla, theme: &Theme) -> Div {
    div()
        .flex_shrink_0()
        .rounded(px(8.0))
        .bg(theme.accent_soft)
        .px(px(6.0))
        .py(px(1.0))
        .text_size(tsz(theme, 11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(text.to_string())
}

/// Linha dos painéis redesenhados (sidebar v2): pastilha de ícone (ou
/// rótulo curto, ex.: nível H2 da Estrutura) + título/subtítulo + selo
/// à direita ("aberta", "no cursor", contagem). Mesma casca de card,
/// foco e clique das `list_row_dyn`.
#[allow(clippy::too_many_arguments)]
pub fn panel_row_dyn(
    id: gpui::ElementId,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    focused: bool,
    indent_px: f32,
    leading_icon: Option<Icon>,
    leading_color: Hsla,
    leading_text: Option<String>,
    badge: Option<&str>,
    theme: &Theme,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let height = if subtitle.is_some() {
        ROW_HEIGHT_WITH_SUBTITLE
    } else {
        ROW_HEIGHT_SINGLE
    };
    let mut inner = row_container_indented(theme, active, focused, height, indent_px)
        .child(row_bar(active, theme, height));
    if let Some(text) = leading_text {
        inner = inner.child(
            div()
                .size(px(26.0))
                .flex_shrink_0()
                .rounded(px(7.0))
                .bg(theme.hover)
                .flex()
                .items_center()
                .justify_center()
                .text_size(tsz(theme, 10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(text),
        );
    } else if let Some(icon) = leading_icon {
        inner = inner.child(
            div()
                .size(px(26.0))
                .flex_shrink_0()
                .rounded(px(7.0))
                .bg(theme.hover)
                .flex()
                .items_center()
                .justify_center()
                .child(icon.element(14.0, leading_color)),
        );
    }
    inner = inner.child(row_texts(title, subtitle, active, theme));
    if let Some(badge) = badge {
        inner = inner.child(row_badge(badge, theme.accent_text, theme));
    }
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            on_click(ev, window, cx)
        })
        .child(inner)
}

/// Linha com ícone trailing clicável (estrela de Favoritos, fechar…).
/// Clique da linha e do ícone são irmãos, nunca o mesmo alvo.
#[allow(clippy::too_many_arguments)]
pub fn list_row_trailing(
    id: &'static str,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    focused: bool,
    trailing: Icon,
    trailing_color: Hsla,
    theme: &Theme,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_trailing: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let height = if subtitle.is_some() {
        ROW_HEIGHT_WITH_SUBTITLE
    } else {
        ROW_HEIGHT_SINGLE
    };
    let hover = theme.hover;
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .child(
            div()
                .flex_1()
                .h_full()
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    on_click(ev, window, cx)
                })
                .child(
                    row_container(theme, active, focused, height)
                        .child(row_bar(active, theme, height))
                        .child(row_texts(title, subtitle, active, theme)),
                ),
        )
        .child(
            div()
                .size(px(30.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    on_trailing(ev, window, cx)
                })
                .child(trailing.element(15.0, trailing_color)),
        )
}

/// Linha com ícone trailing clicável e id dinâmico (favoritos reais: a
/// lista vem do serviço, sem tamanho conhecido em tempo de compilação).
#[allow(clippy::too_many_arguments)]
pub fn list_row_trailing_dyn(
    id: gpui::ElementId,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    focused: bool,
    badge: Option<&str>,
    trailing: Icon,
    trailing_color: Hsla,
    theme: &Theme,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_trailing: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let height = if subtitle.is_some() {
        ROW_HEIGHT_WITH_SUBTITLE
    } else {
        ROW_HEIGHT_SINGLE
    };
    let hover = theme.hover;
    let mut container = row_container(theme, active, focused, height)
        .child(row_bar(active, theme, height))
        .child(row_texts(title, subtitle, active, theme));
    if let Some(badge) = badge {
        container = container.child(row_badge(badge, theme.accent_text, theme));
    }
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .child(
            div()
                .flex_1()
                .h_full()
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    on_click(ev, window, cx)
                })
                .child(container),
        )
        .child(
            div()
                .size(px(30.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover))
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    on_trailing(ev, window, cx)
                })
                .child(trailing.element(15.0, trailing_color)),
        )
}

/// Botão fantasma com id dinâmico (opções de filtro de Tarefas, cujo texto
/// vem do vault — projetos — e não cabe em `&'static str`).
pub fn ghost_button_dyn(
    id: gpui::ElementId,
    label: impl Into<gpui::SharedString>,
    theme: &Theme,
    active: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (bg, fg, border) = button_colors(ButtonKind::Ghost, theme, active, true);
    let hover_bg = if active {
        theme.accent_soft
    } else {
        theme.hover
    };
    div()
        .id(id)
        .h(px(32.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(tsz(theme, 13.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(hover_bg))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            on_click(ev, window, cx)
        })
        .child(label.into())
}

/// Botão fantasma compacto (26px) para grupos de filtro densos do painel
/// de Tarefas: seis fileiras de botões de 32px empurrariam as linhas para
/// fora da dobra do painel de 300px.
pub fn compact_ghost_button(
    id: gpui::ElementId,
    label: impl Into<gpui::SharedString>,
    theme: &Theme,
    active: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (bg, fg, border) = button_colors(ButtonKind::Ghost, theme, active, true);
    let hover_bg = if active {
        theme.accent_soft
    } else {
        theme.hover
    };
    div()
        .id(id)
        .h(px(26.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(tsz(theme, 12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(hover_bg))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            on_click(ev, window, cx)
        })
        .child(label.into())
}

// --------------------------------------------------------------- task rows

/// Cores (título, subtítulo) da linha de tarefa, como no egui: vencida
/// aberta em perigo, concluída apagada, resto normal.
pub fn task_text_colors(done: bool, overdue: bool, theme: &Theme) -> (Hsla, Hsla) {
    let title = if done {
        theme.faint
    } else if overdue {
        theme.danger
    } else {
        theme.text
    };
    let subtitle = if overdue { theme.danger } else { theme.faint };
    (title, subtitle)
}

/// Linha do painel de Tarefas (§2.4): checkbox clicável (conclui/reabre) e o
/// resto da linha clicável (abre a nota já na linha). Os dois alvos são
/// irmãos, nunca o mesmo — clicar no checkbox não abre o editor por trás.
#[allow(clippy::too_many_arguments)]
pub fn task_row_dyn(
    id: gpui::ElementId,
    text: &str,
    subtitle: &str,
    done: bool,
    overdue: bool,
    focused: bool,
    badge: Option<&str>,
    theme: &Theme,
    on_click_row: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_click_check: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let height = ROW_HEIGHT_WITH_SUBTITLE;
    let (title_color, subtitle_color) = task_text_colors(done, overdue, theme);
    let display_text = if text.is_empty() {
        "(vazia)".to_string()
    } else {
        text.to_string()
    };
    let texts = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .justify_center()
        .child(
            div()
                .text_size(tsz(theme, 13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(title_color)
                .truncate()
                .child(display_text),
        )
        .child(
            div()
                .text_size(tsz(theme, 11.0))
                .text_color(subtitle_color)
                .truncate()
                .child(subtitle.to_string()),
        );
    let mut checkbox = div()
        .size(px(16.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(if done { theme.accent } else { theme.border })
        .bg(if done { theme.accent } else { transparent() })
        .flex()
        .items_center()
        .justify_center();
    if done {
        checkbox = checkbox.child(Icon::Check.element(11.0, theme.on_accent));
    }
    let mut row_box = row_container(theme, false, focused, height)
        .child(row_bar(false, theme, height))
        .child(texts);
    if let Some(badge) = badge {
        let fg = match badge {
            "!p1" => theme.danger,
            "!p2" => theme.warning,
            _ => theme.muted,
        };
        row_box = row_box.child(row_badge(badge, fg, theme));
    }
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .child(
            div()
                .size(px(30.0))
                .flex_shrink(0.0)
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    on_click_check(ev, window, cx)
                })
                .child(checkbox),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    on_click_row(ev, window, cx)
                })
                .child(row_box),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_title_mirrors_the_egui_widget() {
        assert_eq!(note_title("raiz.md"), "raiz");
        assert_eq!(note_title("pasta/sub/nota.md"), "nota");
        assert_eq!(note_title("pasta/nota.markdown"), "nota");
        assert_eq!(note_title("sem-extensao"), "sem-extensao");
        assert_eq!(note_title("com.md.bak.md"), "com.md.bak");
    }

    #[test]
    fn row_heights_match_the_egui_list_rows() {
        assert_eq!(ROW_HEIGHT_WITH_SUBTITLE, 48.0);
        assert_eq!(ROW_HEIGHT_SINGLE, 32.0);
    }

    #[test]
    fn task_row_colors_mirror_done_and_overdue() {
        let theme = Theme::dark();
        let (title, sub) = task_text_colors(false, false, &theme);
        assert_eq!(title, theme.text);
        assert_eq!(sub, theme.faint);

        let (title, sub) = task_text_colors(false, true, &theme);
        assert_eq!(title, theme.danger, "vencida aberta em perigo");
        assert_eq!(sub, theme.danger);

        let (title, sub) = task_text_colors(true, true, &theme);
        assert_eq!(
            title, theme.faint,
            "concluída apagada mesmo com prazo velho"
        );
        assert_eq!(sub, theme.danger, "subtítulo segue a regra do egui");
    }

    #[test]
    fn button_colors_by_kind_and_state() {
        let theme = Theme::dark();
        let (bg, fg, border) = button_colors(ButtonKind::Primary, &theme, false, true);
        assert_eq!(bg, theme.accent);
        assert_eq!(fg, theme.on_accent);
        assert_eq!(border, transparent());

        let (bg, fg, _) = button_colors(ButtonKind::Ghost, &theme, true, true);
        assert_eq!(bg, theme.accent_soft);
        assert_eq!(fg, theme.strong);

        let (bg, fg, border) = button_colors(ButtonKind::Ghost, &theme, false, true);
        assert_eq!(bg, transparent());
        assert_eq!(fg, theme.muted);
        assert_eq!(border, theme.border_soft);

        // Desabilitado: nenhum kind mantém a cor de destaque.
        for kind in [
            ButtonKind::Primary,
            ButtonKind::Danger,
            ButtonKind::Ghost,
            ButtonKind::Subtle,
        ] {
            let (bg, fg, _) = button_colors(kind, &theme, true, false);
            assert_ne!(bg, theme.accent, "{kind:?} desabilitado com fundo accent");
            assert_eq!(fg, theme.faint, "{kind:?} desabilitado sem texto faint");
        }
    }
}
