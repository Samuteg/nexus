# G22 — Polimento visual leitura/casca (gpui/reading-visual)

**Veredito: APROVADO** em `50ccd31d7f06a43165c976838c43621df38e0550` — libera merge da fatia para o CTO.

Ambiente: Wayland (`wayland-0`, compositor mango), `DISPLAY` desligado; captura com `grim`; binário e testes em worktree isolada limpa `/home/void/qa-g22-reading-visual` (HEAD destacado em `50ccd31`), cache de build em `/home/void/qa-g21-target` (somente cache; fonte isolada). Worktree extra `/home/void/qa-g22-scratch` usada só para o teste mínimo do core e restaurada limpa. Nenhum código da entrega alterado; nenhum merge autorizado ou realizado.

---

## 1. Status

`APROVADO` — a entrega julgada (`gpui/reading-visual`, ponta `50ccd31`) passa nos gates, na fronteira, nas capturas e no smoke de leitura. O gap do core está confirmado e nomeado como bug separado (seção 5), não bloqueante conforme o critério 6 da solicitação.

## 2. Diff, commits e fronteira

- Diff `7bc57e6..50ccd31`: 3 arquivos, 564 inserções / 85 remoções, **todos em `app/crates/nexus-gpui`**:
  - `src/editor/mod.rs`
  - `src/shell.rs`
  - `src/widgets.rs`
- 3 commits, trailer `Co-authored-by: OpenBot <335604065+openbotgit[bot]@users.noreply.github.com>` presente em todos:
  - `5cc1dfb` Fatia A — tipografia de leitura (coluna 760px centrada, escala H1-H6, respiro, citação com filete, fundo contínuo de código/citação, tabela com cabeçalho+zebra, HR como filete, marcador em acento).
  - `67cddfb` Fatia B — casca (card de Propriedades, tags pill, aba ativa sublinhada, filete de acento na árvore, cards de painel/conexões).
  - `50ccd31` correção — casamento de blocos por número de linha (não offset de byte) + guarda da zebra da tabela.
- Fronteira confere: `nexus-service`, `nexus-core`, `nexus-storage`, `nexus-ui` (removido), CI, `Cargo.toml`/`Cargo.lock` intocados nesta fatia.

## 3. Gates canônicos (4/4 exit 0)

Workspace em `app/`, `CARGO_TARGET_DIR=/home/void/qa-g21-target`. Logs `g22-gate-*.out` / `.exit` nesta pasta.

| Gate | Comando | Exit |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | **0** |
| build | `cargo build --workspace --locked` | **0** |
| test | `cargo test --workspace --locked` | **0** |
| clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | **0** |

Contagem do gate de teste: **445 passed / 1 ignored**, exatamente o alegado, sem perda nenhuma:

| Crate | passed | ignored |
|---|---|---|
| nexus-core | 55 | 0 |
| nexus-gpui | **235** | 0 (+5 novos) |
| nexus-service | 74 | 0 |
| nexus-storage | 81 | 1 |

Os 5 testes novos do gpui (`read_wrap_width`/`read_text_origin`, `read_body_line_px`/`read_heading_metrics`, `list_marker_end`/marcador, `read_kind_for_line`/`read_is_list_line`, `read_line_block`) cobrem coluna/escala/marcador/mapeamento linha→bloco. Warnings de manifest (`image`, `winit` não usados) aparecem, mas não são promovidos a erro; registrados como risco residual (seção 6).

## 4. Cenários testados

### 4.1 Capturas do Frontend (obrigatórias) — conferidas

Pasta `/home/void/OpenBot/Shared/Transfers/96a0b4ca-521b-410e-8be3-f574d53eadce/`; hashes SHA-256 conferidos contra `.openbot-transfer.json`, todos idênticos:

| Arquivo | SHA-256 (conferido) | Resultado |
|---|---|---|
| `read-dark.png` | `a8f38061…62c6` | coluna centrada, H1/H2 escalados, citação com filete, código com fundo contínuo, tabela header+zebra, HR filete, tags pill, card Propriedades, aba sublinhada, filete na árvore, cards de painel ✓ |
| `read-light.png` | `34492897…c64e6f` | mesmos elementos no tema claro, contraste preservado ✓ |
| `edit-dark.png` | `1c7c8382…07251` | edição intacta: gutter com números, sintaxe crua, grade uniforme, sem fundo de bloco, sem regressão ✓ |

Nota: as capturas do Frontend têm a tabela no **fim** da nota (`edit-dark.png`, linhas 15-18), o que não expõe o gap do core (seção 5).

### 4.2 Smoke de leitura reproduzido por QA (tabela no MEIO)

Nota própria `g22-smoke-note-rich.md` (copiada para esta pasta), com H1, H2 antes da tabela, tabela no meio, H2 depois da tabela, parágrafo, HR, link, tags inline, citação, tarefas e bloco de código. Comandos:

```
WAYLAND_DISPLAY=wayland-0 /home/void/qa-g21-target/debug/nexus-gpui \
  /tmp/opencode/qa-g22-vault/rich.md --read --theme=dark  --shot=.../g22-read-table-middle-dark.png
WAYLAND_DISPLAY=wayland-0 /home/void/qa-g21-target/debug/nexus-gpui \
  /tmp/opencode/qa-g22-vault/rich.md --read --theme=light --shot=.../g22-read-table-middle-light.png
```

Ambos exit 0, `grim_ok=true`. Capturas `g22-read-table-middle-{dark,light}.png` nesta pasta.

- ✓ Coluna máx. 760px centrada e originada no mesmo cálculo de wrap/paint/hit-test.
- ✓ H1 (`Programador Pragmático`) escalado; H2 **antes** da tabela (`Antes da tabela`) escalado e com respiro, nos dois temas.
- ✓ Citação com filete de acento à esquerda; código com fundo contínuo; tabela com cabeçalho em `accent_soft` e zebra em `panel` (linha 3 sim, linha 2 não — guarda do `50ccd31` funciona); HR como filete; tags pill no card do cabeçalho; aba ativa sublinhada; item ativo da árvore com filete.
- ✗ **H2 depois da tabela perde escala, respiro e cor** (aparece pequeno e em `accent_text`, cor de sıntaxe crua) — ver BUG-G22-01.
- ✗ Marcador de lista/tarefa depois da tabela perde o acento — mesma causa raiz.

### 4.3 Hit-test de link/tarefa com altura variável

- Inspeção de código: `handle_read_click` (`editor/mod.rs:2740`) deriva o byte do clique via `index_for_mouse` sobre as `PaintedLine`s do prepaint (topo acumulado e `PaintedLine.height_px` variáveis), e só depois usa `read_clean::task_checkbox_at` / `link_spans` sobre a linha de origem. Ou seja, o hit-test **não** depende dos índices de bloco; o deslocamento do core não desloca o alvo do clique. `toggle_task_line` também opera por offset de byte. ✓ por inspeção.
- Os 5 testes puros novos do gpui cobrem alturas variáveis e mapeamento de linha. ✓ no gate de teste.
- Smoke preparado: nota `g22-smoke-note-task.md` com tabela no topo e duas tarefas imediatamente depois, aberta em leitura (`g22-task-after-table-before-click.png`). Tentativa de clique real no checkbox via computer_use falhou com `Wayland cursor arrival timed out; click not sent` em background e foreground; o ambiente não aceita injeção de ponteiro. **PENDENTE-AMBIENTE** (passos exatos na seção 6).

### 4.4 Limitações declaradas pelo Frontend — julgamento

| Limitação | Julgamento |
|---|---|
| Tags inline sem pílula no corpo (`accent_text`) | Não bloqueia. Confirmado na captura (`#leitura #referencias` no corpo é texto colorido); as pills do card existem. Escopo declarado. |
| Código sem moldura arredondada | Não bloqueia. Fundo contínuo presente; cantos retos são escolha visual, não regressão. |
| Scroll-normalização aproximada na leitura | Não bloqueia. Declarada; sem evidência de falha funcional no smoke. Registrada como risco. |
| Serifada não adotada | Não bloqueia. Decisão justificada no código (`FONT_SANS` nas refs); o contrato pede "leitura bem formatada", não fonte específica. |

## 5. Bugs encontrados

**BUG-G22-01 — ALTA (backend; não bloqueante neste gate por critério explícito).**
`app/crates/nexus-core/src/markdown.rs:1514` (`parse_blocks`), ramo de tabela (~`1630-1645`): o laço das linhas da tabela incrementa `line` para a linha que **encerra** a tabela e faz `break` sem avançar `i`. Todo bloco seguinte recebe `line_no` com **+1** em relação à linha real.

- Teste mínimo (worktree scratch, restaurada): nota com cabeçalho de tabela na linha 1, separador 2, dado 3 e `## Depois` na linha 4. Resultado: `blocks=[(0, Heading "Titulo"), (1, Table …), (5, Heading "Depois"), (6, Blank)]` — esperado `(4, Heading "Depois")`, obtido `(5, …)`. Assert falha; log `g22-core-drift-probe.out`.
- Impacto visual confirmado: com tabela no meio, `read_kind_for_line`/`read_is_list_line` (que procuram o bloco por número de linha) casam a linha seguinte com o bloco da tabela em vez do título/lista. Consequência: título e marcador após a tabela perdem escala, respiro e acento; regras (`---`) seguintes também podem deixar de ser filetes. Capturas `g22-read-table-middle-{dark,light}.png`.
- Correção sugerida (fatia do Backend, fora deste escopo): não incrementar `line` para a linha que quebra o laço (avançar `i` e `line` juntos, ou decrementar `line` no `break`).
- **Não bloqueia o G22**: o critério 6 da solicitação manda registrar como bug separado para o Backend e só bloquear se quebrasse a entrega visual julgada; as 3 capturas julgadas (tabela no fim) e os critérios 1-5 passam. A entrega do Frontend está correta no código que possui; a causa é upstream. Severidade ALTA porque é user-visible em notas comuns (tabela no meio) — deve ser agendada como fatia do Backend antes de considerar a F4 "visualmente completa".

Nenhum outro bug que reprove a fatia.

## 6. Riscos residuais

1. **BUG-G22-01** pendente no core: até a correção do Backend, leitura de notas com tabela no meio perde formatação de títulos/regras/marcadores seguintes. Não é regressão introduzida por `gpui/reading-visual`, mas é defeito visível do produto.
2. **PENDENTE-AMBIENTE — clique físico em link/tarefa**: o driver de GUI não injeta ponteiro neste Wayland/mango (`Wayland cursor arrival timed out`). Passos exatos para verificação humana: (a) abrir `nexus-gpui <vault>/g22-smoke-note-task.md --read --theme=dark`; (b) clicar uma vez no `[ ]` da primeira tarefa logo abaixo da tabela; esperado: vira `[x]`, arquivo salvo, nenhuma seleção de texto; (c) abrir `rich.md` em leitura e clicar no link `[outra-nota]`; esperado: ação enfileirada para a casca abrir/navegar. Hit-test por inspeção de código e testes puros já cobrem a geometria de altura variável.
3. Scroll-normalização aproximada na leitura (declarada; não medida).
4. Warnings de manifest `image` e `winit` não usados, já presentes antes da fatia; clippy `-- -D warnings` passa porque são avisos de workspace, não de crate.
5. Gesto de alternar Edição/Leitura por atalho (`Ctrl+E`/`Ctrl+S`) e a abertura real de URL pelo clique não repetidos por QA; `--read` e os testes puros cobrem o caminho headless.

## 7. evidência arquivada nesta pasta

`g22-gate-{fmt,build,test,clippy}.{out,exit}`, `g22-core-drift-probe.out`, `g22-read-table-middle-{dark,light}.png`, `g22-task-after-table-before-click.png`, `g22-smoke-note-rich.md`, `g22-smoke-note-task.md`.

Worktrees mantidas: `/home/void/qa-g22-reading-visual` (limpa, gates) e `/home/void/qa-g22-scratch` (limpa, teste do core revertido). Branch `gpui/reading-visual` em `50ccd31`, intacta. Nenhum merge.
