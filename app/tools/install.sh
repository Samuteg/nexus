#!/usr/bin/env bash
# Instala as ferramentas de qualidade e segurança do NEXUS (ETAPA 2 — SPEC-REFAC-001).
#
# Por quê: em ambiente de desenvolvimento (DeepSeek Harness) os diretórios
# ~/.cargo e ~/.rustup são read-only (sandbox), então `cargo install` falha
# com "Read-only file system". Estas ferramentas são baixadas como binários
# estáticos (musl) e extraídas em app/tools/, evitando depender do CARGO_HOME.
#
# Uso:   ./app/tools/install.sh
# Idempotente: re-baixa e sobrescreve os arquivos existentes.
set -euo pipefail

TOOLS="$(cd "$(dirname "$0")" && pwd)"
BIN="$TOOLS/bin"
AUDIT="$TOOLS/audit"
mkdir -p "$BIN" "$AUDIT"

# Versões fixas (reprodutíveis) — não atualizar sem autorização.
NEXEST_TAG="cargo-nextest-0.9.152"
NEXEST_ASSET="cargo-nextest-0.9.152-x86_64-unknown-linux-musl.tar.gz"
NEXEST_URL="https://github.com/nextest-rs/nextest/releases/download/${NEXEST_TAG}/${NEXEST_ASSET}"

MACHETE_TAG="v0.10.1"
MACHETE_ASSET="cargo-machete-v0.10.1-x86_64-unknown-linux-musl.tar.gz"
MACHETE_URL="https://github.com/bnjbvr/cargo-machete/releases/download/${MACHETE_TAG}/${MACHETE_ASSET}"

AUDIT_TAG="cargo-audit-v0.23.0"
AUDIT_ASSET="cargo-audit-x86_64-unknown-linux-musl-v0.23.0.tgz"
AUDIT_URL="https://github.com/rustsec/rustsec/releases/download/${AUDIT_TAG}/${AUDIT_ASSET}"

DENY_TAG="0.21.0"
DENY_ASSET="cargo-deny-0.21.0-x86_64-unknown-linux-musl.tar.gz"
DENY_URL="https://github.com/EmbarkStudios/cargo-deny/releases/download/${DENY_TAG}/${DENY_ASSET}"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo ">> Baixando cargo-nextest ${NEXEST_TAG}"
curl -fsSL -o "$TMP/nextest.tar.gz" "$NEXEST_URL"
tar -xzf "$TMP/nextest.tar.gz" -C "$BIN"

echo ">> Baixando cargo-machete ${MACHETE_TAG}"
curl -fsSL -o "$TMP/machete.tar.gz" "$MACHETE_URL"
tar -xzf "$TMP/machete.tar.gz" -C "$BIN"

echo ">> Baixando cargo-audit ${AUDIT_TAG}"
curl -fsSL -o "$TMP/audit.tgz" "$AUDIT_URL"
mkdir -p "$AUDIT/tmp"
tar -xzf "$TMP/audit.tgz" -C "$AUDIT/tmp"
mv "$AUDIT/tmp/cargo-audit-x86_64-unknown-linux-musl-v0.23.0" "$AUDIT/"
rmdir "$AUDIT/tmp"

echo ">> Baixando cargo-deny ${DENY_TAG}"
curl -fsSL -o "$TMP/deny.tar.gz" "$DENY_URL"
tar -xzf "$TMP/deny.tar.gz" -C "$BIN"

echo "OK — ferramentas instaladas em:"
echo "  $BIN/cargo-nextest"
echo "  $BIN/cargo-deny-${DENY_TAG}-x86_64-unknown-linux-musl/cargo-deny"
echo "  $BIN/cargo-machete-${MACHETE_TAG}-x86_64-unknown-linux-musl/cargo-machete"
echo "  $AUDIT/cargo-audit-x86_64-unknown-linux-musl-${AUDIT_TAG}/cargo-audit"