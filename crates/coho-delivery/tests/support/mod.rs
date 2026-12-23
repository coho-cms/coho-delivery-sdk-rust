//! Two transports for tests: one replays the spec's recordings, one answers with a fixed body.
#![allow(dead_code, missing_docs)]

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use coho_delivery::{Graph, Transport, TransportFuture};
use http::{Request, Response};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};

pub const BASE: &str = "https://delivery.test/v1/projects/p1";
pub const KEY: &str = "test-key";
pub const OTHER_KEY: &str = "other-key";

pub fn spec(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../spec")
        .join(path)
}

pub fn json_file(path: &str) -> Value {
    let file = spec(path);
    let text = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file:?}: {error}"));
    serde_json::from_str(&text).unwrap()
}

pub fn recordings() -> Vec<(String, Value)> {
    let mut names: Vec<String> = fs::read_dir(spec("delivery/recordings"))
        .unwrap()
        .map(|file| file.unwrap().path())
        .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect();
    names.sort();
    assert!(!names.is_empty());
    names
        .into_iter()
        .map(|name| {
            let recorded = json_file(&format!("delivery/recordings/{name}.json"));
            (name, recorded)
        })
        .collect()
}

/// A recording's body.
pub fn body(name: &str) -> Value {
    json_file(&format!("delivery/recordings/{name}.json"))["response"]["body"].clone()
}

pub fn graph(name: &str) -> Graph {
    serde_json::from_value(body(name)).unwrap()
}

/// A request that was made.
#[derive(Debug, Clone)]
pub struct Call {
    pub url: String,
    pub headers: http::HeaderMap,
}

impl Call {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|value| value.to_str().unwrap())
    }
}

fn call(request: Request<()>) -> Call {
    Call {
        url: request.uri().to_string(),
        headers: request.headers().clone(),
    }
}

fn respond(status: u16, headers: &[(String, String)], body: Vec<u8>) -> Response<Vec<u8>> {
    let mut response = Response::builder().status(status);
    for (name, value) in headers {
        response = response.header(name, value);
    }
    response.body(body).unwrap()
}

/// Replays the spec's delivery recordings, so tests check against what the server sends.
/// Answers as the server did, plus `304` for an `If-None-Match` naming the recording's ETag.
/// Each recording's ETag is its name.
#[derive(Clone)]
pub struct Replay {
    all: Arc<Vec<(String, Value)>>,
    calls: Arc<Mutex<Vec<Call>>>,
}

impl Replay {
    pub fn new() -> Self {
        Self {
            all: Arc::new(recordings()),
            calls: Arc::default(),
        }
    }

    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl Transport for Replay {
    fn send(&self, request: Request<()>) -> TransportFuture<'_> {
        let call = call(request);
        self.calls.lock().unwrap().push(call.clone());
        let auth = match call.header("authorization") {
            None => "none",
            Some(value) if value == format!("Bearer {KEY}") => "key",
            Some(_) => "other-key",
        };
        let wanted = normalize(call.url.strip_prefix(BASE).expect("a delivery URL"));
        let (name, recorded) = self
            .all
            .iter()
            .find(|(_, recorded)| {
                recorded["request"]["auth"] == auth
                    && normalize(recorded["request"]["path"].as_str().unwrap()) == wanted
            })
            .unwrap_or_else(|| panic!("nothing recorded for {auth} {wanted}"));
        let response = &recorded["response"];
        let mut headers = Vec::new();
        for header in ["content-type", "cache-control"] {
            if let Some(value) = response["headers"][header].as_str() {
                headers.push((header.to_owned(), value.to_owned()));
            }
        }
        let mut status = response["status"].as_u64().unwrap() as u16;
        let mut body = serde_json::to_vec(&response["body"]).unwrap();
        if response["headers"]["etag"] == true {
            let etag = format!("\"{name}\"");
            if call.header("if-none-match") == Some(&etag) {
                (status, body) = (304, Vec::new());
            }
            headers.push(("etag".to_owned(), etag));
        }
        Box::pin(async move { Ok(respond(status, &headers, body)) })
    }
}

/// The path, and the query in name order and decoded, so equal requests compare equal.
fn normalize(path_and_query: &str) -> String {
    let decode = |text: &str| percent_decode_str(text).decode_utf8().unwrap().into_owned();
    let (path, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));
    let mut parts: Vec<String> = query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(decode)
        .collect();
    parts.sort();
    format!("{}?{}", decode(path), parts.join("&"))
}

/// Answers every request with one response, recording what it was asked.
#[derive(Clone)]
pub struct Answering {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    calls: Arc<Mutex<Vec<Call>>>,
}

impl Answering {
    pub fn new(status: u16, headers: &[(&str, &str)], body: &str) -> Self {
        Self {
            status,
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            body: body.as_bytes().to_vec(),
            calls: Arc::default(),
        }
    }

    pub fn json(body: &Value) -> Self {
        Self::new(
            200,
            &[("content-type", "application/json")],
            &body.to_string(),
        )
    }

    pub fn nothing() -> Self {
        Self::json(&json!({"roots": [], "entries": {}, "unresolved": {}, "hasMore": false}))
    }

    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    pub fn urls(&self) -> Vec<String> {
        self.calls().into_iter().map(|call| call.url).collect()
    }
}

impl Transport for Answering {
    fn send(&self, request: Request<()>) -> TransportFuture<'_> {
        self.calls.lock().unwrap().push(call(request));
        let response = respond(self.status, &self.headers, self.body.clone());
        Box::pin(async move { Ok(response) })
    }
}
