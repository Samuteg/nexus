# Spec — Frontend: shell GPUI e editor P0 (spike do ADR-0003)

**Data:** 2026-12-12
**Status:** DESPACHADA em 2026-12-12 (onda 1: preparação; implementação F2 após o portão G0)
**Papel:** Dev Frontend
**Fases do plano:** F2 (spike) e, após o portão G1, F3/F4
**Depende de:** contrato público do `nexus-service`
(spec-backend-nexus-service.md §3) — **congelado antes de começar**

## 1. Contexto

O novo frontend é GPUI em Rust (ADR-0003): GPU, sem WebView, no mesmo
processo que `nexus-core`/`nexus-storage` via `nexus-service`. O editor
atual em egui (`ui/editor.rs` 2.438 linhas + camada `application/editor`)
é a referência de comportamento; o do GPUI é reconstrução sobre o sistema
de texto do framework (shaping, runs estilizados, `EntityInputHandler`).

Este documento cobre primeiro o **spike P0 (F2)**. F3/F4 estão delineados
no §7 para não virar surpresa depois do portão.

## 2. Escopo do spike (F2)

### 2.1. Criar

Nova crate no workspace, nome de pacote `nexus-gpui`, binário de spike:

```text
crates/nexus-gpui/
├── Cargo.toml          # gpui pinado (ver §5), nexus-service, nexus-core
└── src/
    ├── main.rs         # janela única do spike, sem casca decorativa
    ├── theme.rs        # tokens portados de nexus-ui/src/theme.rs
    └── editor/
        ├── mod.rs      # view do editor (elemento/entidade)
        ├── buffer.rs   # texto + operações de edição/seleção
        ├── layout.rs   # quebra de linhas, hit-testing, scroll
        ├── highlight.rs# HighlightSpan (§3 backend) → runs GPUI
        └── completion.rs # popup de [[link]]/tags sobre o serviço
```

### 2.2. Comportamento exigido (editor P0)

| ID | Requisito |
|---|---|
| F-01 | Abrir `.md`, multilinha, **wrap** de linha, scroll vertical suave; cursor visível após cada operação |
| F-02 | Seleção por mouse (clique, arrasto, duplo clique em palavra) e por teclado (Shift+setas, Home/End, Ctrl+setas por palavra) |
| F-03 | Digitar, colar (texto e texto grande), apagar seleções, undo/redo |
| F-04 | **IME/composição** via `EntityInputHandler` (pt-BR latin e ao menos um CJK), em Wayland e X11 |
| F-05 | Destaque Markdown (títulos, **negrito**, *itálico*, código, links, listas, tarefas) vindo de `EditorService::highlights` |
| F-06 | Completion ao digitar `[[`: popup com itens do serviço, ↑/↓ + Enter/Esc, sem roubar foco do texto |
| F-07 | Tarefas `- [ ]` clicáveis alternando estado (somente se F-01..F-06 estiverem verdes) |
| F-08 | Nota grande (≥ 5 MB / ≥ 100k linhas sintéticas): digitar e rolar sem congelamento (medição no §4) |

### 2.3. NÃO tocar

- `nexus-service`, `nexus-core`, `nexus-storage`: consumir apenas a API
  pública (§3). Achou falta/defeito no contrato? Registra e volta ao CTO —
  não abre buraco na camada do Backend.
- O app egui (`nexus-ui`): continua sendo o produto entregue.
- Formatos de dados, `SaveWorker`, regras de conflito: são do serviço.

## 3. Contrato consumido (Backend → Frontend)

Somente a fronteira da spec do Backend: `open_note`, `apply_edit`,
`completion`, `highlights`, eventos via `poll_events`. Tradução única e
explícita no adapter do editor:

- `HighlightSpan { range: Range<usize> (bytes), style }` → runs
  estilizados do GPUI (cor/peso/itálico/mono vindos dos tokens).
- Ranges de edição retornados por `apply_edit` invalidam apenas os
  trechos de layout/highlight afetados — proibido relayout da nota
  inteira por tecla (é ele que reprova o portão de performance).

## 4. Decisões técnicas do spike (registrar na implementação)

1. **Buffer de texto:** avaliar `ropey` vs. `String` com edição por
   range. Critério único: F-08 verde sem congelamento nem perda de
   byte. A escolha e o motivo ficam registrados no `buffer.rs`.
2. **Quebra de linhas:** cache por linha lógica (digest da linha +
   largura), no espírito do `ReaderCache` atual; invalidar só a linha
   editada e seguintes quando necessário.
3. **Versão do GPUI:** pinar revisão exata (`rev = "…"`) no spike, com
   data da pinagem anotada no `Cargo.toml`. `gpui-pre` muda rápido;
   “versão flutuante” não é aceita nem no spike.
4. **`gpui-component`:** avaliar para o popup de completion e futuros
   widgets; adotar só com registro do porquê (manutenção, licença, peso).
   O editor em si é construção própria sobre o GPUI — não delegar.
5. **Métricas:** atrás de `NEXUS_GPUI_METRICS=1`, registrar tempos de
   frame/edição em stderr (formato simples, sem dependência nova de
   tracing). É a evidência do portão G1.

## 5. Design (tokens, não telas)

Portar de `nexus-ui/src/theme.rs` para `nexus-gpui/src/theme.rs` os
**valores** (não os tipos egui): paletas clara/escura, acentos, escala de
espaçamento (múltiplos de 4), raios e fontes (famílias embarcadas em
`nexus-ui/assets/fonts` são a referência). No spike, só o mínimo para o
editor ser legível nos dois temas; o refinamento visual é F3.

## 6. Critérios de aceite do spike (portão G1, junto ao QA)

- [ ] F-01..F-06 verdes em Wayland **e** X11 (evidência na spec do QA); F-07/F-08 conforme §2.2.
- [ ] Frame de digitação/scroll ≤ 50 ms em nota de 5 MB (log de métricas anexado).
- [ ] Abertura a frio ≤ 2 s; RSS em idle ≤ 150 MB (medição descrita pelo QA).
- [ ] `cargo clippy -p nexus-gpui -- -D warnings` e `cargo fmt --check` limpos.
- [ ] Nenhum tipo de GPUI vazando para `nexus-service` (diff + `cargo tree -p nexus-service` sem gpui).

## 7. Depois do spike (F3/F4, delineamento)

- **F3:** Welcome, workspace mínimo (sidebar de arquivos, abas,
  leitura/edição), screenshot smoke substituindo `--screenshot`.
- **F4:** paridade P1 completa — sidebar (busca/tags/favoritos/tarefas/
  outline), grafo como elemento customizado GPUI, palette de comandos,
  painel direito, settings/temas, conflito/recovery na UI.
- Estimativa registrada no plano mestre: F3 2–4 semanas, F4 4–8 semanas
  (1 dev). Reestimar após o spike com o custo real do editor medido —
  não antes.

## 8. Riscos próprios do Frontend

- IME no Wayland é o suspeito nº 1 de reprovação; testar **primeiro**,
  não na véspera do portão.
- Popup de completion roubando foco/IME: F-06 inclui teste explícito.
- Layout ingênuo (relayout total) passa em nota pequena e morre em F-08:
  medir com a nota grande desde a primeira semana.
