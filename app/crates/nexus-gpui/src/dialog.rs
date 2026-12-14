//! Diálogos modais da casca (§2.11) — estado puro + lógica de validação.
//!
//! Um componente só, reusado pelas operações da sidebar (§2.3): prompt de
//! nome (nova nota/pasta, renomear), confirmação destrutiva com a
//! consequência escrita (lixeira), seletor de destino (mover) e seletor de
//! template (nova nota). A pintura mora no `shell.rs` (precisa dos
//! listeners da `WorkspaceView`); aqui fica o que é testável sem janela:
//! títulos/rótulos fiéis ao egui (`ui/dialogs.rs`), validação e o plano
//! de submissão. Nada executa sem `plan()` ser chamado pelo dono — abrir o
//! diálogo nunca tem efeito colateral.
//!
//! Pronto para reuso: palette (item 10) e conflito externo (item 15)
//! abrirão os mesmos tipos de prompt/confirm sobre este estado.

use crate::widgets::note_title;

/// Qual diálogo está aberto e sobre o quê.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogKind {
    NewNote {
        parent: String,
    },
    NewFolder {
        parent: String,
    },
    Rename {
        rel: String,
        is_dir: bool,
    },
    Trash {
        rel: String,
        is_dir: bool,
    },
    Move {
        rel: String,
        is_dir: bool,
    },
    /// Link quebrado do painel de Conexões (fatia 12, §2.9): criar a nota
    /// do alvo em escopo, editável no campo, ao lado de `from`.
    Link {
        target: String,
        from: String,
    },
}

/// O que confirmar significa, já validado — a casca executa pelo serviço.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogSubmit {
    CreateNote {
        parent: String,
        name: String,
        template: Option<String>,
    },
    CreateFolder {
        parent: String,
        name: String,
    },
    Rename {
        rel: String,
        name: String,
    },
    Trash {
        rel: String,
    },
    Move {
        rel: String,
        destination: String,
    },
    CreateLink {
        target: String,
        from: String,
    },
}

/// Estado vivo do diálogo aberto (o valor digitado mora aqui, como no egui).
#[derive(Clone, Debug, PartialEq)]
pub struct DialogState {
    pub kind: DialogKind,
    pub value: String,
    pub cursor: usize,
    /// Erro tipado já tentado (serviço/validação no confirmar), na tela.
    pub error: Option<String>,
    /// Template escolhido da nova nota (`None` = nota vazia).
    pub template: Option<String>,
    /// `(rel, rótulo)` do serviço, capturados na abertura.
    pub templates: Vec<(String, String)>,
    /// Pasta de destino do mover (`""` = raiz do vault).
    pub destination: String,
    /// Pastas do vault para o seletor de destino (capturadas na abertura).
    pub dirs: Vec<String>,
}

/// Pasta pai de um rel (`""` na raiz).
pub fn parent_dir(rel: &str) -> String {
    rel.rsplit_once('/')
        .map(|(dir, _)| dir.to_string())
        .unwrap_or_default()
}

impl DialogState {
    fn blank(kind: DialogKind, value: String) -> Self {
        let cursor = value.len();
        Self {
            kind,
            value,
            cursor,
            error: None,
            template: None,
            templates: Vec::new(),
            destination: String::new(),
            dirs: Vec::new(),
        }
    }

    pub fn new_note(parent: &str, templates: Vec<(String, String)>) -> Self {
        let mut d = Self::blank(
            DialogKind::NewNote {
                parent: parent.to_string(),
            },
            String::new(),
        );
        d.templates = templates;
        d
    }

    pub fn new_folder(parent: &str) -> Self {
        Self::blank(
            DialogKind::NewFolder {
                parent: parent.to_string(),
            },
            String::new(),
        )
    }

    /// Renomear: o campo nasce com o título atual (sem `.md`), como no egui.
    pub fn rename(rel: &str, is_dir: bool) -> Self {
        Self::blank(
            DialogKind::Rename {
                rel: rel.to_string(),
                is_dir,
            },
            note_title(rel),
        )
    }

    pub fn trash(rel: &str, is_dir: bool) -> Self {
        Self::blank(
            DialogKind::Trash {
                rel: rel.to_string(),
                is_dir,
            },
            String::new(),
        )
    }

    /// Link quebrado: o campo nasce com o alvo sugerido (editável), como
    /// no painel de Conexões do egui (`Dialog::Link`).
    pub fn link(target: &str, from: &str) -> Self {
        Self::blank(
            DialogKind::Link {
                target: target.to_string(),
                from: from.to_string(),
            },
            target.to_string(),
        )
    }

    /// Mover: destino inicial é a pasta atual do item (mover para cá é
    /// no-op no serviço); `dirs` vem da árvore no momento da abertura.
    pub fn move_(rel: &str, is_dir: bool, dirs: Vec<String>) -> Self {
        let mut d = Self::blank(
            DialogKind::Move {
                rel: rel.to_string(),
                is_dir,
            },
            String::new(),
        );
        d.destination = parent_dir(rel);
        d.dirs = dirs;
        d
    }

    pub fn title(&self) -> String {
        match &self.kind {
            DialogKind::NewNote { .. } => "Nova nota".to_string(),
            DialogKind::NewFolder { .. } => "Nova pasta".to_string(),
            DialogKind::Rename { is_dir, .. } => {
                format!("Renomear {}", if *is_dir { "pasta" } else { "nota" })
            }
            DialogKind::Trash { is_dir, .. } => {
                format!(
                    "Mover {} para a lixeira?",
                    if *is_dir { "pasta" } else { "nota" }
                )
            }
            DialogKind::Move { is_dir, .. } => {
                format!("Mover {}?", if *is_dir { "pasta" } else { "nota" })
            }
            DialogKind::Link { .. } => "Link para nota inexistente".to_string(),
        }
    }

    /// Caminho do item sob o título (renomear/lixeira/mover), como no egui.
    /// No link quebrado: a frase do egui sobre criar ao lado da origem.
    pub fn hint(&self) -> Option<String> {
        match &self.kind {
            DialogKind::Rename { rel, .. }
            | DialogKind::Trash { rel, .. }
            | DialogKind::Move { rel, .. } => Some(rel.clone()),
            DialogKind::Link { from, .. } => Some(format!(
                "Nenhuma nota com esse nome existe. Criar na mesma pasta de {}?",
                note_title(from)
            )),
            _ => None,
        }
    }

    /// Rótulo do campo de texto; `None` nos diálogos sem campo (lixeira).
    pub fn field_label(&self) -> Option<&'static str> {
        match &self.kind {
            DialogKind::NewNote { .. } => Some("Nome da nota:"),
            DialogKind::NewFolder { .. } => Some("Nome da pasta:"),
            DialogKind::Rename { .. } => Some("Novo nome:"),
            DialogKind::Link { .. } => Some("Nome da nota:"),
            _ => None,
        }
    }

    /// Consequência escrita sob o caminho (só a lixeira, como no egui).
    pub fn consequence(&self) -> Option<&'static str> {
        match &self.kind {
            DialogKind::Trash { .. } => {
                Some("O item vai para a pasta .nexus/trash do vault e pode ser recuperado.")
            }
            _ => None,
        }
    }

    pub fn confirm_label(&self) -> &'static str {
        match &self.kind {
            DialogKind::NewNote { .. } | DialogKind::NewFolder { .. } => "Criar",
            DialogKind::Rename { .. } => "Renomear",
            DialogKind::Trash { .. } => "Mover para a lixeira",
            DialogKind::Move { .. } => "Mover",
            DialogKind::Link { .. } => "Criar nota",
        }
    }

    /// Lixeira é o único confirmar destrutivo (botão Danger).
    pub fn confirm_danger(&self) -> bool {
        matches!(self.kind, DialogKind::Trash { .. })
    }

    /// Destino inválido do mover: pasta para dentro dela mesma ou de um
    /// descendente (mesma regra do diálogo do egui).
    pub fn move_invalid(&self) -> bool {
        match &self.kind {
            DialogKind::Move { rel, is_dir, .. } => {
                *is_dir
                    && !self.destination.is_empty()
                    && (self.destination == *rel
                        || self.destination.starts_with(&format!("{rel}/")))
            }
            _ => false,
        }
    }

    /// Erro de validação atual (a tela mostra; o confirmar fica desabilitado).
    /// Textos fiéis aos toasts do egui para nome vazio.
    pub fn validation_error(&self) -> Option<String> {
        match &self.kind {
            DialogKind::NewNote { .. } if self.value.trim().is_empty() => {
                Some("Dê um nome à nota".to_string())
            }
            DialogKind::NewFolder { .. } if self.value.trim().is_empty() => {
                Some("Dê um nome à pasta".to_string())
            }
            DialogKind::Rename { .. } if self.value.trim().is_empty() => {
                Some("O nome não pode ficar vazio".to_string())
            }
            DialogKind::Move { .. } if self.move_invalid() => {
                Some("Escolha uma pasta fora da pasta selecionada.".to_string())
            }
            DialogKind::Link { .. } if self.value.trim().is_empty() => {
                Some("Dê um nome à nota".to_string())
            }
            _ => None,
        }
    }

    /// O plano do confirmar, ou `None` quando a validação barra. Só o dono
    /// chama isto — abrir o diálogo e cancelar nunca produz plano executado.
    pub fn plan(&self) -> Option<DialogSubmit> {
        if self.validation_error().is_some() {
            return None;
        }
        let name = self.value.trim().to_string();
        Some(match &self.kind {
            DialogKind::NewNote { parent } => DialogSubmit::CreateNote {
                parent: parent.clone(),
                name,
                template: self.template.clone(),
            },
            DialogKind::NewFolder { parent } => DialogSubmit::CreateFolder {
                parent: parent.clone(),
                name,
            },
            DialogKind::Rename { rel, .. } => DialogSubmit::Rename {
                rel: rel.clone(),
                name,
            },
            DialogKind::Trash { rel, .. } => DialogSubmit::Trash { rel: rel.clone() },
            DialogKind::Move { rel, .. } => DialogSubmit::Move {
                rel: rel.clone(),
                destination: self.destination.clone(),
            },
            DialogKind::Link { from, .. } => DialogSubmit::CreateLink {
                target: name,
                from: from.clone(),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_note_dialog_validates_name_and_plans() {
        let templates = vec![("Modelos/base.md".to_string(), "base.md".to_string())];
        let mut d = DialogState::new_note("pasta", templates);
        assert_eq!(d.title(), "Nova nota");
        assert_eq!(d.field_label(), Some("Nome da nota:"));
        assert_eq!(d.confirm_label(), "Criar");
        assert!(!d.confirm_danger());
        // Sem nome: validação barra e nenhum plano sai.
        assert_eq!(d.validation_error().as_deref(), Some("Dê um nome à nota"));
        assert_eq!(d.plan(), None);
        // Com nome (e template escolhido): plano completo.
        d.value = "minha nota".to_string();
        d.cursor = d.value.len();
        d.template = Some("Modelos/base.md".to_string());
        assert_eq!(
            d.plan(),
            Some(DialogSubmit::CreateNote {
                parent: "pasta".to_string(),
                name: "minha nota".to_string(),
                template: Some("Modelos/base.md".to_string()),
            })
        );
    }

    #[test]
    fn rename_dialog_starts_from_current_title() {
        let d = DialogState::rename("pasta/antigo.md", false);
        assert_eq!(d.title(), "Renomear nota");
        assert_eq!(d.value, "antigo");
        assert_eq!(d.cursor, "antigo".len());
        assert_eq!(d.hint().as_deref(), Some("pasta/antigo.md"));
        assert_eq!(
            d.plan(),
            Some(DialogSubmit::Rename {
                rel: "pasta/antigo.md".to_string(),
                name: "antigo".to_string(),
            })
        );
        let dir = DialogState::rename("pasta", true);
        assert_eq!(dir.title(), "Renomear pasta");
        assert_eq!(dir.value, "pasta");
    }

    #[test]
    fn trash_dialog_is_danger_and_only_plans_on_confirm() {
        let d = DialogState::trash("pasta/nota.md", false);
        assert_eq!(d.title(), "Mover nota para a lixeira?");
        assert!(d.confirm_danger());
        assert_eq!(d.confirm_label(), "Mover para a lixeira");
        assert!(d.consequence().unwrap().contains(".nexus/trash"));
        assert_eq!(d.field_label(), None);
        assert_eq!(d.validation_error(), None);
        // O plano existe como dado, mas nada executa até o dono chamá-lo —
        // o teste de integração do shell prova que o arquivo só sai no submit.
        assert_eq!(
            d.plan(),
            Some(DialogSubmit::Trash {
                rel: "pasta/nota.md".to_string()
            })
        );
    }

    #[test]
    fn move_dialog_defaults_to_parent_and_blocks_descendants() {
        let dirs = vec!["pasta".to_string(), "pasta/sub".to_string()];
        let d = DialogState::move_("pasta/outra/nota.md", false, dirs.clone());
        assert_eq!(d.destination, "pasta/outra");
        assert!(!d.move_invalid());
        assert_eq!(
            d.plan(),
            Some(DialogSubmit::Move {
                rel: "pasta/outra/nota.md".to_string(),
                destination: "pasta/outra".to_string()
            })
        );
        // Pasta para dentro de si ou de descendente: inválido, sem plano.
        let mut d = DialogState::move_("pasta", true, dirs);
        d.destination = "pasta/sub".to_string();
        assert!(d.move_invalid());
        assert_eq!(
            d.validation_error().as_deref(),
            Some("Escolha uma pasta fora da pasta selecionada.")
        );
        assert_eq!(d.plan(), None);
        d.destination = String::new();
        assert!(!d.move_invalid());
        assert!(d.plan().is_some());
    }

    #[test]
    fn link_dialog_suggests_target_editable_and_plans_create() {
        let mut d = DialogState::link("rascunho", "pasta/viagem.md");
        assert_eq!(d.title(), "Link para nota inexistente");
        // Alvo sugerido editável no campo, origem nomeada na dica.
        assert_eq!(d.value, "rascunho");
        assert_eq!(d.cursor, "rascunho".len());
        assert_eq!(d.field_label(), Some("Nome da nota:"));
        assert_eq!(d.confirm_label(), "Criar nota");
        assert!(d.hint().unwrap().contains("viagem"), "{:?}", d.hint());
        assert_eq!(
            d.plan(),
            Some(DialogSubmit::CreateLink {
                target: "rascunho".to_string(),
                from: "pasta/viagem.md".to_string(),
            })
        );
        // Editar o alvo muda o plano; apagar tudo barra sem plano.
        d.value = "  destino final  ".to_string();
        assert_eq!(
            d.plan(),
            Some(DialogSubmit::CreateLink {
                target: "destino final".to_string(),
                from: "pasta/viagem.md".to_string(),
            })
        );
        d.value = "   ".to_string();
        assert_eq!(d.validation_error().as_deref(), Some("Dê um nome à nota"));
        assert_eq!(d.plan(), None);
    }

    #[test]
    fn parent_dir_and_empty_folder_name() {
        assert_eq!(parent_dir("a/b/c.md"), "a/b");
        assert_eq!(parent_dir("c.md"), "");
        let mut d = DialogState::new_folder("");
        assert_eq!(d.validation_error().as_deref(), Some("Dê um nome à pasta"));
        d.value = "  ".to_string();
        assert_eq!(d.plan(), None);
    }
}
