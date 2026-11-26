# ETAPA 7.1 — Mapeamento de Responsabilidades de app.rs

## Visão Geral

`app.rs` (3.263 linhas) é o núcleo da camada de interface do usuário, mas **mistura três responsabilidades distintas**:

1. **Estado da Aplicação (Data)**
2. **Orquestração de Casos de Uso (Application Logic)**
3. **Renderização e Eventos egui (Interface)**

---

## 7.1.1 — Estrutura de Estado (NexusApp)

### Campos por Domínio

| Domínio | Campos |
|---------|--------|
| **Configurações** | `settings: Settings` (tema, vault, workspace, acentos) |
| **UI State** | `palette`, `screen`, `sidebar`, `left_open`, `right_open`, `left_width`, `right_width` |
| **Vault State** | `vault: Option<Vault>`, `expanded`, `selected_dir`, `favorites`, `recent_notes` |
| **Index State** | `index: Option<Index>`, `index_rx`, `index_progress`, `index_dirty_at` |
| **Save State** | `save_state: SaveState`, `saver: Option<SaveWorker>` |
| **Search State** | `search_query`, `search_results`, `search_last`, `search_focus`, `search_due` |
| **Browser State** | `browser: Option<BrowserState>` |
| **Dialog/Toast** | `dialog: Option<Dialog>`, `toast: Option<Toast>` |
| **Recovery** | `connections`, `connections_due`, `history`, `history_pos`, `tasks`, `tasks_stamp` |
| **Cache** | `textures`, `reader_cache`, `reader_font_size` |
| **Timing** | `settings_save_at`, `last_scan`, `last_focus`, `last_external_check`, `now_label` |

---

## 7.1.2 — Casos de Uso Atuais (Orquestração em app.rs)

### Use Cases Identificados

| Use Case | Método | Linhas | Responsabilidades |
|----------|--------|--------|---------------------|
| **CreateNote** | `create_note()` | 1075-1100 | 1. Gerar nome único<br>2. Salvar arquivo<br>3. Indexar<br>4. Abrir aba |
| **OpenNote** | `open_note()` | 729-781 | 1. Carregar conteúdo do arquivo<br>2. Parse markdown<br>3. Criar tab<br>4. Configurar editor |
| **SaveNote** | `save_tab()` → `apply_save_outcome()` | 935-1042 | 1. Coalescer múltiplos saves<br>2. Write Worker<br>3. Atualizar index<br>4. Gerenciar dirty state |
| **RenameNote** | `rename_item()` | 1121-1173 | 1. Renomear arquivo<br>2. Atualizar index<br>3. Recarregar tab<br>4. Atualizar favorites/recent |
| **MoveNote** | `move_item()` | 1244-1327 | 1. Mover arquivo<br>2. Atualizar index<br>3. Recarregar tabs afetados<br>4. Atualizar favorites/recent |
| **DeleteNote** | `trash_item()` | 1196-1243 | 1. Mover para lixeira<br>2. Remover do index<br>3. Fechar abas<br>4. Atualizar estados |
| **SearchNotes** | `note_search_query()` → `run_search_now()` | 1486-1504 | 1. Executar search<br>2. Paginar resultados<br>3. Atualizar UI |
| **GetBacklinks** | `refresh_connections()` | 1576-1632 | 1. Buscar backlinks<br>2. Resolver links<br>3. Atualizar estados de favoritos |
| **SyncVault** | `start_index()`, `rescan_if_stale()` | 668-691, 1790-1808 | 1. Sincronizar vault com disco<br>2. Reconstituir index<br>3. Migrar para SQLite |
| **ManageVault** | `open_vault()`, `create_vault()`, `close_tab()` | 509-627, 842-914 | 1. Abrir/fechar vault<br>2. Criar vault<br>3. Gerenciar workspace<br>4. Recuperação de arquivos |

### Fluxos Condicionais Complexos

```mermaid
graph TD
    A[save_tab] --> B{Verifica dirty?}
    B -->|Sim| C[Coalesce saves]
    B -->|Não| D[Noop]
    C --> E[Submit ao SaveWorker]
    C --> F[Atualizar index imediato?]
    E --> G[Aguardar outcome]
    F --> G
    G --> H{Aplicar outcome}
    H -->| sucesso| I[Remover recovery]
    H -->| erro| J[Manter recovery, mostrar erro]
```

---

## 7.1.3 — Dependências Concretas (Acoplamento)

### Tipos Concretos Usados Diretamente

```rust
// Line 7-8: Imports diretos de tipos concretos
use nexus_storage::vault::{Vault};
use nexus_storage::index::{Index, IndexMsg, SearchHit, Backlink};
use nexus_storage::save_queue::{SaveWorker, SaveJob, SaveOutcome};
use nexus_storage::settings::{Settings, ThemeMode, WorkspaceState};
```

### Gap de Inversão de Dependência

| Interface de Domínio | Implementação Atual | Usada por app.rs? |
|----------------------|---------------------|-------------------|
| `VaultRepository` | `Vault` | ❌ Não |
| `IndexRepository` | `Index` | ❌ Não |
| `SaveQueueRepository` | `SaveWorker` | ❌ Não |
| `SettingsRepository` | `Settings` | ❌ Não |

**Consequência:** app.rs não testa isoladamente; testes exigem todos os subsistemas.

---

## 7.1.4 — Eventos de UI vs Orquestração

### Eventos UI (ui/*.rs) → Commands

| Arquivo | Eventos | Commands Gerados |
|---------|---------|------------------|
| sidebar.rs | Clique em arquivo, nova nota, pasta | `NewNote`, `DailyNote`, `ToggleTheme`, etc. |
| editor.rs | Editar texto, shortcuts | `Save`, `ToggleTask`, `DailyNote` |
| dialogs.rs | Formulários (novo, renomear, mover) | `create_note`, `rename_item`, `move_item` |
| browser.rs | Navegação web | `open_external`, `load_external` |

### Padrão Atual: Event Handler → Direto ao Estado

```rust
// Exemplo do sidebar.rs
pub fn on_click_note(...) {
    app.open_note(&rel);      // Orquestração direta no app.rs
}
```

**Problema:** A lógica de "abrir nota" é misturada com a renderização.

---

## 7.1.5 — Fluxos Críticos para Extração

### Fluxo de Salvamento (save_tab)

```
UI click (Ctrl+S) 
  → run_command(Command::Save)
  → save_active(announce=true)
    → mark_changed(idx)
    → flush_dirty()
      → salva via SaveWorker (async)
      → atualiza Index inline
      → persiste JSON
      → notifica UI via callback
```

**Complexidade:**
- Coalescing (múltiplos saves em segundo plano)
- Timeline de persistência
- Recuperação de erros
- Atualização de index dual (in-memory + SQLite)

### Fluxo de Busca (SearchNotes)

```
UI digita na barra de busca
  → note_search_query()
    → run_search_now() - síncrono
      → index.search() - SQLite ou in-memory
```

**Complexidade:**
- Debounce (search_due)
- Limit de resultados
- Formatação de snippets (não implementado ainda)

---

## 7.1.6 — Recomendações para ETAPA 7

### Opção A: Módulo Application Services (dentro de nexus-ui)

**Vantagens:**
- Não quebra a arquitetura congelada
- Simples de implementar inicialmente
- Pode evoluir gradualmente

**Desafios:**
- Ainda há acoplamento com tipos concretos
- Necessidade de refatorar imports

### Opção B: Novo crate nexus-application

**Vantagens:**
- Isolamento completo
- Interface clara via traits
- Testes independentes

**Desafios:**
- Quebra da congelagem arquitetural
- Precisa de aprovação formal

---

## 7.1.7 — Próximos Passos Propostos

1. **FASE 7.1**: ✅ Este mapeamento
2. **FASE 7.2**: Definir contratos de Application Service
3. **FASE 7.3**: Implementar service layer opcional
4. **FASE 7.4**: Refatorar eventos UI → commands → services
5. **FASE 7.5**: Adicionar testes de unidade para casos de uso

---

## Anexos

### 7.1.8 — Tabela Completa de Métodos em app.rs

| Tipo | Método | Uso Principal |
|------|--------|---------------|
| **Vault Management** | `open_vault()` | Abrir vault existente |
| | `create_vault()` | Criar novo vault |
| | `same_path()` | Comparação de caminhos |
| **Note Operations** | `open_note()` | Abrir nota em aba |
| | `open_note_at()` | Abrir em linha específica |
| | `close_tab()` | Fechar aba |
| | `create_note()` | Novo arquivo |
| | `create_folder()` | Nova pasta |
| | `duplicate_item()` | Duplicar |
| | `rename_item()` | Renomear/arquivar |
| | `move_item()` | Mover entre diretórios |
| | `trash_item()` | Mover para lixeira |
| | `open_daily()` | Nota diária |
| | `toggle_favorite()` | Marcar favorito |
| **Save Operations** | `save_tab()` | Salvar aba específica |
| | `save_active()` | Salvar aba ativa |
| | `mark_changed()` | Marcar como modificado |
| | `flush_dirty()` | Salvar todos pendentes |
| | `poll_saves()` | Processar outcomes |
| | `apply_save_outcome()` | Tratar resultado |
| | `cancel_pending_saves()` | Cancelar salva |
| **Recovery** | `check_recovery()` | Verificar recuperação |
| | `discard_recovery()` | Limpar recovery |
| | `restore_recovery()` | Restaurar recovery |
| | `write_recovery()` | Escrever recovery |
| **Index Operations** | `start_index()` | Iniciar indexação |
| | `poll_index()` | Processar index |
| | `refresh_connections()` | Atualizar backlinks |
| | `renames_indexed_note()` | Renomear no index |
| **Search** | `note_search_query()` | Input busca |
| | `run_search_now()` | Executar busca |
| **UI State** | `sync_theme()` | Sincronizar tema |
| | `refresh_browser()` | Atualizar browser |
| | `refresh_tasks()` | Atualizar tarefas |
| | `rescan_if_stale()` | Verificar integridade |
| | `check_external_changes()` | Detectar mudanças externas |

---

*Gerado para ETAPA 7 — Application Services & Use Cases*