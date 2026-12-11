//! Benchmark de escala do indexador do NEXUS.
//!
//! Gera um vault sintético e determinístico (PRNG xorshift com seed fixa,
//! nenhuma fonte de aleatoriedade do sistema), mede com `std::time::Instant`
//! as quatro operações que dominam o startup/refresh do app:
//!
//! 1. construção completa do índice do zero (mesma chamada do startup:
//!    `Index::default()` + `sync_from_vault`);
//! 2. reindex/rescan sem mudanças (`vault.rescan()` + `sync_from_vault`:
//!    tudo deve ser pulado pelo mtime);
//! 3. extração de tarefas sobre todas as entradas (equivalente ao
//!    `refresh_tasks` do app: coleta + ordenação);
//! 4. busca textual por um termo presente (API de busca do índice).
//!
//! Uso: `cargo run --release -p nexus-storage --example scale_bench -- <n_notas>`
//! Saída: linhas `chave=valor` por execução, uma por escala, para o runner
//! `tools/scale-bench.sh` agregar (mediana de 3 execuções).

use std::path::PathBuf;
use std::time::Instant;

use nexus_storage::index::Index;
use nexus_storage::vault::Vault;

/// Tamanho alvo por nota em bytes (o total real é medido e impresso).
const TARGET_NOTE_BYTES: usize = 2048;
/// Banco fixo de palavras para parágrafos e termos de busca.
const WORDS: [&str; 32] = [
    "velocidade",
    "índice",
    "sistema",
    "nota",
    "texto",
    "memória",
    "cache",
    "busca",
    "escala",
    "projeto",
    "tarefa",
    "reunião",
    "documento",
    "arquivo",
    "pasta",
    "link",
    "tag",
    "revisão",
    "esboço",
    "resumo",
    "estrutura",
    "grafo",
    "conexão",
    "tema",
    "registro",
    "diário",
    "semana",
    "meta",
    "prazo",
    "equipe",
    "repositório",
    "backlog",
];

/// PRNG xorshift64\*: minúsculo, determinístico, sem dependências.
struct XorShift(u64);

impl XorShift {
    fn new(seed: u64) -> Self {
        // Seed 0 é um ponto fixo degenerado; force um estado não nulo.
        Self(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x ^= x >> 31; // final xorshift* para melhor mistura
        x
    }

    /// Inteiro uniforme em `[0, n)`.
    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }

    fn word(&mut self) -> &'static str {
        WORDS[self.below(WORDS.len() as u64) as usize]
    }

    /// Parágrafo de `words` palavras separadas por espaço.
    fn paragraph(&mut self, words: usize) -> String {
        let mut out = String::with_capacity(words * 9);
        for i in 0..words {
            if i > 0 {
                out.push(' ');
            }
            out.push_str(self.word());
        }
        out.push('\n');
        out
    }
}

/// Gera uma nota de ~`TARGET_NOTE_BYTES` bytes com título, ~3 headings,
/// parágrafos, links `[[...]]`, 2 tags, 3 tarefas (com metadados em parte
/// delas) e frontmatter em parte das notas. Todo o conteúdo vem do PRNG.
fn generate_note(rng: &mut XorShift, i: usize, total: usize) -> String {
    let mut content = String::with_capacity(TARGET_NOTE_BYTES + 256);

    // Frontmatter em 1 de cada 3 notas.
    if i.is_multiple_of(3) {
        content.push_str("---\n");
        content.push_str(&format!(
            "status: {}\n",
            if i.is_multiple_of(2) {
                "ativa"
            } else {
                "rascunho"
            }
        ));
        content.push_str(&format!("ordem: {}\n", i));
        content.push_str("---\n\n");
    }

    content.push_str(&format!("# Nota {} — {}\n\n", i, rng.word()));
    content.push_str(&rng.paragraph(24));

    for s in 1..=3 {
        content.push_str(&format!("\n## Seção {} de {}\n\n", s, rng.word()));
        content.push_str(&rng.paragraph(18));
    }

    // Links [[...]] para notas vizinhas (existem, exceto nas bordas).
    let prev = if i == 0 { total - 1 } else { i - 1 };
    let next = (i + 1) % total;
    content.push_str(&format!(
        "\nRelacionadas: [[Nota {prev}]] e [[Nota {next}]].\n\n"
    ));

    // Três tarefas; metadados da Parte 6 em duas delas quando i % 2 == 0.
    content.push_str("- [ ] revisar conceito de velocidade\n");
    if i.is_multiple_of(2) {
        content.push_str("- [x] fechar reunião de escala !p1 @2026-01-15 #projeto/alfa\n");
        content.push_str("- [ ] escrever resumo do documento !p2 @2026-02-20 #projeto/beta\n");
    } else {
        content.push_str("- [ ] mapear conexões do grafo\n");
        content.push_str("- [ ] revisar esboço da semana !p3\n");
    }

    content.push_str("\n#exemplo #escala\n");

    // Ajuste fino para o alvo de bytes: repete parágrafos no fim do corpo
    // até atingir ~TARGET_NOTE_BYTES (o excesso pequeno é aceitável; o total
    // real é medido e impresso, nunca estimado).
    let mut extra = 0;
    while content.len() + 1 < TARGET_NOTE_BYTES {
        content.push('\n');
        content.push_str(&rng.paragraph(24));
        extra += 1;
        if extra > 64 {
            break;
        }
    }

    content
}

/// Cria um vault temporário com `n` notas determinísticas; devolve o caminho
/// e o total REAL de bytes escritos.
fn build_vault(n: usize, seed: u64) -> (PathBuf, usize) {
    let dir = std::env::temp_dir().join(format!(
        "nexus-scale-bench-{n}-{}-{}",
        std::process::id(),
        seed
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("criar diretório do vault temporário");

    let mut rng = XorShift::new(seed);
    let mut total_bytes = 0usize;
    for i in 0..n {
        let content = generate_note(&mut rng, i, n);
        let path = dir.join(format!("Nota {i}.md"));
        std::fs::write(&path, content.as_bytes()).expect("escrever nota gerada");
        total_bytes += content.len();
    }
    (dir, total_bytes)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let scales: Vec<usize> = if args.len() > 1 {
        args[1..].iter().filter_map(|a| a.parse().ok()).collect()
    } else {
        vec![100, 1000, 5000]
    };

    let seed: u64 = 0x4E45585553; // "NEXUS" — fixa, impressa na saída
    println!("seed={seed}");
    println!("target_note_bytes={TARGET_NOTE_BYTES}");

    for n in scales {
        let (dir, bytes) = build_vault(n, seed + n as u64);

        // Caminho real de startup: abrir o vault e sincronizar o índice.
        let mut vault = Vault::open(dir.clone()).expect("abrir vault gerado");

        // (1) Construção completa do índice do zero.
        let start = Instant::now();
        let mut index = Index::default();
        index.sync_from_vault(&vault);
        let build_ms = start.elapsed().as_secs_f64() * 1000.0;

        // (2) Reindex/rescan sem mudanças (deve pular tudo pelo mtime).
        let start = Instant::now();
        vault.rescan();
        index.sync_from_vault(&vault);
        let noop_ms = start.elapsed().as_secs_f64() * 1000.0;

        // (3) Extração de tarefas equivalente ao refresh_tasks do app:
        // coleta de todas as entradas + ordenação estável.
        let start = Instant::now();
        let mut tasks: Vec<(String, usize, bool, Option<u8>, String)> = index
            .entries
            .values()
            .flat_map(|entry| {
                entry.tasks.iter().map(|t| {
                    (
                        t.rel.clone(),
                        t.line,
                        t.done,
                        t.priority,
                        t.due.clone().unwrap_or_default(),
                    )
                })
            })
            .collect();
        tasks.sort_by(|a, b| {
            a.2.cmp(&b.2)
                .then(a.3.unwrap_or(9).cmp(&b.3.unwrap_or(9)))
                .then(a.4.cmp(&b.4))
                .then(a.0.cmp(&b.0))
        });
        let tasks_ms = start.elapsed().as_secs_f64() * 1000.0;

        // (4) Busca textual por um termo presente em todas as notas.
        let start = Instant::now();
        let hits = index.search("velocidade", 20);
        let search_ms = start.elapsed().as_secs_f64() * 1000.0;

        println!(
            "notes={n} bytes={bytes} index_build_ms={build_ms:.2} rescan_noop_ms={noop_ms:.2} tasks_ms={tasks_ms:.2} search_ms={search_ms:.2} tasks_found={} search_hits={}",
            tasks.len(),
            hits.len()
        );

        drop(index);
        drop(vault);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
