# G19 — Julgamento QA da fatia 15 da F4 (UI de conflito/recovery/autosave, §2.12)

- **Data:** 2026-12-15
- **Commit julgado:** `b11d590` (branch `gpui/f4-conflict-ui`), HEAD da worktree isolada `/home/void/qa-g19-conflict-ui`, `git status --short` vazio
- **Base:** `5de5750` (master, 543 passed / 1 ignored após G18)
- **Commits:** `38184ed` (modelo puro), `304ad98` (sessão na aba), `5c753c7` (banners/tick/flush), `9677137` (toast + journal demo), `b11d590` (let-unit-value no close). Todos com trailer `Co-authored-by: OpenBot`.
- **Diff `5de5750..b11d590`:** 7 arquivos, 2165 inserções / 55 remoções
  - `nexus-gpui`: `session_ui.rs` (novo, 256), `editor/mod.rs` (+733/−?), `shell.rs` (+609/−?), `settings.rs` (+9/−?), `main.rs` (+18/−?)
  - `app/Cargo.toml` do crate: +6 (dev-dependency gpui/test-support)
  - `app/Cargo.lock`: +578/−11 (58 pacotes novos, ver §1)

## 1. Fronteira e churn do Cargo.lock

- `git diff --stat 5de5750..b11d590 -- app/crates/nexus-core app/crates/nexus-storage app/crates/nexus-ui app/crates/nexus-service app/crates/nexus-egui` → **vazio**. service/core/storage/ui intocados, egui intocado. ✓
- O diff toca **só `nexus-gpui`** e os 2 arquivos de manifesto/lock. ✓
- **Dev-dependency:** `[dev-dependencies] gpui = { ..., features = [..., "test-support"] }`, mesma rev do gpui de produção (`66c3bc7`). É necessária para `#[gpui::test]`/`TestAppContext` montar o `EditorView` real sobre vault temporário em disco, sem janela. Sem ela, os 6 testes de integração da sessão na aba não compilam.
- **Cargo.lock:** 578 linhas novas, 11 removidas, **58 pacotes novos** na árvore de teste (`criterion`, `proptest`, `clap`, `env_logger`, `perf-event*`, `plotters`, `gpui_bench_metrics`, `borsh`, `rand`, `regex`, etc.) trazidos pela feature `test-support`. As 11 remoções são só desambiguações de versão em listas de dependências (`"itertools 0.14.0"` → `"itertools"` etc.), sem bump de versão de pacote de produção.
- **Julgamento do churn:** **aceito, com ressalva registrada**. O custo é de manifesto/lock, não de binário: `cargo build --workspace --locked` compilou normalmente e `grep -cE 'Compiling (criterion|proptest|gpui_bench_metrics|perf-event)'` no log de build deu **0** (a feature só unifica em `cargo test`). Alternativa real existe (extrair um controlador de sessão headless testável com `#[test]` puro, como o próprio `session_ui.rs`, e deixar os testes de wiring para o G2 manual), mas exigiria refatorar o `EditorView` e deixaria o acoplamento banner↔serviço sem cobertura automatizada. Para esta fatia, que fecha a F4 com wiring novo, o tradeoff é razoável; recomendo registrar a dívida para F5 se o lock voltar a ser revisado.

## 2. Gates canônicos (fmt / build / test / clippy)

Worktree isolada limpa `/home/void/qa-g19-conflict-ui`, HEAD `b11d590`, workspace em `app/`, `CARGO_TARGET_DIR` no disco principal (evita o tmpfs de 1,9 G que travou o G18). Logs `g19-gate-*.out`/`.exit` nesta pasta.

| Gate | Comando | Exit |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | **0** |
| build | `cargo build --workspace --locked` | **0** |
| test | `cargo test --workspace --locked` | **0** |
| clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | **0** |

- Contagem do teste: **553 passed / 1 ignored**. Por crate: `nexus-core` 113, `nexus-storage` 55, `nexus-gpui` **230**, `nexus-service` 74, `nexus-ui` 81 (+1 ignored). Confere o relato do autor (base 543 → 553; gpui 220 → 230).
- Os 10 testes novos no gpui são 6 `#[gpui::test]` em `editor/mod.rs` + 4 `#[test]` em `session_ui.rs`. Todos aparecem como `ok` no log: `resolve_conflict_three_choices_apply_outside_funnel`, `external_notice_keep_then_conflict_and_load_adopts_disk`, `recovery_restore_is_dirty_without_saving_and_discard_clears_journal`, `autosave_tick_submits_only_after_interval_and_flush_close_persists`, `flush_before_close_conflict_keeps_disk_and_marks_banner`, `save_error_banner_retries_after_io_recovers`, mais os 4 do modelo puro.

## 3. Leitura do código (wiring)

- `session_ui.rs`: modelo puro, sem toolkit e sem relógio próprio (`Instant` injetado). `external_banner(dirty)` (57), `recovery_decision` (107), `autosave_due` (123), `recovery_write_due` (142), constantes 500 ms / 2 s (136/138).
- `editor/mod.rs`: `on_service_event` (537) classifica `SaveFinished`/`ExternalChangeDetected`/`RecoveryAvailable`; `submit_save_async` (1500) usa `save_async` do serviço, conflito vira banner, IO vira erro com retry; `autosave_tick` (1543) desarma no erro; `recovery_tick` (1567) escreve via `write_recovery`, falha best-effort; `flush_saves` (1631)/`flush_before_close` (1648) drenam; `replace_text_outside_funnel` (1672) troca texto SEM undo e limpa as pilhas de propósito; `resolve_conflict_choice` (1688), `load_external_version` (1720), `keep_external_version` (1750), `check_recovery_now` (1757), `restore_recovery` (1773), `discard_recovery` (1784), `retry_save` (1797).
- `shell.rs`: `session_tick` (4662) percorre todas as abas no relógio de 200 ms (`start_session_tick`, 4702) com `clamp_autosave_ms(settings_working.autosave_ms)`; `flush_all_saves` (4725) submete sujo de todas as abas e drena; banners pintados em `session_banners` (4849) entre breadcrumb e editor (9025); botões ligam às ações (4750 a 4844); `on_window_should_close` (9335) e `on_quit_action` (9383) drenam antes de sair; Ctrl+Q registrado na raiz (main.rs:417).
- `settings.rs`: `FIELD_STATUS autosave_ms` agora diz "aplicado ao vivo + persistido" e o teste correspondente foi atualizado; valor clampado em `clamp_autosave_ms` (223).

## 4. Julgamento critério a critério

1. **4 gates canônicos** — §2, todos exit 0 na forma completa, contagens conferidas. ✓
2. **Conflito, 3 escolhas no disco** — `resolve_conflict_three_choices_apply_outside_funnel` altera o arquivo por fora (`vault().save`), chama `save_now()` (conflito), aplica `Local`/`External`/`Merged` via `resolve_conflict` do serviço e confere: `disk_text() == resolved`, `saved_text == resolved`, limpo, banner sai, cursor preservado por byte, pilhas vazias. Local preserva a linha local, External adota a externa, Merged tem as duas. `sync_save_conflict_*` do G18 garante nunca sobrescrever silencioso. Scratch QA confirmou que um save **depois** de resolver não conflita de novo (§5). ✓
3. **Externo carregar/manter** — `external_notice_keep_then_conflict_and_load_adopts_disk`: limpo + divergência = aviso externo; `keep_external_version` não mexe na base (continua `"base\n"`) e a próxima edição/save cai em conflito, disco intocado; `load_external_version` adota o disco via `open_note` do serviço e fica limpo sem banner. ✓
4. **Recovery** — `recovery_restore_is_dirty_without_saving_and_discard_clears_journal`: journal igual ao disco é obsoleto e descartado sem banner; journal com CJK/emoji (`rascunho 🐴`) oferece; restaurar entra sujo, `saved_text` continua do disco, `disk_text()` inalterado (não salva sozinho) e journal permanece até save/descarte; descartar numa vista nova limpa o journal no serviço. Scratch QA confirmou que `recovery_tick` escreve o journal no disco após 500 ms de silêncio e respeita o throttle de 2 s (§5). ✓
5. **Autosave, journal throttled, flush e banners de erro** — `autosave_tick_submits_only_after_interval_and_flush_close_persists`: dentro de 900 ms não dispara, no intervalo submete ao `save_async`, em voo não duplica, `flush_before_close` persiste no disco e limpa `pending_save_text`. `flush_before_close_conflict_keeps_disk_and_marks_banner`: erro ao fechar devolve `Err`, aba fica aberta com banner de conflito, disco intacto. `save_error_banner_retries_after_io_recovers`: IO negado gera banner com retry, `retry_save` salva após permissão restaurada. `PendingSaveLost` herdado do G18 é mapeado por `service_error_message` (G18 §1). `RecoveryAvailable` na aba ativa é tratado em `on_service_event` sem toast duplicado (commit 9677137). ✓
6. **Fronteira e capturas** — §1, core/storage/service/ui/egui intactos. 8 capturas em `/home/void/OpenBot/Shared/Transfers/be6bdad8-9492-4270-b671-2643db06635d/` (`conflict|external|recovery|save-error` × `dark|light`) conferidas: banners com os botões corretos (3 no conflito, 2 no externo, 2 no recovery, 1 retry no erro), posição entre breadcrumb e editor, tema dark/light coerente. O corte à direita da janela (baseline do G16) aparece nas capturas, sem registrar como regressão. ✓

## 5. Testes extras QA (worktree scratch, não parte da entrega)

Worktree `/home/void/qa-g19-scratch` (código idêntico a `b11d590` + 2 testes adicionados pela QA), mesmo `CARGO_TARGET_DIR`. Log `g19-scratch-extra.out`/`.exit`.

- `qa_g19_save_after_resolve_does_not_reconflict`: após `Merged`, salvar nova edição com `save_now()` dá `Ok`, disco contém `resolved + "depois\n"`. **2 passed** no total (o outro abaixo).
- `qa_g19_recovery_tick_writes_journal_to_disk_with_throttle`: 499 ms não escreve; 500 ms escreve `base\nrascunho 🐴\n` no journal via `check_recovery`; 2_400 ms não reescreve (throttle); 2_600 ms após nova edição reescreve com o texto novo. **passed**.
- Comando: `cargo test --locked -p nexus-gpui qa_g19 -- --nocapture` → exit 0, `2 passed; 0 failed; 230 filtered out`.

## 6. Bugs encontrados

Nenhum que reprove a fatia. Todos os 6 critérios do pedido passaram, com evidência de disco e testes nomeados.

## 7. Riscos residuais

- **Cargo.lock / churn de teste (baixo, julgado aceito):** 58 pacotes dev-only, +578 linhas. Build de produção não os compila (confirmado no log). Alternativa de refatoração registrada em §1 para F5.
- **Flush na saída best-effort (baixo, paridade com egui):** `on_window_should_close` e Ctrl+Q chamam `flush_all_saves` mas seguem com o fechamento mesmo se algum save falhar; o egui faz o mesmo (`app.rs::flush_dirty`). A aba é mantida com banner no **fechar aba** (`flush_before_close`), que é o caso coberto por teste. Em saída, a proteção é o journal de recovery, que depende do silêncio de 500 ms; digitar e sair imediatamente pode perder a edição se nenhum autosave/journal tiver corrido. Não é regressão da fatia, mas vale acompanhar no G2.
- **`PendingSaveLost` no teto de 5 s** e journal órfão best-effort, herdados do G18.
- **PENDENTE-AMBIENTE:** gestos físicos e tempo real não marcados como testados. Passos exatos para a sessão manual: (1) abrir vault demo e editar nota; (2) alterar o `.md` por fora e salvar no editor para ver o banner de conflito com 3 botões; (3) clicar "Manter minha versão", "Usar versão do disco" e "Fazer merge" em notas separadas e conferir o arquivo no disco; (4) com nota limpa, alterar por fora e ver carregar/manter, mantendo e confirmando que a próxima edição conflita; (5) simular crash com texto sujo, reabrir e ver banner de recovery, restaurar (fica sujo, não salva sozinho) e descartar em outra nota; (6) esperar o intervalo do autosave e conferir journal em `.nexus/recovery/`; (7) fechar aba com conflito (não fecha), Ctrl+Q e fechar janela com sujo, conferindo disco. Capturas `--shot` cobrem a aparência, não esses gestos.

## 8. Veredito

**APROVADO** em `b11d590`. Libera merge e fecha a F4. Worktrees `/home/void/qa-g19-conflict-ui` e `/home/void/qa-g19-scratch` mantidas (scratch com 2 testes extras da QA), branch `gpui/f4-conflict-ui` intacta. Nenhum código da entrega alterado, nenhum merge autorizado ou realizado. Só arquivos de evidência em `docs/` e os logs `g19-*` foram escritos.
