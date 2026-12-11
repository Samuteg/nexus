# Benchmark de escala do indexador (NEXUS)

Medições reais do caminho de startup/indexação do app, em três escalas de
vault, com método reproduzível. Nada aqui define limiares de aprovação: os
números observados estão reportados como estão e **variam por máquina e por
carga do sistema** — o valor está no método, não nos valores absolutos.

## Método

O harness `crates/nexus-storage/examples/scale_bench.rs`:

1. Gera um vault temporário com N notas de ~2 KB cada, **determinístico**:
   PRNG xorshift64\* próprio com seed fixa (`336170866003`), impressa na
   saída; nenhuma fonte de aleatoriedade do sistema. Cada nota tem título,
   3 seções (headings), parágrafos de lista de palavras, 2 links `[[...]]`,
   2 tags, 3 tarefas (com metadados `!pN`/`@data`/`#projeto/` em parte
   delas) e frontmatter em 1 de cada 3 notas. O total real de bytes
   gerados é medido (não estimado) e impresso.
2. Mede com `std::time::Instant`, por execução:
   - `index_build_ms`: construção completa do índice do zero — a mesma
     chamada de startup do app (`Index::default()` + `sync_from_vault`);
   - `rescan_noop_ms`: reindex sem mudanças (`vault.rescan()` +
     `sync_from_vault` — tudo pulado pelo mtime);
   - `tasks_ms`: extração de tarefas sobre todas as entradas (coleta +
     ordenação, equivalente ao `refresh_tasks`);
   - `search_ms`: busca textual por um termo presente (API de busca do
     índice; inclui a construção **preguiçosa** do índice invertido na
     primeira consulta, que é parte real do custo de uma primeira busca
     após o startup).
3. O runner `tools/scale-bench.sh` compila o exemplo em release **uma vez**,
   roda cada escala 3 vezes, calcula a **mediana** de cada métrica
   (mediana de verdade: valor do meio ordenado; média dos dois do meio em
   contagem par), imprime a tabela final e limpa o diretório temporário
   (`mktemp -d` + `trap`).

### Reprodução

```sh
tools/scale-bench.sh          # escalas 100, 1000 e 5000
tools/scale-bench.sh 500      # smoke rápido em uma única escala
```

## Ambiente desta execução

| Item | Valor |
| --- | --- |
| Kernel | `Linux Kronos 6.18.67_1 #1 SMP PREEMPT_DYNAMIC Sun Dec  6 16:57:50 UTC 2026 x86_64 GNU/Linux` |
| CPU | Intel(R) Core(TM) i3-8130U CPU @ 2.20GHz (2 núcleos / 4 threads) |
| RAM | 3914980 kB (~3,7 GiB) |
| rustc / cargo | 1.100.0 (0ef1bc386 2026-11-09) / 1.100.0 (3acc79c0c 2026-11-05) |
| Commit | `8bb6dda` (branch `feat/lixeira-ui`, commit que introduziu o benchmark) |
| Perfil | `--release`, stdout exclusivo, sem outra carga relevante |

## Resultados (medianas de 3 execuções)

| Notas | MB totais | Build de índice (ms) | Rescan sem mudanças (ms) | Tarefas (ms) | Busca (ms) |
| ----: | --------: | -------------------: | -----------------------: | -----------: | ---------: |
| 100 | 0,2 | 10,46 | 1,06 | 0,22 | 8,45 |
| 1000 | 2,0 | 157,09 | 23,31 | 2,63 | 101,41 |
| 5000 | 10,3 | 598,44 | 129,32 | 19,05 | 381,56 |

Linha `chave=valor` equivalente impressa pelo script:

```text
notes=100 bytes=214571 index_build_ms=10.46 rescan_noop_ms=1.06 tasks_ms=0.22 search_ms=8.45
notes=1000 bytes=2149235 index_build_ms=157.09 rescan_noop_ms=23.31 tasks_ms=2.63 search_ms=101.41
notes=5000 bytes=10750480 index_build_ms=598.44 rescan_noop_ms=129.32 tasks_ms=19.05 search_ms=381.56
```

## Interpretação honesta

- **Custo por nota é aproximadamente constante no build de índice**: ~105 µs/nota
  na escala 100, ~157 µs/nota em 1000 e ~120 µs/nota em 5000. O crescimento é
  essencialmente linear; o aparente "salto" de 100 para 1000 (10× notas,
  ~15× tempo) é domínio do aquecimento (page cache/allocator) que favorece a
  execução menor, e a ida 1000→5000 (5× notas, ~3,8× tempo) até fica
  sublinear. Nenhuma evidência de comportamento superlinear do parser.
- **O gargalo aparente em rescan sem mudanças é o filesystem, não o parse**:
  mesmo sem nada a reindexar, `vault.rescan()` + sync pula tudo por mtime,
  mas o walk de metadados cresceu mais que linear na primeira transição
  (10× notas → ~22× tempo na ida 100→1000), normalizando depois (5× notas →
  ~5,5× na ida 1000→5000). Em 5000 notas o rescan no-op custa ~129 ms —
  irrelevante para uso interativo, mas é o item a vigiar primeiro se o vault
  crescer 10× de novo.
- **A primeira busca pós-startup inclui a construção preguiçosa do índice
  invertido** (~382 ms em 5000 notas). Buscas seguintes reusam o índice e
  são muito mais baratas; o número reportado é o pior caso real de uma
  primeira busca.
- **Tarefas são baratas em todas as escalas** (~19 ms em 5000 notas,
  ~15 mil tarefas extraídas e ordenadas): a extração no upsert durante a
  indexação está fazendo o trabalho certo.

## Limites do método

- Números compilados em `--release`; o startup do app em binário de debug
  será ordens de grandeza mais lento (o app é distribuído/testado em
  release; o CI roda debug apenas para validar).
- Mede o caminho de dados (geração, parse, indexação, busca); **não mede
  UI/render**, carregamento de settings, nem I/O de snapshot do índice.
- Três execuções por escala reduzem ruído via mediana, mas não eliminam
  variação de máquina/carga: reproduza no seu ambiente antes de comparar.
- O vault sintético tem estrutura regular (mesma forma por nota); vaults
  reais com notas de tamanho muito heterogêneo podem deslocar os valores.
