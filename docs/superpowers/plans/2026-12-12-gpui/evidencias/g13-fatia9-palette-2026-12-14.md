# G13 — Julgamento QA da fatia 9 da F4 (palette de comandos, §2.8 / §4 item 10)

- **Data:** 2026-12-14
- **Commit julgado:** `3a68cc5ce2a52044ebd1a0901bdf664420b6e385` (branch `gpui/f4-palette`)
- **Base:** `5bc8757` (fatia 8 integrada no G12)
- **Worktree isolada:** `/home/void/qa-g13-palette`
- **Diff `5bc8757..3a68cc5`:** 4 arquivos, todos em `nexus-gpui` — `palette.rs` (novo, 853 linhas), `shell.rs`, `editor/mod.rs`, `main.rs`
- **Commits:** `fbae4da` modelo puro, `e87bf24` editor expõe `save_now`/`set_theme`, `ce0e9fc` fiação na casca, `3a68cc5` import de `PaletteCommand` só no módulo de testes

> Evidência gravada incrementalmente. Seções 2 e 8 preenchidas ao final dos gates.

## 1. Ambiente e árvore

- Worktree criada com `git worktree add --detach /home/void/qa-g13-palette 3a68cc5`; HEAD confirmado `3a68cc5`, `git status --short` vazio (árvore limpa).
- `git diff --stat 5bc8757..3a68cc5`: 4 arquivos, 1961 inserções / 8 remoções, **todos em `app/crates/nexus-gpui/src/`**. Nenhuma mudança em `nexus-service`, `nexus-core`, `nexus-storage`, `nexus-ui`.
- `editor/mod.rs`: `set_theme` novo (`pub`) + `save_now` de privado para `pub(crate)` — exposição mínima dentro do crate, sem lógica nova.
- `main.rs`: `mod palette`, flags dev `--palette=<notes|actions|links>` e `--palette-query=<texto>`, e `bindings.extend(shell::palette_key_bindings())`.

## 2. Gates (fmt / build / test / clippy)

Rodados sequencialmente na worktree isolada `/home/void/qa-g13-palette/app`, target limpo (sem reaproveitamento da worktree do G12):

| Gate | Comando | Exit |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | 0 |
| build | `cargo build --workspace` | 0 (22m15s, primeira compilação) |
| test | `cargo test --workspace` | 0 — **470 passed / 1 ignored** |
| clippy | `cargo clippy --workspace --all-targets -- -D warnings` | 0, zero avisos |

- `nexus-gpui`: **158 passed / 0 ignored** (139 do G12 + 19 novos: 12 em `palette::tests` + 7 em `shell::tests::palette_*`), exatamente o esperado.
- Demais crates: `nexus-core` 113, `nexus-ui` 55, `nexus-service` 63, `nexus-storage` 81 passed / 1 ignored, integração/doctests 0.
- Logs por gate: `g13-gate-fmt.out`, `g13-gate-build.out`, `g13-gate-test.out`, `g13-gate-clippy.out`, resumo em `g13-gates-summary.txt` (mesmo diretório).

## 3. Modal Ctrl+P/Ctrl+K, backdrop, Esc/foco e precedência vs egui

- **Bindings** (`shell.rs:450-454`): `ctrl-p` e `ctrl-k` → `OpenPalette` no contexto `NexusGpuiShell`.
- **Precedência Ctrl+K conferida na fonte do egui** (`nexus-ui/src/app.rs:2759-2774`): `Ctrl+K` só abre a palette quando `!editor_focused`; com editor focado, Ctrl+K formata link. `Ctrl+P` abre sempre. No GPUI o editor tem `.key_context("NexusGpuiEditor")` (`editor/mod.rs:2639`, `ctrl-k → LinkAction` em `:3103`) aninhado dentro do `.key_context(PALETTE_SHELL_CONTEXT)` da casca (`shell.rs:5586`); contexto mais fundo vence quando o editor está focado. **Fiel ao egui.**
- **Bloqueio de atalhos** (`palette_blocked`, `shell.rs:1779`): diálogo, palette ou menu de contexto abertos impedem reabertura (`try_open_palette` retorna `false`). A palette é irmã de `root` na árvore (`shell.rs:5655-5665`), então os bindings escopados não alcançam o `root` enquanto ela está focada; os bindings de histórico são globais (`None`) mas não têm listener no caminho de foco da palette. Teste `palette_blocked_by_dialog_and_close_clears_state` passa: diálogo aberto bloqueia, reabrir com palette aberta é no-op.
- **Esc/foco**: `on_palette_key` (`shell.rs:2168`) fecha com `close_palette`, que devolve o `FocusHandle` capturado na abertura (`window.focused(cx)` em `on_open_palette`, `:1786`) via `take_return_focus()`. A seleção do editor vive no estado dele, não no foco, e por isso sobrevive. `reset_for_open` zera query/cursor/nav mas mantém a aba; `take_return_focus` limpa de novo no fechamento. Testes `open_resets_query_and_selection_but_keeps_tab` e `palette_blocked_by_dialog_and_close_clears_state` confirmam.
- **Backdrop**: `.on_mouse_down` no overlay fecha (`on_palette_backdrop_click`, `:2233`); o cartão chama `cx.stop_propagation()` no mouse down (`:2492`), então clique dentro não fecha.
- **Query sem vazamento**: `on_palette_key` descarta qualquer tecla com Ctrl/Alt/Plataforma (`:2170`), o resto vai para `apply_text_key` com `nav.reset()`. Lista vazia no Enter não fecha (`pick_palette_action` retorna `None`), como no egui.

## 4. Três abas, caps 60/exibe 12, filtro e ordenação de Notas

- **Abas** (`palette.rs:392-450`): Notas/Ações/Links na ordem do egui; `Tab`/`Shift+Tab` ciclam (`cycle_tab`) e zeram o `ListNav`; estado por aba isolado via `rows_for_tab` filtrando por `RowKind`. Teste `tabs_keep_only_their_own_kind_and_reset_indices` passa.
- **Caps e ordenação**: `MATCH_CAP=60`, `MAX_NOTES=12`, `RECENTS_TAKE=6` — iguais ao egui (`palette.rs:13-14`). `select_notes` (`:263`) pega os primeiros 60 matches em ordem de índice, usa `select_nth_unstable_by(12, ...)` e ordena por `(lower_title, rel)`. Código é porte linha a linha do `select_notes` do egui (`nexus-ui/src/ui/palette.rs:201-217`). Testes: `select_notes_caps_candidates_and_sorts_by_lower_title`, `select_notes_uses_rel_as_a_stable_tie_breaker`, `select_notes_first_60_candidates_bound_the_ranking`, `select_notes_filters_by_title_and_by_rel`, `empty_query_lists_recents_take_six_as_notes`.
- **Filtro**: `build_rows` trima e minúscula a query, filtra comando por rótulo e nota por `lower_title`/`lower_rel`; query vazia lista 6 recentes. Teste `command_rows_filter_on_lowercase_label` passa.
- **Cache por revisão** (`refresh_palette_caches_for`, `shell.rs:1842`): notas via `note_meta`/índice e links via `connections()` do serviço; rebuild só quando a revisão muda. Sem leitura de arquivo fora do serviço.

## 5. Tabela exata dos 17 comandos, 2 pendentes honestos, links sem duplicar

- **Tabela** (`palette.rs:76-162`): 17 entradas com rótulo e atalho idênticos ao egui (`nexus-ui/src/ui/palette.rs:70-100`), mesma ordem. Teste nomeado `command_table_is_exactly_the_egui_17` compara os 17 pares e a dica (`"Comando"` / `"Comando · <atalho>"`).
- **2 pendentes** (`PENDING_COMMANDS`, `palette.rs:171-172`): exatamente `Abrir grafo` e `Configurações`, presentes na lista. `effect_for` mapeia só estes dois para `PaletteEffect::Pending`; execução gera toast `"<label> — em breve"` com detalhe `"Esta tela ainda não chegou ao editor GPUI"` e **nenhum** diálogo/efeito (`palette_dispatch_core`, `shell.rs:2036-2047`). Testes `pending_set_is_explicit_by_name` e `palette_pending_commands_toast_honestly_instead_of_faking_success` confirmam nome, conjunto e ausência de tela. Ruling do CTO atendido: nunca finge sucesso, nunca no-op silencioso.
- **Buscar/painel direito ligados de verdade** (não pendentes): `Search → OpenSearchPanel` (painel §2.4) e `ToggleRight → ToggleRightPanel` (`panels.open`), assertados em `pending_set_is_explicit_by_name`.
- **Links sem duplicar** (`build_rows`, `palette.rs:358-386`): saídas resolvidas em ordem, backlinks ignorados quando o `rel` já apareceu; quebrados fora. Porte do `build_rows` do egui (`:244-270`). Teste `link_rows_cover_outgoing_and_backlinks_without_duplicates` e integração `palette_links_come_from_service_connections_without_duplicates` (vault real com `[[viagem]]`, `[[fantasma]]` e backlink) confirmam 1 linha, sem duplicata e sem quebrado.

## 6. Comandos ligados com efeito real

15 comandos ligados, todos com desfecho concreto em `palette_dispatch_core`/`apply_palette_outcome` (`shell.rs:1952-2148`):

| Comando | Efeito | Evidência |
|---|---|---|
| Nova nota / Nova pasta | `DialogState::new_note/new_folder` da fatia 6; confirmar cria arquivo | teste `palette_open_filters_and_new_note_dialog_creates_file` cria `via palette.md` no disco |
| Nota de hoje | `open_daily_note` | caminho existente da fatia 5 |
| Buscar em todo o vault | `show_panel_kind(Search)` | `pending_set_is_explicit_by_name` |
| Salvar nota ativa | `view.save_now()` (mesmo caminho do Ctrl+S) | `editor/mod.rs` `pub(crate)`; erro vai ao toast via `SaveFinished` |
| Alternar leitura/edição | `set_active_read(!read)` | — |
| Alternar tema | inverte tokens + `settings.theme` via `save_settings` + propaga às abas | teste `palette_wired_toggles_flip_real_shell_state` persiste Light/Dark |
| Fechar aba / Próxima / Anterior | `close_tab` / `activate_tab` com wrap nas pontas | `palette_tab_outcome` |
| Reindexar | `service.rebuild_index()` + toast do polling | teste `palette_reindex_dispatch_rebuilds_the_index` (revisão bumpa) |
| Sidebar / painel direito / Outline | alterna `left_open`/`panels.open`/`panels.active` + `persist_workspace` | teste `palette_wired_toggles_flip_real_shell_state` |
| Home | `persist_workspace` + `GoHomeAction` | — |

- Sem aba aberta, Save/ToggleMode/CloseTab/NextTab emitem toast honesto em vez de no-op (mesmo teste).
- Nenhuma escrita direta em arquivo fora do serviço: tema e reindex passam por `service`; nota criada passa pelo diálogo confirmado que usa o serviço (fatia 6).

## 7. Fronteira e regressão (só nexus-gpui)

- Diff limitado a 4 arquivos em `nexus-gpui`; `nexus-service` segue sem `egui/gpui/eframe`, `core/storage/ui` intocados vs `5bc8757`.
- Regressão das fatias 5-8: diálogo da fatia 6 reusado sem fork (Nova nota/Nova pasta), `save_now`/find da fatia 8 intactos (só visibilidade e `set_theme` novos), `persist_workspace` e `GoHomeAction` reusados.
- Capturas do autor em `/home/void/OpenBot/Shared/Transfers/69da8a59-96ab-4944-94e5-8aea1ef860a2/` (dark/light das 3 abas) — não reproduzidas por mim; gesto físico fica PENDENTE-AMBIENTE.

## 8. Veredito

**Status: `APROVADO`** para a fatia 9 da F4 (palette de comandos, §2.8 / §4 item 10) em `3a68cc5`.

**Cenários testados**
- Passou: 4 gates exit 0 (fmt/build/test/clippy, sem avisos); workspace **470 passed / 1 ignored**, gpui **158** (139 + 19 novos).
- Passou: precedência Ctrl+K/Ctrl+P conferida na fonte do egui (`app.rs::handle_shortcuts`) e no empilhamento de contextos do GPUI; modal, backdrop, Esc com devolução de foco, abertura bloqueada por diálogo/palette/menu, lista vazia sem fechar.
- Passou: 3 abas isoladas, caps 60/12, ordenação `(lower_title, rel)` com desempate estável, 6 recentes com query vazia, cache por revisão do índice.
- Passou: tabela exata dos 17 comandos; 2 pendentes (`Abrir grafo`, `Configurações`) explícitos por nome e executados com toast honesto, sem tela falsa; Buscar e painel direito ligados de verdade.
- Passou: links de saída resolvidos + backlinks sem duplicar, quebrados fora (integração com vault real).
- Passou: 15 comandos com efeito real ou toast honesto quando sem alvo; tema persistido via `save_settings`, reindex via `rebuild_index`, nota criada pelo diálogo confirmado da fatia 6; zero escrita direta no filesystem.
- Passou: fronteira limpa — diff só em `nexus-gpui` (4 arquivos), `nexus-service`/`core`/`storage`/`ui` intocados.

**Bugs encontrados:** nenhum bloqueante e nenhum menor. Pico de compilação/target limpo não é defeito de entrega.

**Riscos residuais**
- Gesto físico e IME CJK: `PENDENTE-AMBIENTE`, como nas fatias anteriores. Passo exato para sessão manual: (1) `Ctrl+P` com foco no editor abre a palette; (2) `Ctrl+K` com foco no editor formata link e **não** abre a palette; (3) `Ctrl+K` sem foco no editor abre a palette; (4) digitar query, `Tab`/`Shift+Tab` alterna abas, `↑/↓+Enter` executa; (5) `Esc` e clique no backdrop fecham e devolvem o foco/seleção ao editor; (6) com diálogo aberto, `Ctrl+P`/`Ctrl+S` não agem por trás.
- `--palette=<aba>` e `--palette-query=<texto>` são flags dev para captura; não alteram fluxo do usuário final.
- Capturas dark/light do autor conferidas por existência, não reproduzidas por mim (não são critério de aceite).

Worktree `/home/void/qa-g13-palette` mantida em `3a68cc5` para reprodução. Nenhum código do workspace foi alterado; apenas esta evidência e os logs em `docs/superpowers/plans/2026-12-12-gpui/evidencias/`.
