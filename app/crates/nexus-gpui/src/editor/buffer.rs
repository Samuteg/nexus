//! Estado de cursor/seleção/composição IME da nota aberta.
//!
//! **Dono único do texto (F3, condicionante do G1):** este tipo NÃO guarda o
//! texto. A `EditorView` é dona da única cópia integral da nota em
//! `Rc<String>` (trabalho e base salva compartilham a alocação até a primeira
//! edição, via clones do `Rc`); o buffer só guarda intervalos e recebe o
//! texto por parâmetro (`&str`) nas consultas de fronteira. Antes da F3 havia
//! três cópias integrais no frontend (`OpenNote.text` + `buffer.text` +
//! `saved_text`); com esta separação sobra uma, e o vault do serviço nem
//! retém conteúdo estacionário (`Vault.notes` guarda só títulos).

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Seleção + trecho em composição IME de uma nota aberta, em byte offsets
/// UTF-8 do texto-fonte (a fronteira do serviço também usa bytes).
#[derive(Debug, Clone)]
pub struct Buffer {
    /// Seleção em bytes; vazia quando é só cursor.
    pub selection: Range<usize>,
    /// Cursor está na ponta inicial da seleção (seleção "para trás").
    pub reversed: bool,
    /// Trecho em composição IME (marked text), em bytes.
    pub marked: Option<Range<usize>>,
}

impl Default for Buffer {
    fn default() -> Self {
        Self {
            selection: 0..0,
            reversed: false,
            marked: None,
        }
    }
}

impl Buffer {
    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    pub fn set_cursor(&mut self, text: &str, offset: usize) {
        let offset = clamp_boundary(text, offset);
        self.selection = offset..offset;
        self.reversed = false;
    }

    pub fn set_selection(&mut self, text: &str, range: Range<usize>, reversed: bool) {
        let start = clamp_boundary(text, range.start.min(text.len()));
        let end = clamp_boundary(text, range.end.min(text.len()));
        self.selection = start.min(end)..start.max(end);
        self.reversed = reversed;
    }

    /// Fronteira de grafema anterior (CRLF conta como um passo só, via
    /// segmentação Unicode). Janela local de 64 bytes: clusters maiores que
    /// isso são patológicos; fora da janela caímos para 0/offset.
    pub fn previous_boundary(&self, text: &str, offset: usize) -> usize {
        let offset = offset.min(text.len());
        if offset == 0 {
            return 0;
        }
        let win_start = floor_boundary(text, offset.saturating_sub(64));
        let window = &text[win_start..offset];
        window
            .grapheme_indices(true)
            .rev()
            .find_map(|(i, _)| (i > 0).then_some(win_start + i))
            .unwrap_or(win_start)
    }

    pub fn next_boundary(&self, text: &str, offset: usize) -> usize {
        let offset = offset.min(text.len());
        if offset >= text.len() {
            return text.len();
        }
        let win_end = ceil_boundary(text, (offset + 64).min(text.len()));
        let window = &text[offset..win_end];
        match window.grapheme_indices(true).nth(1) {
            Some((i, _)) => offset + i,
            None => text.len(),
        }
    }

    /// Palavra anterior (Ctrl+Left, convenção VS Code): recua sobre os
    /// separadores e depois sobre a palavra — para no início dela.
    pub fn previous_word_boundary(&self, text: &str, offset: usize) -> usize {
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let mut pos = offset.min(text.len());
        let mut chars = text[..pos].char_indices().rev().peekable();
        while let Some((i, c)) = chars.peek() {
            if is_word(*c) {
                break;
            }
            pos = *i;
            chars.next();
        }
        while let Some((i, c)) = chars.peek() {
            if !is_word(*c) {
                break;
            }
            pos = *i;
            chars.next();
        }
        pos
    }

    /// Próxima palavra (Ctrl+Right): avança sobre a palavra atual e os
    /// separadores — para no início da próxima.
    pub fn next_word_boundary(&self, text: &str, offset: usize) -> usize {
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let mut pos = offset.min(text.len());
        if pos >= text.len() {
            return pos;
        }
        let mut chars = text[pos..].char_indices().peekable();
        while let Some((_, c)) = chars.peek() {
            if !is_word(*c) {
                break;
            }
            pos += c.len_utf8();
            chars.next();
        }
        while let Some((_, c)) = chars.peek() {
            if is_word(*c) {
                break;
            }
            pos += c.len_utf8();
            chars.next();
        }
        pos
    }

    /// Range da palavra em torno de `offset` (para duplo clique).
    pub fn word_at(&self, text: &str, offset: usize) -> Range<usize> {
        let offset = clamp_boundary(text, offset.min(text.len()));
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let before = &text[..offset];
        let start = before
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c))
            .last()
            .map(|(i, _)| i)
            .unwrap_or(offset);
        let after = &text[offset..];
        let mut end = offset;
        for (i, c) in after.char_indices() {
            if !is_word(c) {
                break;
            }
            end = offset + i + c.len_utf8();
        }
        if start == end {
            // Clicou num não-palavra: seleciona o grafema clicado.
            self.previous_boundary(text, offset.saturating_add(1))..self.next_boundary(text, offset)
        } else {
            start..end
        }
    }
}

/// Um `apply_edit` invertível (pilha de undo do frontend).
#[derive(Debug, Clone)]
pub struct UndoRecord {
    pub range: Range<usize>,
    pub removed: String,
    pub inserted: String,
    pub selection_before: Range<usize>,
    pub reversed_before: bool,
}

/// Texto novo após substituir `range` por `replacement` (cópia contígua —
/// é o que a fronteira `apply_edit(old, new, …)` do serviço consome).
pub fn spliced(text: &str, range: &Range<usize>, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len() - range.len() + replacement.len());
    out.push_str(&text[..range.start]);
    out.push_str(replacement);
    out.push_str(&text[range.end..]);
    out
}

pub fn clamp_boundary(text: &str, offset: usize) -> usize {
    let mut o = offset.min(text.len());
    while o > 0 && !text.is_char_boundary(o) {
        o -= 1;
    }
    o
}

pub fn floor_boundary(text: &str, offset: usize) -> usize {
    clamp_boundary(text, offset)
}

pub fn ceil_boundary(text: &str, offset: usize) -> usize {
    let mut o = offset.min(text.len());
    while o < text.len() && !text.is_char_boundary(o) {
        o += 1;
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_is_one_grapheme_step() {
        let b = Buffer::default();
        let text = "ab\r\ncd";
        // cursor depois do \n (byte 4): anterior é antes do \r (byte 2).
        assert_eq!(b.previous_boundary(text, 4), 2);
        assert_eq!(b.next_boundary(text, 2), 4);
    }

    #[test]
    fn emoji_zwj_is_not_split() {
        let b = Buffer::default();
        let text = "x👨‍👩‍👧y";
        // 👨‍👩‍👧 = um cluster de grafemas.
        let after_x = "x".len();
        let after_family = "x👨‍👩‍👧".len();
        assert_eq!(b.next_boundary(text, after_x), after_family);
        assert_eq!(b.previous_boundary(text, after_family), after_x);
    }

    #[test]
    fn word_boundaries_skip_punctuation() {
        let b = Buffer::default();
        let text = "ola, mundo novo";
        // Ctrl+Right: início da próxima palavra. Ctrl+Left: início da palavra.
        assert_eq!(b.next_word_boundary(text, 0), 5);
        assert_eq!(b.next_word_boundary(text, 3), 5);
        assert_eq!(b.next_word_boundary(text, 5), 11);
        assert_eq!(b.previous_word_boundary(text, 10), 5);
        assert_eq!(b.previous_word_boundary(text, 5), 0);
        assert_eq!(b.previous_word_boundary(text, 11), 5);
    }

    #[test]
    fn word_at_selects_word() {
        let b = Buffer::default();
        let text = "veja [[minha-nota]] aqui";
        let at = "veja [[minha".len();
        assert_eq!(&text[b.word_at(text, at)], "minha");
    }

    #[test]
    fn spliced_replaces_range() {
        assert_eq!(spliced("abcd", &(1..3), "XY"), "aXYd");
        assert_eq!(spliced("abcd", &(4..4), "!"), "abcd!");
    }
}
