# Spike GPUI — editor P0 (portão do ADR-0003)

> **Atualizado em 2026-12-12:** o detalhamento executável deste spike
> (fases, tarefas por agente e portões G0/G1) está em
> `2026-12-12-gpui/00-plano-mestre-gpui.md` e nas specs por agente ao lado
> dele. Este arquivo fica como resumo original da decisão.

**Data:** 2026-12-12
**Decisão-mãe:** `docs/decisions/ADR-0003-frontend-gpui.md`
**Duração-alvo:** 1–2 semanas (1 dev). Resultado esperado: **sim/não com
números**, não um app paralelo.

## Objetivo

Provar que um editor Markdown utilizável cabe no GPUI sobre o backend
atual, medindo o que decide o custo. Shell bonita **não** é objetivo
deste spike.

## Escopo

### Entra

- Nota `.md` multilinha com quebra de linha (wrap), scroll suave e
  seleção por mouse/teclado.
- Destaque de sintaxe Markdown reaproveitando a lógica de
  `code_highlight.rs` (portar a regra, não a renderização egui).
- Entrada de texto real: digitar, colar, IME/composição (pt-BR e um CJK),
  atalhos de edição (undo/redo, início/fim de linha).
- Completion mínima de `[[link]]` reaproveitando `application/editor/completion.rs`.
- Tarefas `- [ ]` clicáveis apenas se sobrar folga após o núcleo acima.
- Latência de digitação e scroll em nota grande (≥ 5 MB / ≥ 100k linhas
  sintéticas) medida e registrada.

### Não entra

- Workspace completo (sidebar, grafo, palette, temas, settings).
- Qualquer mudança em `nexus-core`/`nexus-storage` ou no formato de dados.
- Substituir o binário egui entregue.

## Pré-requisito (Backend)

Extrair a camada de aplicação de `nexus-ui` para `nexus-service` (sem
dependência de toolkit): sessão de edição, sync/salvamento e completion.
O egui atual passa a consumir esse serviço sem mudança de comportamento.

Critério: `cargo test --workspace --locked` verde, mesmos 279 testes,
`cargo clippy --workspace --all-targets -- -D warnings` limpo.

## Tarefas

### Backend (Dev Backend)

1. Criar `nexus-service` e mover `application/editor/*` + casos de uso
   de `nexus-ui`, mantendo tipos públicos estáveis (texto, seleção,
   estado de salvamento, conflitos).
2. Adaptar `nexus-ui` (egui) para consumir `nexus-service`.
3. Publicar o contrato interno usado pelo spike: abrir nota → texto +
   highlights; aplicar edição → novo texto/highlights; completion → itens.

### Frontend (Dev Frontend)

1. Nova casca mínima GPUI (janela única, sem design system ainda):
   pinar a versão do GPUI no `Cargo.toml` do novo shell.
2. Implementar o editor P0 sobre `EntityInputHandler` + runs estilizados
   do GPUI, consumindo `nexus-service`.
3. Medir: abertura a frio, RAM em idle, FPS/latência de digitação e
   scroll na nota grande. Registrar em tabela neste documento.

### QA

1. Roteiro manual no spike: digitar, colar texto grande, IME, undo/redo,
   abrir nota de 5 MB, trocar de janela (Wayland **e** X11).
2. Regressão do backend: suíte completa verde após a extração.
3. Conferir os portões abaixo e registrar aprovado/reprovado com evidência
   (comando executado + saída).

## Portões (todos obrigatórios para confirmar o ADR-0003)

- [ ] Digitação sem travamento perceptível em nota de 5 MB (sem frame
      > 50 ms ao digitar/scroll, medido).
- [ ] IME funcional nos dois backends (Wayland e X11).
- [ ] Destaque Markdown e completion de `[[link]]` funcionando sobre o
      serviço extraído.
- [ ] Abertura a frio ≤ 2 s e RAM em idle ≤ 150 MB (metas do PRD com folga).
- [ ] Backend intacto: 279 testes verdes, nenhum formato de dado alterado.

## Desfecho

- **Passou:** GPUI vira a rota oficial. Próximo passo é o plano de
  paridade P1 (shell completa, grafo, palette, temas) em ADR próprio.
- **Falhou em editor/IME:** plano B é iced (ADR-0003, alternativa 3),
  repetindo este mesmo spike. A extração para `nexus-service` é
  reaproveitada nos dois casos — nunca é desperdício.

## Fora do spike, registrado para depois

- Avaliação de `gpui-component` vs. widgets próprios.
- Empacotamento Linux do binário GPUI no `tools/package-linux.sh`.
- Remoção do egui (só após paridade P1 aprovada pelo QA).
