//! Tokens visuais portados de `nexus-ui/src/theme.rs` (spec §5 e §2.10):
//! paletas clara/escura ETAPA 11, os 4 acentos do egui e a REGRA de
//! contraste AA (`readable_on`/`readable_text`) portada como lógica própria
//! (fatia 10: a tela de Settings troca tema/acento ao vivo; nenhum valor de
//! cor é copiado sem a regra que o produz). Fontes: famílias embarcadas em
//! `app/assets/fonts/` (Inter, JetBrains Mono, Source Serif 4), registradas
//! via `add_fonts` no `main`.

use gpui::{px, Hsla, Pixels, Rgba};

/// Tokens visuais da casca (spec §5/§2.10). Daí o `allow(dead_code)`.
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
    /// Escala da fonte da interface (`Settings.font_size / 15`, fatia 10):
    /// multiplica os tamanhos de texto da casca via [`tsz`]. 1.0 = padrão.
    pub font_scale: f32,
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

/// Os 4 acentos do egui (`theme::ACCENTS`, fatia 10): nome + RGB.
pub const ACCENTS: [(&str, u32); 4] = [
    ("Violeta", 0x7965f5),
    ("Azul", 0x5b9dff),
    ("Verde-água", 0x2dd4bf),
    ("Rosa", 0xf472b6),
];

/// Tamanho de texto da casca já escalado pela fonte da interface.
pub fn tsz(theme: &Theme, base: f32) -> Pixels {
    px(base * theme.font_scale)
}

// ---------------------------------------------------------------------------
// Contraste AA — porte da regra do egui (`theme.rs::{contrast,mix,
// readable_on,readable_text}`), sem tipos do egui: RGB puro `(u8,u8,u8)`.

/// Mínimo WCAG AA para texto de tamanho normal.
const AA_TEXT_CONTRAST: f32 = 4.5;

type Rgb = (u8, u8, u8);

fn rgb_of(hex: u32) -> Rgb {
    (
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

fn srgb_channel(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.039_28 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(c: Rgb) -> f32 {
    0.2126 * srgb_channel(c.0) + 0.7152 * srgb_channel(c.1) + 0.0722 * srgb_channel(c.2)
}

fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn mix(from: Rgb, to: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let c = |a: u8, b: u8| -> u8 {
        ((a as f32 + (b as f32 - a as f32) * t).round() as i32).clamp(0, 255) as u8
    };
    (c(from.0, to.0), c(from.1, to.1), c(from.2, to.2))
}

/// Tinta legível sobre um botão preenchido, calculada do preenchimento real
/// (porte de `readable_on` do egui).
fn readable_on(fill: Rgb) -> Rgb {
    let dark: Rgb = (0x0a, 0x0a, 0x0e);
    let light: Rgb = (255, 255, 255);
    let (ink, target) = if contrast(dark, fill) >= contrast(light, fill) {
        (dark, (0, 0, 0))
    } else {
        (light, (255, 255, 255))
    };
    for step in 0..=40 {
        let candidate = mix(ink, target, step as f32 / 40.0);
        if contrast(candidate, fill) >= AA_TEXT_CONTRAST {
            return candidate;
        }
    }
    target
}

/// Texto colorido com o acento precisa de mais punch que o preenchimento:
/// em tema claro escurece para o preto, em escuro clareia para o branco,
/// até limpar AA em todas as superfícies (porte de `readable_text`).
fn readable_text(accent: Rgb, surfaces: &[Rgb], dark_theme: bool) -> Rgb {
    let target: Rgb = if dark_theme {
        (255, 255, 255)
    } else {
        (0, 0, 0)
    };
    for step in 0..=100 {
        let candidate = mix(accent, target, step as f32 / 100.0);
        if surfaces
            .iter()
            .all(|surface| contrast(candidate, *surface) >= AA_TEXT_CONTRAST)
        {
            return candidate;
        }
    }
    target
}

fn hsla_of(c: Rgb) -> Hsla {
    Rgba {
        r: c.0 as f32 / 255.0,
        g: c.1 as f32 / 255.0,
        b: c.2 as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

impl Theme {
    /// Paleta completa para modo + acento (índice fora da faixa cai no
    /// Violeta, como o `get(...).unwrap_or(ACCENTS[0])` do egui). As
    /// superfícies e a regra de contraste são as do `Palette::new` do egui,
    /// inclusive os quirks fiéis: no claro, `accent_soft` é o tile sólido
    /// `#EEE9FF` e `selection` vem do Violeta (`PRIMARY`), não do acento.
    pub fn new(dark: bool, accent_idx: usize) -> Self {
        let accent_hex = ACCENTS
            .get(accent_idx)
            .map(|(_, c)| *c)
            .unwrap_or(ACCENTS[0].1);
        let accent = rgb_of(accent_hex);
        let on_accent = hsla_of(readable_on(accent));
        if dark {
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
                accent: rgb(accent_hex),
                on_accent,
                accent_text: rgb(accent_hex),
                accent_soft: rgba(accent_hex, 26),
                selection: rgba(accent_hex, 62),
                code_bg: rgb(0x0b0b0f),
                quote_bg: rgb(0x16161f),
                positive: rgb(0x4ade80),
                warning: rgb(0xfbbf24),
                danger: rgb(0xf87171),
                info: rgb(0x60a5fa),
                font_scale: 1.0,
            }
            .with_accent_text()
        } else {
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
                accent: rgb(accent_hex),
                on_accent,
                accent_text: rgb(accent_hex),
                accent_soft: rgb(0xeee9ff),
                selection: rgba(0x7965f5, 40),
                code_bg: rgb(0xf8f7f2),
                quote_bg: rgb(0xeee9ff),
                positive: rgb(0x249b67),
                warning: rgb(0xd69a39),
                danger: rgb(0xd85d5d),
                info: rgb(accent_hex),
                font_scale: 1.0,
            }
            .with_accent_text()
        }
    }

    /// Ajusta `accent_text` pela regra AA sobre as superfícies reais
    /// (bg/panel/card/rail + `accent_soft` sólido no claro), como no egui.
    fn with_accent_text(mut self) -> Self {
        let accent = rgb_of(
            ACCENTS
                .iter()
                .find(|(_, hex)| {
                    let this: Rgb = {
                        let r: Rgba = self.accent.into();
                        (
                            (r.r * 255.0).round() as u8,
                            (r.g * 255.0).round() as u8,
                            (r.b * 255.0).round() as u8,
                        )
                    };
                    rgb_of(*hex) == this
                })
                .map(|(_, hex)| *hex)
                .unwrap_or(ACCENTS[0].1),
        );
        let mut surfaces = [self.bg, self.panel, self.card, self.rail_surface()];
        if !self.dark {
            surfaces[3] = self.accent_soft;
            let soft = surfaces[3];
            let _ = soft;
            // claro: bg/panel/card + tile accent_soft (o rail é o panel).
            let list = [self.bg, self.panel, self.card, self.accent_soft];
            let list_rgb = list.map(to_rgb);
            let text = readable_text(accent, &list_rgb, self.dark);
            self.accent_text = hsla_of(text);
            return self;
        }
        let list_rgb = surfaces.map(to_rgb);
        self.accent_text = hsla_of(readable_text(accent, &list_rgb, self.dark));
        self
    }

    fn rail_surface(&self) -> Hsla {
        // No escuro o rail tem token próprio; no claro ele é o panel.
        if self.dark {
            rgb(0x0f0f17)
        } else {
            self.panel
        }
    }

    /// Escala derivada de `Settings.font_size` (15 = base, faixa 10–24 do
    /// DragValue do egui): a casca multiplica os tamanhos com [`tsz`].
    pub fn with_font_size(mut self, font_size: f32) -> Self {
        self.font_scale = if font_size.is_finite() {
            (font_size / 15.0).clamp(10.0 / 15.0, 24.0 / 15.0)
        } else {
            1.0
        };
        self
    }

    // Atalhos dos testes (produção usa `new`+`with_font_size` na abertura).
    #[allow(dead_code)]
    pub fn dark() -> Self {
        Self::new(true, 0)
    }

    #[allow(dead_code)]
    pub fn light() -> Self {
        Self::new(false, 0)
    }

    #[allow(dead_code)]
    pub fn by_name(name: &str) -> Self {
        if name == "light" {
            Self::light()
        } else {
            Self::dark()
        }
    }
}

fn to_rgb(c: Hsla) -> Rgb {
    let r: Rgba = c.into();
    (
        (r.r * 255.0).round() as u8,
        (r.g * 255.0).round() as u8,
        (r.b * 255.0).round() as u8,
    )
}

pub const FONT_SANS: &str = "Inter";
#[allow(dead_code)] // leitura (Source Serif) é F3; registrada no spike.
pub const FONT_SERIF: &str = "Source Serif 4";
pub const FONT_MONO: &str = "JetBrains Mono";

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_aa(label: &str, fg: Rgb, bg: Rgb) {
        let ratio = contrast(fg, bg);
        assert!(
            ratio >= 4.5,
            "{label}: contraste {ratio:.2}:1 abaixo do mínimo AA de 4.5:1"
        );
    }

    /// Espelho do `check_theme` do egui (`theme.rs::tests`): cada acento ×
    /// tema mantém legíveis texto, accent_text (com a regra portada),
    /// muted/faint e a tinta sobre preenchimentos.
    fn check_theme(dark: bool) {
        for (idx, (name, _)) in ACCENTS.iter().enumerate() {
            let p = Theme::new(dark, idx);
            let theme = if p.dark { "dark" } else { "light" };
            let accent = rgb_of(ACCENTS[idx].1);
            for (label, surface) in [
                ("bg", p.bg),
                ("panel", p.panel),
                ("card", p.card),
                ("rail", p.rail_surface()),
            ] {
                assert_aa(
                    &format!("{theme}/{name} text/{label}"),
                    to_rgb(p.text),
                    to_rgb(surface),
                );
                assert_aa(
                    &format!("{theme}/{name} accent_text/{label}"),
                    to_rgb(p.accent_text),
                    to_rgb(surface),
                );
            }
            if !p.dark {
                assert_aa(
                    &format!("{theme}/{name} accent_text/accent_soft"),
                    to_rgb(p.accent_text),
                    to_rgb(p.accent_soft),
                );
            }
            assert_aa(
                &format!("{theme}/{name} muted"),
                to_rgb(p.muted),
                to_rgb(p.panel),
            );
            assert_aa(
                &format!("{theme}/{name} faint"),
                to_rgb(p.faint),
                to_rgb(p.panel),
            );
            assert_aa(
                &format!("{theme}/{name} on_accent"),
                to_rgb(p.on_accent),
                accent,
            );
            assert_aa(
                &format!("{theme}/{name} on_danger"),
                to_rgb(hsla_of(readable_on(rgb_of(0xd85d5d)))),
                if p.dark {
                    rgb_of(0xf87171)
                } else {
                    rgb_of(0xd85d5d)
                },
            );
        }
    }

    #[test]
    fn dark_theme_text_is_readable() {
        check_theme(true);
    }

    #[test]
    fn light_theme_text_is_readable() {
        check_theme(false);
    }

    #[test]
    fn readable_text_darkens_accent_on_light_and_lightens_on_dark() {
        // A regra, não a cor copiada: no claro o resultado escurece o acento
        // (luminância menor que a do acento puro) e no escuro clareia.
        let surfaces_light: [Rgb; 4] = [
            rgb_of(0xffffff),
            rgb_of(0xf8f7f2),
            rgb_of(0xffffff),
            rgb_of(0xeee9ff),
        ];
        let surfaces_dark: [Rgb; 4] = [
            rgb_of(0x101013),
            rgb_of(0x1a1a23),
            rgb_of(0x202027),
            rgb_of(0x0f0f17),
        ];
        for (_, hex) in ACCENTS {
            let accent = rgb_of(hex);
            let on_light = readable_text(accent, &surfaces_light, false);
            assert!(
                luminance(on_light) <= luminance(accent),
                "claro só escurece (ou mantém se já passar): {hex:06x}"
            );
            for s in surfaces_light {
                assert_aa("accent_text claro", on_light, s);
            }
            let on_dark = readable_text(accent, &surfaces_dark, true);
            assert!(
                luminance(on_dark) >= luminance(accent),
                "escuro só clareia (ou mantém se já passar): {hex:06x}"
            );
            for s in surfaces_dark {
                assert_aa("accent_text escuro", on_dark, s);
            }
        }
    }

    #[test]
    fn accent_index_out_of_range_falls_back_to_violet() {
        let p = Theme::new(true, 99);
        assert_eq!(to_rgb(p.accent), rgb_of(ACCENTS[0].1));
    }

    #[test]
    fn font_scale_comes_from_font_size_over_fifteen() {
        assert_eq!(Theme::dark().with_font_size(15.0).font_scale, 1.0);
        assert!((Theme::dark().with_font_size(24.0).font_scale - 1.6).abs() < 0.001);
        assert!((Theme::dark().with_font_size(10.0).font_scale - 10.0 / 15.0).abs() < 0.001);
        // Valor impossível (JSON editado à mão) não quebra a escala.
        assert_eq!(Theme::dark().with_font_size(f32::NAN).font_scale, 1.0);
        assert_eq!(tsz(&Theme::dark().with_font_size(30.0), 12.0), px(19.2));
    }

    #[test]
    fn dark_tokens_are_used_by_the_dark_palette() {
        let p = Theme::dark();
        for (label, actual, token) in [
            ("bg", p.bg, rgb(0x101013)),
            ("panel", p.panel, rgb(0x1a1a23)),
            ("card", p.card, rgb(0x202027)),
            ("hover", p.hover, rgb(0x2a2a2f)),
            ("active", p.active, rgb(0x343440)),
            ("border", p.border, rgb(0x2e2e38)),
            ("border_soft", p.border_soft, rgb(0x232329)),
            ("text", p.text, rgb(0xeeeef2)),
            ("muted", p.muted, rgb(0x9c9caa)),
            ("faint", p.faint, rgb(0x87879a)),
            ("code_bg", p.code_bg, rgb(0x0b0b0f)),
            ("quote_bg", p.quote_bg, rgb(0x16161f)),
            ("positive", p.positive, rgb(0x4ade80)),
            ("warning", p.warning, rgb(0xfbbf24)),
            ("danger", p.danger, rgb(0xf87171)),
            ("info", p.info, rgb(0x60a5fa)),
        ] {
            assert_eq!(actual, token, "{label} deve vir da tabela escura");
        }
    }
}
