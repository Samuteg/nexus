# Spec — QA: validação do backend F1 e do spike GPUI (portões G0/G1)

**Data:** 2026-12-12
**Status:** DESPACHADA em 2026-12-12 (onda 1: F0; G0 após o Backend)
**Papel:** QA
**Fases do plano:** F0 (baseline), F1 (portão G0), F2 (portão G1);
F4 terá spec própria de paridade antes de começar

## 1. Contexto

Nenhuma entrega fecha sem QA (protocolo do time). Nesta migração o QA tem
dois trabalhos distintos: **proteger o backend durante a extração (F1)**
e **julgar o spike do editor (F2)** com números, não com impressão.

## 2. Escopo

### 2.1. F0 — Baseline (antes de qualquer código)

- [ ] Rodar e registrar saída+exit dos 4 gates no estado atual:
      `cargo fmt --all -- --check`, `cargo build --workspace --locked`,
      `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings` (em `app/`).
- [ ] Registrar contagem de testes por crate (esperado: 279 no total).
- [ ] Medir o egui atual: abertura a frio e RSS em idle
      (`/usr/bin/time -v cargo run --release -- --screenshot …` ou
      equivalente documentado), registrando máquina, sessão
      (Wayland/X11) e comando exato.
- [ ] Produzir fixture de nota grande: gerador determinístico (seed
      fixa) criando nota ≥ 5 MB / ≥ 100k linhas com Markdown variado
      (títulos, listas, tarefas, links, código). Guardar o gerador,
      não só o arquivo.

### 2.2. F1 — Regressão da extração do `nexus-service` (portão G0)

- [ ] Suíte completa verde após **cada** tarefa B3–B7 do Backend (não só no fim).
- [ ] Contagem de testes ≥ 279 e nenhum teste removido/renomeado para
      “fazer passar” (conferir diff de testes no PR).
- [ ] Nenhum arquivo de `nexus-core`/`nexus-storage` alterado (diff dos
      dois diretórios = vazio, exceto eventual `Cargo.toml` do workspace).
- [ ] Teste manual de fumaça no egui: abrir vault de exemplo, editar
      nota, salvar, reiniciar e conferir persistência; editar com o
      arquivo mudando no disco (conflito) e conferir que nada se perde.
- [ ] Evidência anexada: comandos, exit codes, contagens.

### 2.3. F2 — Julgamento do spike GPUI (portão G1)

Matriz mínima, executada em **Wayland e X11** (registrar sessão de cada run):

| ID | Caso | Passa se |
|---|---|---|
| Q-E01 | Digitar texto comum + acentos pt-BR por 2 min | sem perda, sem congelar, cursor correto |
| Q-E02 | Colar nota de 5 MB no editor | abre e vira editável sem congelamento > 2 s |
| Q-E03 | Rolar/digitar do início ao fim da nota grande | nenhum frame > 50 ms no log de métricas |
| Q-E04 | IME CJK (composição, confirmar, cancelar) | candidato correto, Esc cancela sem resíduo |
| Q-E05 | Seleção: mouse, duplo clique, Shift+setas, Ctrl+Home/End | seleção cobre o esperado, sem off-by-one |
| Q-E06 | Undo/redo após sequências de edição e colagem | volta exatamente ao estado anterior |
| Q-E07 | Destaque Markdown (título, negrito, itálico, código, link, tarefa) | cada trecho com o estilo do token correspondente |
| Q-E08 | Completion `[[`: abrir, navegar ↑/↓, Enter, Esc | insere o item certo; Esc fecha sem apagar texto |
| Q-E09 | Tarefa clicável `- [ ]` ↔ `- [x]` (se F-07 entregue) | alterna e persiste após salvar pelo serviço |
| Q-E10 | Troca de foco de/para outra janela no meio da composição IME | composição não quebra nem duplica |
| Q-E11 | Nota vazia, nota de 1 linha, linha de 10 mil caracteres | sem panic, wrap e scroll corretos |
| Q-E12 | Abertura a frio + RSS em idle do binário do spike | ≤ 2 s e ≤ 150 MB (3 corridas, mediana) |

## 3. Evidência obrigatória (formato)

Cada reprovação/aprovação de portão inclui, em tabela neste diretório
(`evidencias/g1-<data>.md`):

1. Comando exato executado e exit code/output relevante.
2. Ambiente: máquina, sessão (`WAYLAND_DISPLAY` presente/ausente),
   commit testado (`git rev-parse --short HEAD`).
3. Para métricas: número de corridas, valores brutos, mediana.
4. Passos de reprodução de qualquer bug, com severidade:
   **bloqueante** (perda de texto, crash, portão numérico falho),
   **maior** (função quebrada sem perda), **menor** (cosmético).

Relato sem evidência = “não verificado”, e portão não fecha.

## 4. Regras de reprovação

- Perda ou corrupção de texto, panic, ou portão numérico estourado
  (Q-E03/E12) → **reprovação automática**, volta ao responsável.
- Máximo de **2 loops** de reprovação por tarefa; persistiu, o CTO
  assume a revisão técnica para destravar (protocolo do time).
- Bug bloqueante novo descoberto no spike mas **pré-existente no egui**:
  registrar, não bloquear G1 por ele — exceto se for perda de dados.

## 5. Critérios de aceite desta spec

- [ ] Baseline F0 registrado com comandos e saídas (arquivo em `evidencias/`).
- [ ] G0 assinado: 279+ testes, diff de core/storage vazio, fumaça manual ok.
- [ ] G1 julgado caso a caso (Q-E01..E12) nos dois backends gráficos, com evidência anexada.
- [ ] Veredito escrito: GPUI confirmado **ou** fallback para iced recomendado, com o caso/portão que decidiu.
- [ ] Nenhum gate encerrado por relato verbal: tudo com comando + saída.

## 6. Fora desta spec

- Paridade visual P1 (F4) — spec de QA própria antes de F4 começar.
- Testes automatizados de UI do GPUI além do log de métricas — avaliar
  após o spike; não inventar framework de teste de tela agora.
- Empacotamento final — entra em F5 com esta spec sendo estendida.
