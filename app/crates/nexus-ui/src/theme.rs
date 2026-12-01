use egui::{
    Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, Rounding, Shadow, Stroke,
    Style, TextStyle, Vec2, Visuals,
};
use nexus_storage::settings::{Settings, ThemeMode};
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, OnceLock,
};

pub const ACCENTS: [(&str, Color32); 4] = [
    ("Violeta", Color32::from_rgb(0x79, 0x65, 0xf5)),
    ("Azul", Color32::from_rgb(0x5b, 0x9d, 0xff)),
    ("Verde-água", Color32::from_rgb(0x2d, 0xd4, 0xbf)),
    ("Rosa", Color32::from_rgb(0xf4, 0x72, 0xb6)),
];

/// Design tokens (ETAPA 11) — paleta de referência do NEXUS.
pub mod tokens {
    use egui::Color32;
    pub const PRIMARY: Color32 = Color32::from_rgb(0x79, 0x65, 0xf5);
    pub const PRIMARY_LIGHT: Color32 = Color32::from_rgb(0xee, 0xe9, 0xff);
    pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(0x6b, 0x56, 0xe8);
    pub const BACKGROUND: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
    pub const SURFACE: Color32 = Color32::from_rgb(0xf8, 0xf7, 0xf2);
    pub const CANVAS: Color32 = Color32::from_rgb(0xfa, 0xf7, 0xef);
    pub const BORDER: Color32 = Color32::from_rgb(0xe9, 0xe4, 0xd9);
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0x28, 0x25, 0x22);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x6b, 0x66, 0x60);
    /// Reference muted is `#77736D`; darkened two steps so fine print still
    /// clears 4.5:1 on both `SURFACE` and `CANVAS`.
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x6e, 0x69, 0x64);
    pub const SUCCESS: Color32 = Color32::from_rgb(0x24, 0x9b, 0x67);
    pub const WARNING: Color32 = Color32::from_rgb(0xd6, 0x9a, 0x39);
    pub const ERROR: Color32 = Color32::from_rgb(0xd8, 0x5d, 0x5d);

    // Dark counterparts, so both themes come from the same token table.
    pub const DARK_BG: Color32 = Color32::from_rgb(0x10, 0x10, 0x13);
    pub const DARK_PANEL: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x23);
    pub const DARK_RAIL: Color32 = Color32::from_rgb(0x0f, 0x0f, 0x17);
    pub const DARK_CARD: Color32 = Color32::from_rgb(0x20, 0x20, 0x27);
    pub const DARK_HOVER: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2f);
    pub const DARK_ACTIVE: Color32 = Color32::from_rgb(0x34, 0x34, 0x40);
    pub const DARK_BORDER: Color32 = Color32::from_rgb(0x2e, 0x2e, 0x38);
    pub const DARK_BORDER_SOFT: Color32 = Color32::from_rgb(0x23, 0x23, 0x29);
    pub const DARK_TEXT: Color32 = Color32::from_rgb(0xee, 0xee, 0xf2);
    pub const DARK_TEXT_SECONDARY: Color32 = Color32::from_rgb(0x9c, 0x9c, 0xaa);
    pub const DARK_TEXT_MUTED: Color32 = Color32::from_rgb(0x87, 0x87, 0x9a);
    pub const DARK_CODE_BG: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0f);
    pub const DARK_QUOTE_BG: Color32 = Color32::from_rgb(0x16, 0x16, 0x1f);
    pub const DARK_SUCCESS: Color32 = Color32::from_rgb(0x4a, 0xde, 0x80);
    pub const DARK_WARNING: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);
    pub const DARK_ERROR: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);
    pub const DARK_INFO: Color32 = Color32::from_rgb(0x60, 0xa5, 0xfa);
}

/// Spacing scale — every value is a multiple of 4 (ETAPA 11 design system).
pub mod spacing {
    pub const XXS: f32 = 4.0;
    pub const XS: f32 = 8.0;
    pub const SM: f32 = 12.0;
    pub const MD: f32 = 16.0;
    pub const LG: f32 = 20.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
}

/// Shared corner radii — used by both theme visuals and custom widgets.
pub mod radius {
    pub const SM: f32 = 4.0;
    pub const MD: f32 = 6.0;
    pub const LG: f32 = 8.0;
    pub const XL: f32 = 12.0;
    pub const PILL: f32 = 999.0;
}

/// Transition durations (seconds). Reduced motion sets the egui animation
/// time to zero, which every micro-interaction in the app inherits.
pub mod motion {
    pub const NORMAL: f32 = 0.18;
    pub const SLOW: f32 = 0.28;
    pub const INDETERMINATE_PERIOD: f64 = 1.2;
}

/// Window widths at which the shell sheds its secondary panels / labels.
pub const SIDEBAR_BREAKPOINT: f32 = 700.0;
pub const RIGHT_BREAKPOINT: f32 = 900.0;
pub const COMPACT_BREAKPOINT: f32 = 700.0;

/// True when the window is too narrow to show both side panels comfortably.
/// Compact mode is a presentation concern only: no command or data changes.
pub fn compact_mode(ctx: &egui::Context) -> bool {
    ctx.screen_rect().width() < RIGHT_BREAKPOINT
}

/// Minimum WCAG AA contrast for normal-size text.
const AA_TEXT_CONTRAST: f32 = 4.5;

fn srgb_channel(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.039_28 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(c: Color32) -> f32 {
    0.2126 * srgb_channel(c.r()) + 0.7152 * srgb_channel(c.g()) + 0.0722 * srgb_channel(c.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let c = |a: u8, b: u8| -> u8 {
        ((a as f32 + (b as f32 - a as f32) * t).round() as i32).clamp(0, 255) as u8
    };
    Color32::from_rgb(
        c(from.r(), to.r()),
        c(from.g(), to.g()),
        c(from.b(), to.b()),
    )
}

/// Ink that is legible on a filled button, computed from the actual fill.
fn readable_on(fill: Color32) -> Color32 {
    let dark = Color32::from_rgb(0x0a, 0x0a, 0x0e);
    let light = Color32::WHITE;
    let (ink, target) = if contrast(dark, fill) >= contrast(light, fill) {
        (dark, Color32::BLACK)
    } else {
        (light, Color32::WHITE)
    };
    for step in 0..=40 {
        let candidate = mix(ink, target, step as f32 / 40.0);
        if contrast(candidate, fill) >= AA_TEXT_CONTRAST {
            return candidate;
        }
    }
    target
}

/// Accent-coloured *text* needs more punch than an accent fill: on light
/// themes it is darkened towards black, on dark themes lightened towards white
/// until it clears AA on every surface it is drawn on.
fn readable_text(accent: Color32, surfaces: &[Color32], dark_theme: bool) -> Color32 {
    let target = if dark_theme {
        Color32::WHITE
    } else {
        Color32::BLACK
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
    /// Accent used for fills (buttons, indicators, progress).
    pub accent: Color32,
    /// Legible ink on top of `accent` and `danger` fills.
    pub on_accent: Color32,
    pub on_danger: Color32,
    /// Accent adjusted for use as text / icon colour on the theme surfaces.
    pub accent_text: Color32,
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
        let on_accent = readable_on(accent);
        let mut palette = match mode {
            ThemeMode::Dark => Self {
                dark: true,
                // Same token table as light, dark column (no visual change).
                bg: tokens::DARK_BG,
                panel: tokens::DARK_PANEL,
                rail: tokens::DARK_RAIL,
                card: tokens::DARK_CARD,
                hover: tokens::DARK_HOVER,
                active: tokens::DARK_ACTIVE,
                border: tokens::DARK_BORDER,
                border_soft: tokens::DARK_BORDER_SOFT,
                text: tokens::DARK_TEXT,
                strong: Color32::WHITE,
                muted: tokens::DARK_TEXT_SECONDARY,
                faint: tokens::DARK_TEXT_MUTED,
                accent,
                on_accent,
                on_danger: Color32::WHITE,
                accent_text: accent,
                accent_soft: Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    26,
                ),
                selection: Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 62),
                code_bg: tokens::DARK_CODE_BG,
                quote_bg: tokens::DARK_QUOTE_BG,
                positive: tokens::DARK_SUCCESS,
                warning: tokens::DARK_WARNING,
                danger: tokens::DARK_ERROR,
                info: tokens::DARK_INFO,
            },
            ThemeMode::Light => Self {
                dark: false,
                // Tokens ETAPA 11 (paleta de referência)
                bg: tokens::BACKGROUND,
                panel: tokens::SURFACE,
                rail: tokens::SURFACE,
                card: tokens::BACKGROUND,
                hover: tokens::PRIMARY_LIGHT,
                active: tokens::PRIMARY_LIGHT,
                border: tokens::BORDER,
                border_soft: tokens::BORDER,
                text: tokens::TEXT_PRIMARY,
                strong: tokens::TEXT_PRIMARY,
                muted: tokens::TEXT_SECONDARY,
                faint: tokens::TEXT_MUTED,
                accent,
                on_accent,
                on_danger: Color32::WHITE,
                accent_text: accent,
                // Reference primary-soft is the solid `#EEE9FF` tile used by
                // the palette selection and tag chips.
                accent_soft: tokens::PRIMARY_LIGHT,
                selection: Color32::from_rgba_unmultiplied(
                    tokens::PRIMARY.r(),
                    tokens::PRIMARY.g(),
                    tokens::PRIMARY.b(),
                    40,
                ),
                code_bg: tokens::SURFACE,
                quote_bg: tokens::PRIMARY_LIGHT,
                positive: tokens::SUCCESS,
                warning: tokens::WARNING,
                danger: tokens::ERROR,
                info: tokens::PRIMARY,
            },
        };
        palette.on_danger = readable_on(palette.danger);
        let mut accent_surfaces = vec![palette.bg, palette.panel, palette.card, palette.rail];
        // Light accent chips and selected rows paint accent text on the solid
        // `primary-soft` tile; dark mode keeps a translucent accent_soft, so
        // its base surface is the dark background already in the list.
        if !palette.dark {
            accent_surfaces.push(palette.accent_soft);
        }
        palette.accent_text = readable_text(accent, &accent_surfaces, palette.dark);
        palette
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

/// Named font sizes, expressed in unscaled points. Every size ends up in
/// [`font`], so [`set_font_scale`] scales headings, reader text and labels alike.
/// Scale from the visual report: micro 10–11, caption 11–12, body 14–15,
/// subtitle 16–18, H2 22–24, H1 36–40 (the reader heading owns H1/H2).
pub mod font_size {
    pub const TINY: f32 = 10.0;
    pub const MICRO: f32 = 11.0;
    pub const SMALL: f32 = 11.0;
    pub const CAPTION: f32 = 12.0;
    pub const LABEL: f32 = 12.0;
    pub const BUTTON: f32 = 13.0;
    pub const BODY: f32 = 14.0;
    pub const SUBTITLE: f32 = 17.0;
    pub const TITLE: f32 = 18.0;
    pub const HEADING: f32 = 22.0;
    pub const DISPLAY: f32 = 30.0;
    pub const HERO: f32 = 40.0;
}

static FONT_SCALE_BITS: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());

/// Global multiplier applied by [`font`] to every named size.
/// Call when the font-scale setting changes; values are clamped to 0.5–2.5.
pub fn set_font_scale(scale: f32) {
    let scale = if scale.is_finite() {
        scale.clamp(0.5, 2.5)
    } else {
        1.0
    };
    FONT_SCALE_BITS.store(scale.to_bits(), Ordering::Relaxed);
}

pub fn font_scale() -> f32 {
    f32::from_bits(FONT_SCALE_BITS.load(Ordering::Relaxed))
}

pub fn font(size: f32, family: FontFamily) -> FontId {
    FontId::new((size * font_scale()).max(6.0), family)
}

/// Values of `NEXUS_REDUCED_MOTION` that count as an explicit opt-in.
fn env_override_says_reduced(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
const MOTION_PROBE_BUDGET: std::time::Duration = std::time::Duration::from_millis(150);

/// Run a desktop-settings helper with a *shared* deadline, so a slow or
/// broken helper can never hold up startup for long. The helper runs on a
/// detached thread: if it outlives the deadline the result is simply dropped.
/// Everything here is best-effort — errors and timeouts mean "no preference".
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn probe_stdout(program: &str, args: &[&str], deadline: std::time::Instant) -> Option<Vec<u8>> {
    let program = program.to_owned();
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let remaining = deadline.checked_duration_since(std::time::Instant::now())?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("nexus-motion-probe".to_owned())
        .spawn(move || {
            let mut command = std::process::Command::new(&program);
            command
                .args(&args)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            // The receiver is dropped on timeout; ignore the send error.
            let _ = tx.send(command.output());
        })
        .ok()?;
    match rx.recv_timeout(remaining) {
        Ok(Ok(output)) if output.status.success() => Some(output.stdout),
        _ => None,
    }
}

/// Parse the `[KDE]` section of a `kdeglobals` file. Factored out so the
/// parser can be unit-tested without touching env vars or the filesystem.
#[cfg(any(test, target_os = "linux"))]
fn kde_globals_text_disables_animations(text: &str) -> bool {
    let mut in_kde_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_kde_section = line.eq_ignore_ascii_case("[KDE]");
            continue;
        }
        if !in_kde_section {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim().eq_ignore_ascii_case("AnimationDuration") && value.trim() == "0" {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn kde_globals_disables_animations() -> bool {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|path| std::path::Path::new(path).is_absolute())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
        });
    let Some(dir) = dir else {
        return false;
    };
    match std::fs::read_to_string(dir.join("kdeglobals")) {
        Ok(text) => kde_globals_text_disables_animations(&text),
        Err(_) => false,
    }
}

#[cfg(target_os = "linux")]
fn desktop_prefers_reduced_motion() -> bool {
    let deadline = std::time::Instant::now() + MOTION_PROBE_BUDGET;

    // GNOME / GTK: the same switch apps use for "reduce animation".
    if let Some(output) = probe_stdout(
        "gsettings",
        &["get", "org.gnome.desktop.interface", "enable-animations"],
        deadline,
    ) {
        if output.trim_ascii() == b"false" {
            return true;
        }
    }

    // KDE Plasma: AnimationDuration=0 under [KDE] disables animations.
    // kreadconfig6 covers Plasma 6, kreadconfig5 older setups; reading the
    // config file directly is a no-spawn fallback when neither is installed.
    for tool in ["kreadconfig6", "kreadconfig5"] {
        if let Some(output) = probe_stdout(
            tool,
            &["--group", "KDE", "--key", "AnimationDuration"],
            deadline,
        ) {
            if output.trim_ascii() == b"0" {
                return true;
            }
        }
    }
    if kde_globals_disables_animations() {
        return true;
    }

    // XFCE is deliberately not probed: there is no single stable
    // reduced-motion key (animations are spread across xfwm4, xfce4-panel,
    // ...), so querying xfconf would spawn several processes for little
    // value. XFCE users can set NEXUS_REDUCED_MOTION=1 instead.

    false
}

#[cfg(target_os = "macos")]
fn desktop_prefers_reduced_motion() -> bool {
    // NSWorkspace.shared.accessibilityDisplayShouldReduceMotion needs ObjC;
    // the `defaults` CLI exposes the same global preference without deps.
    let deadline = std::time::Instant::now() + MOTION_PROBE_BUDGET;
    match probe_stdout("defaults", &["read", "-g", "AppleReduceMotion"], deadline) {
        Some(output) => output.trim_ascii() == b"1",
        None => false,
    }
}

#[cfg(target_os = "windows")]
fn desktop_prefers_reduced_motion() -> bool {
    // MinAnimate = 0 in the WindowMetrics registry key means "no animation".
    let deadline = std::time::Instant::now() + MOTION_PROBE_BUDGET;
    let Some(output) = probe_stdout(
        "reg",
        &[
            "query",
            r"HKCU\Control Panel\Desktop\WindowMetrics",
            "/v",
            "MinAnimate",
        ],
        deadline,
    ) else {
        return false;
    };
    // Typical line: `    MinAnimate    REG_SZ    0`.
    let text = String::from_utf8_lossy(&output);
    text.lines().any(|line| {
        let mut fields = line.split_whitespace();
        let is_min_animate = fields
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("MinAnimate"));
        let _kind = fields.next();
        is_min_animate && fields.next().is_some_and(|value| value == "0")
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn desktop_prefers_reduced_motion() -> bool {
    false
}

/// egui 0.29 has no accessibility event for reduced motion, so honour an
/// explicit override first and then ask the desktop environment once.
fn prefers_reduced_motion() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| {
        // The override wins and avoids spawning anything at all.
        if let Ok(value) = std::env::var("NEXUS_REDUCED_MOTION") {
            if env_override_says_reduced(&value) {
                return true;
            }
        }
        desktop_prefers_reduced_motion()
    })
}

/// Disable egui transitions when the system asks for reduced motion.
/// Safe to call every frame: the system query is cached.
pub fn apply_reduced_motion(ctx: &egui::Context) {
    if prefers_reduced_motion() {
        ctx.style_mut(|style| style.animation_time = 0.0);
    }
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
    style.spacing.item_spacing = Vec2::new(spacing::SM, spacing::XS);
    style.spacing.button_padding = Vec2::new(spacing::SM, spacing::XS);
    style.spacing.interact_size = Vec2::new(spacing::XXL, 28.0);
    style.spacing.slider_width = 40.0 * spacing::XXS;
    style.spacing.combo_width = 40.0 * spacing::XXS;
    style.spacing.indent = spacing::LG;
    style.spacing.scroll.bar_width = spacing::SM;
    style.spacing.scroll.floating = true;
    style.spacing.window_margin = Margin::same(spacing::LG);
    style.spacing.menu_margin = Margin::same(spacing::XS);
    style.animation_time = motion::NORMAL;

    // Enhanced typography hierarchy
    style
        .text_styles
        .insert(TextStyle::Heading, font(font_size::DISPLAY, semibold()));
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
    v.window_rounding = Rounding::same(radius::XL);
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
    v.hyperlink_color = p.accent_text;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.striped = false;
    v.override_text_color = Some(p.text);
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.5_f32, p.text);
    v.widgets.noninteractive.rounding = Rounding::same(radius::LG); // More rounded

    v.widgets.inactive.bg_fill = p.hover;
    v.widgets.inactive.weak_bg_fill = p.hover;
    v.widgets.inactive.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, p.text);
    v.widgets.inactive.rounding = Rounding::same(radius::LG);

    v.widgets.hovered.bg_fill = p.active;
    // Transparent-fill buttons (ghost buttons) use weak_bg_fill: keep it in
    // sync with the custom icon buttons' hover fill.
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, p.strong);
    v.widgets.hovered.rounding = Rounding::same(radius::LG);

    v.widgets.active.bg_fill = p.active;
    v.widgets.active.weak_bg_fill = p.active;
    v.widgets.active.bg_stroke = Stroke::new(2.0_f32, p.accent); // More prominent active state
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, p.strong);
    v.widgets.active.rounding = Rounding::same(radius::LG);

    v.widgets.open.bg_fill = p.active;
    v.widgets.open.weak_bg_fill = p.hover;
    v.widgets.open.bg_stroke = Stroke::new(1.5_f32, p.border);
    v.widgets.open.fg_stroke = Stroke::new(1.5_f32, p.strong);
    v.widgets.open.rounding = Rounding::same(radius::LG);

    v
}

pub fn apply(ctx: &egui::Context, settings: &Settings) {
    let palette = Palette::new(settings.theme, settings.accent);
    // `settings.font_size` is already the desired body size: divide out the
    // global scale here so it is not applied twice when app.rs mirrors the
    // setting through set_font_scale().
    ctx.set_style(build_style(&palette, settings.font_size / font_scale()));
    apply_reduced_motion(ctx);
}

#[cfg(test)]
mod tests {
    use super::kde_globals_text_disables_animations;
    use super::{
        contrast, env_override_says_reduced, font, font_scale, set_font_scale, spacing, tokens,
        Palette, ACCENTS,
    };
    use egui::{Color32, FontFamily};
    use nexus_storage::settings::ThemeMode;

    /// WCAG AA for normal-size text.
    fn assert_aa(label: &str, fg: Color32, bg: Color32) {
        let ratio = contrast(fg, bg);
        assert!(
            ratio >= 4.5,
            "{label}: contraste {ratio:.2}:1 abaixo do mínimo AA de 4.5:1"
        );
    }

    /// Every accent × theme must keep body text, accent text and button ink
    /// readable on the surfaces the app actually paints.
    fn check_theme(mode: ThemeMode) {
        for (idx, (name, _)) in ACCENTS.iter().enumerate() {
            let p = Palette::new(mode, idx);
            let theme = if p.dark { "dark" } else { "light" };
            for surface in [p.bg, p.panel, p.card, p.rail] {
                assert_aa(&format!("{theme}/{name} text"), p.text, surface);
                assert_aa(
                    &format!("{theme}/{name} accent_text"),
                    p.accent_text,
                    surface,
                );
            }
            if !p.dark {
                assert_aa(
                    &format!("{theme}/{name} accent_text on soft"),
                    p.accent_text,
                    p.accent_soft,
                );
            }
            assert_aa(&format!("{theme}/{name} muted"), p.muted, p.panel);
            assert_aa(&format!("{theme}/{name} faint"), p.faint, p.panel);
            assert_aa(&format!("{theme}/{name} on_accent"), p.on_accent, p.accent);
            assert_aa(&format!("{theme}/{name} on_danger"), p.on_danger, p.danger);
        }
    }

    #[test]
    fn dark_theme_text_is_readable() {
        check_theme(ThemeMode::Dark);
    }

    #[test]
    fn light_theme_text_is_readable() {
        check_theme(ThemeMode::Light);
    }

    #[test]
    fn font_scale_applies_to_every_font_id() {
        set_font_scale(1.5);
        assert!((font_scale() - 1.5).abs() < f32::EPSILON);
        assert!((font(20.0, FontFamily::Proportional).size - 30.0).abs() < 0.01);
        set_font_scale(1.0);
        assert!((font(20.0, FontFamily::Proportional).size - 20.0).abs() < 0.01);
    }

    /// The env override is parsed before any desktop probe, so these cases
    /// must not depend on the host's desktop environment.
    #[test]
    fn reduced_motion_env_override_parsing() {
        for value in ["1", "true", "TRUE", " Yes ", "on", "ON", "yes"] {
            assert!(env_override_says_reduced(value), "{value:?} should opt in");
        }
        for value in [
            "0", "false", "no", "off", "", "   ", "maybe", "2", "enabled",
        ] {
            assert!(
                !env_override_says_reduced(value),
                "{value:?} should not opt in"
            );
        }
    }

    #[test]
    fn spacing_tokens_are_multiples_of_four() {
        for value in [
            spacing::XXS,
            spacing::XS,
            spacing::SM,
            spacing::MD,
            spacing::LG,
            spacing::XL,
            spacing::XXL,
        ] {
            assert_eq!(value % 4.0, 0.0, "spacing {value} must be a multiple of 4");
        }
    }

    #[test]
    fn dark_tokens_are_used_by_the_dark_palette() {
        let p = Palette::new(ThemeMode::Dark, 0);
        for (label, actual, token) in [
            ("bg", p.bg, tokens::DARK_BG),
            ("panel", p.panel, tokens::DARK_PANEL),
            ("rail", p.rail, tokens::DARK_RAIL),
            ("card", p.card, tokens::DARK_CARD),
            ("hover", p.hover, tokens::DARK_HOVER),
            ("active", p.active, tokens::DARK_ACTIVE),
            ("border", p.border, tokens::DARK_BORDER),
            ("border_soft", p.border_soft, tokens::DARK_BORDER_SOFT),
            ("text", p.text, tokens::DARK_TEXT),
            ("muted", p.muted, tokens::DARK_TEXT_SECONDARY),
            ("faint", p.faint, tokens::DARK_TEXT_MUTED),
            ("code_bg", p.code_bg, tokens::DARK_CODE_BG),
            ("quote_bg", p.quote_bg, tokens::DARK_QUOTE_BG),
            ("positive", p.positive, tokens::DARK_SUCCESS),
            ("warning", p.warning, tokens::DARK_WARNING),
            ("danger", p.danger, tokens::DARK_ERROR),
            ("info", p.info, tokens::DARK_INFO),
        ] {
            assert_eq!(actual, token, "{label} must come from the dark token table");
        }
    }

    #[test]
    fn kde_globals_animation_duration_parsing() {
        let with_zero = "[General]\nfoo=bar\n\n[KDE]\nAnimationDuration=0\n";
        assert!(kde_globals_text_disables_animations(with_zero));

        // Case/whitespace tolerance and comments.
        let messy = "[kde]\n# comment\n  animationduration = 0  \n";
        assert!(kde_globals_text_disables_animations(messy));

        // Non-zero, missing key, or a value in another section must not opt in.
        for text in [
            "[KDE]\nAnimationDuration=200\n",
            "[KDE]\nAnimationDuration=\n",
            "[General]\nAnimationDuration=0\n",
            "",
        ] {
            assert!(
                !kde_globals_text_disables_animations(text),
                "{text:?} should not opt in"
            );
        }
    }
}
