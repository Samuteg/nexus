//! QA/G0 — testes focados da fronteira char↔byte do nexus-service (F1).
//! Arquivo temporário copiado para crates/nexus-service/tests/ na execução.
use nexus_core::markdown::{highlight_ranges, HighlightKind};
use nexus_service::completion::CompletionKind;
use nexus_service::service::{apply_edit, detect_completion, EditorService, ServiceError};
use nexus_storage::vault::Vault;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("qa-g0-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn qa_b01_completion_multibyte_before_and_inside_wikilink() {
    // Emoji (4 bytes), CJK (3 bytes) e acento (2 bytes) ANTES do gatilho,
    // e acento DENTRO da query. O replace_range deve estar em bytes e cair
    // exatamente sobre "[[café" — sem panic e sem offset de char vazando.
    let text = "🙂 東京 naïve [[café";
    let cursor = text.len();
    assert!(text.is_char_boundary(cursor));
    let sug = detect_completion(text, cursor).expect("gatilho [[ detectado");
    assert_eq!(sug.kind, CompletionKind::WikiLink);
    assert!(text.is_char_boundary(sug.replace_range.start));
    assert!(text.is_char_boundary(sug.replace_range.end));
    let replaced = &text[sug.replace_range.clone()];
    assert_eq!(replaced, "[[café", "replace_range deve cobrir só o gatilho+query");
    assert_eq!(sug.label, "café");
}

#[test]
fn qa_b02_completion_tag_after_multibyte() {
    let text = "東京 café #impôrtante";
    let sug = detect_completion(text, text.len()).expect("gatilho # detectado");
    assert_eq!(sug.kind, CompletionKind::Tag);
    assert!(text.is_char_boundary(sug.replace_range.start));
    assert!(text.is_char_boundary(sug.replace_range.end));
    assert_eq!(&text[sug.replace_range.clone()], "#impôrtante");
}

#[test]
fn qa_b03_apply_edit_unicode_delta_and_selection() {
    // Substitui um caractere CJK por emoji: prefixo/sufixo não podem cortar UTF-8.
    let old = "ab世界cd";
    let new = "ab世🌟cd";
    let out = apply_edit(old, new, &[], new.len());
    assert!(old.is_char_boundary(out.delta.range.start));
    assert!(old.is_char_boundary(out.delta.range.end));
    assert_eq!(&old[out.delta.range.clone()], "界");
    assert_eq!(out.delta.insertion, "🌟");
    let mut rebuilt = String::new();
    rebuilt.push_str(&old[..out.delta.range.start]);
    rebuilt.push_str(&out.delta.insertion);
    rebuilt.push_str(&old[out.delta.range.end..]);
    assert_eq!(rebuilt, new);
    assert!(new.is_char_boundary(out.selection_byte));
    assert_eq!(out.selection_byte, new.len());
}

#[test]
fn qa_b04_apply_edit_highlights_invalidated_with_multibyte() {
    let old = "🙂 東京 **velho** fim";
    let new = "🙂 東京 **novo** fim";
    let hs = highlight_ranges(old);
    assert!(hs.iter().any(|h| h.kind == HighlightKind::Bold));
    let out = apply_edit(old, new, &hs, 20);
    assert!(!out.invalidated_highlights.is_empty(), "bold antigo deve ser invalidado");
    for r in &out.invalidated_highlights {
        assert!(old.is_char_boundary(r.start));
        assert!(old.is_char_boundary(r.end));
    }
    assert!(new.is_char_boundary(out.selection_byte));
}

#[test]
fn qa_b05_highlights_in_range_unicode_window() {
    let dir = temp_dir("hl");
    let path = dir.join("nota.md");
    let text = "# Título 🎉\n\ncafé **東京** e [[🙂 link]]\n\n**fim**\n";
    std::fs::write(&path, text).unwrap();
    let vault = Vault::open(dir).unwrap();
    let service = EditorService::new(vault);
    let mut note = service.open_note_at(&path).unwrap();
    assert_eq!(note.text, text);
    assert!(note.highlights().iter().any(|s| s.kind == HighlightKind::Bold));
    assert!(note.highlights().iter().any(|s| s.kind == HighlightKind::WikiLink));
    //Janela que começa depois de multibyte e cobre o meio da linha.
    let start = text.find("café").unwrap();
    let end = text.find("fim").unwrap() + 3;
    assert!(text.is_char_boundary(start));
    assert!(text.is_char_boundary(end));
    let spans = note.highlights_in_range(start..end);
    assert!(!spans.is_empty());
    for s in &spans {
        assert!(text.is_char_boundary(s.byte_range.start));
        assert!(text.is_char_boundary(s.byte_range.end));
    }
    assert!(spans.iter().any(|s| s.kind == HighlightKind::Bold));
}

#[test]
fn qa_b06_conflict_returns_disk_text_and_does_not_overwrite() {
    let dir = temp_dir("conflict");
    let path = dir.join("nota.md");
    let disk = "conteúdo no disco éste\nlinha 2\n";
    std::fs::write(&path, disk).unwrap();
    let vault = Vault::open(dir.clone()).unwrap();
    let mut service = EditorService::new(vault);
    let result = service.save("nota.md", "minha edição local 🇵🇱", "base antiga");
    match result {
        Err(ServiceError::ConflictDetected { rel, disk_text, local_text }) => {
            assert_eq!(rel, "nota.md");
            assert_eq!(disk_text, disk, "disk_text deve trazer o conteúdo real do disco");
            assert_eq!(local_text, "minha edição local 🇵🇱");
        }
        other => panic!("esperado ConflictDetected, obtido {other:?}"),
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), disk, "disco NÃO pode ser sobrescrito");
    let events = service.poll_events();
    assert!(format!("{events:?}").contains("ExternalChangeDetected"));
}

#[test]
fn qa_b07_crlf_preserved_on_open() {
    let dir = temp_dir("crlf");
    let path = dir.join("nota.md");
    let text = "# Título\r\n\r\nlinha **b**\r\n";
    std::fs::write(&path, text).unwrap();
    let vault = Vault::open(dir).unwrap();
    let note = EditorService::new(vault).open_note_at(&path).unwrap();
    assert_eq!(note.text, text, "CRLF preservado byte a byte");
}
