//! ManageVault Use Case.
//!
//! Handles vault lifecycle: open, create, close, switch.

use crate::application::use_cases::UseCase;
use crate::application::ApplicationError;
use nexus_storage::{IndexRepository, VaultFactory, VaultRepository};
use std::path::PathBuf;

/// Parameters for ManageVault operations.
#[derive(Debug, Clone)]
pub enum ManageVaultParams {
    /// Open an existing vault
    Open { path: PathBuf },
    /// Create a new vault
    Create { parent: PathBuf, name: String },
    /// Close the current vault
    Close,
}

/// Result of vault management operations.
#[derive(Debug)]
pub enum ManageVaultResult {
    Opened { path: PathBuf, name: String },
    Created { path: PathBuf },
    Closed { path: Option<PathBuf> },
}

/// Use case: Manage vault lifecycle.
#[derive(Default)]
pub struct ManageVault {
    vault: Option<Box<dyn VaultRepository>>,
    index: Option<Box<dyn IndexRepository>>,
}

impl ManageVault {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_vault(vault: Box<dyn VaultRepository>, index: Box<dyn IndexRepository>) -> Self {
        Self {
            vault: Some(vault),
            index: Some(index),
        }
    }

    pub fn vault(&self) -> Option<&dyn VaultRepository> {
        self.vault.as_deref()
    }

    pub fn index(&self) -> Option<&dyn IndexRepository> {
        self.index.as_deref()
    }
}

impl UseCase<ManageVaultParams, ManageVaultResult> for ManageVault {
    fn execute(
        &mut self,
        params: ManageVaultParams,
    ) -> Result<ManageVaultResult, ApplicationError> {
        match params {
            ManageVaultParams::Open { path } => {
                let vault = VaultFactory::open(path.clone())
                    .map_err(|e| ApplicationError::Vault(format!("Failed to open vault: {e}")))?;
                let name = vault.name().to_string();
                self.vault = Some(vault);

                Ok(ManageVaultResult::Opened { path, name })
            }
            ManageVaultParams::Create { parent, name } => {
                let path = parent.join(&name);
                std::fs::create_dir_all(&path).map_err(ApplicationError::from)?;
                self.vault = None; // Would need to open after creation

                Ok(ManageVaultResult::Created { path })
            }
            ManageVaultParams::Close => {
                let path = self.vault.take().map(|v| {
                    let p = v.root().to_path_buf();
                    // Cleanup index if present
                    drop(self.index.take());
                    p
                });

                Ok(ManageVaultResult::Closed { path })
            }
        }
    }
}
