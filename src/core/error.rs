use std::fmt;

/// Typed error returned across `lizardrs` public APIs.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LizardError {
    Io(String),
    Config(String),
    UnknownExtension(String),
    InvalidOption(String),
    Parse(String),
    Git(String),
    Cache(String),
    Internal(String),
}

impl LizardError {
    pub fn message(&self) -> &str {
        match self {
            Self::Io(msg)
            | Self::Config(msg)
            | Self::UnknownExtension(msg)
            | Self::InvalidOption(msg)
            | Self::Parse(msg)
            | Self::Git(msg)
            | Self::Cache(msg)
            | Self::Internal(msg) => msg,
        }
    }
}

impl fmt::Display for LizardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for LizardError {}

impl From<String> for LizardError {
    fn from(message: String) -> Self {
        Self::Internal(message)
    }
}

impl From<&str> for LizardError {
    fn from(message: &str) -> Self {
        Self::Internal(message.to_owned())
    }
}

impl From<std::io::Error> for LizardError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}
