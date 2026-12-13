//! Find/replace da nota e formatação por seleção (fatia 8 da F4, spec §2.5).
//!
//! Lógica pura portada do egui (`ui/editor.rs::{find_matches,replace_range,
//! replace_all,wrap_selection}`), com UMA diferença deliberada de fronteira:
//! lá os intervalos são índices de `char`; aqui são **bytes** (todo offset do
//! GPUI/serviço é byte — adendo §3). A busca insensível faz lowercase char a
//! char mapeando cada char dobrado para o intervalo original, como no egui,
//! para texto acentuado nunca deslocar os offsets reportados.
//!
//! A UI (barra, foco, Esc) mora no `EditorView`; toda mutação de texto volta
//! ao funil único `apply_replacement` (undo por substituição).

use std::ops::Range;

/// Ocorrências não sobrepostas de `query` em `text`, em ranges de BYTES.
pub fn find_matches(text: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    if case_sensitive {
        return text
            .match_indices(query)
            .map(|(i, m)| i..i + m.len())
            .collect();
    }
    // Caminho rápido ASCII: lowercase 1:1 em bytes, offsets intactos.
    if text.is_ascii() && query.is_ascii() {
        let haystack = text.to_ascii_lowercase();
        let needle = query.to_ascii_lowercase();
        return haystack
            .match_indices(&needle)
            .map(|(i, m)| i..i + m.len())
            .collect();
    }
    // Caminho geral (espelho do egui): dobra char a char guardando, para cada
    // char dobrado, o intervalo em bytes do char original.
    let needle: Vec<char> = query.chars().flat_map(|c| c.to_lowercase()).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut haystack: Vec<char> = Vec::with_capacity(text.len());
    let mut original: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (byte_idx, ch) in text.char_indices() {
        for lower in ch.to_lowercase() {
            haystack.push(lower);
            original.push((byte_idx, byte_idx + ch.len_utf8()));
        }
    }
    let mut matches = Vec::new();
    let mut start = 0usize;
    while start + needle.len() <= haystack.len() {
        if haystack[start..start + needle.len()] == needle[..] {
            matches.push(original[start].0..original[start + needle.len() - 1].1);
            start += needle.len();
        } else {
            start += 1;
        }
    }
    matches
}

/// Substitui UM intervalo (bytes) pelo replacement, como o `replace_range`
/// do egui sobre chars. Intervalo inválido/vazio devolve o texto intacto.
/// Espelho puro do egui exercido nos testes; a UI troca pelo funil
/// `apply_replacement` (que monta o texto via `spliced` com o mesmo efeito).
#[allow(dead_code)]
pub fn replace_range_text(text: &str, range: Range<usize>, replacement: &str) -> String {
    if range.start >= range.end || range.end > text.len() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() - (range.end - range.start) + replacement.len());
    out.push_str(&text[..range.start]);
    out.push_str(replacement);
    out.push_str(&text[range.end..]);
    out
}

/// Substitui TODAS as ocorrências de uma vez (uma passada, índices originais
/// — equivalente ao `replace_all` reverso do egui, sem reconstruir a string
/// a cada match). É este texto único que entra no `apply_replacement` como
/// UMA edição só: um Ctrl+Z desfaz o substituir-tudo inteiro.
pub fn replace_all_text(text: &str, matches: &[Range<usize>], replacement: &str) -> String {
    if matches.is_empty() {
        return text.to_string();
    }
    let extra: isize = replacement.len() as isize - matches[0].len() as isize;
    let cap = (text.len() as isize + extra * matches.len() as isize).max(0) as usize;
    let mut out = String::with_capacity(cap);
    let mut cursor = 0usize;
    for m in matches {
        out.push_str(&text[cursor..m.start]);
        out.push_str(replacement);
        cursor = m.end;
    }
    out.push_str(&text[cursor..]);
    out
}

/// O resultado completo de um substituir-tudo: texto novo + o ÚNICO registro
/// de undo que o desfazer precisa para voltar ao texto anterior inteiro
/// (o inverso que o `do_undo` aplica é `range` ← `removed`). Construir o
/// registro aqui — e não deixar o funil montar um por match — é o que faz o
/// substituir-tudo ser UMA edição só, não N.
pub fn replace_all_edit(
    text: &str,
    matches: &[Range<usize>],
    replacement: &str,
    selection_before: Range<usize>,
    reversed_before: bool,
) -> (String, crate::editor::buffer::UndoRecord) {
    let new_text = replace_all_text(text, matches, replacement);
    let record = crate::editor::buffer::UndoRecord {
        range: 0..text.len(),
        removed: text.to_string(),
        inserted: new_text.clone(),
        selection_before,
        reversed_before,
    };
    (new_text, record)
}

/// Envolve `range` (bytes) com `before`/`after` e devolve o texto novo + o
/// intervalo, em bytes, do trecho envolvido (sem os marcadores). Com seleção
/// vazia insere os marcadores juntos e o intervalo é o vão entre eles —
/// comportamento do egui (`wrap_selection_*` lá, aqui em bytes).
pub fn wrap_selection(
    text: &str,
    range: Range<usize>,
    before: &str,
    after: &str,
) -> (String, Range<usize>) {
    let start = range.start.min(text.len());
    let end = range.end.min(text.len()).max(start);
    let mut out = String::with_capacity(text.len() + before.len() + after.len());
    out.push_str(&text[..start]);
    out.push_str(before);
    out.push_str(&text[start..end]);
    out.push_str(after);
    out.push_str(&text[end..]);
    let inner_start = start + before.len();
    (out, inner_start..inner_start + (end - start))
}

/// Estado da barra de find/replace. `matches` são recalculados quando a
/// chave (versão do texto, query, sensibilidade) muda — mesmo papel do
/// `match_key` (digest, query, case) do egui; `current` zera nessa troca.
#[derive(Clone, Debug)]
pub struct FindState {
    pub open: bool,
    pub query: String,
    pub case_sensitive: bool,
    pub replace: String,
    pub current: usize,
    pub matches: Vec<Range<usize>>,
    computed_for: Option<(u64, String, bool)>,
}

impl Default for FindState {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            case_sensitive: false,
            replace: String::new(),
            current: 0,
            matches: Vec::new(),
            computed_for: None,
        }
    }
}

impl FindState {
    /// Recalcula as ocorrências se texto/query/sensibilidade mudaram.
    pub fn refresh(&mut self, text: &str, text_version: u64) {
        let key = (text_version, self.query.clone(), self.case_sensitive);
        if self.computed_for.as_ref() != Some(&key) {
            self.matches = find_matches(text, &self.query, self.case_sensitive);
            self.computed_for = Some(key);
            self.current = 0;
        }
        if self.current >= self.matches.len() && !self.matches.is_empty() {
            self.current = self.matches.len() - 1;
        }
    }

    /// Rótulo da contagem como no egui: `"0 resultados"` ou `"atual / total"`.
    pub fn count_label(&self) -> String {
        if self.matches.is_empty() {
            "0 resultados".to_string()
        } else {
            format!("{} / {}", self.current + 1, self.matches.len())
        }
    }

    /// Depois do substituir-tudo o egui limpa query, replacement e matches
    /// (a barra continua aberta, vazia).
    pub fn clear_after_replace_all(&mut self) {
        self.query.clear();
        self.replace.clear();
        self.matches.clear();
        self.current = 0;
        self.computed_for = None;
    }

    /// Próximo/anterior com wrap (Enter/Shift+Enter do egui); devolve o
    /// intervalo a selecionar, sem tocar no buffer.
    pub fn step(&mut self, dir: isize) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            return None;
        }
        let len = self.matches.len() as isize;
        self.current = ((self.current as isize + dir).rem_euclid(len)) as usize;
        Some(self.matches[self.current].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- find_matches: casos do egui adaptados de char para bytes ----

    #[test]
    fn find_matches_reports_byte_ranges_with_accents() {
        // "Ávila café\nmaçã café": egui reportava chars (6,10) e (16,20) para
        // "café"; em bytes cada acento vale 2 — "café" ocupa 7..12 e 20..25.
        let text = "Ávila café\nmaçã café";
        let hits = find_matches(text, "café", false);
        assert_eq!(hits, vec![7..12, 20..25]);
        for h in &hits {
            assert_eq!(&text[h.clone()], "café");
        }
        assert_eq!(find_matches(text, "Ávila", true), vec![0..6]);
        assert!(find_matches(text, "ÁVILA", true).is_empty());
        assert_eq!(find_matches(text, "ÁVILA", false), vec![0..6]);
    }

    #[test]
    fn find_matches_is_non_overlapping_and_handles_empty_query() {
        assert_eq!(find_matches("aaaa", "aa", true), vec![0..2, 2..4]);
        assert_eq!(find_matches("aaa", "aa", true), vec![0..2]);
        assert!(find_matches("texto", "", false).is_empty());
        assert!(find_matches("", "x", false).is_empty());
        // ASCII insensível (caminho rápido) coincide com o geral.
        assert_eq!(
            find_matches("Casa CASA casa", "casa", false),
            vec![0..4, 5..9, 10..14]
        );
    }

    // ---- replace_range_text / replace_all_text (casos do egui) ----

    #[test]
    fn replace_range_substitutes_correct_range() {
        let text = "hello world";
        assert_eq!(replace_range_text(text, 0..5, "hi"), "hi world");
        assert_eq!(replace_range_text(text, 6..11, "there"), "hello there");
    }

    #[test]
    fn replace_range_handles_empty_replacement_and_invalid_range() {
        let text = "hello world";
        assert_eq!(replace_range_text(text, 0..5, ""), " world");
        assert_eq!(replace_range_text(text, 6..11, ""), "hello ");
        assert_eq!(replace_range_text(text, 20..30, "x"), text);
        assert_eq!(replace_range_text(text, 5..5, "x"), text);
    }

    #[test]
    fn replace_range_handles_accented_bytes() {
        // egui: replace_range("áé íó", 0..3 chars) == "xyíó"; em bytes o
        // intervalo equivalente é 0..5 ("áé" = 2+2 bytes, +espaço não entra).
        assert_eq!(replace_range_text("áéXíó", 0..4, "xy"), "xyXíó");
    }

    #[test]
    fn replace_all_replaces_multiple_matches() {
        let text = "cat bat cat";
        let matches = find_matches(text, "cat", true);
        assert_eq!(replace_all_text(text, &matches, "dog"), "dog bat dog");
        assert_eq!(
            replace_all_text("a b c d", &find_matches("a b c d", " ", true), "X"),
            "aXbXcXd"
        );
    }

    #[test]
    fn replace_all_handles_empty_matches_and_replacement() {
        assert_eq!(
            replace_all_text("hello world", &[], "replacement"),
            "hello world"
        );
        let matches = vec![0..5];
        assert_eq!(replace_all_text("hello world", &matches, ""), " world");
    }

    #[test]
    fn replace_all_handles_accented_characters() {
        let text = "café café";
        let matches = find_matches(text, "café", true);
        assert_eq!(replace_all_text(text, &matches, "xí"), "xí xí");
    }

    #[test]
    fn replace_all_is_one_undoable_edit() {
        // Um único UndoRecord cobre o documento todo: aplicar o inverso
        // dele (o mesmo gesto do do_undo do EditorView: trocar o range
        // inserido de volta por `removed`) restaura o texto original de
        // uma vez — não é preciso um desfazer por match.
        use crate::editor::buffer::spliced;
        let text = "gato e gato e gato";
        let matches = find_matches(text, "gato", true);
        let (new_text, record) = replace_all_edit(text, &matches, "cão", 5..5, false);
        assert_eq!(new_text, "cão e cão e cão");
        assert_eq!(record.range, 0..text.len());
        assert_eq!(record.removed, text);
        assert_eq!(record.inserted, new_text);
        let inserted_range = record.range.start..record.range.start + record.inserted.len();
        assert_eq!(spliced(&new_text, &inserted_range, &record.removed), text);
    }

    #[test]
    fn replace_all_where_replacement_contains_the_query() {
        // Uma passada só: o texto inserido não é reprocessado.
        let text = "a a";
        let matches = find_matches(text, "a", true);
        assert_eq!(replace_all_text(text, &matches, "aa"), "aa aa");
    }

    // ---- wrap_selection: casos do egui adaptados de char para bytes ----

    #[test]
    fn wrap_selection_with_empty_cursor_selects_the_inserted_slot() {
        // egui: wrap_selection("Olá mundo", 4..4 chars, "**","**") →
        // "Olá ****mundo", 6..6. Em bytes, o cursor char 4 é o byte 5.
        let (text, range) = wrap_selection("Olá mundo", 5..5, "**", "**");
        assert_eq!(text, "Olá ****mundo");
        assert_eq!(range, 7..7);
        assert_eq!(&text[range.clone()], "");
    }

    #[test]
    fn wrap_selection_preserves_a_multiline_selection() {
        let (text, range) = wrap_selection("linha um\nlinha dois\n", 0..19, "**", "**");
        assert_eq!(text, "**linha um\nlinha dois**\n");
        assert_eq!(range, 2..21);
        assert_eq!(&text[range.clone()], "linha um\nlinha dois");
    }

    #[test]
    fn wrap_selection_counts_accented_bytes_not_chars() {
        // "Ávila é aquí": egui selecionava chars 8..11 ("aqu") com link;
        // em bytes "aqu" está em 11..14 (Á=2, é=2).
        let text = "Ávila é aquí";
        let start = text.find("aqu").unwrap();
        let (out, range) = wrap_selection(text, start..start + 3, "[", "]()");
        assert_eq!(out, "Ávila é [aqu]()í");
        assert_eq!(&out[range.clone()], "aqu");
        assert_eq!(range, (start + 1)..(start + 4));
    }

    // ---- navegação/contagem do estado ----

    #[test]
    fn find_state_steps_wrap_and_labels_count() {
        let text = "um dois um dois um";
        let mut st = FindState::default();
        st.query = "um".to_string();
        st.refresh(text, 1);
        assert_eq!(st.matches.len(), 3);
        assert_eq!(st.count_label(), "1 / 3");
        assert_eq!(st.step(1), Some(8..10));
        assert_eq!(st.step(1), Some(16..18));
        assert_eq!(st.step(1), Some(0..2), "wrap no fim");
        assert_eq!(st.step(-1), Some(16..18), "wrap no começo");
        assert_eq!(st.count_label(), "3 / 3");
    }

    #[test]
    fn find_state_refreshes_only_when_key_changes() {
        let mut st = FindState::default();
        st.query = "a".to_string();
        st.refresh("banana", 1);
        assert_eq!(st.matches.len(), 3);
        st.step(1);
        assert_eq!(st.current, 1);
        st.refresh("banana", 1);
        assert_eq!(st.current, 1, "mesma chave: não recomputa nem zera");
        st.refresh("banana!", 2);
        assert_eq!(st.current, 0, "texto novo: recomputa e zera, como o egui");
        st.query = "b".to_string();
        st.refresh("banana!", 2);
        assert_eq!(st.matches, vec![0..1]);
        st.query = "zzz".to_string();
        st.refresh("banana!", 2);
        assert!(st.matches.is_empty());
        assert_eq!(st.count_label(), "0 resultados");
        assert_eq!(st.step(1), None);
    }
}
