use std::{any::Any, fmt, marker::PhantomData, ops::Deref, sync::Arc};

use serde_json::{Map, Value};

use crate::{Asset, InvalidValue, Values, prose};

/// A type an entry or a repeater item can be read as. Generated code implements it for each
/// content and component type; an application only names it, as in `fn f<T: Content>`.
///
/// A type that extends another holds its parent and answers it from [`base`](Self::base),
/// which is how an [`Entry`] of the parent can hold it.
pub trait Content: Any + fmt::Debug + Send + Sync {
    /// Reads one from an entry's or an item's values.
    fn read(values: &Values<'_>) -> Result<Self, InvalidValue>
    where
        Self: Sized;

    /// What this type extends: its parent type, or [`EntryInfo`] or [`ItemInfo`] for a type
    /// with none.
    fn base(&self) -> Option<&dyn Content>;

    /// Itself, for telling types apart.
    fn as_any(&self) -> &dyn Any;
}

/// `whole` as a `T`: itself, or the type it extends, however far up.
fn find<T: Content>(whole: &dyn Content) -> Option<&T> {
    let mut at = whole;
    loop {
        if let Some(found) = at.as_any().downcast_ref::<T>() {
            return Some(found);
        }
        at = at.base()?;
    }
}

/* ENTRIES AND ITEMS */
/* ENTRIES AND ITEMS */
/* ENTRIES AND ITEMS */

/// An entry of type `T`, or of a type that extends it. It dereferences to `T`, so its fields
/// are read as if it were one: `post.title`.
///
/// An `Entry<BlogPost>` may hold a `CaseStudy` that extends `BlogPost`. To see whether it does,
/// ask: `if let Some(study) = post.downcast_ref::<CaseStudy>()`. Code that only wants a
/// `BlogPost` need not know, so it is unchanged when a type is extended.
///
/// Cheap to clone: a read shares one entry between every link to it.
pub struct Entry<T: Content> {
    whole: Arc<dyn Content>,
    of: PhantomData<fn() -> T>,
}

/// A repeater item of component `T`, or of a component that extends it. The same as an
/// [`Entry`], whose `T` is a component type.
pub type Item<T> = Entry<T>;

/// An entry of any type. It dereferences to its [`EntryInfo`]; ask for its type with
/// [`downcast_ref`](Entry::downcast_ref).
pub type AnyEntry = Entry<EntryInfo>;

/// An item of any component. It dereferences to its [`ItemInfo`].
pub type AnyItem = Entry<ItemInfo>;

impl<T: Content> Entry<T> {
    /// This entry as a `U`, when it is one or extends one.
    pub fn downcast_ref<U: Content>(&self) -> Option<&U> {
        find(self.whole.as_ref())
    }

    /// This entry held as a `U`, when it is one or extends one.
    pub fn downcast<U: Content>(&self) -> Option<Entry<U>> {
        Entry::from_content(self.whole.clone())
    }

    /// An entry holding `content`, for tests that build one by hand.
    pub fn new(content: T) -> Self {
        Self {
            whole: Arc::new(content),
            of: PhantomData,
        }
    }
}

impl<T: Content> Deref for Entry<T> {
    type Target = T;

    fn deref(&self) -> &T {
        find(self.whole.as_ref()).expect("an entry is only made of content that is a T")
    }
}

impl<T: Content> Clone for Entry<T> {
    fn clone(&self) -> Self {
        Self {
            whole: self.whole.clone(),
            of: PhantomData,
        }
    }
}

impl<T: Content> fmt::Debug for Entry<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.whole.fmt(f)
    }
}

/// What a link or a repeater may hold: an [`Entry`], or the enum generated for a field that
/// takes several types.
pub trait FromContent: Sized {
    /// `content` as one of these, or `None` when it is of another type.
    fn from_content(content: Arc<dyn Content>) -> Option<Self>;
}

impl<T: Content> FromContent for Entry<T> {
    fn from_content(content: Arc<dyn Content>) -> Option<Self> {
        find::<T>(content.as_ref())?;
        Some(Self {
            whole: content,
            of: PhantomData,
        })
    }
}

/* SYSTEM VALUES */
/* SYSTEM VALUES */
/* SYSTEM VALUES */

/// The values every entry has, whatever its type.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct EntryInfo {
    /// The entry's id.
    pub id: String,
    /// The slug of its content type. To tell types apart, ask
    /// [`downcast_ref`](Entry::downcast_ref) instead.
    pub type_slug: String,
    /// Unique on its ref.
    pub slug: String,
    /// The locale the entry was projected for. `None` when none was requested.
    pub locale: Option<String>,
    /// The assets this entry's prose points at.
    ///
    /// A Markdown or HTML field names an asset by slug, `asset:bridge-at-dusk`, and Coho
    /// records what the prose named on every save. Delivered embedded, like any asset field,
    /// so a page can turn a reference back into a URL without a second request: see
    /// [`prose`](Self::prose). Empty on an entry whose prose names nothing.
    pub body_assets: Vec<Asset>,
}

impl EntryInfo {
    /// A Markdown or HTML field of this entry, or of an item it holds, with each `asset:`
    /// reference replaced by the URL of the asset it names: what to hand a renderer. A
    /// reference to an asset the entry does not carry is left as written.
    ///
    /// For showing, never for saving: a resolved body holds URLs, and writing one back
    /// destroys the reference. A linked entry carries its own assets, so resolve its prose
    /// through it, not through the entry that links it.
    pub fn prose(&self, text: &str) -> String {
        prose::resolve(text, &self.body_assets)
    }
}

impl Content for EntryInfo {
    fn read(values: &Values<'_>) -> Result<Self, InvalidValue> {
        values.entry_info()
    }

    fn base(&self) -> Option<&dyn Content> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The values every repeater item has: its identity, stable across edits and merges, and the
/// component it is.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ItemInfo {
    /// The item's id.
    pub id: String,
    /// The slug of its component type.
    pub type_slug: String,
}

impl Content for ItemInfo {
    fn read(values: &Values<'_>) -> Result<Self, InvalidValue> {
        Ok(values.item_info())
    }

    fn base(&self) -> Option<&dyn Content> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// An entry of a type no generated code declares: its fields are kept as delivery sent them,
/// and a reference stays the id it holds.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct UntypedEntry {
    /// Its system values.
    pub info: EntryInfo,
    /// Its fields, by field id.
    pub fields: Map<String, Value>,
}

/// An item of a repeater whose component types are not on the ref, so its fields are untyped.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct UntypedItem {
    /// Its system values.
    pub info: ItemInfo,
    /// Its fields, by field id.
    pub fields: Map<String, Value>,
}

macro_rules! untyped {
    ($name:ident, $info:ident) => {
        impl Content for $name {
            fn read(values: &Values<'_>) -> Result<Self, InvalidValue> {
                Ok(Self {
                    info: $info::read(values)?,
                    fields: values.fields(),
                })
            }

            fn base(&self) -> Option<&dyn Content> {
                Some(&self.info)
            }

            fn as_any(&self) -> &dyn Any {
                self
            }
        }

        impl Deref for $name {
            type Target = $info;

            fn deref(&self) -> &$info {
                &self.info
            }
        }
    };
}

untyped!(UntypedEntry, EntryInfo);
untyped!(UntypedItem, ItemInfo);

/* LINKS */
/* LINKS */
/* LINKS */

/// A reference: the entry it links, or why that entry is not here.
///
/// `found` is all most code needs: `if let Some(author) = post.author.found()`.
#[derive(Debug, Clone, Default)]
pub enum Link<E> {
    /// The field links nothing.
    #[default]
    Empty,
    /// The entry it links.
    Found(E),
    /// It links an entry that is not here.
    Unresolved(Unresolved),
}

impl<E> Link<E> {
    /// The entry it links, when it is here.
    pub fn found(&self) -> Option<&E> {
        match self {
            Self::Found(entry) => Some(entry),
            _ => None,
        }
    }

    /// Why the entry it links is not here.
    pub fn unresolved(&self) -> Option<&Unresolved> {
        match self {
            Self::Unresolved(why) => Some(why),
            _ => None,
        }
    }
}

/// Where a reference's target would be, and why it is not.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unresolved {
    /// The id the reference holds.
    pub id: String,
    /// `depth` and `absent` as delivery reports them: beyond the requested depth, or not on
    /// the ref. `cycle` where following the link would close a loop, `type` where the target is
    /// of a type the field does not link to, and `invalid` where it does not match its type.
    /// Open, so a reason the server adds later still reads.
    pub reason: String,
}

impl Unresolved {
    pub(crate) fn new(id: &str, reason: &str) -> Self {
        Self {
            id: id.to_owned(),
            reason: reason.to_owned(),
        }
    }
}

/// A list of references. It dereferences to a slice of [`Link`]s, and
/// [`found`](Self::found) is the entries that are here.
#[derive(Debug, Clone)]
pub struct Links<E>(Vec<Link<E>>);

impl<E> Links<E> {
    /// The entries that are here, in order, leaving out the links that did not resolve.
    pub fn found(&self) -> impl Iterator<Item = &E> {
        self.0.iter().filter_map(Link::found)
    }
}

impl<E> Default for Links<E> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<E> From<Vec<Link<E>>> for Links<E> {
    fn from(links: Vec<Link<E>>) -> Self {
        Self(links)
    }
}

impl<E> Deref for Links<E> {
    type Target = [Link<E>];

    fn deref(&self) -> &[Link<E>] {
        &self.0
    }
}

impl<'a, E> IntoIterator for &'a Links<E> {
    type Item = &'a Link<E>;
    type IntoIter = std::slice::Iter<'a, Link<E>>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}
