# G21 — Julgamento QA: janela não mapeia sem flags (activate_window)

- **Data:** 2026-12-16 (sessão Wayland/mango; capturas com horário local 15/12 22:07–22:08)
- **Commit julgado:** `3bfef7d` (branch `gpui/fix-window-activate`), HEAD desanexado da worktree isolada `/home/void/qa-g21-window-activate`, `git status --short` vazio
- **Base:** `b2e1dfb` (master atual; `git rev-parse 3bfef7d^` = `b2e1dfb55152d466ab08651dfe08fafff9866434`)
- **Commits:** 1, trailer `Co-authored-by: OpenBot <335604065+openbotgit[bot]@users.noreply.github.com>` presente
- **Diff `b2e1dfb..3bfef7d`:** 1 arquivo, **+12/−0**, só `app/crates/nexus-gpui/src/main.rs`

## 1. Fronteira (critério 1)

- `git diff --stat b2e1dfb..3bfef7d` → só `app/crates/nexus-gpui/src/main.rs`. Nada em core/service/storage/gpui (além do main), docs, Cargo.*, CI ou tools. ✓
- O diff é um único ramo `else` depois de `if let Some(shot) / else if bench / else if let Some(ms) = quit_after_ms`, chamando `window.activate_window()` após `opening.await`. Ramos shot/bench/quit **intactos**; a cadeia if/else-if/else garante que `opening` é movido uma só vez. ✓
- API confirmada no gpui fixado (`66c3bc7`): `crates/gpui/src/window.rs:7737` → `pub fn activate_window(&self) { self.platform_window.activate(); }`, documentado como "Focus the current window and bring it to the foreground at the platform level". ✓

## 2. Gates canônicos (critério 2)

Worktree isolada limpa `/home/void/qa-g21-window-activate`, workspace em `app/`, `CARGO_TARGET_DIR=/home/void/qa-g21-target` (disco principal; `/tmp` é tmpfs de 1,9 G). Logs `g21-gate-*.out`/`.exit` e `g21-runtime.log` nesta pasta.

| Gate | Comando | Exit |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | **0** |
| build | `cargo build --workspace --locked` | **0** |
| test | `cargo test --workspace --locked` | **0** |
| clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | **0** |

- Contagens do `test`: **440 passed / 1 ignored**, 0 falhas. Por crate: gpui **230**, nexus-service **74**, nexus-core **55**, nexus-storage **81** (+1 ignored). Idêntico ao baseline do G20/G21; nenhuma perda nova. ✓
- Build de `target` nova levou 21m26s (cold build), sem disco cheio e sem mudança de código. ✓

## 3. Smoke Wayland/mango sem flags (critério 3)

Ambiente: `WAYLAND_DISPLAY=wayland-0`, `DISPLAY` desligado, compositor mango; captura de output com `grim`. Binário sob teste: `/home/void/qa-g21-target/debug/nexus-gpui`, compilado na worktree isolada. Cada caso rodou com os anteriores encerrados (nenhum processo NEXUS residual).

| Caso | Comando | Resultado | Evidência |
|---|---|---|---|
| Binário puro | `nexus-gpui` | Janela **NEXUS** mapeada e ativa (borda amarela de foco), Welcome com cursor no campo de vault; processo vivo | `g21-smoke-pure-desktop.png` (278 KB), `g21-smoke-pure.log` |
| Vault posicional | `nexus-gpui /home/void/qa-g21-vault` | Workspace `qa-g21-vault` mapeado, árvore com `nota.md`, painéis e status bar | `g21-smoke-vault-desktop.png` (91 KB), `g21-smoke-vault.log` |
| `cargo run` puro | `cargo run -p nexus-gpui` (em `app/`, mesmo target) | Welcome mapeado, cursor no campo, Recents com `qa-g21-vault`; log `Finished`/`Running` | `g21-smoke-cargorun-desktop.png` (91 KB), `g21-smoke-cargorun.log` |
| `--quit-after-ms` | `nexus-gpui --quit-after-ms=1200` | **exit 0**, sem stderr | `g21-smoke-quit.exit` = `0`, `g21-smoke-quit.out` |

- `list_windows` listou a toplevel `NEXUS` durante o smoke puro (pid do processo 9069 vivo); a árvore AT-SPI do gpui não é identificável (`app_name: broken`, `pid: null`), então `get_window_state` por pid recusou o handle. A captura `grim` do output é a prova visual de mapeamento e foco. ✓
- `list_windows` antes do smoke mostrava só OpenBot, portal GTK e waybar — nenhuma janela NEXUS. Depois dos testes, todos os processos foram encerrados (`pgrep -af nexus-gpui` vazio). ✓
- O vault de teste `/home/void/qa-g21-vault` foi criado por esta QA (`nota.md` com `# Smoke / ota`), separado do vault do Frontend em `/tmp/opencode/smoke-vault`.

## 4. Evidência do Frontend (critério 4)

Pasta `/home/void/OpenBot/Shared/Transfers/73606a0b-b0fa-4aee-b550-5cc17bc323df/`, manifest `.openbot-transfer.json` (remetente agent-a4dec73c…):

| Arquivo | sha256 conferido | Conteúdo |
|---|---|---|
| `pre-no-window.png` | `6b0d7707…b74` | Antes: só a área de trabalho/OpenBot, sem janela GPUI (diagnóstico do bug) |
| `post-welcome.png` | `15c7d187…1f` | Depois, binário puro: Welcome NEXUS mapeada/focada |
| `post-vault.png` | `ae385d7c…20a` | Vault posicional aberto com `nota.md` |
| `post-cargo-run.png` | `222dd08b…779` | `cargo run` puro: Welcome mapeada |

Os quatro hashes batem com o manifest e as imagens foram revistas visualmente. Os três "post" foram **reproduzidos por mim** na worktree isolada (§3), com capturas próprias. O "pre" é evidência fornecida pelo Dev/CTO, não re-executada por esta QA.

## 5. Bugs encontrados

Nenhum neste diff. O comportamento relatado (janela presa em Running sem flags) não se reproduziu em `3bfef7d` nos quatro cenários acima.

## 6. Riscos residuais

1. **Pré-correção não re-executada por QA:** o "sem janela" em `b2e1dfb` vem do diagnóstico do CTO e de `pre-no-window.png`. A causalidade do fix é aceita pelo código (`activate_window` → `platform_window.activate`) e pela repro pós-correção, sem build do commit base. Não bloqueia o critério, que pede só o comportamento pós.
2. **Foco visível:** só o smoke puro exibiu a borda amarela de janela ativa; vault e cargo run mapearam com borda clara, sem o mesmo destaque. Os critérios para esses dois pedem apenas "abre", não foco; observado para acompanhamento, não tratado como defeito.
3. **PENDENTE-AMBIENTE (interação humana real):** clicar nos botões "Abrir vault"/"Abrir demonstração" e digitar num terminal próprio não foi feito por mim — abri os caminhos por linha de comando e capturei o output. Passos exatos: (1) `cargo run -p nexus-gpui` sem flags; (2) ver a Welcome aparecer e o cursor piscar no campo; (3) digitar `/home/void/qa-g21-vault` e Enter (ou clicar "Abrir vault"); (4) ver o workspace com `nota.md` na árvore; (5) repetir com `app/target/release/nexus-gpui`; (6) `nexus-gpui --quit-after-ms=1200` e conferir `echo $?` = 0.
4. **Warnings de deps não usadas** (`image`, `winit`) aparecem no log do `cargo run`; são do workspace manifest, preexistentes ao diff, e o `clippy -D warnings` passou. Sem efeito na entrega.

## 7. Veredito

**APROVADO** em `3bfef7d` — libera o merge `gpui/fix-window-activate -> master` por conta do CTO. Nenhum merge autorizado ou feito por esta QA; nenhum código da entrega alterado. Worktree `/home/void/qa-g21-window-activate` mantida, limpa; branch intacta. Logs e capturas em `docs/superpowers/plans/2026-12-12-gpui/evidencias/g21-*`.
