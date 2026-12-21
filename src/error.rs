use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Message(String),

    #[error("Movie file not found: {0}")]
    MovieNotFound(PathBuf),

    #[error("Unsupported language '{0}'. Supported: en, ro, es, de, it, pt, fr, cs, ru, hu, all")]
    UnsupportedLanguage(String),

    #[error("No subtitles found for: {0}")]
    NoResults(String),

    #[error("All subtitle candidates failed to download or extract")]
    AllCandidatesFailed,

    #[error("Input exceeds the {max_bytes}-byte limit")]
    InputTooLarge { max_bytes: usize },

    #[error("Archive contains more than {limit} entries")]
    TooManyEntries { limit: usize },

    #[error("Archive uncompressed size exceeds the {limit}-byte limit")]
    ArchiveTooLarge { limit: u64 },

    #[error(
        "No subtitles found in the requested language; use --allow-other-languages to override"
    )]
    LanguageMismatch,

    #[error("No relevant subtitle candidates found")]
    NoRelevantCandidates,

    #[error("No candidates with compatible FPS; use --allow-fps-mismatch to override")]
    IncompatibleFps,

    #[error("Destination exists: {0}; use --force to overwrite")]
    DestinationExists(PathBuf),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("{tool} failed: {stderr}")]
    ToolFailed { tool: String, stderr: String },

    #[error("{tool} not found. {hint}")]
    ToolMissing { tool: String, hint: String },

    #[error("Failed to run {tool}: {source}")]
    ToolSpawn {
        tool: String,
        source: std::io::Error,
    },
}

impl Error {
    pub fn msg(text: impl Into<String>) -> Self {
        Error::Message(text.into())
    }
}

impl From<String> for Error {
    fn from(text: String) -> Self {
        Error::Message(text)
    }
}

impl From<&str> for Error {
    fn from(text: &str) -> Self {
        Error::Message(text.to_string())
    }
}
