# G10 — Veredito Fatia 7: Painel de Tarefas Completo

**Commit:** `5963e9f` (branch `gpui/f4-tasks` sobre `4991f78`)
**Data:** 2026-12-13
**Worktree isolada:** `/tmp/qa-g10-tasks`

---

## 1. Gates e Contagem de Testes

**✅ 4 gates exit 0:**

| Gate | Comando | Status |
|------|---------|--------|
| fmt | `cargo fmt --all --check` | ✅ exit 0 |
| build | `cargo build --workspace` | ✅ exit 0 (21m 56s, target limpo) |
| test | `cargo test --workspace` | ✅ exit 0 |
| clippy | `cargo clippy --workspace` | ✅ exit 0 |

**Contagem total: 401 testes passed / 1 ignored**
- nexus-ui: 113 passed
- nexus-core: 55 passed
- nexus-gpui: 89 passed (inclui 15 novos da fatia 6 + 6 novos da fatia 7)
- nexus-service: 63 passed
- nexus-storage: 81 passed / 1 ignored (bench SQLite)

---

## 2. Filtros Fiéis ao egui e Transiência

**Conforme ao código-fonte:**

- **Filtros implementados:** prioridade (Todas/Alta/Média/Baixa/Sem), projeto (todos + nomes distintos case-insensitive colapsados), prazo (Todas/Vencidas/Hoje/Sem prazo), mostrar concluídas.
- **Transiência confirmada:** no egui (`app.rs:488`), os campos `tasks_priority`, `tasks_project`, `tasks_due`, `tasks_show_done` são explicitamente documentados como "transient, never persisted". No GPUI (`panels.rs:344-349`), estes mesmos filtros são estado local da sessão (`PanelsState`), não gravados no `WorkspaceState` — mudar de sessão reseta.
- **Paridade com egui:** `sidebar.rs::task_filter_controls` expõe exatamente os mesmos 4 controles (ComboBox prioridade, projeto, prazo + checkbox mostrar concluídas). O GPUI reusa a mesma lógica via `TaskFilter` do serviço (§3.1).

---

## 3. Ordenação

**Ordem idêntica ao serviço/egui (confirmada no código):**

1. **Abertas primeiro** (`done=false` antes de `done=true`)
2. **Prioridade:** 1 (Alta) → 2 (Média) → 3 (Baixa) → Sem prioridade (último)
3. **Prazo ascendente:** datas antes, sem prazo por último
4. **Desempate:** `rel` (caminho) → `line` (número da linha)

Implementação espelhada:
- egui: `app.rs::task_order` (linhas 370-384)
- serviço: `index_service.rs::task_order` (linhas 275-289) — comentário "espelha `app.rs::task_order`"
- GPUI: delega ao serviço via `service.tasks(&TaskFilter)` que já devolve ordenado

---

## 4. Toggle pelo Serviço (com aba e sem aba)

**Dois caminhos, ambos pelo serviço, sem escrita direta no FS:**

| Cenário | Código | Fluxo |
|---------|--------|-------|
| **Com aba aberta** | `shell.rs:2123-2125` | `tab.view.update(cx, |view, cx| view.toggle_task_line(line, cx))` — edita texto vivo da aba e salva pelo serviço (fluxo checkbox F-07) |
| **Sem aba** | `shell.rs:2126-2127` → `panels.rs:288-309` | `toggle_task_in_service`: lê nota pelo serviço → `nexus_core::markdown::toggle_task` → `service.save(rel, &updated, &note.text)` |

**Teste automatizado:** `panels.rs:1319` `panel_toggle_persists_on_disk_and_reopens_done` — verifica que o toggle grava no disco, reabre pelo serviço com estado concluído, contagem sobe, e toggle reverso reabre. Erro em linha não-tarefa não grava nada.

**Diff confirma:** nenhuma escrita direta em arquivo fora do serviço (`std::fs::write`, `File::create`, etc. ausentes no diff do gpui).

---

## 5. Clique Abre Nota na Linha Certa + Vazios/Building/Selos

**Clique na linha (abre nota):** `shell.rs:3459-3462` → `open_rel` + `jump_to_line(line)` → `EditorView::go_to_line(line, ...)` — usa `byte_offset_of_line` (mesma conversão do Outline no G7, testada com acentos/CRLF/unicode).

**Checkbox (toggle):** `shell.rs:3464-3466` → `toggle_task_any` — alvos irmãos, clicar no checkbox não abre o editor por trás.

**Estados honestos:**
- `tasks_status()` → `Building {done,total}` enquanto índice reconstrói; `Empty` com mensagem distinta: `TASKS_EMPTY_ALL` ("Nenhuma tarefa. Escreva…") se `tasks_total==0`, senão `TASKS_EMPTY_FILTER` ("Nenhuma tarefa neste filtro.")
- `PanelStatus::Building` drenado via `poll_panels` (index_state.phase) — sem travar UI.

**Selos (badges) na linha secundária:** `panels.rs:243-266` `task_secondary` — prioridade (Alta/Média/Baixa), "Vencida" (open + due < today), prazo (dia), `#projeto/<nome>`. Truncados a 42 chars no paint (`one_line_truncate`) para não estourar o painel de 300px (commit 5963e9f). Testado em `panels.rs:1375` `task_jump_line_and_secondary_badges_match_the_egui_row`.

---

## 6. Regressão e Diff

**Diff vs 4991f78 (base fatia 6):** apenas `nexus-gpui` (5 arquivos: panels.rs, shell.rs, widgets.rs, editor/mod.rs, main.rs). `core`, `storage`, `service`, `ui` intocados — fronteira limpa.

---

## 7. Bugs Encontrados

**Nenhum bloqueante.**

---

## 8. Riscos Residuais

- **Gestos físicos / X11 / IME CJK:** `PENDENTE-AMBIENTE` (clique direito real, digitar na busca, confirmar diálogo, salto linha→byte com acentos em hardware real).

---

## 9. Veredito

**`APROVADO`** para a fatia 7 (painel de Tarefas completo) em `5963e9f`.

A fatia 7 está pronta para integrar ao master e desbloquear o DnD como item seguinte separado.