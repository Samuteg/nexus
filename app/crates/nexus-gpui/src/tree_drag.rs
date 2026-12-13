//! Arrasto e soltar da árvore de arquivos (F4, §2.3 — DnD): máquina de
//! estados pura do gesto, no mesmo espírito do `ListNav` — toda a regra de
//! destino válido/inválido, cancelar (Esc) e soltar mora aqui, testável sem
//! janela; o gesto físico (mouse) é só a casca que alimenta a máquina.
//!
//! Regras (espelham `apply_tree_drop` do egui, com o rigor pedido na fatia:
//! destacar só destino válido e não aceitar drop inválido):
//! - destino é pasta (ou a raiz, `""`); arquivo nunca recebe;
//! - soltar o item sobre ele mesmo não move nada;
//! - pasta não pode cair dentro de si mesma/descendente;
//! - soltar onde já está (mesma pasta) não move nada;
//! - o resto é válido: quem chama executa o `move_item` do serviço (§3.3),
//!   que numera colisão sem sobrescrever.

/// Carga arrastada da árvore (espelha `TreeDrag` do egui + o nome para o
/// fantasma que segue o cursor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeDragPayload {
    pub rel: String,
    pub name: String,
    pub is_dir: bool,
}

/// Alvo de soltura: uma pasta (`rel` da pasta) ou a raiz (`rel == ""`).
/// `is_dir == false` é uma nota — alvo inválido por definição.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragTarget {
    pub rel: String,
    pub is_dir: bool,
}

impl DragTarget {
    pub fn folder(rel: impl Into<String>) -> Self {
        Self {
            rel: rel.into(),
            is_dir: true,
        }
    }

    pub fn root() -> Self {
        Self {
            rel: String::new(),
            is_dir: true,
        }
    }
}

/// Por que um destino não aceita o drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropValidity {
    /// Pasta/raiz própria para receber o item.
    Valid,
    /// Soltar o item sobre ele mesmo.
    SelfTarget,
    /// Pasta dentro dela mesma ou de um descendente dela.
    Descendant,
    /// Alvo é um arquivo, não uma pasta.
    NotDirectory,
    /// O item já está nessa pasta (raiz conta como pasta dos itens dela).
    SameParent,
}

/// Pasta-pai de um `rel` (`""` para itens da raiz).
pub fn parent_rel(rel: &str) -> String {
    match rel.rsplit_once('/') {
        Some((parent, _)) => parent.to_string(),
        None => String::new(),
    }
}

/// A regra completa de destino, pura: `(origem, alvo) -> validade`.
pub fn drop_validity(source: &TreeDragPayload, target: &DragTarget) -> DropValidity {
    if target.rel == source.rel {
        return DropValidity::SelfTarget;
    }
    if !target.is_dir {
        return DropValidity::NotDirectory;
    }
    if source.is_dir && target.rel.starts_with(&format!("{}/", source.rel)) {
        return DropValidity::Descendant;
    }
    if parent_rel(&source.rel) == target.rel {
        return DropValidity::SameParent;
    }
    DropValidity::Valid
}

/// Fase da máquina.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DragPhase {
    /// Nenhum arraste em curso.
    #[default]
    Idle,
    /// Arraste ativo (o mouse ainda pode soltar ou cancelar).
    Dragging,
    /// Esc cancelou: o próximo `drop` é ignorado até a máquina voltar a Idle.
    Cancelled,
}

/// O que o chamador deve fazer quando o mouse é solto num alvo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropDecision {
    /// Destino válido: executar `move_item(rel, destination)` no serviço
    /// (`destination == ""` é a raiz do vault).
    Move { rel: String, destination: String },
    /// Não mover nada (sem arraste, cancelado ou destino inválido).
    Ignore(IgnoreReason),
}

/// Motivo de ignorar o drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IgnoreReason {
    /// Soltou sem arraste em curso.
    NotDragging,
    /// Esc cancelou o arraste antes do drop.
    Cancelled,
    /// Destino inválido (a validade volta junto para a tela decidir o aviso).
    Invalid(DropValidity),
}

/// Estado do arraste da árvore. Só guarda origem, alvo sob o cursor e a
/// fase; nenhuma decisão de serviço mora aqui.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeDragState {
    phase: DragPhase,
    source: Option<TreeDragPayload>,
    /// Alvo sob o cursor agora, com a validade calculada na hora do hover.
    hover: Option<(DragTarget, DropValidity)>,
}

impl TreeDragState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn phase(&self) -> DragPhase {
        self.phase
    }

    pub fn is_dragging(&self) -> bool {
        self.phase == DragPhase::Dragging
    }

    pub fn source(&self) -> Option<&TreeDragPayload> {
        self.source.as_ref()
    }

    /// Começa um arraste (ou recomeça se outro já terminou/cancelou e um
    /// gesto novo apareceu). Chamar de novo com a mesma origem no meio do
    /// gesto é idempotente (o `on_drag_move` da casca dispara sem parar).
    pub fn begin(&mut self, payload: TreeDragPayload) {
        // Cancelado fica cancelado até o drop ou o próximo mouse-down
        // (`reset_if_cancelled`): sem isto, o `on_drag_move` seguinte ao Esc
        // ressuscitaria o arraste que o usuário acabou de cancelar.
        if self.phase == DragPhase::Cancelled {
            return;
        }
        let same = self
            .source
            .as_ref()
            .is_some_and(|current| current.rel == payload.rel && self.phase == DragPhase::Dragging);
        if same {
            return;
        }
        self.source = Some(payload);
        self.hover = None;
        self.phase = DragPhase::Dragging;
    }

    /// Novo gesto depois de cancelado: volta a Idle para o próximo `begin`.
    /// A casca chama no mouse-down de uma linha — um clique novo nunca herda
    /// o cancelamento do arraste anterior.
    pub fn reset_if_cancelled(&mut self) {
        if self.phase == DragPhase::Cancelled {
            self.reset();
        }
    }

    /// Volta a Idle, esquecendo origem e alvo.
    pub fn reset(&mut self) {
        self.phase = DragPhase::Idle;
        self.source = None;
        self.hover = None;
    }

    /// O cursor entrou/saiu de `target`: registra o alvo e devolve a
    /// validade (a pintura destaca só quando `Valid`). Sem arraste ativo,
    /// não registra nada.
    pub fn hover(&mut self, target: DragTarget) -> Option<DropValidity> {
        let source = self.source.as_ref()?;
        if self.phase != DragPhase::Dragging {
            return None;
        }
        let validity = drop_validity(source, &target);
        self.hover = Some((target, validity));
        Some(validity)
    }

    /// Destino válido sob o cursor agora (a pintura destaca só ele).
    /// Raiz devolve `Some("")`.
    pub fn hover_valid_destination(&self) -> Option<&str> {
        if self.phase != DragPhase::Dragging {
            return None;
        }
        self.hover
            .as_ref()
            .filter(|(_, validity)| *validity == DropValidity::Valid)
            .map(|(target, _)| target.rel.as_str())
    }

    /// Esc durante o arraste: o próximo drop é ignorado e a máquina volta a
    /// Idle ao soltá-lo (ou no próximo gesto, via `reset_if_cancelled`).
    pub fn cancel(&mut self) {
        if self.phase == DragPhase::Dragging {
            self.phase = DragPhase::Cancelled;
            self.hover = None;
        }
    }

    /// O mouse foi solto sobre `target`: decide e volta a Idle.
    /// `Cancelled`/`NotDragging`/inválido nunca viram `Move`.
    pub fn drop(&mut self, target: &DragTarget) -> DropDecision {
        let decision = match self.phase {
            DragPhase::Idle => DropDecision::Ignore(IgnoreReason::NotDragging),
            DragPhase::Cancelled => DropDecision::Ignore(IgnoreReason::Cancelled),
            DragPhase::Dragging => {
                let source = self.source.clone().expect("Dragging guarda a origem");
                match drop_validity(&source, target) {
                    DropValidity::Valid => DropDecision::Move {
                        rel: source.rel,
                        destination: target.rel.clone(),
                    },
                    validity => DropDecision::Ignore(IgnoreReason::Invalid(validity)),
                }
            }
        };
        self.reset();
        decision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note_target(rel: &str) -> DragTarget {
        DragTarget {
            rel: rel.to_string(),
            is_dir: false,
        }
    }

    fn file(rel: &str) -> TreeDragPayload {
        TreeDragPayload {
            rel: rel.to_string(),
            name: rel.rsplit('/').next().unwrap_or(rel).to_string(),
            is_dir: false,
        }
    }

    fn dir(rel: &str) -> TreeDragPayload {
        TreeDragPayload {
            rel: rel.to_string(),
            name: rel.rsplit('/').next().unwrap_or(rel).to_string(),
            is_dir: true,
        }
    }

    #[test]
    fn valid_destination_is_a_folder() {
        let source = file("nota.md");
        assert_eq!(
            drop_validity(&source, &DragTarget::folder("pasta")),
            DropValidity::Valid
        );
        let nested_file = file("pasta/nota.md");
        assert_eq!(
            drop_validity(&nested_file, &DragTarget::folder("outra/pasta")),
            DropValidity::Valid
        );
    }

    #[test]
    fn valid_destination_is_the_vault_root() {
        let source = file("pasta/nota.md");
        assert_eq!(
            drop_validity(&source, &DragTarget::root()),
            DropValidity::Valid
        );
        let source_dir = dir("pasta/sub");
        assert_eq!(
            drop_validity(&source_dir, &DragTarget::root()),
            DropValidity::Valid
        );
    }

    #[test]
    fn invalid_destination_is_a_file() {
        let source = file("nota.md");
        assert_eq!(
            drop_validity(&source, &note_target("outra.md")),
            DropValidity::NotDirectory
        );
        // Pasta sobre arquivo dentro dela também é NotDirectory (não paira).
        let source_dir = dir("pasta");
        assert_eq!(
            drop_validity(&source_dir, &note_target("pasta/nota.md")),
            DropValidity::NotDirectory
        );
    }

    #[test]
    fn invalid_destination_is_the_item_itself() {
        assert_eq!(
            drop_validity(&file("nota.md"), &note_target("nota.md")),
            DropValidity::SelfTarget
        );
        assert_eq!(
            drop_validity(&dir("pasta"), &DragTarget::folder("pasta")),
            DropValidity::SelfTarget
        );
    }

    #[test]
    fn invalid_destination_is_a_descendant_of_the_folder() {
        let source = dir("pasta");
        assert_eq!(
            drop_validity(&source, &DragTarget::folder("pasta/sub")),
            DropValidity::Descendant
        );
        assert_eq!(
            drop_validity(&source, &DragTarget::folder("pasta/sub/funda")),
            DropValidity::Descendant
        );
        // Pasta irmã com prefixo parecido não é descendente.
        assert_eq!(
            drop_validity(&source, &DragTarget::folder("pastas")),
            DropValidity::Valid
        );
        // Arquivo dentro da própria pasta: é SameParent, não Descendant.
        let nested = file("pasta/nota.md");
        assert_eq!(
            drop_validity(&nested, &DragTarget::folder("pasta")),
            DropValidity::SameParent
        );
    }

    #[test]
    fn invalid_destination_is_the_current_parent() {
        // Item da raiz sobre a raiz: já está lá.
        assert_eq!(
            drop_validity(&file("nota.md"), &DragTarget::root()),
            DropValidity::SameParent
        );
        // Aninhado sobre a própria pasta.
        assert_eq!(
            drop_validity(&file("a/b/nota.md"), &DragTarget::folder("a/b")),
            DropValidity::SameParent
        );
    }

    #[test]
    fn parent_rel_walks_to_the_root() {
        assert_eq!(parent_rel("nota.md"), "");
        assert_eq!(parent_rel("pasta/nota.md"), "pasta");
        assert_eq!(parent_rel("a/b/c.md"), "a/b");
    }

    #[test]
    fn machine_begin_hover_valid_then_drop_moves() {
        let mut state = TreeDragState::new();
        assert_eq!(state.phase(), DragPhase::Idle);
        state.begin(file("nota.md"));
        assert!(state.is_dragging());
        assert_eq!(state.source().unwrap().rel, "nota.md");

        // Hover inválido não destaca; hover válido destaca o destino.
        assert_eq!(
            state.hover(note_target("outra.md")),
            Some(DropValidity::NotDirectory)
        );
        assert_eq!(state.hover_valid_destination(), None);
        assert_eq!(
            state.hover(DragTarget::folder("pasta")),
            Some(DropValidity::Valid)
        );
        assert_eq!(state.hover_valid_destination(), Some("pasta"));

        let decision = state.drop(&DragTarget::folder("pasta"));
        assert_eq!(
            decision,
            DropDecision::Move {
                rel: "nota.md".to_string(),
                destination: "pasta".to_string()
            }
        );
        assert_eq!(state.phase(), DragPhase::Idle);
        assert_eq!(state.source(), None);
    }

    #[test]
    fn machine_drop_to_root_carries_empty_destination() {
        let mut state = TreeDragState::new();
        state.begin(dir("pasta/sub"));
        assert_eq!(state.hover(DragTarget::root()), Some(DropValidity::Valid));
        assert_eq!(state.hover_valid_destination(), Some(""));
        assert_eq!(
            state.drop(&DragTarget::root()),
            DropDecision::Move {
                rel: "pasta/sub".to_string(),
                destination: String::new()
            }
        );
    }

    #[test]
    fn machine_drop_on_invalid_target_never_moves() {
        let mut state = TreeDragState::new();
        state.begin(dir("pasta"));
        let decision = state.drop(&DragTarget::folder("pasta/sub"));
        assert_eq!(
            decision,
            DropDecision::Ignore(IgnoreReason::Invalid(DropValidity::Descendant))
        );
        assert_eq!(state.phase(), DragPhase::Idle);

        state.begin(file("nota.md"));
        assert_eq!(
            state.drop(&note_target("outra.md")),
            DropDecision::Ignore(IgnoreReason::Invalid(DropValidity::NotDirectory))
        );
    }

    #[test]
    fn machine_escape_cancel_makes_the_drop_a_no_op() {
        let mut state = TreeDragState::new();
        state.begin(file("nota.md"));
        state.hover(DragTarget::folder("pasta"));
        state.cancel();
        assert_eq!(state.phase(), DragPhase::Cancelled);
        assert!(!state.is_dragging());
        assert_eq!(state.hover_valid_destination(), None);

        // Soltar depois do Esc (mesmo sobre destino válido) não move nada.
        assert_eq!(
            state.drop(&DragTarget::folder("pasta")),
            DropDecision::Ignore(IgnoreReason::Cancelled)
        );
        assert_eq!(state.phase(), DragPhase::Idle);
    }

    #[test]
    fn machine_drop_without_drag_is_ignored() {
        let mut state = TreeDragState::new();
        assert_eq!(
            state.drop(&DragTarget::folder("pasta")),
            DropDecision::Ignore(IgnoreReason::NotDragging)
        );
        assert_eq!(state.hover(DragTarget::folder("pasta")), None);
        // Cancelar sem arraste não inventa fase.
        state.cancel();
        assert_eq!(state.phase(), DragPhase::Idle);
    }

    #[test]
    fn machine_begin_is_idempotent_mid_gesture_and_reset_after_cancel() {
        let mut state = TreeDragState::new();
        state.begin(file("nota.md"));
        state.hover(DragTarget::folder("pasta"));
        // O on_drag_move da casca dispara a cada movimento: reaplicar o
        // begin com a mesma origem não pode perder o hover.
        state.begin(file("nota.md"));
        assert_eq!(state.hover_valid_destination(), Some("pasta"));

        state.cancel();
        // O próximo movimento do mesmo gesto não ressuscita o cancelado.
        state.begin(file("nota.md"));
        assert_eq!(state.phase(), DragPhase::Cancelled);
        // Um gesto novo (mouse-down seguinte) limpa o cancelamento.
        state.reset_if_cancelled();
        assert_eq!(state.phase(), DragPhase::Idle);
        state.begin(file("nota.md"));
        assert!(state.is_dragging());
    }
}
