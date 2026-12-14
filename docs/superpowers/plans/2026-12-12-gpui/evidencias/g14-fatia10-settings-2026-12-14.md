# G14 — Julgamento QA da fatia 10 da F4 (Settings e temas, §2.10 / §4 item 11)

- **Data:** 2026-12-14
- **Commit julgado:** `6c675c37d9a56d029b0d36929a1c3b1db71e74e1` (branch `gpui/f4-settings`)
- **Base:** `6c667e4` (fatia 9 integrada no G13)
- **Worktree isolada:** `/home/void/qa-g14-settings`
- **Diff `6c667e4..6c675c3`:** 8 arquivos, todos em `nexus-gpui` — `settings.rs` (novo, 606 linhas), `shell.rs`, `theme.rs`, `editor/mod.rs`, `editor/layout.rs`, `palette.rs`, `widgets.rs`, `main.rs`
- **Commits:** `fa27228` tema/contraste, `775576a` modelo puro, `ea554c7` editor re-shape, `fa7dd82` tela+fiação, `16ec5ef` fix espelho pelo tema aplicado, `6c675c3` clippy

> Evidência gravada incrementalmente. Seções 2 (gates) e de veredito preenchidas ao final.

## 1. Ambiente e árvore

- Worktree criada com `git worktree add --detach /home/void/qa-g14-settings 6c675c3`; HEAD confirmado `6c675c37d9a56d029b0d36929a1c3b1db71e74e1`, `git status --short` vazio (árvore limpa).
- `git diff --stat 6c667e4..6c675c3`: 8 arquivos, 2391 inserções / 267 remoções, **todos em `app/crates/nexus-gpui/src/`**. Nenhuma mudança em `nexus-service`, `nexus-core`, `nexus-storage`, `nexus-ui`. (Preencher detalhes de cada arquivo abaixo.)

## 2. Gates (fmt / build / test / clippy)

Rodados sequencialmente na worktree isolada `/home/void/qa-g14-settings/app`, target limpo (sem reaproveitamento), com o mesmo comando-padrão das fatias 11/12/13:

| Gate | Comando | Exit |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | 0 |
| build | `cargo build --workspace` | 0 (22m53s, primeira compilação) |
| test | `cargo test --workspace` | 0 — **491 passed / 1 ignored** |
| clippy | `cargo clippy --workspace --all-targets -- -D warnings` | **101 — 2 erros em código de teste** |

- `nexus-gpui`: **179 passed / 0 ignored** (158 do G13 + 21 novos), exatamente o esperado. Demais: `nexus` 113, `nexus-core` 55, `nexus-service` 63, `nexus-storage` 81 passed / 1 ignored, doctests 0.
- **Divergência com o relato do autor**: `cargo clippy --workspace -- -D warnings` (sem `--all-targets`) sai **exit 0** no mesmo commit (`g14-gate-clippy-no-targets.out`) — o código de produção está limpo. Os 2 erros aparecem só ao lintar os testes, que é o gate que este QA usou no G12/G13 (`g12`/`g13-...md`, mesmo comando) e o padrão mantido nesta série.
- Após aplicar os 2 ajustes test-only descritos em "Bugs Encontrados" na worktree de QA (a branch `gpui/f4-settings` **não** foi alterada), `fmt --check` e `clippy --workspace --all-targets -- -D warnings` voltam **exit 0** (`g14-gate-clippy-fixed.out`). Build/test já estavam 0 antes do ajuste.
- Logs: `g14-gate-fmt.out`, `g14-gate-build.out`, `g14-gate-test.out`, `g14-gate-clippy.out`, `g14-gate-clippy-no-targets.out`, `g14-gate-clippy-fixed.out`, resumo em `g14-gates-summary.txt` (mesmo diretório).

## 3. Modal Settings 3 abas, Ctrl+comma/palette, bloqueio de atalhos, Esc/foco

- **3 abas** (`settings.rs:15-52`, `shell.rs:3024-3049`): Aparência/Editor/Geral na ordem e com os rótulos do egui (`settings_ui.rs:21-27`). `SettingsTab::cycle` cobre Tab/Shift+Tab; `from_name` lê as flags dev (`--settings=<aba>`).
- **Abertura**: binding `ctrl-,` → `OpenSettings` no contexto `PALETTE_SHELL_CONTEXT` (`shell.rs:459`); `on_open_settings` (`:2627`) alterna abre/fecha no nível lógico; `open_settings`/`try_open_settings` ressincronizam o espelho e guardam o `FocusHandle` corrente (`:2606-2624`). O comando da palette `Configurações` agora despacha `PaletteEffect::OpenSettings` (`palette.rs:214`) e `PaletteOutcome::OpenSettings` (`shell.rs:2093,2217`) — saiu do conjunto pendente. Teste `settings_palette_command_opens_screen_and_only_graph_stays_pending` (`:7952`) confirma.
- **Bloqueio**: `settings_blocked` (`:2600`) = diálogo/palette/menu aberto; `palette_blocked` (`:1836`) agora inclui `settings_open`, então Settings aberta bloqueia a palette; teste `settings_blocked_by_dialog_and_initial_dev_open` (`:8026`) cobre o inverso (diálogo bloqueia Settings).
- **Esc/backdrop/foco**: `on_settings_key` (`:2861`) ignora modificadores, `escape` chama `close_settings` que devolve o foco capturado (`:2654`); backdrop fecha via `on_settings_backdrop_click` (`:2896`); o cartão chama `cx.stop_propagation()` no mouse down (`:3394`), então clique dentro não fecha. Teste `settings_blocked_by_dialog_and_initial_dev_open` confirma `settings_close_state()` devolve o handle (ou `None` na abertura dev).
- **Risco nomeado (não bloqueante)**: o binding `ctrl-,` vive no contexto da casca, montado na `root` (`:6499-6503`); o overlay de Settings é **irmão** da `root` (`:6580-6584`) e o cartão recebe foco próprio (`:5633-5643`). Assim, o caminho de foco com Settings aberta não passa pela `root`, e o `on_settings_key` descarta teclas com Ctrl — o "alterna para fechar" por Ctrl+comma não é verificável por código e depende da sessão manual; Esc/backdrop fecham de forma confirmada. Padrão idêntico ao da palette (aprovada no G13). Classifico como risco/residual, não como defeito bloqueante.

## 4. Persistência via serviço §3.6, reload, contraste acento×tema

- **Única escrita** (`persist_working_settings`, `shell.rs:2665`): `service.save_settings(&working)`; em vault demo só espelho em memória; erro vira toast. `grep` por escrita direta de `settings.json` no diff gpui: nenhuma (toda escrita passa pelo serviço).
- **Reload** (teste `settings_changes_persist_through_service_and_reload`, `:7969`): tema Claro, acento 2 (índice 99 = no-op), font 18, reading 20, autosave 1500 e pasta válida "Diarios" voltam exatos de um novo `EditorService` sobre o mesmo `settings-test.json`; pasta inválida "a/b" não grava (volta "Templates"). Tokens da casca aplicados na hora (`theme.dark == false`, `font_scale == 18/15`).
- **Contraste AA** (`theme.rs:80-160`, `with_accent_text:244-276`): portes de `contrast/mix/readable_on/readable_text`, mínimo 4.5:1, acento escurece no claro e clareia no escuro até passar em todas as superfícies. Quirks fiéis ao egui registrados: `accent_soft = #EEE9FF` sólido no claro e `selection` do Violeta (`PRIMARY`), não do acento (`theme.rs:173-175,228-229`; egui `theme.rs:261-264`). Testes `check_theme` para 4 acentos × 2 temas cobrem texto/accent_text/muted/faint/on_accent/on_danger; `readable_text_darkens_accent_on_light_and_lightens_on_dark` testa a regra, `accent_index_out_of_range_falls_back_to_violet` o fallback.

## 5. Tabela campo→status (autosave/daily_template/reduced_motion honestos), validação de pastas

- **Tabela** (`settings.rs:247-296`, `FIELD_STATUS`): 9 campos com status explícito — `theme/accent/font_size/reading_size` = aplicado ao vivo + persistido; `autosave_ms` = persistido; disparo pendente; `daily_folder/templates_folder` = persistidos (validados); `daily_template` = persistido; tela pendente; `reduced_motion` = detecção portada; sem superfície animada hoje. Teste `field_status_declares_autosave_and_daily_template_honestly` trava as palavras "pendente"/"tela pendente" e rejeita status fora do conjunto declarado.
- **Tela sem fingimento**: aba Editor mostra aviso literal — "O disparo automático chega na fatia de conflito/recovery (§2.12); aqui o valor só salva e volta do disco" (`shell.rs:3256-3264`). Não há combó de `daily_template` nem toggle de `reduced_motion` na tela (o egui tem o combó em `settings_ui.rs:190-220`, aqui declarado fora do escopo) — nenhum controle que pareça funcionar e não funcione.
- **Validação de pastas** (`commit_folder` usa `valid_folder_segment` do storage, `settings.rs:62-70`): rejeita `/`, `\`, `..`, vazio e só-espaços; inválido marca erro visível (`FOLDER_ERROR`, texto idêntico ao toast do egui), reverte o draft para o valor confirmado e **não grava** o valor inválido (`commit_one`, `:141-190`). Testes `folder_segment_rejects_separator_dotdot_and_empty`, `commit_all_writes_only_valid_values_and_reverts_invalid_drafts` e o de integração `settings_invalid_folder_shows_error_and_writes_nothing` (`:8005`) confirmam erro no campo, draft revertido e `settings.json` inalterado. Válido aparece aparado (`"  Meu Diário  "` → `"Meu Diário"`).
- **Reduced motion** (`settings.rs:305-400`, `prefers_reduced_motion`): `NEXUS_REDUCED_MOTION` (1/true/yes/on) vence e nem sonda; depois gsettings GNOME e `kdeglobals [KDE] AnimationDuration=0`, com prazo de 150 ms por helper. Testes `reduced_motion_env_override_parsing` e `kde_globals_animation_duration_parsing` portam os casos do egui (`theme.rs:765-833`).

## 6. Re-shape do editor sem perder seleção, precedência flag>sessão>salvo

- **Re-shape** (`editor/mod.rs:380-400`, `set_reading_size`): clamp 10–30, guarda de no-op, troca `body_px`, limpa `wrap.clear()` + `gutter_cache.clear()` e incrementa `text_version` (mesmo gesto que invalida find/gutter na fatia 8) — **não toca** em `text` nem em `buffer.selection`. Abertura já aplica a fonte salva (`shell.rs:1328-1330`), e cada mudança propaga `set_reading_size` a todas as abas (`:2755-2764`). `line_height_for = body_px * 22/15` substitui a altura fixa em todo hit-test/pintura; teste `line_height_scales_with_reading_size` trava 15→22, 30→44, 16.5→24.2.
- **Precedência** (`main.rs:225-234`): `--theme`/`NEXUS_GPUI_THEME` explícitos vencem; sem eles, modo/acento/escala vêm de `load_settings()` (serviço, §3.6), nenhuma escrita no startup. `--settings-accent` é só captura, filtrado por `< ACCENTS.len()`. O espelho da tela usa `settings_from_applied` (`:560-578`) derivando modo/acento/escala do `Theme` **aplicado** (sessão/flag) e o resto do `Settings` salvo, na construção e em cada abertura — o fix `16ec5ef` corrigia o chip errado quando `--theme=light` sobre um salvo escuro. Teste de integração de reload cobre a persistência; `settings_changes_persist_through_service_and_reload` valida o caminho salvo.

## 7. Fronteira só nexus-gpui e regressão

- `git diff --stat 6c667e4..6c675c3`: 8 arquivos, 2391+/267-, **todos em `app/crates/nexus-gpui/src/`** — `settings.rs` (novo), `shell.rs`, `theme.rs`, `editor/mod.rs`, `editor/layout.rs`, `palette.rs`, `widgets.rs`, `main.rs`. Zero mudança em `nexus-service`, `nexus-core`, `nexus-storage`, `nexus-ui`. Contrato §3.6 (`save_settings`/`load_settings`) consumido sem alteração.
- `nexus-service` continua sem egui/gpui/eframe; `widgets.rs` só troca `px(…)` por `tsz(theme, …)` para escala de fonte — nenhuma lógica nova.
- Regressão das fatias anteriores coberta pelos testes de palette/tema/histórico existentes (ver contagem nos gates).

## 8. Bugs Encontrados

**BUG-G14-01 — `clippy -D warnings --all-targets` falha em 2 lints de teste introduzidos na fatia 10**

- **Severidade:** baixa (código de teste; não afeta o produto, mas derruba o gate de CI e contradiz o relato "clippy 4/4 exit 0").
- **Passos para reproduzir:** na worktree em `6c675c3`, `cargo clippy --workspace --all-targets -- -D warnings` → exit 101.
- **Resultado esperado:** exit 0, como no G12/G13. **Atual:** 2 erros:
  1. `settings.rs:450-451` — `field_reassign_with_default` no helper novo `settings_with_folders()` (`let mut s = Settings::default(); s.daily_folder = …; s.templates_folder = …;`).
  2. `shell.rs:7807` — `single_element_loop`: o teste `palette_pending_commands_toast_honestly_instead_of_faking_success` passou a iterar um único elemento quando a fatia 10 removeu `Configurações` do conjunto pendente (2 → 1).
- **Correção mínima verificada por mim** (aplicada só na worktree de QA):
  - helper → `Settings { daily_folder: "Diário".into(), templates_folder: "Templates".into(), ..Default::default() }`.
  - loop de 1 elemento → bloco `{ let (command, label) = (PaletteCommand::ToggleGraph, "Abrir grafo"); … }`.
  - Com isso `fmt --check` e `clippy --all-targets -D warnings` fecham 0; os 21 testes seguem passando (a correção é sintática, sem mudança de asserção).

## 9. Veredito e riscos residuais

**Status: REPROVADO** — no estado entregue (`6c675c3`), o gate `clippy --workspace --all-targets -- -D warnings` falha (BUG-G14-01). Todos os critérios funcionais de §2.10 passaram; a reprovação é exclusivamente de gate, com correção test-only de 2 pontos já verificada por mim. Não integre sem aplicar os 2 ajustes acima (ou confirmar que o gate canônico do time é sem `--all-targets`, o que mudaria o padrão dos G12/G13).

**Cenários testados**
- Passou: fmt 0, build 0, test 0 (**491 passed / 1 ignored**, gpui 179 = 158+21).
- Passou: modal 3 abas, abertura por palette (Configurações fora do pendente, só grafo), bloqueio mútuo com diálogo/palette, Esc/backdrop com devolução de foco.
- Passou: persistência pelo serviço em todos os campos mudáveis + reload fiel; contraste AA por 4 acentos × 2 temas com os quirks do claro preservados.
- Passou: tabela campo→status honesta (`autosave_ms` e `daily_template` declarados, sem controle falso); pasta inválida rejeitada com erro visível, draft revertido e zero escrita.
- Passou: re-shape do editor (caches limpos, versão do texto bumpada, texto/seleção intactos); precedência flag/env > sessão > salvo com espelho derivado do tema aplicado.
- Passou: fronteira limpa — só `nexus-gpui` (8 arquivos), nenhuma escrita direta de `settings.json` no diff.
- **Falhou:** gate clippy `--all-targets` (BUG-G14-01).

**Riscos residuais**
- `PENDENTE-AMBIENTE`: Ctrl+comma para **fechar**, cliques, digitação e IME CJK em sessão manual. Passo exato: (1) abrir o app com `--settings=appearance`, (2) Ctrl+, e conferir que não fecha quando o cartão tem foco (binding escopado à `root`, cartão é irmão com foco próprio; Esc/backdrop fecham), (3) digitar `a/b` em "Pasta de templates", Enter → erro visível e arquivo inalterado, (4) trocar acento e conferir check na aba Aparência, (5) reiniciar e conferir persistência.
- `Ctrl+,` toggle-for-close não comprovado por código (vide §3) — padrão idêntico ao da palette aprovada no G13; classificado como risco, não defeito.
- `daily_template` sem tela (declarado) e `reduced_motion` sem superfície animada (declarado) ficam como pendências honestas para fatias futuras.
- Bench de re-shape com a fixture de 120k linhas recomendado em `spec-f4-paridade-gpui.md:532` **não foi reproduzido por mim** e não consta no relato do autor; fora do despacho G14, registrado como não testado.
- `settings.save()` direto em `on_forget_recent` (`shell.rs:6837`) é **pré-existente da fatia 5** (G8), fora deste diff — não é regressão da fatia 10.

---

## 10. Adendo — re-julgamento G14 loop 1 (`a2c27c9`)

**Correção entregue:** commit `a2c27c9` sobre `6c675c3`, só os 2 pontos de teste do BUG-G14-01.

**Diff `6c675c3..a2c27c9` (conferido por mim):** 2 arquivos, 16+/16-, **nenhuma mudança funcional escapou**:
- `settings.rs`: helper `settings_with_folders()` virou literal estruturado com `..Default::default()` (troca `field_reassign_with_default` por syntaxe canônica; mesmos valores "Diário"/"Templates").
- `shell.rs`: teste `palette_pending_commands_toast_honestly_instead_of_faking_success` perdeu o `for` de 1 elemento, corpo dedentado com **as mesmas asserções** (texto do toast, `ToastKind::Info`, `dialog.is_none()`).
- `git status --porcelain` na worktree limpa: vazio.

**Gates completos (forma canônica, worktree isolada `/home/void/qa-g14-loop1`, `app/`, `--locked`):**

| Gate | Comando | Exit |
|------|---------|------|
| fmt | `cargo fmt --all -- --check` | **0** |
| build | `cargo build --workspace --locked` | **0** |
| test | `cargo test --workspace --locked` | **0** — **491 passed / 1 ignored**, gpui **179** |
| clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | **0** |

Contagens por crate (soma 491): core 113, storage 55, gpui 179, service 63, ui 81 (1 ignored em ui). Idênticas ao G14 pré-correção — a correção é sintática, sem tocar em asserção nem em código de produto.

Logs: `g14-loop1-gates.out`, `g14-loop1-gates-summary.txt` (neste diretório).

**Veredito final do loop 1: APROVADO.** BUG-G14-01 resolvido; gate `clippy --all-targets -D warnings` agora exit 0. O veredito funcional do G14 (§2.10 inteiro) fica integralmente de pé. Único risco residual que segue: `Ctrl+,` para **fechar** sem comprovação por código — `PENDENTE-AMBIENTE` nomeado, não bloqueante (mesmo padrão da palette aprovada no G13; Esc/backdrop fecham confirmados).
