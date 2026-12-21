//! Adapter único (§3): `HighlightSpan` do `nexus-core` → runs do GPUI.
//!
//! A tabela de conversão mora aqui (o serviço é token-agnóstico): cores e
//! pesos vêm dos tokens do tema; o mapeamento de cor segue o do editor egui
//! (`nexus-ui/src/ui/editor.rs::highlight_format`), com peso/itálico/família
//! mono resolvidos pelo GPUI.

use crate::editor::code_highlight::{color_for, Token};
use crate::theme::{Theme, FONT_MONO, FONT_SANS, FONT_SERIF};
use gpui::{px, Font, FontWeight, Hsla, StrikethroughStyle, TextRun, UnderlineStyle};
use nexus_core::markdown::{HighlightKind, HighlightSpan};
use std::collections::BTreeSet;
use std::ops::Range;

/// Estilo resolvido para um segmento cujos spans ativos são `kinds`.
#[derive(Clone, Debug)]
struct SegmentStyle {
    color: Hsla,
    background: Option<Hsla>,
    font: Font,
    underline: Option<UnderlineStyle>,
    strikethrough: Option<StrikethroughStyle>,
}

fn kind_bit(kind: HighlightKind) -> u16 {
    match kind {
        HighlightKind::Plain => 1 << 0,
        HighlightKind::Heading => 1 << 1,
        HighlightKind::Bold => 1 << 2,
        HighlightKind::Italic => 1 << 3,
        HighlightKind::Code => 1 << 4,
        HighlightKind::WikiLink => 1 << 5,
        HighlightKind::Link => 1 << 6,
        HighlightKind::Tag => 1 << 7,
        HighlightKind::Task => 1 << 8,
        HighlightKind::Quote => 1 << 9,
        HighlightKind::Strikethrough => 1 << 10,
        HighlightKind::Highlight => 1 << 11,
        HighlightKind::Comment => 1 << 12,
        HighlightKind::Footnote => 1 << 13,
        HighlightKind::Math => 1 << 14,
        HighlightKind::CalloutTitle => 1 << 15,
    }
}

fn style_for(kinds: u16, theme: &Theme, marked: bool) -> SegmentStyle {
    let has = |k: HighlightKind| kinds & kind_bit(k) != 0;
    let mut color = theme.text;
    let mut background = None;
    let mut bold = false;
    let mut semibold = false;
    let mut italic = false;
    let mut mono = false;
    let mut serif = false;
    let mut strikethrough = None;
    let mut underline_color = None;

    if has(HighlightKind::Heading) {
        color = theme.accent_text;
        semibold = true;
    }
    if has(HighlightKind::Bold) {
        if !has(HighlightKind::Heading) {
            color = theme.strong;
        }
        bold = true;
    }
    if has(HighlightKind::Italic) {
        italic = true;
    }
    if has(HighlightKind::Code) {
        color = theme.info;
        background = Some(theme.code_bg);
        mono = true;
    }
    if has(HighlightKind::WikiLink) || has(HighlightKind::Link) {
        color = theme.accent_text;
        underline_color = Some(theme.accent);
    }
    if has(HighlightKind::Tag) {
        color = theme.warning;
    }
    if has(HighlightKind::Task) {
        color = theme.positive;
    }
    if has(HighlightKind::Quote) {
        color = theme.muted;
        background = Some(theme.quote_bg);
    }
    if has(HighlightKind::Strikethrough) {
        strikethrough = Some(StrikethroughStyle {
            thickness: px(1.0),
            color: None,
        });
    }
    if has(HighlightKind::Highlight) {
        // `==…==`: fundo âmbar translúcido do tema (a cor do emoji
        // `==🔴…==` é aceita na sintaxe e ignorada no MVP).
        let mut bg = theme.warning;
        bg.a *= 0.35;
        background = Some(bg);
    }
    if has(HighlightKind::Comment) {
        color = theme.faint;
        italic = true;
    }
    if has(HighlightKind::Footnote) {
        color = theme.accent_text;
        semibold = true;
    }
    if has(HighlightKind::Math) {
        color = theme.info;
        background = Some(theme.code_bg);
        serif = true;
    }
    if has(HighlightKind::CalloutTitle) {
        // Título na edição: semibold forte; na leitura quem pinta por
        // tipo é o estilo de bloco do mod.rs (cor do callout).
        color = theme.strong;
        semibold = true;
    }
    if marked {
        // Composição IME: sublinhado no texto (padrão do exemplo do GPUI).
        underline_color = Some(color);
    }

    let mut font = gpui::font(if mono {
        FONT_MONO
    } else if serif {
        FONT_SERIF
    } else {
        FONT_SANS
    });
    if bold {
        font.weight = FontWeight::BOLD;
    } else if semibold {
        font.weight = FontWeight::SEMIBOLD;
    }
    if italic {
        font = font.italic();
    }
    let underline = underline_color.map(|c| UnderlineStyle {
        color: Some(c),
        thickness: px(1.0),
        wavy: false,
    });

    SegmentStyle {
        color,
        background,
        font,
        underline,
        strikethrough,
    }
}

/// Runs para UMA linha lógica já sem `\n`/`\r` final.
///
/// `line_start` é o byte inicial da linha no texto-fonte; os spans são
/// absolutos (bytes do texto todo). `marked` é a faixa IME absoluta, se houver.
/// `code_tokens` são os tokens ABSOLUTOS da cerca que cobre a linha (vazio
/// fora de cercas): dentro da cerca, a cor do segmento vem do token
/// (keyword/string/comment/number do `code_highlight`), mantendo mono+fundo.
pub fn runs_for_line(
    line_start: usize,
    line_len: usize,
    spans: &[HighlightSpan],
    marked: Option<Range<usize>>,
    theme: &Theme,
    code_tokens: &[Token],
) -> Vec<TextRun> {
    let line_end = line_start + line_len;
    let mut cuts: BTreeSet<usize> = BTreeSet::from([0, line_len]);
    for span in spans {
        let s = span.byte_range.start;
        let e = span.byte_range.end;
        if e <= line_start || s >= line_end {
            continue;
        }
        cuts.insert(s.saturating_sub(line_start).min(line_len));
        cuts.insert(e.saturating_sub(line_start).min(line_len));
    }
    for token in code_tokens {
        let s = token.range.start;
        let e = token.range.end;
        if e <= line_start || s >= line_end {
            continue;
        }
        cuts.insert(s.saturating_sub(line_start).min(line_len));
        cuts.insert(e.saturating_sub(line_start).min(line_len));
    }
    if let Some(m) = &marked {
        if m.end > line_start && m.start < line_end {
            cuts.insert(m.start.saturating_sub(line_start).min(line_len));
            cuts.insert(m.end.saturating_sub(line_start).min(line_len));
        }
    }

    let mut runs = Vec::new();
    let sorted: Vec<usize> = cuts.into_iter().collect();
    for pair in sorted.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a >= b {
            continue;
        }
        let abs = line_start + a..line_start + b;
        let mut kinds: u16 = 0;
        for span in spans {
            if span.byte_range.start < abs.end && span.byte_range.end > abs.start {
                kinds |= kind_bit(span.kind);
            }
        }
        let is_marked = marked
            .as_ref()
            .is_some_and(|m| m.start < abs.end && m.end > abs.start);
        let mut style = style_for(kinds, theme, is_marked);
        // Dentro de cerca tokenizada: cor por token (fatia 8), mono+fundo
        // garantidos mesmo se o segmento não trouxer o kind Code.
        if let Some(token) = code_tokens
            .iter()
            .find(|t| t.range.start < abs.end && t.range.end > abs.start)
        {
            style.color = color_for(token.kind, theme);
            style.font.family = FONT_MONO.into();
            if style.background.is_none() {
                style.background = Some(theme.code_bg);
            }
        }
        runs.push(TextRun {
            len: b - a,
            font: style.font,
            color: style.color,
            background_color: style.background,
            underline: style.underline,
            strikethrough: style.strikethrough,
        });
    }
    if runs.is_empty() && line_len > 0 {
        runs.push(TextRun {
            len: line_len,
            font: gpui::font(FONT_SANS),
            color: theme.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    runs
}

/// Runs da linha JÁ PROJETADA (leitura limpa, F4): reaproveita o estilo de
/// cada run da fonte, cortando os trechos escondidos. A soma dos `len`
/// é o comprimento do display — é o que o shaping precisa para moldar o
/// texto projetado com os mesmos estilos do modo edição.
pub fn runs_for_clean_line(
    clean: &crate::editor::read_clean::CleanLine,
    source_runs: &[TextRun],
    theme: &Theme,
) -> Vec<TextRun> {
    let visible = clean.visible_ranges();
    let mut out: Vec<TextRun> = Vec::new();
    let mut src_off = 0usize;
    for run in source_runs {
        let run_start = src_off;
        let run_end = src_off + run.len;
        src_off = run_end;
        for vr in &visible {
            let s = run_start.max(vr.start);
            let e = run_end.min(vr.end);
            if s < e {
                out.push(TextRun {
                    len: e - s,
                    ..run.clone()
                });
            }
        }
    }
    if out.is_empty() && !clean.display.is_empty() {
        out.push(TextRun {
            len: clean.display.len(),
            font: gpui::font(FONT_SANS),
            color: theme.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    out
}

/// F-07: se `byte` cai sobre o checkbox de uma linha de tarefa `- [ ]`/`- [x]`,
/// devolve (range do caractere interno, novo valor). Só o miolo `[ ]` conta
/// como alvo — clicar no texto da tarefa só posiciona o cursor.
pub fn task_toggle_at(
    text: &str,
    spans: &[HighlightSpan],
    byte: usize,
) -> Option<(Range<usize>, &'static str)> {
    for span in spans.iter().filter(|s| s.kind == HighlightKind::Task) {
        if byte < span.byte_range.start || byte >= span.byte_range.end {
            continue;
        }
        let slice = &text[span.byte_range.clone()];
        let open = slice.find('[')?;
        let close_rel = slice[open..].find(']')?;
        let open_abs = span.byte_range.start + open;
        let close_abs = open_abs + close_rel;
        if byte < open_abs || byte > close_abs {
            return None;
        }
        let inner = open_abs + 1;
        let current = *text.as_bytes().get(inner)?;
        let next = match current {
            b' ' => "x",
            b'x' | b'X' => " ",
            _ => return None,
        };
        return Some((inner..inner + 1, next));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(kind: HighlightKind, range: Range<usize>) -> HighlightSpan {
        HighlightSpan {
            kind,
            byte_range: range,
        }
    }

    #[test]
    fn runs_cover_line_and_split_at_spans() {
        let theme = Theme::dark();
        let spans = vec![
            span(HighlightKind::Bold, 2..5),
            span(HighlightKind::Code, 6..9),
        ];
        let runs = runs_for_line(0, 11, &spans, None, &theme, &[]);
        assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), 11);
        assert_eq!(runs[0].len, 2);
        let bold = runs.iter().find(|r| r.len == 3).expect("run negrito");
        assert_eq!(bold.font.weight, FontWeight::BOLD);
        let code = runs
            .iter()
            .find(|r| r.len == 3 && r.background_color.is_some());
        assert!(code.is_some(), "code com fundo: {runs:?}");
    }

    #[test]
    fn runs_offset_by_line_start() {
        let theme = Theme::dark();
        // Linha começa no byte 20; negrito absoluto 22..25 -> segmento 2..5 local.
        let spans = vec![span(HighlightKind::Bold, 22..25)];
        let runs = runs_for_line(20, 10, &spans, None, &theme, &[]);
        assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), 10);
        assert_eq!(runs[1].font.weight, FontWeight::BOLD);
    }

    #[test]
    fn task_toggle_only_on_checkbox() {
        let text = "- [ ] comprar pão\n- [x] feito";
        let spans = vec![
            span(HighlightKind::Task, 0..5),
            span(HighlightKind::Task, 19..24),
        ];
        assert_eq!(task_toggle_at(text, &spans, 3), Some((3..4, "x")));
        assert_eq!(task_toggle_at(text, &spans, 22), Some((22..23, " ")));
        assert_eq!(task_toggle_at(text, &spans, 6), None); // texto da tarefa
        assert_eq!(task_toggle_at(text, &spans, 0), None);
    }

    #[test]
    fn clean_runs_keep_style_and_drop_hidden_syntax() {
        // Leitura limpa (F4): os runs do display somam o display, o trecho
        // que era "**negrito**" continua BOLD sem os asteriscos.
        use crate::editor::read_clean::CleanLine;
        let theme = Theme::dark();
        let source = "um **negrito** aqui";
        let spans = vec![span(HighlightKind::Bold, 3..14)];
        let source_runs = runs_for_line(0, source.len(), &spans, None, &theme, &[]);
        let clean = CleanLine::project(source);
        assert_eq!(clean.display, "um negrito aqui");
        let runs = runs_for_clean_line(&clean, &source_runs, &theme);
        assert_eq!(
            runs.iter().map(|r| r.len).sum::<usize>(),
            clean.display.len()
        );
        let bold = runs
            .iter()
            .find(|r| r.font.weight == FontWeight::BOLD)
            .expect("run negrito no display");
        assert_eq!(bold.len, "negrito".len());
    }

    #[test]
    fn fenced_code_line_is_coloured_per_token() {
        // Fatia 8: dentro da cerca, keyword/string/number ganham a cor do
        // token (accent_text/positive/warning), mantendo mono+fundo; fora da
        // cerca o kind Code inline segue com a cor info de antes.
        let theme = Theme::dark();
        let text = "```rust\nlet s = \"oi\"; // fim 42\n```\n`x`";
        let spans = nexus_core::markdown::highlight_ranges(text);
        let line_start = text.find("let s").unwrap();
        let block = crate::editor::code_highlight::fence_block_for_range(
            text,
            &spans,
            line_start,
            line_start + "let s = \"oi\"; // fim 42".len(),
        )
        .expect("cerca rust");
        let tokens = crate::editor::code_highlight::tokens_for_block(text, &block);
        let line = &text[line_start..line_start + "let s = \"oi\"; // fim 42".len()];
        let runs = runs_for_line(line_start, line.len(), &spans, None, &theme, &tokens);
        assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), line.len());
        let seg = |needle: &str| {
            let at = line.find(needle).unwrap();
            let mut off = 0usize;
            runs.iter()
                .find(|r| {
                    let hit = off <= at && at < off + r.len;
                    off += r.len;
                    hit
                })
                .expect("run do trecho")
                .clone()
        };
        assert_eq!(seg("let").color, theme.accent_text, "keyword");
        assert_eq!(seg("\"oi\"").color, theme.positive, "string");
        assert_eq!(seg("fim").color, theme.muted, "comment");
        assert!(
            seg("let").background_color.is_some(),
            "fundo de código mantido"
        );
        assert_eq!(&*seg("let").font.family, FONT_MONO, "mono mantido");
    }

    #[test]
    fn strike_highlight_and_comment_get_their_styles() {
        let theme = Theme::dark();
        let text = "um ~~velho~~ ==novo== %%seg%% fim";
        let spans = nexus_core::markdown::highlight_ranges(text);
        let runs = runs_for_line(0, text.len(), &spans, None, &theme, &[]);
        assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), text.len());
        let seg = |needle: &str| {
            let at = text.find(needle).unwrap();
            let mut off = 0usize;
            runs.iter()
                .find(|r| {
                    let hit = off <= at && at < off + r.len;
                    off += r.len;
                    hit
                })
                .expect("run do trecho")
                .clone()
        };
        assert!(seg("velho").strikethrough.is_some(), "strike riscado");
        let hl = seg("novo");
        assert_eq!(
            hl.background_color,
            Some({
                let mut bg = theme.warning;
                bg.a *= 0.35;
                bg
            })
        );
        let comment = seg("seg");
        assert_eq!(comment.color, theme.faint, "comentário discreto");
        assert_eq!(
            comment.font.style,
            gpui::FontStyle::Italic,
            "comentário em itálico"
        );
    }

    #[test]
    fn marked_range_gets_underline() {
        let theme = Theme::dark();
        let runs = runs_for_line(0, 5, &[], Some(1..3), &theme, &[]);
        assert!(runs.iter().any(|r| r.underline.is_some()));
        assert!(runs.iter().any(|r| r.underline.is_none()));
    }
}
