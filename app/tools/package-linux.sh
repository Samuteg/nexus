#!/usr/bin/env bash
# Empacotamento Linux do NEXUS (tarball + instalação local).
#
# Uso:
#   tools/package-linux.sh                       # build release + tarball em dist/
#   tools/package-linux.sh --no-build            # empacota o binário já compilado
#   tools/package-linux.sh --install             # build + instala em $HOME/.local
#   tools/package-linux.sh --install --prefix D  # instala em D (respeita DESTDIR)
#   tools/package-linux.sh --no-build --install  # instala sem recompilar
#   tools/package-linux.sh --help
#
# O binário é DINÂMICO de propósito (winit carrega libX11/libwayland via
# dlopen em runtime; ver .cargo/config.toml) — o pacote não é estático.
set -euo pipefail

# Caminhos relativos ao script: funciona de qualquer cwd.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

MODE="package"   # package | install
BUILD=1
PREFIX=""

usage() {
  sed -n '2,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
  exit 0
}

while [ $# -gt 0 ]; do
  case "$1" in
    --no-build) BUILD=0 ;;
    --install) MODE="install" ;;
    --prefix)
      [ $# -ge 2 ] || { echo "erro: --prefix precisa de um diretório" >&2; exit 1; }
      PREFIX="$2"; shift ;;
    --help|-h) usage ;;
    *) echo "erro: opção desconhecida: $1 (veja --help)" >&2; exit 1 ;;
  esac
  shift
done

# Versão direto do Cargo.toml do binário (sem hardcode).
VERSION="$(sed -nE 's/^version = "(.+)"$/\1/p' crates/nexus-gpui/Cargo.toml | head -n1)"
if [ -z "$VERSION" ]; then
  echo "erro: não achei 'version' em crates/nexus-gpui/Cargo.toml" >&2
  exit 1
fi

if [ "$BUILD" -eq 1 ]; then
  echo "Compilando nexus $VERSION (release, --locked)..."
  cargo build --release --locked -p nexus-gpui
fi

# Respeita CARGO_TARGET_DIR (também permite testar o guard sem tocar o
# target/ real, apontando para um diretório vazio temporário).
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="$TARGET_DIR/release/nexus-gpui"
if [ ! -x "$BIN" ]; then
  echo "erro: binário não encontrado em $BIN." >&2
  echo "Rode 'tools/package-linux.sh' (com build) ou 'cargo build --release -p nexus-gpui' antes de --no-build." >&2
  exit 1
fi

# Staging temporário espelhando a árvore /usr.
STAGING="$(mktemp -d /tmp/nexus-package.XXXXXX)"
trap 'rm -rf "$STAGING"' EXIT

mkdir -p "$STAGING/usr/bin" \
         "$STAGING/usr/share/applications" \
         "$STAGING/usr/share/icons/hicolor/scalable/apps"

install -m 755 "$BIN" "$STAGING/usr/bin/nexus"
install -m 644 packaging/nexus.desktop "$STAGING/usr/share/applications/nexus.desktop"
install -m 644 packaging/nexus.svg \
  "$STAGING/usr/share/icons/hicolor/scalable/apps/nexus.svg"

# Valida o .desktop staged se a ferramenta existir; falha o pacote se inválido.
if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$STAGING/usr/share/applications/nexus.desktop"
else
  echo "aviso: desktop-file-validate não está no PATH; .desktop não foi validado" >&2
fi

if [ "$MODE" = "install" ]; then
  PREFIX="${PREFIX:-$HOME/.local}"
  # Convenção de empacotadores: DESTDIR é um prefixo de stage ANTES de PREFIX.
  # A árvore usr/ do staging vai DIRETO para DEST (bin/, share/...), sem um
  # segundo nível usr/: ~/.local/bin/nexus, DESTDIR=/tmp/stage --prefix /usr
  # → /tmp/stage/usr/bin/nexus.
  DEST="${DESTDIR:-}${PREFIX}"
  echo "Instalando em $DEST ..."
  mkdir -p "$DEST"
  cp -a "$STAGING/usr/." "$DEST/"

  # Atualiza caches apenas se as ferramentas existirem (best-effort).
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$DEST/share/applications" 2>/dev/null || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f "$DEST/share/icons/hicolor" 2>/dev/null || true
  fi
  echo "Instalado:"
  ls -l "$DEST/bin/nexus" \
        "$DEST/share/applications/nexus.desktop" \
        "$DEST/share/icons/hicolor/scalable/apps/nexus.svg"
  exit 0
fi

# Tarball + checksum (basename só, compatível com sha256sum -c a partir de dist/).
NAME="nexus-${VERSION}-linux-x86_64"
mkdir -p dist
TARBALL="dist/${NAME}.tar.gz"
tar -C "$STAGING" -czf "$TARBALL" usr
( cd dist && sha256sum "${NAME}.tar.gz" > "${NAME}.tar.gz.sha256" )

echo "Pacote gerado:"
ls -l "$TARBALL" "$TARBALL.sha256"
