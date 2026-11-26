//! Vault Service - Vault management operations.
//!
//! Handles opening, creating, closing, and synchronizing vaults.

use nexus_storage::{VaultFactory, VaultRepository};
use std::path::{Path, PathBuf};

/// Errors specific to vault operations
#[derive(Debug)]
pub enum VaultError {
    NotFound(String),
    Permission(String),
    AlreadyOpen(String),
    Io(std::io::Error),
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VaultError::NotFound(p) => write!(f, "Vault not found: {p}"),
            VaultError::Permission(e) => write!(f, "Permission denied: {e}"),
            VaultError::AlreadyOpen(name) => write!(f, "Vault already open: {name}"),
            VaultError::Io(e) => write!(f, "IO error: {e}"),
        }
    }
}

impl std::error::Error for VaultError {}

impl From<std::io::Error> for VaultError {
    fn from(e: std::io::Error) -> Self {
        VaultError::Io(e)
    }
}

/// VaultService handles vault lifecycle operations.
pub struct VaultService {
    vault: Option<Box<dyn VaultRepository>>,
}

impl VaultService {
    /// Creates a new VaultService with no vault open.
    pub fn new() -> Self {
        Self { vault: None }
    }

    /// Opens an existing vault at the given path.
    pub fn open(&mut self, path: PathBuf) -> Result<(), VaultError> {
        let vault = VaultFactory::open(path).map_err(|e| VaultError::NotFound(e.to_string()))?;
        self.vault = Some(vault);
        Ok(())
    }

    /// Creates a new vault with the given name in the parent directory.
    pub fn create(&mut self, parent: &Path, name: &str) -> Result<PathBuf, VaultError> {
        let vault_path = parent.join(name);
        // Ensure directory structure is created
        std::fs::create_dir_all(&vault_path).map_err(VaultError::from)?;
        Ok(vault_path)
    }

    /// Returns a reference to the currently open vault, if any.
    pub fn vault(&self) -> Option<&dyn VaultRepository> {
        self.vault.as_deref()
    }

    /// Closes the current vault, returning its path.
    pub fn close(&mut self) -> Option<PathBuf> {
        self.vault.take().map(|v| {
            let path = v.root().to_path_buf();
            // Perform any cleanup here
            path
        })
    }

    /// Returns true if a vault is currently open.
    pub fn has_vault(&self) -> bool {
        self.vault.is_some()
    }

    /// Returns the name of the open vault, if any.
    pub fn vault_name(&self) -> Option<&str> {
        self.vault.as_deref().map(|v| v.name())
    }
}

impl Default for VaultService {
    fn default() -> Self {
        Self::new()
    }
}
