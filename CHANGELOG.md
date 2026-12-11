# CHANGELOG — NEXUS

Registro factual das etapas de refatoração (SPEC-REFAC-001).
Datas = commits Git reais. Nenhuma funcionalidade de produto é listada aqui;
apenas estado da base de código.

## [2026-12-11] Documentação reorganizada e README como índice

- `PRODUCT.md`, `PRD.md` e `REDESIGN_PLAN.md` movidos da raiz para
  `docs/product/` (conteúdo intacto, via `git mv`).
- Novo `docs/architecture.md` com diagramas de arquitetura, fluxo de dados,
  camadas da UI e pipeline de build/CI/pacote, espelhando o board Miro do
  projeto; screenshot do workspace em `docs/assets/nexus-workspace.png`.
- `README.md` reescrito como índice: tabela com o caminho de cada documento.
  `docs/README.md` vira o mapa de propriedade, incluindo as exceções de
  caminho fixo do motor spec-driven (`.spec/constituicao.md`,
  `.spec/verification/`), que permanecem fora de `docs/`.

## [2026-11-26] Etapa dedicada — itens pendentes da auditoria

- SQLite/FTS5 conectado ao aplicativo: `start_index` abre/cria e migra o banco,
  busca/tags/backlinks/links usam o backend com fallback para o índice em
  memória; "Reindexar" reconstrói também o banco. Snapshot JSON permanece como
  recuperação.
- Editor: syntax highlighting via `TextEdit::layouter`, gutter de números de
  linha, Ctrl+B/I/K para formatação (helpers com testes para texto acentuado).
- Navegação por teclado em árvore de arquivos, favoritos, tags, tarefas,
  resultados de busca e painel de conexões (`ListNav` com foco visível).
- Reduced-motion multiplataforma (GNOME, KDE, macOS, Windows) com override por
  `NEXUS_REDUCED_MOTION` e sondagens limitadas a 150 ms.
- Erros unificados em `AppError`; `Settings::save` retorna `io::Result` e falhas
  viram toast. Cancelamento de saves agora espera o worker e restaura o texto
  confirmado antes de mover/renomear notas.

## [2026-11-26] Auditoria de UI/performance/arquitetura — correções aplicadas

- Correções de segurança de dados: conflito de salvamento agora é detectado
  dentro do worker (checagem de mtime antes da escrita) e produz
  `SaveOutcome::Conflict`; merge three-way preserva linhas alteradas apenas
  localmente; `close_tab` e ações de tarefas passam pelo worker em vez de
  gravar na thread da UI; desligamento com timeout e fila de erros reportados.
- Performance: mapa reverso de links no índice, sincronização sensível a mtime,
  persistência do índice em thread de fundo, cache de linhas da sidebar e de
  spans inline do leitor, contadores e tarefas cacheados, menos clones por frame.
- UI: foco correto em diálogos abertos por teclado, Escape fecha apenas a
  camada superior, atalhos bloqueados por janelas modais, contraste WCAG nos
  botões e acentos, tokens de tamanho de fonte e mais alvos de toque.
- Arquitetura: removido scaffolding morto da camada `application/` (services e
  use cases nunca chamados); documentação reconciliada com a stack real.

## [2026-11-23] ETAPA 9 — Edição e sincronização leitor/editor (commits 78568e0, e2ea692)

- `EditSession`, `EditorReaderSync` inicial, `SaveOutcome::Conflict` e
  `ConflictResolver`; índice SQLite/FTS5 mantido como backend experimental.

## [2026-11-22] ETAPA 4 — Persistência SQLite/FTS5 (commits ea525de, 2345ab1, 992690e, 1012818)

- Backend SQLite/FTS5, migração JSON→SQLite, transações ACID, backlinks
  resolvidos e testes de performance para 10k+ notas. Backend não conectado ao
  aplicativo: a persistência ativa continua sendo `<vault>/.nexus/index.json`.

## [2026-11-18] ETAPA 3 — Modularização (commits 8f12acf, c66b26c, 3bd00e0)

- Criado workspace Cargo em `app/` com 3 crates:
  - `crates/nexus-core` — domínio puro: `markdown.rs` (parser Markdown),
    `clock.rs` (relógio local), `theme_types.rs` (ThemeMode + ACCENTS +
    accent_count). Sem egui, sem filesystem, sem SQLite.
  - `crates/nexus-storage` — persistência: `vault.rs` (vault Markdown,
    átomico tmp+rename), `index.rs` (índice em memória + index.json),
    `save_queue.rs` (thread nexus-save, coalesce), `settings.rs`
    (configuração JSON).
  - `crates/nexus-ui` — interface: `app.rs` (NexusApp), `theme.rs`,
    `icons.rs`, `ui/` (10 módulos), `main.rs` (binário `nexus`).
- Quebrada a circularidade settings ↔ theme via `theme_types` no core
  (ADR-0002): `ThemeMode` e `ACCENTS` (u32) mudaram para nexus-core;
  `settings.rs` re-exporta para compatibilidade.
- `main.rs` mudou de `app/src/` para `app/crates/nexus-ui/src/`.
- Dependências: nenhuma adicionada, removida ou atualizada.
- Validação: build, test (56/56), nextest (56/56), fmt, clippy (3 avisos
  pré-existentes), machete (limpo), deny (ok), doc — todos executados.
- Documentação: README, PRD.md (nota de stack real), REDESIGN_PLAN.md,
  ADR-0001, ADR-0002, docs/refactoring/ETAPA-3-relatorio-final.md.

### Ressalvas pendentes (não resolvidas na ETAPA 3)

- `NexusApp` não foi reduzido: continua com 2.379 linhas / 88 funções
  (subetapa 3.4 do plano adiada — ver ETAPA 4).
- UI (`app.rs`) ainda faz ~20 chamadas diretas de `std::fs`; a separação
  comportamental da persistência ficou para a ETAPA 4.
- Sem SQLite/FTS5/Yrs/Ropey/WebSocket/backend/auth/cloud/E2EE (proibidos
  nesta fase, SPEC-REFAC-001 §5).

## [2026-11-18] ETAPA 2 — Estabilização (commit b4e471e)

- Baseline verificado: `cargo build`, `cargo test` (56/56), `cargo fmt
  --check`, `cargo clippy` (3 avisos).
- Ferramentas de qualidade configuradas e documentadas: rustfmt, Clippy,
  cargo-nextest, cargo-machete, cargo-deny, cargo audit (via deny
  advisories), tracing (não adotado — sem necessidade concreta).
- Segurança/dependências: cargo-deny check verde (advisories, bans,
  licenses, sources); `license = "MIT"` adicionado aos manifests.
- `rust-toolchain.toml` (channel stable, rustfmt, clippy) e
  `app/.cargo/config.toml` (`target-feature=-crt-static`, exigido pelo
  dlopen de libX11/libwayland em musl).
- Docs: PRD.md/README corrigidos — stack real é Rust + egui/eframe +
  Markdown; Tauri/SQLite são alvo futuro, não implementado.
- Checkpoint Git antes da ETAPA 3.

## [2026-11-17] ETAPA 1 — Auditoria e diagnóstico (sem commits de código)

- Relatório técnico de auditoria entregue (leitura única, sem alterações).
- Mapeamento: ~10,6K linhas, crate único, NexusApp god-object de 2.379
  linhas; stack real = Rust + egui/eframe + Markdown + índice em memória
  (index.json); 56 testes; git: 2 commits iniciais, tree limpo.
- Identificados: docs desatualizados (PRD/PRODUCT descreviam Tauri/SQLite),
  circular settings↔theme, busca linear apesar de índice invertido,
  `sidebar.rs.bak` sem referência.
- Plano de execução adaptado à estrutura real; aprovação do usuário
  obtida para a ETAPA 2.

---

Formato: entradas por data de commit; sem números de versão semântica
(ainda não há release). Versão do pacote nos manifests: 0.1.0.
