# G23 — Correção BUG-G22-01: drift de +1 linha em `parse_blocks` (core/fix-table-line-drift)

**Veredito: APROVADO** em `9f9a7809851166cf52068df0b54976680d779c2d` — libera merge `core/fix-table-line-drift` → `master` pelo CTO.

Ambiente: Wayland (`wayland-0`, compositor mango), `DISPLAY` desligado; captura com `grim`; worked source em worktree isolada limpa `/home/void/qa-g23-table-drift` (HEAD destacado em `9f9a780`), cache de build reaproveitado de `/home/void/Projects/nexus/app/target` (somente cache; fonte isolada). Worktree extra `/home/void/qa-g23-scratch` usada só para o probe independente e restaurada limpa. Nenhum código da entrega alterado; nenhum merge autorizado ou realizado.

---

## 1. Status

`APROVADO` — a entrega julgada (`core/fix-table-line-drift`, ponta `9f9a780`) passa nos 4 gates, na fronteira, no probe original do G22 e na regressão visual pós-tabela. O `BUG-G22-01` está resolvido: o número de linha voltou a ser o físico após tabelas, sem mudança de API e sem alterar nenhum teste existente.

## 2. Diff, commit e fronteira

- Diff `9dc9124..9f9a780`: **1 arquivo, 55 inserções / 1 remoção** — `app/crates/nexus-core/src/markdown.rs`. Confere com o alegado (55+/1−).
- Commit `9f9a780` (`Developer <dev@nexus.local>`, `fix(core): corrige drift de +1 linha em parse_blocks após tabela (BUG-G22-01)`), trailer `Co-authored-by: OpenBot <335604065+openbotgit[bot]@users.noreply.github.com>` presente.
- Fronteira confere: `nexus-gpui`, `nexus-service`, `nexus-storage`, CI, `Cargo.toml`/`Cargo.lock`, docs/evidências intocados neste loop.
- Mudança funcional mínima: `line += 1` foi movido de antes do `match table_cells(...)` para dentro do braço `Some(row)` (junto com `i += 1`). A linha que **encerra** a tabela (`None => break`) deixa de incrementar `line`, que permanece com o número físico para o próximo bloco. O `line += 1` da linha de cabeçalho (fora do `while`) permanece. Sem mudança de assinatura de `parse_blocks` ou de `MdBlock`.
- 4 testes de regressão adicionados ao fim de `mod block_tests`, nenhum teste existente alterado (o diff só acrescenta linhas no módulo de teste): `heading_after_table_keeps_physical_line`, `blocks_after_two_tables_keep_physical_lines`, `heading_after_table_without_rows_keeps_physical_line`, `table_at_end_of_file_keeps_trailing_blank_line`.

## 3. Gates canônicos (4/4 exit 0)

Workspace em `app/`, `CARGO_TARGET_DIR=/home/void/Projects/nexus/app/target` (cache; fonte isolada na worktree). Logs `g23-gate-*.out` / `.exit` nesta pasta.

| Gate | Comando | Exit |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | **0** |
| build | `cargo build --workspace --locked` | **0** |
| test | `cargo test --workspace --locked` | **0** |
| clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | **0** |

Contagem do gate de teste: **449 passed / 1 ignored**, exatamente o alegado, sem perda nenhuma:

| Crate | passed | ignored | Delta |
|---|---|---|---|
| nexus-core | **59** | 0 | 55 → 59 (+4 regressões) |
| nexus-gpui | 235 | 0 | 0 |
| nexus-service | 74 | 0 | 0 |
| nexus-storage | 81 | 1 | 0 |

Os 4 testes novos rodaram e passaram (`g23-gate-test.out`): `test markdown::block_tests::blocks_after_two_tables_keep_physical_lines ... ok`, `heading_after_table_keeps_physical_line ... ok`, `heading_after_table_without_rows_keeps_physical_line ... ok`, `table_at_end_of_file_keeps_trailing_blank_line ... ok`. Warnings de manifest (`image`, `winit` não usados) aparecem, mas não são promovidos a erro; registrados como risco residual (seção 6).

## 4. Cenários testados

### 4.1 Probe original do G22 e cenários (reproduzidos de forma independente)

Probe injetado na worktree scratch `qa-g23-scratch` (sem tocar na entrega; restaurada limpa depois), com texto distinto do usado pelo Dev para evitar validação autorreferente. Log `g23-independent-probe.out`, SHA-256 `1e5358a35e33e908f72e215b…`. Resultado: `test markdown::tests::qa_g23_independent_probes ... ok` (1 passed, 59 filtered out).

| Cenário | Nota (linhas) | Linhas de bloco esperadas = obtidas | Resultado |
|---|---|---|---|
| Probe G22 — `## Depois` na linha 4 após 1 tabela | `# Titulo`, `\|x\|y\|`, sep, `\|9\|8\|`, `## Depois` | `[0, 1, 4, 5]` | ✓ (antes: heading na 5) |
| Tabela no meio + regra + marcador | `# T`, tabela, `## Meio`, `---`, tarefa | `[0, 1, 4, 5, 6, 7]` | ✓ regra e marcador na linha física |
| 2 tabelas | tabela, blank, tabela, `## Fim` | `[0, 3, 4, 7, 8]` | ✓ nenhum deslocamento cumulativo |
| Tabela sem linhas de dado | cabeçalho, sep, `## Depois` | `[0, 2, 3]` | ✓ |
| Tabela no fim do arquivo | cabeçalho, sep, dado | `[0, 3]` | ✓ blank final preservado |

O probe original do G22 esperava `(4, Heading "Depois")` e obtinha `(5, …)`; agora obtém `(4, …)`. BUG-G22-01 confirmado corrigido no core.

### 4.2 Regressão visual — tabela no meio em leitura (dark, 1 tema)

Binário GPUI da worktree de entrega (build do gate, linkado com o core corrigido): `/home/void/Projects/nexus/app/target/debug/nexus-gpui`. Nota `g22-smoke-note-rich.md` copiada para `/tmp/opencode/qa-g23-vault/rich.md`. Comando:

```
WAYLAND_DISPLAY=wayland-0 /home/void/Projects/nexus/app/target/debug/nexus-gpui \
  /tmp/opencode/qa-g23-vault/rich.md --read --theme=dark \
  --shot=.../g23-read-table-middle-dark.png
```

Exit 0, `grim_ok=true`. Captura `g23-read-table-middle-dark.png` (SHA-256 `dc39e5b73ee38d992d7d753e…`). Comparação direta com `g22-read-table-middle-dark.png` (pré-correção):

- **Antes (G22):** `Depois da tabela` renderizado pequeno, em cor de acento (`accent_text`, cor de sintaxe crua), sem escala de H2.
- **Depois (G23):** `Depois da tabela` renderizado como H2 branco, grande, com respiro acima/abaixo. ✓ escala, respiro e cor restaurados.

Variante compacta (`compact.md`, tabela seguida de H2, H3, `---` e duas tarefas) para conferir os marcadores: captura `g23-read-compact-dark.png` (SHA-256 `12ba0ea18d47d497f8d66728…`), exit 0, `grim_ok=true`.

- ✓ `Meio` (H2) e `Subtitulo` (H3) após a tabela com escala e respiro corretos.
- ✓ `---` após a tabela renderizado como filete horizontal.
- ✓ Tarefas `- [ ]` / `- [x]` logo após a tabela com marcadores de checkbox intactos.

Nenhuma regressão visual introduzida pela correção; os sintomas do BUG-G22-01 desapareceram.

## 5. Bugs encontrados

Nenhum que reprove. `BUG-G22-01` está **resolvido** em `9f9a780` (ver seções 4.1 e 4.2: probe e smoke pós-tabela agora corretos). Nenhum bug novo introduzido: fronteira de 1 arquivo, API inalterada, nenhum teste existente modificado, contagens inalteradas fora do core (+4).

## 6. Riscos residuais

1. Warnings de manifest `image` e `winit` não usados, pré-existentes (G20/G22); clippy `-- -D warnings` passa porque são avisos de workspace, não de crate.
2. Tema claro não repetido neste loop (o critério pediu explicitamente dark, basta 1 tema); a correção é independente de tema (muda apenas número de linha no core).
3. Clique físico em link/tarefa permanece **PENDENTE-AMBIENTE** (driver Wayland/mango não injeta ponteiro), conforme registrado no G22; não é afetado por esta mudança. Passos exatos na evidência G22, seção 6.
4. Corrida temporal real de `mtime`/save externo não é tocada por este commit.
5. Build/smoke foram feitos com cache reaproveitado do target principal; a fonte julgada esteve sempre isolada na worktree `qa-g23-table-drift` (0 arquivos sujos).

## 7. Evidência arquivada nesta pasta

`g23-gate-{fmt,build,test,clippy}.{out,exit}`, `g23-independent-probe.out`, `g23-read-table-middle-dark.{png,out}`, `g23-read-compact-dark.{png,out}`.

Worktrees mantidas: `/home/void/qa-g23-table-drift` (limpa, gates; 0 sujos) e `/home/void/qa-g23-scratch` (limpa, probe revertido; 0 sujos). Branch `core/fix-table-line-drift` em `9f9a780`, intacta. Nenhum código da entrega alterado; nenhum merge autorizado ou realizado.
