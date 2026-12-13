//! Operações de vault e de arquivo (spec F4 §3.3) — sem toolkit.
//!
//! Espelha `nexus-storage::vault` + `app.rs` (criar, renomear, duplicar,
//! mover, lixeira, nota diária, templates e link quebrado), devolvendo sempre
//! o `rel` criado/afetado. Colisões são resolvidas **no serviço**, com a mesma
//! regra da referência (sufixo numérico, `nota 1.md`), e nomes/topos inválidos viram
//! [`ServiceError`] tipado.
//!
//! Abas são do frontend: renomear/mover/lixeira não mexem em aba nenhuma aqui.
//! O serviço emite [`ServiceEvent::VaultChanged`] com o `rel` novo (ou o
//! removido) e o shell GPUI decide fechar/reabrir/re-enfileirar.
//!
//! Depois de cada mutação o índice do serviço é re-sincronizado com o vault
//! (inclusive SQLite, via `IndexWithSqlite::open_and_sync`) e a `revision`
//! muda, então `search`/`note_meta`/`connections` enxergam o resultado.

use crate::events::ServiceEvent;
use crate::service::{EditorService, ServiceError};
use nexus_core::clock;
use nexus_storage::vault;
use std::path::{Path, PathBuf};

pub use nexus_storage::vault::TrashEntry;

impl EditorService {
    /// Cria um vault novo (pasta + sementes) sob `parent`, numerando colisões
    /// como o Welcome de referência (`nome 1`).
    pub fn create_vault(&self, parent: &Path, name: &str) -> Result<PathBuf, ServiceError> {
        let clean = name.trim();
        if clean.is_empty() {
            return Err(ServiceError::InvalidName {
                name: name.to_string(),
            });
        }
        let mut folder = parent.join(clean);
        let mut n = 1;
        while folder.exists() {
            folder = parent.join(format!("{clean} {n}"));
            n += 1;
        }
        std::fs::create_dir_all(&folder).map_err(|e| ServiceError::Io(e.to_string()))?;
        // O seed recria a pasta; remove a sonda para não deixar lixo.
        let _ = std::fs::remove_dir_all(&folder);
        vault::seed_new_vault(&folder)?;
        Ok(folder)
    }

    /// Cria uma nota em `parent` (rel de pasta; `""` = raiz). Com `template`,
    /// expande `{{title}}`/`{{date}}`/`{{now}}` com o nome pedido — mesmo que
    /// a colisão numere o arquivo no disco.
    pub fn create_note(
        &mut self,
        parent: &str,
        name: &str,
        template: Option<&str>,
    ) -> Result<String, ServiceError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(ServiceError::InvalidName {
                name: name.to_string(),
            });
        }
        let parent_path = self.vault().absolute(parent)?;
        if !parent_path.is_dir() {
            return Err(ServiceError::NotADirectory {
                rel: parent.to_string(),
            });
        }
        let content = match template {
            Some(template_rel) => {
                let title = trimmed
                    .strip_suffix(".md")
                    .or_else(|| trimmed.strip_suffix(".MD"))
                    .unwrap_or(trimmed);
                self.expand_template(template_rel, title, &vault::today_key())?
            }
            None => String::new(),
        };
        let rel = self
            .vault_mut()
            .create_note_with_content(parent, name, &content)?;
        self.after_create(&rel, parent);
        Ok(rel)
    }

    /// Cria uma pasta em `parent` (colisão vira `nome 1`).
    pub fn create_folder(&mut self, parent: &str, name: &str) -> Result<String, ServiceError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(ServiceError::InvalidName {
                name: name.to_string(),
            });
        }
        let parent_path = self.vault().absolute(parent)?;
        if !parent_path.is_dir() {
            return Err(ServiceError::NotADirectory {
                rel: parent.to_string(),
            });
        }
        let rel = self.vault_mut().create_folder(parent, name)?;
        self.after_create(&rel, parent);
        Ok(rel)
    }

    /// Renomeia item (nota ou pasta) e devolve o **novo** rel. Atualiza índice,
    /// caminhos guardados no workspace e emite `VaultChanged`.
    pub fn rename_item(&mut self, rel: &str, new_name: &str) -> Result<String, ServiceError> {
        if new_name.trim().is_empty() {
            return Err(ServiceError::InvalidName {
                name: new_name.to_string(),
            });
        }
        if !self.vault().absolute(rel)?.exists() {
            return Err(ServiceError::NotFound {
                rel: rel.to_string(),
            });
        }
        let new_rel = self.vault_mut().rename(rel, new_name)?;
        if new_rel != rel {
            self.rewrite_workspace_paths(rel, Some(&new_rel));
            self.resync_index_from_vault();
            self.push_event(ServiceEvent::VaultChanged {
                rel: new_rel.clone(),
            });
        }
        Ok(new_rel)
    }

    /// Duplica uma nota (colisão vira `nota 1`). Pastas não são duplicadas.
    pub fn duplicate_item(&mut self, rel: &str) -> Result<String, ServiceError> {
        let path = self.vault().absolute(rel)?;
        if !path.exists() {
            return Err(ServiceError::NotFound {
                rel: rel.to_string(),
            });
        }
        if path.is_dir() {
            return Err(ServiceError::NotANote {
                rel: rel.to_string(),
            });
        }
        let new_rel = self.vault_mut().duplicate(rel)?;
        self.resync_index_from_vault();
        self.push_event(ServiceEvent::VaultChanged {
            rel: new_rel.clone(),
        });
        Ok(new_rel)
    }

    /// Move item para `destination` (rel de pasta) e devolve o novo rel; mover
    /// para a mesma pasta é no-op e devolve o rel original.
    pub fn move_item(&mut self, rel: &str, destination: &str) -> Result<String, ServiceError> {
        let source = self.vault().absolute(rel)?;
        if !source.exists() {
            return Err(ServiceError::NotFound {
                rel: rel.to_string(),
            });
        }
        let dest_dir = self.vault().absolute(destination)?;
        if !dest_dir.is_dir() {
            return Err(ServiceError::NotADirectory {
                rel: destination.to_string(),
            });
        }
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.is_empty() {
            return Err(ServiceError::InvalidPath {
                rel: rel.to_string(),
            });
        }
        if source.parent() == Some(dest_dir.as_path()) || dest_dir.join(&name) == source {
            return Ok(rel.to_string());
        }
        // Mesma regra de colisão da referência: sufixo numérico antes da extensão.
        let mut target = dest_dir.join(&name);
        let mut n = 1;
        while target.exists() {
            let stem = Path::new(&name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| name.clone());
            let ext = Path::new(&name)
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_default();
            target = if ext.is_empty() {
                dest_dir.join(format!("{stem} {n}"))
            } else {
                dest_dir.join(format!("{stem} {n}.{ext}"))
            };
            n += 1;
        }
        std::fs::rename(&source, &target).map_err(|e| ServiceError::Io(e.to_string()))?;
        self.vault_mut().rescan();
        let new_rel = self
            .vault()
            .rel_of(&target)
            .ok_or_else(|| ServiceError::InvalidPath {
                rel: target.to_string_lossy().to_string(),
            })?;
        self.rewrite_workspace_paths(rel, Some(&new_rel));
        self.workspace_expand(destination);
        self.resync_index_from_vault();
        self.push_event(ServiceEvent::VaultChanged {
            rel: new_rel.clone(),
        });
        Ok(new_rel)
    }

    /// Move o item para a lixeira do vault (recuperável em
    /// `.nexus/trash`); remove do índice e dos caminhos guardados.
    pub fn trash_item(&mut self, rel: &str) -> Result<(), ServiceError> {
        if !self.vault().absolute(rel)?.exists() {
            return Err(ServiceError::NotFound {
                rel: rel.to_string(),
            });
        }
        self.vault_mut().trash(rel)?;
        self.rewrite_workspace_paths(rel, None);
        self.resync_index_from_vault();
        self.push_event(ServiceEvent::VaultChanged {
            rel: rel.to_string(),
        });
        Ok(())
    }

    /// Itens da lixeira, mais recentes primeiro.
    pub fn trash_entries(&self) -> Result<Vec<TrashEntry>, ServiceError> {
        Ok(self.vault().trash_entries()?)
    }

    /// Restaura um item da lixeira e devolve onde ele caiu (pode ganhar sufixo
    /// numérico se o caminho original voltou a existir).
    pub fn restore_trash(&mut self, trash_name: &str) -> Result<String, ServiceError> {
        let rel = self.vault_mut().restore_trash(trash_name)?;
        self.resync_index_from_vault();
        self.push_event(ServiceEvent::VaultChanged { rel: rel.clone() });
        Ok(rel)
    }

    /// Apaga um item da lixeira para sempre.
    pub fn purge_trash(&mut self, trash_name: &str) -> Result<(), ServiceError> {
        self.vault_mut().purge_trash(trash_name)?;
        Ok(())
    }

    /// Abre (ou cria) a nota diária de `on` (`YYYY-MM-DD`; `None` = hoje).
    ///
    /// Pasta e template vêm das settings (`daily_folder`/`daily_template`);
    /// nota existente **nunca** é reescrita. Template configurado e ausente é
    /// erro (nada é tocado no disco), como na referência.
    pub fn open_daily(&mut self, on: Option<&str>) -> Result<String, ServiceError> {
        let key = on.map(|s| s.to_string()).unwrap_or_else(vault::today_key);
        let folder = self.settings_ref().daily_folder.clone();
        let template = self.settings_ref().daily_template.clone();
        let rel = format!("{folder}/{key}.md");
        if self.vault().notes.contains_key(&rel) {
            return Ok(rel);
        }
        let content = match template {
            Some(template_rel) => self.expand_template(&template_rel, &key, &key)?,
            None => format!("# {key}\n\n## Hoje\n\n- [ ] \n\n## Notas\n\n\n#diário\n"),
        };
        if !self.vault().root.join(&folder).is_dir() {
            self.vault_mut().create_folder("", &folder)?;
        }
        self.vault().save(&rel, &content)?;
        self.vault_mut().rescan();
        self.workspace_expand(&folder);
        self.resync_index_from_vault();
        self.push_event(ServiceEvent::VaultChanged { rel: rel.clone() });
        Ok(rel)
    }

    /// Templates descobertos na pasta configurada, como `(rel, rótulo)`.
    pub fn templates(&self) -> Vec<(String, String)> {
        let folder = self.settings_ref().templates_folder.clone();
        let prefix = format!("{folder}/");
        self.vault()
            .notes
            .keys()
            .filter(|rel| rel.len() > prefix.len() && rel.starts_with(&prefix))
            .map(|rel| (rel.clone(), rel[prefix.len()..].to_string()))
            .collect()
    }

    /// Cria a nota de um link quebrado na mesma pasta da nota de origem
    /// (diálogo Link da referência).
    pub fn create_link_note(&mut self, target: &str, from: &str) -> Result<String, ServiceError> {
        let folder = from.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        let name = target.rsplit('/').next().unwrap_or(target);
        self.create_note(folder, name, None)
    }

    /// Resolve um alvo de `[[link]]` a partir da nota de origem.
    pub fn resolve_link(&self, target: &str, from_rel: &str) -> Option<String> {
        self.vault().resolve_link(target, from_rel)
    }

    // ------------------------------------------------------------ internos

    /// Lê o template do disco e expande os placeholders do core.
    fn expand_template(
        &self,
        template_rel: &str,
        title: &str,
        date_key: &str,
    ) -> Result<String, ServiceError> {
        let raw = self.vault().load(template_rel)?;
        let now = nexus_storage::settings::now_secs();
        Ok(nexus_core::markdown::expand_template(
            &raw,
            title,
            date_key,
            &clock::timestamp(now),
        ))
    }

    fn after_create(&mut self, rel: &str, parent: &str) {
        self.workspace_expand(parent);
        self.workspace_expand(rel);
        self.resync_index_from_vault();
        self.push_event(ServiceEvent::VaultChanged {
            rel: rel.to_string(),
        });
    }
}

/// Ajuda de leitura para testes: o vault é sempre um diretório temporário.
#[cfg(test)]
pub(crate) fn open_temp_vault(dir: &Path) -> nexus_storage::vault::Vault {
    nexus_storage::vault::Vault::open(dir.to_path_buf()).expect("vault temporário")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_storage::settings::{Settings, WorkspaceState};

    fn temp_dir(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "nexus-service-f4v-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn service(tag: &str) -> (EditorService, PathBuf) {
        let dir = temp_dir(tag);
        std::fs::write(dir.join("a.md"), "# A\n\nconteúdo de a\n").unwrap();
        std::fs::write(dir.join("b.md"), "# B\n\nveja [[a]]\n").unwrap();
        let settings = dir.join(".perfil/settings.json");
        (
            EditorService::new_with_settings_path(open_temp_vault(&dir), settings),
            dir,
        )
    }

    #[test]
    fn create_vault_numbers_collisions_and_rejects_empty_name() {
        let (service, dir) = service("create-vault");
        let parent = dir.join("novos");
        std::fs::create_dir_all(&parent).unwrap();

        let first = service.create_vault(&parent, "meu vault").unwrap();
        assert!(first.join("Bem-vindo ao NEXUS.md").exists());
        let second = service.create_vault(&parent, "meu vault").unwrap();
        assert_eq!(second.file_name().unwrap(), "meu vault 1");

        assert!(matches!(
            service.create_vault(&parent, "   "),
            Err(ServiceError::InvalidName { .. })
        ));
    }

    #[test]
    fn create_note_and_folder_resolve_collisions_and_type_errors() {
        let (mut service, dir) = service("create");

        assert_eq!(service.create_note("", "ideia", None).unwrap(), "ideia.md");
        assert!(dir.join("ideia.md").exists());
        assert_eq!(
            service.create_note("", "ideia", None).unwrap(),
            "ideia 1.md"
        );
        assert_eq!(
            service.create_note("", "Outra.md", None).unwrap(),
            "Outra.md"
        );

        assert_eq!(service.create_folder("", "Pasta").unwrap(), "Pasta");
        assert_eq!(service.create_folder("", "Pasta").unwrap(), "Pasta 1");

        assert!(matches!(
            service.create_note("", "  ", None),
            Err(ServiceError::InvalidName { .. })
        ));
        assert!(matches!(
            service.create_note("nao-existe", "x", None),
            Err(ServiceError::NotADirectory { .. })
        ));
        assert!(matches!(
            service.create_folder("nao-existe", "x"),
            Err(ServiceError::NotADirectory { .. })
        ));

        // O índice do serviço acompanha a criação.
        assert!(service.note_meta("ideia.md").is_some());
        assert!(service
            .poll_events()
            .iter()
            .any(|event| matches!(event, ServiceEvent::VaultChanged { rel } if rel == "ideia.md")));
    }

    #[test]
    fn create_note_expands_template_with_requested_title() {
        let (mut service, dir) = service("template");
        std::fs::write(dir.join("tpl.md"), "# {{title}}\n\n- [ ] revisar\n").unwrap();

        let rel = service
            .create_note("", "Com Template", Some("tpl.md"))
            .unwrap();
        assert_eq!(rel, "Com Template.md");
        assert_eq!(
            std::fs::read_to_string(dir.join(&rel)).unwrap(),
            "# Com Template\n\n- [ ] revisar\n"
        );

        // Template colidente: o título expandido é o pedido, o arquivo ganha sufixo.
        let rel = service
            .create_note("", "Com Template", Some("tpl.md"))
            .unwrap();
        assert_eq!(rel, "Com Template 1.md");
        assert!(std::fs::read_to_string(dir.join(&rel))
            .unwrap()
            .starts_with("# Com Template\n"));

        assert!(matches!(
            service.create_note("", "Sem Template", Some("sumiu.md")),
            Err(ServiceError::Io(_))
        ));
    }

    #[test]
    fn rename_returns_new_rel_emits_event_and_rewrites_workspace() {
        let (mut service, dir) = service("rename");
        let state = WorkspaceState {
            last_note: Some("a.md".into()),
            expanded: vec!["a.md".into()],
            favorites: vec!["a.md".into()],
            recent_notes: vec!["a.md".into()],
            ..WorkspaceState::default()
        };
        service.remember_workspace(&dir, &state).unwrap();

        let new_rel = service.rename_item("a.md", "Renomeada").unwrap();
        assert_eq!(new_rel, "Renomeada.md");
        assert!(!dir.join("a.md").exists());
        assert!(dir.join("Renomeada.md").exists());

        let events = service.poll_events();
        assert!(events.iter().any(
            |event| matches!(event, ServiceEvent::VaultChanged { rel } if rel == "Renomeada.md")
        ));

        assert!(service.note_meta("Renomeada.md").is_some());
        assert!(service.note_meta("a.md").is_none());

        let ws = service.workspace_state(&dir);
        assert_eq!(ws.last_note.as_deref(), Some("Renomeada.md"));
        assert_eq!(ws.favorites, vec!["Renomeada.md".to_string()]);
        assert_eq!(ws.recent_notes, vec!["Renomeada.md".to_string()]);
        assert_eq!(ws.expanded, vec!["Renomeada.md".to_string()]);

        assert!(matches!(
            service.rename_item("nada.md", "x"),
            Err(ServiceError::NotFound { .. })
        ));
        assert!(matches!(
            service.rename_item("b.md", "  "),
            Err(ServiceError::InvalidName { .. })
        ));
    }

    #[test]
    fn duplicate_and_move_return_new_rels() {
        let (mut service, dir) = service("move");
        assert_eq!(service.create_folder("", "Destino").unwrap(), "Destino");

        let dup = service.duplicate_item("a.md").unwrap();
        assert_eq!(dup, "a 1.md");
        assert!(dir.join("a 1.md").exists());

        let moved = service.move_item("a 1.md", "Destino").unwrap();
        assert_eq!(moved, "Destino/a 1.md");
        assert!(dir.join("Destino/a 1.md").exists());
        assert!(!dir.join("a 1.md").exists());
        assert!(service.note_meta("Destino/a 1.md").is_some());

        // Mesma pasta é no-op.
        assert_eq!(service.move_item("b.md", "").unwrap(), "b.md");
        assert!(matches!(
            service.move_item("a.md", "nao-existe"),
            Err(ServiceError::NotADirectory { .. })
        ));
        assert!(matches!(
            service.duplicate_item("Destino"),
            Err(ServiceError::NotANote { .. })
        ));
    }

    #[test]
    fn trash_lifecycle_create_list_restore_purge() {
        let (mut service, dir) = service("trash");

        service.trash_item("a.md").unwrap();
        assert!(!dir.join("a.md").exists());
        let entries = service.trash_entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].original_rel.as_deref(), Some("a.md"));
        assert!(matches!(
            service.poll_events().as_slice(),
            [ServiceEvent::VaultChanged { rel }] if rel == "a.md"
        ));
        assert!(service.note_meta("a.md").is_none());

        let trash_name = entries[0].trash_name.clone();
        let restored = service.restore_trash(&trash_name).unwrap();
        assert_eq!(restored, "a.md");
        assert!(dir.join("a.md").exists());
        assert!(service.note_meta("a.md").is_some());
        assert!(service.trash_entries().unwrap().is_empty());

        service.trash_item("a.md").unwrap();
        let trash_name = service.trash_entries().unwrap()[0].trash_name.clone();
        service.purge_trash(&trash_name).unwrap();
        assert!(service.trash_entries().unwrap().is_empty());

        assert!(matches!(
            service.trash_item("nada.md"),
            Err(ServiceError::NotFound { .. })
        ));
    }

    #[test]
    fn open_daily_respects_folder_and_template_and_never_rewrites() {
        let (mut service, dir) = service("daily");
        std::fs::write(dir.join("tpl.md"), "# {{title}}\n\nData: {{date}}\n").unwrap();
        let mut settings: Settings = service.settings().clone();
        settings.daily_folder = "Diario".into();
        settings.daily_template = Some("tpl.md".into());
        service.save_settings(&settings).unwrap();

        let rel = service.open_daily(Some("2026-12-13")).unwrap();
        assert_eq!(rel, "Diario/2026-12-13.md");
        let content = std::fs::read_to_string(dir.join(&rel)).unwrap();
        assert_eq!(content, "# 2026-12-13\n\nData: 2026-12-13\n");
        assert!(service.note_meta(&rel).is_some());

        // Nota existente não é reescrita, mesmo com outro template configurado.
        std::fs::write(dir.join(&rel), "# escrito à mão\n").unwrap();
        service.vault_mut().rescan();
        assert_eq!(service.open_daily(Some("2026-12-13")).unwrap(), rel);
        assert_eq!(
            std::fs::read_to_string(dir.join(&rel)).unwrap(),
            "# escrito à mão\n"
        );

        // Sem template configurado: conteúdo embutido, pasta criada.
        let mut settings = service.settings().clone();
        settings.daily_folder = "Dia".into();
        settings.daily_template = None;
        service.save_settings(&settings).unwrap();
        let rel = service.open_daily(Some("2026-12-14")).unwrap();
        let content = std::fs::read_to_string(dir.join(&rel)).unwrap();
        assert!(content.contains("# 2026-12-14"));
        assert!(content.contains("#diário"));
    }

    #[test]
    fn templates_lists_configured_folder_as_rels_and_labels() {
        let dir = temp_dir("tpl-list");
        std::fs::create_dir_all(dir.join("Templates")).unwrap();
        std::fs::write(dir.join("Templates/nota.md"), "# Modelo\n").unwrap();
        std::fs::write(dir.join("Templates/diaria.md"), "# Diária\n").unwrap();
        let settings = dir.join(".perfil/settings.json");
        let service = EditorService::new_with_settings_path(open_temp_vault(&dir), settings);

        assert_eq!(
            service.templates(),
            vec![
                ("Templates/diaria.md".to_string(), "diaria.md".to_string()),
                ("Templates/nota.md".to_string(), "nota.md".to_string()),
            ]
        );
    }

    #[test]
    fn create_link_note_creates_beside_source_and_resolve_link_finds_it() {
        let (mut service, _dir) = service("link");
        service.create_folder("", "pasta").unwrap();
        service.create_note("pasta", "viagem", None).unwrap();

        let rel = service
            .create_link_note("receitas", "pasta/viagem.md")
            .unwrap();
        assert_eq!(rel, "pasta/receitas.md");
        assert_eq!(
            service
                .resolve_link("receitas", "pasta/viagem.md")
                .as_deref(),
            Some("pasta/receitas.md")
        );
        assert_eq!(
            service
                .resolve_link("Viagem", "pasta/receitas.md")
                .as_deref(),
            Some("pasta/viagem.md")
        );
        assert_eq!(service.resolve_link("nao-existe", "pasta/viagem.md"), None);
    }
}
