#!/usr/bin/env python3
"""F0 baseline: deterministic generator for the large-note fixture (spec §2.1).

Produces a Markdown note with >= 5 MB and >= 100k lines, with varied content:
headings, bullet lists, tasks (- [ ] / - [x]), links ([[wiki]] and [text](url)),
fenced code and accented Portuguese text. Same seed => same bytes, always.

Exact command used in F0:
  python3 gen_large_note.py --seed 20261212 --lines 120000 \
    --min-bytes 5242880 --out /home/void/OpenBot/Shared/nexus-f0-large-note.md

Verify determinism by generating to a second path and comparing sha256sum.
No third-party packages.
"""
import argparse
import hashlib
import random
from pathlib import Path

SEED = 20261212
LINES = 120_000
MIN_BYTES = 5 * 1024 * 1024

WORDS = [
    "nota", "projeto", "café", "pierogi", "janela", "memória", "texto",
    "índice", "configuração", "relatório", "versão", "ação", "edição",
    "sintaxe", "grade", "computador", "arquivo", "persistência", "teclado",
]
CODERS = ["fn principal() -> usize { 42 }", "let valor = Some(7);", "println!(\"ola\");"]


def sentence(rng, n):
    words = rng.sample(WORDS, k=8)
    return (f"Parágrafo {n}: " + " ".join(words) + ". "
            f"Registro determinístico com acentos: ação, café, índice, configuração.")


def make_line(rng, n):
    # Deterministic shape per line index, with seeded word choices inside.
    if n % 97 == 0:
        return f"## Título {n}: {rng.choice(WORDS).strip()}"
    if n % 29 == 0:
        return "```rust"
    if n % 29 == 1:
        return f"{rng.choice(CODERS)} // linha {n}"
    if n % 29 == 2:
        return "```"
    if n % 17 == 0:
        box = "x" if n % 34 == 0 else " "
        return f"- [{box}] tarefa {n}: revisar {rng.choice(WORDS).strip()}"
    if n % 13 == 0:
        return f"- [[Nota {n}]] e [link externo](https://example.org/n/{n})"
    if n % 7 == 0:
        return f"- item {n}: {rng.choice(WORDS).strip()} / {rng.choice(WORDS).strip()}"
    if n % 11 == 0:
        return f"> Citação {n}: {rng.choice(WORDS).strip()} é importante."
    return sentence(rng, n)


def generate(path, seed, lines, min_bytes):
    rng = random.Random(seed)
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    n = 0
    total = 0
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        while n < lines or total < min_bytes:
            line = make_line(rng, n)
            raw = line + "\n"
            fh.write(raw)
            total += len(raw.encode("utf-8"))
            n += 1
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            digest.update(chunk)
    return n, total, digest.hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True)
    ap.add_argument("--seed", type=int, default=SEED)
    ap.add_argument("--lines", type=int, default=LINES)
    ap.add_argument("--min-bytes", type=int, default=MIN_BYTES)
    args = ap.parse_args()
    lines, size, digest = generate(args.out, args.seed, args.lines, args.min_bytes)
    assert lines >= 100_000, f"linhas insuficientes: {lines}"
    assert size >= 5 * 1024 * 1024, f"bytes insuficientes: {size}"
    print(f"out={Path(args.out).resolve()}")
    print(f"seed={args.seed} lines={lines} bytes={size} sha256={digest}")


if __name__ == "__main__":
    main()
