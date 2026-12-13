//! Grafo e conexões (spec F4 §3.2) — dados prontos para os painéis e o canvas.
//!
//! Espelha o que o app de referência calculava em `app.rs::refresh_connections` e
//! `ui/graph.rs` (assinatura, arestas não-direcionadas sem duplicata, órfãs),
//! mas sem toolkit e com `limit`/`truncated` explícitos (§3).
//!
//! Bytes em offsets; aqui nada de posições — layout e sugestões por tags em
//! comum ficam no frontend, sobre o snapshot.

use crate::service::{EditorService, ServiceError};
use nexus_storage::index::Backlink;
use std::collections::{BTreeSet, HashSet};
use std::hash::{Hash, Hasher};

/// Conexões de uma nota: quem aponta para ela, para onde ela aponta e notas
/// relacionadas por tags em comum (contagem decrescente, como na referência).
#[derive(Clone, Debug)]
pub struct Connections {
    pub rel: String,
    pub backlinks: Vec<Backlink>,
    pub outgoing: Vec<(String, Option<String>)>,
    /// `(rel, tags em comum)`; a referência cortava em 6.
    pub related: Vec<(String, usize)>,
}

/// Nó do grafo: identidade, título, tags e se é órfã.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphNode {
    pub rel: String,
    pub title: String,
    pub tags: Vec<String>,
    pub orphan: bool,
}

/// Snapshot determinístico do grafo, com assinatura barata para cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphSnapshot {
    /// Muda quando o índice muda (mesma ideia de `graph.rs::signature`).
    pub signature: u64,
    pub nodes: Vec<GraphNode>,
    /// Arestas não-direcionadas normalizadas (`a <= b`), sem duplicatas.
    pub edges: Vec<(String, String)>,
    /// `true` quando o limite de nós cortou o snapshot.
    pub truncated: bool,
}

impl EditorService {
    /// Conexões da nota: backlinks, links de saída resolvidos/quebrados e
    /// relacionadas por tags em comum (top 6).
    pub fn connections(&self, rel: &str) -> Result<Connections, ServiceError> {
        let Some(index) = self.index_ref() else {
            return Err(ServiceError::IndexNotReady);
        };
        let backlinks = index.backlinks(self.vault(), rel);
        let outgoing = index.outgoing(self.vault(), rel);

        let mut related: Vec<(String, usize)> = Vec::new();
        if let Some(entry) = index.get(rel) {
            for other in index.entries.values() {
                if other.rel == rel {
                    continue;
                }
                let shared = other
                    .tags
                    .iter()
                    .filter(|tag| entry.tags.iter().any(|own| own.eq_ignore_ascii_case(tag)))
                    .count();
                if shared > 0 {
                    related.push((other.rel.clone(), shared));
                }
            }
        }
        related.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        related.truncate(6);

        Ok(Connections {
            rel: rel.to_string(),
            backlinks,
            outgoing,
            related,
        })
    }

    /// Snapshot do grafo com assinatura e corte explícito.
    ///
    /// `limit` é o número máximo de nós (0 = nenhum nó). Arestas só entram se
    /// ambos os extremos sobreviveram ao corte. `truncated` diz se ficou nota
    /// de fora.
    pub fn graph_snapshot(&self, limit: usize) -> Result<GraphSnapshot, ServiceError> {
        let Some(index) = self.index_ref() else {
            return Err(ServiceError::IndexNotReady);
        };
        let signature = graph_signature(index);
        let orphan_set: HashSet<String> = index.orphans().into_iter().collect();

        // Uma passada nos links de saída gera arestas únicas e normalizadas.
        let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
        for rel in index.entries.keys() {
            for (_, resolved) in index.outgoing(self.vault(), rel) {
                let Some(dst) = resolved else { continue };
                if dst == *rel || !index.entries.contains_key(&dst) {
                    continue;
                }
                pairs.insert(if *rel <= dst {
                    (rel.clone(), dst)
                } else {
                    (dst, rel.clone())
                });
            }
        }

        let total = index.entries.len();
        let nodes: Vec<GraphNode> = index
            .entries
            .iter()
            .take(limit)
            .map(|(rel, entry)| GraphNode {
                rel: rel.clone(),
                title: entry.title.clone(),
                tags: entry.tags.clone(),
                orphan: orphan_set.contains(rel),
            })
            .collect();
        let truncated = limit < total;
        let kept: HashSet<&str> = nodes.iter().map(|node| node.rel.as_str()).collect();
        let edges: Vec<(String, String)> = pairs
            .into_iter()
            .filter(|(a, b)| kept.contains(a.as_str()) && kept.contains(b.as_str()))
            .collect();

        Ok(GraphSnapshot {
            signature,
            nodes,
            edges,
            truncated,
        })
    }

    /// Notas sem nenhum link de entrada, ordenadas por rel.
    pub fn orphans(&self) -> Vec<String> {
        self.index_ref()
            .map(|index| index.orphans())
            .unwrap_or_default()
    }
}

/// Assinatura barata do grafo, espelhando `ui/graph.rs::signature`: caminhos,
/// tags e alvos de links, mais a contagem de órfãs.
fn graph_signature(index: &nexus_storage::index::Index) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (rel, note) in &index.entries {
        rel.hash(&mut hasher);
        note.tags.len().hash(&mut hasher);
        for tag in &note.tags {
            tag.hash(&mut hasher);
        }
        for link in &note.links {
            link.target.hash(&mut hasher);
        }
    }
    index.orphans().len().hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_storage::vault::Vault;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "nexus-service-f4g-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn seeded_service(tag: &str) -> EditorService {
        let dir = temp_dir(tag);
        std::fs::write(
            dir.join("receitas.md"),
            "# Receitas\n\nBolo de cenoura.\n\n#cozinha\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("viagem.md"),
            "# Viagem\n\nRoteiro com [[receitas]].\n\n#viagem\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("trilha.md"),
            "# Trilha\n\nTrilha na serra.\n\n#viagem\n",
        )
        .unwrap();
        std::fs::write(dir.join("tarefas.md"), "# Tarefas\n\n- [ ] algo\n").unwrap();
        let vault = Vault::open(dir).unwrap();
        EditorService::new(vault)
    }

    #[test]
    fn connections_split_backlinks_outgoing_and_related() {
        let service = seeded_service("conn");
        let conn = service.connections("viagem.md").unwrap();

        assert_eq!(conn.rel, "viagem.md");
        assert!(conn.outgoing.iter().any(|(target, resolved)| {
            target == "receitas" && resolved.as_deref() == Some("receitas.md")
        }));
        // Trilha compartilha #viagem.
        assert!(conn
            .related
            .iter()
            .any(|(rel, shared)| { rel == "trilha.md" && *shared == 1 }));

        let receitas = service.connections("receitas.md").unwrap();
        assert!(receitas
            .backlinks
            .iter()
            .any(|backlink| backlink.rel == "viagem.md"));
        // Nota inexistente: sem links, sem erro.
        let empty = service.connections("nada.md").unwrap();
        assert!(empty.backlinks.is_empty() && empty.outgoing.is_empty());
    }

    #[test]
    fn graph_snapshot_has_nodes_edges_and_flags_orphans() {
        let service = seeded_service("graph");
        let snapshot = service.graph_snapshot(100).unwrap();

        assert!(!snapshot.truncated);
        assert_eq!(snapshot.nodes.len(), 4);
        assert_eq!(snapshot.edges.len(), 1);
        assert_eq!(
            snapshot.edges[0],
            ("receitas.md".to_string(), "viagem.md".to_string())
        );

        let receitas = snapshot
            .nodes
            .iter()
            .find(|node| node.rel == "receitas.md")
            .unwrap();
        assert!(!receitas.orphan);
        let tarefas = snapshot
            .nodes
            .iter()
            .find(|node| node.rel == "tarefas.md")
            .unwrap();
        assert!(tarefas.orphan);
    }

    #[test]
    fn graph_snapshot_limit_truncates_and_drops_dangling_edges() {
        let service = seeded_service("limit");
        let full = service.graph_snapshot(100).unwrap();
        let cut = service.graph_snapshot(2).unwrap();

        assert!(cut.truncated);
        assert_eq!(cut.nodes.len(), 2);
        // Ordem BTreeMap: receitas.md e tarefas.md; a aresta viagem→receitas
        // fica de fora porque viagem não sobreviveu ao corte.
        assert!(cut.edges.is_empty());
        assert_eq!(cut.signature, full.signature);
    }

    #[test]
    fn graph_signature_changes_after_edit_and_save() {
        let mut service = seeded_service("sig");
        let before = service.graph_snapshot(100).unwrap().signature;

        let text = "# Viagem\n\nRoteiro com [[receitas]] e [[trilha]].\n\n#viagem #nova\n";
        service
            .save(
                "viagem.md",
                text,
                "# Viagem\n\nRoteiro com [[receitas]].\n\n#viagem\n",
            )
            .unwrap();

        let after = service.graph_snapshot(100).unwrap().signature;
        assert_ne!(before, after);

        // A nova aresta aparece no próximo snapshot.
        let snapshot = service.graph_snapshot(100).unwrap();
        assert!(snapshot
            .edges
            .iter()
            .any(|(a, b)| a == "trilha.md" && b == "viagem.md"));
    }

    #[test]
    fn orphans_exclude_linked_notes() {
        let service = seeded_service("orphans");
        let orphans = service.orphans();
        assert!(orphans.contains(&"tarefas.md".to_string()));
        assert!(!orphans.contains(&"receitas.md".to_string()));
    }
}
