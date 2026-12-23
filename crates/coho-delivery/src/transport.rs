use std::{error::Error, future::Future, pin::Pin};

use http::{Request, Response};

/// Why a request never got an answer.
pub type TransportError = Box<dyn Error + Send + Sync>;

/// A request under way.
pub type TransportFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Response<Vec<u8>>, TransportError>> + Send + 'a>>;

/// What sends the client's requests. [`HttpTransport`] does unless another is given, to set a
/// proxy or a timeout, or to answer from a fixture, so an application's pages can be tested
/// with no network.
pub trait Transport: Send + Sync {
    /// Sends `request`, which has no body, and answers with the whole response. An error is a
    /// request that got no answer; any status is an answer.
    fn send(&self, request: Request<()>) -> TransportFuture<'_>;
}

/// Sends requests with [`reqwest`], over HTTPS with rustls.
#[cfg(feature = "reqwest")]
#[derive(Debug, Clone)]
pub struct HttpTransport {
    client: reqwest::Client,
}

#[cfg(feature = "reqwest")]
impl HttpTransport {
    /// Sends requests with `client`, with whatever proxies and timeouts it was built with.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[cfg(feature = "reqwest")]
impl Default for HttpTransport {
    /// A 5 second timeout to connect, and 10 in all.
    fn default() -> Self {
        use std::time::Duration;
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .expect("a client with only timeouts set can be built");
        Self { client }
    }
}

#[cfg(feature = "reqwest")]
impl Transport for HttpTransport {
    fn send(&self, request: Request<()>) -> TransportFuture<'_> {
        Box::pin(async move {
            let (parts, ()) = request.into_parts();
            let answer = self
                .client
                .request(parts.method, parts.uri.to_string())
                .headers(parts.headers)
                .send()
                .await?;
            let mut response = Response::new(Vec::new());
            *response.status_mut() = answer.status();
            *response.headers_mut() = answer.headers().clone();
            *response.body_mut() = answer.bytes().await?.to_vec();
            Ok(response)
        })
    }
}
