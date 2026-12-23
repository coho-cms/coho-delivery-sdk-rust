use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use http::{HeaderMap, Request, Response, header};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{DeliveryConfig, DeliveryError, Transport};

/// How long a stale answer is kept for the sake of its ETag, in seconds: a `304` then saves
/// its body.
const REVALIDATE_FOR: f64 = 86_400.0;

/// How many answers are kept in memory. A server lives a long time, and a request's slug may
/// be anything a visitor types, so the cache is bounded.
const MOST_KEPT: usize = 1_000;

const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// One path segment, or one query value.
pub(crate) fn encode(value: &str) -> String {
    utf8_percent_encode(value, UNRESERVED).to_string()
}

/// A read's answer: the entries asked for, and the entries they link to, as deep as was asked.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Graph {
    /// The ids of the entries asked for, in order.
    #[serde(default)]
    pub roots: Vec<String>,
    /// Every entry here, by id.
    #[serde(default)]
    pub entries: HashMap<String, RawEntry>,
    /// Why each linked entry that is not here is not, by id: `depth` or `absent`.
    #[serde(default)]
    pub unresolved: HashMap<String, String>,
    /// Whether entries follow this page. Only a list says.
    #[serde(default, rename = "hasMore", skip_serializing_if = "Option::is_none")]
    pub has_more: Option<bool>,
    /// What the answer could not give in full, such as an asset field whose asset is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Value>,
}

/// An entry as delivery sends it, its links as ids.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RawEntry {
    /// The entry's id.
    pub id: String,
    /// The entry's slug, unique on its ref.
    #[serde(default)]
    pub slug: String,
    /// The slug of its content type.
    #[serde(default, rename = "type")]
    pub type_slug: String,
    /// The locale it was projected for, when one was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// Its fields, by field id.
    #[serde(default)]
    pub fields: Map<String, Value>,
}

/// What a list asks for. Every part is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntriesQuery {
    /// A content type's slug. Delivery lists a type with the types that extend it.
    pub type_slug: Option<String>,
    /// A sortable field of the type, with `-` before it for descending. Needs `type_slug`.
    pub order: Option<String>,
    /// How many entries, 100 at most. The server's default when none is given.
    pub limit: Option<u32>,
    /// How many entries to pass over first.
    pub offset: Option<u32>,
    /// How many links deep to follow.
    pub depth: Option<u32>,
    /// The locale to project to.
    pub locale: Option<String>,
}

type Query = Vec<(&'static str, Option<String>)>;

/// A cached answer, and until when it may be used without asking, in seconds since the epoch.
#[derive(Clone)]
struct Cached {
    graph: Arc<Graph>,
    etag: Option<String>,
    fresh_until: f64,
    keep_until: f64,
}

/// The time, in seconds since the epoch.
pub(crate) type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;

/// The delivery API, untyped.
///
/// Keeps a private cache of answers in memory, following `Cache-Control` and `ETag`. Private
/// is what makes it allowed: the client holds the key, so it may keep keyed answers that a
/// shared cache must not. A tag named directly is `immutable` for a year and is fetched once.
/// An environment is fresh for its short `max-age`, then revalidated with `If-None-Match`,
/// which costs a `304` rather than a body when nothing was promoted. A preview is never cached.
pub struct DeliveryClient {
    config: DeliveryConfig,
    transport: Arc<dyn Transport>,
    cache: Option<Mutex<HashMap<String, Cached>>>,
    clock: Clock,
}

impl DeliveryClient {
    /// Reads from `config` through `transport`. `cache` keeps answers in memory, except a
    /// preview's.
    pub fn new(config: DeliveryConfig, transport: Arc<dyn Transport>, cache: bool) -> Self {
        let cache = (cache && !config.is_preview()).then(Mutex::default);
        Self {
            config,
            transport,
            cache,
            clock: Arc::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0.0, |since| since.as_secs_f64())
            }),
        }
    }

    /// The same client on another clock, in seconds since the epoch, for tests.
    pub fn with_clock(mut self, clock: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /* READS */
    /* READS */
    /* READS */

    /// A page of entries on `coho_ref`, in the order `query` asks for, or by id.
    pub async fn entries(
        &self,
        coho_ref: &str,
        query: &EntriesQuery,
    ) -> Result<Arc<Graph>, DeliveryError> {
        let number = |value: Option<u32>| value.map(|value| value.to_string());
        self.get(
            &format!("/{}/entries", encode(coho_ref)),
            vec![
                ("type", query.type_slug.clone()),
                ("order", query.order.clone()),
                ("limit", number(query.limit)),
                ("offset", number(query.offset)),
                ("depth", number(query.depth)),
                ("locale", query.locale.clone()),
            ],
        )
        .await
    }

    /// One entry by id, or `None` if it is not on `coho_ref`.
    pub async fn entry(
        &self,
        coho_ref: &str,
        id: &str,
        depth: Option<u32>,
        locale: Option<&str>,
    ) -> Result<Option<Arc<Graph>>, DeliveryError> {
        let path = format!("/{}/entries/{}", encode(coho_ref), encode(id));
        missing_is_none(self.get(&path, one(depth, locale)).await)
    }

    /// One entry by slug, or `None` if it is not on `coho_ref`.
    pub async fn entry_by_slug(
        &self,
        coho_ref: &str,
        slug: &str,
        depth: Option<u32>,
        locale: Option<&str>,
    ) -> Result<Option<Arc<Graph>>, DeliveryError> {
        let path = format!("/{}/entries-by-slug/{}", encode(coho_ref), encode(slug));
        missing_is_none(self.get(&path, one(depth, locale)).await)
    }

    /// Several entries by id, at most 100. An id not on `coho_ref` is reported as `absent`.
    pub async fn entries_by_id<S: AsRef<str>>(
        &self,
        coho_ref: &str,
        ids: &[S],
        depth: Option<u32>,
        locale: Option<&str>,
    ) -> Result<Arc<Graph>, DeliveryError> {
        if ids.is_empty() {
            return Ok(Arc::default());
        }
        let ids: Vec<&str> = ids.iter().map(AsRef::as_ref).collect();
        let mut query = one(depth, locale);
        query.push(("ids", Some(ids.join(","))));
        self.get(&format!("/{}/entries-by-id", encode(coho_ref)), query)
            .await
    }

    async fn get(&self, path: &str, query: Query) -> Result<Arc<Graph>, DeliveryError> {
        let url = format!("{}{path}{}", self.config.base_url(), query_string(query));
        let cached = self.cached(&url);
        if let Some(cached) = &cached {
            if cached.fresh_until > (self.clock)() {
                return Ok(cached.graph.clone());
            }
        }

        let mut request = Request::get(&url).header(header::ACCEPT, "application/json");
        if let Some(credential) = self.config.credential() {
            request = request.header(header::AUTHORIZATION, format!("Bearer {credential}"));
        }
        if let Some(etag) = cached.as_ref().and_then(|cached| cached.etag.as_deref()) {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let request = request.body(()).map_err(|error| {
            DeliveryError::new(
                0,
                "UNREACHABLE",
                format!(
                    "Coho could not be asked at {}: {error}",
                    self.config.base_url()
                ),
                None,
            )
        })?;

        let response = self.transport.send(request).await.map_err(|error| {
            DeliveryError::new(
                0,
                "UNREACHABLE",
                format!("Coho could not be reached: {}", chain(error.as_ref())),
                None,
            )
        })?;

        let status = response.status().as_u16();
        if status == 304 {
            if let Some(cached) = cached {
                self.remember(url, &cached.graph, response.headers(), cached.etag);
                return Ok(cached.graph);
            }
        }
        if !response.status().is_success() {
            return Err(self.refusal(&response));
        }
        let graph: Graph = serde_json::from_slice(response.body()).map_err(|error| {
            DeliveryError::new(
                status,
                "UNEXPECTED_RESPONSE",
                format!("Delivery answered {status} with a body this client cannot read: {error}"),
                None,
            )
        })?;
        let graph = Arc::new(graph);
        self.remember(url, &graph, response.headers(), None);
        Ok(graph)
    }

    /* THE CACHE */
    /* THE CACHE */
    /* THE CACHE */

    fn cached(&self, url: &str) -> Option<Cached> {
        let kept = self.cache.as_ref()?;
        let kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.get(url).cloned()
    }

    fn remember(
        &self,
        url: String,
        graph: &Arc<Graph>,
        headers: &HeaderMap,
        previous_etag: Option<String>,
    ) {
        let Some(kept) = &self.cache else {
            return;
        };
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        let now = (self.clock)();
        let until = fresh_until(text(headers, header::CACHE_CONTROL), now);
        let etag = text(headers, header::ETAG)
            .map(str::to_owned)
            .or(previous_etag);
        // Nothing to gain from keeping a body that can neither be served nor revalidated.
        let Some(fresh_until) = until.filter(|until| *until > now || etag.is_some()) else {
            kept.remove(&url);
            return;
        };
        if kept.len() >= MOST_KEPT && !kept.contains_key(&url) {
            make_room(&mut kept, now);
        }
        let keep_until = fresh_until + if etag.is_some() { REVALIDATE_FOR } else { 0.0 };
        kept.insert(
            url,
            Cached {
                graph: graph.clone(),
                etag,
                fresh_until,
                keep_until,
            },
        );
    }

    /* REFUSALS */
    /* REFUSALS */
    /* REFUSALS */

    fn refusal(&self, response: &Response<Vec<u8>>) -> DeliveryError {
        let status = response.status().as_u16();
        // Read either JSON type. The contract says `application/problem+json`, and servers
        // before 2026-10-13 labelled problems `application/json`.
        let problem = text(response.headers(), header::CONTENT_TYPE)
            .filter(|kind| kind.contains("json"))
            .and_then(|_| serde_json::from_slice::<Value>(response.body()).ok());
        let said = |name: &str| {
            problem
                .as_ref()
                .and_then(|problem| problem.get(name))
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
        };
        let Some(code) = said("code") else {
            return DeliveryError::new(
                status,
                "UNEXPECTED_RESPONSE",
                format!("Delivery answered {status} with no problem document"),
                None,
            );
        };
        let detail = said("detail").or_else(|| said("title")).unwrap_or_default();
        let message = format!(
            "{code}: {}.{}",
            detail.trim_end_matches('.'),
            hint(code, self.config.is_preview())
        );
        DeliveryError::new(status, code, message, problem.clone())
    }
}

/// What to check, for the refusals whose answer is deliberately vague. A credential for
/// another project is answered exactly as a project that does not exist, so that one
/// customer's cannot confirm another's project; and each side serves only its own refs.
fn hint(code: &str, preview: bool) -> &'static str {
    match (code, preview) {
        ("PROJECT_NOT_FOUND", false) => " Check that the key was issued for this project.",
        ("REF_NOT_FOUND", false) => {
            " Delivery serves tags and the environments pointing at them; read a branch, or dev, \
             with a project token."
        }
        ("PROJECT_NOT_FOUND", true) => {
            " Check that the token was issued for this project, and that the account is the one \
             it belongs to."
        }
        ("REF_NOT_FOUND", true) => {
            " A preview reads branches, and environments pointing at one such as dev; a release \
             is read from delivery, with a key."
        }
        _ => "",
    }
}

fn one(depth: Option<u32>, locale: Option<&str>) -> Query {
    vec![
        ("depth", depth.map(|depth| depth.to_string())),
        ("locale", locale.map(str::to_owned)),
    ]
}

/// A single read, whose refusal for a missing entry is a `None`, not an error.
#[allow(clippy::result_large_err)]
fn missing_is_none(
    answer: Result<Arc<Graph>, DeliveryError>,
) -> Result<Option<Arc<Graph>>, DeliveryError> {
    match answer {
        Err(error) if error.code == "ENTRY_NOT_FOUND" => Ok(None),
        answer => answer.map(Some),
    }
}

/// Drops the answers past keeping, or when there are none, the one that has the least time
/// left.
fn make_room(kept: &mut HashMap<String, Cached>, now: f64) {
    kept.retain(|_, each| each.keep_until > now);
    if kept.len() < MOST_KEPT {
        return;
    }
    let oldest = kept
        .iter()
        .min_by(|(_, one), (_, other)| one.keep_until.total_cmp(&other.keep_until))
        .map(|(url, _)| url.clone());
    if let Some(oldest) = oldest {
        kept.remove(&oldest);
    }
}

/// Until when an answer may be used without asking, from its `Cache-Control`, or `None` when
/// it must not be stored at all. An answer that makes no claim is stale at once, so it is only
/// ever reused after a `304`.
fn fresh_until(cache_control: Option<&str>, now: f64) -> Option<f64> {
    let mut no_cache = false;
    let mut max_age = None;
    for directive in cache_control.unwrap_or_default().split(',') {
        let directive = directive.trim().to_ascii_lowercase();
        match directive.split_once('=') {
            None if directive == "no-store" => return None,
            None if directive == "no-cache" => no_cache = true,
            Some(("max-age", age)) => max_age = age.parse::<u32>().ok().or(max_age),
            _ => {}
        }
    }
    match max_age {
        Some(age) if !no_cache => Some(now + f64::from(age)),
        _ => Some(now),
    }
}

/// Parameters in name order, whatever order the caller gave, so two call sites asking the same
/// question share one URL, and so one cache entry here and one at any edge. Commas are left
/// readable: `ids` is a comma-separated list.
fn query_string(query: Query) -> String {
    let set: BTreeMap<&str, String> = query
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect();
    let parts: Vec<String> = set
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value).replace("%2C", ",")))
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

fn text(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

/// An error with what caused it: reqwest's own message leaves out why.
fn chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut said = error.to_string();
    let mut cause = error.source();
    while let Some(each) = cause {
        said.push_str(&format!(": {each}"));
        cause = each.source();
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_until_follows_cache_control() {
        assert_eq!(fresh_until(Some("no-store"), 100.0), None);
        assert_eq!(
            fresh_until(Some("no-cache, max-age=60"), 100.0),
            Some(100.0)
        );
        assert_eq!(fresh_until(None, 100.0), Some(100.0));
        assert_eq!(fresh_until(Some("private, max-age=60"), 100.0), Some(160.0));
    }

    #[test]
    fn a_full_cache_drops_what_has_the_least_time_left() {
        let answer = |keep_until: f64| Cached {
            graph: Arc::default(),
            etag: None,
            fresh_until: keep_until,
            keep_until,
        };
        let mut kept: HashMap<String, Cached> = (0..MOST_KEPT)
            .map(|n| (n.to_string(), answer(1_000.0 + n as f64)))
            .collect();
        make_room(&mut kept, 500.0);
        assert_eq!(kept.len(), MOST_KEPT - 1);
        assert!(!kept.contains_key("0"));
        // Those past keeping all go first.
        make_room(&mut kept, 1_009.0);
        assert_eq!(kept.len(), MOST_KEPT - 10);
    }
}
