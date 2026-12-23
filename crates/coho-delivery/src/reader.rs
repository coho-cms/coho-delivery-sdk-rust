use std::{
    collections::HashSet,
    fmt,
    future::{Future, IntoFuture},
    marker::PhantomData,
    ops::Deref,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
};

use crate::{
    AnyEntry, Content, ContentConfig, DeliveryClient, DeliveryError, EntriesQuery, Entry,
    EntryInfo, Graph, Issue, Shape, Transport, hydrate,
};

/// How a client reads, beyond its config. The default sends requests over HTTPS, keeps
/// answers in memory, and logs issues with [`tracing`].
#[derive(Clone)]
pub struct ClientOptions {
    transport: Option<Arc<dyn Transport>>,
    cache: bool,
    on_issue: Arc<dyn Fn(&Issue) + Send + Sync>,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            transport: None,
            cache: true,
            on_issue: Arc::new(|issue| {
                tracing::warn!(target: "coho", field = %issue.field, "{}", issue.message);
            }),
        }
    }
}

impl ClientOptions {
    /// The defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sends requests with `transport`: a client with your own timeouts, or a test's fixture.
    pub fn transport(mut self, transport: impl Transport + 'static) -> Self {
        self.transport = Some(Arc::new(transport));
        self
    }

    /// Keeps no answers, so every read is a request.
    pub fn without_cache(mut self) -> Self {
        self.cache = false;
        self
    }

    /// Calls `on_issue` for each issue, once per issue for the life of the client.
    pub fn on_issue(mut self, on_issue: impl Fn(&Issue) + Send + Sync + 'static) -> Self {
        self.on_issue = Arc::new(on_issue);
        self
    }

    fn transport_or_default(&self) -> Arc<dyn Transport> {
        if let Some(transport) = &self.transport {
            return transport.clone();
        }
        #[cfg(feature = "reqwest")]
        return Arc::new(crate::HttpTransport::default());
        #[cfg(not(feature = "reqwest"))]
        panic!(
            "coho-delivery without its `reqwest` feature needs a transport: ClientOptions::transport"
        );
    }
}

/// Typed reads on one ref: what generated code builds its client from, so that the logic
/// lives in this crate and reaches every project with an update.
///
/// Cheap to clone, and every clone shares one cache.
#[derive(Clone)]
pub struct ContentClient {
    inner: Arc<Inner>,
}

struct Inner {
    config: ContentConfig,
    delivery: DeliveryClient,
    shape: Shape,
    on_issue: Arc<dyn Fn(&Issue) + Send + Sync>,
    reported: Mutex<HashSet<(crate::IssueKind, String, String)>>,
}

impl fmt::Debug for ContentClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContentClient")
            .field("config", &self.inner.config)
            .finish_non_exhaustive()
    }
}

impl ContentClient {
    /// Reads from `config`, building entries as `shape` says. Generated code passes its own
    /// shape; with an empty one, entries are [`UntypedEntry`](crate::UntypedEntry)s.
    pub fn new(config: ContentConfig, shape: Shape, options: ClientOptions) -> Self {
        let delivery = DeliveryClient::new(
            config.delivery.clone(),
            options.transport_or_default(),
            options.cache,
        );
        Self {
            inner: Arc::new(Inner {
                config,
                delivery,
                shape,
                on_issue: options.on_issue,
                reported: Mutex::default(),
            }),
        }
    }

    /// What it reads, and where from.
    pub fn config(&self) -> &ContentConfig {
        &self.inner.config
    }

    /// The untyped client underneath, for anything the typed reads do not cover.
    pub fn delivery(&self) -> &DeliveryClient {
        &self.inner.delivery
    }

    /// The entry with this slug, whatever its type.
    pub fn by_slug(&self, slug: impl Into<String>) -> OneRead<EntryInfo> {
        OneRead::new(self.clone(), Key::Slug(slug.into()))
    }

    /// The entry with this id, whatever its type.
    pub fn by_id(&self, id: impl Into<String>) -> OneRead<EntryInfo> {
        OneRead::new(self.clone(), Key::Id(id.into()))
    }

    /// The entries with these ids, at most 100, that are on the ref, sorted by id.
    pub async fn by_ids<S: AsRef<str>>(
        &self,
        ids: &[S],
        depth: u32,
    ) -> Result<Vec<AnyEntry>, DeliveryError> {
        let config = &self.inner.config;
        let graph = self
            .inner
            .delivery
            .entries_by_id(&config.coho_ref, ids, Some(depth), config.locale.as_deref())
            .await?;
        Ok(self.hydrate(&graph))
    }

    /// Reads of one content type, as `T`.
    pub fn of_type<T: Content>(&self, slug: &'static str) -> TypeReader<T> {
        TypeReader {
            content: self.clone(),
            slug,
            of: PhantomData,
        }
    }

    /// The read of a singleton type, whose one entry answers to `entry_slug`.
    pub fn singleton<T: Content>(&self, entry_slug: &'static str) -> SingletonReader<T> {
        SingletonReader {
            content: self.clone(),
            entry_slug,
            of: PhantomData,
        }
    }

    fn hydrate(&self, graph: &Graph) -> Vec<AnyEntry> {
        // Once per issue for the life of the client rather than per read, so a page that
        // reads its broken entry in three lists reports it once.
        hydrate(graph, &self.inner.shape, &|issue| {
            let key = (issue.kind, issue.id.clone(), issue.field.clone());
            let mut reported = self
                .inner
                .reported
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let first = reported.insert(key);
            drop(reported);
            if first {
                (self.inner.on_issue)(issue);
            }
        })
    }
}

/* READERS */
/* READERS */
/* READERS */

/// Reads of one content type, as `T`.
#[derive(Debug, Clone)]
pub struct TypeReader<T: Content> {
    content: ContentClient,
    slug: &'static str,
    of: PhantomData<fn() -> T>,
}

impl<T: Content> TypeReader<T> {
    /// The entry with this slug: `None` when there is none, or it is of another type.
    pub fn by_slug(&self, slug: impl Into<String>) -> OneRead<T> {
        OneRead::new(self.content.clone(), Key::Slug(slug.into()))
    }

    /// The entry with this id: `None` when there is none, or it is of another type.
    pub fn by_id(&self, id: impl Into<String>) -> OneRead<T> {
        OneRead::new(self.content.clone(), Key::Id(id.into()))
    }

    /// A page of the type's entries, with those of the types that extend it.
    pub fn list(&self) -> List<T> {
        List {
            content: self.content.clone(),
            query: EntriesQuery {
                type_slug: Some(self.slug.to_owned()),
                ..EntriesQuery::default()
            },
            of: PhantomData,
        }
    }
}

/// The read of a singleton type: a type with one entry on a ref, which answers to a fixed
/// slug.
#[derive(Debug, Clone)]
pub struct SingletonReader<T: Content> {
    content: ContentClient,
    entry_slug: &'static str,
    of: PhantomData<fn() -> T>,
}

impl<T: Content> SingletonReader<T> {
    /// Its entry: `None` before the entry is first written on the ref.
    pub fn get(&self) -> OneRead<T> {
        // Read by its slug, as any other entry is: delivery has no route of its own for it.
        OneRead::new(self.content.clone(), Key::Slug(self.entry_slug.to_owned()))
    }
}

/* READS */
/* READS */
/* READS */

type ReadFuture<T> = Pin<Box<dyn Future<Output = Result<T, DeliveryError>> + Send>>;

#[derive(Debug, Clone)]
enum Key {
    Id(String),
    Slug(String),
}

/// A read of one entry. Say how, then `.await` it: `by_slug("elm-street").depth(1).await?`.
#[derive(Debug, Clone)]
#[must_use = "a read does nothing until it is awaited"]
pub struct OneRead<T: Content> {
    content: ContentClient,
    key: Key,
    depth: Option<u32>,
    locale: Option<String>,
    of: PhantomData<fn() -> T>,
}

impl<T: Content> OneRead<T> {
    fn new(content: ContentClient, key: Key) -> Self {
        Self {
            content,
            key,
            depth: None,
            locale: None,
            of: PhantomData,
        }
    }

    /// How many links deep to follow: 1 brings the entry's references with it, in the same
    /// request.
    pub fn depth(mut self, depth: u32) -> Self {
        self.depth = Some(depth);
        self
    }

    /// The locale to read in, rather than the config's.
    pub fn locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = Some(locale.into());
        self
    }
}

impl<T: Content> IntoFuture for OneRead<T> {
    type Output = Result<Option<Entry<T>>, DeliveryError>;
    type IntoFuture = ReadFuture<Option<Entry<T>>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let Inner {
                config, delivery, ..
            } = &*self.content.inner;
            let locale = self.locale.as_deref().or(config.locale.as_deref());
            let graph = match &self.key {
                Key::Id(id) => {
                    delivery
                        .entry(&config.coho_ref, id, self.depth, locale)
                        .await?
                }
                Key::Slug(slug) => {
                    delivery
                        .entry_by_slug(&config.coho_ref, slug, self.depth, locale)
                        .await?
                }
            };
            Ok(graph.and_then(|graph| first(&self.content, &graph)))
        })
    }
}

/// A slug is unique per ref, not per type, so a typed read checks what it found.
fn first<T: Content>(content: &ContentClient, graph: &Graph) -> Option<Entry<T>> {
    content.hydrate(graph).first()?.downcast()
}

/// A read of a page of entries. Say which, then `.await` it:
/// `list().order("-publishedAt").depth(1).await?`.
#[derive(Debug, Clone)]
#[must_use = "a read does nothing until it is awaited"]
pub struct List<T: Content> {
    content: ContentClient,
    query: EntriesQuery,
    of: PhantomData<fn() -> T>,
}

impl<T: Content> List<T> {
    /// A sortable field of the type, by its id in Coho, with `-` before it for descending.
    /// By id when none is given.
    pub fn order(mut self, order: impl Into<String>) -> Self {
        self.query.order = Some(order.into());
        self
    }

    /// How many entries, 100 at most. The server's default when none is given.
    pub fn limit(mut self, limit: u32) -> Self {
        self.query.limit = Some(limit);
        self
    }

    /// How many entries to pass over first.
    pub fn offset(mut self, offset: u32) -> Self {
        self.query.offset = Some(offset);
        self
    }

    /// How many links deep to follow: 1 brings each entry's references with it, in the same
    /// request.
    pub fn depth(mut self, depth: u32) -> Self {
        self.query.depth = Some(depth);
        self
    }

    /// The locale to read in, rather than the config's.
    pub fn locale(mut self, locale: impl Into<String>) -> Self {
        self.query.locale = Some(locale.into());
        self
    }
}

impl<T: Content> IntoFuture for List<T> {
    type Output = Result<Page<T>, DeliveryError>;
    type IntoFuture = ReadFuture<Page<T>>;

    fn into_future(mut self) -> Self::IntoFuture {
        Box::pin(async move {
            let Inner {
                config, delivery, ..
            } = &*self.content.inner;
            self.query.locale = self.query.locale.take().or_else(|| config.locale.clone());
            let graph = delivery.entries(&config.coho_ref, &self.query).await?;
            Ok(Page {
                items: self
                    .content
                    .hydrate(&graph)
                    .iter()
                    .filter_map(Entry::downcast)
                    .collect(),
                has_more: graph.has_more.unwrap_or_default(),
            })
        })
    }
}

/// A page of entries. It dereferences to a slice, so loop over it as it is:
/// `for post in &posts`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Page<T: Content> {
    /// The entries.
    pub items: Vec<Entry<T>>,
    /// Whether entries follow this page: ask for them with `offset`.
    pub has_more: bool,
}

impl<T: Content> Deref for Page<T> {
    type Target = [Entry<T>];

    fn deref(&self) -> &[Entry<T>] {
        &self.items
    }
}

impl<T: Content> IntoIterator for Page<T> {
    type Item = Entry<T>;
    type IntoIter = std::vec::IntoIter<Entry<T>>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}

impl<'a, T: Content> IntoIterator for &'a Page<T> {
    type Item = &'a Entry<T>;
    type IntoIter = std::slice::Iter<'a, Entry<T>>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}
