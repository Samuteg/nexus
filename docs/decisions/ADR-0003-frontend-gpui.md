# ADR-0003 — Troca do frontend egui por GPUI (Rust, GPU, sem WebView)

**Data:** 2026-12-12
**Status:** Aceito — condicionado ao spike do editor (`docs/superpowers/plans/2026-12-12-spike-gpui-editor.md`)
**Etapa:** Decisão de stack de frontend

## Contexto

O app atual é Rust + egui/eframe puro (`nexus-ui`, ~19 mil linhas, das quais
~4,5 mil são o editor). O produto pede um frontend mais bonito e detalhado,
sem sacrificar desempenho (abertura rápida, RAM baixa, pacote pequeno) nem o
backend já testado (`nexus-core` + `nexus-storage`, 279 testes no workspace).

## Alternativas consideradas

1. **Tauri 2 + React/TypeScript** — melhor ecossistema e CodeMirror pronto,
   mas o custo é a WebView (WebKitGTK no Linux): ~180–350 MB de RAM em idle
   e abertura 2–5× mais lenta que o egui. **Descartado pelo usuário.**
2. **Slint + Rust** — declarativo (`.slint`), GPU, leve, design rápido;
   porém o `TextEdit` não tem texto rico: o editor Markdown (destaque,
   completion, tarefas clicáveis) viraria elemento customizado do zero.
3. **iced + Rust** — Elm-style, wgpu/tiny-skia, `text_editor` sobre
   cosmic-text já existe; design bonito custa mais código. Fica como
   **plano B** se o spike do GPUI falhar.
4. **Dioxus + Rust** — no desktop renderiza via WebView (Wry/WebKitGTK).
   Recoloca o custo descartado no item 1. **Descartado** para desktop
   nativo; só faria sentido numa futura versão web/mobile.
5. **GPUI + Rust** — framework do Zed: renderização em GPU, sistema de
   texto com shaping/runs estilizados e contrato completo de entrada de
   texto (`EntityInputHandler`: seleção, IME, clipboard, hit-testing).
   Não traz editor pronto nem widgets completos, mas traz o motor de
   texto mais capaz dos quatro para o coração do Nexus, que é o editor.

## Decisão

Opção 5. **GPUI** é a rota do novo frontend, em Rust, no mesmo processo
que `nexus-core`/`nexus-storage` (sem IPC). A decisão só se confirma se o
spike do editor passar nos portões definidos no plano do spike; se falhar,
a rota cai para o iced (item 3), sem troca de linguagem.

Princípios que acompanham a decisão:

- **Backend intocado:** `nexus-core` e `nexus-storage` não mudam de API
  nem de formato de dados (`.md`, `<vault>/.nexus/`, `settings.json`).
- **Extração antes da troca:** a camada `application/` (sessão de edição,
  sync/conflitos, completion) sai de `nexus-ui` para um serviço sem
  toolkit (`nexus-service`), consumido tanto pelo egui atual quanto pelo
  GPUI novo. Migração em ponte, tela a tela; o egui continua sendo o app
  entregue até a paridade.
- **Framework isolado:** todo uso de GPUI fica na casca nova; nenhum tipo
  do GPUI vaza para `nexus-service`. Versão pinada (GPUI ainda é
  pré-1.0, `gpui-pre`).

## Consequências

- O editor é reconstruído sobre o sistema de texto do GPUI (buffer,
  quebra de linhas, highlight, completion) — esforço estimado de
  6–12 semanas até a paridade P1, após o spike P0.
- Widgets além do básico dependem de `gpui-component` ou de construção
  própria; o design system atual (tokens em `theme.rs`) é portado, não
  recriado.
- Dois toolchains de UI coexistem durante a transição (egui + GPUI),
  com custo de build temporário, até o egui ser removido.
- Ganhos esperados vs. WebView: sem WebKitGTK no pacote, RAM/abertura
  próximas às do egui atual; vs. egui: texto de qualidade tipográfica
  superior e renderização GPU com animações.

## Riscos

- **API instável do GPUI** (pré-1.0): atualizações podem exigir
  refatoração. Mitigação: pin de versão + isolamento atrás de
  `nexus-service`.
- **IME/acessibilidade no Linux** (Wayland/X11) ainda maturando:
  é o primeiro item testado no spike.
- **Ecossistema pequeno** de componentes: telas complexas (grafo,
  palette) serão customizadas.
- **Editor virar escopo aberto:** contido pelos portões P0/P1 do spike;
  sem eles, não se migra a casca inteira.

## Referências

- ADR-0001 (workspace em 3 crates) e ADR-0002 (theme_types)
- `docs/product/PRD.md` §§1–2 (metas: abertura ≤ 2 s, nota P95 < 100 ms,
  busca 10k notas P95 < 200 ms)
- Plano do spike: `docs/superpowers/plans/2026-12-12-spike-gpui-editor.md`
