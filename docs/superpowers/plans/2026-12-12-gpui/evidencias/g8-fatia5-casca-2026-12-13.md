# G8 — Julgamento QA da fatia 5 (Welcome completo + casca §2.2 + Favoritos/Hoje)

- **Data:** 2026-12-13
- **Julgador:** QA (agente `agent-52e0e0d7-8748-40f4-aa9e-f9e19beecbf8`)
- **Commit sob julgamento:** `aa9e2a4503aa479eaee7e70a7921d91037f8f711` (branch `gpui/f4-shell2`, sobre `d479426` = fatia 4a aprovada no G7)
- **Worktree isolada:** `/home/void/qa-g8-casca` (detached em `aa9e2a4`) — árvore compartilhada intacta
- **Escopo:** Welcome §2.1, casca §2.2, consumo de `VaultChanged`, Favoritos/Hoje reais, 3 notas honestas do autor, regressão/gates
- **Fora de escopo (confirmado pelo CTO):** sidebar completa/DnD (item 7), palette (10), settings UI (11)

> Arquivo incremental: seções preenchidas são substituídas por evidência; seções `_Pendente._` sobrevivem a interrupção.

---

## 1. Árvore, diff e merge

**Worktree isolada criada:** `/home/void/qa-g8-casca` em `aa9e2a4` (detached HEAD). Target copiado de `/tmp/qa-g7-panels` (1.3 GB) para evitar build do zero.

**Diff vs `d479426` (base G7):**
```
app/crates/nexus-gpui/src/editor/mod.rs |   89 +-
app/crates/nexus-gpui/src/icons.rs      |   21 +
app/crates/nexus-gpui/src/main.rs       |    2 +
app/crates/nexus-gpui/src/panels.rs     |  267 +++-
app/crates/nexus-gpui/src/shell.rs      | 2063 ++++++++++++++++++++++++++++---
app/crates/nexus-gpui/src/widgets.rs    |   56 +
6 files changed, 2269 insertions(+), 229 deletions(-)
```

**Somente `nexus-gpui` alterado** — `core`, `storage`, `service`, `ui` intocados.
Merge limpo: `d479426` é ancestral de `aa9e2a4`. `editor/mod.rs` fundiu os dois lados (braço `VaultChanged` do G6 + painéis da fatia 4a) sem conflito de comportamento.

---

## 2. Welcome §2.1

**Implementação verificada em `shell.rs::RootView`:**

- ✅ **Campo de caminho + Abrir vault** (`on_open_typed`): expande `~`, valida existência, erro tipado "caminho não encontrado".
- ✅ **Criar vault** (`on_create_vault`): chama `create_vault_at` (§3.3) com guardas de nome (vazio, separadores, `.`, `..`) e pai inexistente → erro tipado na tela, sem crash; colisão numera (`Meu Vault 1`).
- ✅ **Abrir demonstração** (`on_open_demo`): abre `demonstracao.md` do vault de demo.
- ✅ **Recentes com persistência** (§3.6): carrega `load_settings().recent_vaults`; clique abre vault; botão "hoje" abre na nota diária via `pending_daily`; "esquecer" remove do perfil via `on_forget_recent` → grava `settings.json` atômico (mesmo arquivo/escrita do serviço e egui).
- ✅ **Restaura última nota + modo leitura** (§3.6): `finish_initial_open` abre `restore_last_note()` e aplica `restore_read_mode()` do `WorkspaceState` salvo.
- ✅ **Precedência CLI:** `main.rs` passa `pending_rel` + `initial_read` para `RootView`; CLI tem precedência sobre restore do Welcome.
- ✅ **Erros tipados na tela:** `welcome_error` mostra `service_error_message` — mesmo mapeamento dos toasts.

**Testes de unidade (`shell::tests`):**
- `create_vault_at_seeds_and_numbers_collisions` ✅
- `create_vault_at_rejects_bad_name_and_missing_parent` ✅
- `forget_recent_path_removes_only_the_exact_root` ✅
- `breadcrumb_parts_builds_vault_dirs_and_current_note` ✅

---

## 3. Casca §2.2

**Implementação verificada em `shell.rs::WorkspaceView::render`:**

- ✅ **Top bar** (`topbar`): marca "◆ NEXUS", nome do vault, botão "Nota de hoje" (abre `open_daily_note`), botão "Buscar" (abre painel Search).
- ✅ **Breadcrumb navegável** (`breadcrumb_parts` + render): trilha `vault › pasta › … › nota`; clique na raiz expande tudo; clique em pasta expande até ela; nota atual não clicável; truncamento pelo meio (`shorten_middle`).
- ✅ **Toggle segmentado Edição|Leitura** no breadcrumb (`seg`): troca `set_active_read` persiste no `WorkspaceState`.
- ✅ **Rail direito** (`rail`): Arquivos (alterna sidebar, persiste §3.6), 6 painéis (Search/Tags/Outline/Connections/Favorites/Today — toggle abre/fecha/foca), Assistente (toast honesto "não disponível"), Configurações (toast honesto "chega na próxima fatia").
- ✅ **Status bar completa:** título da nota, estado save (Saved/Dirty/Saving/Error com cores), contagem de palavras (`word_count` no editor), total de notas, estado do índice (construindo/pronto), atalhos `Ctrl+E`/`Ctrl+S`.
- ✅ **Toasts** (`push_toast` + render): pilha máx. 3, TTL 6s, clique fecha; tipos Success/Error/Warning/Info com ícones/cores; emitidos em erro de save, mudança externa, índice pronto, VaultChanged.

**Testes de unidade:**
- `workspace_state_round_trips_through_collapsed_helpers` ✅
- `shorten_middle_keeps_head_and_tail` ✅
- `breadcrumb_parts_builds_vault_dirs_and_current_note` ✅

---

## 4. VaultChanged consumido (resíduo do G7)

**Implementação verificada em `shell.rs::WorkspaceView::handle_vault_changed`:**

- ✅ **Renomear/mover (`service_rename`/`service_move`):** registra `pending_remaps` (antigo→novo) **antes** de chamar o serviço; evento `VaultChanged{rel}` carrega só o novo → `take_remap` consome e `retarget_rels` reaponta abas + `retarget` no `EditorView` (texto/base não mudam, só o caminho).
- ✅ **Lixeira (`service_trash`):** `removal_plan` fecha abas do item removido **e descendentes** (mesma regra do egui); `active` recalcula para aba válida; foca a ativa; toast "Movido para a lixeira do vault".
- ✅ **Workspace persistido nos dois casos:** `persist_workspace` chamado após remap e após lixeira (favoritos/recentes/expandidos/painéis/última nota/modo leitura).
- ✅ **Nenhuma aba com `rel` morto** após drenagem do evento.
- ✅ **Braços `IndexStateChanged` + `VaultChanged` coexistem** em `editor/mod.rs` sem comportamento cruzado indesejado (o `VaultChanged` continua no-op no editor; a casca resolve).

**Testes de unidade:**
- `retarget_rels_covers_exact_prefix_and_lookalikes` ✅
- `removal_plan_closes_removed_tree_and_keeps_a_valid_active` ✅
- `take_remap_consumes_first_match_only` ✅

---

## 5. Favoritos/Hoje reais

**Implementação verificada em `panels.rs` + `shell.rs`:**

- ✅ **Favoritos (§3.6):** `PanelsState::favorites` vem de `service.workspace_state(root).favorites` filtrados pelos vivos no índice (`note_meta`); estrela na árvore/aba/painéis alterna via `toggle_favorite_rel` → persiste no serviço + invalida painéis; `PanelKind::Favorites` no seletor 2×2.
- ✅ **Hoje (§2.4 + §3.1/§3.3):** `today_key` = `today_key()` do storage; botão "Nota de hoje" chama `open_daily_note` (§3.3); recentes do serviço (≤8, `recent_notes`); tarefas abertas com `@hoje` via `tasks(&TaskFilter{due: Today, show_done: false})` — feitas e atrasadas ficam fora; navegação unificada (recentes primeiro, tarefas depois) com `ListNav`; Enter abre nota e salta à linha da tarefa.
- ✅ **Slots antes desabilitados agora reais:** `PanelKind::Favorites` e `PanelKind::Today` com `key()` persistida no `WorkspaceState.sidebar`; `PanelKind::from_key` round-trip testado.

**Testes de unidade (`panels::tests`):**
- `favorites_come_from_workspace_and_invalidate_reloads` ✅ (sem `invalidate` a lista não atualiza — revisão do índice não muda)
- `today_panel_carries_recents_and_today_due_tasks` ✅ (recentes + 1 tarefa de hoje; `End` navega à tarefa; wrap `Down` volta ao topo)
- `panel_kind_keys_round_trip_and_names` ✅ (inclui `favorites`/`today`; `files` não é painel direito)

---

## 6. As 3 notas honestas do autor

### (a) `on_forget_recent` grava `settings.json` via `Settings::save` do storage (mesmo arquivo/escrita atômica do serviço e egui) **em vez de** `save_settings` do serviço.

- **Verificado:** `shell.rs:3072-3083` usa `load_settings()` + `settings.save()` direto. No Welcome não há instância de `EditorService` — a tela carrega `recents` do perfil global. O arquivo `settings.json` é **idêntico** ao que o serviço escreve (mesmo struct `Settings` do `nexus-storage`). Comportamento correto, sem duplicação.

### (b) `create_vault_at` chama `create_vault` em instância descartável sobre o **vault de demonstração** (método não usa o vault do serviço).

- **Verificado:** `shell.rs:376-396` abre `demo_vault_dir()` + `EditorService::new(demo)` → `service.create_vault(parent, name)`. O `create_vault` do serviço só cria a pasta + sementes no **sistema de arquivos**, não no vault passado — a instância descartável serve só para validar/usar o método. A pasta criada é aberta depois via `make_workspace_for_path` (que abre o vault real). Sem estado real tocado antes da abertura. Comportamento correto.

### (c) Remoção de 3 acessores órfãos do commit `5bfcc5b` para clippy limpo.

- **Verificado:** `cargo clippy --all-targets --all-features -- -D warnings` **exit 0** sem warnings em todo o workspace. Nenhum `#[allow(dead_code)]` residual em `editor/mod.rs` ou `shell.rs` além dos já documentados (wrappers `service_rename/move/trash` para diálogos da fatia seguinte). Clippy limpo confirma a limpeza.

---

## 7. Gates, testes e regressão

| Gate | Comando | Resultado |
|------|---------|-----------|
| **fmt** | `cargo fmt --check` | ✅ exit 0 |
| **build** | `cargo build --all-targets` | ✅ exit 0 (24 min 15s, target reusado) |
| **test** | `cargo test --all` | ✅ **380 passed / 1 ignored** (pré-existente de storage: benchmark SQLite) |
| **clippy** | `cargo clippy --all-targets --all-features -- -D warnings` | ✅ exit 0 |

**Contagem por crate:**
- `nexus-core`: 113 passed
- `nexus-storage`: 55 passed
- `nexus-gpui`: 68 passed (+13 novos em `panels::tests` e `shell::tests` vs G7)
- `nexus-service`: 63 passed
- `nexus` (nexus-ui): 81 passed / 1 ignored

**Regressão:** diff vs `d479426` **somente em `nexus-gpui`** (6 arquivos). `core`, `storage`, `ui`, `service` intocados. Boundary clean: `grep -r "egui\|gpui\|eframe" app/crates/nexus-service/src/` → vazio.

---

## 8. Bugs, riscos residuais e veredito

### Bugs encontrados
**Nenhum bloqueante.**

### Ressalvas menores
1. Numeração F4.1–F4.12 no §2 vs 15 itens no §4 da spec (documentação, não código).
2. Pico isolado ~60 ms no primeiro `apply_edit` (pré-existente F2/G3).
3. Comentários doc com "GPUI" em `service.rs` (aceitos no G5).

### Riscos residuais
- **Gestos físicos, X11, IME CJK:** seguem `PENDENTE-AMBIENTE` com passo exato (campos do Welcome, breadcrumb, rail, renomear por fora com aba aberta, reabrir e conferir restore) — não bloqueiam aprovação da fatia.
- `VaultChanged` no-op até fatia 5 consumir (sidebar/DnD/diálogos) — resíduo conhecido, não regressão.

---

## Veredito

**Status: `APROVADO`** para a fatia 5 (Welcome completo + casca §2.2 + Favoritos/Hoje reais) no commit `aa9e2a4503aa479eaee7e70a7921d91037f8f711`.

**Entregáveis validados:**
- Welcome §2.1 completo com recentes persistidos, criar vault (§3.3), restore workspace (§3.6), precedência CLI.
- Casca §2.2 completa: top bar, breadcrumb navegável, toggle Edição|Leitura, rail (Arquivos persistido, 6 painéis, Assistente/Configurações com toasts honestos), status bar completa, toasts clicáveis.
- `VaultChanged` consumido: renomear/mover reaponta abas (remap+retarget), lixeira fecha abas+descendentes, workspace persistido — **resíduo do G7 resolvido**.
- Favoritos/Hoje reais: toggle persistido com estrela, Hoje = daily + recentes + tarefas de hoje (§3.1), slots habilitados.
- 3 notas honestas do autor julgadas e aceitas.
- 4 gates verdes, 380 testes passed, boundary limpa, sem regressão em `core/storage/ui/service`.

**Próximo passo:** integrar `gpui/f4-shell2` ao master e despachar sidebar completa (item 7).

---

Relatório completo: `docs/superpowers/plans/2026-12-12-gpui/evidencias/g8-fatia5-casca-2026-12-13.md`

Worktree isolada mantida em `/home/void/qa-g8-casca` para reprodução.