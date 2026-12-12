//! QA/G0 — smoke test completo via API de serviço (F1).
//! Copiado para crates/nexus-service/tests/ na execução.
use nexus_service::service::{apply_edit, EditorService, ServiceError};
use nexus_storage::vault::Vault;
use std::fs;
use std::path::PathBuf;

fn temp_vault(name: &str) -> (PathBuf, Vault) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("qa-g0-smoke-{}-{}-{}", name, std::process::id(), n));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let vault = Vault::open(dir.clone()).unwrap();
    (dir, vault)
}

#[test]
fn qa_s01_open_edit_save_restart_persists() {
    // 1. Vault com notas seed
    let (dir, vault) = temp_vault("persist");
    fs::write(dir.join("Nota.md"), "# Título\n\nCorpo **original**\n").unwrap();

    // 2. Abrir via serviço (simula abertura no egui)
    let mut service = EditorService::new(vault);
    let mut note = service.open_note("Nota.md").unwrap();
    assert!(note.text.contains("Corpo **original**"));
    assert!(!note.highlights().is_empty());

    // 3. Editar (simula digitação do usuário)
    let original = note.text.clone();
    let edited = original.replace("original", "editado ✅");
    let highlights = note.highlights();
    let _outcome = apply_edit(&original, &edited, highlights, edited.len());
    assert!(_outcome.delta.insertion.contains("editado"));
    note.text = edited.clone();

    // 4. Salvar via serviço
    service.save("Nota.md", &note.text, &original).unwrap();
    let events = service.poll_events();
    assert!(format!("{events:?}").contains("SaveFinished"));

    // 5. Verificar no disco (persistência)
    let disk = fs::read_to_string(dir.join("Nota.md")).unwrap();
    assert_eq!(disk, edited, "disco deve refletir a edição");
    assert!(disk.contains("editado ✅"));

    // 6. "Reiniciar": novo serviço, abrir novamente
    let vault2 = Vault::open(dir.clone()).unwrap();
    let mut service2 = EditorService::new(vault2);
    let note2 = service2.open_note("Nota.md").unwrap();
    assert_eq!(note2.text, edited, "após reiniciar, conteúdo persiste");
    assert!(note2.text.contains("editado ✅"));
}

#[test]
fn qa_s02_external_conflict_detected_disk_unchanged() {
    // Vault com nota
    let (dir, vault) = temp_vault("conflict");
    let original_disk = "Conteúdo no disco 🇵🇱\nLinha 2\n";
    fs::write(dir.join("Nota.md"), original_disk).unwrap();

    // Frontend abre e edita localmente
    let mut service = EditorService::new(vault);
    let mut note = service.open_note("Nota.md").unwrap();
    let original = note.text.clone(); // == original_disk
    let edited = original.clone() + "\nMinha edição local\n";
    let _outcome = apply_edit(&original, &edited, note.highlights(), edited.len());
    note.text = edited.clone();

    // Antes de salvar, arquivo muda no disco (conflito externo)
    fs::write(dir.join("Nota.md"), "CONTEÚDO EXTERNO MODIFICADO\n").unwrap();

    // Save deve falhar com ConflictDetected e NÃO sobrescrever
    let result = service.save("Nota.md", &note.text, &original);
    match result {
        Err(ServiceError::ConflictDetected { disk_text, local_text, .. }) => {
            assert_eq!(disk_text, "CONTEÚDO EXTERNO MODIFICADO\n");
            assert_eq!(local_text, edited);
        }
        other => panic!("esperado ConflictDetected, obtido {other:?}"),
    }

    // Disco permanece com a versão externa
    let disk = fs::read_to_string(dir.join("Nota.md")).unwrap();
    assert_eq!(disk, "CONTEÚDO EXTERNO MODIFICADO\n");
}

#[test]
fn qa_s03_conflict_detected_emits_external_change_event() {
    let (dir, vault) = temp_vault("event");
    fs::write(dir.join("Nota.md"), "base").unwrap();
    let mut service = EditorService::new(vault);
    let note = service.open_note("Nota.md").unwrap();
    let original = note.text.clone();
    fs::write(dir.join("Nota.md"), "externo").unwrap();
    let _ = service.save("Nota.md", "local", &original);
    let events = service.poll_events();
    assert!(format!("{events:?}").contains("ExternalChangeDetected"));
}
