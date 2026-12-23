use std::{error::Error, fmt};

/// Why the generator could not do what it was asked, for a person to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodegenError(pub(crate) String);

impl CodegenError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for CodegenError {}
