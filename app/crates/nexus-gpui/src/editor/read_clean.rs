//! Leitura limpa (F4): projeção SOMENTE-LEITURA da linha lógica para o modo
//! leitura — esconde a sintaxe Markdown visível (marcadores de negrito/
//! itálico/código, `[texto](url)`, `[[nota]]`, `# ` de título, `> ` de
//! citação) sem nunca mutar o texto-fonte.
//!
//! A projeção é pura: recebe `&str` (um pedaço do texto da aba) e devolve uma
//! `String` nova (o que é moldado/pintado) + o mapa entre offsets do display
//! e offsets da fonte. Cursor, seleção, undo e save continuam falando em
//! bytes da fonte — quem traduz é `PaintedLine` (ver `mod.rs`), e só no
//! caminho de leitura, onde edição/seleção/IME já são bloqueados pelo F3.
//!
//! Precedência do scanner espelha `scan_highlight_inline` do `nexus-core`
//! (código inline > wikilink > link/imagem > negrito/itálico, com as regras
//! de `_` de palavra), estendida com recursão no conteúdo (negrito dentro de
//! texto de link etc., como o `parse_inner` do reader do egui).
//!
//! Decisões registradas:
//! - Fence de código (` ``` `/`~~~` e o conteúdo) NÃO é limpo: é código, não
//!   prosa. A linha delimitadora se protege aqui; o conteúdo é protegido pelo
//!   chamador (bloco `MdBlock::Code` do `ReaderCache` pula a projeção).
//! - Checkbox de tarefa (`[ ]`/`[x]`) e o marcador de lista ficam visíveis:
//!   são o conteúdo interativo da linha, não sintaxe escondível em runs de
//!   texto (o reader do egui desenha um widget próprio; aqui fica para F4.7).
//! - Título sem texto (`## `), linha só com marcadores e afins não viram
//!   heading citação válida para o parser — nada é escondido (mesma regra do
//!   `heading_of` do core). E se mesmo assim o display ficar vazio, o
//!   chamador cai para a moldagem da fonte (nunca molda string vazia aqui).

use std::ops::Range;

/// Uma linha lógica projetada para leitura: texto visível + mapa de offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanLine {
    /// Texto que vai para o shaping (pode ser igual à fonte, sem ocultações).
    pub display: String,
    /// Comprimento em bytes da linha-fonte projetada.
    pub source_len: usize,
    hidden: Vec<Range<usize>>,
    /// `map[d]` = offset na fonte do byte `d` do display;
    /// `map[display.len()]` = fim do último trecho visível.
    map: Vec<usize>,
}

impl CleanLine {
    /// Projeta `source` (uma linha lógica, sem `\n`/`\r` final).
    pub fn project(source: &str) -> Self {
        let hidden = hidden_ranges(source);
        let clean = CleanLine {
            display: String::new(),
            source_len: source.len(),
            hidden: hidden.clone(),
            map: Vec::new(),
        };
        let visible = clean.visible_ranges();
        let mut display = String::with_capacity(source.len());
        let mut map = Vec::with_capacity(source.len() + 1);
        for vr in &visible {
            for (rel, ch) in source[vr.clone()].char_indices() {
                let off = vr.start + rel;
                for k in 0..ch.len_utf8() {
                    map.push(off + k);
                }
                display.push(ch);
            }
        }
        map.push(visible.last().map(|r| r.end).unwrap_or(0));
        CleanLine {
            display,
            source_len: source.len(),
            hidden,
            map,
        }
    }

    /// Intervalos escondidos, relativos ao início da linha-fonte.
    pub fn hidden_ranges(&self) -> &[Range<usize>] {
        &self.hidden
    }

    /// Intervalos visíveis (complemento dos escondidos), em ordem.
    pub fn visible_ranges(&self) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut prev = 0usize;
        for h in &self.hidden {
            if h.start > prev {
                out.push(prev..h.start);
            }
            prev = prev.max(h.end);
        }
        if prev < self.source_len {
            out.push(prev..self.source_len);
        }
        out
    }

    /// Offset na fonte correspondente ao offset `display_byte` no display.
    /// Offset dentro de trecho escondido da fonte nunca é produzido aqui:
    /// o fim do display mapeia para logo depois do último byte visível.
    pub fn display_to_source(&self, display_byte: usize) -> usize {
        let d = display_byte.min(self.display.len());
        self.map.get(d).copied().unwrap_or(self.source_len)
    }

    /// Offset no display correspondente ao offset `source_byte` na fonte.
    /// Byte dentro de trecho escondido cai no início desse trecho no display
    /// (logo após o último byte visível anterior).
    pub fn source_to_display(&self, source_byte: usize) -> usize {
        let s = source_byte.min(self.source_len);
        let mut hidden_before = 0usize;
        for h in &self.hidden {
            if h.start >= s {
                break;
            }
            hidden_before += h.end.min(s).saturating_sub(h.start);
        }
        s - hidden_before
    }
}

/// Intervalos (relativos à linha) cuja sintaxe some no modo leitura.
pub fn hidden_ranges(source: &str) -> Vec<Range<usize>> {
    let mut hidden: Vec<Range<usize>> = Vec::new();
    let trimmed = source.trim_start();
    // Delimitador de fence: código, não prosa (o conteúdo quem pula é o
    // chamador, via bloco MdBlock::Code).
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        return hidden;
    }
    let indent = source.len() - trimmed.len();
    let mut i = indent;

    // Marcadores de citação no início da linha ("> ", ">> "…): somem; o
    // fundo de citação do modo leitura continua marcando o bloco.
    while source[i..].starts_with('>') {
        let markers = source[i..].chars().take_while(|c| *c == '>').count();
        let mut end = i + markers;
        if source[end..].starts_with(' ') {
            end += 1;
        }
        hidden.push(i..end);
        i = end;
    }

    // Título (# …): somem os # e um espaço; o estilo de título continua.
    if let Some(next) = heading_prefix(source, i, &mut hidden) {
        i = next;
    }

    // Checkbox de tarefa: fica visível (decisão no doc do módulo); só
    // pulamos por cima dele para o scanner inline começar no texto.
    if let Some(after) = task_prefix_end(source, i) {
        i = after;
    }

    scan_inline(source, i, source.len(), 0, &mut hidden);
    hidden.sort_by_key(|r| r.start);
    hidden
}

/// Esconde os `#` (+ um espaço) de um título que começa em `start`.
/// Devolve o offset logo após o prefixo. Mesmas regras do `heading_of` do
/// core: 1–6 `#`, espaço ou fim em seguida, e texto não vazio.
fn heading_prefix(source: &str, start: usize, hidden: &mut Vec<Range<usize>>) -> Option<usize> {
    let rest = &source[start..];
    let level = rest.chars().take_while(|c| *c == '#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let after = &rest[level..];
    if !after.is_empty() && !after.starts_with(' ') {
        return None;
    }
    if after.trim().is_empty() {
        return None;
    }
    let mut end = start + level;
    if after.starts_with(' ') {
        end += 1;
    }
    hidden.push(start..end);
    Some(end)
}

/// Offset logo após o checkbox de uma linha de tarefa que começa em
/// `start` (`- [ ] `, `* [x] `…), ou `None`. Espelha `task_checkbox` do core.
fn task_prefix_end(source: &str, start: usize) -> Option<usize> {
    let rest = &source[start..];
    let indent = rest.len() - rest.trim_start().len();
    let body = rest.trim_start();
    let after_bullet = body
        .strip_prefix("- ")
        .or_else(|| body.strip_prefix("* "))?;
    let marker = after_bullet.get(..3)?;
    if !matches!(marker, "[ ]" | "[x]" | "[X]") || !after_bullet[3..].starts_with(' ') {
        return None;
    }
    Some(start + indent + 2 + 3 + 1)
}

fn at_word_start(text: &str, i: usize) -> bool {
    text[..i]
        .chars()
        .next_back()
        .map(|c| !c.is_alphanumeric())
        .unwrap_or(true)
}

/// Próximo `_` a partir de `from` que pode FECHAR ênfase: um não seguido de
/// alfanumérico. Espelha `find_underscore_close` do core, limitado a `end`.
fn find_underscore_close(text: &str, from: usize, end: usize) -> Option<usize> {
    let mut pos = from;
    while pos < end {
        let at = pos + text[pos..end].find('_')?;
        let closes = text[at + 1..end]
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        if closes {
            return Some(at);
        }
        pos = at + 1;
    }
    None
}

/// Scanner inline sobre `source[start..end]`, empilhando os intervalos a
/// esconder em ordem crescente. A recursão no conteúdo dos construtos
/// (negrito dentro de link, código dentro de negrito…) espelha o reader do
/// egui; o teto de profundidade 6 é o mesmo do `parse_inner` do core.
fn scan_inline(source: &str, start: usize, end: usize, depth: u8, hidden: &mut Vec<Range<usize>>) {
    if depth > 6 {
        return;
    }
    let mut i = start;
    'scan: while i < end {
        let rest = &source[i..end];

        // Código inline vence tudo: nada dentro dele é sintaxe.
        if let Some(after_tick) = rest.strip_prefix('`') {
            if let Some(rel) = after_tick.find('`') {
                let close = i + 1 + rel;
                hidden.push(i..i + 1);
                hidden.push(close..close + 1);
                i = close + 1;
                continue;
            }
        }

        // [[nota]] (e [[nota|rótulo]] → só o rótulo, como no reader).
        if let Some(after_brackets) = rest.strip_prefix("[[") {
            if let Some(rel) = after_brackets.find("]]") {
                let close = i + 2 + rel;
                let content = &source[i + 2..close];
                if let Some(pipe) = content.find('|') {
                    hidden.push(i..i + 2 + pipe + 1);
                } else {
                    hidden.push(i..i + 2);
                }
                hidden.push(close..close + 2);
                i = close + 2;
                continue;
            }
        }

        // Imagem/link: ficam só o texto (link) ou o alt (imagem).
        let link_start = if rest.starts_with("![") {
            2
        } else if rest.starts_with('[') {
            1
        } else {
            0
        };
        if link_start > 0 {
            if let Some(close_rel) = rest.find("](") {
                if close_rel >= link_start {
                    let after_open = i + close_rel + 2;
                    if after_open <= end {
                        if let Some(end_rel) = source[after_open..end].find(')') {
                            let total_end = after_open + end_rel + 1;
                            hidden.push(i..i + link_start);
                            scan_inline(source, i + link_start, i + close_rel, depth + 1, hidden);
                            hidden.push(i + close_rel..total_end);
                            i = total_end;
                            continue;
                        }
                    }
                }
            }
        }

        // Ênfase tripla (***negrito e itálico*** / ___…___) antes da dupla.
        for marker in ["***", "___"] {
            if rest.starts_with(marker) {
                let underscore = marker == "___";
                let can_open = !underscore || at_word_start(source, i);
                if can_open {
                    if let Some(rel) = rest[3..].find(marker) {
                        let close = i + 3 + rel;
                        if close > i + 3 {
                            hidden.push(i..i + 3);
                            scan_inline(source, i + 3, close, depth + 1, hidden);
                            hidden.push(close..close + 3);
                            i = close + 3;
                            continue 'scan;
                        }
                    }
                }
            }
        }

        // Negrito: **…** / __…__ (o de underscore só abre em início de palavra).
        let bold_marker = if rest.starts_with("**") {
            Some("**")
        } else if rest.starts_with("__") {
            Some("__")
        } else {
            None
        };
        if let Some(marker) = bold_marker {
            let underscore = marker == "__";
            let can_open = !underscore || at_word_start(source, i);
            let close = if underscore {
                find_underscore_close(source, i + 2, end)
            } else {
                rest[2..].find("**").map(|rel| i + 2 + rel)
            };
            if can_open {
                if let Some(close) = close.filter(|c| *c > i + 2) {
                    hidden.push(i..i + 2);
                    scan_inline(source, i + 2, close, depth + 1, hidden);
                    hidden.push(close..close + 2);
                    i = close + 2;
                    continue;
                }
            }
        }

        // Itálico: *…* / _…_ (mesmas regras de palavra do core).
        let italic_marker = if rest.starts_with('*') {
            Some('*')
        } else if rest.starts_with('_') {
            Some('_')
        } else {
            None
        };
        if let Some(marker) = italic_marker {
            let underscore = marker == '_';
            let can_open = !underscore || at_word_start(source, i);
            let close = if underscore {
                find_underscore_close(source, i + 1, end)
            } else {
                rest[1..].find('*').map(|rel| i + 1 + rel)
            };
            if can_open {
                if let Some(close) = close.filter(|c| *c > i + 1) {
                    hidden.push(i..i + 1);
                    scan_inline(source, i + 1, close, depth + 1, hidden);
                    hidden.push(close..close + 1);
                    i = close + 1;
                    continue;
                }
            }
        }

        i += source[i..end]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(source: &str) -> String {
        CleanLine::project(source).display
    }

    #[test]
    fn bold_and_italic_markers_disappear() {
        assert_eq!(display("um **negrito** aqui"), "um negrito aqui");
        assert_eq!(display("um *leve* aqui"), "um leve aqui");
        assert_eq!(display("um _leve_ aqui"), "um leve aqui");
        assert_eq!(display("um __forte__ aqui"), "um forte aqui");
        assert_eq!(display("***forte e leve***"), "forte e leve");
    }

    #[test]
    fn inline_code_ticks_disappear_but_content_stays() {
        assert_eq!(display("rode `cargo test` agora"), "rode cargo test agora");
    }

    #[test]
    fn link_shows_only_its_text() {
        assert_eq!(
            display("veja [o site](https://x.dev) hoje"),
            "veja o site hoje"
        );
        assert_eq!(display("![alt da foto](foto.png)"), "alt da foto");
        // Ênfase dentro do texto do link também é limpa.
        assert_eq!(display("[**site**](https://x.dev)"), "site");
    }

    #[test]
    fn wikilink_shows_only_the_name() {
        assert_eq!(display("ver [[Minha Nota]] hoje"), "ver Minha Nota hoje");
        assert_eq!(
            display("ver [[minha-nota|o rótulo]] hoje"),
            "ver o rótulo hoje"
        );
    }

    #[test]
    fn heading_hashes_disappear() {
        assert_eq!(display("# Título"), "Título");
        assert_eq!(display("## Subtítulo"), "Subtítulo");
        assert_eq!(display("  ### Com recuo"), "  Com recuo");
        // Título com ênfase dentro: o miolo também é limpo.
        assert_eq!(display("# Título **forte**"), "Título forte");
    }

    #[test]
    fn quote_marker_disappears() {
        assert_eq!(display("> citação importante"), "citação importante");
        assert_eq!(display(">> aninhada"), "aninhada");
    }

    #[test]
    fn task_checkbox_stays_visible() {
        // Decisão registrada no doc do módulo: [ ]/[x] é conteúdo, não sintaxe.
        assert_eq!(display("- [ ] comprar pão"), "- [ ] comprar pão");
        assert_eq!(display("- [x] **feito**"), "- [x] feito");
    }

    #[test]
    fn plain_text_and_unclosed_markers_stay() {
        assert_eq!(display("texto comum, sem nada"), "texto comum, sem nada");
        assert_eq!(display("**aberto sem fechar"), "**aberto sem fechar");
        assert_eq!(display("snake_case_name"), "snake_case_name");
        assert_eq!(display(""), "");
    }

    #[test]
    fn fence_delimiter_is_not_cleaned() {
        assert_eq!(display("```rust"), "```rust");
        assert_eq!(display("~~~"), "~~~");
    }

    #[test]
    fn hidden_ranges_are_source_relative_and_ordered() {
        let clean = CleanLine::project("**a** e `b`");
        assert_eq!(clean.display, "a e b");
        assert_eq!(
            clean.hidden_ranges().to_vec(),
            vec![0..2, 3..5, 8..9, 10..11]
        );
    }

    #[test]
    fn map_roundtrips_visible_boundaries_with_accents() {
        let source = "olá **mundo** 🙂";
        let clean = CleanLine::project(source);
        assert_eq!(clean.display, "olá mundo 🙂");
        assert_eq!(clean.source_len, source.len());
        // Todo byte visível: display -> fonte -> display fecha o ciclo.
        for vr in clean.visible_ranges() {
            for src in vr.clone() {
                if source.is_char_boundary(src) {
                    let disp = clean.source_to_display(src);
                    assert_eq!(clean.display_to_source(disp), src, "offset {src}");
                }
            }
        }
        // O meio do marcador de negrito cai no início dele no display
        // ("olá " tem 5 bytes: o, l, á com 2 bytes, espaço).
        let bold_start = source.find("**").unwrap();
        assert_eq!(clean.source_to_display(bold_start), 5);
        assert_eq!(clean.source_to_display(bold_start + 1), 5);
        // Fim do display = fim do último byte visível (antes de nada escondido
        // no fim, aqui é o fim da linha).
        assert_eq!(clean.display_to_source(clean.display.len()), source.len());
    }

    #[test]
    fn map_end_points_after_last_visible_byte() {
        // "**negrito**": o fim do display é o offset logo após "negrito",
        // antes do ** final escondido.
        let clean = CleanLine::project("**negrito**");
        assert_eq!(clean.display, "negrito");
        assert_eq!(clean.display_to_source(0), 2);
        assert_eq!(clean.display_to_source(clean.display.len()), 9);
    }

    #[test]
    fn project_never_mutates_the_source() {
        let source = "# Título com **negrito** e [link](https://x.dev)".to_string();
        let before = source.clone();
        let clean = CleanLine::project(&source);
        assert_eq!(source, before);
        assert_eq!(clean.display, "Título com negrito e link");
    }
}
