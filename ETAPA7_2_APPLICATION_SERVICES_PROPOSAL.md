# ETAPA 7.2 — Application Services & Use Cases Proposal

## Decisão Arquitetural Aprovada ✅

| Critério | Decisão |
|----------|---------|
| Estrutura | Opção A — Módulo `nexus-ui/src/application/` |
| Use Cases Prioritários | SaveNote → SyncVault → OpenNote → CreateNote → ... |
| Injeção de Dependências | Generics com trait bounds, não `Arc<dyn Trait>` |
| Restrições | 9 restrições obrigatórias mantidas |

---

## 7.2.1 — Diagrama de Dependências

```mermaid
graph TD
    subgraph "nexus-ui (UI Layer)"
        A[ui/*] --> B[application]
        A --> C[theme, icons]
        
        subgraph "application/"
            B --> D[services]
            B --> E[use_cases]
            
            subgraph "services/"
                D --> F[NoteService]
                D --> G[VaultService]
                D --> H[SearchService]
            end
            
            subgraph "use_cases/"
                E --> I[CreateNote]
                E --> J[OpenNote]
                E --> K[SaveNote]
                E --> L[RenameNote]
                E --> M[MoveNote]
                E --> N[DeleteNote]
                E --> O[SearchNotes]
                E --> P[GetBacklinks]
                E --> Q[SyncVault]
                E --> R[ManageVault]
            end
        end
    end
    
    subgraph "nexus-storage (Domain Layer)"
        S[nexus-storage]
        S --> T[VaultRepository]
        S --> U[IndexRepository]
        S --> V[SaveQueueRepository]
        S --> W[SettingsRepository]
    end
    
    subgraph "nexus-core (Core Layer)"
        X[nexus-core]
    end
    
    F --> T
    F --> U
    F --> V
    F --> W
    G --> T
    H --> U
    
    I --> F
    J --> F
    K --> F
    L --> F
    M --> F
    N --> F
    O --> H
    P --> H
    Q --> G
    R --> G
    
    B --> X
    B --> S
```

---

## 7.2.2 — Responsabilidades dos Services

### NoteService

**Responsabilidade**: Operações de domínio sobre notas

**Métodos**:
```rust
pub struct NoteService<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    vault: V,
    save_queue: Q,
    index: I,
}

impl<V, Q, I> NoteService<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    /// Cria um novo arquivo de nota com nome único
    pub fn create_note(&mut self, name: &str, content: &str) -> Result<NoteCreated, ServiceError>;
    
    /// Abre uma nota existente, carregando conteúdo e metadados
    pub fn open_note(&mut self, rel: &str) -> Result<NoteOpened, ServiceError>;
    
    /// Salva uma nota (coalesce múltiplos saves pendentes)
    pub fn save_note(&mut self, job: SaveJob) -> Result<SaveOutcome, ServiceError>;
    
    /// Renomeia ou arquiva uma nota
    pub fn rename_note(&mut self, old_rel: &str, new_rel: &str) -> Result<NoteRenamed, ServiceError>;
    
    /// Move uma nota para outro diretório
    pub fn move_note(&mut self, rel: &str, new_parent: &Path) -> Result<NoteMoved, ServiceError>;
    
    /// Move uma nota para a lixeira
    pub fn delete_note(&mut self, rel: &str) -> Result<NoteDeleted, ServiceError>;
    
    /// Atualiza a marcação de favorito
    pub fn toggle_favorite(&mut self, rel: &str) -> Result<NoteFavorited, ServiceError>;
}
```

### VaultService

**Responsabilidade**: Gestão do vault (abrir, fechar, sincronizar, migrar)

**Métodos**:
```rust
pub struct VaultService<V>
where
    V: VaultRepository,
{
    vault: Option<V>,
}

impl<V> VaultService<V>
where
    V: VaultRepository,
{
    /// Abre um vault existente, iniciando sincronização
    pub fn open_vault(&mut self, path: PathBuf) -> Result<VaultOpened, ServiceError>;
    
    /// Cria um novo vault com estrutura inicial
    pub fn create_vault(&mut self, parent: &Path, name: &str) -> Result<VaultCreated, ServiceError>;
    
    /// Fecha o vault atual, limpando recursos
    pub fn close_vault(&mut self) -> Result<VaultClosed, ServiceError>;
    
    /// Sincroniza o vault com o disco (detecta mudanças externas)
    pub fn sync_vault(&mut self) -> Result<VaultSynced, ServiceError>;
    
    /// Verifica se a sync está stale (precisa de rescan)
    pub fn check_stale(&self) -> bool;
}
```

### SearchService

**Responsabilidade**: Busca e backlinks

**Métodos**:
```rust
pub struct SearchService<I>
where
    I: IndexRepository,
{
    index: I,
}

impl<I> SearchService<I>
where
    I: IndexRepository,
{
    /// Executa busca por termos, retornando resultados paginados
    pub fn search_notes(&mut self, query: &str, limit: usize) -> Result<Vec<SearchResult>, ServiceError>;
    
    /// Obtém backlinks para uma nota específica
    pub fn get_backlinks(&mut self, rel: &str) -> Result<Vec<Backlink>, ServiceError>;
}
```

---

## 7.2.3 — Use Cases Detalhados

### SaveNote — Fluxo Crítico

```mermaid
sequenceDiagram
    participant UI as UI Layer
    participant U as SaveNote
    participant S as NoteService
    participant Q as SaveQueue
    participant I as Index
    
    UI->>U: execute(save_job)
    U->>S: save_note(save_job)
    S->>Q: submit(job)
    Note right of Q: Async em thread separada
    Q-->>S: return job_id
    
    S->>I: upsert_entry(new_entry)
    I-->>S: ok
    
    S->>S: mark_dirty()
    S-->>U: SaveOutcome { success, entry, job_id }
    U-->>UI: Result<SaveOutcome, ServiceError>
```

**Responsabilidades preservadas**:
- ✅ Coalescing de múltiplos saves
- ✅ Autosave via SaveWorker
- ✅ Atualização dual do index (in-memory + SQLite)
- ✅ Recuperação de arquivos em caso de erro
- ✅ Timeline de persistência

**Assinatura Proposta**:
```rust
pub use nexus_storage::save_queue::{SaveJob, SaveOutcome};

pub struct SaveNoteParams {
    pub rel: String,
    pub content: String,
    pub title: Option<String>,
    pub lines_changed: Option<(usize, usize)>,
    /// Para autosave: identifica se é salvamento automático
    pub is_autosave: bool,
}

impl<V, Q, I> UseCase<SaveNoteParams, SaveOutcome>
for SaveNote<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    fn execute(&mut self, params: SaveNoteParams) -> Result<SaveOutcome, ServiceError> {
        let job = SaveJob::new(params);
        self.service.save_note(job)
    }
}
```

### SyncVault — Fluxo Crítico

```mermaid
sequenceDiagram
    participant UI as UI Layer
    participant U as SyncVault
    participant VS as VaultService
    participant IS as IndexService
    
    UI->>U: execute(sync_params)
    U->>VS: sync_vault()
    VS->>IS: start_background_index()
    
    loop Indexação em background
        IS->>IS: scan_disks()
        IS->>IS: detect_changes()
        IS->>IS: update_index()
        IS-->>UI: IndexMsg{Progress}
    end
    
    IS-->>U: SyncComplete{ changes, stats }
    U-->>UI: Result<SyncOutcome, ServiceError>
```

**Responsabilidades preservadas**:
- ✅ Construção do índice em background
- ✅ Comunicação via `IndexMsg` (progress, done)
- ✅ Detecção de mudanças externas
- ✅ Migração automática JSON → SQLite

**Assinatura Proposta**:
```rust
pub struct SyncVaultParams {
    /// Forçar rescaneamento completo
    pub force_full: bool,
    /// Diretório específico a sincronizar (None = todo vault)
    pub target_dir: Option<PathBuf>,
}

pub struct SyncOutcome {
    pub files_scanned: usize,
    pub index_entries: usize,
    pub changes_detected: usize,
    pub migrated_to_sqlite: bool,
}

impl<V> UseCase<SyncVaultParams, SyncOutcome> for SyncVault<V>
where
    V: VaultRepository,
{
    fn execute(&mut self, params: SyncVaultParams) -> Result<SyncOutcome, ServiceError> {
        self.service.sync_vault(params)
    }
}
```

---

## 7.2.4 — Estratégia de Injeção de Dependências

### Padrão Adotado

```rust
// application/services/note_service.rs
pub struct NoteService<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    vault: V,
    save_queue: Q,
    index: I,
}

impl<V, Q, I> NoteService<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    /// Factory method para composição
    pub fn new(vault: V, save_queue: Q, index: I) -> Self {
        Self {
            vault,
            save_queue,
            index,
        }
    }
}
```

### Uso na Camada de UI

```rust
// app.rs - composição inicial
use nexus_storage::vault::Vault;
use nexus_storage::save_queue::SaveWorker;
use nexus_storage::index::Index;

let vault = Vault::open(&vault_path)?;
let save_worker = SaveWorker::new();
let index = Index::default();

let note_service = NoteService::new(vault, save_worker, index);

// Para testing, injetar mocks:
#[cfg(test)]
let note_service = NoteService::new(
    MockVault::new(),
    MockSaveWorker::new(),
    MockIndex::new(),
);
```

### Por que Generics?

1. **Performance**: Sem overhead de heap allocation de `dyn Trait`
2. **Type Safety**: Compilador verifica todas as assoçiações
3. **Clarity**: Interface explícita de dependências
4. **Testability**: Mocks fáceis de injetar

---

## 7.2.5 — Estratégia de Testes

### Test Unitários

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::use_cases::SaveNote;
    use crate::test_mocks::*;
    
    #[test]
    fn save_note_writes_to_disk_and_updates_index() {
        // Arrange
        let vault = MockVault::new().with_file("test.md", "content");
        let save_queue = MockSaveWorker::new();
        let index = MockIndex::new()
            .expect_upsert()
            .returning(|_| Ok(()));
        
        let mut service = NoteService::new(vault, save_queue, index);
        let params = SaveNoteParams {
            rel: "test.md".into(),
            content: "new content".into(),
            title: None,
            lines_changed: None,
            is_autosave: false,
        };
        
        // Act
        let result = service.save_note(params);
        
        // Assert
        assert!(result.is_ok());
    }
}
```

### Test de Integração

```rust
#[cfg(test)]
mod integration {
    use crate::application::use_cases::*;
    use crate::test_utils::temp_vault;
    
    #[test]
    fn save_note_integration_writes_to_real_files() {
        let vault_dir = temp_vault();
        
        // Usar tipos reais da nexus-storage
        let vault = Vault::open(vault_dir).unwrap();
        let save_worker = SaveWorker::spawn();
        let index = Index::default();
        
        let mut service = NoteService::new(vault, save_worker, index);
        
        // ...
    }
}
```

### Contadores de Testes (Objetivo)

| Use Case | Testes Unitários | Testes Integração | Total |
|----------|------------------|-------------------|-------|
| SaveNote | 4 | 2 | 6 |
| SyncVault | 3 | 2 | 5 |
| OpenNote | 2 | 1 | 3 |
| CreateNote | 2 | 1 | 3 |
| **Subtotal** | **11** | **6** | **17** |

---

## 7.2.6 — Plano de Migração Gradual de app.rs

### Fase 1: Estrutura Inicial (não quebra nada)

```rust
// nexus-ui/src/application/mod.rs
pub mod services;
pub mod use_cases;

// Re-exports para conveniência
pub use services::*;
pub use use_cases::*;
```

### Fase 2: Extração de SaveNote

1. Criar `SaveNote` como UseCase
2. Copiar lógica de `save_tab()` → `SaveNote::execute()`
3. Manter chamador original no `app.rs` com novo service
4. Testar paralelamente

### Fase 3: Extração de SyncVault

1. Criar `SyncVault` como UseCase
2. Extrair `start_index()` → `SyncVault::execute()`
3. Atualizar chamadores de `rescan_if_stale()`

### Fase 4: Refatoração Progressiva

```rust
// app.rs - após extração
impl NexusApp {
    pub fn save_active(&mut self) {
        // Antes: toda a lógica inline
        // Depois: delegar para use case
        let params = SaveNoteParams::from_tab(&self.tabs[self.active.unwrap()]);
        self.services.save_note.execute(params)?;
    }
}
```

---

## 7.2.7 — Contratos Rust Completos

### src/application/services/mod.rs

```rust
use nexus_storage::vault::VaultRepository;
use nexus_storage::index::IndexRepository;
use nexus_storage::save_queue::{SaveQueueRepository, SaveJob, SaveOutcome};
use nexus_storage::settings::SettingsRepository;

mod note_service;
mod vault_service;
mod search_service;

pub use note_service::NoteService;
pub use vault_service::VaultService;
pub use search_service::SearchService;
```

### src/application/use_cases/mod.rs

```rust
use nexus_storage::save_queue::SaveOutcome;

pub mod create_note;
pub mod open_note;
pub mod save_note;
pub mod rename_note;
pub mod move_note;
pub mod delete_note;
pub mod search_notes;
pub mod get_backlinks;
pub mod sync_vault;
pub mod manage_vault;

// Trait comum para todos os use cases
pub trait UseCase<Params, Outcome> {
    fn execute(&mut self, params: Params) -> Result<Outcome, crate::ApplicationError>;
}
```

### src/application/use_cases/save_note.rs

```rust
use crate::application::services::NoteService;
use crate::application::UseCase;
use nexus_storage::{
    save_queue::{SaveJob, SaveOutcome},
    VaultRepository, IndexRepository, SaveQueueRepository,
};

pub struct SaveNote<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    service: NoteService<V, Q, I>,
}

impl<V, Q, I> SaveNote<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    pub fn new(service: NoteService<V, Q, I>) -> Self {
        Self { service }
    }
}

impl<V, Q, I> UseCase<SaveJob, SaveOutcome> for SaveNote<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    fn execute(&mut self, params: SaveJob) -> Result<SaveOutcome, crate::ApplicationError> {
        self.service.save_note(params).map_err(crate::ApplicationError::from)
    }
}
```

---

## 7.2.8 — Resumo e Próximos Passos

### ✅ Aprovado
- Estrutura em módulo dentro de `nexus-ui`
- Generics para injeção de dependências
- SaveNote e SyncVault como casos prioritários

### Próximos Passos (sem mudar código congelado)
1. **FASE 7.3**: Definir contratos detalhados
2. **FASE 7.4**: Criar módulos boilerplate
3. **FASE 7.5**: Implementar `SaveNote` com testes
4. **FASE 7.6**: Implementar `SyncVault` com testes
5. **FASE 7.7**: Validar integração

### Arquivos a Criar
```
nexus-ui/src/application/
├── mod.rs
├── services/
│   ├── mod.rs
│   ├── note_service.rs
│   ├── vault_service.rs
│   └── search_service.rs
└── use_cases/
    ├── mod.rs
    ├── use_case_trait.rs
    ├── save_note.rs
    ├── sync_vault.rs
    └── ... (os 8 restantes)
```

---

*Proposta aprovada para implementação gradual — Preserva a arquitetura freeze de ETAPA 6*