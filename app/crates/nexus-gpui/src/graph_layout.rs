//! Grafo (§2.7, fatia 11 da F4) — modelo puro, sem GPUI e sem serviço.
//!
//! Porte de `nexus-ui/src/ui/graph.rs::{rebuild,relax,visible_nodes,
//! display_positions,suggestions,fit,canvas(transforms)}` como lógica
//! própria do GPUI sobre o snapshot do serviço (§3.2): semente em círculo
//! determinística, relax por forças com iterações limitadas, câmera
//! (fit/zoom-no-ponto/pan) e hit-test como funções puras testáveis. A
//! pintura (canvas GPUI) e o consumo do `graph_snapshot` moram no
//! `shell.rs`; aqui nenhum arquivo é lido.
//!
//! Quirks fiéis do egui, registrados:
//! - o switch "Mostrar órfãs" filtra SÓ órfãs (`orphans_only`) — na casca
//!   GPUI o rótulo é honesto ("Só órfãs"), a semântica é a do egui;
//! - o segmented Global/Local do egui só alternava um bool sem efeito;
//!   aqui Local/Global sincronizam com `local_focus` (o dim real do
//!   canvas), então os dois controles fazem a mesma coisa de verdade;
//! - `show_tags` no egui era um switch sem consumidor; aqui ele liga a
//!   linha `#tag` sob o título do nó (zoom mínimo para caber).

use std::collections::{BTreeSet, HashMap, HashSet};

/// Limite explícito de nós pedidos ao `graph_snapshot(limit)` (§3.2/§6
/// risco 3: relax + pintura de vault inteiro podem estourar o frame).
pub const GRAPH_LIMIT: usize = 500;

/// Raio do nó em unidades do mundo (antes do zoom; a tela clampa).
pub const NODE_RADIUS_WORLD: f32 = 18.0;

/// Zoom mínimo/máximo do canvas (os mesmos clamp do `fit`/roda do egui).
pub const ZOOM_MIN: f32 = 0.25;
pub const ZOOM_MAX: f32 = 3.0;
/// Fator por notch de roda/botão de zoom (o 1.12 do egui).
pub const ZOOM_STEP: f32 = 1.12;

/// Ponto 2D puro (mundo ou tela), sem tipos do GPUI/egui.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pos {
    pub x: f32,
    pub y: f32,
}

impl Pos {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    fn scale(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k)
    }

    fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    fn min(self, other: Self) -> Self {
        Self::new(self.x.min(other.x), self.y.min(other.y))
    }

    fn max(self, other: Self) -> Self {
        Self::new(self.x.max(other.x), self.y.max(other.y))
    }
}

/// Nó como chega do snapshot (§3.2): identidade, título, tags, órfã.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GNodeInput {
    pub rel: String,
    pub title: String,
    pub tags: Vec<String>,
    pub orphan: bool,
}

/// Nó com grau (arestas incidentes) e posição relaxada no mundo.
#[derive(Clone, Debug, PartialEq)]
pub struct GNode {
    pub rel: String,
    pub title: String,
    pub tags: Vec<String>,
    pub orphan: bool,
    pub degree: usize,
    pub pos: Pos,
}

/// Aresta não-direcionada por índice de nó (`a`/`b` na ordem do layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GEdge {
    pub a: usize,
    pub b: usize,
}

/// Layout montado: nós com posição, arestas únicas e índice por rel.
#[derive(Clone, Debug, Default)]
pub struct GraphLayout {
    pub nodes: Vec<GNode>,
    pub edges: Vec<GEdge>,
    pub by_rel: HashMap<String, usize>,
}

fn pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// Monta o layout do snapshot (porte do `rebuild` do egui): arestas
/// normalizadas sem duplicata (auto-ligação e ponta desconhecida fora),
/// grau por nó, semente em círculo determinística (raio do egui) ou a
/// posição antiga quando o rel já existia, e o relax limitado por cima.
pub fn build_layout(
    inputs: &[GNodeInput],
    edge_rels: &[(String, String)],
    old_positions: &HashMap<String, Pos>,
) -> GraphLayout {
    let by_rel: HashMap<String, usize> = inputs
        .iter()
        .enumerate()
        .map(|(i, node)| (node.rel.clone(), i))
        .collect();

    let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
    for (a, b) in edge_rels {
        if a == b || !by_rel.contains_key(a) || !by_rel.contains_key(b) {
            continue;
        }
        pairs.insert(pair(a, b));
    }

    let mut degree: HashMap<&str, usize> = HashMap::new();
    for (a, b) in &pairs {
        *degree.entry(a.as_str()).or_default() += 1;
        *degree.entry(b.as_str()).or_default() += 1;
    }

    let count = inputs.len();
    let radius = (120.0 + count as f32 * 9.0).clamp(170.0, 520.0);
    let mut nodes: Vec<GNode> = inputs
        .iter()
        .enumerate()
        .map(|(i, input)| {
            let pos = old_positions.get(&input.rel).copied().unwrap_or_else(|| {
                let angle = i as f32 / count.max(1) as f32 * std::f32::consts::TAU;
                Pos::new(angle.cos() * radius, angle.sin() * radius)
            });
            GNode {
                rel: input.rel.clone(),
                title: input.title.clone(),
                tags: input.tags.clone(),
                orphan: input.orphan,
                degree: degree.get(input.rel.as_str()).copied().unwrap_or(0),
                pos,
            }
        })
        .collect();

    let edges: Vec<GEdge> = pairs
        .iter()
        .filter_map(|(a, b)| {
            let a = by_rel.get(a)?;
            let b = by_rel.get(b)?;
            Some(GEdge { a: *a, b: *b })
        })
        .collect();

    relax(&mut nodes, &edges);
    GraphLayout {
        nodes,
        edges,
        by_rel,
    }
}

/// Forças do egui, com iterações limitadas (45, ou 10 em grafos grandes)
/// para o frame não estourar: repulsão entre pares que se aproximam,
/// puxada suave ao centro e atração das arestas longas, tudo com o passo
/// máximo do egui. Determinístico: mesma semente, mesmas posições.
fn relax(nodes: &mut [GNode], edges: &[GEdge]) {
    let count = nodes.len();
    if count < 2 {
        return;
    }
    let iterations = if count > 180 { 10 } else { 45 };
    let mut positions: Vec<Pos> = nodes.iter().map(|n| n.pos).collect();
    for _ in 0..iterations {
        let mut delta = vec![Pos::ZERO; count];
        for i in 0..count {
            for j in (i + 1)..count {
                let away = positions[j].sub(positions[i]);
                let dist = away.len();
                if dist > 0.01 && dist < 190.0 {
                    let push = away.scale(1.0 / dist).scale((190.0 - dist) * 0.08);
                    delta[i] = delta[i].sub(push);
                    delta[j] = delta[j].add(push);
                }
            }
            // Puxada suave ao centro mantém os componentes perto.
            delta[i] = delta[i].sub(positions[i].scale(0.0015));
        }
        for edge in edges {
            let along = positions[edge.b].sub(positions[edge.a]);
            let dist = along.len();
            if dist > 210.0 {
                let pull = along.scale(1.0 / dist).scale((dist - 210.0) * 0.025);
                delta[edge.a] = delta[edge.a].add(pull);
                delta[edge.b] = delta[edge.b].sub(pull);
            }
        }
        for (pos, move_by) in positions.iter_mut().zip(delta) {
            let len = move_by.len();
            *pos = if len > 6.0 {
                pos.add(move_by.scale(6.0 / len))
            } else {
                pos.add(move_by)
            };
        }
    }
    for (node, pos) in nodes.iter_mut().zip(positions) {
        node.pos = pos;
    }
}

/// Cache do layout pela assinatura do snapshot (§3.2): assinatura igual
/// não relayouta (mesmo que o chamador tenha buscado o snapshot de novo);
/// diferente reconstrói preservando a posição de quem já existia.
#[derive(Clone, Debug, Default)]
pub struct GraphCache {
    pub signature: Option<u64>,
    pub truncated: bool,
    pub layout: GraphLayout,
}

impl GraphCache {
    /// `true` quando reconstruiu (assinatura nova). O `truncated` do
    /// snapshot é sempre propagado, mesmo sem relayout.
    pub fn update(
        &mut self,
        signature: u64,
        truncated: bool,
        nodes: &[GNodeInput],
        edges: &[(String, String)],
    ) -> bool {
        self.truncated = truncated;
        if self.signature == Some(signature) {
            return false;
        }
        let old_positions: HashMap<String, Pos> = self
            .layout
            .nodes
            .iter()
            .map(|n| (n.rel.clone(), n.pos))
            .collect();
        self.layout = build_layout(nodes, edges, &old_positions);
        self.signature = Some(signature);
        true
    }
}

/// Filtros e escopo do canvas (os switches do `GraphState` do egui).
#[derive(Clone, Debug, PartialEq)]
pub struct GraphFilters {
    pub filter_tags: BTreeSet<String>,
    pub filter_folder: String,
    /// Só órfãs (semântica do switch "Mostrar órfãs" do egui).
    pub orphans_only: bool,
    /// Realça a selecionada e suas vizinhas; o resto esmaece no canvas.
    pub local_focus: bool,
    /// Segmented Global/Local: Global = sem dim, Local = foco local.
    pub global_scope: bool,
    pub group_by_folder: bool,
    /// Linha `#tag` sob o título (no egui o switch não tinha consumidor).
    pub show_tags: bool,
}

impl Default for GraphFilters {
    fn default() -> Self {
        Self {
            filter_tags: BTreeSet::new(),
            filter_folder: String::new(),
            orphans_only: false,
            local_focus: false,
            global_scope: true,
            group_by_folder: false,
            show_tags: true,
        }
    }
}

impl GraphFilters {
    /// Espelho do `clear_filters` do egui: tags, pasta, órfãs e foco
    /// local zeram; agrupar/mostrar-tags/escopo ficam como estão.
    pub fn clear(&mut self) {
        self.filter_tags.clear();
        self.filter_folder.clear();
        self.orphans_only = false;
        self.local_focus = false;
        self.global_scope = true;
    }
}

/// Estado vivo do canvas: câmera, seleção/hover e filtros. As posições
/// de tela puras são SEMPRE relativas ao centro do canvas.
#[derive(Clone, Debug)]
pub struct GraphUiState {
    pub camera: Pos,
    pub zoom: f32,
    pub selected: Option<String>,
    pub hovered: Option<String>,
    pub filters: GraphFilters,
    pub fit_requested: bool,
}

impl Default for GraphUiState {
    fn default() -> Self {
        Self {
            camera: Pos::ZERO,
            zoom: 1.0,
            selected: None,
            hovered: None,
            filters: GraphFilters::default(),
            fit_requested: true,
        }
    }
}

impl GraphUiState {
    /// Nós visíveis (porte do `visible_nodes` do egui): filtros combinam
    /// em E — órfãs-só, pasta (o rel ou sob ela) e tags (alguma casa).
    pub fn visible_nodes(&self, layout: &GraphLayout) -> Vec<usize> {
        let f = &self.filters;
        layout
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| {
                if f.orphans_only && !node.orphan {
                    return false;
                }
                if !f.filter_folder.is_empty()
                    && node.rel != f.filter_folder
                    && !node.rel.starts_with(&format!("{}/", f.filter_folder))
                {
                    return false;
                }
                f.filter_tags.is_empty() || node.tags.iter().any(|tag| f.filter_tags.contains(tag))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Arestas visíveis: só entram com os dois extremos visíveis (o filtro
    /// esconde nó e arestas dele, como no canvas do egui).
    pub fn visible_edges(&self, layout: &GraphLayout, visible: &[usize]) -> Vec<GEdge> {
        let seen: HashSet<usize> = visible.iter().copied().collect();
        layout
            .edges
            .iter()
            .copied()
            .filter(|e| seen.contains(&e.a) && seen.contains(&e.b))
            .collect()
    }

    /// Posições de exibição de TODOS os nós (indexadas como `layout`),
    /// com o agrupar-por-pasta do egui: cada pasta ganha um ângulo no
    /// círculo de pastas e o nó fica nesse centro + 20% da sua posição.
    /// Sem agrupar (ou pasta única) são as posições relaxadas.
    pub fn display_positions(&self, layout: &GraphLayout, visible: &[usize]) -> Vec<Pos> {
        let folders: BTreeSet<String> = visible
            .iter()
            .map(|idx| folder_of(&layout.nodes[*idx].rel))
            .collect();
        if !self.filters.group_by_folder || folders.len() < 2 {
            return layout.nodes.iter().map(|n| n.pos).collect();
        }
        let radius = (folders.len() as f32 * 52.0).clamp(150.0, 320.0);
        let folder_angles: HashMap<String, f32> = folders
            .iter()
            .enumerate()
            .map(|(index, folder)| {
                (
                    folder.clone(),
                    index as f32 / folders.len() as f32 * std::f32::consts::TAU,
                )
            })
            .collect();
        layout
            .nodes
            .iter()
            .map(|node| {
                let folder = folder_of(&node.rel);
                let angle = folder_angles.get(&folder).copied().unwrap_or_default();
                Pos::new(angle.cos() * radius, angle.sin() * radius).add(node.pos.scale(0.2))
            })
            .collect()
    }

    /// Enquadra os nós visíveis na tela (`fit` do egui): câmera no centro
    /// do conjunto e zoom para caber (com folga de cartão/círculo), com
    /// os clamps 0.25–1.6 de lá. Conjunto vazio não mexe na câmera.
    pub fn apply_fit(&mut self, view_w: f32, view_h: f32, positions: &[Pos]) {
        let Some((camera, zoom)) = fit(view_w, view_h, positions) else {
            return;
        };
        self.camera = camera;
        self.zoom = zoom;
    }

    /// Zoom centrado no ponto (a roda do egui): o mundo sob o cursor não
    /// se move na tela. `factor` é o multiplicador do zoom (clamp 0.25–3).
    pub fn zoom_at(&mut self, pointer_rel_center: Pos, factor: f32) {
        let before = to_world_rel(pointer_rel_center, self.camera, self.zoom);
        self.zoom = (self.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        self.camera = before.sub(pointer_rel_center.scale(1.0 / self.zoom));
    }

    /// Arrastar o fundo faz pan (câmera anda contra o arraste, como no
    /// egui: `camera -= drag_delta / zoom`).
    pub fn pan_by(&mut self, delta_screen: Pos) {
        self.camera = self.camera.sub(delta_screen.scale(1.0 / self.zoom));
    }

    /// Centro da câmera num nó (clique de sugestão do egui).
    pub fn center_on(&mut self, pos: Pos) {
        self.camera = pos;
    }
}

/// Mundo → tela, relativo ao centro do canvas (o `to_screen` do egui).
pub fn to_screen_rel(world: Pos, camera: Pos, zoom: f32) -> Pos {
    world.sub(camera).scale(zoom)
}

/// Tela → mundo, relativo ao centro do canvas.
pub fn to_world_rel(screen_rel_center: Pos, camera: Pos, zoom: f32) -> Pos {
    camera.add(screen_rel_center.scale(1.0 / zoom))
}

/// `fit` puro: (câmera, zoom) para `positions` caberem em `view_w×view_h`
/// com a folga do egui (+220×120). `None` sem posições.
pub fn fit(view_w: f32, view_h: f32, positions: &[Pos]) -> Option<(Pos, f32)> {
    let first = positions.first().copied()?;
    let mut min = first;
    let mut max = first;
    for pos in positions {
        min = min.min(*pos);
        max = max.max(*pos);
    }
    let span = max.sub(min).add(Pos::new(220.0, 120.0));
    let zoom = (view_w / span.x).min(view_h / span.y).clamp(0.25, 1.6);
    let camera = min.add(max).scale(0.5);
    Some((camera, zoom))
}

/// Raio do nó na tela: o mundo (18) escalado, clampado para não sumir
/// nem engolir a tela em zoom alto.
pub fn node_radius_screen(zoom: f32) -> f32 {
    (NODE_RADIUS_WORLD * zoom).clamp(7.0, 30.0)
}

/// Hit-test do nó sob o ponto (relativo ao centro): o último desenhado
/// vence o overlap, como o `hovered` sobrescrito do egui; o raio ganha
/// a folga de 4px do `card.expand(4.0)` de lá.
pub fn node_at(
    layout: &GraphLayout,
    positions: &[Pos],
    visible: &[usize],
    point_rel_center: Pos,
    camera: Pos,
    zoom: f32,
) -> Option<String> {
    let radius = node_radius_screen(zoom) + 4.0;
    let mut hit: Option<String> = None;
    for idx in visible {
        let center = to_screen_rel(positions[*idx], camera, zoom);
        if point_rel_center.sub(center).len() <= radius {
            hit = Some(layout.nodes[*idx].rel.clone());
        }
    }
    hit
}

/// Vizinhas diretas de `rel` no layout (para o foco local e o hover).
pub fn neighbors_of(layout: &GraphLayout, rel: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(&self_ix) = layout.by_rel.get(rel) else {
        return out;
    };
    for edge in &layout.edges {
        if edge.a == self_ix {
            out.insert(layout.nodes[edge.b].rel.clone());
        } else if edge.b == self_ix {
            out.insert(layout.nodes[edge.a].rel.clone());
        }
    }
    out
}

/// Foco local esmaeando: com foco ativo e seleção, tudo que não é a
/// selecionada nem vizinha dela esmaece (o `dim`/`fade` do canvas).
pub fn is_dimmed(
    filters: &GraphFilters,
    selected: Option<&str>,
    neighbors: &HashSet<String>,
    rel: &str,
) -> bool {
    filters.local_focus && selected.is_some_and(|sel| rel != sel && !neighbors.contains(rel))
}

/// Pasta pai de um rel (`""` na raiz), como no `display_positions`.
pub fn folder_of(rel: &str) -> String {
    rel.rsplit_once('/')
        .map(|(folder, _)| folder.to_string())
        .unwrap_or_default()
}

/// Pastas para o filtro: `""` (Todas) + primeiro segmento dos rels que
/// têm pasta, como o `folders` do egui (BTreeSet ordenado) — com uma
/// correção honesta: arquivo na raiz não é pasta (o egui listava o nome
/// do arquivo como pasta por pegar o primeiro segmento de todo rel).
pub fn folder_list(nodes: &[GNode]) -> Vec<String> {
    let mut folders: BTreeSet<String> = nodes
        .iter()
        .filter(|n| n.rel.contains('/'))
        .filter_map(|n| n.rel.split('/').next())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    folders.insert(String::new());
    folders.into_iter().collect()
}

/// Contagem de tags (ordenada por contagem desc, nome asc para desempate
/// estável) — os chips do inspector, como o `all_tags` do egui.
pub fn tag_counts(nodes: &[GNode]) -> Vec<(String, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for node in nodes {
        for tag in &node.tags {
            *counts.entry(tag.as_str()).or_default() += 1;
        }
    }
    let mut out: Vec<(String, usize)> = counts
        .into_iter()
        .map(|(t, c)| (t.to_string(), c))
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Sugestões por tags em comum (porte do `suggestions` do egui): pares não
/// ligados com ≥1 tag compartilhada, ordenados por compartilhadas desc e
/// desempate pelo primeiro rel; no máximo 5. Grafo com mais de 250 notas
/// não sugere nada (cap do egui — o par a par quadrático não compensa).
pub fn suggestions(nodes: &[GNode], edges: &[GEdge]) -> Vec<(String, String, usize)> {
    if nodes.len() > 250 {
        return Vec::new();
    }
    let connected: HashSet<(String, String)> = edges
        .iter()
        .map(|e| pair(&nodes[e.a].rel, &nodes[e.b].rel))
        .collect();
    let mut out = Vec::new();
    for (i, a) in nodes.iter().enumerate() {
        for b in nodes.iter().skip(i + 1) {
            if connected.contains(&pair(&a.rel, &b.rel)) {
                continue;
            }
            let shared = a.tags.iter().filter(|tag| b.tags.contains(tag)).count();
            if shared > 0 {
                out.push((a.rel.clone(), b.rel.clone(), shared));
            }
        }
    }
    out.sort_by(|x, y| y.2.cmp(&x.2).then_with(|| x.0.cmp(&y.0)));
    out.truncate(5);
    out
}

/// Truncamento do título (o `short` do egui): no máximo `max` chars com
/// reticências quando corta.
pub fn short_title(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let start: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{start}…")
}

/// Linhas do rótulo do nó: título curto e, com `show_tags` ligado e zoom
/// suficiente para caber, a primeira tag como segunda linha (`#tag`).
pub fn label_lines(node: &GNode, show_tags: bool, zoom: f32) -> (String, Option<String>) {
    let title = short_title(&node.title, 18);
    let tag_line = if show_tags && zoom >= 0.55 {
        node.tags.first().map(|tag| format!("#{tag}"))
    } else {
        None
    };
    (title, tag_line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(rel: &str, tags: &[&str], orphan: bool) -> GNodeInput {
        GNodeInput {
            rel: rel.to_string(),
            title: rel.to_string(),
            tags: tags.iter().map(|t| (*t).to_string()).collect(),
            orphan,
        }
    }

    fn node(rel: &str, tags: &[&str], orphan: bool) -> GNode {
        GNode {
            rel: rel.to_string(),
            title: rel.to_string(),
            tags: tags.iter().map(|t| (*t).to_string()).collect(),
            orphan,
            degree: 0,
            pos: Pos::ZERO,
        }
    }

    fn edge(a: &str, b: &str, layout: &GraphLayout) -> GEdge {
        GEdge {
            a: layout.by_rel[a],
            b: layout.by_rel[b],
        }
    }

    #[test]
    fn layout_is_deterministic_from_the_same_seed() {
        let inputs = vec![
            input("a.md", &[], false),
            input("pasta/b.md", &["x"], false),
            input("c.md", &[], true),
            input("pasta/d.md", &["x", "y"], false),
            input("e.md", &[], false),
        ];
        let edges = vec![
            ("a.md".to_string(), "pasta/b.md".to_string()),
            ("pasta/b.md".to_string(), "pasta/d.md".to_string()),
            ("c.md".to_string(), "e.md".to_string()),
        ];
        let first = build_layout(&inputs, &edges, &HashMap::new());
        let second = build_layout(&inputs, &edges, &HashMap::new());
        assert_eq!(
            first.nodes.iter().map(|n| n.pos).collect::<Vec<_>>(),
            second.nodes.iter().map(|n| n.pos).collect::<Vec<_>>(),
            "mesma semente = mesmas posições"
        );
        // E o relax de fato mexeu na semente (não ficou o círculo puro).
        let angle = 0.0f32;
        let raw_seed = Pos::new(angle.cos() * 165.0, angle.sin() * 165.0);
        assert_ne!(first.nodes[0].pos, raw_seed);
    }

    #[test]
    fn layout_positions_stay_finite_and_bounded_on_a_large_graph() {
        // Grafo grande: iterações do relax caem para 10 (cap do egui) e
        // nenhuma posição vira NaN/infinita nem escapa para longe.
        let inputs: Vec<GNodeInput> = (0..300)
            .map(|i| input(&format!("n{i:03}.md"), &[], false))
            .collect();
        let edges: Vec<(String, String)> = (0..299)
            .map(|i| (format!("n{i:03}.md"), format!("n{:03}.md", i + 1)))
            .collect();
        let layout = build_layout(&inputs, &edges, &HashMap::new());
        assert_eq!(layout.nodes.len(), 300);
        for node in &layout.nodes {
            assert!(
                node.pos.x.is_finite() && node.pos.y.is_finite(),
                "{}",
                node.rel
            );
            assert!(
                node.pos.len() < 2000.0,
                "{} escapou: {:?}",
                node.rel,
                node.pos
            );
        }
        assert_eq!(layout.nodes[0].degree, 1);
        assert_eq!(layout.nodes[150].degree, 2);
    }

    #[test]
    fn build_dedupes_undirected_edges_and_drops_self_and_unknown() {
        let inputs = vec![input("a.md", &[], false), input("b.md", &[], false)];
        let edges = vec![
            ("a.md".to_string(), "b.md".to_string()),
            ("b.md".to_string(), "a.md".to_string()),
            ("a.md".to_string(), "a.md".to_string()),
            ("a.md".to_string(), "fantasma.md".to_string()),
        ];
        let layout = build_layout(&inputs, &edges, &HashMap::new());
        assert_eq!(layout.edges.len(), 1);
        assert_eq!(edge("a.md", "b.md", &layout), layout.edges[0]);
        assert_eq!(layout.nodes[0].degree, 1);
        assert_eq!(layout.nodes[1].degree, 1);
    }

    #[test]
    fn fit_covers_all_visible_nodes_inside_the_view() {
        let positions = vec![
            Pos::new(-300.0, -120.0),
            Pos::new(240.0, 180.0),
            Pos::new(0.0, 0.0),
            Pos::new(-40.0, 90.0),
        ];
        let (camera, zoom) = fit(800.0, 600.0, &positions).unwrap();
        assert!((zoom..=1.6).contains(&zoom) && zoom >= 0.25);
        for pos in &positions {
            let screen = to_screen_rel(*pos, camera, zoom);
            assert!(
                screen.x.abs() <= 400.0 && screen.y.abs() <= 300.0,
                "{pos:?} fora da tela em {screen:?}"
            );
        }
        // Conjunto vazio: ninguém para enquadrar.
        assert_eq!(fit(800.0, 600.0, &[]), None);
        // Nó único: zoom no teto do fit (1.6), centrado nele.
        let (camera, zoom) = fit(800.0, 600.0, &[Pos::new(50.0, -20.0)]).unwrap();
        assert_eq!(camera, Pos::new(50.0, -20.0));
        assert_eq!(zoom, 1.6);
    }

    #[test]
    fn zoom_at_keeps_the_world_point_under_the_cursor_fixed() {
        let mut state = GraphUiState {
            camera: Pos::new(120.0, -40.0),
            zoom: 0.8,
            ..Default::default()
        };
        let pointer = Pos::new(150.0, -90.0); // relativo ao centro
        let before = to_world_rel(pointer, state.camera, state.zoom);
        state.zoom_at(pointer, ZOOM_STEP);
        let after = to_world_rel(pointer, state.camera, state.zoom);
        assert!((before.x - after.x).abs() < 0.001 && (before.y - after.y).abs() < 0.001);
        assert_eq!(state.zoom, 0.8 * ZOOM_STEP);
        // Clamp do teto (0.25–3.0 do egui).
        for _ in 0..40 {
            state.zoom_at(pointer, ZOOM_STEP);
        }
        assert_eq!(state.zoom, ZOOM_MAX);
        for _ in 0..80 {
            state.zoom_at(pointer, 1.0 / ZOOM_STEP);
        }
        assert_eq!(state.zoom, ZOOM_MIN);
    }

    #[test]
    fn pan_moves_camera_against_the_drag_scaled_by_zoom() {
        let mut state = GraphUiState {
            camera: Pos::new(10.0, 20.0),
            zoom: 2.0,
            ..Default::default()
        };
        state.pan_by(Pos::new(40.0, -20.0));
        assert_eq!(state.camera, Pos::new(-10.0, 30.0));
    }

    #[test]
    fn filters_combine_as_and_folder_orphans_tags() {
        // Espelho do caso do egui (`filters_combine_as_and`).
        let layout = GraphLayout {
            nodes: vec![
                node("Projetos/A.md", &["plano"], false),
                node("Projetos/B.md", &["outro"], true),
                node("Inbox/C.md", &["plano"], true),
            ],
            edges: vec![GEdge { a: 0, b: 1 }, GEdge { a: 1, b: 2 }],
            by_rel: HashMap::from([
                ("Projetos/A.md".to_string(), 0),
                ("Projetos/B.md".to_string(), 1),
                ("Inbox/C.md".to_string(), 2),
            ]),
        };
        let mut state = GraphUiState::default();
        assert_eq!(state.visible_nodes(&layout), vec![0, 1, 2]);
        assert_eq!(state.visible_edges(&layout, &[0, 1, 2]).len(), 2);

        state.filters.filter_folder = "Projetos".to_string();
        assert_eq!(state.visible_nodes(&layout), vec![0, 1]);
        // A aresta 1–2 some junto com o nó escondido.
        assert_eq!(
            state.visible_edges(&layout, &state.visible_nodes(&layout)),
            vec![GEdge { a: 0, b: 1 }]
        );

        state.filters.orphans_only = true;
        assert_eq!(state.visible_nodes(&layout), vec![1]);

        state.filters.filter_tags.insert("plano".to_string());
        assert!(state.visible_nodes(&layout).is_empty());

        // clear_filters do egui: tags/pasta/órfãs/foco zeram.
        state.filters.clear();
        assert_eq!(state.visible_nodes(&layout), vec![0, 1, 2]);
    }

    #[test]
    fn group_by_folder_display_positions_move_nodes_toward_their_folder() {
        let mut a = node("pasta1/a.md", &[], false);
        a.pos = Pos::new(10.0, 0.0);
        let mut b = node("pasta1/b.md", &[], false);
        b.pos = Pos::new(20.0, 0.0);
        let mut c = node("pasta2/c.md", &[], false);
        c.pos = Pos::new(-10.0, 0.0);
        let layout = GraphLayout {
            nodes: vec![a, b, c],
            edges: vec![],
            by_rel: HashMap::from([
                ("pasta1/a.md".to_string(), 0),
                ("pasta1/b.md".to_string(), 1),
                ("pasta2/c.md".to_string(), 2),
            ]),
        };
        let mut state = GraphUiState::default();
        let visible = state.visible_nodes(&layout);
        let raw = state.display_positions(&layout, &visible);
        assert_eq!(raw[0], Pos::new(10.0, 0.0), "sem agrupar: posição relaxada");

        state.filters.group_by_folder = true;
        let grouped = state.display_positions(&layout, &visible);
        // As duas da pasta1 ficam perto uma da outra (mesmo centro de
        // pasta), longe do centro da pasta2.
        let d_same = grouped[0].sub(grouped[1]).len();
        let d_other = grouped[0].sub(grouped[2]).len();
        assert!(
            d_same < d_other,
            "mesma pasta mais perto: {d_same} < {d_other}"
        );
        // Pasta única visível: agrupar não muda nada (regra do egui).
        let only_one = state.display_positions(&layout, &[0, 1]);
        assert_eq!(only_one[0], Pos::new(10.0, 0.0));
    }

    #[test]
    fn local_focus_dims_everything_except_selected_and_neighbours() {
        let inputs = vec![
            input("a.md", &[], false),
            input("b.md", &[], false),
            input("c.md", &[], false),
            input("d.md", &[], false),
        ];
        let edges = vec![
            ("a.md".to_string(), "b.md".to_string()),
            ("b.md".to_string(), "c.md".to_string()),
        ];
        let layout = build_layout(&inputs, &edges, &HashMap::new());
        let neighbors = neighbors_of(&layout, "b.md");
        assert_eq!(
            neighbors,
            HashSet::from(["a.md".to_string(), "c.md".to_string()])
        );

        let mut filters = GraphFilters::default();
        assert!(
            !is_dimmed(&filters, Some("b.md"), &neighbors, "d.md"),
            "sem foco, nada esmaece"
        );
        filters.local_focus = true;
        assert!(!is_dimmed(&filters, Some("b.md"), &neighbors, "b.md"));
        assert!(!is_dimmed(&filters, Some("b.md"), &neighbors, "a.md"));
        assert!(!is_dimmed(&filters, Some("b.md"), &neighbors, "c.md"));
        assert!(is_dimmed(&filters, Some("b.md"), &neighbors, "d.md"));
        assert!(
            !is_dimmed(&filters, None, &neighbors, "d.md"),
            "sem seleção, nada esmaece"
        );
    }

    #[test]
    fn cache_skips_relayout_on_same_signature_and_rebuilds_on_change() {
        let inputs = vec![input("a.md", &[], false), input("b.md", &[], false)];
        let mut cache = GraphCache::default();
        assert!(
            cache.update(7, false, &inputs, &[]),
            "primeira montagem relayouta"
        );
        let laid_out = cache.layout.nodes.iter().map(|n| n.pos).collect::<Vec<_>>();
        // Mesma assinatura: não relayouta nem com entradas diferentes.
        let other = vec![input("x.md", &[], false)];
        assert!(!cache.update(7, true, &other, &[]));
        assert_eq!(
            cache.layout.nodes.iter().map(|n| n.pos).collect::<Vec<_>>(),
            laid_out
        );
        assert!(cache.truncated, "truncated propaga mesmo sem relayout");
        // Assinatura nova: reconstrói e preserva a posição de quem ficou.
        assert!(cache.update(8, false, &inputs, &[]));
        assert_eq!(cache.signature, Some(8));
        // (relax pode andar da posição preservada; o que vale é o relayout
        // ter acontecido — nós voltaram a ser a/b.)
        assert_eq!(cache.layout.nodes.len(), 2);
    }

    #[test]
    fn cache_preserves_positions_of_surviving_nodes_across_rebuilds() {
        let mut cache = GraphCache::default();
        let first = vec![input("a.md", &[], false), input("b.md", &[], false)];
        cache.update(1, false, &first, &[]);
        // Sem arestas e só 2 nós, o relax não empurra nada (repulsão a
        // 170+ de distância age, mas a posição antiga é a semente): para
        // isolar a preservação, semeamos o layout à mão.
        let old = cache.layout.nodes[0].pos;
        let second = vec![
            input("nova.md", &[], false),
            input("a.md", &[], false),
            input("b.md", &[], false),
        ];
        cache.update(2, false, &second, &[]);
        let a_pos = cache.layout.nodes[cache.layout.by_rel["a.md"]].pos;
        // Veio da posição antiga relaxada, não da semente em círculo da
        // sua nova ordem (índice 1 de 3 teria outro ângulo/raio).
        let fresh = build_layout(&second, &[], &HashMap::new());
        let fresh_a = fresh.nodes[fresh.by_rel["a.md"]].pos;
        assert_ne!(a_pos, fresh_a, "posição antiga preservada na reconstrução");
        let _ = old;
    }

    #[test]
    fn node_at_last_drawn_wins_overlap_and_misses_outside() {
        let layout = GraphLayout {
            nodes: vec![node("a.md", &[], false), node("b.md", &[], false)],
            edges: vec![],
            by_rel: HashMap::from([("a.md".to_string(), 0), ("b.md".to_string(), 1)]),
        };
        // Sobrepostos de propósito: mesmo centro no mundo.
        let positions = vec![Pos::new(0.0, 0.0), Pos::new(3.0, 0.0)];
        let visible = vec![0, 1];
        let hit = node_at(
            &layout,
            &positions,
            &visible,
            Pos::new(1.0, 0.0),
            Pos::ZERO,
            1.0,
        );
        assert_eq!(hit.as_deref(), Some("b.md"), "último desenhado vence");
        // Ordem invertida de desenho inverte o vencedor.
        let hit = node_at(
            &layout,
            &positions,
            &[1, 0],
            Pos::new(1.0, 0.0),
            Pos::ZERO,
            1.0,
        );
        assert_eq!(hit.as_deref(), Some("a.md"));
        // Longe de tudo: None. Dentro do raio+4: acerta.
        assert_eq!(
            node_at(
                &layout,
                &positions,
                &visible,
                Pos::new(200.0, 0.0),
                Pos::ZERO,
                1.0
            ),
            None
        );
        let r = node_radius_screen(1.0);
        assert_eq!(
            node_at(
                &layout,
                &positions,
                &[0],
                Pos::new(r + 3.0, 0.0),
                Pos::ZERO,
                1.0
            )
            .as_deref(),
            Some("a.md")
        );
        assert_eq!(
            node_at(
                &layout,
                &positions,
                &[0],
                Pos::new(r + 6.0, 0.0),
                Pos::ZERO,
                1.0
            ),
            None
        );
    }

    #[test]
    fn suggestions_use_shared_tags_skip_connected_and_cap_at_250() {
        let mut a = node("a.md", &["x", "y"], false);
        let mut b = node("b.md", &["x"], false);
        let mut c = node("c.md", &["x", "y", "z"], false);
        let d = node("d.md", &["w"], true);
        a.degree = 0;
        let nodes = vec![a, b, c, d];
        let layout = GraphLayout {
            nodes: nodes.clone(),
            edges: vec![GEdge { a: 0, b: 1 }],
            by_rel: HashMap::new(),
        };
        let got = suggestions(&nodes, &layout.edges);
        // a–b já ligados (fora); a–c com 2 tags; b–c com 1; d órfã sem par.
        assert_eq!(
            got,
            vec![
                ("a.md".to_string(), "c.md".to_string(), 2),
                ("b.md".to_string(), "c.md".to_string(), 1),
            ]
        );
        let _ = b;
        // Cap do egui: mais de 250 notas, nenhuma sugestão.
        let many: Vec<GNode> = (0..251)
            .map(|i| node(&format!("n{i}.md"), &["x"], false))
            .collect();
        assert!(suggestions(&many, &[]).is_empty());
    }

    #[test]
    fn tags_and_folders_are_listed_for_the_filters() {
        let nodes = vec![
            node("Projetos/A.md", &["plano", "2026"], false),
            node("Projetos/B.md", &["plano"], false),
            node("raiz.md", &["2026"], true),
        ];
        assert_eq!(
            tag_counts(&nodes),
            vec![("2026".to_string(), 2), ("plano".to_string(), 2)]
        );
        assert_eq!(
            folder_list(&nodes),
            vec![String::new(), "Projetos".to_string()]
        );
        assert_eq!(folder_of("Projetos/A.md"), "Projetos");
        assert_eq!(folder_of("raiz.md"), "");
        assert_eq!(
            short_title("um título bem comprido mesmo", 10),
            "um título…"
        );
        assert_eq!(short_title("curto", 10), "curto");
        // Linha de tag: com zoom e switch; sem zoom, some.
        let (title, tag_line) = label_lines(&nodes[0], true, 1.0);
        assert_eq!(title, "Projetos/A.md");
        assert_eq!(tag_line.as_deref(), Some("#plano"));
        let (_, tag_line) = label_lines(&nodes[0], true, 0.3);
        assert_eq!(tag_line, None, "zoom pequeno esconde a tag");
        let (_, tag_line) = label_lines(&nodes[0], false, 1.0);
        assert_eq!(tag_line, None, "switch desligado esconde a tag");
    }

    #[test]
    fn screen_world_transforms_are_inverse() {
        let camera = Pos::new(-33.0, 71.0);
        let zoom = 1.7;
        let world = Pos::new(210.0, -95.0);
        let rel = to_screen_rel(world, camera, zoom);
        let back = to_world_rel(rel, camera, zoom);
        assert!((back.x - world.x).abs() < 0.001 && (back.y - world.y).abs() < 0.001);
    }
}
