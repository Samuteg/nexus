# G7 — Julgamento QA da fatia 4a (painéis reais + completion sobre o índice)

- **Data:** 2026-12-13
- **Árvore sob julgamento:** `d479426aba0f9267aa3b4f313c5b2018dd4d481a` (merge em `master`, pais `2f3ff73` [G6] e `c7c2538` [fatia 4a])
- **Branch de origem da fatia:** `gpui/f4-panels` (commits `553cf4a`, `a4cd63e`, `c7c2538`)
- **Worktree isolada de QA:** `/tmp/qa-g7-panels` (em construção)
- **Base de comparação:** `5c87edf` (contrato §3.1/§3.2 integrado) e `2f3ff73` (G6)
- **Pendências de ambiente (herdadas):** gestos físicos, X11 e IME CJK seguem `PENDENTE-AMBIENTE`, com passo exato registrado no G3; não bloqueiam este julgamento.
- **Aviso do CTO:** merge automático limpo, mas `editor/mod.rs` fundiu os dois lados (braço `VaultChanged{}` do G6 + painéis da fatia 4a) — ponto a conferir com atenção especial nos gates.

> Arquivo escrito incrementalmente: cada seção é gravada assim que julgada, para o parcial sobreviver a queda de turno.

---

## 1. Árvore integrada, compilação e gates

### 1.1 Worktree isolada
- **Commit julgado:** `d479426aba0f9267aa3b4f313c5b2018dd4d481a` (merge em `master`, pais `2f3ff73` [G6] + `c7c2538` [fatia 4a])
- **Worktree QA:** `/tmp/qa-g7-panels` (HEAD desanexado em `d479426`)
- **Diff vs `5c87edf` (base §3.1/§3.2):** só em `app/crates/nexus-gpui` — arquivos `panels.rs` (novo, 709 linhas), `shell.rs`, `completion.rs`, `editor/mod.rs`, `main.rs`, `widgets.rs`, `icons.rs`, `list_nav.rs`. `nexus-service`, `nexus-core`, `nexus-storage`, `nexus-ui` inalterados.

### 1.2 Gates (formato incremental — salvos assim que terminam)
| Gate | Comando | Exit | Arquivo de saída |
|------|---------|------|------------------|
| `fmt` | `cargo fmt --all -- --check` | 0 | `g7-gate-fmt.out` (vazio = limpo) |
| `build` | `cargo build --workspace --locked` | 0 | `g7-gate-build.out` |
| `test` | `cargo test --workspace --locked` | 0 | `g7-gate-test.out` |
| `clippy` | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | `g7-gate-clippy.out` |

**Contagem de testes (workspace):** 368 passed, 1 ignored (performance `sqlite::tests::performance_10k_notes`)

| Crate | Passed | Ignored |
|-------|--------|---------|
| `nexus-ui` | 113 | 0 |
| `nexus-core` | 55 | 0 |
| `nexus-gpui` | 56 | 0 |
| `nexus-service` | 63 | 0 |
| `nexus-storage` | 81 | 1 |

Bate com o esperado (~356+ com gpui 56 + service 63). Clippy exit 0 (limpo).

## 2. Painéis Search / Tags / Outline / Conexões (dado real do contrato)

### 2.1 Search
- **Entrada real:** `service.search(query, SEARCH_LIMIT)` usando o contrato §3.1 (limit explícito, sem invenção local).
- **Enter/click abre:** `activate_selected_panel` → `open_rel(&rel)` — abre a nota correspondente ao hit selecionado.
- **Vazio honesto:** query vazia ou sem hits → `PanelStatus::Empty` (teste `empty_and_no_active_states_are_honest`).
- **Seleção:** `ListNav` com wrap (↑/↓ envolvem, Home/End) — 8 testes em `list_nav.rs` + testes em `panels.rs::nav_moves_per_panel_and_clamps_on_refresh`.

### 2.2 Tags
- **Dados reais:** `service.tags()` — contagem por tag do índice (§3.1), `tag_count_label` formata "1 nota" / "N notas".
- **Click na tag:** `apply_tag` → vira busca `#tag` no painel Search (teste `tag_click_turns_into_hash_search`).
- **Vazio honesto:** sem tags → `PanelStatus::Empty`.

### 2.3 Outline
- **Dados reais:** `service.note_meta(rel).map(|m| m.headings)` — headings com `line` (zero-based) do contrato §3.8.4.
- **Salta para linha:** `jump_to_line(heading.line)` → `go_to_line` no editor usa `byte_offset_of_line` (frontend, contrato §3.8.4) com suporte a CRLF/Unicode/acima do fim (teste `line_to_byte_handles_crlf_unicode_and_past_end`).
- **Acentos conferidos:** `receitas.md` tem "Ingredientes" na linha 3; `byte_offset_of_line` acerta o byte inicial do `## Ingredientes` (teste `outline_comes_from_note_meta_with_lines`).
- **Vazio honesto:** sem aba ativa ou sem headings → `PanelStatus::Empty`.

### 2.4 Conexões
- **Dados reais:** `service.connections(rel)` → `connection_rows` achata `backlinks` (Links de entrada), `outgoing` (Links de saída com `open_rel = Some` se resolvido, `None` se quebrado) e `related` (Relacionadas por tags em comum) — exatamente a ordem do egui (§2.9).
- **Somente leitura:** `open_rel = Some` abre; `None` mostra mensagem honesta "é um link quebrado — criar a nota chega com os diálogos (§2.11)" (código em `activate_selected_panel`).
- **Vazio honesto:** sem aba ativa ou sem conexões → `PanelStatus::Empty`.
- **Teste:** `connections_flatten_backlinks_outgoing_related` valida as 3 seções.

### 2.5 Building via `IndexStateChanged` sem travar a UI
- **Poll compartilhado:** `poll_panels` chamado a cada `render` do workspace → drena `poll_events()` (incl. `IndexStateChanged`) e chama `panels.refresh` (linha 443-448 em `shell.rs`).
- **Estado honesto:** `PanelStatus::Building { done, total }` em todos os 4 painéis enquanto `IndexPhase::Building` — `handle_nav_key` não ativa nada (teste `building_state_reports_loading_and_never_activates`), mas Esc fecha o painel.
- **Sem trava:** o refresh só lê `index_state()` (reflete o mesmo estado mesmo se outro consumidor drenou a fila primeiro); não faz I/O bloqueante.

### 2.6 Evidência visual do autor
- Capturas em `/home/void/OpenBot/Shared/Transfers/nexus-gpui-f4-panels/`: `shot-{search,tags,outline,connections}-{dark,light}.png` — 8 arquivos, painéis reais com dado de vault semeado.

## 3. Completion `[[` / `#` sobre o índice real

### 3.1 Gatilho e fonte
- **Detecção:** `detect_completion` no serviço (linha 739-748 em `editor/mod.rs`) — pré-checa se a linha tem `[[` ou `#` antes de chamar o serviço (evita varredura cara em nota de 13 MB).
- **Dados do índice real:** `CompletionCache.items` (linha 40-63 em `completion.rs`) usa `service.graph_snapshot(usize::MAX).nodes` (títulos+rels) e `service.tags()` (tags com contagem) — **sem `completion_index` falso do spike** (aposentado: grep vazio exceto comentários explicativos nas linhas 17 e 755).
- **Cache por revisão:** chaveado por `service.index_state().revision` — reconstrói só quando o índice muda (save/rebuild), nunca por tecla (teste `cache_rebuilds_when_index_revision_changes_after_save`).

### 3.2 Comportamento do popup
- **Não rouba foco/IME:** ↑/↓/Enter/Esc são ações do editor tratadas **antes** do movimento de cursor (linha 1017-1026 em `editor/mod.rs` — `vertical_move` retorna cedo se `completion.is_some()`).
- **Esc não apaga:** `dismiss_completion` só marca `completion_dismissed_start` e limpa o popup (linha 807-813); não altera texto nem cursor.
- **Enter aceita:** `accept_completion` aplica `insert_text` no `replace_range` do gatilho via `apply_replacement` (linha 777-805).
- **Limite:** 8 itens (parâmetro `limit` na chamada `items(&service, &trigger, 8)`).
- **Testes:** `cache_uses_real_titles_and_tags_from_service_index` valida títulos reais + tags com contagem; seleção com clamp nas bordas.

## 4. Favoritos / Hoje (slots desabilitados)

### 4.1 Estado na fatia 4a
- **Painel direito:** seletor 2×2 com 4 botões ativos (Search, Tags, Outline, Conexões) + **linha extra com 2 botões Ghost desabilitados** "Favoritos" e "Hoje" (linhas 916-938 em `shell.rs`).
- **Sem dado falso:** rótulo explícito "Favoritos e Hoje aguardam os contratos §3.6/§3.3." (linha 937).
- **Código dos painéis:** `panels.rs` linha 9 — comentário "Favoritos e Hoje NÃO estão aqui: dependem dos contratos §3.6/§3.3 (ainda não entregues) — a casca reserva o slot desabilitado, sem dado falso."
- **Correto para esta fatia:** a habilitação real vem na fatia 5 (branch `gpui/f4-shell2`, já commitada pelo Frontend — fora do escopo deste julgamento).

## 5. Ponto sensível do merge: `editor/mod.rs`

### 5.1 Conflito resolvido
- **Lado G6 (pai `2f3ff73`):** adicionou braço exaustivo `ServiceEvent::VaultChanged { .. } => {}` na linha 353 (match em `poll_service_events`).
- **Lado fatia 4a (pai `c7c2538`):** painéis consomem `IndexStateChanged` via `poll_panels` no shell; `editor/mod.rs` mantém o braço vazio para `IndexStateChanged` (linha 350) e agora também para `VaultChanged` (linha 353).
- **Resultado:** merge automático limpo — os dois braços coexistem no mesmo match, sem mudança de comportamento.
- **Verificação:** gates verdes (fmt/build/test/clippy exit 0) provam compilação; nenhum teste falha. O `VaultChanged` permanece no-op até a fatia 4a+ consumir (o shell ainda não o usa — decisão do CTO registrada no G6: "serviço emite `VaultChanged{rel}`; re-enfileirar/fechar aba suja é do frontend ao receber o evento").

### 5.2 Comportamento cruzado `VaultChanged` × painéis
- **Atual:** `poll_panels` drena `poll_events()` (inclui `IndexStateChanged`) e sincroniza painéis via `panels.refresh`. `VaultChanged` é drenado mas **não dispara refresh dos painéis** — correto, pois `VaultChanged` afeta estrutura do vault (criar/renomear/mover/apagar), não o índice de busca/conteúdo.
- **Quando a fatia 5 habilitar Favoritos/Hoje:** o shell passará a ouvir `VaultChanged` para atualizar favoritos/recentes/expandidos (workspace state §3.6) — fora do escopo aqui.

## 6. Bugs encontrados

_Nenhum bloqueante._

### Ressalvas menores (não-bugs):
1. **Numeração da spec F4:** §2 lista F4.1–F4.12 mas §4 tem 15 itens (F4.1–F4.15) — já notado no G4, não afeta execução.
2. **Pico isolado ~60 ms no primeiro `apply_edit`:** pré-existente do F2/G3 (bench `bench_key_us`), frame (`prepaint_us`) ≤ 17,5 ms. Não é regressão.
3. **Dois comentários doc com "GPUI" em `service.rs`:** resquício do adendo pré-F4, sem código de toolkit — já aceito no G5.

## 7. Riscos residuais

| Risco | Status | Passo para validar quando ambiente permitir |
|-------|--------|---------------------------------------------|
| Gestos físicos (click/drag/scroll real) | `PENDENTE-AMBIENTE` | `computer_use` não alvo indexável na janela Wayland |
| X11 (vs Wayland atual) | `PENDENTE-AMBIENTE` | mesmo |
| IME CJK (composição multi-tecla) | `PENDENTE-AMBIENTE` | mesmo |
| `VaultChanged` no-op até fatia 5 | Conhecido | Fatia 5 (Favoritos/Hoje reais) consumirá o evento |

## 8. Veredito

**Status:** `APROVADO` para a fatia 4a (painéis reais + completion sobre o índice) em `d479426aba0f9267aa3b4f313c5b2018dd4d481a`.

**Resumo:**
- 4 gates exit 0 (fmt/build/test/clippy), 368 testes passed / 1 ignored no workspace.
- Painéis Search/Tags/Outline/Conexões usam **dado real do contrato §3.1/§3.2** — zero invenção local.
- Completion `[[`/`#` sobre **índice real do serviço** (graph_snapshot + tags), cache por revisão; popup não rouba foco/IME, Esc não apaga; `completion_index` falso aposentado (grep vazio).
- Building via `IndexStateChanged` drenado no `poll_panels` — loading honesto, sem travar UI.
- Favoritos/Hoje como slots desabilitados sem dado falso — correto para esta fatia.
- Merge em `editor/mod.rs` limpo: braços `IndexStateChanged` + `VaultChanged` coexistem sem comportamento cruzado indesejado.
- Nenhum bug bloqueante. Riscos residuais são só os já herdados de ambiente (gestos/X11/IME).

A fatia 4a está pronta para integrar ao master e desbloquear a fatia 5 (Welcome completo/casca/sidebar + Favoritos/Hoje habilitados sobre §3.6/§3.3 já aprovados no G6).
