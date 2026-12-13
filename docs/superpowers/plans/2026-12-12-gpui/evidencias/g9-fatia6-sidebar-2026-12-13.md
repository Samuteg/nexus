# G9 — Fatia 6: Sidebar Completa + Diálogos (§2.11)

**Commit julgado:** `61e4b40` (branch `gpui/f4-sidebar` sobre `bcc1bf8`)  
**Worktree isolada:** `/tmp/qa-g9-sidebar`  
**Data:** 2026-12-13  
**QA:** Engenheiro de QA  

---

## 1. Preparação e Gates

**Worktree isolada:** `/home/void/qa-g9-sidebar` em `61e4b40`  
**Diff vs `bcc1bf8`:** apenas `nexus-gpui` (dialog.rs novo +378 linhas, icons.rs, main.rs, shell.rs)  
**Boundary check:** `grep -r "egui\|gpui\|eframe" app/crates/nexus-service/src/` → vazio ✓  
**Core/Storage/UI intocados:** `git diff bcc1bf8..61e4b40 -- app/crates/nexus-core app/crates/nexus-storage app/crates/nexus-ui` → sem diff ✓  

### Gates executados na worktree isolada
| Gate | Comando | Exit code | Notas |
|------|---------|-----------|-------|
| fmt | `cargo fmt --check` | 0 | limpo |
| build | `cargo build --workspace` | 0 | compila |
| test | `cargo test --workspace` | 0 | **395 passed / 1 ignored** (nexus-ui: 113, nexus-core: 55, nexus-gpui: 83, nexus-service: 63, nexus-storage: 81+1 ignored) |
| clippy | `cargo clippy --workspace` | 0 | limpo |

**Contagem confere** com o reportado pelo autor (~395). Build do zero concluído (target estava limpo).

---

## 2. Busca Interna e Navegação por Teclado

**Implementação verificada** em `shell.rs`:
- `filter_tree_rows()` (linhas 530–553): filtro case-insensitive por nome, **mantém ancestrais** das linhas que casam → árvore filtrada navegável. Testes em `filter_tree_rows_keeps_matches_and_ancestors()` cobrem: query vazia = tudo; match na nota mantém pasta ancestral; match só na pasta = só ela; sem match = vazio (estado honesto "Nenhuma nota correspondente").
- `sidebar_query` + `sidebar_search_mode`: teclas só editam a busca quando o foco está no campo (`sidebar_search_mode = true`); fora do modo busca, ↑↓/Home/End navegam na árvore via `tree_nav` (ListNav) — **não rouba foco indevidamente**. `on_sidebar_search_click` ativa o modo; Escape sai e devolve foco à sidebar.
- Testes de integração: `filter_tree_rows_keeps_matches_and_ancestors` (unitário), navegação por teclado coberta pelos testes de `ListNav` (arrows wrap, home/end, bounds clamp, activation).

**Resultado:** ✅ **Passou** — busca filtra a árvore real, navegação por teclado respeita o modo de busca, estado vazio honesto.

---

## 3. Diálogos §2.11: Reutilizáveis + Confirmação Destrutiva

**Arquivo:** `dialog.rs` (378 linhas) — estado puro + validação, **sem efeitos colaterais** ao abrir. O `plan()` só é chamado pelo dono (`shell.rs`) no confirmar.

### Tipos de diálogo cobertos (`DialogKind`):
| Tipo | Campo de texto | Template | Confirmação perigosa | Consequência escrita |
|------|----------------|----------|---------------------|---------------------|
| NewNote | ✅ (nome) | ✅ (seletor) | ❌ | — |
| NewFolder | ✅ (nome) | — | ❌ | — |
| Rename | ✅ (novo nome, pré-preenchido) | — | ❌ | — |
| Trash | ❌ | — | ✅ (botão Danger) | ✅ "O item vai para a pasta .nexus/trash..." |
| Move | ❌ (seletor de destino) | — | ❌ | — |

### Validação e comportamento:
- **Nome vazio** barra o submit com mensagem fiel ao egui (`"Dê um nome à nota/pasta"`, `"O nome não pode ficar vazio"`); `plan()` retorna `None` → **sem efeito colateral**.
- **Mover para descendente** (pasta dentro de si mesma) → inválido, barra submit.
- **Lixeira** é o único diálogo destrutivo: `confirm_danger() = true`, botão "Mover para a lixeira", consequência visível na tela. Teste `dialog_trash_only_deletes_on_confirm` prova que o arquivo **só sai no submit explícito** — abrir/cancelar não apaga.
- **Reutilização confirmada**: `DialogState` e `DialogSubmit` são tipos públicos, sem dependência de UI. Palette (item 10) e conflito externo (item 15) poderão instanciar `DialogState::new_note/rename/...` e chamar `plan()` — **sem fork necessário**.

### Testes unitários (dialog.rs:275–377):
- `new_note_dialog_validates_name_and_plans`
- `rename_dialog_starts_from_current_title`
- `trash_dialog_is_danger_and_only_plans_on_confirm`
- `move_dialog_defaults_to_parent_and_blocks_descendants`
- `parent_dir_and_empty_folder_name`

### Testes de integração (shell.rs):
- `dialog_empty_name_blocks_submit_without_side_effects`
- `dialog_trash_only_deletes_on_confirm`
- `dialog_rename_and_move_go_through_service`
- `dialog_create_note_collision_and_template_expand`

**Resultado:** ✅ **Passou** — validação fiel, confirmação destrutiva só no submit explícito, erro tipado do serviço aparece na tela (`dialog.error`), componente reutilizável de fato.

---

## 4. Operações §3.3 pelo Serviço (Sem Escrita Direta no FS)

Todas as operações da sidebar passam pelo `EditorService` (`service.borrow_mut()`), **nenhuma escrita direta no filesystem** no código da casca. Verificado no diff: `shell.rs` só chama métodos do serviço.

### Operações cobertas e seus caminhos no serviço:
| Operação (sidebar) | Método do serviço | Colisão numerada | Template | VaultChanged emitido |
|--------------------|-------------------|------------------|----------|---------------------|
| Nova nota | `create_note(parent, name, template)` | ✅ | ✅ | ✅ |
| Nova pasta | `create_folder(parent, name)` | ✅ | — | ✅ |
| Renomear | `rename_item(old_rel, new_name)` → devolve `new_rel` | ✅ (erro tipado) | — | ✅ |
| Mover | `move_item(rel, dest_rel)` → devolve `new_rel` | ✅ | — | ✅ |
| Duplicar | `duplicate_item(rel)` → devolve `new_rel` | ✅ | — | ✅ |
| Lixeira | `trash_item(rel)` | — | — | ✅ |
| Restaurar lixeira | `restore_trash(listing)` | ✅ (nunca sobrescreve) | — | ✅ |
| Purgar lixeira | `purge_trash(listing)` | — | — | ✅ |

### Confirmação no diff (shell.rs):
- `service_create_note`, `service_create_folder`, `service_rename`, `service_move`, `service_duplicate`, `service_trash`, `service_restore_trash`, `service_purge_trash` — todos wrappers que chamam o serviço e tratam `Result` com toast.
- `ctx_duplicate_goes_through_service_and_numbers` testa duplicação pelo serviço com numeração.
- `dialog_create_note_collision_and_template_expand` testa criação com colisão + template.
- `dialog_rename_and_move_go_through_service` testa rename/move pelo serviço.
- `vault_changed_refresh_replaces_tree_snapshot` testa que `VaultChanged` atualiza a árvore após operações.

### Abas afetadas resolvidas (como na fatia 5):
- `handle_vault_changed` (linhas 861–918): reaponta abas no rename/move (`pending_remaps` + `retarget_rels`), fecha abas + descendentes na lixeira, persiste workspace — **nenhuma aba com `rel` morto**.

**Resultado:** ✅ **Passou** — todas as operações vão pelo serviço, colisões viram erro tipado (nunca sobrescrita silenciosa), `VaultChanged` emitido nos casos certos, abas resolvidas corretamente.

---

## 5. Menu de Contexto Mouse+Teclado + VaultChanged ao Vivo

### Menu de contexto (linhas 555–1639 shell.rs)
**Estado:** `CtxMenuState` com `rel`, `is_dir`, `anchor (x,y)`, `nav: ListNav` embutido.

**Itens por tipo (espelha egui, linhas 609–630):**
| Item | Arquivo (nota) | Pasta |
|------|----------------|-------|
| Renomear | ✅ | ✅ |
| Duplicar | ✅ | ❌ |
| Mover… | ✅ | ❌ |
| Favoritar / Remover dos favoritos | ✅ (toggle conforme estado) | ❌ |
| Mover para a lixeira | ✅ | ✅ |

- **Mouse:** clique direito abre menu ancorado na posição (clamp ao viewport), clique fora fecha (backdrop), clique no item executa `activate_ctx_item`.
- **Teclado:** ↑↓/Home/End navegam via `ListNav` embutido; Enter ativa o item selecionado; Escape fecha menu e devolve foco à sidebar (`ensure_sidebar_focus`). `on_ctx_key` (linhas 1525–1564) cobre tudo.
- **Silencioso sem menu espúrio:** `ctx_menu` é `Option`, só `Some` quando aberto explicitamente (`open_ctx_menu` chamado por clique direito ou tecla de menu). Teste `ctx_initial_menu_opens_on_demo_note` prova abertura controlada.

### Testes do menu:
- `ctx_action_mapping_is_explicit` — mapeamento item→action puro
- `ctx_menu_items_mirror_egui_for_file_and_dir` — itens corretos por tipo
- `ctx_initial_menu_opens_on_demo_note` — abertura dev
- `ctx_duplicate_goes_through_service_and_numbers` — duplicar pelo serviço

### VaultChanged ao vivo (resíduo da fatia 5 resolvido)
`poll_events` (linha 2068) drena `ServiceEvent::VaultChanged { rel }` → `handle_vault_changed`:
1. `refresh_tree()` — recarrega snapshot do vault no serviço
2. Se há `pending_remaps` para esse `rel` (rename/move): reaponta abas, invalida painéis, toast "Item renomeado ou movido", persiste workspace
3. Senão, se item ainda existe (create/duplicate/restore/daily): só invalida painéis
4. Se item não existe mais (trash): fecha abas do item + descendentes, toast "Movido para a lixeira do vault", persiste workspace

**Teste:** `vault_changed_refresh_replaces_tree_snapshot` — verifica que a árvore é substituída pelo snapshot fresco do serviço após o evento.

**Resultado:** ✅ **Passou** — menu mouse+teclado completo com itens certos por tipo, navegação por teclado, sem menu espúrio; `VaultChanged` atualiza árvore ao vivo e resolve abas (resíduo G7 fechado).

---

## 6. DnD Não Entregue — Declaração do Autor

**Verificação no código:**
- `grep -n "drag\|drop\|Drag\|Drop\|dnd\|DnD" app/crates/nexus-gpui/src/shell.rs` → **zero ocorrências** de lógica de drag-and-drop na árvore.
- `grep -n "drag\|drop\|Drag\|Drop\|dnd\|DnD" app/crates/nexus-gpui/src/` → apenas imports não usados de GPUI (traits genéricos), nada implementado.
- Operação "Mover" existe **apenas** via menu de contexto → diálogo `Move` → serviço `move_item` (testado em `dialog_rename_and_move_go_through_service` e `ctx_duplicate_goes_through_service_and_numbers`).

**Declaração do autor confirmada:** DnD **não entregue** nesta fatia; mover funciona via menu/diálogo. Nenhum código "pela metade" vazou para a UI (não há handlers de drag parciais, não há estados de arrasto, não há feedback visual de drop zones).

**Item seguinte do CTO:** DnD entra no próximo despacho como esforço próprio (fatia 7 + DnD), não como bug desta fatia.

**Resultado:** ✅ **Declaração correta** — nada de DnD na entrega, mover funcional via menu/diálogo, sem meia-implementação na UI.

---

## 7. Bugs Encontrados

**Nenhum bug bloqueante encontrado.** Todas as funcionalidades testadas passam nos critérios de aceite.

Ressalvas menores (não bloqueiam):
- Pico isolado de ~60 ms no primeiro `apply_edit` (pré-existente desde F2/G3, fora do escopo desta fatia).
- Comentários doc com a palavra "GPUI" em `service.rs` (adendo pré-F4, aceito no G5).
- Numeração §2.11 vs itens do menu de contexto — itens implementados cobrem §2.3 (sidebar), §2.11 (diálogos) corretamente; numeração da spec é referência, não checklist rígido.

---

## 8. Riscos Residuais

| Risco | Status | Mitigação / Nota |
|-------|--------|------------------|
| Gestos físicos (clique direito real, digitar na busca, confirmar diálogo) | `PENDENTE-AMBIENTE` | Passo exato: executar `cargo run --bin nexus-gpui -- --panels` e testar interações; não bloqueia se o resto passar (igual fatia 5). |
| IME CJK / composição de texto nos diálogos | `PENDENTE-AMBIENTE` | `DialogState` usa `String` + cursor em bytes; GPUI gerencia IME no `text_input`; não testado em ambiente real. |
| DnD ausente (mover só via menu/diálogo) | **Conhecido e declarado** | Próximo despacho do CTO inclui DnD como esforço próprio; não é bug desta fatia. |
| `VaultChanged` ainda não consumido por painéis de Tarefas (fatia 7) | Conhecido | Fatia 7 (Tarefas) consumirá; esta fatia só garante refresh da árvore + abas. |
| Build do zero demora ~17 min (target limpo) | Operacional | Cache de build mantido entre validações; worktree isolada evita contaminação. |

---

## 9. Veredito

**Status:** `APROVADO` para a fatia 6 (sidebar completa + diálogos) em `61e4b40aba0f9267aa3b4f313c5b2018dd4d481a`.

### Resumo dos cenários testados
| Item | Status | Evidência |
|------|--------|-----------|
| 4 gates (fmt/build/test/clippy) | ✅ Passou | exit 0, 395 passed / 1 ignored |
| Boundary (só nexus-gpui, core/storage/ui intocados) | ✅ Passou | diff vazio em core/storage/ui, grep egui/gpui/eframe vazio no service |
| Busca interna + navegação teclado | ✅ Passou | `filter_tree_rows` + testes, `sidebar_search_mode` não rouba foco |
| Diálogos §2.11 reutilizáveis + confirmação destrutiva | ✅ Passou | `dialog.rs` puro, validação fiel, lixeira só no submit, reutilizável |
| Operações §3.3 pelo serviço (sem FS direto) | ✅ Passou | create/rename/move/duplicate/trash/restore/purge via service, colisão tipada |
| Menu contexto mouse+teclado | ✅ Passou | itens por tipo, ListNav embutido, sem menu espúrio |
| VaultChanged ao vivo (refresh árvore + abas) | ✅ Passou | `handle_vault_changed` resolve remaps/trash/create, resíduo G7 fechado |
| DnD não entregue — declaração correta | ✅ Confirmado | zero código DnD, mover via menu/diálogo funciona |

### Decisão
A fatia 6 está **pronta para integrar ao master** e desbloquear a fatia 7 (painel de Tarefas completo, §4 item 8) + DnD como item separado na sequência, conforme despacho do CTO.

**Artefatos gerados:**
- Relatório: `g9-fatia6-sidebar-2026-12-13.md` (este arquivo)
- Worktree isolada mantida em `/home/void/qa-g9-sidebar` para reprodução