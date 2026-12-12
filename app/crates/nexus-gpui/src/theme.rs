//! Tokens visuais portados de `nexus-ui/src/theme.rs` (spec §5): só os
//! VALORES (paletas clara/escura ETAPA 11, acento Violeta padrão), sem tipos
//! do egui. Fontes: famílias embarcadas em `app/assets/fonts/` (Inter,
//! JetBrains Mono, Source Serif 4), registradas via `add_fonts` no `main`.

use gpui::{Hsla, Rgba};

/// Conjunto completo de tokens portado (spec §5); o spike usa um subconjunto
/// — o resto entra na casca (F3/F4). Daí o `allow(dead_code)` no struct.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Theme {
    pub dark: bool,
    pub bg: Hsla,
    pub panel: Hsla,
    pub card: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub border: Hsla,
    pub border_soft: Hsla,
    pub text: Hsla,
    pub strong: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub accent_text: Hsla,
    pub accent_soft: Hsla,
    pub selection: Hsla,
    pub code_bg: Hsla,
    pub quote_bg: Hsla,
    pub positive: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub info: Hsla,
}

fn rgb(hex: u32) -> Hsla {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

fn rgba(hex: u32, alpha: u8) -> Hsla {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: alpha as f32 / 255.0,
    }
    .into()
}

/// Acento padrão do NEXUS (`ACCENTS[0]` no egui: Violeta #7965F5).
const ACCENT: u32 = 0x7965f5;

impl Theme {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: rgb(0x101013),
            panel: rgb(0x1a1a23),
            card: rgb(0x202027),
            hover: rgb(0x2a2a2f),
            active: rgb(0x343440),
            border: rgb(0x2e2e38),
            border_soft: rgb(0x232329),
            text: rgb(0xeeeef2),
            strong: rgb(0xffffff),
            muted: rgb(0x9c9caa),
            faint: rgb(0x87879a),
            accent: rgb(ACCENT),
            on_accent: rgb(0xffffff),
            accent_text: rgb(ACCENT),
            accent_soft: rgba(ACCENT, 26),
            selection: rgba(ACCENT, 62),
            code_bg: rgb(0x0b0b0f),
            quote_bg: rgb(0x16161f),
            positive: rgb(0x4ade80),
            warning: rgb(0xfbbf24),
            danger: rgb(0xf87171),
            info: rgb(0x60a5fa),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: rgb(0xffffff),
            panel: rgb(0xf8f7f2),
            card: rgb(0xffffff),
            hover: rgb(0xeee9ff),
            active: rgb(0xeee9ff),
            border: rgb(0xe9e4d9),
            border_soft: rgb(0xe9e4d9),
            text: rgb(0x282522),
            strong: rgb(0x282522),
            muted: rgb(0x6b6660),
            faint: rgb(0x6e6964),
            accent: rgb(ACCENT),
            on_accent: rgb(0xffffff),
            // Violeta escurecido para texto sobre branco (o egui escurece o
            // acento até AA; aqui um passo manual equivalente).
            accent_text: rgb(0x5a4bd6),
            accent_soft: rgb(0xeee9ff),
            selection: rgba(ACCENT, 40),
            code_bg: rgb(0xf8f7f2),
            quote_bg: rgb(0xeee9ff),
            positive: rgb(0x249b67),
            warning: rgb(0xd69a39),
            danger: rgb(0xd85d5d),
            info: rgb(ACCENT),
        }
    }

    pub fn by_name(name: &str) -> Self {
        if name == "light" {
            Self::light()
        } else {
            Self::dark()
        }
    }
}

pub const FONT_SANS: &str = "Inter";
#[allow(dead_code)] // leitura (Source Serif) é F3; registrada no spike.
pub const FONT_SERIF: &str = "Source Serif 4";
pub const FONT_MONO: &str = "JetBrains Mono";
