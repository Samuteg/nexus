# Empacotamento Linux (NEXUS)

Como gerar, instalar e conferir o pacote tarball do NEXUS para Linux x86_64.
Ferramentas: `packaging/nexus.desktop`, `packaging/nexus.svg` e
`tools/package-linux.sh`.

## Pré-requisitos

- **Compilar**: Rust estável conforme `rust-toolchain.toml` (o script usa
  `cargo build --release --locked -p nexus`).
- **Executar**: o binário é **dinâmico de propósito** — o `winit` carrega
  `libX11`/`libwayland-client` via `dlopen` em runtime (ver
  `.cargo/config.toml`). A máquina de execução precisa das libs de sessão
  gráfica que um desktop Linux comum já tem: `libX11`, `libwayland-client`,
  `libxkbcommon` e EGL/GL. O pacote **não é estático**.

## Gerar o tarball

```sh
tools/package-linux.sh
```

Roda o build release e gera em `dist/`:

- `nexus-0.1.0-linux-x86_64.tar.gz` — árvore `usr/` completa
  (`usr/bin/nexus`, `usr/share/applications/nexus.desktop`,
  `usr/share/icons/hicolor/scalable/apps/nexus.svg`);
- `nexus-0.1.0-linux-x86_64.tar.gz.sha256` — checksum no formato
  `sha256sum -c` (conferir a partir de `dist/`).

A versão é lida de `crates/nexus-ui/Cargo.toml` (nada hardcoded). Se
`desktop-file-validate` estiver no PATH, o `.desktop` é validado e um erro
dele falha o pacote.

Empacotar sem recompilar (usa o binário release já existente; falha com
mensagem clara se ele não estiver lá):

```sh
tools/package-linux.sh --no-build
```

## Instalar localmente

Sem argumento de prefixo, instala em `$HOME/.local` (dentro de
`~/.local/bin`, `~/.local/share/...`), sem sudo:

```sh
tools/package-linux.sh --install            # compila e instala
tools/package-linux.sh --no-build --install # só instala
tools/package-linux.sh --install --prefix /opt/teste
```

Empacotadores podem usar a convenção `DESTDIR` (stage **antes** do prefixo):
`DESTDIR=/tmp/stage tools/package-linux.sh --install --prefix /usr`.
A instalação é idempotente (rodar de novo sobrescreve). Os caches
`update-desktop-database` e `gtk-update-icon-cache` são atualizados apenas
se existirem no PATH (best-effort).

## Desinstalar

Remover os três arquivos:

```sh
rm ~/.local/bin/nexus \
   ~/.local/share/applications/nexus.desktop \
   ~/.local/share/icons/hicolor/scalable/apps/nexus.svg
```

## Conferir

```sh
desktop-file-validate packaging/nexus.desktop   # saída vazia = válido
cd dist && sha256sum -c nexus-0.1.0-linux-x86_64.tar.gz.sha256
tar -tzf nexus-0.1.0-linux-x86_64.tar.gz
```

## Limitações honestas

- Somente **x86_64** Linux (o nome do tarball reflete isso).
- Binário **dinâmico contra a glibc do sistema** — não é 100% estático, por
  design do `dlopen` de Wayland/X11 (ver `.cargo/config.toml`); roda em
  distribuições com glibc compatível com a do build.
- Sem `.deb`/`.rpm`/AppImage nesta etapa; o tarball é a árvore `usr/` pronta
  para instalar em um prefixo.
- Ícone apenas SVG escalável no hicolor (sem variantes de tamanho fixo).
- `desktop-file-validate` aponta um *hint* benigno para
  `Categories=Office;Utility;` (duas categorias principais): intencional,
  para aparecer nos menus dos dois grupos.
