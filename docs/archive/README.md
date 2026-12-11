# Arquivo histórico de processo

Documentos encerrados da execução (auditorias e mapeamentos de etapas).
Não são fonte de verdade do estado atual do produto: prevalecem, nesta
ordem, o código em `app/crates/`, `docs/decisions/` (ADRs) e o `README.md`
da raiz. Mantidos por trilha histórica via `git log --follow`.

| Arquivo | Assunto | Data/escopo no próprio doc |
|---|---|---|
| `ETAPA5_ARCHITECTURE_AUDIT.md` | Auditoria de arquitetura e congelamento (etapas 5-6) | 2026-11-23, branch `feature/etapa-4-sqlite` |
| `ETAPA7_1_APP_RS_MAPPING.md` | Mapeamento de responsabilidades do antigo `app.rs` (3.263 linhas) | Etapa 7.1 |
| `ETAPA7_2_APPLICATION_SERVICES_PROPOSAL.md` | Proposta de application services/use cases | Etapa 7.2, decisão aprovada à época |
| `ETAPA9_AUDIT.md` | Auditoria de interação do editor; extração do EditSession | Etapa 9, Fase 1 |
| `AUDITORIA_FASE_B11.md` | Auditoria documental e encerramento da Fase B | Fase B.11 |
| `AUDITORIA_FASE_B12.md` | Reconciliação final e encerramento da Fase B | Fase B.12 |

Estes seis arquivos viviam na raiz do repositório e foram movidos para cá
sem alteração de conteúdo (`git mv`, histórico preservado).
