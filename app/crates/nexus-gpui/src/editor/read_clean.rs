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

use nexus_core::markdown::TableAlignment;
use std::ops::Range;

/// Segmentos (bytes) das células de uma linha de tabela: separados por
/// pipes não escapados fora de code spans (`\|` não separa).
fn table_cell_segments(source: &str) -> Vec<Range<usize>> {
    let mut segs: Vec<Range<usize>> = Vec::new();
    let mut seg_start = 0usize;
    let mut in_code = false;
    let mut i = 0usize;
    while i < source.len() {
        let c = source[i..].chars().next().unwrap_or('\0');
        match c {
            '`' => {
                in_code = !in_code;
                i += 1;
            }
            '\\' if !in_code && source[i + 1..].starts_with('|') => {
                i += 2;
            }
            '|' if !in_code => {
                segs.push(seg_start..i);
                seg_start = i + 1;
                i += 1;
            }
            _ => {
                i += c.len_utf8();
            }
        }
    }
    segs.push(seg_start..source.len());
    segs
}

/// Ordena e funde intervalos sobrepostos (invariante de `visible_ranges`).
fn merge_hidden_ranges(mut hidden: Vec<Range<usize>>) -> Vec<Range<usize>> {
    hidden.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in hidden {
        match merged.last_mut() {
            Some(last) if r.start < last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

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
        Self::from_hidden(source, hidden_ranges(source))
    }

    /// Projeta uma linha de TABELA (fatia 14): mesma limpeza inline da
    /// prosa, mais os `|` separadores de célula escondidos (fora de code
    /// spans). O display é a subsequência visível da fonte — pipes somem,
    /// os espaços ao redor ficam, então as células se leem separadas sem
    /// o shaping por bloco do egui (decisão registrada no módulo do
    /// editor: a linha lógica sustenta a tabela como subtexto limpo).
    pub fn project_table(source: &str) -> Self {
        let mut hidden = hidden_ranges(source);
        let chars: Vec<(usize, char)> = source.char_indices().collect();
        let mut in_code = false;
        let mut k = 0usize;
        while k < chars.len() {
            let (i, c) = chars[k];
            match c {
                '`' => in_code = !in_code,
                '\\' if !in_code && chars.get(k + 1).map(|&(_, n)| n) == Some('|') => {
                    // Pipe escapado `\|`: some a barra, o pipe fica visível.
                    hidden.push(i..i + 1);
                    k += 1;
                }
                '|' if !in_code => hidden.push(i..i + 1),
                _ => {}
            }
            k += 1;
        }
        Self::from_hidden(source, merge_hidden_ranges(hidden))
    }

    /// Projeta uma linha de tabela com colunas preenchidas ao alinhamento
    /// declarado: cada célula limpa (inline como na prosa, `\|` virando
    /// `|`) é preenchida com espaços até a largura da coluna, à esquerda,
    /// centro ou direita. O mapa display→fonte é exato nos bytes de
    /// conteúdo; bytes de preenchimento/separador caem na borda da célula
    /// (na leitura não há cursor — cliques em link usam o conteúdo).
    pub fn project_table_padded(
        source: &str,
        alignments: &[TableAlignment],
        widths: &[usize],
    ) -> Self {
        let mut segs = table_cell_segments(source);
        let trimmed = source.trim();
        if segs.len() > 1 && trimmed.starts_with('|') && source[segs[0].clone()].trim().is_empty() {
            segs.remove(0);
        }
        if segs.len() > 1
            && trimmed.ends_with('|')
            && source[segs[segs.len() - 1].clone()].trim().is_empty()
        {
            segs.pop();
        }
        if segs.is_empty() {
            return Self::project_table(source);
        }
        let mut display = String::new();
        let mut map: Vec<usize> = Vec::new();
        let mut hidden: Vec<Range<usize>> = Vec::new();
        for (ci, seg) in segs.iter().enumerate() {
            if ci > 0 {
                let pipe_at = segs[ci - 1].end;
                hidden.push(pipe_at..pipe_at + 1);
                for _ in 0..3 {
                    display.push(' ');
                    map.push(pipe_at);
                }
            }
            let seg_src = &source[seg.clone()];
            let clean = CleanLine::project(seg_src);
            hidden.extend(
                clean
                    .hidden_ranges()
                    .iter()
                    .map(|r| (r.start + seg.start)..(r.end + seg.start)),
            );
            // Conteúdo limpo da célula (`\|` → `|`), com mapa por byte.
            let mut content = String::new();
            let mut content_map: Vec<usize> = Vec::new();
            for vr in clean.visible_ranges() {
                let abs_range = (seg.start + vr.start)..(seg.start + vr.end);
                for (rel, ch) in source[abs_range.clone()].char_indices() {
                    let abs = abs_range.start + rel;
                    if ch == '\\' && source[abs + 1..].starts_with('|') {
                        hidden.push(abs..abs + 1);
                        continue;
                    }
                    for k in 0..ch.len_utf8() {
                        content_map.push(abs + k);
                    }
                    content.push(ch);
                }
            }
            // Recorta os espaços das bordas (o preenchimento os repõe).
            let lead = content.bytes().take_while(|b| *b == b' ').count();
            let trail = content.bytes().rev().take_while(|b| *b == b' ').count();
            let inner_end = content_map.len().saturating_sub(trail);
            let content_slice = &content[lead..inner_end];
            let inner_map = &content_map[lead..inner_end];
            let content_chars = content_slice.chars().count();
            let target = widths.get(ci).copied().unwrap_or(content_chars);
            let pad = target.saturating_sub(content_chars);
            let (left_pad, right_pad) = match alignments.get(ci).copied().unwrap_or_default() {
                TableAlignment::Right => (pad, 0),
                TableAlignment::Center => (pad / 2, pad - pad / 2),
                TableAlignment::Left | TableAlignment::None => (0, pad),
            };
            for _ in 0..left_pad {
                display.push(' ');
                map.push(seg.start);
            }
            display.push_str(content_slice);
            map.extend(inner_map.iter().copied());
            for _ in 0..right_pad {
                display.push(' ');
                map.push(seg.end.min(source.len()));
            }
        }
        map.push(source.len());
        CleanLine {
            display,
            source_len: source.len(),
            hidden: merge_hidden_ranges(hidden),
            map,
        }
    }

    /// Projeta escondendo também `extra` (ranges relativos à linha): o
    /// prepaint usa para a parte da linha que cai dentro de um comentário
    /// `%%…%%` de várias linhas (ranges do core, recortados à linha).
    pub fn project_with(source: &str, extra: &[Range<usize>]) -> Self {
        let mut hidden = hidden_ranges(source);
        hidden.extend(extra.iter().cloned());
        Self::from_hidden(source, merge_hidden_ranges(hidden))
    }

    fn from_hidden(source: &str, hidden: Vec<Range<usize>>) -> Self {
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

// ------------------------------------------------- links clicáveis (fatia 14)
//
// Hit-test puro do Read (§2.6): o scanner varre a linha-fonte com a mesma
// precedência do shaping (código inline vence tudo; nada dentro dele é
// link) e devolve os trechos VISÍVEIS clicáveis em offsets da FONTE. Quem
// chama traduz o ponto do mouse para byte da fonte (PaintedLine já faz
// display→fonte) e pergunta `link_at` — emoji/CJK são só bytes comuns
// aqui, nenhum corte de codepoint acontece porque os ranges nascem de
// índices de constructos ASCII (`[[`, `](`, `)`).

/// Para onde um trecho clicável do Read leva (a casca executa).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadLinkKind {
    /// `[[alvo]]` / `[[alvo|rótulo]]`: a casca resolve; quebrado abre o
    /// diálogo Link da fatia 12.
    Wiki { target: String },
    /// `[texto](url)`: abre no sistema.
    Url(String),
    /// `![alt](alvo)`: reportado para teste/paridade; no Read inline o
    /// egui não torna a imagem clicável (só o alt aparece).
    Image { target: String },
}

/// Um trecho visível clicável de uma linha, em bytes da fonte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadLinkSpan {
    /// Range do rótulo visível na fonte (o que o leitor vê e clica).
    pub source: Range<usize>,
    pub kind: ReadLinkKind,
}

/// Trechos clicáveis de `source` (uma linha lógica), em ordem.
pub fn link_spans(source: &str) -> Vec<ReadLinkSpan> {
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < source.len() {
        let rest = &source[i..];

        // Código inline vence: nada dentro é link.
        if let Some(after_tick) = rest.strip_prefix('`') {
            if let Some(rel) = after_tick.find('`') {
                i += rel + 2;
                continue;
            }
        }

        // Comentário %%…%% some na leitura: nada clicável dentro dele.
        if let Some(after_comment) = rest.strip_prefix("%%") {
            match after_comment.find("%%") {
                Some(rel) => {
                    i += rel + 4;
                    continue;
                }
                None => break,
            }
        }

        // [[alvo]] / [[alvo|rótulo]] — o alvo perde alias e fragmento.
        if let Some(after_brackets) = rest.strip_prefix("[[") {
            if let Some(rel) = after_brackets.find("]]") {
                let content_start = i + 2;
                let content_end = content_start + rel;
                let content = &source[content_start..content_end];
                let (target_part, visible) = match content.find('|') {
                    Some(pipe) => (&content[..pipe], (content_start + pipe + 1)..content_end),
                    None => (content, content_start..content_end),
                };
                let target = target_part
                    .split('#')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !target.is_empty() && visible.start < visible.end {
                    spans.push(ReadLinkSpan {
                        source: visible,
                        kind: ReadLinkKind::Wiki { target },
                    });
                }
                i = content_end + 2;
                continue;
            }
        }

        // Imagem/link Markdown.
        let (is_image, bracket) = if let Some(after) = rest.strip_prefix("![") {
            let _ = after;
            (true, 2usize)
        } else if rest.starts_with('[') {
            (false, 1usize)
        } else {
            (false, 0usize)
        };
        if bracket > 0 {
            if let Some(close_rel) = rest.find("](") {
                if close_rel >= bracket {
                    let open_paren = i + close_rel + 2;
                    if let Some(end_rel) = source[open_paren..].find(')') {
                        let label = (i + bracket)..(i + close_rel);
                        let inside = &source[open_paren..open_paren + end_rel];
                        // Dentro dos parênteses: destino (+ título opcional).
                        let dest = inside.split_whitespace().next().unwrap_or("");
                        if !dest.is_empty() && label.start < label.end {
                            let kind = if is_image {
                                ReadLinkKind::Image {
                                    target: dest.to_string(),
                                }
                            } else {
                                ReadLinkKind::Url(dest.to_string())
                            };
                            spans.push(ReadLinkSpan {
                                source: label,
                                kind,
                            });
                        }
                        i = open_paren + end_rel + 1;
                        continue;
                    }
                }
            }
        }

        i += rest.chars().next().map(char::len_utf8).unwrap_or(1);
    }
    spans
}

/// O trecho clicável que contém `byte` (offset da fonte na linha), se houver.
pub fn link_at(spans: &[ReadLinkSpan], byte: usize) -> Option<&ReadLinkSpan> {
    spans
        .iter()
        .find(|s| byte >= s.source.start && byte < s.source.end)
}

/// Checkbox de tarefa sob `byte` (offset da fonte NA LINHA): devolve o
/// estado atual (`true` = `[x]`). A faixa `[`..=`]` espelha o alvo do
/// clique em edição (`task_toggle_at` do F-07); clicar no texto não conta.
pub fn task_checkbox_at(source: &str, byte: usize) -> Option<bool> {
    let after = task_prefix_end(source, 0)?;
    // Reencontra os colchetes dentro do prefixo da tarefa.
    let prefix = &source[..after];
    let open_rel = prefix.rfind('[')?;
    let close_rel = prefix.rfind(']')?;
    if byte < open_rel || byte > close_rel {
        return None;
    }
    match prefix[open_rel + 1..close_rel].chars().next()? {
        ' ' => Some(false),
        'x' | 'X' => Some(true),
        _ => None,
    }
}

/// Display de um bloco de imagem no Read (fatia 14): sem render real de
/// imagem nesta fatia — o alt como `[imagem: alt]`, como o inline do egui.
pub fn image_block_display(alt: &str) -> String {
    format!("[imagem: {alt}]")
}

/// Data do disco do metadado do Read (`DD/MM/YYYY`), espelho do
/// `disk_date` do egui: mtime pré-epoch não tem data honesta — `None`.
pub fn disk_date(mtime: std::time::SystemTime) -> Option<String> {
    let secs = mtime.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    nexus_core::clock::timestamp(secs)
        .split(' ')
        .next()
        .map(str::to_string)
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
    // Definição de rodapé (`[^rótulo]: texto`): some o prefixo até os
    // dois-pontos (e um espaço); a referência `[^rótulo]` no texto fica.
    if source[i..].starts_with("[^") {
        if let Some(close_rel) = source[i..].find("]:") {
            let label = &source[i + 2..i + close_rel];
            if !label.is_empty()
                && label
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
            {
                let mut e = i + close_rel + 2;
                if source[e..].starts_with(' ') {
                    e += 1;
                }
                hidden.push(i..e);
                i = e;
            }
        }
    }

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

        // Comentário %%…%%: marcadores e conteúdo somem na leitura. Sem
        // fecho na linha, o resto da linha é comentário (o bloco de várias
        // linhas é pulado pelo prepaint via `comment_ranges` do core).
        if let Some(after_comment) = rest.strip_prefix("%%") {
            match after_comment.find("%%") {
                Some(rel) if rel > 0 => {
                    hidden.push(i..i + 2 + rel + 2);
                    i += 2 + rel + 2;
                    continue;
                }
                _ => {
                    hidden.push(i..end);
                    return;
                }
            }
        }

        // Matemática: os cifrões somem, o conteúdo fica opaco (nada dentro
        // é limpo como prosa). Mesmas regras de abertura/fecho do core.
        if let Some(after_pair) = rest.strip_prefix("$$") {
            match after_pair.find("$$") {
                Some(rel) if rel > 0 => {
                    let close = i + 2 + rel;
                    hidden.push(i..i + 2);
                    hidden.push(close..close + 2);
                    i = close + 2;
                    continue;
                }
                // Delimitador de bloco em linha própria (abre ou fecha):
                // some; o resto da linha é conteúdo matemático opaco.
                _ => {
                    hidden.push(i..i + 2);
                    return;
                }
            }
        } else if let Some(after_open) = rest.strip_prefix('$') {
            let opens = after_open
                .chars()
                .next()
                .map(|c| !c.is_whitespace())
                .unwrap_or(false);
            if opens {
                if let Some(rel) = after_open.find('$') {
                    let content = &after_open[..rel];
                    if !content.is_empty() && !content.ends_with(char::is_whitespace) {
                        let close = i + 1 + rel;
                        hidden.push(i..i + 1);
                        hidden.push(close..close + 1);
                        i = close + 1;
                        continue;
                    }
                }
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

        // Strikethrough ~~…~~ e highlight ==…==: marcadores somem, o
        // conteúdo é limpo recursivamente (como negrito/itálico).
        for marker in ["~~", "=="] {
            if rest.starts_with(marker) {
                if let Some(rel) = rest[2..].find(marker) {
                    let close = i + 2 + rel;
                    if close > i + 2 {
                        hidden.push(i..i + 2);
                        scan_inline(source, i + 2, close, depth + 1, hidden);
                        hidden.push(close..close + 2);
                        i = close + 2;
                        continue 'scan;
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

    // ---- fatia 14: links clicáveis, tabela, imagem, metadados ----

    #[test]
    fn link_spans_finds_wiki_url_and_image_with_visible_ranges() {
        let source = "ver [[viagem]] e [o site](https://x.dev) e ![foto](img/1.png) fim";
        let spans = link_spans(source);
        assert_eq!(spans.len(), 3);
        // Wiki sem alias: visível = o alvo dentro dos colchetes.
        let wiki = &spans[0];
        assert_eq!(&source[wiki.source.clone()], "viagem");
        assert_eq!(
            wiki.kind,
            ReadLinkKind::Wiki {
                target: "viagem".to_string()
            }
        );
        // URL: visível = o rótulo; destino sem os parênteses.
        let url = &spans[1];
        assert_eq!(&source[url.source.clone()], "o site");
        assert_eq!(url.kind, ReadLinkKind::Url("https://x.dev".to_string()));
        // Imagem: visível = o alt.
        let img = &spans[2];
        assert_eq!(&source[img.source.clone()], "foto");
        assert_eq!(
            img.kind,
            ReadLinkKind::Image {
                target: "img/1.png".to_string()
            }
        );
        // Hit-test por byte: dentro acerta, fora (nos marcadores) não.
        assert!(link_at(&spans, source.find("viagem").unwrap()).is_some());
        assert!(link_at(&spans, source.find("[[").unwrap()).is_none());
        assert!(link_at(&spans, source.find("https://").unwrap()).is_none());
        assert!(link_at(&spans, 0).is_none());
    }

    #[test]
    fn link_spans_alias_and_fragment_and_code_span_exclusion() {
        let source = "[[nota|o rótulo]] e [[alvo#seção]] e `[[não-link]]` e [[日本語 🐴]]";
        let spans = link_spans(source);
        assert_eq!(spans.len(), 3, "{spans:?}");
        // Com alias: visível é o rótulo, alvo é a parte antes do |.
        assert_eq!(&source[spans[0].source.clone()], "o rótulo");
        assert_eq!(
            spans[0].kind,
            ReadLinkKind::Wiki {
                target: "nota".to_string()
            }
        );
        // Com fragmento: alvo sem o #seção.
        assert_eq!(
            spans[1].kind,
            ReadLinkKind::Wiki {
                target: "alvo".to_string()
            }
        );
        // Código inline vence: [[não-link]] dentro de crases não é link.
        assert!(link_at(&spans, source.find("não-link").unwrap()).is_none());
        // Emoji/CJK no alvo: ranges em bytes, sem corte de codepoint.
        assert_eq!(
            spans[2].kind,
            ReadLinkKind::Wiki {
                target: "日本語 🐴".to_string()
            }
        );
        let at = source.find("日本語").unwrap();
        assert!(link_at(&spans, at).is_some());
        assert_eq!(&source[spans[2].source.clone()], "日本語 🐴");
    }

    #[test]
    fn link_spans_finds_link_glued_to_code_span_g17_01() {
        // BUG-G17-01: code span colado ao link (sem espaço) não pode pular
        // o primeiro byte do constructo seguinte.
        let wiki = "`x`[[a]]";
        let spans = link_spans(wiki);
        assert_eq!(spans.len(), 1, "{spans:?}");
        assert_eq!(&wiki[spans[0].source.clone()], "a");
        assert_eq!(
            spans[0].kind,
            ReadLinkKind::Wiki {
                target: "a".to_string()
            }
        );
        assert!(link_at(&spans, wiki.find("a]]").unwrap()).is_some());

        let md = "`code`[o site](https://x.dev)";
        let spans = link_spans(md);
        assert_eq!(spans.len(), 1, "{spans:?}");
        assert_eq!(&md[spans[0].source.clone()], "o site");
        assert_eq!(
            spans[0].kind,
            ReadLinkKind::Url("https://x.dev".to_string())
        );
        assert!(link_at(&spans, md.find("o site").unwrap()).is_some());

        // Com espaço continua verde (o salto antigo acertava por acaso).
        assert_eq!(link_spans("`x` [[a]]").len(), 1);
        assert_eq!(link_spans("`code` [o site](https://x.dev)").len(), 1);
    }

    #[test]
    fn task_checkbox_hit_test_only_on_marker() {
        let open = "- [ ] comprar pão 🐴";
        let open_at = open.find('[').unwrap();
        assert_eq!(task_checkbox_at(open, open_at), Some(false));
        assert_eq!(task_checkbox_at(open, open_at + 1), Some(false));
        assert_eq!(task_checkbox_at(open, open_at + 2), Some(false));
        // No texto da tarefa ou no bullet: nada (só o checkbox clica).
        assert_eq!(task_checkbox_at(open, open.find("comprar").unwrap()), None);
        assert_eq!(task_checkbox_at(open, 0), None);
        let done = "  - [x] feito";
        assert_eq!(
            task_checkbox_at(done, done.find('[').unwrap() + 1),
            Some(true)
        );
        let upper = "* [X] feito";
        assert_eq!(
            task_checkbox_at(upper, upper.find('[').unwrap() + 1),
            Some(true)
        );
        assert_eq!(task_checkbox_at("texto [ ] não é tarefa", 6), None);
        assert_eq!(task_checkbox_at("- sem checkbox", 2), None);
    }

    #[test]
    fn table_line_hides_pipes_and_cleans_cells() {
        let clean = CleanLine::project_table("| Nome | Preço |");
        assert_eq!(clean.display, " Nome  Preço ");
        assert_eq!(
            clean.display_to_source(1),
            "| Nome | Preço |".find("Nome").unwrap(),
            "display->fonte cai no início da célula"
        );
        // Ênfase/link dentro da célula limpam igual à prosa.
        let cell = CleanLine::project_table("| **negrito** | [[nota]] |");
        assert_eq!(cell.display, " negrito  nota ");
        // Pipe dentro de code span na célula NÃO some.
        let code = CleanLine::project_table("| `a|b` | x |");
        assert!(code.display.contains("a|b"), "{}", code.display);
        // Linha comum (sem pipes) projeta igual à prosa.
        assert_eq!(
            CleanLine::project_table("**forte**").display,
            CleanLine::project("**forte**").display
        );
    }

    #[test]
    fn strike_highlight_math_and_comment_markers_hide_in_read() {
        assert_eq!(display("um ~~velho~~ aqui"), "um velho aqui");
        assert_eq!(display("um ==novo== aqui"), "um novo aqui");
        assert_eq!(display("rode `==não==` aqui"), "rode ==não== aqui");
        assert_eq!(display("veja %%segredo%% aqui"), "veja  aqui");
        assert_eq!(display("some %%inteiro"), "some ");
        assert_eq!(display("a conta $x + 1$ vale"), "a conta x + 1 vale");
        assert_eq!(display("bloco $$E = mc^2$$ aqui"), "bloco E = mc^2 aqui");
    }

    #[test]
    fn footnote_definition_prefix_hides_but_reference_stays() {
        assert_eq!(display("[^1]: a nota"), "a nota");
        assert_eq!(display("texto[^1] aqui"), "texto[^1] aqui");
    }

    #[test]
    fn table_padded_aligns_columns_and_unescapes_pipe() {
        // Coluna 1 (esquerda, largura 16): "Bolo | cenoura" tem 14 chars →
        // 2 de preenchimento; separador de 3 espaços; coluna 2 (direita,
        // largura 3): "25" com 1 espaço antes.
        let src = "| Bolo \\| cenoura | 25 |";
        let clean = CleanLine::project_table_padded(
            src,
            &[TableAlignment::Left, TableAlignment::Right],
            &[16, 3],
        );
        assert_eq!(
            clean.display, "Bolo | cenoura      25",
            "display: {:?}",
            clean.display
        );
        // O pipe escapado cai no offset dele na fonte (mapa exato).
        let pipe_src = src.find("\\|").unwrap() + 1;
        assert_eq!(clean.display_to_source(5), pipe_src);
        // Centro: preenchimento dividido dos dois lados.
        let centered = CleanLine::project_table_padded("| x |", &[TableAlignment::Center], &[5]);
        assert_eq!(centered.display, "  x  ");
    }

    #[test]
    fn image_block_display_and_disk_date() {
        assert_eq!(
            image_block_display("foto do bolo"),
            "[imagem: foto do bolo]"
        );
        assert_eq!(image_block_display(""), "[imagem: ]");
        // Espelho do egui: DD/MM/YYYY do mtime; pré-epoch sem data honesta.
        let mtime =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let date = disk_date(mtime).expect("mtime válido formata");
        let parts: Vec<&str> = date.split('/').collect();
        assert_eq!(parts.len(), 3, "{date}");
        assert_eq!(parts[0].len(), 2);
        assert_eq!(parts[2].len(), 4);
        assert_eq!(
            disk_date(std::time::SystemTime::UNIX_EPOCH - std::time::Duration::from_secs(1)),
            None
        );
    }
}
