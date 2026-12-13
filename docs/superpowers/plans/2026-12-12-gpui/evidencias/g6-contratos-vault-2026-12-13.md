# G6 — Veredito dos Contratos F4 §3.6 (Settings/Workspace) + §3.3 (Operações de Vault)

**Commit julgado:** `66eba1c` (master, merge de gpui/f4-service-vault)
**Base anterior:** `5c87edf` (G5 — contrato índice)
**Worktree isolada:** `/tmp/qa-g6-contracts`
**Data:** 2026-12-13

---

## 1. Esqueleto e Preparação

- [x] Worktree isolada criada em `66eba1c`
- [x] Diff confirmado vs `5c87edf` — apenas `nexus-service` + 3 linhas em `nexus-gpui/src/editor/mod.rs` (braço `VaultChanged{}`)
- [x] Spec F4 §3.6, §3.3, §3.5 lida
- [x] Evidências do autor conferidas (relatório final do Backend: 356 passed/1 ignored, 4 gates exit 0)

---

## 2. §3.6 — Settings e Workspace State

### 2.1 Settings (espelha nexus-storage)
- [x] Formato idêntico ao storage existente — JSON pretty, mesma struct `Settings`
- [x] `load_settings()` / `save_settings(&mut self)` (desvio: `&mut self` vs `&self` da spec — serviço mantém cópia viva)
- [x] Construtor `new_with_settings_path` + acessor `settings()` (testes/perfis; padrão segue storage)

### 2.2 Workspace State
- [x] `workspace_state()` / `remember_workspace()` — chave por vault root
- [x] Favoritos, recentes, expandidos persistidos (round-trip real nos testes)

### 2.3 Testes de persistência
- [x] Round-trip Settings verificado (`settings_round_trip_uses_the_storage_format`)
- [x] Round-trip Workspace verificado (`remember_workspace_round_trips_and_is_keyed_by_vault`, `favorites_and_recent_notes_persist_across_services`)

---

## 3. §3.3 — Operações de Vault

### 3.1 Criação
- [x] `create_vault`, `create_note`, `create_folder` — colisões numeradas (`nome 1`), erro tipado `InvalidName`/`NotADirectory`
- [x] `create_link_note` / `resolve_link` — cria ao lado da nota origem, resolve `[[link]]`

### 3.2 Mutação
- [x] `rename` → devolve novo rel + emite `VaultChanged` + reescreve paths no workspace
- [x] `duplicate`, `move` — colisão com sufixo numérico; mesma pasta é no-op
- [x] Colisões → erro tipado (`InvalidName`, `NotFound`, `NotADirectory`, `NotANote`, `InvalidPath`), **nunca** sobrescrita silenciosa

### 3.3 Lixeira (trash completo)
- [x] `trash`, `list_trash`, `restore`, `purge` — ciclo completo testado

### 3.4 Diário e Templates
- [x] `open_daily` respeitando settings (`daily_folder`, `daily_template`) — nota existente nunca reescrita
- [x] Templates descobertos na pasta configurada

### 3.5 VaultChanged
- [x] Emitido nos casos certos (create/rename/move/duplicate/trash/restore/purge + `open_daily`)
- [x] Payload: `VaultChanged { rel }` — `rel` é o caminho **novo** (ou o removido na lixeira)

---

## 4. §3.5 — Confirmação de Ausência

- [x] `save_async`, `recovery`, `resolve_conflict` **não** implementados no serviço
- [x] Apenas variante de evento `VaultChanged` existe em `ServiceEvent` (conforme spec §3.5 — fatia 15)

---

## 5. Fronteira e Desvios

### 5.1 Fronteira vs `5c87edf`
- [x] `grep egui|gpui|eframe` em `nexus-service/src` → **vazio** (confirmado)
- [x] `core/storage/ui` intocados — sem diff vs `5c87edf`
- [x] Apenas `nexus-service` + braço exaustivo `VaultChanged{}` no gpui (3 linhas em `editor/mod.rs`)

### 5.2 Desvios do Autor (para julgamento)
1. **`save_settings(&mut self)` vs `&self` da spec** — **ACEITO**: serviço mantém cópia viva de `Settings` para `workspace_state`/`recent_notes`/`toggle_favorite`/`push_recent` verem a mudança imediata; arquivo JSON idêntico ao storage
2. **Construtor extra `new_with_settings_path` + `settings()`** — **ACEITO**: testes e perfis alternativos; caminho padrão segue `nexus_storage::settings::settings_path()`
3. **Resync extra pós-mutação §3.3** (índice/revision + favorites/recent/expanded/last_note) — **ACEITO**: índice sincronizado via `open_and_sync` (SQLite + memória), `revision` bumped, workspace paths reescritos — garante que busca/metadados/conexões enxergam o resultado imediato
4. **Braço `VaultChanged{}` no gpui** (comportamento nulo) — **ACEITO**: mesmo padrão do G5 (`IndexStateChanged{}`), sem mudança de comportamento; frontend decidirá fechar/reabrir abas na fatia seguinte

---

## 6. Gates e Testes (Worktree Isolada)

- [x] `cargo fmt --check` (workspace) — exit 0
- [x] `cargo build --workspace` — build completo ok (target dir separado)
- [x] `cargo test --workspace` — **356 passed / 1 ignored** (match esperado)
- [x] `cargo clippy -p nexus-service -- -D warnings` — exit 0 (serviço limpo)

**Contagens confirmadas:**
- nexus-service: 63 passed (51 base + 12 novos: 7 índice + 5 grafo)
- nexus-core: 113 passed
- nexus-storage: 55 passed
- nexus-gpui: 44 passed (sem regressão)
- nexus-ui (egui): 81 passed / 1 ignored (pré-existente)
- **Total workspace: 356 passed / 1 ignored**
- 4 gates exit 0

---

## 7. Veredito

**Status:** `APROVADO` no contrato F4 §3.6/§3.3 em `66eba1c`.

### Cenários Testados
- Passou: §3.6 Settings/Workspace — formato idêntico ao storage, round-trip real, cópia viva aceita, workspace chaveado por vault
- Passou: §3.3 Operações de Vault — create/rename/move/duplicate/trash/restore/purge/daily/templates/links; colisões tipadas, nunca sobrescrita silenciosa; VaultChanged emitido nos casos certos
- Passou: §3.5 ausente — apenas variante `VaultChanged` no evento, save_async/recovery/resolve_conflict não vazaram
- Passou: Fronteira limpa vs `5c87edf` — apenas nexus-service + 3 linhas exaustivas no gpui; grep egui/gpui/eframe vazio; core/storage/ui intocados
- Passou: 4 gates verdes, 356 testes passed / 1 ignored no workspace isolado

### Bugs Encontrados
- Nenhum bloqueante. Único desvio aceito: `save_settings(&mut self)` vs `&self` da spec (cópia viva necessária para workspace/recent/toggle verem a mudança imediata; arquivo JSON idêntico ao storage).

### Riscos Residuais
- `save_settings` persiste SQLite só na abertura/rebuild (declarado, aceito — persistência de workspace é best-effort)
- `VaultChanged` ainda é no-op no gpui até os painéis da fatia 4a consumirem o evento
- Gestos físicos, X11 e IME CJK seguem `PENDENTE-AMBIENTE` com passo exato (não bloqueiam este julgamento)

---

## 8. Artefatos
- `g6-gate-fmt.out` — `cargo fmt --check` exit 0
- `g6-gate-clippy.out` — `cargo clippy -p nexus-service -- -D warnings` exit 0
- `g6-gate-build.out` — build workspace completo ok (target dir `/home/void/.cargo-target/qa-g6`)
- `g6-gate-test.out` — 356 passed / 1 ignored
- `g6-diff-vs-5c87edf.patch` — diff apenas nexus-service + 3 linhas gpui
- `g6-grep-boundary.out` — grep egui/gpui/eframe em nexus-service/src → vazio
- `g6-tests-service.out` — 63 testes nexus-service (incl. 12 novos §3.6/§3.3)
- `g6-tests-workspace.out` — contagem completa por crate