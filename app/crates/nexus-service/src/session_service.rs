//! Sessão de edição (spec F4 §3.5): save assíncrono, conflito e recovery.
//!
//! O contrato fecha o ciclo de gravação sem toolkit de UI:
//!
//! - [`EditorService::save_async`] enfileira no `SaveWorker` do
//!   `nexus-storage` (coalescing por nota, cancelamento e re-checagem de mtime
//!   dentro do worker) — sem fork de fila no serviço. A comparação de conteúdo
//!   com a base do frontend continua síncrona: se o disco já diverge, a chamada
//!   devolve [`ServiceError::ConflictDetected`] e nada é enfileirado.
//! - [`EditorService::flush`] fecha a fila (workers pendentes terminam), aplica
//!   os desfechos e devolve `(rel, resultado)` por nota pendente. É o que o
//!   frontend chama antes de sair/fechar aba.
//! - [`EditorService::resolve_conflict`] delega ao
//!   [`ConflictResolver`](crate::conflict::ConflictResolver) existente
//!   (`Local`/`External`/`Merged`) e aplica o texto resultante: `Local` e
//!   `Merged` gravam (escolha explícita do usuário), `External` adota o disco.
//! - **Recovery é do serviço**: [`EditorService::write_recovery`] grava o
//!   rascunho sujo em `.nexus/recovery/<hash>.md` (tmp + rename),
//!   [`EditorService::check_recovery`] lê, [`EditorService::discard_recovery`]
//!   descarta. O save confirmado limpa o journal; um save assíncrono só o limpa
//!   quando o journal é exatamente o texto gravado (um rascunho mais novo,
//!   digitado durante a escrita, é preservado).
//! - [`ServiceEvent::RecoveryAvailable`] é emitido **na abertura do vault**
//!   para cada journal não obsoleto (conteúdo diferente do disco). O
//!   `open_note` continua `&self` (contrato já consumido pelo GPUI); para uma
//!   nota aberta depois, o frontend consulta [`EditorService::check_recovery`].
//!
//! Offsets e textos são bytes (UTF-8), como no resto do contrato. Erros são
//! tipados; nenhum caminho sobrescreve o disco sem escolha explícita.

use crate::conflict::{ConflictResolver, ResolutionChoice};
use crate::editor_session::ConflictContext;
use crate::events::ServiceEvent;
use crate::service::{read_note_bytes, EditorService, ServiceError};
use nexus_storage::save_queue::{SaveJob, SaveOutcome};
use nexus_storage::vault::{self, recovery_key, APP_FOLDER};
use std::path::PathBuf;
use std::time::SystemTime;

impl EditorService {
    /// Enfileira uma gravação no worker do storage (§3.5).
    ///
    /// `base_text` é a última versão do disco conhecida pelo frontend. Se o
    /// arquivo já diverge dela, a chamada falha com
    /// [`ServiceError::ConflictDetected`] (com o texto do disco) e registra o
    /// conflito para [`EditorService::resolve_conflict`]; nada é enfileirado.
    /// Caso contrário o worker re-checa o mtime antes de escrever e reporta
    /// `ExternalChangeDetected` se um editor externo vencer a corrida.
    ///
    /// O desfecho chega em [`EditorService::poll_events`] (`SaveFinished` ou
    /// `ExternalChangeDetected`) e em [`EditorService::flush`].
    pub fn save_async(
        &mut self,
        rel: &str,
        text: &str,
        base_text: &str,
    ) -> Result<(), ServiceError> {
        let path = self.vault().absolute(rel)?;
        let disk_text = read_note_bytes(&path)?;

        if disk_text != base_text {
            self.register_conflict(rel, base_text, text);
            return Err(ServiceError::ConflictDetected {
                rel: rel.to_string(),
                disk_text,
                local_text: text.to_string(),
            });
        }

        let expected_mtime = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok();
        let submitted = self.save_worker.submit(SaveJob {
            root: self.vault().root.clone(),
            rel: rel.to_string(),
            text: text.to_string(),
            sync: false,
            expected_mtime,
        });
        if !submitted {
            return Err(ServiceError::SaveQueueClosed {
                rel: rel.to_string(),
            });
        }
        self.pending_saves.insert(rel.to_string());
        self.async_bases
            .insert(rel.to_string(), base_text.to_string());
        // Um resultado antigo não vale mais: a nota está sendo regravada.
        self.save_results.remove(rel);
        Ok(())
    }

    /// Fecha a fila de escrita: espera os jobs pendentes, aplica os desfechos
    /// (eventos e índice) e devolve o resultado de cada nota que estava
    /// pendente. Uma fila nova e vazia fica pronta para o próximo save.
    ///
    /// Chamar antes de sair/fechar aba garante que nenhuma gravação some; o
    /// `SaveWorker::shutdown` é limitado a 5 s e nunca pendura a saída.
    pub fn flush(&mut self) -> Vec<(String, Result<(), ServiceError>)> {
        let pending: Vec<String> = self.pending_saves.iter().cloned().collect();
        if pending.is_empty() {
            return Vec::new();
        }
        // Troca a fila antes de fechar a antiga: o serviço continua com um
        // worker vivo e o shutdown bloqueia só até os jobs antigos terminarem.
        let worker = std::mem::replace(
            &mut self.save_worker,
            nexus_storage::save_queue::SaveWorker::spawn(),
        );
        for outcome in worker.shutdown() {
            self.apply_save_outcome(outcome);
        }
        pending
            .into_iter()
            .map(|rel| {
                let result = self
                    .save_results
                    .remove(&rel)
                    .unwrap_or(Err(ServiceError::PendingSaveLost { rel: rel.clone() }));
                (rel, result)
            })
            .collect()
    }

    /// Resolve um conflito registrado por [`EditorService::save`]/
    /// [`EditorService::save_async`], delegando ao `ConflictResolver` (§3.5).
    ///
    /// - `Local`: mantém o texto do editor e **sobrescreve** o disco (escolha
    ///   explícita do usuário).
    /// - `External`: adota a versão do disco; não escreve nada.
    /// - `Merged`: three-way merge com a base conhecida do frontend.
    ///
    /// Devolve o texto resultante (bytes preservados) e limpa o conflito e o
    /// journal de recovery da nota. Sem conflito pendente devolve
    /// [`ServiceError::NoActiveConflict`].
    pub fn resolve_conflict(
        &mut self,
        rel: &str,
        choice: ResolutionChoice,
        local: &str,
    ) -> Result<String, ServiceError> {
        let Some(base_text) = self.conflicts.get(rel).cloned() else {
            return Err(ServiceError::NoActiveConflict {
                rel: rel.to_string(),
            });
        };

        let path = self.vault().absolute(rel)?;
        let disk_text = read_note_bytes(&path)?;
        let disk_mtime = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let ctx = ConflictContext {
            rel: rel.to_string(),
            local_text: local.to_string(),
            saved_text: base_text,
            disk_text,
            disk_mtime,
            local_mtime: None,
            // A base do merge é o `saved_text` que o frontend enviou junto com
            // o save (o worker atual não carrega o journal no
            // `ConflictContext`).
            recovery_text: None,
        };
        let resolved_text = ConflictResolver::new()
            .apply_resolution(&ctx, choice)
            .resolved_text;

        match choice {
            ResolutionChoice::External => {
                // O disco vence: nada a escrever, mas índice e journal passam a
                // refletir o texto externo.
                if let Some(index) = self.index_mut() {
                    index.upsert(rel, &resolved_text);
                    self.bump_revision();
                }
                self.clear_recovery(rel);
                self.conflicts.remove(rel);
                Ok(resolved_text)
            }
            ResolutionChoice::Local | ResolutionChoice::Merged => {
                match self.vault().save(rel, &resolved_text) {
                    Ok(()) => {
                        if let Some(index) = self.index_mut() {
                            index.upsert(rel, &resolved_text);
                            self.bump_revision();
                        }
                        self.clear_recovery(rel);
                        self.conflicts.remove(rel);
                        self.push_event(ServiceEvent::SaveFinished {
                            rel: rel.to_string(),
                            success: true,
                            error: None,
                        });
                        Ok(resolved_text)
                    }
                    Err(error) => {
                        // O conflito continua registrado: a resolução pode ser
                        // tentada de novo depois de um erro de I/O.
                        self.push_event(ServiceEvent::SaveFinished {
                            rel: rel.to_string(),
                            success: false,
                            error: Some(error.clone()),
                        });
                        Err(ServiceError::Io(error))
                    }
                }
            }
        }
    }

    /// Grava o rascunho de recovery da nota (chamado pelo autosave do
    /// frontend enquanto o texto está sujo). Bytes preservados; escrita
    /// atômica via tmp + rename.
    pub fn write_recovery(&self, rel: &str, text: &str) -> Result<(), ServiceError> {
        // Valida o `rel` (mesma resolução do vault) antes de criar o journal.
        self.vault().absolute(rel)?;
        let journal_rel = recovery_rel(rel);
        vault::write_note_at(&self.vault().root, &journal_rel, text, false)
            .map_err(ServiceError::Io)
    }

    /// Texto do journal de recovery da nota, se existir e não estiver vazio.
    ///
    /// Journal vazio ou ilegível (UTF-8 inválido) devolve `None`: o journal é
    /// sempre escrito pelo serviço, então isso só acontece com arquivo
    /// corrompido, que não deve virar rascunho silenciosamente.
    pub fn check_recovery(&self, rel: &str) -> Option<String> {
        let bytes = std::fs::read(recovery_path(&self.vault().root, rel)).ok()?;
        let text = String::from_utf8(bytes).ok()?;
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    /// Descarta o journal de recovery da nota. Idempotente: journal ausente
    /// não é erro.
    pub fn discard_recovery(&mut self, rel: &str) -> Result<(), ServiceError> {
        match std::fs::remove_file(recovery_path(&self.vault().root, rel)) {
            Ok(()) => {
                self.recovery_announced.remove(rel);
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(ServiceError::Io(format!(
                "não foi possível descartar o recovery de '{rel}': {error}"
            ))),
        }
    }

    // ------------------------------------------------------------- internos

    /// Registra um conflito pendente e protege o texto local no journal.
    /// Usado pelo save síncrono e pelo desfecho `Conflict` do worker.
    pub(crate) fn register_conflict(&mut self, rel: &str, base_text: &str, local_text: &str) {
        self.conflicts
            .insert(rel.to_string(), base_text.to_string());
        // Um resultado de save anterior não descreve mais este estado.
        self.save_results.remove(rel);
        // O texto local ainda não está no disco: o journal cobre um crash
        // durante a resolução. Best-effort — o conflito é o erro principal.
        let _ = self.write_recovery(rel, local_text);
        self.push_event(ServiceEvent::ExternalChangeDetected {
            rel: rel.to_string(),
        });
    }

    /// Remove o journal de recovery da nota (save síncrono confirmado ou
    /// resolução de conflito). Best-effort: um journal que não pôde ser
    /// removido não invalida a gravação.
    pub(crate) fn clear_recovery(&mut self, rel: &str) {
        let _ = std::fs::remove_file(recovery_path(&self.vault().root, rel));
        self.recovery_announced.remove(rel);
    }

    /// Limpa o journal só quando ele contém exatamente o texto confirmado.
    /// Usado no desfecho assíncrono: se o frontend já escreveu um rascunho
    /// mais novo durante a escrita, ele é preservado.
    pub(crate) fn clear_recovery_if_saved(&mut self, rel: &str, saved_text: &str) {
        match self.check_recovery(rel) {
            Some(journal) if journal == saved_text => self.clear_recovery(rel),
            _ => {}
        }
    }

    /// Aplica um desfecho do worker: índice, journal, conflito e evento.
    pub(crate) fn apply_save_outcome(&mut self, outcome: SaveOutcome) {
        match outcome {
            SaveOutcome::Success { rel, text, .. } => {
                self.pending_saves.remove(&rel);
                self.async_bases.remove(&rel);
                self.conflicts.remove(&rel);
                if let Some(index) = self.index_mut() {
                    index.upsert(&rel, &text);
                    self.bump_revision();
                }
                self.clear_recovery_if_saved(&rel, &text);
                self.save_results.insert(rel.clone(), Ok(()));
                self.push_event(ServiceEvent::SaveFinished {
                    rel,
                    success: true,
                    error: None,
                });
            }
            SaveOutcome::Error { rel, text, error } => {
                self.pending_saves.remove(&rel);
                self.async_bases.remove(&rel);
                // O texto não chegou ao disco; o journal é a cópia de segurança.
                let _ = self.write_recovery(&rel, &text);
                self.save_results
                    .insert(rel.clone(), Err(ServiceError::Io(error.clone())));
                self.push_event(ServiceEvent::SaveFinished {
                    rel,
                    success: false,
                    error: Some(error),
                });
            }
            SaveOutcome::Conflict {
                rel,
                local_text,
                disk_text,
                ..
            } => {
                self.pending_saves.remove(&rel);
                // Base desconhecida (não deveria acontecer): usa o disco, o
                // que faz o merge ficar com o texto local em vez de inventar
                // um ancestral.
                let base = self
                    .async_bases
                    .remove(&rel)
                    .unwrap_or_else(|| disk_text.clone());
                self.register_conflict(&rel, &base, &local_text);
                self.save_results.insert(
                    rel.clone(),
                    Err(ServiceError::ConflictDetected {
                        rel,
                        disk_text,
                        local_text,
                    }),
                );
            }
        }
    }

    /// Drena desfechos do worker sem bloquear (chamado por `poll_events`).
    pub(crate) fn poll_saves(&mut self) {
        for outcome in self.save_worker.drain() {
            self.apply_save_outcome(outcome);
        }
    }

    /// Emite `RecoveryAvailable` na abertura do vault para cada journal que
    /// ainda difere do disco. Journals iguais ao disco são obsoletos (o save
    /// chegou a gravar) e não viram evento; o arquivo não é removido sem
    /// pedido explícito do frontend.
    pub(crate) fn announce_recoveries(&mut self) {
        let dir = self.vault().root.join(APP_FOLDER).join("recovery");
        if !dir.is_dir() {
            return;
        }
        let mut found = Vec::new();
        for rel in self.vault().notes.keys() {
            if self.recovery_announced.contains(rel) {
                continue;
            }
            let path = dir.join(format!("{}.md", recovery_key(rel)));
            let Ok(journal) = std::fs::read_to_string(&path) else {
                continue;
            };
            if journal.is_empty() {
                continue;
            }
            let disk = self
                .vault()
                .absolute(rel)
                .ok()
                .and_then(|p| std::fs::read_to_string(p).ok());
            if disk.as_deref() == Some(journal.as_str()) {
                continue;
            }
            found.push(rel.clone());
        }
        for rel in found {
            self.recovery_announced.insert(rel.clone());
            self.push_event(ServiceEvent::RecoveryAvailable { rel });
        }
    }
}

/// Caminho relativo do journal de recovery (dentro do vault).
fn recovery_rel(rel: &str) -> String {
    format!("{APP_FOLDER}/recovery/{}.md", recovery_key(rel))
}

/// Caminho absoluto do journal (leitura/remoção).
fn recovery_path(root: &std::path::Path, rel: &str) -> PathBuf {
    root.join(recovery_rel(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::ServiceEvent;
    use crate::service::ServiceError;
    use nexus_storage::vault::{recovery_key, Vault};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::SystemTime;

    fn temp_dir(name: &str) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("nexus-session-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Vault com uma nota já em disco (o `Vault::open` a enxerga).
    fn vault_with_note(name: &str, rel: &str, text: &str) -> (PathBuf, Vault) {
        let dir = temp_dir(name);
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, text).unwrap();
        let vault = Vault::open(dir.clone()).unwrap();
        (dir, vault)
    }

    fn service_for(dir: &Path, vault: Vault) -> EditorService {
        EditorService::new_with_settings_path(vault, dir.join("settings.json"))
    }

    fn recovery_path(dir: &Path, rel: &str) -> PathBuf {
        dir.join(".nexus")
            .join("recovery")
            .join(format!("{}.md", recovery_key(rel)))
    }

    #[test]
    fn sync_save_conflict_never_overwrites_and_protects_local_in_journal() {
        let (dir, vault) = vault_with_note("sync-conflict", "nota.md", "base");
        let mut service = service_for(&dir, vault);
        fs::write(dir.join("nota.md"), "externo").unwrap();

        let err = service.save("nota.md", "local", "base").unwrap_err();
        match err {
            ServiceError::ConflictDetected {
                rel,
                disk_text,
                local_text,
            } => {
                assert_eq!(rel, "nota.md");
                assert_eq!(disk_text, "externo");
                assert_eq!(local_text, "local");
            }
            other => panic!("esperado ConflictDetected, obtido {other:?}"),
        }
        assert_eq!(
            fs::read_to_string(dir.join("nota.md")).unwrap(),
            "externo",
            "o disco nunca é sobrescrito sem escolha explícita"
        );
        assert_eq!(service.check_recovery("nota.md"), Some("local".to_string()));
        let events = service.poll_events();
        assert!(events.contains(&ServiceEvent::ExternalChangeDetected {
            rel: "nota.md".to_string()
        }));
    }

    #[test]
    fn resolve_local_keeps_local_text_and_clears_conflict_and_journal() {
        let (dir, vault) = vault_with_note("resolve-local", "nota.md", "um\ndois");
        let mut service = service_for(&dir, vault);
        fs::write(dir.join("nota.md"), "um\nexterno").unwrap();
        let _ = service
            .save("nota.md", "local\ndois", "um\ndois")
            .unwrap_err();

        let resolved = service
            .resolve_conflict("nota.md", ResolutionChoice::Local, "local\ndois")
            .unwrap();
        assert_eq!(resolved, "local\ndois");
        assert_eq!(
            fs::read_to_string(dir.join("nota.md")).unwrap(),
            "local\ndois"
        );
        assert_eq!(service.check_recovery("nota.md"), None);
        assert!(service.conflicts.is_empty());
        let events = service.poll_events();
        assert!(events.contains(&ServiceEvent::SaveFinished {
            rel: "nota.md".to_string(),
            success: true,
            error: None
        }));
        assert!(matches!(
            service.resolve_conflict("nota.md", ResolutionChoice::Local, "x"),
            Err(ServiceError::NoActiveConflict { .. })
        ));
    }

    #[test]
    fn resolve_external_adopts_disk_without_writing() {
        let (dir, vault) = vault_with_note("resolve-external", "nota.md", "base");
        let mut service = service_for(&dir, vault);
        fs::write(dir.join("nota.md"), "externo").unwrap();
        let _ = service.save("nota.md", "local", "base").unwrap_err();

        let resolved = service
            .resolve_conflict("nota.md", ResolutionChoice::External, "local")
            .unwrap();
        assert_eq!(resolved, "externo");
        assert_eq!(fs::read_to_string(dir.join("nota.md")).unwrap(), "externo");
        assert_eq!(service.check_recovery("nota.md"), None);
        assert!(service.conflicts.is_empty());
    }

    #[test]
    fn resolve_merged_combines_disjoint_edits_using_the_frontend_base() {
        let (dir, vault) = vault_with_note("resolve-merged", "nota.md", "um\ndois\ntrês");
        let mut service = service_for(&dir, vault);
        fs::write(dir.join("nota.md"), "um\ndois\ntrês externo").unwrap();
        let _ = service
            .save("nota.md", "um local\ndois\ntrês", "um\ndois\ntrês")
            .unwrap_err();

        let resolved = service
            .resolve_conflict("nota.md", ResolutionChoice::Merged, "um local\ndois\ntrês")
            .unwrap();
        assert_eq!(resolved, "um local\ndois\ntrês externo");
        assert_eq!(
            fs::read_to_string(dir.join("nota.md")).unwrap(),
            "um local\ndois\ntrês externo"
        );
    }

    #[test]
    fn recovery_roundtrip_preserves_bytes_and_discard_is_idempotent() {
        let (dir, vault) = vault_with_note("recovery", "nota.md", "base");
        let mut service = service_for(&dir, vault);
        let draft = "linha á\r\nsegunda\r\nfim 🙂";

        service.write_recovery("nota.md", draft).unwrap();
        assert_eq!(service.check_recovery("nota.md"), Some(draft.to_string()));
        assert!(recovery_path(&dir, "nota.md").is_file());

        service.discard_recovery("nota.md").unwrap();
        assert_eq!(service.check_recovery("nota.md"), None);
        service.discard_recovery("nota.md").unwrap();
    }

    #[test]
    fn confirmed_save_clears_the_recovery_journal() {
        let (dir, vault) = vault_with_note("save-clears", "nota.md", "inicial");
        let mut service = service_for(&dir, vault);
        service.write_recovery("nota.md", "rascunho").unwrap();
        assert!(service.check_recovery("nota.md").is_some());

        service.save("nota.md", "novo", "inicial").unwrap();
        assert_eq!(service.check_recovery("nota.md"), None);
        assert_eq!(fs::read_to_string(dir.join("nota.md")).unwrap(), "novo");
    }

    #[test]
    fn async_save_flush_persists_reports_and_clears_matching_journal() {
        let (dir, vault) = vault_with_note("async-flush", "nota.md", "inicial");
        let mut service = service_for(&dir, vault);
        service.write_recovery("nota.md", "novo").unwrap();

        service.save_async("nota.md", "novo", "inicial").unwrap();
        let results = service.flush();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "nota.md");
        assert_eq!(results[0].1, Ok(()));
        assert_eq!(fs::read_to_string(dir.join("nota.md")).unwrap(), "novo");
        assert_eq!(service.check_recovery("nota.md"), None);
        assert!(service.pending_saves.is_empty());

        let events = service.poll_events();
        assert!(events.contains(&ServiceEvent::SaveFinished {
            rel: "nota.md".to_string(),
            success: true,
            error: None
        }));
    }

    #[test]
    fn async_save_preserves_a_newer_recovery_draft() {
        let (dir, vault) = vault_with_note("async-newer", "nota.md", "inicial");
        let mut service = service_for(&dir, vault);
        // Journal mais novo que o texto enfileirado: não pode ser apagado pelo
        // desfecho da escrita antiga.
        service
            .write_recovery("nota.md", "rascunho mais novo")
            .unwrap();

        service.save_async("nota.md", "gravado", "inicial").unwrap();
        let results = service.flush();
        assert_eq!(results[0].1, Ok(()));
        assert_eq!(
            service.check_recovery("nota.md"),
            Some("rascunho mais novo".to_string())
        );
    }

    #[test]
    fn async_save_conflict_fails_fast_without_enqueueing() {
        let (dir, vault) = vault_with_note("async-conflict", "nota.md", "base");
        let mut service = service_for(&dir, vault);
        fs::write(dir.join("nota.md"), "externo").unwrap();

        let err = service.save_async("nota.md", "local", "base").unwrap_err();
        assert!(matches!(err, ServiceError::ConflictDetected { .. }));
        assert!(service.pending_saves.is_empty());
        assert!(service.flush().is_empty());
        assert_eq!(fs::read_to_string(dir.join("nota.md")).unwrap(), "externo");
        assert_eq!(service.check_recovery("nota.md"), Some("local".to_string()));
    }

    #[test]
    fn worker_conflict_outcome_registers_a_resolvable_conflict() {
        let (dir, vault) = vault_with_note("worker-conflict", "nota.md", "base");
        let mut service = service_for(&dir, vault);
        fs::write(dir.join("nota.md"), "externo").unwrap();

        service.apply_save_outcome(SaveOutcome::Conflict {
            rel: "nota.md".to_string(),
            local_text: "local".to_string(),
            disk_text: "externo".to_string(),
            disk_mtime: SystemTime::UNIX_EPOCH,
            recovery_text: None,
        });

        let resolved = service
            .resolve_conflict("nota.md", ResolutionChoice::Local, "local")
            .unwrap();
        assert_eq!(resolved, "local");
        assert_eq!(fs::read_to_string(dir.join("nota.md")).unwrap(), "local");
    }

    #[test]
    fn recovery_available_is_announced_on_startup_only_when_not_stale() {
        let dir = temp_dir("recovery-available");
        fs::write(dir.join("nota.md"), "no disco").unwrap();
        fs::create_dir_all(dir.join(".nexus").join("recovery")).unwrap();
        fs::write(recovery_path(&dir, "nota.md"), "rascunho").unwrap();

        let vault = Vault::open(dir.clone()).unwrap();
        let mut service = service_for(&dir, vault);
        let events = service.poll_events();
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, ServiceEvent::RecoveryAvailable { .. }))
                .count(),
            1
        );
        assert!(events.contains(&ServiceEvent::RecoveryAvailable {
            rel: "nota.md".to_string()
        }));

        // Journal igual ao disco é obsoleto: não vira evento.
        fs::write(recovery_path(&dir, "nota.md"), "no disco").unwrap();
        let vault = Vault::open(dir.clone()).unwrap();
        let mut service = service_for(&dir, vault);
        assert!(!service
            .poll_events()
            .iter()
            .any(|e| matches!(e, ServiceEvent::RecoveryAvailable { .. })));
    }
}
