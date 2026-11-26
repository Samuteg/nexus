//! Single error taxonomy at the UI boundary.
//!
//! Storage historically exposed `RepositoryError`, while UI call sites built
//! ad-hoc `String` messages. `AppError` is the one place where those map to a
//! stable, user-facing Portuguese message. It never leaks into `nexus-core`.

use nexus_storage::RepositoryError;
use std::fmt;

#[derive(Debug)]
pub enum AppError {
    Vault(String),
    Index(String),
    Save(String),
    Settings(String),
    Io(std::io::Error),
}

impl AppError {
    /// Short, actionable text suitable for a toast. The detail is kept in the
    /// `Display` text for logs and error banners.
    pub fn user_message(&self) -> &'static str {
        match self {
            AppError::Vault(_) => "Não foi possível acessar o vault",
            AppError::Index(_) => "Falha no índice de notas",
            AppError::Save(_) => "Falha ao salvar",
            AppError::Settings(_) => "Não foi possível salvar as configurações",
            AppError::Io(_) => "Erro de disco",
        }
    }

    pub fn detail(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Vault(e) => write!(f, "Vault: {e}"),
            AppError::Index(e) => write!(f, "Índice: {e}"),
            AppError::Save(e) => write!(f, "Salvamento: {e}"),
            AppError::Settings(e) => write!(f, "Configurações: {e}"),
            AppError::Io(e) => write!(f, "Disco: {e}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::Io(err)
    }
}

impl From<RepositoryError> for AppError {
    fn from(err: RepositoryError) -> Self {
        match err {
            RepositoryError::Vault(e) => AppError::Vault(e),
            RepositoryError::Index(e) => AppError::Index(e),
            RepositoryError::Serde(e) => AppError::Index(e.to_string()),
            RepositoryError::SaveQueue(e) => AppError::Save(e),
            RepositoryError::Settings(e) => AppError::Settings(e),
            RepositoryError::Io(e) => AppError::Io(e),
            RepositoryError::Sqlite(e) => AppError::Index(e.to_string()),
            RepositoryError::LockPoison => AppError::Index("bloqueio interno corrompido".into()),
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_storage_errors_to_stable_user_messages() {
        let err: AppError = RepositoryError::SaveQueue("fila fechada".into()).into();
        assert_eq!(err.user_message(), "Falha ao salvar");
        assert!(err.detail().contains("fila fechada"));

        let err: AppError = RepositoryError::Settings("sem permissão".into()).into();
        assert_eq!(
            err.user_message(),
            "Não foi possível salvar as configurações"
        );
    }

    #[test]
    fn maps_io_and_sqlite_errors() {
        let io = AppError::from(std::io::Error::new(std::io::ErrorKind::NotFound, "x"));
        assert_eq!(io.user_message(), "Erro de disco");
        let poison: AppError = RepositoryError::LockPoison.into();
        assert_eq!(poison.user_message(), "Falha no índice de notas");
    }
}
