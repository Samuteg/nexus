# ADR-0001 — Modularização em workspace Cargo (nexus-core / nexus-storage / nexus-ui)

**Data:** 2026-11-18
**Status:** Aceito
**Etapa:** SPEC-REFAC-001 ETAPA 3 — MODULARIZAÇÃO

## Contexto

O NEXUS era um crate único (`app/`) com ~10,6K linhas, onde o god-object
`NexusApp` (2.379 linhas) concentrava UI, regras de negócio e persistência.
A SPEC-REFAC-001 exige separação de interface, regras de negócio e
persistência, além de preparar a base para a arquitetura definitiva.

## Problema

- Acoplamento excessivo: UI acessava persistência diretamente; módulos
  circulares (`settings` ↔ `theme`).
- Impossibilidade de testar regras de domínio sem a interface.
- Dificuldade de evoluir o editor (PoC Ropey/Yrs) com o código monolítico.

## Alternativas consideradas

1. **Manter crate único, apenas reorganizar módulos internos** — mais simples,
   mas não impõe fronteiras físicas de dependência; o compilador não impede
   `ui` chamar `storage` diretamente.
2. **Workspace com 4 crates (nexus-app, nexus-ui, nexus-core, nexus-storage)**
   conforme especificação §4 — fiel ao documento, mas `nexus-app` (composição)
   seria um crate vazio já que `main.rs` mora no binário.
3. **Workspace com 3 crates: nexus-core, nexus-storage, nexus-ui (binário
   `nexus`)** — `nexus-ui` contém `main.rs` e a composição.

## Decisão

Opção 3. Estrutura final:

```text
app/
├── Cargo.toml                # workspace (members: 3 crates)
└── crates/
    ├── nexus-core/           # domínio puro (markdown, clock, theme_types)
    ├── nexus-storage/        # persistência (vault, index, save_queue, settings)
    └── nexus-ui/             # egui/eframe + binário nexus (app, icons, theme, ui/*)
```

Regras de dependência impostas pelo compilador:

- `nexus-core` **não** depende de egui nem de SQLite (só `libc` para
  `localtime_r`).
- `nexus-storage` depende de `nexus-core`.
- `nexus-ui` depende de `nexus-core` + `nexus-storage`.

## Consequências

- Positivas: fronteiras físicas; domínio testável sem UI; prepara PoCs do
  editor; dependências circulares impossibilitadas por construção.
- Negativas: `main.rs` mudou de `app/src/` para `app/crates/nexus-ui/src/`;
  `app/Makefile` e scripts precisam revisão futura (fora do escopo da ETAPA 3).

## Riscos

- Mudança de caminhos pode quebrar scripts externos (`run_nexus_x11` usa
  `target/debug/nexus` — caminho de saída inalterado, pois o binário continua
  no workspace root `target/`).
- `sidebar.rs.bak` permanece intencionalmente (inspecionado: backup legado,
  sem referência no código; remoção aguarda autorização explícita).

## Referências

- SPEC-REFAC-001 §§3, 4, 4.2
- Plano: `docs/superpowers/plans/2026-11-18-modularizacao.md`
- Ledger: `docs/superpowers/sdd/modularizacao/progress.md`
