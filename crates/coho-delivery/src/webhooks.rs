//! Receiving Coho's webhooks: [`verify`] checks that a request is Coho's, signed as Standard
//! Webhooks signs, and answers its event.
//!
//! In an Axum handler, take the body as `Bytes`, last, after the headers:
//!
//! ```ignore
//! async fn receive(headers: HeaderMap, body: Bytes) -> StatusCode {
//!     match webhooks::verify(&body, &headers, &[&secret]) {
//!         Ok(event) => { /* … */ StatusCode::NO_CONTENT }
//!         Err(refused) => StatusCode::BAD_REQUEST,
//!     }
//! }
//! ```

use std::{
    error::Error,
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use http::HeaderMap;
use serde::Deserialize;
use serde_json::{Map, Value};
use sha2::Sha256;

/// How far `webhook-timestamp` may be from the receiver's clock, either way, in seconds.
pub const TOLERANCE_SECONDS: u64 = 300;

const HEADERS: [&str; 3] = ["webhook-id", "webhook-timestamp", "webhook-signature"];

/// What happened in Coho.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[non_exhaustive]
#[serde(default)]
pub struct Event {
    /// The `webhook-id` header too, the same on every attempt and redelivery, so drop an event
    /// already handled.
    pub id: String,
    /// The kind of event, such as `environment.promoted`.
    #[serde(rename = "type")]
    pub kind: String,
    /// When it happened, in RFC 3339.
    pub created_at: String,
    /// The project it happened in, by `id` and `name`.
    pub project: Map<String, Value>,
    /// Who did it, by `kind` and `id`.
    pub actor: Map<String, Value>,
    /// Identifiers and counts only, never content.
    pub data: Map<String, Value>,
}

/// Why a request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reason {
    /// `webhook-id`, `webhook-timestamp`, or `webhook-signature` is missing.
    Headers,
    /// It was signed too long before or after now.
    Timestamp,
    /// No signature matches any secret.
    Signature,
    /// It is signed, and its body is not an event.
    Body,
    /// A secret given is not a webhook secret: a mistake in the receiver, not in the request.
    Secret,
}

/// A webhook request that did not come from Coho, or not recently. Answer it `400`, except for
/// [`Reason::Secret`], which is the receiver's own mistake.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WebhookError {
    /// Why.
    pub reason: Reason,
    message: String,
}

impl WebhookError {
    fn new(reason: Reason, message: impl Into<String>) -> Self {
        Self {
            reason,
            message: message.into(),
        }
    }
}

impl fmt::Display for WebhookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for WebhookError {}

/// Checks that a webhook request is Coho's, and answers its event.
///
/// Pass the body exactly as it was received. A body parsed and serialized again is not the
/// body that was signed, and is refused. `secrets` are the endpoint's, `whsec_…`: one, or both
/// while one is being rotated, and a request signed with either is accepted.
pub fn verify(body: &[u8], headers: &HeaderMap, secrets: &[&str]) -> Result<Event, WebhookError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    verify_at(body, headers, secrets, now, TOLERANCE_SECONDS)
}

/// The same at a time, in seconds since the epoch, and with a tolerance, for tests. A request
/// signed further than `tolerance` seconds from `now`, before or after, is refused, so a
/// captured request cannot be replayed.
pub fn verify_at(
    body: &[u8],
    headers: &HeaderMap,
    secrets: &[&str],
    now: u64,
    tolerance: u64,
) -> Result<Event, WebhookError> {
    if secrets.is_empty() {
        return Err(WebhookError::new(
            Reason::Secret,
            "Coho: verifying a webhook needs a secret",
        ));
    }
    let keys: Vec<Vec<u8>> = secrets
        .iter()
        .map(|secret| secret_key(secret))
        .collect::<Result<_, _>>()?;

    let found = HEADERS.map(|name| header(headers, name));
    let missing: Vec<&str> = HEADERS
        .into_iter()
        .zip(&found)
        .filter(|(_, value)| value.is_empty())
        .map(|(name, _)| name)
        .collect();
    if !missing.is_empty() {
        return Err(WebhookError::new(
            Reason::Headers,
            format!(
                "Coho: the webhook request has no {} header",
                missing.join(" or ")
            ),
        ));
    }
    let [id, timestamp, signatures] = &found;

    let recent = timestamp.bytes().all(|each| each.is_ascii_digit())
        && timestamp
            .parse::<u64>()
            .is_ok_and(|signed| now.abs_diff(signed) <= tolerance);
    if !recent {
        return Err(WebhookError::new(
            Reason::Timestamp,
            format!(
                "Coho: the webhook request was signed at {timestamp}, more than {tolerance} \
                 seconds from now ({now})"
            ),
        ));
    }

    let offered: Vec<Vec<u8>> = signatures
        .split(' ')
        .filter_map(|signature| STANDARD.decode(signature.strip_prefix("v1,")?).ok())
        .collect();
    let signed = keys.iter().any(|key| {
        let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes a key of any length");
        for part in [id.as_bytes(), b".", timestamp.as_bytes(), b".", body] {
            mac.update(part);
        }
        // Compared in constant time.
        offered
            .iter()
            .any(|signature| mac.clone().verify_slice(signature).is_ok())
    });
    if !signed {
        return Err(WebhookError::new(
            Reason::Signature,
            "Coho: no signature on the webhook request matches its secret",
        ));
    }
    serde_json::from_slice(body).map_err(|error| {
        WebhookError::new(
            Reason::Body,
            format!("Coho: the webhook request's body is not an event: {error}"),
        )
    })
}

/// The HMAC key a `whsec_` secret holds, in base64.
fn secret_key(secret: &str) -> Result<Vec<u8>, WebhookError> {
    secret
        .strip_prefix("whsec_")
        .and_then(|key| STANDARD.decode(key).ok())
        .filter(|key| !key.is_empty())
        .ok_or_else(|| {
            WebhookError::new(
                Reason::Secret,
                "Coho: a webhook secret is whsec_ and its key in base64",
            )
        })
}

/// A header's value, or its values joined with a space when it was sent twice.
fn header(headers: &HeaderMap, name: &str) -> String {
    let values: Vec<&str> = headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .collect();
    values.join(" ")
}
