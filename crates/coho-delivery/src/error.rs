use std::{error::Error, fmt};

use serde_json::Value;

/// A refusal from the delivery API, or an answer the client could not read.
///
/// Branch on `code`, which is stable. The server's codes include `REF_NOT_FOUND`,
/// `KEY_REQUIRED`, `PROJECT_NOT_FOUND`, `INVALID_QUERY`, `RESOLUTION_LIMIT`,
/// `ARTIFACT_UNREADABLE`, and `POOL_UNAVAILABLE`; the last two are the server's problem, not
/// the request's. A preview adds `UNAUTHENTICATED`, for a token that has expired or been
/// revoked, and `ACCOUNT_SUSPENDED`, `ACCOUNT_CLOSED`, and `USER_SUSPENDED`. An answer that is
/// not a problem document, such as a proxy's error page, has the code `UNEXPECTED_RESPONSE`,
/// and a request that never got an answer `UNREACHABLE`.
///
/// An entry that does not exist is not an error: a read of one answers `None`.
#[derive(Clone)]
#[non_exhaustive]
pub struct DeliveryError {
    /// The HTTP status, or 0 when there was no answer.
    pub status: u16,
    /// Coho's code.
    pub code: String,
    /// The code, what the server said, and what to check.
    pub message: String,
    /// The problem document as the server sent it, when there was one.
    pub problem: Option<Box<Value>>,
}

impl DeliveryError {
    pub(crate) fn new(status: u16, code: &str, message: String, problem: Option<Value>) -> Self {
        Self {
            status,
            code: code.to_owned(),
            message,
            problem: problem.map(Box::new),
        }
    }
}

impl fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// The message, as `Display` writes it: a `main` that returns this error prints it with `Debug`,
/// and what it prints is for a person to read.
impl fmt::Debug for DeliveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Error for DeliveryError {}
