# Veredito G5 — Contrato F4 §3.1/§3.2 (índice e grafo)

- **Commit julgado:** `5c87edf` (merge em `gpui/f4-panels`; pais `8a4f1e6` + `5f9fce6`)
- **Contrato:** `1157ddc` (§3.1), `f741282` (§3.2), `5f9fce6` (doc `lib.rs`)
- **Data:** 2026-12-13
- **QA:** agente QA
- **Formato:** §3 da spec QA (comando, exit, commit, ambiente)

> Arquivo escrito incrementalmente; todas as seções foram preenchidas. Artefatos `g5-*` na mesma pasta.

## 1. Status

**`APROVADO`** no commit `5c87edf`. Nenhum bug bloqueante, maior ou menor no contrato julgado; 4/4 gates exit 0 em worktree isolado; 344 testes passaram, 1 ignorado (pré-existente).

## 2. Ambiente e comandos-base

- Repo: `/home/void/Projects/nexus`, branch `gpui/f4-panels`, HEAD `5c87edf`
- `git log -1 --format='%H%n%P%n%s'` → `5c87edfd…` / `8a4f1e6… 5f9fce6…` / `merge(gpui): contrato F4 §3.1+§3.2 do nexus-service (índice e grafo)`
- Árvore limpa (`git status --porcelain` vazio) no início do julgamento
- Ambiente: máquina `Kronos`, `WAYLAND_DISPLAY=wayland-0`, `XDG_SESSION_TYPE=wayland`, `DISPLAY=unset`; commit testado `5c87edf`
- Gates rodados em `/home/void/Projects/nexus/app` (workspace Cargo), não na raiz do repo; rodada válida no worktree isolado `/tmp/qa-g5-contract`

## 3. Fidelidade à spec F4 §3.1/§3.2 e decisões do CTO

### 3.1 Serviço de índice (§3.1 + §3.8.1/§3.8.4)

**Passou.** Implementação em `nexus-service/src/index_service.rs` (pub) + `service.rs` (internos):

- `search(&mut self, query, limit) -> Result<Vec<SearchHit>, ServiceError>`: usa `Index::search` real (FTS5/SQLite com fallback), `limit` explícito, `IndexNotReady` tipado quando índice ausente.
- `tags() -> Vec<(String, usize)>`: `Index::all_tags`, ordenado por frequência.
- `note_meta(rel) -> Option<NoteMeta>`: tags, headings, words, chars, mtime (e `rel`/`title` extras, inofensivos).
- `tasks(&TaskFilter) -> Result<TaskPage, ServiceError>`: filtra/ordena como `app.rs::filter_sort_tasks`; `TaskFilter` espelha **exatamente** os enums e campos de `app.rs:332-366` (`TaskPriorityFilter`, `TaskDueFilter`), mais fiel que o esboço da spec. `TaskItem.line: usize` por linha (§3.8.4). `TaskPage.revision: u64`.
- `index_state() -> IndexState`: `IndexPhase::Ready | Building{done,total}` + `revision: u64`.
- Decisão §3.8.1: `EditorService::new` abre/migra SQLite (`index::open_or_migrate`) e sincroniza por mtime; build em background em `rebuild_index` com progresso via `ServiceEvent::IndexStateChanged`; `persist()` no `Done`.
- Decisão §3.8.4: offsets em bytes em todo o contrato; headings/tarefas por **linha** (`usize`); conversão linha→byte fica no frontend.
- Regras gerais §3: bytes ✓, erros tipados ✓ (`ServiceError::IndexNotReady`, nenhum `String` solto novo), `limit` ✓, `revision`/`signature` baratos ✓.

### 3.2 Serviço de grafo (§3.2)

**Passou.** Implementação em `nexus-service/src/graph_service.rs`:

- `connections(rel) -> Result<Connections, ServiceError>`: `backlinks`, `outgoing` (com alvo resolvido), `related` por tags em comum (top 6, ordem contagem desc + rel).
- `graph_snapshot(limit) -> Result<GraphSnapshot, ServiceError>`: `{signature, nodes{rel,title,tags,orphan}, edges, truncated}`; arestas não-direcionadas normalizadas (`a <= b`) sem duplicata; `truncated = limit < total`; aresta com extremo cortado é descartada.
- `orphans() -> Vec<String>`: por rel ordenado.
- `signature`: `DefaultHasher` sobre rel+tags+links+contagem de órfãs, mesma ideia de `ui/graph.rs::signature`; muda após edição+save (teste).

### 3.3 Regras gerais (erros tipados, limit/truncated, signature/revision barata)

**Passou.** Detalhado em 3.1/3.2. `ServiceError` em `service.rs:39-56` tem `InvalidUtf8`, `ConflictDetected`, `Io`, `IndexNotReady`; `From<String>` mapeia para `Io` (não cria variante solta). `limit/truncated` explícitos em busca e grafo.

## 4. Testes novos (12: 7 índice + 5 grafo)

**Passou (por leitura dos nomes e pela suíte; contagem final no aguardo do gate `test`).**

7 em `index_service.rs:371-503`:
1. `index_is_ready_at_open_with_revision`
2. `search_finds_by_content_and_by_title`
3. `search_respects_limit_and_tag_query`
4. `tags_return_counts_sorted_by_frequency`
5. `note_meta_has_headings_by_line_and_counts`
6. `tasks_filter_by_priority_project_due_and_done`
7. `rebuild_emits_progress_and_finishes_ready`

5 em `graph_service.rs:205-303`:
1. `connections_split_backlinks_outgoing_and_related`
2. `graph_snapshot_has_nodes_edges_and_flags_orphans`
3. `graph_snapshot_limit_truncates_and_drops_dangling_edges`
4. `graph_signature_changes_after_edit_and_save`
5. `orphans_exclude_linked_notes`

Cobertura pedida pelo CTO: busca conteúdo/título/`#tag`/limite ✓; rebuild com progresso até `Ready` ✓; filtros de tarefas (prioridade/projeto/prazo/concluídas) ✓; backlinks/outgoing/related ✓; truncamento com aresta pendente descartada ✓; signature mudando após edição+save ✓; órfãs ✓. Vault temporário semeado por `temp_dir(tag)` com PID + contador atômico.

## 5. Gates do workspace

**Primeira tentativa inválida (descartada):** rodada na árvore compartilhada de `/home/void/Projects/nexus` deu `fmt exit=0, build exit=0, test exit=101, clippy exit=101`. Causa: o Frontend está editando a fatia 4a em paralelo no mesmo checkout — `app/crates/nexus-gpui/src/panels.rs` (untracked) e `editor/mod.rs`, `shell.rs`, `widgets.rs` (modified) entraram durante a rodada; `editor/mod.rs:297` passou a chamar `crate::panels::byte_offset_of_line` antes de `main.rs` declarar `mod panels`. Esse estado não é o commit julgado e não é defeito do contrato.

**Rodada válida:** worktree isolado `/tmp/qa-g5-contract` em `5c87edf` (limpo, sem `panels`), `CARGO_TARGET_DIR=/home/void/Projects/nexus/app/target`, 4 gates com `--workspace --locked`. Saídas `g5-gate-clean-*.out`, resumo `g5-gates-clean-summary.txt`.

| Gate | Comando (em `/tmp/qa-g5-contract/app`) | Exit | Evidência |
|---|---|---|---|
| fmt | `cargo fmt --all -- --check` | 0 | `g5-gate-clean-fmt.out` |
| build | `cargo build --workspace --locked` | 0 (8m00s) | `g5-gate-clean-build.out` |
| test | `cargo test --workspace --locked` | 0 | `g5-gate-clean-test.out` |
| clippy | `cargo clippy --workspace --locked -- -D warnings` | 0 (20,68s) | `g5-gate-clean-clippy.out` |

Resumo: `g5-gates-clean-summary.txt`.

Contagens por crate (de `g5-gate-clean-test.out`):

| Crate | passed | failed | ignored |
|---|---:|---:|---:|
| nexus (UI) | 113 | 0 | 0 |
| nexus-core | 55 | 0 | 0 |
| nexus-gpui | 44 | 0 | 0 |
| nexus-service | 51 | 0 | 0 |
| nexus-storage | 81 | 0 | 1 |
| **Total** | **344** | **0** | **1** |

Os 12 novos aparecem individualmente como `ok` no log (`index_service::tests::*` 7, `graph_service::tests::*` 5). `nexus-service` 51 = 39 base + 12 novos; `nexus-gpui` 44 inalterado. O `1 ignored` é o teste pré-existente de storage, sem relação com este delta.

## 6. Desvios declarados

- (a) braço `IndexStateChanged{..}=>{}` em `nexus-gpui/src/editor/mod.rs:328`: **Passou**. São 3 linhas (2 de comentário + 1 braço), necessário para o `match` exaustivo compilar após a extensão de `ServiceEvent`; nenhuma mudança de comportamento (o shell só liga painéis em onda seguinte).
- (b) `save()` atualiza índice em memória+revision, SQLite só no rebuild/abertura: **Passou**. `service.rs:341-354` faz `index.upsert(rel,text)` + `revision += 1`, sem `persist()`. `new()` → `open_or_migrate` → `open_and_sync` (mtime-aware, espelha no SQLite) em `index.rs:1483-1517/1323-1331`; `persist()` em `poll_index` (`index_service.rs:260-266`). Comportamento declarado bate com o código. Risco: queda antes do rebuild perde a persistência da edição, mas o open por mtime reconstrói do disco.
- (c) `Building` só no rebuild explícito, abertura síncrona como no egui: **Passou**. `new()` síncrono; `begin_build`/`spawn_build` apenas em `rebuild_index()` (`index_service.rs:221-227`). Coberto por `rebuild_emits_progress_and_finishes_ready`.
- (d) `NoteMeta`/`Connections` só `Clone+Debug`: **Passou e justificado**. `Heading` (`nexus-core/src/markdown.rs:33`), `Backlink` e `SearchHit` (`nexus-storage/src/index.rs:162-175`) derivam só `Clone+Debug`; não há `Eq` para derivar. Não afeta o contrato (painéis só leem).

## 7. Fronteira

- `grep -rniE 'egui|gpui|eframe' app/crates/nexus-service/src`: **Passou com ressalva**. Nenhuma dependência ou chamada de toolkit; apenas 2 comentários doc em `service.rs:14` e `:311` dizendo "spike GPUI", ambos do commit `9a1bf91` (adendo pré-F4, blamado), **não introduzidos por este delta**.
- diff `core/storage/ui` vs `28159a9`: **Passou**. `git diff --stat 28159a9 HEAD -- app/crates/nexus-core app/crates/nexus-storage app/crates/nexus-ui` → vazio.
- Delta exato do contrato: `git diff --stat 28159a9 5f9fce6 -- app/crates/nexus-service` → 5 arquivos, 903 inserções/7 remoções (`events.rs`, `graph_service.rs`, `index_service.rs`, `lib.rs`, `service.rs`); `git diff --stat 28159a9 5f9fce6 -- app/crates/nexus-gpui` → só `editor/mod.rs`, 3 inserções (item a). `git diff 8a4f1e6 HEAD -- app/crates/nexus-gpui` confirma as mesmas 3 linhas introduzidas pelo merge. Restante de `nexus-gpui` em `28159a9..HEAD` são as fatias 1/2 já julgadas no G4.

## 8. Bugs encontrados

**Nenhum.** Sem severity bloqueante, maior ou menor no contrato `5c87edf`.

Ressalva não-bug: o `grep egui|gpui|eframe` em `nexus-service/src` não é literalmente vazio — há 2 comentários doc com a palavra "GPUI" em `service.rs:14` e `:311`, ambos de `9a1bf91` (adendo pré-F4, verificado por `git blame`). Não são dependência, chamada ou código de toolkit e não foram introduzidos pelo contrato.

## 9. Riscos residuais

- **Persistência (desvio b):** `save()` só atualiza índice em memória + `revision`; SQLite é espelhado na abertura (`open_and_sync` por mtime) e no rebuild. Uma queda entre save e rebuild deixa o SQLite defasado, mas a próxima abertura reconstrói do disco. Declarado e aceito pelo CTO, não bloqueante.
- **Evento ainda não consumido (desvio a):** `IndexStateChanged` é produzido pelo serviço, mas o braço no gpui é no-op até os painéis da fatia 4a existirem. Sem perda de funcionalidade hoje; precisa ser ligado quando o Frontend integrar.
- **Concorrência na árvore compartilhada:** durante este julgamento o checkout de `/home/void/Projects/nexus` recebeu edições parciais da fatia 4a (`panels.rs` untracked, `editor/mod.rs`/`shell.rs`/`widgets.rs` modificados, sem `mod panels` em `main.rs`), o que derrubou a primeira rodada de gates. O veredito está fixado no worktree isolado `/tmp/qa-g5-contract` em `5c87edf`; quando a fatia 4a fechar, os gates devem ser repetidos no master resultante.
- **Pendências de ambiente do G1/G3/G4** (gestos físicos, X11, IME CJK) permanecem `PENDENTE-AMBIENTE` com passo exato; não fazem parte deste contrato e não bloqueiam este veredito.

## 10. Veredito final

**APROVADO** para o contrato F4 §3.1/§3.2 em `5c87edf`. Fidelidade à spec e às decisões do CTO confirmada, 12 testes novos verdes, 4 gates verdes em árvore isolada, fronteira limpa (só serviço + 3 linhas no gpui). Destrava o uso do contrato pelos painéis na fatia 4a, com as ressalvas acima registradas.
