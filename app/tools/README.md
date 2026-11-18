# Ferramentas de qualidade e segurança (ETAPA 2 — SPEC-REFAC-001)

Este diretório contém os binários de qualidade e segurança usados na ETAPA 2.
São baixados como artefatos estáticos (musl) porque o ambiente de
desenvolvimento (DeepSeek Harness) deixa `~/.cargo` e `~/.rustup` em
read-only, impedindo `cargo install`.

## Instalação / atualização

```bash
./app/tools/install.sh
```

O script é idempotente: re-baixa e sobrescreve os arquivos existentes.
As versões estão fixadas (reprodutíveis) — não atualizar sem autorização.

## Ferramentas

| Ferramenta   | Versão  | Binário                                              | Uso                                  |
|--------------|---------|------------------------------------------------------|--------------------------------------|
| cargo-nextest| 0.9.152 | `bin/cargo-nextest`                                  | `cargo nextest run`                  |
| cargo-machete| v0.10.1 | `bin/cargo-machete-v0.10.1-x86_64-unknown-linux-musl/cargo-machete` | `cargo machete` (detecta deps não usadas) |
| cargo-audit  | v0.23.0 | `audit/cargo-audit-x86_64-unknown-linux-musl-v0.23.0/cargo-audit` | `cargo audit` (RustSec advisory DB em `tools/advisory-db`) |
| cargo-deny   | 0.21.0  | `bin/cargo-deny-0.21.0-x86_64-unknown-linux-musl/cargo-deny` | `cargo-deny check -d app/deny.toml` (licenças + fontes + advisories) |

## Banco de dados de advisories

`tools/advisory-db` é um clone do
[RustSec advisory-db](https://github.com/rustsec/advisory-db). É necessário
porque `~/.cargo` é read-only. Para atualizar:

```bash
cd app/tools/advisory-db
git fetch --tags
git checkout v0.23.0   # manter alinhado com a versão do cargo-audit
```

## Configuração

- `app/deny.toml` — política de licenças (allowlist gerada a partir da árvore
  real de dependências), fontes permitidas e advisories ignorados.
- `app/rust-toolchain.toml` — toolchain fixa (stable 1.100.0, componentes
  rustfmt + clippy, target x86_64-unknown-linux-musl).

## Ambiente

Para rodar os comandos `cargo-*` locais, defina `CARGO_HOME` para um
direatório gravável (o `~/.cargo` padrão é read-only):

```bash
export CARGO_HOME=/home/samuteg/Projetos/Nexus/app/.cargo
```