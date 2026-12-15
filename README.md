# NEXUS

Sistema de conhecimento pessoal **local-first** para Linux: suas notas são
arquivos Markdown comuns numa pasta do seu computador (o *vault*), sem nuvem
obrigatória. Um índice derivado em SQLite/FTS5 (`<vault>/.nexus/`) acelera
busca, backlinks e grafo; a fonte da verdade continuam sendo os `.md`.

![Workspace do NEXUS: vault de exemplo com editor, conexões, tags e backlinks](docs/assets/nexus-workspace.png)

## Índice de documentação

Toda a documentação mora em [`docs/`](docs/README.md), com duas exceções
justificadas abaixo (`.spec/`, do motor de especificação, e manuais em
`app/docs/`, ao lado das ferramentas que documentam).

| Documento | Caminho | Para quê |
|---|---|---|
| Arquitetura | [`docs/architecture.md`](docs/architecture.md) | Visão técnica completa: crates, fluxo de dados, UI, build/CI, diagramas |
| Mapa de documentação | [`docs/README.md`](docs/README.md) | Quem é dono de cada casa (`docs/`, `.spec/`, `app/docs/`) |
| Produto | [`docs/product/PRODUCT.md`](docs/product/PRODUCT.md) | Posicionamento, público e proposta de valor |
| Requisitos | [`docs/product/PRD.md`](docs/product/PRD.md) | PRD: objetivos, princípios e visão futura |
| Redesenho | [`docs/product/REDESIGN_PLAN.md`](docs/product/REDESIGN_PLAN.md) | Plano de redesenho da interface |
| Decisões de arquitetura | [`docs/decisions/ADR-0001-modularizacao-workspace.md`](docs/decisions/ADR-0001-modularizacao-workspace.md), [`ADR-0002-quebra-circular-settings-theme.md`](docs/decisions/ADR-0002-quebra-circular-settings-theme.md), [`ADR-0003-frontend-gpui.md`](docs/decisions/ADR-0003-frontend-gpui.md), [`ADR-0004-fechamento-f5-corte-egui.md`](docs/decisions/ADR-0004-fechamento-f5-corte-egui.md) | Modularização do workspace, quebra do ciclo settings/theme, troca do frontend para GPUI e fechamento do corte do egui (F5) |
| Refatoração (encerrada) | [`docs/refactoring/ETAPA-3-relatorio-final.md`](docs/refactoring/ETAPA-3-relatorio-final.md) | Relatório final da modularização |
| Histórico de etapas | [`docs/archive/README.md`](docs/archive/README.md) | Índice das auditorias ETAPA 5–9 e Fases B.11/B.12 (arquivo morto, não é fonte de verdade) |
| Planos de agente | [`docs/superpowers/plans/2026-11-18-modularizacao.md`](docs/superpowers/plans/2026-11-18-modularizacao.md), [`docs/superpowers/sdd/modularizacao/progress.md`](docs/superpowers/sdd/modularizacao/progress.md), [`docs/superpowers/plans/2026-12-12-gpui/00-plano-mestre-gpui.md`](docs/superpowers/plans/2026-12-12-gpui/00-plano-mestre-gpui.md) | Plano de execução e progresso SDD da modularização; plano mestre + specs por agente da migração GPUI |
| Empacotamento Linux | [`app/docs/packaging-linux.md`](app/docs/packaging-linux.md) | Manual ao lado de `app/tools/package-linux.sh` |
| Benchmark de escala | [`app/docs/scale-benchmark.md`](app/docs/scale-benchmark.md) | Manual ao lado de `app/tools/scale-bench.sh` |
| Ferramentas locais | [`app/tools/README.md`](app/tools/README.md) | Inventário de `app/tools/` (nextest, machete, deny) |
| Spec-driven | `.spec/constituicao.md`, `.spec/fundacao/`, `.spec/arquitetura/`, `.spec/encerramento/`, `.spec/verification/` | Artefatos do motor `onp-spec`: a constituição fica **nesse caminho exato** porque o motor a lê assim; `verification/` guarda as provas |
| Changelog | [`CHANGELOG.md`](CHANGELOG.md) | Registro factual das etapas, com datas de commits reais |
| Board Miro | [NEXUS - Documentação Técnica e de Produto](https://miro.com/app/board/uXjVEDwOEBU=/) | Mesmos diagramas da arquitetura em versão navegável no Miro |

> **Atual × futuro:** Tauri, React, canvas infinito, sincronização e IA em
> `PRD.md`/`PRODUCT.md` são visão de longo prazo. O app entregue hoje é GPUI
> puro (a troca egui → GPUI fechou na F5, ver ADR-0004), como descrito em
> [`docs/architecture.md`](docs/architecture.md).

## Funcionalidades atuais

- Editor Markdown com modos edição/leitura, abas, syntax highlighting,
  completion e tarefas `- [ ]` clicáveis
- Busca full-text no vault (FTS5), tags, favoritos e painel de tarefas
- Grafo de links, backlinks e links de saída por nota
- Propriedades (frontmatter) no painel direito
- Templates descobertos do vault, autosave assíncrono e lixeira do vault
- Temas claro/escuro com acentos, fontes embarcadas e `palette` de comandos
  (`Ctrl+F` busca em todo o vault)

## Arquitetura em 30 segundos

Workspace Cargo em `app/` com quatro crates e dependência só para dentro:

| Crate | Papel |
|---|---|
| `nexus-core` | Domínio puro (parser Markdown, relógio, tipos de tema); sem toolkit de UI, sem SQLite |
| `nexus-storage` | Persistência (vault `.md`, índice, SQLite/FTS5, fila de salvamento, configurações) |
| `nexus-service` | Casos de uso sem toolkit (sessão de edição, conflitos, recovery, salvamento assíncrono) |
| `nexus-gpui` | Interface GPUI (janela, editor, painéis); binário `nexus-gpui`, instalado como `nexus` |

Detalhes, módulos e diagramas: [`docs/architecture.md`](docs/architecture.md).

## Compilar e executar

Requisitos: Rust estável (`rustup`) e, no Linux, bibliotecas de X11 ou
Wayland em runtime (`libX11`, `libwayland-client`, `libxkbcommon`).

```sh
cd app
cargo run -p nexus-gpui               # abre o app (pede um vault na tela Welcome)
cargo run --release -p nexus-gpui     # build otimizado
cargo test --workspace --locked       # 440 testes (1 ignorado)
```

Outras portas de entrada:

```sh
nexus-gpui /caminho/do/vault                      # abre direto num vault
nexus-gpui --shot /tmp/n.png --quit-after-ms=1500 # smoke test: abre, captura PNG e sai
tools/package-linux.sh --install                  # instala em ~/.local/bin/nexus
```

### Sobre o link (`app/.cargo/config.toml`)

O app carrega `libX11`/`libwayland-client` em tempo de execução (`dlopen`).
Binários musl totalmente estáticos não suportam `dlopen`, e o winit aborta
com `Dynamic loading not supported`. A configuração suportada é:

```toml
[build]
rustflags = ["-C", "target-feature=-crt-static"]
```

Não use `-C prefer-dynamic`: em musl ele volta a linkar estaticamente, e
combiná-lo com `-crt-static`/`-Bdynamic` gerou binários que falhavam ao
relocar (`symbol not found: rust_eh_personality`).

## Onde ficam os dados

- **Notas:** na pasta do vault escolhido (Markdown puro).
- **Índice derivado:** `<vault>/.nexus/` (`index.sqlite`, `index.json`,
  lixeira). Pode ser apagado: é reconstruído a partir dos `.md`.
- **Configuração e estado:** `$XDG_DATA_HOME/nexus/settings.json`
  (normalmente `~/.local/share/nexus/settings.json`).
- **Vault de demonstração:** as flags de dev/smoke (`--panels`, `--bench`,
  `--demo-widgets`, `--session=...`) abrem vaults sintéticos determinísticos
  em tempo de execução, sem tocar nos seus dados.

## Qualidade

Os mesmos quatro gates rodam localmente e no CI
(`.github/workflows/ci.yml`, na raiz porque o Actions não dispara de
subdiretório):

```sh
cd app
cargo fmt --all -- --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Empacotamento Linux (tarball em `app/dist/` ou instalação local):
`app/tools/package-linux.sh` — manual em
[`app/docs/packaging-linux.md`](app/docs/packaging-linux.md).

## Estrutura do repositório

```text
nexus/
├── README.md · CHANGELOG.md          # entrada pública e histórico factual
├── docs/                             # documentação do projeto
│   ├── architecture.md               # arquitetura e diagramas
│   ├── product/                      # PRODUCT, PRD, REDESIGN_PLAN
│   ├── decisions/                    # ADRs
│   ├── refactoring/ · archive/       # relatórios e histórico encerrado
│   ├── superpowers/                  # planos de execução de agentes
│   └── assets/nexus-workspace.png    # screenshot do workspace
├── .spec/                            # motor spec-driven (caminhos fixos)
│   ├── constituicao.md               # lida pelo motor neste caminho exato
│   ├── fundacao/ · arquitetura/ · encerramento/
│   └── verification/                 # provas do motor
├── .github/workflows/ci.yml          # CI (raiz: o Actions exige)
└── app/                              # workspace Cargo
    ├── crates/nexus-core · nexus-storage · nexus-service · nexus-gpui
    ├── packaging/ · assets/fonts/ · tools/
    └── docs/                         # manuais ao lado das tools
```
