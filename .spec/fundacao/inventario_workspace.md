# Inventário Completo do Workspace Rust — NEXUS

**Data:** 22 de novembro de 2026  
**Análise:** Inspeção direta do repositório `/home/void/Projects/nexus/app`

---

## 1. ESTRUTURA DO WORKSPACE

### Root Cargo.toml
**Path:** `/home/void/Projects/nexus/app/Cargo.toml`

```toml
[workspace]
resolver = "2"
members = [
    "crates/nexus-core",
    "crates/nexus-storage",
    "crates/nexus-ui",
]
```

---

## 2. INVENTÁRIO DE CRATES

### A. nexus-core
- **Path:** `/home/void/Projects/nexus/app/crates/nexus-core/`
- **Version:** 0.1.0
- **Public Modules:** `clock`, `markdown`, `theme_types`
- **Dependencies:**
  - `libc = "0.2"`
  - `serde = { version = "1", features = ["derive"] }`
- **Source Files:**
  - `src/lib.rs` — Module declarations
  - `src/clock.rs` — Local-time helpers (Unix timestamps, timezone offset via libc)
  - `src/markdown.rs` — Markdown parser (headings, paragraphs, code blocks, quotes, lists, tables, images, links, frontmatter)
  - `src/theme_types.rs` — Theme mode types

### B. nexus-storage
- **Path:** `/home/void/Projects/nexus/app/crates/nexus-storage/`
- **Version:** 0.1.0
- **Public Modules:** `index`, `repository`, `save_queue`, `settings`, `vault`
- **Re-exports:** `Backlink`, `IndexMsg`, `IndexedNote`, `SearchHit`, `SaveJob`, `SaveOutcome`, `ThemeMode`, `WorkspaceState`, `NoteMeta`, `TreeNode`, repository traits/factories
- **Dependencies:**
  - `nexus-core` (path dependency)
  - `serde = { version = "1", features = ["derive"] }`
  - `serde_json = "1"`
  - `dirs = "5"`
  - `libc = "0.2"`
- **Source Files:**
  - `src/lib.rs` — Module declarations and re-exports
  - `src/index.rs` — Search index (full-text search, backlinks, tags)
  - `src/repository.rs` — Repository traits and factories
  - `src/save_queue.rs` — Async save queue with worker thread
  - `src/settings.rs` — Application settings persistence
  - `src/vault.rs` — Vault management, note tree structure

### C. nexus-ui (binary crate "nexus")
- **Path:** `/home/void/Projects/nexus/app/crates/nexus-ui/`
- **Package Name:** `nexus`
- **Version:** 0.1.0
- **Public Modules:** `app`, `icons`, `theme`, `ui`
- **UI Submodules:** `browser`, `dialogs`, `editor`, `palette`, `right`, `search`, `settings_ui`, `sidebar`, `welcome`, `widgets`
- **Dependencies:**
  - `nexus-core` (path dependency)
  - `nexus-storage` (path dependency)
  - `eframe = "0.29.1"` (features: glow, default_fonts, x11, wayland, persistence)
  - `egui = "0.29.1"`
  - `image = "0.25"` (features: png, jpeg, gif, webp)
  - `dirs = "5"`
  - `winit = "0.30.13"` (features: x11, wayland, wayland-dlopen)
- **Source Files:**
  - `src/lib.rs` — Module declarations
  - `src/main.rs` — Entry point, eframe App implementation
  - `src/app.rs` — Main application state (NexusApp, commands, navigation, tabs)
  - `src/icons.rs` — Custom icon painting system (50+ icons, egui-based vector graphics)
  - `src/theme.rs` — Theme/palette system (dark/light modes, 4 accent colors, font installation)
  - `src/ui/mod.rs` — UI root dispatcher, status bar, rail, toast notifications
  - `src/ui/editor.rs` — Editor view, tab strip, reader view, markdown rendering
  - `src/ui/sidebar.rs` — Sidebar panels (files, favorites, tags, today, tasks), context menus
  - `src/ui/widgets.rs` — Reusable UI components (buttons, chips, progress bars, list rows)
  - `src/ui/search.rs` — Full-text search interface
  - `src/ui/right.rs` — Right panel (connections, backlinks, outgoing links)
  - `src/ui/dialogs.rs` — Modal dialogs (new note, rename, trash, move, link creation)
  - `src/ui/browser.rs` — Folder picker dialog for vault open/create/import
  - `src/ui/palette.rs` — Command palette (Ctrl+K, Ctrl+P fuzzy search)
  - `src/ui/settings_ui.rs` — Settings window (appearance, editor, general tabs)
  - `src/ui/welcome.rs` — Welcome screen (create/open/import vault, recent vaults)

---

## 3. GRAFO DE DEPENDÊNCIAS

```
┌─────────────────┐     ┌─────────────────────┐     ┌─────────────────┐
│   nexus-ui      │────▶│   nexus-storage     │────▶│   nexus-core    │
│   (binary:      │     │   (vault/index/     │     │   (markdown/    │
│    nexus)       │     │    settings)        │     │    clock/themes)│
└─────────────────┘     └─────────────────────┘     └─────────────────┘
       │                                                      
       ├──▶ eframe 0.29.1                                  
       ├──▶ egui 0.29.1                                   
       ├──▶ winit 0.30.13                                 
       ├──▶ image 0.25                                    
       ├──▶ dirs 5                                        
       └──▶ libc 0.2 (via workspace)                      
```

**Workspace Shared Dependencies** (declared in `[workspace.dependencies]`):
- `eframe = { version = "0.29.1", default-features = false, features = ["glow", "default_fonts", "x11", "wayland", "persistence"] }`
- `egui = "0.29.1"`
- `winit = { version = "0.30.13", default-features = false, features = ["x11", "wayland", "wayland-dlopen"] }`
- `image = { version = "0.25", default-features = false, features = ["png", "jpeg", "gif", "webp"] }`
- `serde = { version = "1", features = ["derive"] }`
- `serde_json = "1"`
- `dirs = "5"`
- `libc = "0.2"`

**Grau acíclico confirmado:** nexus-ui → nexus-storage → nexus-core (zero ciclos)

---

## 4. GIT STATUS — UNTRACKED FILES

Os seguintes arquivos estão untracked (não no git):

| Arquivo | Descrição |
|---------|-----------|
| `.spec/fundacao/RESUMO_ARQUITETURAL.txt` | Resumo arquitetural extraído do PDF |
| `.spec/arquitetura/decisao_6crates.md` | Decisão sobre arquitetura 6 vs 3 crates |
| `.spec/arquitetura/matriz_traits_impl.md` | Matriz de traits e implementações |
| `.spec/arquitetura/repository_snapshot_settings.md` | Análise snapshot/settings |
| `.spec/arquitetura/savequeue_waitforsaves.md` | Análise SaveQueue e wait_for_saves |
| `.spec/encerramento/testes_warnings.md` | Testes caracterizadores e warnings |
| `.spec/arquitetura/object_safety_send_sync.md` | Análise object safety e Send/Sync |
| `.spec/fundacao/inventario_workspace.md` | Este arquivo |
| `.spec/encerramento/RELATORIO_FECHAMENTO_FASE_B.md` | Relatório consolidado de fechamento |

---

## 5. GIT IGNORE PATTERNS

Do `/home/void/Projects/nexus/.gitignore`:

```gitignore
# Build artifacts
target/
*.bak

# Logs
*.log
feed.json
transcript.json
craft.json

# IDE/editor
.vscode/
.idea/
*.swp
*.swo

# OS
.DS_Store

# Temporary files
/tmp/
checks/
investigation.cany/

# NEXUS app shots (screenshots from --screenshot)
app/app/shots/
app/shots/

# NEXUS data directory (created at runtime)
.nexus/licenses.json

# cargo-deny generated license report
licenses.json
```

---

## 6. PROFILE CONFIGURATION

Do root `Cargo.toml`:
```toml
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 2

[profile.release]
lto = "thin"
codegen-units = 1
```

---

## 7. CONTAGEM DE ARQUIVOS FONTE

| Crate | Arquivos .rs | Linhas (aprox.) |
|-------|--------------|-----------------|
| nexus-core | 4 | ~250 LOC |
| nexus-storage | 6 | ~600 LOC |
| nexus-ui | 17 | ~3,500 LOC |
| **Total** | **27** | **~4,350 LOC** |

---

## 8. VERIFICAÇÕES DE BUILD

```bash
$ cargo check -p nexus-storage
# Exit code: 0 — Compilação bem-sucedida
# Warnings: 2 unused imports em settings.rs

$ cargo clippy --workspace
# 13 warnings totais (baseline capturado em testes_warnings.md)

$ cargo test --workspace
# 56/56 testes passando (core: 16, ui: 16, storage: 24)
```

---

*Inventário gerado em 22 de novembro de 2026*  
*Baseado em inspeção direta do repositório NEXUS (commit 464217f)*