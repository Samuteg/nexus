# G18 — Julgamento QA do contrato §3.5 no serviço (pré-requisito da fatia 15)

- **Data:** 2026-12-15
- **Commit julgado:** `139d3bf` (branch `gpui/f4-svc-conflict`)
- **Base:** `9bfc541` (master; 532 passed / 1 ignored após G17 loop1)
- **Commits:** `139d3bf` único — `feat(service): contrato §3.5 de save assíncrono, conflito e recovery (F4)`
- **Worktree isolada:** `/tmp/opencode/nexus-f4-conflict` (julgada, `git status --short` vazio, HEAD `139d3bf`)
- **Worktree auxiliar:** `/tmp/opencode/qa-g18-scratch` (somente para 2 testes extras, ver §7)
- **Diff `9bfc541..139d3bf`:** 6 arquivos, 764 inserções / 19 remoções
  - `nexus-service`: `events.rs` (+16/−1), `lib.rs` (+7/−1), `service.rs` (+68/−9), `session_service.rs` (novo, +676)
  - `nexus-gpui`: `editor/mod.rs` (+4/−1), `shell.rs` (+12) — desvio declarado

## 1. Fronteira e desvio declarado

- `git diff --name-only 9bfc541..139d3bf` confirma **só 6 arquivos**, todos em `nexus-service` e `nexus-gpui`.
- `git diff --stat ... -- app/crates/nexus-core app/crates/nexus-storage app/crates/nexus-ui app/crates/nexus-egui` → **vazio**. core/storage/ui vazios, egui intocado. ✓
- Desvio `nexus-gpui` conferido linha a linha, é **exatamente** o declarado e é necessário à compilação (a nova variante `ServiceEvent::RecoveryAvailable` torna o `match` em `EditorView` e `WorkspaceView` não exaustivo, e os 3 erros novos precisam de braço em `service_error_message`):
  - `editor/mod.rs`: `ServiceEvent::RecoveryAvailable { .. } => {}` somado ao braço vazio `IndexStateChanged | VaultChanged`. **Nenhuma UI nova.**
  - `shell.rs`: 3 braços em `service_error_message` (`NoActiveConflict`, `SaveQueueClosed`, `PendingSaveLost` com mensagens em pt-BR) + 1 braço vazio `RecoveryAvailable { .. } => {}` com comentário. **Nenhuma UI nova.**
- Aceito como necessário e mínimo; não é feature na fatia, é ajuste de exaustividade.

## 2. Gates canônicos (fmt / build / test / clippy)

Worktree isolada limpa `/home/void/qa-g18-conflict`, HEAD `139d3bf`, `git status --short` vazio. Logs `g18b-gate-*.out`/`.exit` nesta pasta.

| Gate | Comando | Exit |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | **0** |
| build | `cargo build --workspace --locked` | **0** |
| test | `cargo test --workspace --locked` | **0** |
| clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | **0** |

- Contagem do teste: **543 passed / 1 ignored**. Por crate: `nexus-core` 113, `nexus-service` **74**, `nexus-gpui` **220**, `nexus-storage` 55, `nexus-ui` 81 (+1 ignored), alvos de integração 0. Confere o relato do autor (base 532 → 543; service 74).
- Nota de método: a primeira rodada (logs `g18-gate-*`) falhou com `No space left on device` porque o target ficou em `/tmp` (tmpfs de 1,9 G). Relancei com `CARGO_TARGET_DIR` no disco principal (`/home/void/Projects/nexus/app/target`), sem qualquer mudança de código. Ambiente, não defeito da entrega.

## 3. Contrato §3.5 — leitura do código

- `save_async` (`session_service.rs:52`): compara conteúdo com `base_text` **antes** de enfileirar; se divergir, `register_conflict` + `ConflictDetected` e **nada entra na fila** (`pending_saves` intacto). Captura `expected_mtime` e submete `SaveJob` ao `SaveWorker` do storage (sem fork).
- `flush` (`:99`): `mem::replace` troca o worker por um `SaveWorker::spawn()` novo **antes** de fechar o antigo, `worker.shutdown()` drena todos os desfechos (espera limitada a 5 s), aplica cada um e devolve `(rel, resultado)` por nota pendente; `PendingSaveLost` se alguma nota pendente não tiver desfecho.
- `resolve_conflict` (`:136`): delega ao `ConflictResolver` existente. `Local` e `Merged` gravam via `vault().save` + índice + `SaveFinished`; `External` adota o disco sem escrever; todos limpam conflito e journal. Sem conflito → `NoActiveConflict`. Erro de I/O mantém o conflito registrado para nova tentativa.
- Recovery: `write_recovery` (`:215`) valida o `rel` e grava atômico via `write_note_at(..., false)` em `.nexus/recovery/<hash>.md`; `check_recovery` (`:228`) devolve `None` para journal vazio/ilegível; `discard_recovery` (`:240`) idempotente; `clear_recovery_if_saved` (`:281`) só apaga se `journal == saved_text`.
- `announce_recoveries` (`:358`) roda no `EditorService::new` e emite `RecoveryAvailable` só para journal não obsoleto (conteúdo ≠ disco); `recovery_announced` evita repetir evento.
- `save` síncrono (`service.rs:396`): conflito chama `register_conflict` (antes: só emitia `ExternalChangeDetected`); sucesso chama `clear_recovery` + remove conflito.
- `poll_events` chama `poll_saves` antes do `poll_index`: desfechos do worker entram antes do progresso do índice.
- `SaveWorker::shutdown` (`save_queue.rs:255`) faz `drop(tx)`, espera o worker (teto 5 s) e `rx.try_iter().collect()` — devolve todo desfecho já produzido; base do `flush` não perder resultados no caso normal.

## 4. Julgamento critério a critério

1. **Gates canônicos** — ver §2 (logs `g18b-gate-*.out`/`.exit`).
2. **3 `ResolutionChoice` ponta a ponta** — `resolve_local_keeps_local_text_and_clears_conflict_and_journal` (`:476`), `resolve_external_adopts_disk_without_writing` (`:508`), `resolve_merged_combines_disjoint_edits_using_the_frontend_base` (`:524`). Cada teste altera o arquivo **por fora** (`fs::write`) antes de `save(...)` registrar conflito, e chama `resolve_conflict` no próprio `EditorService`: `Local` grava e preserva o texto local (conferido no disco), `External` adota o disco sem escrever (conferido por `fs::read_to_string`), `Merged` faz three-way com a base do frontend. `sync_save_conflict_never_overwrites_and_protects_local_in_journal` (`:446`) prova que o conflito **nunca sobrescreve silencioso** e protege o local no journal. ✓
3. **Ciclo recovery e journal divergente** — `recovery_roundtrip_preserves_bytes_and_discard_is_idempotent` (`:543`) usa CRLF + emoji (`linha á\r\nsegunda\r\nfim 🙂`), confere `is_file()` no journal e discard idempotente; `confirmed_save_clears_the_recovery_journal` (`:558`) prova que save síncrono limpa o journal. A divergência async está em `async_save_preserves_a_newer_recovery_draft` (`:593`): journal mais novo que o texto enfileirado **sobrevive** ao desfecho da escrita antiga; `clear_recovery_if_saved` (`:281`) só apaga quando `journal == saved_text`. ✓
4. **`save_async` + `flush`** — `async_save_flush_persists_reports_and_clears_matching_journal` (`:570`): `flush` devolve um resultado por nota, disco persistido, journal limpo quando igual, `pending_saves` vazio, evento `SaveFinished`. `flush` (`:99`) faz `mem::replace` com `SaveWorker::spawn()` **antes** de `shutdown()` do antigo; `SaveWorker::shutdown` (`save_queue.rs:255`) fecha `tx`, espera o worker com teto de 5 s e drena `rx.try_iter()`. Fila reaberta utilizável: confirmado por teste extra na worktree auxiliar (§7). ✓
5. **Fronteira** — core/storage/ui vazios, egui intocado, desvio gpui mínimo e necessário (§1). ✓

## 5. Bugs encontrados

Nenhum que reprove a entrega. Todos os critérios numerados do pedido passaram.

## 6. Riscos residuais

- `PendingSaveLost` é devolvido se `SaveWorker::shutdown` bater o teto de 5 s antes do desfecho. Por design: a falha é **informada**, nunca silenciosa; não é tratada como defeito.
- `clear_recovery`/`discard_recovery` são best-effort em alguns caminhos; um journal órfão pode sobreviver, mas `announce_recoveries` não repete o evento (`recovery_announced`). Limpeza de journal órfão depende de ação explícita do frontend.
- `RecoveryAvailable` ainda não tem banner no GPUI (os dois braços vazios são intencionais); a UI que consome o evento é a fatia 15, fora deste julgamento.
- **Não testado:** corrida temporal real de `mtime` entre `save_async` e uma escrita externa (o desfecho `Conflict` é coberto por `worker_conflict_outcome_registers_a_resolvable_conflict`, mas sem simulação de tempo). Divergência de texto pré-fila, sim, coberta por `async_save_conflict_fails_fast_without_enqueueing`.
- Gestos físicos/visuais: não aplicáveis ao contrato de serviço; a conferência visual do banner fica para a fatia 15.

## 7. Testes extras do julgamento (worktree auxiliar)

- Worktree `/home/void/qa-g18-scratch` em `139d3bf` + **um teste adicionado apenas no scratch**; o código julgado em `/home/void/qa-g18-conflict` continua intacto.
- `g18_flush_reopens_queue_and_a_second_save_works`: `save_async` → `flush` (Ok, disco = "um") → `save_async` de novo → `flush` (Ok, disco = "dois"). Confirma que `flush` troca o worker por um novo antes de fechar o antigo e que a fila reaberta aceita e persiste um segundo save. Resultado: **1 passed / 0 failed**.

## 8. Veredito

**APROVADO** em `139d3bf` — libera a UI da fatia 15. Nenhum merge realizado por esta mensagem.

Registro de ambiente: o target foi reaproveitado do repositório principal para não estourar o tmpfs de `/tmp`; nenhum arquivo de código foi alterado nas worktrees julgadas, somente esta evidência em `docs/` e o teste extra na worktree auxiliar.
