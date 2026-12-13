# Veredito G2 parcial — Onda 4 (spec F4 + leitura limpa + fatia 2 widgets/ListNav)

**Status:** `APROVADO (parcial)` — ambos os commits julgados passam. G2 **completo** não pode ser emitido nesta onda (faltam as fatias 3–15 da spec).

**QA:** Engenheiro de QA · **Data:** 2026-12-12/13
**Repo:** `/home/void/Projects/nexus` · **Branch:** `gpui/f4-parity` · HEAD `d868dad132536b88e499e90a7f23e63fb7757f63`
**Commits julgados:**
- Fatia 1: `199d951` (leitura limpa) sobre `6566161` (spec F4), base `28159a9` (aceite F3/G3)
- Fatia 2 (adendo do CTO): `551367d` (ListNav) + `d868dad` (icons/widgets/painel dev)

**HEAD estável:** `d868dad` antes, durante e depois de todas as medições; `git status --porcelain` vazio. Nenhum código do workspace foi alterado por esta QA.

**Ambiente:** Kronos, Linux, 4 CPUs, `WAYLAND_DISPLAY=wayland-0`, `XDG_SESSION_TYPE=wayland`, `DISPLAY` vazio; `fcitx5`, `mozc`, `Xvfb`, `xterm` ausentes. `cargo 1.100.0`.

---

## 0. Escopo e método

| Fatia | Diff (`git diff --stat`) | Arquivos |
|---|---|---|
| 1 (`6566161`+`199d951`) | 1233 inserções, 31 remoções | `editor/read_clean.rs` (novo), `editor/highlight.rs`, `editor/mod.rs`, spec F4 |
| 2 (`551367d`+`d868dad`) | 1447 inserções, 22 remoções | `list_nav.rs`, `icons.rs`, `widgets.rs` (novos), `shell.rs`, `main.rs` |
| Total `28159a9..d868dad` | 2680 inserções, 53 remoções | 9 arquivos: **só `nexus-gpui` + spec** |

Conferência de regressão: `git diff --name-status 28159a9..d868dad` não lista `nexus-service`, `nexus-core`, `nexus-storage` ou `nexus-ui`. Contratos do §3 continuam **somente listados** na spec, sem implementação de Backend nesta onda.

Evidências gravadas nesta QA: `g4-gate-fmt.out`, `g4-gate-build.out`, `g4-gate-test.out`, `g4-gate-clippy.out`, `g4-gates-summary.txt` (todos em `docs/superpowers/plans/2026-12-12-gpui/evidencias/`).

---

## 1. Julgamento de `199d951` — SPEC F4 (paridade tela a tela) · **APROVADO**

**Cenários testados**
- Passou: os 15 domínios do §2.1–§2.15 estão no checklist com a convenção `egui (arquivo/função) → GPUI hoje → gap → fatia proposta → aceite G2`. Nenhum gap inventado: conferi por amostragem contra o código do egui e o estado real do GPUI registrado no G3.
- Passou (amostragem de fidelidade): todas as funções/arquivos citados existem e fazem o que a spec diz. `grep -rl` em `app/crates/nexus-ui/src` confirmou: `ui/welcome.rs::show`, `ui/browser.rs::{show,breadcrumb}`, `ui/mod.rs::{top_bar,breadcrumb_bar,status_bar,toast}`, `ui/sidebar.rs::show_files`, `ui/graph.rs::prepare`, `ui/palette.rs::show/build_rows`, `ui/editor.rs::{render_block,banners}`, `ui/right.rs::show`, `ui/dialogs.rs::show`, `ui/settings_ui.rs::show/settings_appearance`, `theme.rs::prefers_reduced_motion`, `ui/widgets.rs::ListNav`, `icons.rs`. Arquivos `ui/{welcome,browser,graph,palette,right,dialogs,search,settings_ui,sidebar,editor}.rs`, `icons.rs`, `theme.rs` — todos presentes.
- Passou: o §3 lista §3.1–§3.8 com assinaturas e regras gerais (offsets em **bytes**, erros tipados derivados de `ServiceError`, assinatura/revisão para cache, `limit` explícito). `Index::{search,all_tags,backlinks,outgoing,orphans}`, `IndexedNote`, `IndexedTask` existem em `nexus-storage/src/index.rs` — a spec não inventa dados. `completion_index` falso do shell é corretamente apontado como temporário (§3.8.5).
- Passou: ordem do §4 (15 fatias) é coerente — frontend-puro primeiro (1–2), contratos do Backend antes das telas que deles dependem (3 e 5), grafo/propriedades/read/conflito por último (12–15). Nenhuma tela é construída sobre dado falso.
- Passou: §5 mantém o egui como referência viva até o F5 e veta mudanças em `nexus-service/core/storage` nesta onda — respeitado no diff.

**Ressalva (não bloqueante):** a spec usa `F4.1`–`F4.12` como rótulos no §2 (ex.: §2.1 = Welcome → F4.1), enquanto a tabela do §4 enumera 1–15 como **ordem de implementação** (ex.: item 1 = leitura limpa). A numeração não é a mesma coisa; recomendo renomear a coluna do §4 para `# Ordem` no G2 completo para evitar confusão. Substancialmente não há erro.

---

## 2. Julgamento de `199d951` — LEITURA LIMPA (§2.6) · **APROVADO**

**Cenários testados**
- Passou (7 transformações exigidas): `editor/read_clean.rs::hidden_ranges/scan_inline` esconde `**negrito**`, `*itálico*`, `` `código` ``, `[texto](url) → texto`, `[[nota]] → nota`, `# Título → Título`, `> ` de citação. Testes nomeados: `bold_and_italic_markers_disappear`, `inline_code_ticks_disappear_but_content_stays`, `link_shows_only_its_text`, `wikilink_shows_only_the_name`, `heading_hashes_disappear`, `quote_marker_disappears`. Recursão (negrito dentro de link, ênfase dentro de título) e regras de `_` em palavra também testadas.
- Passou (mantém estilo): `highlight::runs_for_clean_line` recorta os runs da fonte pelos intervalos visíveis, preservando negrito/itálico/código sem os marcadores. Teste `clean_runs_keep_style_and_drop_hidden_syntax`: o run BOLD resultante tem `len == "negrito".len()` e a soma dos `len` fecha com o display.
- Passou (não muta texto/cursor/seleção/save/undo): `CleanLine::project` é pura; `editor/mod.rs` aplica a projeção **só no prepaint quando `view.read_mode`**, com `clean` em `PaintedLine`. Teste `clean_read_projection_preserves_text_cursor_and_selection`: `buffer.selection` e `buffer.cursor()` intactos após projetar todas as linhas; `editing_working_copy_never_mutates_saved_base` segue verde. A projeção é ignorada em blocos `Code`/`Frontmatter` (opacos, como decidido).
- Passou (correção byte↔display): `display_to_source`/`source_to_display` traduzem mouse, cursor, seleção e IME na fronteira (`on_mouse_down`, `position_for_byte`, `selection_quads`, `EntityInputHandler`), com acentos/emoji. Testes: `map_roundtrips_visible_boundaries_with_accents`, `map_end_points_after_last_visible_byte`, `hidden_ranges_are_source_relative_and_ordered`.
- Passou (edição inalterada): ramo `read_mode == false` mantém `highlight::runs_for_line` com `view.buffer.marked` original; fence ` ```rust ` segue visível em modo leitura (opaco), conforme a decisão registrada — conferido por crop ampliado das capturas.
- Passou (evidência visual): `read-dark.png`/`read-light.png` mostram prosa limpa (`Spike do editor GPUI`, `Abra com negrito, itálico, código, link e outra nota.`) com negrito/itálico/mono/link sublinhado preservados; `edit-dark.png`/`edit-light.png` da **mesma nota** mostram a sintaxe crua (`# `, `**`, `*`, `` ` ``, `[link](https://example.com)`, `[[outra nota]]`). Isso **resolve a ressalva (a) do G3** ("leitura quase idêntica à edição"): agora há diferença visual clara.

**Contagem:** `199d951` = 30 testes no `nexus-gpui` (15 do F3 + 15 novos: 13 em `read_clean.rs` + 1 em `highlight.rs` + 1 em `editor/mod.rs`).

**Veredito:** `APROVADO`. Gap restante vs egui (links clicáveis, metadados, tabelas/imagens, sync de scroll) está declarado na spec como F4.7/F4.14, fora desta fatia.

---

## 3. Julgamento de `d868dad` — FATIA 2 (adendo) · **APROVADO**

### 3.1 ListNav (`list_nav.rs`, 8 testes)

| Critério do CTO | Evidência (teste / código) | Resultado |
|---|---|---|
| ↑/↓ envolvem nas pontas | `arrows_wrap_at_both_ends` (`apply(4,Up)` de 0 → 3; `Down` de 3 → 0) | ✓ |
| Home/End | `home_end_and_bounds_clamp` | ✓ |
| Enter só com lista não vazia | `activation_reports_only_on_a_nonempty_list` (`apply(0,Activate)` → `false`) | ✓ |
| Esc dispensa sem mexer na seleção | `active_handle_moves_selects_and_dismisses` (selected 3 antes e depois de `Dismiss`) | ✓ |
| Clamp ao encolher | `clamp`/`select_reset_and_shrinking_list` (4 → `clamp(3)` → 2) | ✓ |
| Inativo não consome tecla nem rouba foco | `inactive_list_consumes_nothing_and_keeps_selection` (6 teclas com `active=false` → `ListNavOutcome::default()`, seleção 2 inalterada); doc: `FocusHandle` é do painel dono, este módulo nunca chama `window.focus` | ✓ |
| Campo compartilhado via `handle_key_or` | `shared_field_still_navigates_and_activates` | ✓ |
| Seis key bindings no contexto | `bindings_cover_the_six_list_keys` (up/down/home/end/enter/escape em `LIST_KEY_CONTEXT`) | ✓ |

### 3.2 Icons / widgets (`icons.rs`, `widgets.rs`; 3 + 3 testes)

- Passou: **25 SVGs inline** — enum `Icon` com 25 variantes (Files…Dot), todas com `viewBox='0 0 24 24'`, abertura `<svg` e fechamento `</svg>` (`every_icon_has_inline_svg_data`); `filled_star_differs_from_outline_star`; `icon_names_mirror_the_egui_set` cobre os nomes usados pelos painéis da fatia 4.
- Passou: botões — `ButtonKind::{Primary,Ghost,Subtle,Danger}` + função `icon_button` (o "icon" do critério é a função dedicada, não uma quinta variante; funcionalmente atendido). `button_colors_by_kind_and_state` cobre hover e desabilitado sem fundo de destaque.
- Passou: `list_row`/`list_row_trailing` com anel de foco 1px e barra de ativa estáveis; `row_heights_match_the_egui_list_rows` (48 com subtítulo / 32 simples). Estados `empty_state`/`loading_state` presentes.
- Observação (não bug): o critério do CTO diz "botões primary/ghost/subtle/danger/icon"; a implementação entrega 4 variantes de `ButtonKind` mais `icon_button()`. Na prática os cinco botões existem; sinalizo só para o registro fiel.

### 3.3 Painel dev `--demo-widgets` (shell.rs/main.rs)

- Passou: flag nova em `Cli`, default `false`; `main.rs` só chama `set_demo_widgets(true)` quando `--demo-widgets` está presente. Branch de demo em `main.rs` usa `demo_vault_dir()/demonstracao.md`, igual ao `--bench`. Comportamento padrão inalterado (capturas `--shot` normais da F3 seguem as mesmas).
- Passou: **nenhuma API inventada no serviço** — dados são constantes locais `DEMO_FAVORITES`/`DEMO_TAGS` e o próprio painel exibe o aviso "dados locais de exemplo — índice/favoritos reais dependem do contrato §3.1/§3.6". Diff confirma `nexus-service` intocado.
- Passou: Esc fecha o painel e devolve foco ao editor (`on_demo_list_move` → `demo_widgets=false; focus_active`); Enter atualiza `demo_status` com "(exemplo)".
- Passou (visual): `demo-panel-dark.png` mostra título "EXEMPLO DE PAINEL — F4 FATIA 2", favoritos com anel de foco visível na linha "Segunda nota", barra de ativa na linha "Demonstração", chips de tags, botão primary "Abrir selecionado", botão "Hoje" e as dicas `↑↓ navegar / Enter abrir / Esc fechar / Home/End primeiro/último`. `demo-panel-light.png` confirma o tema claro.
- Passou: `list_nav::key_bindings()` é extendido em `main.rs` junto com os bindings do editor e Ctrl+Q.

**Veredito:** `APROVADO`.

---

## 4. Gates, testes e regressão

Comandos rodados em `/home/void/Projects/nexus/app` no HEAD `d868dad` (saída completa nos `.out` listados no §0):

| Gate | Comando | Exit | Resultado |
|---|---|---|---|
| fmt | `cargo fmt --all -- --check` | 0 | limpo (`g4-gate-fmt.out` vazio) |
| build | `cargo build --workspace --locked` | 0 | ok |
| test | `cargo test --workspace --locked` | 0 | **332 passed, 0 failed, 1 ignored** |
| clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | sem warnings |

Contagem por crate (extraída de `g4-gate-test.out`): `nexus-ui` 113 · `nexus-core` 55 · `nexus-service` 39 · `nexus-gpui` 44 · `nexus-storage` 81 = **332**; 1 ignored é o teste pré-existente de XDG já registrado no G0/G3. Os 44 testes do gpui incluem os 15 novos da leitura limpa e os 14 novos da fatia 2 (8 ListNav + 3 icons + 3 widgets).

**Bench (amostragem da evidência do autor, sem refazer a bancada):**
- `nexus-gpui-f4/bench-edit-r1.txt`: `opened_us=27474` (0,027 s), prepaint `median≈3,9 ms / máx 9,5 ms` (amostras 254, 3367, 3894, 7806, 9462 µs), `< 50 ms`.
- `nexus-gpui-f4/bench-read-r1.txt`: `opened_us=19414`, prepaint `median 7,8 ms / máx 8,5 ms`, `< 50 ms`.
- Nota grande de 13,6 MB (`bytes=13613991`), `visible_lines≈21` — coerente. Pico isolado `bench_key_us=59965` (~60 ms) no primeiro `apply_edit` reaparece; é o mesmo padrão pré-existente do spike F2/G3, não regressão e não bloqueante.
- `nexus-gpui-f4-widgets/gate-*.txt` do autor reproduz exatamente os mesmos 332/44 e 4 gates verdes.

---

## 5. Bugs encontrados

- **Nenhum bug bloqueante** nos dois commits julgados.
- **[Menor]** Numeração F4.1–F4.12 no §2 vs ordem 1–15 no §4 da spec — esclarecer no G2 completo (§1 acima).
- **[Menor, pré-existente]** Pico isolado de `bench_key_us` ~60 ms no primeiro `apply_edit` da nota grande — registrado no G3, não é regressão desta onda.
- **[Observação]** "icon" é a função `icon_button()`, não uma variante `ButtonKind` — critério funcional atendido.

---

## 6. Riscos residuais / pendências de ambiente

| Item | Estado | Passo exato para desbloquear |
|---|---|---|
| Gestos físicos (digitar, clicar, rolar, colar na janela) | `PENDENTE-AMBIENTE` | Abrir `nexus-gpui` na sessão Wayland com `computer_use` e um alvo indexável na janela; G3 já registrou que a janela não expõe alvo indexável ao driver |
| X11 | `PENDENTE-AMBIENTE` | `DISPLAY` vazio e `Xvfb`/`xterm` ausentes: provisionar sessão Xfce separada (relogin) e rodar `--shot` com `grim` substituído por `import`/`scrot` |
| IME CJK (Q-E04) | `PENDENTE-AMBIENTE` | Instalar `fcitx5` + `mozc` e digitar em `EntityInputHandler`; o código já está pronto, a dependência é do usuário |
| Contratos §3.1/§3.2 (índice/conexões no serviço) | Em andamento no Backend | Painéis reais (Search/Tags/Tarefas/Outline/Conexões) não podem ser julgados até o Backend entregar; o painel dev usa apenas dados locais |
| Paridade F4.3–F4.15 | Fora desta onda | Welcome completo, casca, sidebar com busca/menu/DnD, diálogos, grafo, palette, settings, propriedades, read completo, conflito/recovery — ver §7 |
| Leitura limpa | Lacuna declarada | Links clicáveis, metadados, tabelas/imagens como blocos e sync de scroll ficam para F4.7/F4.14 |

Nada disso bloqueia o aceite parcial destas duas fatias.

---

## 7. O que falta para o G2 completo (portão final da F4)

Ordem do §4 que ainda depende de julgamento:
3. Contrato §3.1+§3.2 (Backend) → 4. Painéis Search/Tags/Hoje/Outline/Favoritos + Conexões → 5. Contrato §3.3+§3.6 (Backend) → 6. Welcome completo + casca → 7. Sidebar Arquivos + diálogos → 8. Tarefas → 9. Find/replace/formatação/gutter/code highlight → 10. Palette → 11. Settings → 12. Grafo → 13. Propriedades editáveis → 14. Read completo → 15. Conflito/recovery/autosave.

Cada fatia fecha com testes novos no `nexus-gpui`, capturas `--shot` dark/light e os 4 gates verdes. O G2 completo só deve ser emitido quando o conjunto estiver na branch e as pendências de ambiente relevantes forem tratadas ou aceitas como ressalva pelo CTO.

---

## 8. Veredito final e recomendação

| Commit | Veredito |
|---|---|
| `199d951` — spec F4 + leitura limpa | `APROVADO` |
| `d868dad` — fatia 2 (ListNav/icons/widgets/painel dev) | `APROVADO` |
| **G2 parcial (onda 4)** | **`APROVADO` com as ressalvas dos §5–§6** |

**Recomendação:** manter o aceite parcial e liberar o Frontend para a fatia 3 **somente depois** que o Backend entregar os contratos §3.1/§3.2. A leitura limpa resolve a ressalva visual do G3; a fatia 2 entrega ListNav/ícones/widgets sem inventar contrato de serviço e sem alterar o comportamento padrão. Gestos físicos, X11 e IME CJK permanecem `PENDENTE-AMBIENTE` e devem constar como lacuna verificável no G2 completo.
