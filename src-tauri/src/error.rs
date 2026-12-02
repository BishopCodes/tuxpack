use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Msg(String),
    #[error(
        "CurseForge rejected the API key. It needs a Core API key from console.curseforge.com \
         (starts with $2a$10$), not an upload token from your account settings. A key that was just \
         created or regenerated can take a few minutes to start working."
    )]
    Forbidden,
    /// The user cancelled an install; the frontend matches on this exact message.
    #[error("Cancelled")]
    Cancelled,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("bad addon archive: {0}")]
    Zip(#[from] zip::result::ZipError),
}

impl Error {
    pub fn msg(s: impl Into<String>) -> Self {
        Error::Msg(s.into())
    }
}

// Tauri sends command errors to the frontend as JSON, so serialize as the message string.
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
