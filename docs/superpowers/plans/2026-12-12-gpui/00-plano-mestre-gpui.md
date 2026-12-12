# Plano mestre — Migração do frontend egui → GPUI

**Data:** 2026-12-12
**Status:** APROVADO E DESPACHADO em ondas (2026-12-12) — onda 1: F0+F1
**Decisão-mãe:** `docs/decisions/ADR-0003-frontend-gpui.md`
**Specs por agente (parte deste plano):**

- Backend: `spec-backend-nexus-service.md`
- Frontend: `spec-frontend-gpui-editor.md`
- QA: `spec-qa-spike-gpui.md`

> Este plano detalha e substitui, para fins de execução, o resumo em
> `docs/superpowers/plans/2026-12-12-spike-gpui-editor.md` (mesmas fases
> 0–2, agora com tarefas, contratos e portões por agente).

## 1. Objetivo

Trocar a camada de apresentação de egui (`nexus-ui`, ~19 mil linhas) pelo
GPUI (Rust, GPU, sem WebView), para obter visual refinado e texto de alta
qualidade **sem** trocar o motor: `nexus-core` (domínio) e
`nexus-storage` (persistência) permanecem intactos, assim como os formatos
de dados (`.md`, `<vault>/.nexus/`, `settings.json`).

## 2. Não-objetivos

- Reescrever `nexus-core`/`nexus-storage` ou mudar qualquer formato em disco.
- Migrar a casca inteira antes de provar o editor (o editor é o risco).
- Adotar Tauri, Dioxus ou qualquer WebView (descartados no ADR-0003).
- Remover o egui antes da paridade P1 aprovada pelo QA.
- Adotar `gpui-component` sem avaliação registrada na spec de Frontend.

## 3. Estado atual (medido em 2026-12-12)

| Item | Valor |
|---|---|
| Workspace | `app/` — `nexus-core`, `nexus-storage`, `nexus-ui` (binário `nexus`) |
| Linhas em `nexus-ui` | 19.017 (maiores: `app.rs` 4.478, `ui/editor.rs` 2.438, `ui/sidebar.rs` 1.807, `ui/graph.rs` 1.118, `ui/code_highlight.rs` 1.010) |
| Camada `application/` já extraída de `app.rs` | `editor.rs` (ReaderCache), `editor/{session,completion,sync}.rs`, `use_cases/resolve_conflict.rs`; `services/` está vazio de propósito |
| Coordenação ainda em `app.rs` | Ciclo de vida do vault/índice, abas, salvamento (`SaveWorker`), busca, conflito externo, recovery, tasks, comandos |
| Testes | 279 no workspace (~143 em `nexus-ui`) |
| Binário/pacote atuais | 17 MB / tarball 6,9 MB |

## 4. Fases

```mermaid
flowchart LR
    F0["F0 Baseline<br/>ativos e medições"] --> F1["F1 Backend<br/>nexus-service"]
    F1 --> F2["F2 Spike do editor<br/>GPUI P0"]
    F2 --> G1{"G1 Portões do spike<br/>passaram?"}
    G1 -- não --> FB["Fallback: iced<br/>repetir F2"]
    G1 -- sim --> F3["F3 Casca P0<br/>Welcome + workspace mínimo"]
    F3 --> F4["F4 Paridade P1<br/>sidebar, busca, grafo, palette, temas"]
    F4 --> G2{"G2 Paridade aprovada<br/>pelo QA?"}
    G2 -- sim --> F5["F5 Corte<br/>remover egui + pacote"]
    F5 --> F6["F6 Encerramento<br/>docs, CHANGELOG, ADR de fechamento"]
```

### F0 — Baseline (Backend + QA, ~2–3 dias)

- Registrar neste plano: resultado limpo dos 4 gates atuais
  (`cargo fmt --check`, `build --locked`, `test --locked`, `clippy -D warnings`),
  contagem de testes por crate, tamanho do binário.
- Medir no egui atual: abertura a frio e RSS em idle (`/usr/bin/time -v`
  com `--screenshot`), para comparação honesta com o GPUI.
- Congelar fixtures: vault pequeno versionado para testes e gerador
  determinístico de nota grande (5 MB) para o spike.

**Portão F0:** baseline registrado; sem ele, nenhuma medição posterior vale.

### F1 — Extração do `nexus-service` (Backend, ~1–2 semanas)

Conforme a spec do Backend. Entrega a camada sem toolkit consumida pelo
egui atual e pelo shell GPUI do spike.

**Portão F1 (= G0):** 279 testes verdes (nenhum removido), egui
comportamentalmente idêntico, `nexus-service` sem dependência de
egui/GPUI/GUI qualquer.

### F2 — Spike do editor GPUI P0 (Frontend + QA, ~1–2 semanas)

Conforme as specs de Frontend e QA. Escopo: janela única com editor
multilinha (wrap, destaque Markdown, IME, completion de `[[link]]`) sobre
o `nexus-service`. Sem casca, sem design system além dos tokens portados.

**Portão G1 (todos obrigatórios):**

- [ ] Digitação/scroll sem travamento em nota de 5 MB (nenhum frame > 50 ms ao digitar, registrado).
- [ ] IME funcional em Wayland **e** X11.
- [ ] Abertura a frio ≤ 2 s e RSS em idle ≤ 150 MB.
- [ ] Destaque + completion funcionando sobre o serviço extraído.
- [ ] Suíte de backend continua com 279 testes verdes.

**Falhou em G1:** plano B do ADR-0003 — repetir F2 em iced, reusando
`nexus-service`. Não insistir no GPUI “empurrando com a barriga”.

### F3 — Casca P0 (Frontend, ~2–4 semanas, só após G1)

Welcome, workspace mínimo (sidebar de arquivos, abas, leitura/edição),
tokens visuais portados de `theme.rs`, screenshot smoke equivalente ao
`--screenshot` atual.

### F4 — Paridade P1 (Frontend + QA, ~4–8 semanas)

Sidebar completa (busca/tags/favoritos/tarefas/outline), grafo, palette
de comandos, painel direito (propriedades/backlinks), settings e temas,
conflito/recovery na UI, acessibilidade básica.

**Portão G2:** checklist de paridade tela a tela contra o egui, item a
item, aprovado pelo QA com evidência. Máximo de 2 loops de reprovação por
tarefa (protocolo do time); no 3º, o CTO assume a revisão técnica.

### F5 — Corte (Backend+Frontend+QA, ~1 semana)

Remover `nexus-ui`/egui do workspace, atualizar `tools/package-linux.sh`,
CI (remover deps X11/GL do egui **somente se** o GPUI não exigir; conferir
deps Wayland/X11 do GPUI), empacotamento validado em ambiente limpo.

### F6 — Encerramento (CTO)

Atualizar `README.md`, `docs/architecture.md`, PRD (status da stack),
`CHANGELOG.md`, e gravar ADR de fechamento (ou adendo ao ADR-0003).

## 5. Responsabilidades

| Fase | Backend | Frontend | QA | CTO |
|---|---|---|---|---|
| F0 | gates + contagens | — | medições egui | congela baseline |
| F1 | `nexus-service` | consome contrato | regressão 279 testes | revisa contrato público |
| F2 | suporte ao contrato | editor GPUI P0 | portões G1 com evidência | decide G1 |
| F3–F4 | ajustes de contrato | casca + paridade | paridade tela a tela | destrava loop > 2 |
| F5–F6 | pacote/CI | remove egui | smoke em ambiente limpo | fecha e documenta |

## 6. Estratégia de trabalho

- Uma branch por fase (`gpui/f0-baseline`, `gpui/f1-service`,
  `gpui/f2-spike`, …), commits pequenos e verdes a cada tarefa.
- F1 e o preparo do shell em F2 podem andar em paralelo **somente** com o
  contrato da spec do Backend congelado; sem contrato, ninguém começa.
- Nenhuma fase começa com a anterior vermelha. “Vermelha” = qualquer gate
  do workspace falhando ou teste removido para fazer passar.

## 7. Riscos e mitigações

| Risco | Mitigação |
|---|---|
| API do GPUI muda (pré-1.0) | Pin de versão/revisão; GPUI confinado à casca; nada vaza para `nexus-service` |
| IME no Linux (Wayland/X11) | Primeiro item do spike; portão explícito em G1 |
| Editor virar escopo aberto | P0/P1 fechados nas specs; casca só depois de G1 |
| Regressão silenciosa na extração | F0 baseline + suíte completa a cada tarefa; proibido remover teste |
| Dois frontends por tempo demais | G2 com prazo de remoção do egui; F5 é fase com dono, não “um dia” |
| Empacotamento GPUI no Linux | F5 exige instalação limpa validada (Wayland e X11) antes do corte |

## 8. Definição de pronto (global)

- [ ] Gates do workspace verdes no commit final de cada fase (fmt, build, test, clippy), com saída registrada.
- [ ] Nenhum formato de dados alterado; vault do egui abre no GPUI sem conversão.
- [ ] Metas do PRD medidas: abertura ≤ 2 s, nota P95 < 100 ms, busca 10k P95 < 200 ms.
- [ ] ADR-0003 fechado com adendo; `architecture.md`/README/CHANGELOG atualizados.
- [ ] egui removido **somente** após G2 aprovado pelo QA.
