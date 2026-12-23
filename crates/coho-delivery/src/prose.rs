//! Turning an `asset:` reference in a body into the file it names.
//!
//! A Markdown or HTML field names an asset by **slug**, `![A bridge](asset:bridge-at-dusk)`,
//! rather than by URL, so the body carries no asset domain, survives being moved between
//! branches, and is seen by everything that counts a file as used. Nothing renders that on its
//! own: Coho records what the prose named in the entry's `body_assets`, delivery embeds those
//! assets as it embeds any asset field, and this turns one into the other.
//!
//! **Never resolve a body you may write back.** A resolved body holds URLs, and saving one
//! destroys the reference the scheme exists to keep. That is why resolving is a call you make,
//! [`EntryInfo::prose`](crate::EntryInfo::prose) or [`resolve`], and not something a read does
//! for you.
//!
//! A reference to an asset the entry does not carry is left exactly as written: an asset not
//! merged onto this ref, or a slug typed by hand. An image then falls back to its alt text.

use std::{collections::HashMap, sync::LazyLock};

use regex::{Captures, Regex};

use crate::Asset;

/// The scheme a body names an asset by.
pub const ASSET_SCHEME: &str = "asset:";

/// The key delivery sends an entry's prose assets under.
pub(crate) const BODY_ASSETS_FIELD: &str = "_bodyAssets";

/// A slug's shape, as the server reads one. These must agree.
const SLUG: &str = "[A-Za-z0-9][A-Za-z0-9._-]*";

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern is fixed and valid")
}

static WHOLE: LazyLock<Regex> = LazyLock::new(|| pattern(&format!("^{SLUG}$")));

/// `![alt](asset:slug)` and `[label](asset:slug)`, with Markdown's optional title after it.
/// Bare text is deliberately not a reference, so a body can write about the scheme.
static TARGET: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r#"(!?\[[^\]]*\]\(\s*){ASSET_SCHEME}({SLUG})(\s*(?:"[^"]*")?\s*\))"#
    ))
});

/// `src`, `href`, or `poster` naming an asset: a video directive's attribute in Markdown, or an
/// attribute in an HTML field. Only attributes that fetch something, and only when the whole
/// value is the reference, so `alt="asset:x"` is not mistaken for one.
static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r#"(\b(?:src|href|poster)\s*=\s*["']){ASSET_SCHEME}({SLUG})(["'])"#
    ))
});

/// What a body writes to name the asset with this slug.
pub fn reference(slug: &str) -> String {
    format!("{ASSET_SCHEME}{slug}")
}

/// The slug `value` references, or `None` when it is an ordinary URL or anything else. For
/// code that wants to find references rather than replace them.
pub fn referenced_slug(value: &str) -> Option<&str> {
    value
        .strip_prefix(ASSET_SCHEME)
        .filter(|slug| WHOLE.is_match(slug))
}

/// `text` with every `asset:` reference `assets` can place replaced by that asset's URL. A
/// reference to an asset that is not there, or to one with no URL, is left as written.
pub fn resolve(text: &str, assets: &[Asset]) -> String {
    if !text.contains(ASSET_SCHEME) {
        return text.to_owned();
    }
    let urls: HashMap<&str, &str> = assets
        .iter()
        .filter_map(|asset| Some((asset.slug.as_deref()?, asset.url.as_deref()?)))
        .collect();
    if urls.is_empty() {
        return text.to_owned();
    }
    let swap = |found: &Captures<'_>| match urls.get(&found[2]) {
        Some(url) => format!("{}{url}{}", &found[1], &found[3]),
        None => found[0].to_owned(),
    };
    let resolved = TARGET.replace_all(text, swap);
    ATTRIBUTE.replace_all(&resolved, swap).into_owned()
}
