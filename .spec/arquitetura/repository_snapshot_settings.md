# Análise: Repository Snapshot & Settings — nexus-storage

**Arquivo analisado:** `app/crates/nexus-storage/src/repository.rs`
**Data:** 2026-11-22

---

## 1. Status Git de `repository.rs`

| Campo | Valor |
|-------|-------|
| **Path** | `/home/void/Projects/nexus/app/crates/nexus-storage/src/repository.rs` |
| **Tracked?** | Sim |
| **Modified?** | Não — árvore limpa (no changes staged/unstaged) |
| **Linhas** | 206 linhas |
| **Commits** | Adicionado em `464217f` ("Chore: atualizar arquivos e adicionar novos documentos de auditoria") |

### Histórico (último commit relevante)
```
464217f Chore: atualizar arquivos e adicionar novos documentos de auditoria
    app/crates/nexus-storage/src/repository.rs | 206 +++++++++++++++++++++++++++++
    1 file changed, 206 insertions(+)
```

O arquivo foi adicionado do zero neste commit (todas as linhas são adições). Nenhuma modificação desde então.

---

## 2. Fluxos de Load/Save — Index Snapshot

### Estrutura de persistência (`index.rs`)

```rust
pub const INDEX_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexSnapshot {
    pub version: u32,
    pub entries: Vec<PersistedEntry>,
    pub total_bytes: usize,
    pub build_ms: u128,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedEntry {
    pub rel: String,
    pub title: String,
    pub content: String,
    pub lower: String,
    pub tags: Vec<String>,
    pub words: usize,
    pub chars: usize,
}
```

### Fluxo `save_index`

```
Index ──► IndexSnapshot::from_index() ──► serde_json::to_vec_pretty() ──► fs::write(path)
```

- **Caminho:** `<vault>/.nexus/index.json` (via `index_path(root)`)
- **Failures are non-fatal** — se a escrita falhar, o próximo launch reconstrói o índice do zero
- O snapshot preserva `version`, `entries`, `total_bytes`, `build_ms`; descarta campos voláteis (`inverted`, `inverted_stale`, `indexed_at`, `index_dirty_at`, `mtime`)

### Fluxo `load_index`

```
fs::read(path) ──► serde_json::from_slice() ──► Check version ──► Some(IndexSnapshot) / None
```

- Arquivo ausente → `None`
- JSON inválido → `None`
- Version mismatch → `None` (descarta silenciosamente)
- Sucesso → retorna `IndexSnapshot`

### Fluxo `into_index`

```
IndexSnapshot ──► for each entry: IndexedNote { links: [], headings: [], mtime: None } ──► Index::default() + entries
```

- Reconstrói um `Index` puro a partir do snapshot
- Campos não persistidos são inicializados com valores "clean": `links: Vec::new()`, `headings: Vec::new()`, `mtime: None`
- A versão 1 foi projetada sabendo que `links` e `headings` precisam ser reavaliados (são derivados do conteúdo real)

### Wrapper via `IndexRepository`

Em `repository.rs`:
- `IndexFactory::load_index(root)` → chama `crate::index::load_index(root)` e converte via `.into_index()` dentro de `Box<dyn IndexRepository>`
- `IndexFactory::load_from_snapshot(snap)` → converte diretamente via `.into_index()`
- `IndexRepository::snapshot(&self)` → `Ok(IndexSnapshot::from_index(self))`
- `IndexRepository::save_index(&self, path)` → delega para `crate::index::save_index()`

---

## 3. Fluxos de Load/Save — Settings

### Estrutura (`settings.rs`)

```rust
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub accent: usize,
    pub font_size: f32,
    pub reading_size: f32,
    pub autosave_ms: u64,
    pub last_vault: Option<String>,
    pub recent_vaults: Vec<String>,
    pub vaults: BTreeMap<String, WorkspaceState>,
    pub onboarding_seen: bool,
}
```

**Não há constante de versão** — o formato é tratado como imutável na direção compatível (campos novos recebem valor padrão via `#[serde(default)]`).

### Fluxo `load`

```
fs::read_to_string(settings_path())
  ├─ Ok(text) → serde_json::from_str().unwrap_or_default()
  └─ Err(_)   → Self::default()

Pós-processamento: clamp accent ao range válido (accent_count)
```

- Path: `<data_dir>/settings.json` (resolvido via `dirs::data_dir()` → `~/.local/share/nexus/settings.json` ou similar)
- Arquivo corrompido ou ausente → usa `Default` (sem panic)

### Fluxo `save`

```
serde_json::to_string_pretty(self)
  ──► fs::write(tmp_file)
  ──► fs::rename(tmp_file, final_path)
```

- Uso de **atomic rename** (tmp + rename) para evitar corrupção por crash durante escrita
- Parent dir criado sob demanda com `fs::create_dir_all`

### Trait impl `SettingsRepository`

Em `repository.rs`, o trait `SettingsRepository` expõe getters/setters sobre `Settings` sem expor a estrutura interna, permitindo test doubles ou futuras substituições.

---

## 4. Compatibilidade com Snapshots Antigos e Configurações

### IndexSnapshot (compatibilidade explícita)

| Cenário | Comportamento |
|---------|--------------|
| Arquivo inexistente | `load_index` retorna `None` → índice vazio |
| JSON corrupto | Retorna `None` → índice vazio |
| `version != 1` | Retorna `None` → índice vazio |
| Versão futura (`>1`) | Retorna `None` → índice vazio (hard reject) |
| Campos adicionais no JSON | Descartados silenciosamente pelo deserialize |
| Campos faltantes no JSON | Falha no deserialize (JSON inválido) → `None` |

**Risco:** Upgrade de major version exige bump de `INDEX_VERSION` e migração manual ou rebuild do índice. Atuais testes cobrem: roundtrip, corrupt discard, version mismatch discard.

### Settings (compatibilidade implícita)

| Cenário | Comportamento |
|---------|--------------|
| Arquivo inexistente | Usa `Default` |
| JSON corrupto | Usa `Default` (`unwrap_or_default`) |
| Campos novos futuros | Ignorados pelo deserialize (seriais usam nomes de campo) |
| Campos faltantes | Preenchidos com `#[serde(default)]` |
| Campos extras presentes | Descartados silenciosamente |

**Vantagem:** `#[serde(default)]` em `Settings` garante compatibilidade retroativa com arquivos antigos que não têm campos recentemente adicionados. **Desvantagem:** não há migration path — campos removidos não geram aviso, campos renomeados produzem comportamento indefinido.

### Pontos de atenção

1. **No-version settings:** Diferente do index, `Settings` não tem campo `version`. Se a estrutura mudar drasticamente, não há detecção de incompatibilidade — apenas defaults.
2. **Atomicity:** `save_index` usa `fs::write` direto (não atômico); `save` do settings usa tmp+rename. Isso é inconsistente.
3. **Path do settings é global:** Diferente do index (por-vault), o settings é único por-instalação (`data_dir()`), compartilhado entre todos os vaults.
4. **Accent clamping** no load impede valores órfãos se `ThemeMode` variantes forem removidas futuramente.

---

## 5. Diagrama Resumido

```
┌───────────────────────────────────────────────────────────────┐
│                        repository.rs                           │
│                                                               │
│  VaultFactory::open(root) ──► Box<dyn VaultRepository>        │
│  IndexFactory::load_index(root)                                 │
│    └─► index::load_index(root) ──► Option<IndexSnapshot>       │
│       └─► snap.into_index() ──► Index                         │
│          └─► Box<dyn IndexRepository>                          │
│  IndexFactory::load_from_snapshot(snap) ──► snap.into_index() │
│  SaveQueueFactory::spawn() ──► Box<dyn SaveQueueRepository>   │
│  SettingsFactory::load() ──► Settings::load()                 │
│    └─► Box<dyn SettingsRepository>                             │
└───────────────────────────────────────────────────────────────┘

Index:    .nexus/index.json  ← version check (v1)
Settings: data_dir()/settings.json  ← no version, #[serde(default)]
```

---

*Análise baseada na leitura dos arquivos:*
- `/home/void/Projects/nexus/app/crates/nexus-storage/src/repository.rs`
- `/home/void/Projects/nexus/app/crates/nexus-storage/src/index.rs`
- `/home/void/Projects/nexus/app/crates/nexus-storage/src/settings.rs`
