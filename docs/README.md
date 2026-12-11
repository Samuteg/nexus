# Mapa de documentação: quem é dono de quê

Três casas de documentação convivem por função, não por duplicação.
Documento novo entra na casa do seu assunto:

| Casa | Dono | Exemplos atuais |
|---|---|---|
| `.spec/` | Artefatos do motor spec-driven, agrupados por tema: `fundacao/` (inventário, resumo arquitetural), `arquitetura/` (matrizes de traits, decisão de crates, análises) e `encerramento/` (plano da etapa 4, relatório de fechamento da Fase B, testes/warnings); `constituicao.md` fica na raiz de `.spec/` porque o motor a lê nesse caminho exato, e `verification/` é a pasta de provas do motor | `constituicao.md`, `arquitetura/decisao_6crates.md`, `encerramento/testes_warnings.md` |
| `docs/` | Decisões de arquitetura (ADRs), relatórios de refatoração encerrados e planos de processo | `decisions/ADR-0001`, `decisions/ADR-0002`, `refactoring/` |
| `docs/archive/` | Histórico encerrado de etapas/auditorias; não é fonte de verdade do estado atual. Ver `archive/README.md` | `ETAPA7_1_*`, `AUDITORIA_FASE_B12` |
| `docs/superpowers/` | Planos de execução e progresso SDD de agentes (superpowers) | `plans/2026-11-18-modularizacao.md`, `sdd/modularizacao/progress.md` |
| `app/docs/` | Manuais operacionais que acompanham as tools do workspace em `app/` | `packaging-linux.md` (ao lado de `app/tools/package-linux.sh`), `scale-benchmark.md` |
| `docs/product/` | Visão de produto: `PRODUCT.md` (posicionamento), `PRD.md` (requisitos e visão futura), `REDESIGN_PLAN.md` (plano de redesenho) | `PRD.md`/`PRODUCT.md` descrevem também visão futura (Tauri/React); não são o estado atual do código |
| Raiz do repo | Entrada pública: `README.md` (índice de toda a documentação) e `CHANGELOG.md` (registro factual de etapas) |  |

Em caso de conflito, prevalece o código em `app/crates/` (fronteiras:
`nexus-core` independente de UI/persistência; `nexus-storage` persiste;
`nexus-ui` apresenta), depois os ADRs em `docs/decisions/`.
