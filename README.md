# NEXUS

Sistema de conhecimento pessoal local-first: as notas são arquivos Markdown
comuns em uma pasta do seu computador, sem nuvem. Um índice SQLite/FTS5 local
(`<vault>/.nexus/index.sqlite`) acelera busca e links; a fonte da verdade
continuam sendo os arquivos Markdown.

- `app/` — workspace Cargo do aplicativo desktop em Rust + egui/eframe:
  - `crates/nexus-core` — domínio puro (parser Markdown, relógio, tipos de tema); sem egui, sem SQLite.
  - `crates/nexus-storage` — persistência (vault Markdown, índice, fila de salvamento, configurações).
  - `crates/nexus-ui` — interface egui/eframe, binário `nexus`.
- `PRODUCT.md`, `PRD.md`, `REDESIGN_PLAN.md` — produto, requisitos e plano de
  redesenho. **Atenção:** Tauri e React nesses documentos são visão de longo
  prazo, não a implementação atual. O app hoje é egui
  puro, com índice derivado em memória espelhado em SQLite/FTS5
  (`<vault>/.nexus/index.sqlite`) e snapshot JSON de recuperação
  (`<vault>/.nexus/index.json`). Configuração em JSON.

Mapa de onde mora cada tipo de documento (`.spec/`, `docs/`, `app/docs/`):
ver [`docs/README.md`](docs/README.md).

## Requisitos

- Rust estável (`rustup`).
- Linux: bibliotecas de X11 ou Wayland em runtime (`libX11`, `libwayland-client`,
  `libxkbcommon`).

## Compilar e executar

```sh
cd app
cargo run
```

```sh
cd app
cargo test          # testes unitários
cargo build --release
```

### Sobre o link (`app/.cargo/config.toml`)

O app carrega `libX11`/`libwayland-client` em tempo de execução (`dlopen`).
Binários musl totalmente estáticos não suportam `dlopen`, e o winit aborta com
`Dynamic loading not supported`. A configuração suportada é:

```toml
[build]
rustflags = ["-C", "target-feature=-crt-static"]
```

Não use `-C prefer-dynamic`: em musl ele volta a linkar estaticamente, e
combiná-lo com `-crt-static`/`-Bdynamic` gerou binários que falhavam ao
relocar (`symbol not found: rust_eh_personality`).

## Onde ficam os dados

- **Notas:** na pasta do vault escolhido (Markdown puro).
- **Configuração e estado:** `$XDG_DATA_HOME/nexus/settings.json`
  (normalmente `~/.local/share/nexus/settings.json`).
- **Vault de exemplo:** `$XDG_DATA_HOME/nexus/vault-de-exemplo`, criado apenas
  quando o app é aberto com `--screenshot` e não há vault configurado.

## Verificação rápida

O binário sabe tirar um screenshot de si mesmo, o que serve como smoke test de
que a janela abre e o tema renderiza:

```sh
cd app
cargo run -- --screenshot /tmp/nexus.png
```

Sai com código 0 e grava o PNG; se falhar, o erro aparece no stderr.
