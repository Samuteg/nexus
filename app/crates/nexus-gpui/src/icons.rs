//! Ícones do GPUI (F4, fatia 2 — spec §2.15): o subconjunto de
//! `nexus-ui/src/icons.rs` que os painéis da fatia 4 (Search, Tags, Hoje,
//! Outline, Favoritos, Conexões) e a casca usam, com os mesmos nomes.
//!
//! Cada ícone é um SVG inline (24×24, traço 2, cantos redondos) pintado
//! pelo `gpui::svg().data(..)` como máscara monocromática tingida pela cor
//! do tema — sem AssetSource, sem glifo de fonte improvisado. Para crescer
//! o conjunto, desenhe o traço novo aqui em vez de colar texto unicode
//! numa tela nova.

use gpui::{px, Hsla, Styled, Svg};

macro_rules! svg_data {
    ($inner:expr) => {
        concat!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'>",
            $inner,
            "</svg>"
        )
    };
}

const SEARCH: &str = svg_data!("<circle cx='11' cy='11' r='7'/><path d='m21 21-4.35-4.35'/>");
const STAR: &str = svg_data!(
    "<path d='M12 2l3.09 6.26L22 9.27l-5 4.87 1.18 6.88L12 17.77l-6.18 3.25L7 14.14 2 9.27l6.91-1.01Z'/>"
);
const STAR_FILLED: &str = svg_data!(
    "<path fill='currentColor' stroke='none' d='M12 2l3.09 6.26L22 9.27l-5 4.87 1.18 6.88L12 17.77l-6.18 3.25L7 14.14 2 9.27l6.91-1.01Z'/>"
);
const TAG: &str = svg_data!(
    "<path d='M12.59 2.59A2 2 0 0 0 11.17 2H4a2 2 0 0 0-2 2v7.17a2 2 0 0 0 .59 1.42l8.7 8.7a2.43 2.43 0 0 0 3.42 0l6.58-6.58a2.43 2.43 0 0 0 0-3.42z'/><circle cx='7.5' cy='7.5' r='.5' fill='currentColor'/>"
);
const HASH: &str = svg_data!("<path d='M4 9h16M4 15h16M10 3 8 21M16 3l-2 18'/>");
const CLOCK: &str = svg_data!("<circle cx='12' cy='12' r='9'/><path d='M12 7v5l3 2'/>");
const CALENDAR: &str =
    svg_data!("<rect x='3' y='4' width='18' height='18' rx='2'/><path d='M16 2v4M8 2v4M3 10h18'/>");
const FILE: &str = svg_data!(
    "<path d='M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z'/><path d='M14 2v6h6'/>"
);
const FILES: &str = svg_data!(
    "<rect x='9' y='9' width='12' height='12' rx='2'/><path d='M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1'/>"
);
const NETWORK: &str = svg_data!(
    "<circle cx='18' cy='5' r='3'/><circle cx='6' cy='12' r='3'/><circle cx='18' cy='19' r='3'/><path d='m8.59 13.51 6.83 3.98M15.41 6.51l-6.82 3.98'/>"
);
// Grafo (sidebar direita v2.1: ícone próprio do rail + "Ver Graph"):
// nó central ligado a quatro satélites — distinto do Network do painel
// Conexões para os dois destinos não se confundirem no rail.
const GRAPH: &str = svg_data!(
    "<circle cx='12' cy='12' r='3'/><circle cx='5' cy='5' r='2'/><circle cx='19' cy='5' r='2'/><circle cx='5' cy='19' r='2'/><circle cx='19' cy='19' r='2'/><path d='M10.2 10.2 6.5 6.5M13.8 10.2l3.7-3.7M10.2 13.8l-3.7 3.7M13.8 13.8l3.7 3.7'/>"
);
const LIST_TREE: &str =
    svg_data!("<path d='M9 6h12M9 12h12M9 18h12'/><path d='M4 6h.01M4 12h.01M4 18h.01'/>");
const ARROW_RIGHT: &str = svg_data!("<path d='M5 12h14M13 6l6 6-6 6'/>");
const ARROW_LEFT: &str = svg_data!("<path d='M19 12H5M11 18l-6-6 6-6'/>");
const CHEVRON_DOWN: &str = svg_data!("<path d='m6 9 6 6 6-6'/>");
const CHEVRON_RIGHT: &str = svg_data!("<path d='m9 6 6 6-6 6'/>");
const CLOSE: &str = svg_data!("<path d='M18 6 6 18M6 6l12 12'/>");
const CHECK: &str = svg_data!("<path d='M20 6 9 17l-5-5'/>");
const INFO: &str = svg_data!("<circle cx='12' cy='12' r='9'/><path d='M12 16v-4M12 8h.01'/>");
const WARNING: &str = svg_data!(
    "<path d='M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0Z'/><path d='M12 9v4M12 17h.01'/>"
);
const PLUS: &str = svg_data!("<path d='M12 5v14M5 12h14'/>");
const HOME: &str =
    svg_data!("<path d='m3 9 9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z'/><path d='M9 22v-8h6v8'/>");
const PENCIL: &str = svg_data!("<path d='M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z'/>");
const TRASH: &str = svg_data!(
    "<path d='M3 6h18M8 6V4h8v2M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6'/><path d='M10 11v6M14 11v6'/>"
);
const LINK: &str = svg_data!(
    "<path d='M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71'/><path d='M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71'/>"
);
const SLIDERS: &str = svg_data!(
    "<path d='M21 4h-7M10 4H3M21 12h-9M8 12H3M21 20h-5M12 20H3'/><path d='M14 2v4M8 10v4M16 18v4'/>"
);
const DOT: &str = svg_data!("<circle cx='12' cy='12' r='4' fill='currentColor' stroke='none'/>");
const SPARKLES: &str = svg_data!(
    "<path d='M12 3l1.9 5.7 5.6 1.6-5.6 1.6L12 17.6l-1.9-5.7L4.5 10.3l5.6-1.6Z'/><path d='M19 15l.9 2.6L22.5 18l-2.6.9L19 21.5l-.9-2.6L15.5 18l2.6-.4Z'/>"
);
const COMMAND: &str = svg_data!(
    "<path d='M15 6v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3'/>"
);
const SETTINGS: &str = svg_data!(
    "<circle cx='12' cy='12' r='3.5'/><path d='M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3M5.2 5.2l2.1 2.1M16.7 16.7l2.1 2.1M18.8 5.2l-2.1 2.1M7.3 16.7l-2.1 2.1'/>"
);
// Duplicar (lucide "copy" + "+" na folha da frente, para não repetir o Files).
const COPY: &str = svg_data!(
    "<rect x='9' y='9' width='12' height='12' rx='2'/><path d='M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1'/><path d='M15 12.5v5M12.5 15h5'/>"
);
// Pasta (lucide "folder").
const FOLDER: &str = svg_data!(
    "<path d='M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.7-.9L9.6 3.9A2 2 0 0 0 7.9 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z'/>"
);
// Pasta com + (inspetor de arquivos v3: botão "Nova pasta" do cabeçalho).
const FOLDER_PLUS: &str = svg_data!(
    "<path d='M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.7-.9L9.6 3.9A2 2 0 0 0 7.9 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z'/><path d='M12 10v6M9 13h6'/>"
);
// Três pontos na vertical (inspetor v3: botão de opções do cabeçalho).
const DOTS_VERTICAL: &str = svg_data!(
    "<circle cx='12' cy='5' r='1.6' fill='currentColor' stroke='none'/><circle cx='12' cy='12' r='1.6' fill='currentColor' stroke='none'/><circle cx='12' cy='19' r='1.6' fill='currentColor' stroke='none'/>"
);
// Restaurar (lucide "rotate-ccw"): desfazer/excluir da lixeira e afins.
const RESTORE: &str =
    svg_data!("<path d='M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8'/><path d='M3 3v5h5'/>");
// Callouts do editor (tipos do Obsidian sem ícone próprio no conjunto):
// lâmpada (tip), ajuda (question), inseto (bug), aspas (quote), lista com
// checks (todo), arquivo com linhas (abstract), octógono com ! (danger) e
// com x (failure).
const LIGHTBULB: &str = svg_data!(
    "<path d='M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5'/><path d='M9 18h6M10 22h4'/>"
);
const HELP_CIRCLE: &str = svg_data!(
    "<circle cx='12' cy='12' r='9'/><path d='M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3M12 17h.01'/>"
);
const BUG: &str = svg_data!(
    "<path d='m8 2 1.9 1.9M14.1 3.9 16 2'/><path d='M12 8a5 5 0 0 0-5 5v2h10v-2a5 5 0 0 0-5-5Z'/><path d='M7 12H3M21 12h-4M7.5 15.5 4 19M16.5 15.5 20 19M12 8V3'/>"
);
const QUOTE_MARK: &str = svg_data!(
    "<path d='M3 21c3 0 7-1 7-8V5c0-1.25-.756-2.017-2-2H4c-1.25 0-2 .75-2 2v6c0 1.25.75 2 2 2 1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1c0 1 .008 1 .5 1z'/><path d='M15 21c3 0 7-1 7-8V5c0-1.25-.756-2.017-2-2h-4c-1.25 0-2 .75-2 2v6c0 1.25.75 2 2 2 1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1c0 1 .008 1 .5 1z'/>"
);
const LIST_CHECKS: &str = svg_data!(
    "<path d='m3 17 2 2 4-4'/><path d='m3 7 2 2 4-4'/><path d='M13 6h8M13 12h8M13 18h8'/>"
);
const FILE_TEXT: &str = svg_data!(
    "<path d='M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z'/><path d='M14 2v6h6M16 13H8M16 17H8M10 9H8'/>"
);
const OCTAGON_ALERT: &str = svg_data!(
    "<path d='M7.86 2h8.28L22 7.86v8.28L16.14 22H7.86L2 16.14V7.86Z'/><path d='M12 8v4M12 16h.01'/>"
);
const OCTAGON_X: &str = svg_data!(
    "<path d='M7.86 2h8.28L22 7.86v8.28L16.14 22H7.86L2 16.14V7.86Z'/><path d='m9 9 6 6M15 9l-6 6'/>"
);

/// Mesmos nomes do `Icon` do egui (subconjunto da fatia 2; cresce com as telas).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Files,
    Search,
    Tag,
    Hash,
    Star,
    StarFilled,
    Clock,
    Calendar,
    File,
    Network,
    /// Grafo (rail da sidebar direita v2.1 + botão "Ver Graph").
    Graph,
    ListTree,
    ArrowRight,
    ArrowLeft,
    ChevronDown,
    ChevronRight,
    Close,
    Check,
    Info,
    Warning,
    Plus,
    Home,
    Pencil,
    Trash,
    Link,
    Sliders,
    Dot,
    /// Assistente (rail da casca §2.2).
    Sparkles,
    /// Paleta de comandos (rail §2.2; a paleta em si é a fatia do item 10).
    Command,
    /// Configurações (rail §2.2; a tela é o item 11).
    Settings,
    /// Duplicar (menu de contexto da sidebar §2.3).
    Copy,
    /// Pasta (nova pasta / árvore, §2.3).
    Folder,
    /// Pasta com + (inspetor v3: "Nova pasta" do cabeçalho).
    FolderPlus,
    /// Três pontos na vertical (inspetor v3: opções do cabeçalho).
    DotsVertical,
    /// Restaurar (lixeira do inspetor v3).
    Restore,
    /// Callout tip (editor).
    Lightbulb,
    /// Callout question (editor).
    HelpCircle,
    /// Callout bug (editor).
    Bug,
    /// Callout quote (editor).
    QuoteMark,
    /// Callout todo (editor).
    ListChecks,
    /// Callout abstract (editor).
    FileText,
    /// Callout danger (editor).
    OctagonAlert,
    /// Callout failure (editor).
    OctagonX,
}

impl Icon {
    /// Todos os ícones do conjunto (para testes e inventário).
    pub const ALL: &[Icon] = &[
        Icon::Files,
        Icon::Search,
        Icon::Tag,
        Icon::Hash,
        Icon::Star,
        Icon::StarFilled,
        Icon::Clock,
        Icon::Calendar,
        Icon::File,
        Icon::Network,
        Icon::Graph,
        Icon::ListTree,
        Icon::ArrowRight,
        Icon::ArrowLeft,
        Icon::ChevronDown,
        Icon::ChevronRight,
        Icon::Close,
        Icon::Check,
        Icon::Info,
        Icon::Warning,
        Icon::Plus,
        Icon::Home,
        Icon::Pencil,
        Icon::Trash,
        Icon::Link,
        Icon::Sliders,
        Icon::Dot,
        Icon::Sparkles,
        Icon::Command,
        Icon::Settings,
        Icon::Copy,
        Icon::Folder,
        Icon::FolderPlus,
        Icon::DotsVertical,
        Icon::Restore,
        Icon::Lightbulb,
        Icon::HelpCircle,
        Icon::Bug,
        Icon::QuoteMark,
        Icon::ListChecks,
        Icon::FileText,
        Icon::OctagonAlert,
        Icon::OctagonX,
    ];

    /// Os bytes SVG inline deste ícone.
    pub fn svg_data(self) -> &'static str {
        match self {
            Icon::Files => FILES,
            Icon::Search => SEARCH,
            Icon::Tag => TAG,
            Icon::Hash => HASH,
            Icon::Star => STAR,
            Icon::StarFilled => STAR_FILLED,
            Icon::Clock => CLOCK,
            Icon::Calendar => CALENDAR,
            Icon::File => FILE,
            Icon::Network => NETWORK,
            Icon::Graph => GRAPH,
            Icon::ListTree => LIST_TREE,
            Icon::ArrowRight => ARROW_RIGHT,
            Icon::ArrowLeft => ARROW_LEFT,
            Icon::ChevronDown => CHEVRON_DOWN,
            Icon::ChevronRight => CHEVRON_RIGHT,
            Icon::Close => CLOSE,
            Icon::Check => CHECK,
            Icon::Info => INFO,
            Icon::Warning => WARNING,
            Icon::Plus => PLUS,
            Icon::Home => HOME,
            Icon::Pencil => PENCIL,
            Icon::Trash => TRASH,
            Icon::Link => LINK,
            Icon::Sliders => SLIDERS,
            Icon::Dot => DOT,
            Icon::Sparkles => SPARKLES,
            Icon::Command => COMMAND,
            Icon::Settings => SETTINGS,
            Icon::Copy => COPY,
            Icon::Folder => FOLDER,
            Icon::FolderPlus => FOLDER_PLUS,
            Icon::DotsVertical => DOTS_VERTICAL,
            Icon::Restore => RESTORE,
            Icon::Lightbulb => LIGHTBULB,
            Icon::HelpCircle => HELP_CIRCLE,
            Icon::Bug => BUG,
            Icon::QuoteMark => QUOTE_MARK,
            Icon::ListChecks => LIST_CHECKS,
            Icon::FileText => FILE_TEXT,
            Icon::OctagonAlert => OCTAGON_ALERT,
            Icon::OctagonX => OCTAGON_X,
        }
    }

    /// Elemento SVG tingido (a cor é obrigatória: sem `text_color` o GPUI
    /// não pinta o ícone).
    pub fn element(self, size_px: f32, color: Hsla) -> Svg {
        gpui::svg()
            .data(self.svg_data().as_bytes())
            .size(px(size_px))
            .text_color(color)
    }
}

/// Atalho no estilo do `icons::paint_at` do egui: ícone de `size_px` tingido.
pub fn icon_element(icon: Icon, size_px: f32, color: Hsla) -> Svg {
    icon.element(size_px, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_inline_svg_data() {
        for icon in Icon::ALL {
            let data = icon.svg_data();
            assert!(data.starts_with("<svg"), "{icon:?} sem abertura svg");
            assert!(
                data.contains("viewBox='0 0 24 24'"),
                "{icon:?} sem viewBox 24"
            );
            assert!(data.ends_with("</svg>"), "{icon:?} sem fechar svg");
            assert!(data.len() > 80, "{icon:?} svg curto demais: {data}");
        }
    }

    #[test]
    fn filled_star_differs_from_outline_star() {
        assert_ne!(Icon::Star.svg_data(), Icon::StarFilled.svg_data());
        assert!(Icon::StarFilled.svg_data().contains("fill='currentColor'"));
    }

    #[test]
    fn icon_names_mirror_the_egui_set() {
        // Os painéis da fatia 4 chamam estes nomes no egui; se um sumir
        // daqui, o port quebra em tempo de compilação no painel novo.
        for name in [
            "Search",
            "Star",
            "StarFilled",
            "Tag",
            "Clock",
            "Calendar",
            "File",
            "Network",
            "Graph",
            "ListTree",
            "ArrowRight",
            "Hash",
        ] {
            assert!(
                Icon::ALL.iter().any(|i| format!("{i:?}") == name),
                "ícone {name} fora do conjunto mínimo"
            );
        }
    }
}
