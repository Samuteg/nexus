use egui::{
    Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, Rounding, Shadow, Stroke,
    Style, TextStyle, Vec2, Visuals,
};
use nexus_storage::settings::{Settings, ThemeMode};
use std::sync::Arc;

pub const ACCENTS: [(&str, Color32); 4] = [
    ("Violeta", Color32::from_rgb(0x8b, 0x7c, 0xf6)),
    ("Azul", Color32::from_rgb(0x5b, 0x9d, 0xff)),
    ("Verde-água", Color32::from_rgb(0x2d, 0xd4, 0xbf)),
    ("Rosa", Color32::from_rgb(0xf4, 0x72, 0xb6)),
];

#[derive(Clone)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub rail: Color32,
    pub card: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub border: Color32,
    pub border_soft: Color32,
    pub text: Color32,
    pub strong: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub selection: Color32,
    pub code_bg: Color32,
    pub quote_bg: Color32,
    pub positive: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub info: Color32,
}

impl Palette {
    pub fn new(mode: ThemeMode, accent_idx: usize) -> Self {
        let accent = ACCENTS
            .get(accent_idx)
            .map(|(_, c)| *c)
            .unwrap_or(ACCENTS[0].1);
        match mode {
            ThemeMode::Dark => Self {
                dark: true,
                // Enhanced dark theme with better contrast and sophistication
                bg: Color32::from_rgb(0x10, 0x10, 0x13),
                panel: Color32::from_rgb(0x1a, 0x1a, 0x23),
                rail: Color32::from_rgb(0x0f, 0x0f, 0x17),
                card: Color32::from_rgb(0x20, 0x20, 0x27),
                hover: Color32::from_rgb(0x2a, 0x2a, 0x2f),
                active: Color32::from_rgb(0x34, 0x34, 0x40),
                border: Color32::from_rgb(0x2e, 0x2e, 0x38),
                border_soft: Color32::from_rgb(0x23, 0x23, 0x29),
                text: Color32::from_rgb(0xee, 0xee, 0xf2),
                strong: Color32::from_rgb(0xff, 0xff, 0xff),
                muted: Color32::from_rgb(0x9c, 0x9c, 0xaa),
                faint: Color32::from_rgb(0x87, 0x87, 0x9a),
                accent,
                accent_soft: Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    26,
                ),
                selection: Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 62),
                code_bg: Color32::from_rgb(0x0b, 0x0b, 0x0f),
                quote_bg: Color32::from_rgb(0x16, 0x16, 0x1f),
                positive: Color32::from_rgb(0x4a, 0xde, 0x80),
                warning: Color32::from_rgb(0xfb, 0xbf, 0x24),
                danger: Color32::from_rgb(0xf8, 0x71, 0x71),
                info: Color32::from_rgb(0x60, 0xa5, 0xfa),
            },
            ThemeMode::Light => Self {
                dark: false,
                // Enhanced light theme with better contrast
                bg: Color32::from_rgb(0xff, 0xff, 0xf8),
                panel: Color32::from_rgb(0xfc, 0xfc, 0xfd),
                rail: Color32::from_rgb(0xee, 0xef, 0xf3),
                card: Color32::from_rgb(0xff, 0xff, 0xff),
                hover: Color32::from_rgb(0xee, 0xee, 0xf5),
                active: Color32::from_rgb(0xe0, 0xe0, 0xe7),
                border: Color32::from_rgb(0xde, 0xde, 0xe7),
                border_soft: Color32::from_rgb(0xe9, 0xee, 0xf0),
                text: Color32::from_rgb(0x26, 0x26, 0x2e),
                strong: Color32::from_rgb(0x11, 0x11, 0x16),
                muted: Color32::from_rgb(0x65, 0x65, 0x6f),
                faint: Color32::from_rgb(0x70, 0x70, 0x7e),
                accent,
                accent_soft: Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    20,
                ),
                selection: Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 40),
                code_bg: Color32::from_rgb(0xf0, 0xf0, 0xf5),
                quote_bg: Color32::from_rgb(0xf8, 0xf8, 0xfb),
                positive: Color32::from_rgb(0x15, 0x9f, 0x5a),
                warning: Color32::from_rgb(0xb4, 0x7c, 0x00),
                danger: Color32::from_rgb(0xd6, 0x3b, 0x3b),
                info: Color32::from_rgb(0x1d, 0x6f, 0xd0),
            },
        }
    }
}

pub fn proportional() -> FontFamily {
    FontFamily::Proportional
}

pub fn mono() -> FontFamily {
    FontFamily::Monospace
}

pub fn medium() -> FontFamily {
    FontFamily::Name(Arc::from("medium"))
}

pub fn semibold() -> FontFamily {
    FontFamily::Name(Arc::from("semibold"))
}

pub fn reading() -> FontFamily {
    FontFamily::Name(Arc::from("reading"))
}

pub fn font(size: f32, family: FontFamily) -> FontId {
    FontId::new(size, family)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "inter".to_owned(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Regular.ttf")),
    );
    fonts.font_data.insert(
        "inter-medium".to_owned(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Medium.ttf")),
    );
    fonts.font_data.insert(
        "inter-semibold".to_owned(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf")),
    );
    fonts.font_data.insert(
        "reading".to_owned(),
        FontData::from_static(include_bytes!(
            "../../../assets/fonts/SourceSerif4-Regular.ttf"
        )),
    );
    fonts.font_data.insert(
        "jetbrains".to_owned(),
        FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Regular.ttf"
        )),
    );

    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.insert(0, "inter".to_owned());
    }
    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.insert(0, "jetbrains".to_owned());
    }
    fonts.families.insert(
        FontFamily::Name(Arc::from("medium")),
        vec!["inter-medium".to_owned(), "inter".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name(Arc::from("semibold")),
        vec!["inter-semibold".to_owned(), "inter".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name(Arc::from("reading")),
        vec!["reading".to_owned(), "inter".to_owned()],
    );
    ctx.set_fonts(fonts);
}

pub fn build_style(palette: &Palette, font_size: f32) -> Style {
    let mut style = Style {
        visuals: visuals(palette),
        ..Style::default()
    };
    style.spacing.item_spacing = Vec2::new(12.0, 8.0); // Enhanced spacing
    style.spacing.button_padding = Vec2::new(12.0, 8.0);
    style.spacing.interact_size = Vec2::new(32.0, 28.0);
    style.spacing.slider_width = 160.0;
    style.spacing.combo_width = 160.0;
    style.spacing.indent = 20.0;
    style.spacing.scroll.bar_width = 12.0;
    style.spacing.scroll.floating = true;
    style.spacing.window_margin = Margin::same(20.0);
    style.spacing.menu_margin = Margin::same(8.0);
    style.animation_time = 0.18; // Slightly slower for more deliberate animation

    // Enhanced typography hierarchy
    style
        .text_styles
        .insert(TextStyle::Heading, font(28.0, semibold()));
    style
        .text_styles
        .insert(TextStyle::Body, font(font_size, proportional()));
    style.text_styles.insert(
        TextStyle::Monospace,
        font((font_size - 1.0).max(12.0), mono()),
    );
    style
        .text_styles
        .insert(TextStyle::Button, font(font_size, medium()));
    style.text_styles.insert(
        TextStyle::Small,
        font((font_size - 2.0).max(11.0), proportional()),
    );
    style
}

fn visuals(p: &Palette) -> Visuals {
    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = p.panel;
    v.window_fill = p.card;
    v.extreme_bg_color = p.code_bg;
    v.faint_bg_color = p.hover;
    v.code_bg_color = p.code_bg;
    v.window_stroke = Stroke::new(1.5_f32, p.border); // Thicker borders
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(10.0);
    v.window_shadow = Shadow {
        offset: Vec2::new(0.0, 12.0), // More prominent shadow
        blur: 40.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if p.dark { 140 } else { 50 }),
    };
    v.popup_shadow = v.window_shadow;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(2.0_f32, p.accent); // More prominent selection
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.striped = false;
    v.override_text_color = Some(p.text);
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.5_f32, p.text);
    v.widgets.noninteractive.rounding = Rounding::same(8.0); // More rounded

    v.widgets.inactive.bg_fill = p.hover;
    v.widgets.inactive.weak_bg_fill = p.hover;
    v.widgets.inactive.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, p.text);
    v.widgets.inactive.rounding = Rounding::same(8.0);

    v.widgets.hovered.bg_fill = p.active;
    v.widgets.hovered.weak_bg_fill = p.active;
    v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, p.strong);
    v.widgets.hovered.rounding = Rounding::same(8.0);

    v.widgets.active.bg_fill = p.active;
    v.widgets.active.weak_bg_fill = p.active;
    v.widgets.active.bg_stroke = Stroke::new(2.0_f32, p.accent); // More prominent active state
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, p.strong);
    v.widgets.active.rounding = Rounding::same(8.0);

    v.widgets.open.bg_fill = p.active;
    v.widgets.open.weak_bg_fill = p.active;
    v.widgets.open.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.open.fg_stroke = Stroke::new(1.5_f32, p.strong);
    v.widgets.open.rounding = Rounding::same(8.0);

    v
}

pub fn apply(ctx: &egui::Context, settings: &Settings) {
    let palette = Palette::new(settings.theme, settings.accent);
    ctx.set_style(build_style(&palette, settings.font_size));
}

#[cfg(test)]
mod tests {
    use super::Palette;
    use egui::Color32;
    use nexus_storage::settings::ThemeMode;

    fn channel(c: u8) -> f32 {
        let c = c as f32 / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Color32) -> f32 {
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// WCAG AA for normal-size text.
    fn assert_aa(label: &str, fg: Color32, bg: Color32) {
        let ratio = contrast(fg, bg);
        assert!(
            ratio >= 4.5,
            "{label}: contraste {ratio:.2}:1 abaixo do mínimo AA de 4.5:1"
        );
    }

    #[test]
    fn dark_theme_text_is_readable() {
        let p = Palette::new(ThemeMode::Dark, 0);
        assert_aa("text/bg", p.text, p.bg);
        assert_aa("text/panel", p.text, p.panel);
        assert_aa("text/card", p.text, p.card);
        assert_aa("muted/panel", p.muted, p.panel);
        assert_aa("faint/panel", p.faint, p.panel);
    }

    #[test]
    fn light_theme_text_is_readable() {
        let p = Palette::new(ThemeMode::Light, 0);
        assert_aa("text/bg", p.text, p.bg);
        assert_aa("text/panel", p.text, p.panel);
        assert_aa("text/card", p.text, p.card);
        assert_aa("muted/panel", p.muted, p.panel);
        assert_aa("faint/panel", p.faint, p.panel);
    }
}
