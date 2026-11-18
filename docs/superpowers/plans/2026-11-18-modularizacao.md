# Plano de Implementação: ETAPA 3 — MODULARIZAÇÃO

## 1. Visão Geral

Este plano detalha a decomposição do monólito `NexusApp` em módulos independentes (`nexus-core`, `nexus-storage`, `nexus-ui`) para isolar regras de negócio, persistência e interface, conforme definido na SPEC-REFAC-001 e autorizado na ETAPA 3.

## 2. Estrutura Proposta

```text
app/
├── Cargo.toml          # Workspace ou binário principal
├── src/                # Binário principal (NexusApp reduzido)
├── crates/             # Novos módulos
│   ├── nexus-core/     # Lógica pura, modelos, markdown (parser)
│   ├── nexus-storage/  # Persistência, vault, save_queue
│   └── nexus-ui/       # Componentes egui isolados
```

## 3. Subetapas de Implementação

### 3.0. Preparação e Mapeamento (Atual)
- [ ] Documentação do estado atual do monólito.
- [ ] Criação deste plano de execução.
- [ ] Checklist de verificações (git, build, testes).

### 3.1. Extração do `nexus-core`
- **Foco:** Extrair tipos compartilhados, lógica do Markdown (parser) e modelos básicos.
- **Arquivos:** `app/src/markdown.rs`, `app/src/clock.rs`, `app/src/theme.rs`.
- **Tarefa:** Criar crate `nexus-core`, mover módulos e ajustar `Cargo.toml`.

### 3.2. Isolamento do `nexus-storage`
- **Foco:** Extrair toda a lógica de persistência e gerenciamento do vault.
- **Arquivos:** `app/src/vault.rs`, `app/src/save_queue.rs`, `app/src/index.rs`.
- **Tarefa:** Criar crate `nexus-storage`, injetar dependência de `nexus-core` e ajustar `Cargo.toml`.

### 3.3. Extração da UI (`nexus-ui`)
- **Foco:** Mover os módulos da pasta `app/src/ui` para uma crate separada.
- **Arquivos:** Todo o diretório `app/src/ui/`.
- **Tarefa:** Criar crate `nexus-ui`, definir interfaces para o estado do app.

### 3.4. Redução do `NexusApp`
- **Foco:** Transformar `NexusApp` em uma estrutura leve que apenas delega para os crates isolados.
- **Tarefa:** Eliminar dependências circulares, simplificar a estrutura de módulos.

### 3.5. Validação Final
- **Foco:** Garantir que tudo continua funcionando.
- **Tarefa:** Validar com o conjunto de 8 comandos definido na especificação (build, test, nextest, fmt, clippy, machete, deny, doc).

## 4. Estratégia de Execução

1. **checkpoint Git:** Sempre antes de iniciar uma nova subetapa.
2. **Validação:** Rodar testes após cada extração bem-sucedida.
3. **Sem Quebras:** Manter a aplicação funcional em cada commit.
4. **Documentação:** Atualizar README, PRODUCT.md e ADRs conforme o progresso.

---

**Escolha de Execução:**

1. **Subagent-Driven (recomendado):** Eu despacho um subagente por subetapa, reviso entre tarefas, iteração rápida.

2. **Inline Execution:** Execução em linha nesta sessão, com checkpoints de revisão.

**Qual a sua preferência?**
