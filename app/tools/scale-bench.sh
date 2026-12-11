#!/usr/bin/env bash
# Benchmark de escala do NEXUS: roda o harness
# crates/nexus-storage/examples/scale_bench.rs nas escalas pedidas, 3 vezes
# cada, e imprime a MEDIANA de cada métrica.
#
# Uso:
#   tools/scale-bench.sh          # escalas padrão: 100, 1000, 5000
#   tools/scale-bench.sh 500      # smoke rápido com uma única escala
#
# A mediana é calculada de verdade: valores ordenados e, para contagem
# ímpar, o do meio; para contagem par, a média dos dois do meio.
set -euo pipefail

cd "$(dirname "$0")/.."

SCALES=("$@")
if [ ${#SCALES[@]} -eq 0 ]; then
  SCALES=(100 1000 5000)
fi
RUNS=3

echo "Compilando o harness em release (uma vez)..." >&2
cargo build --release --locked -p nexus-storage --example scale_bench >&2

BIN=target/release/examples/scale_bench

# mediana <v1> <v2> ... -> imprime a mediana real da lista
median() {
  printf '%s\n' "$@" | sort -g | awk '
    { v[NR] = $1 }
    END {
      if (NR % 2 == 1) printf "%.2f\n", v[(NR + 1) / 2];
      else printf "%.2f\n", (v[NR / 2] + v[NR / 2 + 1]) / 2;
    }'
}

TMPDIR_BENCH="$(mktemp -d /tmp/nexus-scale-bench.XXXXXX)"
trap 'rm -rf "$TMPDIR_BENCH"' EXIT

METRICS=(index_build_ms rescan_noop_ms tasks_ms search_ms)

printf '%-8s %10s %14s %14s %12s %12s\n' \
  notas MB "build_idx(ms)" "rescan(ms)" "tasks(ms)" "busca(ms)"
printf '%-8s %10s %14s %14s %12s %12s\n' \
  ------- ---------- -------------- -------------- ------------ ------------

for scale in "${SCALES[@]}"; do
  : > "$TMPDIR_BENCH/runs.txt"
  for _ in $(seq "$RUNS"); do
    "$BIN" "$scale" | grep '^notes=' >> "$TMPDIR_BENCH/runs.txt"
  done

  total_bytes=$(head -1 "$TMPDIR_BENCH/runs.txt" | sed -E 's/.*bytes=([0-9]+).*/\1/')
  mb=$(awk -v b="$total_bytes" 'BEGIN { printf "%.1f", b / 1024 / 1024 }')

  line="notes=$scale"
  for metric in "${METRICS[@]}"; do
    values=$(sed -E "s/.*${metric}=([0-9.]+).*/\1/" "$TMPDIR_BENCH/runs.txt")
    med=$(median $values)
    line="$line ${metric}=${med}"
  done

  # Tabela para humanos + linha chave=valor completa para agregação.
  build=$(printf '%s' "$line" | sed -E 's/.*index_build_ms=([0-9.]+).*/\1/')
  rescan=$(printf '%s' "$line" | sed -E 's/.*rescan_noop_ms=([0-9.]+).*/\1/')
  tasks=$(printf '%s' "$line" | sed -E 's/.*tasks_ms=([0-9.]+).*/\1/')
  search=$(printf '%s' "$line" | sed -E 's/.*search_ms=([0-9.]+).*/\1/')
  printf '%-8s %10s %14s %14s %12s %12s\n' \
    "$scale" "$mb" "$build" "$rescan" "$tasks" "$search"
  echo "$line"
done
