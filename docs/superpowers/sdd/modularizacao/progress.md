# SDD ledger — plan: docs/superpowers/plans/2026-11-18-modularizacao.md

Estado real da ETAPA 3 — MODULARIZAÇÃO (SPEC-REFAC-001).
Atualizado em 2026-11-18, após auditoria pós-execução e autorização de
fechamento.

## Estado da ETAPA 3

**CONCLUÍDA COM RESSALVAS** (auditoria m01895: opção 2 — aprovar com resalvas).

### Commits relacionados (branch master)

| Commit | Data | Conteúdo |
|---|---|---|
| 8f12acf | 2026-11-18 11:12 | docs: progress ledger for modularization |
| c66b26c | 2026-11-18 17:52 | chore: finalize workspace refactoring — move main.rs to nexus binary crate, fix imports and formatting |
| 3bd00e0 | 2026-11-18 19:23 | docs: ETAPA 3 relatório final, ADRs e docs atualizadas; corrige .gitignore |

Baseline da ETAPA 2: b4e471e (2026-11-18 00:10).

### Crates criados e responsabilidades

- **nexus-core** (`crates/nexus-core/`): domínio puro — `markdown.rs`
  (parser), `clock.rs` (relógio local), `theme_types.rs` (ThemeMode,
  ACCENTS u32, accent_count). Sem egui, sem filesystem, sem SQLite.
- **nexus-storage** (`crates/nexus-storage/`): persistência — `vault.rs`
  (vault Markdown, tmp+rename), `index.rs` (índice em memória +
  index.json), `save_queue.rs` (thread nexus-save), `settings.rs`
  (JSON). Sem egui.
- **nexus-ui** (pacote `nexus`, `crates/nexus-ui/`): interface — `app.rs`
  (NexusApp), `theme.rs`, `icons.rs`, `ui/` (10 módulos), `main.rs`
  (binário `nexus`).

### Resultado das validações (executadas na auditoria, m01895)

| Comando | Resultado |
|---|---|
| cargo build --workspace | OK |
| cargo test --workspace | 56/56 PASS (core 16, ui 16, storage 24) |
| cargo nextest run --workspace | 56/56 PASS |
| cargo fmt --all --check | limpo |
| cargo clippy --workspace | 3 avisos pré-existentes, 0 erros |
| cargo-machete | limpo |
| cargo-deny check | advisories/bans/licenses/sources ok |
| cargo doc --workspace --no-deps | OK |

### Decisões documentadas em ADRs

- **ADR-0001** (`docs/decisions/ADR-0001-modularizacao-workspace.md`):
  workspace com 3 crates (nexus-app da spec omitido — crate vazio não se
  justifica; composição mora no binário nexus).
- **ADR-0002** (`docs/decisions/ADR-0002-quebra-circular-settings-theme.md`):
  ThemeMode + ACCENTS (u32) extraídos para nexus-core/theme_types.rs;
  theme.rs (ui) mantém Color32; settings re-exporta para compatibilidade.

### Preservação de comportamento

- Diff vs b4e471e: markdown.rs, clock.rs, vault.rs, save_queue.rs,
  icons.rs, welcome.rs, widgets.rs, browser.rs, right.rs, search.rs =
  0 linhas alteradas.
- app.rs: 10 linhas (só caminhos de import). theme.rs/editor.rs/mod.rs/
  sidebar.rs/dialogs.rs/palette.rs/settings_ui.rs: 2–4 linhas (imports).
- settings.rs: ThemeMode movido para core com `pub use` de compatibilidade.

## Pendências e ressalvas

1. **Subetapa 3.4 (Redução do NexusApp) — ADIADA para a ETAPA 4.**
   - Justificativa: a ETAPA 3 autorizada tinha escopo de extração de crates
     (3.1 core, 3.2 storage, 3.3 UI) sem quebrar comportamento; reduzir
     NexusApp exigiria redistribuir ~88 funções e ~20 chamadas std::fs,
     com risco de regressão fora do escopo autorizado.
   - Trabalho pendente (indicado para a próxima etapa):
     - Reduzir as responsabilidades concentradas em `NexusApp`.
     - Transferir operações de filesystem da UI para abstrações
       apropriadas em `nexus-storage`.
     - Preservar o comportamento atual.
     - Evitar uma refatoração ampla e não testável.
   - **Não alterar a implementação dessas funcionalidades na ETAPA 3.**
2. **CHANGELOG.md** — criado no fechamento da ETAPA 3 (autorização
   m01897), conforme SPEC-REFAC-001 §3.6.
3. Re-exports não-usados em nexus-ui/src/lib.rs — removidos no fechamento
   (zero usos verificados por grep; main.rs importa módulos próprios
   nexus::app/theme/ui).
4. `sidebar.rs.bak` — mantido (não rastreado, sem referências; remoção
   aguarda autorização explícita).
5. Débito antigo (não introduzido pela ETAPA 3): 3 clippy warnings,
   15 #[allow(dead_code)] "Phase 2", busca linear apesar de índice
   invertido.

## Verificação de conformidade

- Não iniciada a ETAPA 4.
- Não reduzido/reescrito NexusApp.
- Não movidas chamadas de filesystem.
- Sem SQLite/FTS5/Yrs/Ropey/WebSocket/backend/auth/cloud/E2EE.
- Nenhuma dependência adicionada.
- Nenhuma funcionalidade removida.
- `sidebar.rs.bak` preservado.
