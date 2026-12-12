# Spec — Backend: crate `nexus-service` (extração da camada de aplicação)

**Data:** 2026-12-12
**Status:** DESPACHADA em 2026-12-12 (onda 1: F0 + F1)
**Papel:** Dev Backend
**Fase do plano:** F1 (plano mestre `00-plano-mestre-gpui.md`), com
suporte ao spike F2
**Decisão-mãe:** ADR-0003

## 1. Contexto

Hoje `nexus-ui` mistura três coisas: widgets egui, coordenação do
workspace (em `app.rs`, 4.478 linhas) e uma camada `application/` já
parcialmente extraída (`editor.rs`, `editor/{session,completion,sync}.rs`,
`use_cases/resolve_conflict.rs`). A pasta `application/services/` está
vazia de propósito: os serviços antigos nunca foram usados porque o
`NexusApp` fala direto com `nexus-storage`.

Para o GPUI (ADR-0003) e para qualquer frontend futuro, essa coordenação
precisa existir **sem toolkit**: nasce a crate `nexus-service`.

## 2. Escopo exato

### 2.1. Criar / mover

| Ação | Origem | Destino |
|---|---|---|
| Mover | `nexus-ui/src/application/editor.rs` (ReaderCache + `domain`) | `nexus-service/src/editor_cache.rs` |
| Mover | `application/editor/session.rs` (`EditSession`, `ConflictContext`, sync de cursor) | `nexus-service/src/editor_session.rs` |
| Mover | `application/editor/completion.rs` (`CompletionState`) | `nexus-service/src/completion.rs` |
| Mover | `application/editor/sync.rs` (`detect_conflicts`) | `nexus-service/src/editor_sync.rs` |
| Mover | `application/use_cases/resolve_conflict.rs` | `nexus-service/src/conflict.rs` |
| Criar | — | `nexus-service/src/lib.rs` (fronteira pública, ver §4) |
| Criar | — | `nexus-service/src/events.rs` (eventos, ver §4.3) |

Movimentação é **mudança de endereço, não de comportamento**: mesmos
tipos, mesmas regras, mesmos testes junto (os testes moram nos módulos de
origem e migram com eles).

### 2.2. Adaptar (consumidor atual)

- `nexus-ui`: passa a importar a camada de `nexus-service`;
  `application/` vira re-export temporário ou é removida de uma vez
  (registrar a escolha no PR). **Nenhum widget muda visualmente.**
- `app/Cargo.toml`: registrar a nova crate no workspace.

### 2.3. NÃO tocar

- `nexus-core/**` e `nexus-storage/**`: nenhuma mudança de API pública,
  de formato em disco ou de comportamento.
- Renderização egui (`nexus-ui/src/ui/**`, `theme.rs`, `icons.rs`):
  só troca de imports, se necessário.
- `app.rs`: **fora** de escopo nesta fase, exceto a troca de imports
  decorrente da mudança. Fatiar o `NexusApp` é trabalho posterior (F4),
  não deste spike — ele exigiria redistribuir ~80 métodos e é exatamente
  o tipo de refatoração ampla e não testável que o projeto já adiou uma
  vez (ver plano de modularização, §3.4).

## 3. Contrato (fronteira pública do `nexus-service`)

Assinaturas-alvo (nomes finais podem ajustar na implementação, sem mudar
responsabilidades):

### 3.1. Editor

```rust
pub struct EditorService { /* cache + estado por nota */ }

impl EditorService {
    pub fn open_note(&mut self, rel: &str, text: String) -> EditSession;
    pub fn apply_edit(&mut self, session: &mut EditSession,
                      range: Range<usize>, replacement: &str) -> EditOutcome;
    pub fn completion(&mut self, session: &EditSession,
                      cursor: usize) -> Vec<CompletionItem>;
    pub fn highlights(&mut self, session: &EditSession) -> Rc<Vec<HighlightSpan>>;
}
```

- `EditOutcome`: novo texto (ou delta), ranges invalidados de highlight,
  estado do completion após a edição.
- `HighlightSpan`: range em **bytes do texto-fonte** + estilo
  (`InlineStyle`/tokens próprios de `nexus-core::markdown`), sem nenhum
  tipo de egui/GPUI.
- O cache de destaques reutiliza a estratégia de `ReaderCache`
  (digest do texto + fragmento): highlight é recomputado por trecho
  alterado, nunca relendo a nota inteira a cada tecla.

### 3.2. Salvamento e conflito (sobre o que já existe)

- Reexportar/usar os tipos atuais: `EditSession` (working/saved/pending,
  recovery draft), `detect_conflicts`, `ConflictResolver`/
  `ResolutionChoice`/`ResolutionResult`.
- Regra inegociável: salvar sempre apresenta base conhecida
  (saved_text + mtime); conflito externo nunca é sobrescrito em silêncio
  — comportamento atual de `detect_conflicts` é a especificação.

### 3.3. Eventos (polling, como o app atual)

O app egui hoje faz polling dirigido por frame (`poll_index`,
`poll_saves`, `tick`). O serviço expõe o equivalente sem framework:

```rust
pub enum ServiceEvent {
    IndexUpdated,
    SaveFinished { rel: String, outcome: SaveOutcome },
    ExternalChangeDetected { rel: String },
    ConflictDetected { rel: String },
}
impl EditorService { pub fn poll_events(&mut self) -> Vec<ServiceEvent> }
```

Sem callback obrigatório, sem canal obrigatório: quem chama decide
(egui faz polling no frame; GPUI faz no `notify`).

## 4. Tarefas

- [ ] B1. Baseline: registrar gates verdes e contagem de testes (F0) **antes** de mover qualquer arquivo.
- [ ] B2. Criar a crate `nexus-service` vazia (`lib.rs` + `Cargo.toml`), adicionada ao workspace, **sem consumidores**. Build verde.
- [ ] B3. Mover `editor.rs` (ReaderCache) com seus testes; `nexus-ui` reexporta/adapta. Testes verdes.
- [ ] B4. Mover `session.rs` + `completion.rs` com testes. Verdes.
- [ ] B5. Mover `sync.rs` + `resolve_conflict.rs` com testes. Verdes.
- [ ] B6. Publicar a fronteira pública (§3), incluindo `highlights()` sobre o ReaderCache e `poll_events` mínimo (pode começar retornando eventos já gerados pelas chamadas síncronas).
- [ ] B7. Remover `application/` de `nexus-ui` (ou deixar re-export fino documentado), atualizar imports, rodar gates completos.
- [ ] B8. Documentar no `lib.rs` da crate: responsabilidades, o que **não** é papel dela (widgets, temas, atalhos), e como um frontend consome (§3).

Ordem importa: B3–B5 em commits separados, cada um com a suíte verde.
Nunca mover dois subsistemas no mesmo commit sem testes intermediários.

## 5. Critérios de aceite

- [ ] `cargo test --workspace --locked` verde com **≥ 279 testes** (nenhum removido; mover teste junto mantém a contagem).
- [ ] `cargo fmt --all -- --check`, `cargo build --workspace --locked` e `cargo clippy --workspace --all-targets --locked -- -D warnings` verdes.
- [ ] Zero dependência de GUI: `grep -R "egui\|gpui\|eframe" crates/nexus-service/src` vazio (doc comentário explicando a fronteira é permitido, código não).
- [ ] Comportamento do egui idêntico: suíte de `nexus-ui` sem alteração de expectativas; screenshot `--screenshot` continua gerando imagem.
- [ ] Nenhuma mudança em `nexus-core`/`nexus-storage` nem em arquivos de dados (diff de formatos = vazio).
- [ ] Relatório do Backend ao QA: comandos executados + exit codes e contagens (evidência, não relato).

## 6. Fora desta spec (registrado, não esquecer)

- Fatiamento do `NexusApp` (vault/índice/busca/tasks vivem lá) — F4.
- Serviços de busca/grafo expostos ao GPUI — F3/F4, sobre esta base.
- Qualquer decisão de GPUI (versão, widgets) — spec do Frontend.
