# Decisão: Proposta de 6 crates vs Arquitetura Atual de 3 crates

**Data:** 22 de novembro de 2026  
**Análise solicitada:** Comparação entre proposta de 6 crates e estado atual de 3 crates  
**Arquivo gerado:** Análise baseada em documentação oficial do projeto

---

## 1. Estado Atual (3 crates) — IMPLEMENTADO E APROVADO

### Estrutura Implementada (ADR-0001, ETAPA 3 concluída em 2026-11-18)

```text
app/
├── Cargo.toml                # Workspace com 3 members
└── crates/
    ├── nexus-core/           # Domínio puro (markdown, clock, theme_types)
    ├── nexus-storage/        # Persistência (vault, index, save_queue, settings)
    └── nexus-ui/             # Interface egui + binário nexus (app, icons, theme, ui/*)
```

### Responsabilidades Atuais

| Crate | Responsabilidade | Dependências |
|-------|------------------|--------------|
| **nexus-core** | Tipos de domínio puro, parser de Markdown, relógio, ThemeMode/ACCENTS (u32) | libc, serde |
| **nexus-storage** | Persistência, Vault (Markdown), índice em memória + snapshot JSON, fila de salvamento, settings | nexus-core, serde, serde_json, dirs |
| **nexus-ui** | Interface egui/eframe, composição (NexusApp), tema visual, ícones | nexus-core, nexus-storage, eframe, egui, image, dirs, winit |

### Validação (ETAPA 3 - Relatório Final 2026-11-18)

✅ **Build/Testes:**
- `cargo build --workspace` → OK (Finished dev profile, 20.98s)
- `cargo test --workspace` → 56/56 PASS (core: 16, ui: 16, storage: 24)
- `cargo nextest run --workspace` → 56/56 PASS

✅ **Qualidade de Código:**
- `cargo fmt --all --check` → Limpo
- `cargo clippy --workspace` → 1 aviso pré-existente (melhoria de 3→1 avisos)
- `cargo doc --workspace --no-deps` → OK
- `cargo deny check` → OK (licenças MIT corrigidas)
- `cargo machete` → Limpo (limitação documentada em falso positivo)

✅ **Requisitos SPEC-REFAC-001 ETAPA 3:**
- NexusApp não concentra tudo (módulos físicos separados)
- Core isolado da interface (0 deps de egui em nexus-core)
- Persistência isolada (nexus-storage)
- UI não acessa persistência diretamente (compilador garante)
- Sem dependências circulares (theme_types quebrou settings↔theme)
- Funcionalidades preservadas (mesmo baseline de testes)
- Build/clippy/qualidade executados

### ADRs Registradas

1. **ADR-0001** (`docs/decisions/ADR-0001-modularizacao-workspace.md`):
   - Decisão por workspace com 3 crates (alternativa 3 da especificação)
   - Justificativa: nexus-app vazio não se justifica; composição mora no binário nexus
   - Status: Aceito

2. **ADR-0002** (`docs/decisions/ADR-0002-quebra-circular-settings-theme.md`):
   - ThemeMode + ACCENTS (u32) extraídos para nexus-core/theme_types.rs
   - theme.rs (ui) mantém Color32; settings re-exporta para compatibilidade
   - Status: Aceito

---

## 2. Proposta de 6 crates — ARQUITETURA-ALVO (NÃO IMPLEMENTADA)

### Estrutura Proposta (RESUMO_ARQUITETURAL.txt §3.2, P-12)

```text
app/
├── Cargo.toml
└── crates/
    ├── nexus-app/            # Composition root: inicialização, montagem de dependências
    ├── nexus-ui/             # Interface egui/eframe
    ├── nexus-core/           # Domínio puro
    ├── nexus-editor/         # Responsabilidades específicas de edição
    ├── nexus-storage/        # Adaptadores de persistência
    └── nexus-infrastructure/ # Adaptadores externos/sistema operacional
```

### Responsabilidades Propostas

| Crate | Responsabilidade Proposta | Status |
|-------|---------------------------|--------|
| **nexus-app** | Ponto de composição, inicialização, ciclo de vida | Proposta |
| **nexus-ui** | Apresentação e encaminhamento de intenções | Proposta (já implementado) |
| **nexus-core** | Domínio e contratos independentes de infra | Implementado |
| **nexus-editor** | Edição de conteúdo avançada | Proposta (futuro) |
| **nexus-storage** | Persistência e repositórios | Implementado |
| **nexus-infrastructure** | Integrações externas (backend, E2EE, etc.) | Proposta (futuro) |

### Dependências Direcionais Propostas

```
nexus-app → nexus-ui, nexus-core, nexus-storage, nexus-editor, nexus-infrastructure
nexus-ui → nexus-core, nexus-storage
nexus-core → (nenhum)
nexus-editor → nexus-core
nexus-storage → nexus-core
nexus-infrastructure → nexus-core, nexus-storage
```

### Origem da Proposta

- **Fonte:** `.spec/fundacao/RESUMO_ARQUITETURAL.txt` (Página 4, §3.2)
- **Contexto:** Arquitetura-alvo discutida nas fases A/B, mas não implementada
- **Status:** Proposta apenas, sem commits ou implementação concreta

---

## 3. Análise Comparativa

### Semelhanças

| Aspecto | 3 Crates Atuais | 6 Crates Proposto |
|---------|-----------------|-------------------|
| nexus-core | ✅ Mesmo escopo | ✅ Mesmo escopo |
| nexus-storage | ✅ Mesmo escopo | ✅ Mesmo escopo |
| nexus-ui | ✅ Mesmo escopo | ✅ Mesmo escopo |
| nexus-app | ❌ Não existe | ✅ Composition root |
| nexus-editor | ❌ Não existe | ✅ Proposto para edição |
| nexus-infrastructure | ❌ Não existe | ✅ Proposto para integrações |

### Diferenças Principais

| Critério | 3 Crates Atuais | 6 Crates Proposto |
|-----------|-----------------|-------------------|
| **Maturidade** | ✅ Implementado, testado, aprovado | ❌ Proposta apenas |
| **Risco de Migração** | ❌ Nenhum (já implementado) | ⚠️ Alto (88 funções + 20 chamadas fs) |
| **Autorização** | ✅ ETAPA 3 aprovada (m01895/m01896) | ❌ Não autorizado |
| **Testes** | ✅ 56/56 testes passando | ❌ Nenhum teste de migração |
| **Documentação** | ✅ ADRs 0001 e 0002 registradas | ⚠️ Proposta no RESUMO_ARQUITETURAL.txt |
| **Bloqueios** | ❌ Nenhum | ✅ Fase B congelada, Fase C bloqueada |

### Justificativas da ETAPA 3 para 3 crates (ETAPA-3-relatorio-final.md §3.4)

> "A ETAPA 3 autorizada tinha escopo de extração de crates (3.1 core, 3.2 storage, 3.3 UI) **sem quebrar comportamento**; reduzir NexusApp exigiria redistribuir ~88 funções e ~20 chamadas std::fs, com risco de regressão fora do escopo."

---

## 4. Decisão Explícita Necessária

### Contexto (RESUMO_ARQUITETURAL.txt §12 - P-12)

> "Arquitetura de seis crates - Decisão explícita: manter proposta ou adotar; **não migrar durante auditoria**"

### Fatos que fundamentam a decisão

1. **Implementação atual é funcional e testada**
   - 3 crates funcionando e validados
   - 56 testes passando
   - Build/clippy/fmt/doc OK
   - Sem regressões

2. **Proposta de 6 crates é especulativa**
   - Não há implementação concreta
   - Não há autorização para migração
   - Fase B congelada, Fase C bloqueada (RESUMO_ARQUITETURAL.txt §9)

3. **Risco de migração é significativo**
   - ~88 funções precisariam ser redistribuídas (ETAPA-3-relatorio-final.md)
   - ~20 chamadas std::fs na UI precisariam ser movidas para abstrações em nexus-storage
   - Alto potencial para regressões não testáveis

4. **Arquitetura atual atende SPEC-REFAC-001**
   - Critérios de aceitação da ETAPA 3 foram cumpridos
   - Separação de responsabilidades está implementada
   - Dependências circulares foram eliminadas

### Opções de Decisão

#### Opção A: **Manter 3 crates como estado estável** ⭐ **RECOMENDADO**

**Justificativas:**
- Arquitetura atual é funcional, testada e aprovada
- Nenhum benefício imediato na migração para 6 crates
- Evita risco de regressões desnecessárias
- Permite consolidar a ETAPA 3 como marco estável
- nexus-editor e nexus-infrastructure podem ser extraídos quando necessário

**Ações:**
- Aprovar a arquitetura de 3 crates como estado atual
- Marcar P-12 como "REPROVADO - manter 3 crates"
- Consolidar documentação (ADRs, relatórios)
- Prosseguir para ETAPA 4 (refatoração de persistência) com base estável

#### Opção B: **Migrar para 6 crates agora**

**Requisitos:**
- Nova autorização explícita da equipe
- Plano de migração detalhado com testes de regressão
- Autorização para redistribuir ~88 funções e ~20 chamadas fs
- Validação de que não há regressões

**Riscos:**
- Alto potencial para quebras de comportamento
- Necessidade de re-testar toda a aplicação
- Possível bloqueio da Fase C se regressões forem encontradas
- Esforço significativo sem benefício imediato

#### Opção C: **Extrair apenas nexus-editor e nexus-infrastructure quando necessário**

**Justificativas:**
- Arquitetura de 3 crates já resolve o problema atual
- Extrair novos crates somente quando houver necessidade concreta:
  - Implementação de Ropey/Yrs → nexus-editor
  - Backend remoto ou E2EE → nexus-infrastructure
- Minimiza risco e esforço

**Critérios para extração:**
1. Implementação concreta de funcionalidade que justifique o novo crate
2. Autorização explícita
3. Plano de migração com testes de regressão
4. Benefício claro (ex: isolamento de dependência pesada)

---

## 5. Recomendação Final

**DECISÃO: MANTER A ARQUITETURA ATUAL DE 3 CRATES**

### Fundamentação

1. **Evidência objetiva:**
   - ETAPA 3 foi concluída com sucesso (56/56 testes, build OK, clippy OK)
   - ADRs 0001 e 0002 documentam as decisões arquiteturais
   - Nenhum arquivo relevante foi omitido ou alterado indevidamente

2. **Princípios de engenharia:**
   - "Se não está quebrado, não conserte" - YAGNI (You Aren't Gonna Need It)
   - Minimizar risco e esforço sem benefício claro
   - Arquitetura deve seguir função, não vice-versa

3. **Contexto do projeto:**
   - Fase B congelada, Fase C bloqueada (RESUMO_ARQUITETURAL.txt §9)
   - Nenhuma implementação concreta de nexus-editor ou nexus-infrastructure existe
   - O custo de migração supera o benefício imediato

4. **Especificação SPEC-REFAC-001:**
   - Critérios da ETAPA 3 foram cumpridos
   - A arquitetura de 3 crates atende aos requisitos da especificação
   - Não há obrigação de implementar 6 crates na ETAPA 3

### Próximos Passos

1. **Aprovar esta decisão:**
   - Registrar decisão em ADR ou documento oficial
   - Atualizar RESUMO_ARQUITETURAL.txt para refletir decisão (P-12)

2. **Consolidar estado atual:**
   - Arquitetura de 3 crates é o estado estável
   - Prosseguir para ETAPA 4 (refatoração de persistência) com base estável

3. **Futuras extrações:**
   - Extrair nexus-editor somente quando houver implementação concreta de edição avançada (ex: Ropey/Yrs)
   - Extrair nexus-infrastructure somente quando houver necessidade de integrações externas
   - Qualquer nova extração deve seguir processo de autorização explícita

4. **Documentação:**
   - Atualizar README.md e PRODUCT.md para refletir estado atual
   - Manter ADRs 0001 e 0002 como registros históricos
   - Adicionar nota em RESUMO_ARQUITETURAL.txt sobre decisão P-12

---

## 6. Referências

- **Documentos lidos:**
  - `/home/void/Projects/nexus/docs/superpowers/plans/2026-11-18-modularizacao.md`
  - `/home/void/Projects/nexus/docs/refactoring/ETAPA-3-relatorio-final.md`
  - `/home/void/Projects/nexus/docs/decisions/ADR-0001-modularizacao-workspace.md`
  - `/home/void/Projects/nexus/docs/decisions/ADR-0002-quebra-circular-settings-theme.md`
  - `/home/void/Projects/nexus/.spec/fundacao/RESUMO_ARQUITETURAL.txt` (P-12)
  - `/home/void/Projects/nexus/app/Cargo.toml` (workspace atual)

- **Autorização:**
  - ETAPA 3 aprovada em m01895 e m01896 (2026-11-18)
  - SPEC-REFAC-001 §10

- **Critérios de aceite:**
  - SPEC-REFAC-001 ETAPA 3 (100% cumpridos)

---

## 7. Conclusão

**A proposta de migração para 6 crates não deve ser implementada no momento.**

A arquitetura atual de 3 crates (nexus-core, nexus-storage, nexus-ui) está:
- ✅ Implementada
- ✅ Testada (56/56 testes passando)
- ✅ Validada (build, clippy, fmt, doc OK)
- ✅ Documentada (ADRs 0001 e 0002)
- ✅ Aprovada (ETAPA 3 concluída)

A migração para 6 crates:
- ❌ Não é necessária no momento
- ⚠️ Apresenta alto risco de regressão
- ❌ Não tem implementação concreta
- ❌ Não tem autorização
- ❌ Não tem plano de migração

**Recomendação:** Manter 3 crates como estado estável e prosseguir com a ETAPA 4 (refatoração de persistência) com base consolidada.

---

*Documento gerado em: 22 de novembro de 2026*  
*Baseado em análise de documentação oficial do projeto NEXUS*
