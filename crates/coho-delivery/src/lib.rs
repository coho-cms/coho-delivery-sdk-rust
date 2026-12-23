//! Read content from [Coho CMS](https://coho-cms.com): the delivery client, and what
//! `coho-codegen` builds typed entries on.
//!
//! Most applications generate their types with `coho-codegen`, and read through the `Coho`
//! client it writes:
//!
//! ```ignore
//! let coho = Coho::new(ContentConfig::from_env()?);
//! let posts = coho.blog_post.list().order("-publishedAt").depth(1).await?;
//! for post in &posts {
//!     println!("{} by {:?}", post.slug, post.author.found().map(|author| &author.full_name));
//! }
//! ```
//!
//! [`DeliveryClient`] is the delivery API underneath, untyped, and [`ContentClient`] builds
//! entries from its answers.
//!
//! This crate reads content and cannot change any.

mod asset;
mod client;
mod config;
mod content;
mod error;
pub mod html;
mod hydrate;
pub mod prose;
mod reader;
mod transport;
mod values;
pub mod webhooks;

pub use asset::{Asset, AssetFile, Fit, FocalPoint, Format, IMAGE_WIDTHS, ImageAsset, Resize};
pub use client::{DeliveryClient, EntriesQuery, Graph, RawEntry};
pub use config::{ConfigError, ContentConfig, DeliveryConfig};
pub use content::{
    AnyEntry, AnyItem, Content, Entry, EntryInfo, FromContent, Item, ItemInfo, Link, Links,
    Unresolved, UntypedEntry, UntypedItem,
};
pub use error::DeliveryError;
pub use hydrate::{Issue, IssueKind, LinkShape, Shape, TypeShape, hydrate};
pub use reader::{ClientOptions, ContentClient, List, OneRead, Page, SingletonReader, TypeReader};
#[cfg(feature = "reqwest")]
pub use transport::HttpTransport;
pub use transport::{Transport, TransportError, TransportFuture};
pub use values::{InvalidValue, Values};

/// The date and time a `datetime` field is read as.
pub use chrono::{DateTime, Utc};
/// What a field of a kind with no fixed type is read as.
pub use serde_json::Value as Json;

/// Where generated code's types came from, for reporting which release a build was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// The project's id.
    pub project: &'static str,
    /// The branch or tag the types came from.
    pub coho_ref: &'static str,
    /// True for a tag, whose types can never change.
    pub immutable: bool,
    /// The schema's hash.
    pub schema_hash: &'static str,
    /// The type model's version.
    pub ir_version: &'static str,
}
