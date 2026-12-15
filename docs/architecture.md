# Arquitetura do NEXUS

Documentação técnica do projeto. Os mesmos diagramas estão, em versão
navegável e editável, no board
[NEXUS - Documentação Técnica e de Produto](https://miro.com/app/board/uXjVEDwOEBU=/)
(Miro). Em caso de divergência, prevalece o código em `app/crates/`.

![Workspace do NEXUS](assets/nexus-workspace.png)

## 1. Visão geral

O NEXUS é um app desktop Linux **local-first** de gestão de conhecimento
pessoal (PKM): as notas são arquivos Markdown comuns num vault do usuário,
sem nuvem obrigatória. Um índice derivado (memória + SQLite/FTS5) acelera
busca, backlinks e grafo; a fonte da verdade é sempre o `.md` no disco.

| | |
|---|---|
| Stack atual | Rust estável, GPUI (pinado, pré-1.0), winit 0.30 (X11/Wayland) |
| Workspace | Cargo em `app/`, 4 crates, ~40.600 linhas |
| Testes | 440 aprovados, 1 ignorado (benchmark de escala) |
| Plataforma | Linux primeiro; inicialização de janela preparada para Windows/macOS |

Princípios: dados do usuário pertencem ao usuário; Markdown legível fora do
app; funciona offline; performance é prioridade arquitetural; funcionalidade
anunciada é funcionalidade implementada e testada.

## 2. Arquitetura: quatro crates, fronteiras rígidas

```mermaid
flowchart LR
    subgraph UI["nexus-gpui · interface GPUI"]
        MAIN["main<br/>janela winit/GPUI"]
        SHELL["shell<br/>estado, abas, telas"]
        EDITOR["editor<br/>buffer, leitura limpa"]
        PAINEL["painéis<br/>busca, grafo, palette"]
        MAIN --> SHELL
        SHELL --> EDITOR
        SHELL --> PAINEL
    end
    subgraph SVC["nexus-service · casos de uso"]
        SESS["sessão de edição"]
        CONF["conflito + recovery"]
        SAVE["save assíncrono"]
        SESS --> CONF --> SAVE
    end
    subgraph ST["nexus-storage · persistência"]
        VAULT["vault<br/>notas .md"]
        INDEX["index<br/>memória + links"]
        SQLITE["sqlite<br/>SQLite + FTS5"]
        SAVEQ["save_queue<br/>worker de escrita"]
        SETTINGS["settings<br/>JSON do usuário"]
    end
    subgraph CORE["nexus-core · domínio puro"]
        MD["markdown<br/>parser"]
        CLOCK["clock"]
        TT["theme_types"]
    end
    UI --> SVC
    SVC -->|"persistência"| ST
    ST -->|"parser puro"| CORE
    UI -.->|"tipos de tema"| CORE
```

Dependência só anda para dentro (ADR-0001, ADR-0002, ADR-0004):

| Crate | Responsabilidade | Módulos | Linhas |
|---|---|---|---|
| `nexus-core` | Domínio puro: sem toolkit de UI, sem SQLite, sem disco | `markdown`, `clock`, `theme_types` | 2.578 |
| `nexus-storage` | Persistência: vault, índice, SQLite/FTS5, fila de salvamento, configurações | `vault`, `index`, `sqlite`, `save_queue`, `settings`, `repository` (traits factories) | 6.379 |
| `nexus-service` | Casos de uso sem toolkit: sessão de edição, conflito/recovery, completion, salvamento assíncrono | `session_service`, `service`, `events`, editor cache | 4.734 |
| `nexus-gpui` | Interface: janela, shell, editor, painéis, tema, ícones | `main`, `shell`, `editor/`, `theme`, painéis (busca, grafo, palette, tarefas, configurações) | 26.909 |

## 3. Fluxo de dados: Markdown manda, índice serve

```mermaid
flowchart LR
    VAULT[("Vault<br/>notas .md")]
    PARSE["Parser Markdown<br/>nexus-core"]
    INDEX["Índice em memória<br/>backlinks e links"]
    SQL[("SQLite + FTS5<br/>&lt;vault&gt;/.nexus/index.sqlite")]
    SNAP[("Snapshot JSON<br/>&lt;vault&gt;/.nexus/index.json")]
    SEARCH["Busca, grafo<br/>e painéis · UI"]
    SAVEQ["SaveQueue<br/>worker assíncrono"]
    SETTINGS[("settings.json<br/>~/.local/share/nexus/")]

    VAULT --> PARSE --> INDEX -->|"espelha"| SQL --> SEARCH
    INDEX --> SNAP
    SAVEQ -->|"grava .md<br/>checagem de mtime"| VAULT
    SEARCH -.->|"edição gera saves"| SAVEQ
```

Pontos que importam:

- **Índice é cache reconstruível.** Se `<vault>/.nexus/` for apagado, o app
  reconstrói índice e SQLite a partir dos `.md`. O snapshot JSON acelera a
  recuperação.
- **Escrita nunca trava a UI.** A `SaveQueue` roda em worker, recebe saves
  com checagem de `mtime` (conflito vira `SaveOutcome::Conflict` e passa pelo
  caso de uso `resolve_conflict`), e o desligamento faz flush com fsync.
- **Configuração fica fora do vault**, em
  `$XDG_DATA_HOME/nexus/settings.json` (normalmente
  `~/.local/share/nexus/settings.json`). Lixeira de notas mora em
  `<vault>/.nexus/trash`.
- **Vaults de demonstração** das flags de dev/smoke (`--panels`, `--bench`,
  `--demo-widgets`, `--session=...`) são sintéticos e determinísticos; sem
  caminho posicional e sem flag de demo, o app abre na tela Welcome.

## 4. Interface: GPUI por fora, serviço no meio

```mermaid
flowchart TD
    MAIN["main.rs<br/>winit + GPUI"]
    SHELL["shell<br/>estado, abas, atalhos"]
    SVC["nexus-service<br/>sessão, conflito/recovery,<br/>autosave, completion"]
    UI["painéis GPUI"]
    P1["sidebar: arquivos, favoritos,<br/>tags, busca, tarefas, hoje"]
    P2["editor: edição/leitura limpa, abas,<br/>highlight, completion"]
    P3["direito: conexões, propriedades,<br/>tags, backlinks"]
    P4["grafo, palette, diálogos,<br/>configurações, widgets"]
    THEME["theme · icons · fontes"]
    MAIN --> SHELL
    SHELL -->|"regras"| SVC
    SHELL -->|"desenha"| UI
    UI --> P1
    UI --> P2
    UI --> P3
    UI --> P4
    UI --> THEME
```

- Duas telas (`Welcome`, `Workspace`); sidebar com modos: Conexões, Arquivos,
  Busca, Favoritos, Tags, Hoje (e painel de Tarefas).
- Tarefas nascem de checkboxes `- [ ]` nas notas e são clicáveis na sidebar.
- Templates são descobertos no vault e oferecidos na criação de nota.
- Sessão: conflito externo oferece manter/disco/merge, recovery restaura
  rascunho de journal e o autosave grava no intervalo configurado —
  tudo via `nexus-service`, nada sobrescreve o texto em silêncio.
- Janela: Wayland quando há compositor; X11 forçado sem `WAYLAND_DISPLAY`.
  `libX11`/`libwayland` carregam via `dlopen` em runtime (ver build).
- `--shot <png>` é o smoke test automatizável: abre a janela, captura o
  primeiro frame e sai. Ele prova renderização, **não** fluxos clicáveis;
  gestos físicos seguem PENDENTE-AMBIENTE na evidência do G19.

## 5. Build, CI e empacotamento Linux

```mermaid
flowchart LR
    CODE["Código<br/>workspace em app/"]
    LOCAL["Gates locais<br/>fmt · build · test · clippy"]
    CI["GitHub Actions<br/>workflow na raiz do repo"]
    PKG["package-linux.sh<br/>tarball em dist/"]
    USER["Usuário Linux"]
    CODE --> LOCAL -->|"espelha"| CI --> PKG --> USER
    LOCAL -.->|"rustflags -crt-static"| DLOPEN[".cargo/config.toml<br/>dlopen em runtime"]
    PKG -.-> ASSETS["nexus.desktop · ícone SVG<br/>fontes Inter/JetBrains/Source Serif"]
```

- Os quatro gates são idênticos localmente e no CI: `cargo fmt --all --
  --check`, `cargo build --workspace --locked`, `cargo test --workspace
  --locked`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`.
- O workflow fica em `.github/workflows/ci.yml` **na raiz** porque o Actions
  não dispara de subdiretório; o cache do rust-cache aponta `app -> target`.
- Binário dinâmico de propósito: musl estático não suporta `dlopen` e o winit
  aborta. A configuração suportada é `rustflags = ["-C",
  "target-feature=-crt-static"]` em `app/.cargo/config.toml` (não usar
  `-C prefer-dynamic`).
- `app/tools/package-linux.sh` gera tarball em `app/dist/` (ignorado pelo
  Git) ou instala em `$HOME/.local`, com `--prefix` e respeito a `DESTDIR`.

## 6. Qualidade, governança e o que vem depois

- **Testes:** 440 aprovados no workspace (gpui 230, service 74, core 55,
  storage 81); o único `#[ignore]` é o benchmark de escala do SQLite.
- **Spec ancorada:** o motor spec-driven lê `.spec/constituicao.md` nesse
  caminho exato (não mover), grava provas em `.spec/verification/` e specs de
  features em `.spec/features/`; os demais artefatos históricos ficam
  agrupados em `.spec/fundacao/`, `.spec/arquitetura/` e
  `.spec/encerramento/`.
- **Decisões:** ADRs em `docs/decisions/`; mapa de documentação em
  [docs/README.md](README.md); histórico de etapas em `docs/archive/`.
- **Atual × visão:** hoje o app é GPUI puro (F5 fechada, ADR-0004). Canvas
  infinito, sync, IA, plugins e Tauri/React constam de
  `docs/product/PRD.md` e `docs/product/PRODUCT.md` como visão futura, não
  como entrega.

> Para contribuir sem furar o desenho: domínio novo em `nexus-core`,
> persistência nova em `nexus-storage`, caso de uso novo em
> `nexus-service`, tela nova em `nexus-gpui`. Se a mudança precisar furar
> essa fronteira, ela precisa de um ADR novo antes do código.
