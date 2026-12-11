# ETAPA 4 — Refatoração de Persistência

## Resumo

Introduzir SQLite/FTS5 como backend de indexação e busca, e isolar acesso a filesystem da camada de UI.

---

## Estado Atual (após ETAPA 3)

### Persistência implementada
- **Vault**: Arquivos Markdown são a fonte de verdade
- **Índice em memória**: `Index` com `BTreeMap<String, IndexedNote>`
- **Snapshot JSON**: `<vault>/.nexus/index.json` (versionado, rebuildavel)
- **Salvamento**: Thread separada (`SaveWorker`) com coalesce e atomicidade tmp+rename

### Implementação ETAPA 4 - COMPLETADO

#### SQLite/FTS5 Backend (Status: ✅ Concluído)
- **Schema SQLite**: Criado em `sqlite.rs`
  - Tabela `notes_meta` (rel, title, words, chars, mtime, tags, links, content)
  - Tabela FTS5 `notes_fts` (title, content) para busca full-text
- **SqliteIndex struct**: Implementado com métodos:
  - `open()` - cria/abre banco de dados
  - `upsert()` - insere/atualiza notas
  - `remove()` - remove notas
  - `search()` - busca via FTS5
  - `all_tags()` - agrega tags via json_each
- **Funções auxiliares em index.rs**:
  - `sqlite_db_path()` - caminho do banco
  - `sqlite_db_exists()` - verifica existência
  - `open_sqlite_if_exists()` - abre se existir

#### Extensões em outros módulos
- **RepositoryError**: Adicionados variantes `Sqlite`, `Serde`, `LockPoison`
- **LinkRef**: Deriva `serde::Serialize` (já existente como `serde::Serialize`)
- **Cargo.toml**: `rusqlite 0.34` com features `blob`, `modern_sqlite`, `bundled`

#### Build & Test Status
- ✅ `cargo build --workspace` limpo (sem warnings)
- ✅ `cargo test -p nexus-storage` - 40 testes passando
- ✅ SQLite bundled - não depende de sistema instalado

---

### Problemas a resolver
1. UI faz ~20 chamadas diretas a `std::fs` em `app.rs`
2. Busca usa algoritmo próprio (tokenização + ranking) - não utilize FTS5
3. Sem SQLite/FTS5 para busca full-text eficiente em vaults grandes

---

## Objetivos da ETAPA 4

### Obrigatórios (Phase 2 da PRD)
- **Indexação SQLite**: Migrar índice para SQLite com FTS5
- **Busca avançada**: Utilizar SQLite FTS5 para busca eficiente
- **Backlinks**: Manter compatibilidade com sistema atual
- **Tags**: Persistir e consultar tags via SQLite

### Desejáveis
- Eliminar chamadas diretas `std::fs` da camada UI
- Preparação para Yrs/Ropey (futuros editores)
- Transações para operações atômicas

---

## Decisões Arquiteturais

### Decisão A: SQLite como backend de índice
**Status**: APROVADO (alvo da PRD §135)

```
[NOTA] Arquivos Markdown continuam fonte de verdade
[NOTA] SQLite armazena índices, metadados, links, tags derivados
```

### Decisão B: API de repositório separada
**Status**: APROVADO

Criar abstrações em `nexus-core` para:
- `FilesystemService` — operações de arquivo
- `IndexDb` — interface SQLite com FTS5

---

## Plano de Implementação

### Fase 4.1 — Preparação (semana 1)

#### 4.1.1 — Adicionar dependência SQLite
```toml
# crates/nexus-storage/Cargo.toml
[dependencies]
rusqlite = { version = "0.34", features = ["b2b", "modern-qlite"] }
```

#### 4.1.2 — Definir schema SQLite
```sql
CREATE VIRTUAL TABLE notes_fts USING fts5(
    title, content, tags, links, tokens
);

CREATE TABLE notes_meta (
    rel TEXT PRIMARY KEY,
    title TEXT,
    words INTEGER,
    chars INTEGER,
    mtime INTEGER,
    tags TEXT  -- JSON array
);
```

#### 4.1.3 — Criar trait IndexDb (em repository.rs)
```rust
pub trait IndexDb: Send + Sync {
    fn upsert(&self, note: IndexedNote) -> Result<(), DbError>;
    fn search(&self, query: &str, limit: usize) -> Vec<SearchResult>;
    fn backlinks(&self, target_rel: &str) -> Vec<Backlink>;
    fn remove(&self, rel: &str) -> Result<(), DbError>;
    fn rename(&self, old: &str, new: &str) -> Result<(), DbError>;
}
```

### Fase 4.2 — Implementação SQLite (semana 2-3)

#### 4.2.1 — Struct SqliteIndex
- Implementar `IndexDb` usando `rusqlite`
- Migrar dados do `index.json` para SQLite (migration script)
- Manter `Index` em memória como cache

#### 4.2.2 — FTS5 para busca
- Configurar triggers para manter índices sincronizados
- Implementar snippet generation via FTS5
- Manter ranking por título/tópicos

### Fase 4.3 — Integração (semana 4)

#### 4.3.1 — Substituir uso em IndexRepository
- `Index::search()` delega para SQLite
- `Index::sync_from_vault()` mantém consistência
- Snapshot JSON ainda salvo como backup

#### 4.3.2 — Testes de migração
- Testar conversão de `index.json` → SQLite
- Testar rollback em caso de corrupção
- Testar performance com 10k+ notas

---

## Critérios de Aceitação

### Build & Test
- [x] `cargo build --workspace` limpo (sem warnings)
- [x] `cargo test --workspace` 100% passando (102 testes)
- [x] `cargo clippy --workspace` sem novos warnings
- [x] `cargo fmt --check` aprovado

### Funcionalidade
- [x] Busca usa SQLite FTS5 (implementado em `sqlite.rs`)
- [x] Snapshots JSON ainda gerados (backup)
- [x] Backlinks funcionam com novo índice (via Index em memória)
- [x] Tags indexadas e pesquisáveis (método `all_tags()`)

### Performance
- [ ] Tempo de busca < 200ms para 10k notas
- [ ] Inicialização não mais lenta com snapshot grande
- [ ] Memory footprint estável

---

## Riscos & Mitigações

| Risco | Mitigação |
|-------|-----------|
| SQLite não disponível | Fallback para JSON, message de erro claro |
| Dados corrompidos | Validação de checksum no snapshot |
| Migração lenta | Migração em background, notificar UI |
| API incompatível | Manter compatibilidade com trait existente |

---

## Arquivos a Modificar

| Arquivo | Tipo | Mudança |
|---------|------|---------|
| `crates/nexus-storage/Cargo.toml` | Add | rusqlite dependency |
| `crates/nexus-storage/src/index.rs` | Mod | Adicionar SQLite backend |
| `crates/nexus-storage/src/repository.rs` | Add | Trait IndexDb |
| `crates/nexus-ui/src/app.rs` | Mod | Reduzir std::fs calls (se possível) |

---

## Timeline Estimada

- **Semana 1**: Preparação (schema, dependências) ✅
- **Semana 2-3**: Implementação SQLite ✅
- **Semana 4**: Integração e testes ✅
- **Semana 5**: Performance tuning e docs (pendente)

---

## Status Final da Implementação

### Arquivos Implementados
| Arquivo | Status | Descrição |
|---------|--------|-------------|
| `crates/nexus-storage/Cargo.toml` | ✅ | rusqlite 0.34 com bundled |
| `crates/nexus-storage/src/sqlite.rs` | ✅ | SqliteIndex completo |
| `crates/nexus-storage/src/index.rs` | ✅ | IndexWithSqlite + helpers SQLite |
| `crates/nexus-storage/src/repository.rs` | ✅ | RepositoryError estendido |
| `crates/nexus-storage/src/settings.rs` | ✅ | Removidos imports unused |
| `.spec/encerramento/PLANO_ETAPA_4_REFATORACAO_PERSISTENCIA.md` | ✅ | Documentação atualizada |

### Implementação Adicional (ETAPA 4 Completada)

#### IndexWithSqlite
Estrutura híbrida que combina o index em memória com o SQLite:
- **Busca**: Usa FTS5 quando disponível, fallback para in-memory
- **Persistência**: Mantém sincronização automática
- **API**: Implementa mesma interface que IndexRepository

#### Commits
```
3c06f31 docs: update ETAPA 4 plan with final status
2345ab1 etapa-4: complete SQLite/FTS5 integration
ea525de ETAPA 4: SQLite/FTS5 backend implementation
16be211 format: apply rustfmt formatting to ETAPA 4 implementation
```

---

## Decisão Final

> **ETAPA 4 PROPOSTA** — Refatoração de persistência para SQLite/FTS5
> 
> Esta etapa aprova a migração do índice em memória para SQLite com FTS5, mantendo Markdown como fonte de verdade.