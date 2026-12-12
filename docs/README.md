# Mapa de documentação: onde mora cada documento

A documentação do projeto mora em `docs/`. As únicas exceções são arquivos
de **caminho fixo por ferramenta**, listadas no fim: o motor spec-driven lê
`.spec/constituicao.md` nesse caminho exato e grava provas em
`.spec/verification/`; os manuais de `app/docs/` ficam ao lado das tools que
documentam. O [`README.md`](../README.md) da raiz é o índice completo.

## Em `docs/`

| Casa | Dono | Conteúdo |
|---|---|---|
| `architecture.md` | Arquitetura técnica atual (diagramas Mermaid) | Crates, fluxo de dados, camadas da UI, build/CI/pacote, estado × visão |
| `product/` | Visão de produto | `PRODUCT.md` (posicionamento), `PRD.md` (requisitos e futuro), `REDESIGN_PLAN.md` |
| `decisions/` | Decisões de arquitetura (ADRs) | ADR-0001 modularização em workspace; ADR-0002 quebra circular settings/theme; ADR-0003 frontend GPUI |
| `refactoring/` | Relatórios de refatoração encerrados | `ETAPA-3-relatorio-final.md` |
| `archive/` | Histórico encerrado de etapas/auditorias | ETAPA 5–9 e Fases B.11/B.12; índice em `archive/README.md`. Não é fonte de verdade do estado atual |
| `superpowers/` | Planos de execução e progresso SDD de agentes | `plans/2026-11-18-modularizacao.md`, `sdd/modularizacao/progress.md`, `plans/2026-12-12-gpui/` (plano mestre + specs Backend/Frontend/QA da migração GPUI) |
| `assets/` | Imagens usadas nos documentos | `nexus-workspace.png` (screenshot do workspace, usada no README e na arquitetura) |

## Fora de `docs/` (endereço fixo, não mover sem trocar a ferramenta)

| Casa | Por que fica fora |
|---|---|
| `../.spec/constituicao.md` | O motor `onp-spec` lê exatamente este caminho (`project.js`); mover quebra a auditoria |
| `../.spec/verification/` | Provas gravadas pelo motor (`verify`); `.gitkeep` mantém a pasta no Git |
| `../.spec/features/` (quando existir) | Specs de features no formato que o motor espera |
| `../.spec/fundacao/`, `../.spec/arquitetura/`, `../.spec/encerramento/` | Artefatos históricos da era spec-driven (inventário, matrizes, relatório de fechamento); agrupados por tema |
| `../app/docs/` | Manuais operacionais ao lado das tools do workspace: `packaging-linux.md` (junto de `app/tools/package-linux.sh`) e `scale-benchmark.md` |
| `../app/tools/README.md` | Inventário das ferramentas locais de `app/tools/` |
| `../CHANGELOG.md`, `../README.md` | Entrada pública do repositório (convenção Git/GitHub) |
| `../.github/workflows/ci.yml` | O GitHub Actions só dispara workflow na raiz do repo |

Em caso de conflito, prevalece o código em `app/crates/` (fronteiras:
`nexus-core` independente de UI/persistência; `nexus-storage` persiste;
`nexus-ui` apresenta), depois os ADRs em `decisions/`, depois este mapa.
