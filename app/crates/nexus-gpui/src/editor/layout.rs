//! Layout do editor: índice de linhas lógicas + cache de linhas quebradas.
//!
//! Decisão §4.2 (registrada aqui): cache de quebra **por linha lógica**,
//! chaveado por (índice da linha, hash do texto+estilos da linha, largura).
//! Só as linhas visíveis são moldadas por frame — o resto fica preguiçoso no
//! cache (com hash, linha editada ou deslocada por edição acima se remolda
//! sozinha, sem invalidação manual). O `text_system` do GPUI já cacheia por
//! baixo; este cache evita até reconstruir os runs das linhas fora da tela.
//!
//! Conversões UTF-16 (IME) usam prefixos por linha reconstruídos a cada
//! edição, para não varrer a nota inteira por tecla.

use gpui::{Pixels, SharedString, TextRun, WindowTextSystem};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

/// Início (byte) de cada linha lógica + prefixos UTF-16 por linha.
#[derive(Debug, Clone, Default)]
pub struct LineIndex {
    pub starts: Vec<usize>,
    /// `prefix[i]` = unidades UTF-16 dos bytes antes da linha `i`;
    /// tem `starts.len() + 1` entradas (a última é o total).
    pub utf16_prefix: Vec<usize>,
}

impl LineIndex {
    pub fn rebuild(&mut self, text: &str) {
        self.starts.clear();
        self.starts.push(0);
        for (i, _) in text.match_indices('\n') {
            self.starts.push(i + 1);
        }
        self.utf16_prefix.clear();
        self.utf16_prefix.reserve(self.starts.len() + 1);
        let mut acc = 0usize;
        let mut prev = 0usize;
        for &start in &self.starts {
            acc += utf16_len(&text[prev..start]);
            self.utf16_prefix.push(acc);
            prev = start;
        }
        self.utf16_prefix.push(acc + utf16_len(&text[prev..]));
    }

    /// Atualização incremental após substituir `old_range` (bytes do texto
    /// ANTIGO) por `replacement`: recalcula só os inícios de linha entre a
    /// linha afetada e o fim da edição; os seguintes apenas deslocam em
    /// bytes e em unidades UTF-16 (spec §4.2: invalidar só a partir da
    /// linha editada). `new_text` é o texto já editado.
    pub fn splice_edit(
        &mut self,
        old_range: &Range<usize>,
        replacement: &str,
        removed: &str,
        new_text: &str,
    ) {
        if self.starts.is_empty() {
            self.rebuild(new_text);
            return;
        }
        let first_line = self.line_of_byte(old_range.start);
        let affected_start = self.starts[first_line];
        let new_edit_end = old_range.start + replacement.len();
        let byte_delta = replacement.len() as isize - (old_range.end - old_range.start) as isize;
        let utf16_delta =
            replacement.encode_utf16().count() as isize - removed.encode_utf16().count() as isize;

        // Novos inícios de linha estritamente depois de affected_start e até
        // new_edit_end (inclusive), já com os prefixos UTF-16 deles.
        let mut seg_starts: Vec<usize> = Vec::new();
        let mut seg_prefixes: Vec<usize> = Vec::new();
        let mut prev_start = affected_start;
        let mut prev_prefix = self.utf16_prefix[first_line];
        for (i, _) in new_text[affected_start..].match_indices('\n') {
            let start = affected_start + i + 1;
            if start > new_edit_end {
                break;
            }
            prev_prefix += utf16_len(&new_text[prev_start..start]);
            seg_starts.push(start);
            seg_prefixes.push(prev_prefix);
            prev_start = start;
        }

        // Segmento antigo a remover: inícios em (affected_start, old_range.end].
        let lo = first_line + 1;
        let hi = self.starts.partition_point(|&s| s <= old_range.end);
        let seg_len = seg_starts.len();
        // splice exige iteradores; usar Vec::splice via drain+insert é O(n)
        // de qualquer jeito, mas o n aqui é só o miolo (começos são usize).
        self.starts.splice(lo..hi, seg_starts.iter().copied());
        self.utf16_prefix
            .splice(lo..hi, seg_prefixes.iter().copied());
        for s in self.starts.iter_mut().skip(lo + seg_len) {
            *s = (*s as isize + byte_delta) as usize;
        }
        for p in self.utf16_prefix.iter_mut().skip(lo + seg_len) {
            *p = (*p as isize + utf16_delta) as usize;
        }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// Range em bytes do conteúdo da linha (sem o `\n`; com o `\r` de CRLF,
    /// que quem molda trata à parte).
    pub fn content_range(&self, line_ix: usize, text_len: usize) -> Range<usize> {
        let start = self.starts[line_ix];
        let end = if line_ix + 1 < self.starts.len() {
            self.starts[line_ix + 1] - 1 // tira o \n
        } else {
            text_len
        };
        start..end.max(start)
    }

    pub fn line_of_byte(&self, byte: usize) -> usize {
        let ix = self.starts.partition_point(|&s| s <= byte);
        ix.saturating_sub(1)
            .min(self.starts.len().saturating_sub(1))
    }

    pub fn offset_to_utf16(&self, text: &str, byte: usize) -> usize {
        let line = self.line_of_byte(byte.min(text.len()));
        self.utf16_prefix[line]
            + text[self.starts[line]..byte.min(text.len())]
                .encode_utf16()
                .count()
    }

    pub fn offset_from_utf16(&self, text: &str, utf16: usize) -> usize {
        if utf16 >= *self.utf16_prefix.last().unwrap_or(&0) {
            return text.len();
        }
        // Linha cujo prefixo <= utf16 < prefixo da seguinte.
        let line = self
            .utf16_prefix
            .partition_point(|&p| p <= utf16)
            .saturating_sub(1);
        let line = line.min(self.starts.len().saturating_sub(1));
        let start = self.starts[line];
        let mut remaining = utf16 - self.utf16_prefix[line];
        for (i, ch) in text[start..].char_indices() {
            if remaining == 0 {
                return start + i;
            }
            let w = ch.len_utf16();
            if remaining < w {
                return start + i;
            }
            remaining -= w;
            if ch == '\n' {
                // Não deveria passar da linha (prefixo garante), mas protege.
                return start + i + 1;
            }
        }
        text.len()
    }

    pub fn range_to_utf16(&self, text: &str, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(text, range.start)..self.offset_to_utf16(text, range.end)
    }
}

/// Unidades UTF-16 de uma fatia: ASCII (o caso comum, incl. a fixture
/// grande) é só o nº de bytes — `is_ascii` é SIMD no std, bem mais rápido
/// que contar char a char a nota inteira a cada rebuild.
fn utf16_len(s: &str) -> usize {
    if s.is_ascii() {
        s.len()
    } else {
        s.encode_utf16().count()
    }
}

struct CachedLine {
    hash: u64,
    width_bits: u32,
    wrapped: Arc<gpui::WrappedLine>,
}

/// Cache de linhas moldadas (ver doc do módulo). Acesso só via `RefCell` na
/// view; a moldagem acontece no prepaint/movimentos, nunca em `render`.
#[derive(Default)]
pub struct WrapCache {
    entries: HashMap<usize, CachedLine>,
}

impl WrapCache {
    /// Esvazia o cache (troca de fonte de leitura, fatia 10: a moldagem
    /// antiga não serve para o novo tamanho).
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Devolve a linha lógica moldada e quebrada na largura dada.
    /// `shaped_text` não deve conter `\n` (o chamador tira `\n` e o `\r` final).
    pub fn get_or_shape(
        &mut self,
        line_ix: usize,
        shaped_text: &str,
        runs: &[TextRun],
        font_size: Pixels,
        wrap_width: Pixels,
        text_system: &WindowTextSystem,
    ) -> Option<Arc<gpui::WrappedLine>> {
        let hash = hash_line(shaped_text, runs);
        let width_bits = f32::from(wrap_width).to_bits();
        if let Some(entry) = self.entries.get(&line_ix) {
            if entry.hash == hash && entry.width_bits == width_bits {
                return Some(entry.wrapped.clone());
            }
        }
        let mut wrapped = text_system
            .shape_text(
                SharedString::from(shaped_text),
                font_size,
                runs,
                Some(wrap_width),
                None,
            )
            .ok()?;
        if wrapped.is_empty() {
            return None;
        }
        // Uma linha lógica sem `\n` produz exatamente um WrappedLine (ele
        // carrega os wrap_boundaries internos).
        let first = Arc::new(wrapped.remove(0));
        if self.entries.len() > 8192 {
            self.entries.clear();
        }
        self.entries.insert(
            line_ix,
            CachedLine {
                hash,
                width_bits,
                wrapped: first.clone(),
            },
        );
        Some(first)
    }
}

fn hash_line(text: &str, runs: &[TextRun]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    for run in runs {
        run.len.hash(&mut h);
        run.font.family.hash(&mut h);
        run.font.weight.0.to_bits().hash(&mut h);
        run.font.style.hash(&mut h);
        run.color.hash(&mut h);
        run.background_color.hash(&mut h);
        run.underline.is_some().hash(&mut h);
        run.strikethrough.is_some().hash(&mut h);
    }
    h.finish()
}

/// Nº de linhas visuais (filas após o wrap) de uma linha lógica moldada.
pub fn visual_rows(wrapped: &gpui::WrappedLine) -> usize {
    wrapped.wrap_boundaries().len() + 1
}

/// Largura (px) da coluna do gutter para `line_count` linhas lógicas: o
/// número mais largo (o da última linha) em mono de 12px (~7,2px/dígito),
/// com margem — mínimo 36, como a faixa fixa do egui (44px ali).
pub fn gutter_width(line_count: usize) -> f32 {
    let digits = line_count.max(1).to_string().len() as f32;
    (digits * 8.0 + 14.0).max(36.0)
}

/// Um rótulo do gutter: número da linha lógica e o topo (px, relativo ao
/// elemento) da sua PRIMEIRA linha visual.
#[derive(Debug, Clone, PartialEq)]
pub struct GutterLabel {
    pub line_no: usize,
    pub top: f32,
}

/// Um rótulo por linha LÓGICA visível, no topo da primeira fila visual —
/// continuações do wrap ficam sem número (espelho do `gutter_rows` do
/// egui, que lá varre as filas visuais do galley). A linha vazia final de
/// um texto terminado em `\n` é uma linha lógica como outra qualquer e
/// recebe número, como no egui.
pub fn gutter_labels(lines: &[(usize, f32, usize)]) -> Vec<GutterLabel> {
    lines
        .iter()
        .map(|&(line_ix, top, _rows)| GutterLabel {
            line_no: line_ix + 1,
            top,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(text: &str) -> LineIndex {
        let mut ix = LineIndex::default();
        ix.rebuild(text);
        ix
    }

    #[test]
    fn lines_and_ranges() {
        let text = "ab\ncd\r\nxy";
        let ix = index(text);
        assert_eq!(ix.line_count(), 3);
        assert_eq!(ix.content_range(0, text.len()), 0..2);
        assert_eq!(ix.content_range(1, text.len()), 3..6); // inclui o \r
        assert_eq!(ix.content_range(2, text.len()), 7..9);
        assert_eq!(ix.line_of_byte(0), 0);
        assert_eq!(ix.line_of_byte(3), 1);
        assert_eq!(ix.line_of_byte(9), 2);
        // Texto terminando em \n ganha uma última linha vazia.
        let ix2 = index("a\n");
        assert_eq!(ix2.line_count(), 2);
        assert_eq!(ix2.content_range(1, 2), 2..2);
    }

    #[test]
    fn splice_edit_matches_full_rebuild() {
        // Sequência de edições (inserir linha, apagar trecho multi-linha,
        // CRLF, emoji) — o índice incremental tem de igualar o rebuild.
        let mut text = "um\ndois\ntrês 🐴\nquatro".to_string();
        let mut ix = index(&text);
        let edits: Vec<(Range<usize>, &str)> = vec![
            (3..3, "novo\nmeio\n"),                 // insere linhas no meio
            (0..5, ""),                             // apaga atravessando linha
            (text.len()..text.len(), "\r\nfim 🙂"), // acrescenta CRLF + emoji
            (2..8, "X"),                            // troca multi-linha por 1 char
            (0..text.len(), "só isto"),             // substitui tudo
            (3..3, "\n\n"),                         // linhas vazias
        ];
        for (range, repl) in edits {
            let removed = text[range.clone()].to_string();
            let new_text = {
                let mut t = text.clone();
                t.replace_range(range.clone(), repl);
                t
            };
            ix.splice_edit(&range, repl, &removed, &new_text);
            text = new_text;
            let fresh = index(&text);
            assert_eq!(
                ix.starts, fresh.starts,
                "starts divergem após {range:?} -> {repl:?} em {text:?}"
            );
            assert_eq!(
                ix.utf16_prefix, fresh.utf16_prefix,
                "utf16 diverge após {range:?}"
            );
            assert_eq!(
                *ix.utf16_prefix.last().unwrap(),
                text.encode_utf16().count()
            );
        }
    }

    #[test]
    fn gutter_labels_skip_wrapped_continuations_and_number_trailing_empty_row() {
        // (line_ix, top, visual_rows): a linha lógica 2 ocupa 2 filas visuais
        // (topo 22, altura 44) — o número vai no topo dela, e a continuação
        // em 44 NÃO ganha número. A linha 4 é a vazia final após o \n final.
        let lines = [
            (0usize, 0.0f32, 1usize),
            (1, 22.0, 2),
            (2, 66.0, 1),
            (3, 88.0, 1),
        ];
        assert_eq!(
            gutter_labels(&lines),
            vec![
                GutterLabel {
                    line_no: 1,
                    top: 0.0
                },
                GutterLabel {
                    line_no: 2,
                    top: 22.0
                },
                GutterLabel {
                    line_no: 3,
                    top: 66.0
                },
                GutterLabel {
                    line_no: 4,
                    top: 88.0
                },
            ]
        );
    }

    #[test]
    fn gutter_width_grows_with_digit_count() {
        assert_eq!(gutter_width(9), 36.0, "mínimo como a faixa do egui");
        assert_eq!(gutter_width(10), 36.0);
        assert!(gutter_width(100) > gutter_width(99));
        assert!(gutter_width(100_000) > gutter_width(10_000));
        // A nota de 13,6MB tem centenas de milhares de linhas: 6 dígitos.
        assert_eq!(gutter_width(999_999), 6.0 * 8.0 + 14.0);
    }

    #[test]
    fn utf16_roundtrip_with_emoji_and_cjk() {
        let text = "a🙂漢\nsegunda";
        let ix = index(text);
        for byte in [0, 1, 5, 8, 9, text.len()] {
            let u16 = ix.offset_to_utf16(text, byte);
            assert_eq!(ix.offset_from_utf16(text, u16), byte, "byte {byte}");
        }
        assert_eq!(ix.offset_to_utf16(text, text.len()), 12); // 1+2+1+1 (linha 1) + 7
        assert_eq!(ix.offset_from_utf16(text, 999), text.len());
    }
}
