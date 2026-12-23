//! The spec's recordings, read through the code generated for their types: what a project's
//! code does.

#[path = "../../coho-delivery/tests/support/mod.rs"]
mod support;

/// The generated code this repository commits, compiled as an application would.
mod expected {
    pub mod assets;
    pub mod cli_next_blog;
    pub mod delivery_fixture;
    pub mod inheritance;
    pub mod item_links;
    pub mod lists;
    pub mod nested;
    pub mod repeaters;
    pub mod singletons;
    pub mod traits;
}

use std::sync::{Arc, Mutex};

use coho_delivery::{
    AnyEntry, ClientOptions, ContentConfig, DeliveryConfig, Graph, Issue, IssueKind, Link, Shape,
    Transport, UntypedEntry, hydrate,
};
use expected::{
    cli_next_blog,
    delivery_fixture::{Article, Citation, Coho, Figure, Outline},
    inheritance, item_links, singletons, traits,
};
use serde_json::{Value, json};
use support::{Answering, BASE, KEY, Replay, graph, recordings};

fn config(locale: Option<&str>) -> ContentConfig {
    let delivery = DeliveryConfig::released("https://delivery.test", "p1").with_key(KEY);
    let config = ContentConfig::new(delivery, "v0.0.1");
    match locale {
        Some(locale) => config.with_locale(locale),
        None => config,
    }
}

fn coho() -> Coho {
    let options = ClientOptions::new()
        .transport(Replay::new())
        .on_issue(|issue| panic!("{}", issue.message));
    Coho::with_options(config(Some("en-US")), options)
}

fn mounted(transport: impl Transport + 'static) -> (ContentConfig, ClientOptions) {
    let config = ContentConfig::new(DeliveryConfig::mounted(BASE), "prod");
    (
        config,
        ClientOptions::new().transport(transport).without_cache(),
    )
}

/// A recording's graph, built by the generated code, which reported nothing.
fn hydrated(recording: &str) -> Vec<AnyEntry> {
    hydrate(&graph(recording), &Coho::shape(), &|issue| {
        panic!("{}", issue.message)
    })
}

fn built(body: Value, shape: &Shape) -> (Vec<AnyEntry>, Vec<Issue>) {
    let graph: Graph = serde_json::from_value(body).unwrap();
    let issues = Mutex::new(Vec::new());
    let entries = hydrate(&graph, shape, &|issue| {
        issues.lock().unwrap().push(issue.clone())
    });
    (entries, issues.into_inner().unwrap())
}

/// A link that is not here, by its id and why.
fn missing<E>(link: &Link<E>) -> (&str, &str) {
    let unresolved = link.unresolved().unwrap();
    (&unresolved.id, &unresolved.reason)
}

/* TYPED READS */
/* TYPED READS */
/* TYPED READS */

#[tokio::test]
async fn a_typed_read_returns_the_types_struct_with_its_references_followed() {
    let article = coho()
        .article
        .by_slug("chain-1")
        .depth(1)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        (&*article.slug, &*article.type_slug),
        ("chain-1", "article")
    );
    assert_eq!(article.locale.as_deref(), Some("en-US"));
    assert_eq!(
        (article.title.as_deref(), article.rank),
        (Some("Chain 1"), Some(101))
    );
    let second = article.related[0].found().unwrap();
    assert_eq!(second.slug, "chain-2");
    // One link further is beyond the depth asked for, and says so.
    assert_eq!(second.related[0].unresolved().unwrap().reason, "depth");
}

#[tokio::test]
async fn references_become_their_targets_or_stubs_that_say_why() {
    let article = coho()
        .article
        .by_slug("chain-1")
        .depth(2)
        .await
        .unwrap()
        .unwrap();
    let second = article.related[0].found().unwrap();

    // chain-2 links chain-3, and an entry that is not on the ref.
    assert_eq!(second.related.len(), 2);
    assert_eq!(second.related[1].unresolved().unwrap().reason, "absent");
    let found: Vec<&str> = second.related.found().map(|each| &*each.slug).collect();
    assert_eq!(found, ["chain-3"]);
    // chain-3 links back to chain-1, which is still being built: a stub, not a loop.
    let third = second.related[0].found().unwrap();
    assert_eq!(missing(&third.related[0]), (&*article.id, "cycle"));
}

#[tokio::test]
async fn a_list_is_ordered_by_a_sortable_field_and_says_whether_more_follow() {
    let page = coho().article.list().order("-rank").limit(3).await.unwrap();

    let slugs: Vec<&str> = page.iter().map(|each| &*each.slug).collect();
    assert_eq!(slugs, ["chain-3", "chain-2", "chain-1"]);
    assert!(page.has_more);
}

#[tokio::test]
async fn a_missing_entry_is_none_and_so_is_one_of_another_type() {
    let options = ClientOptions::new().transport(Replay::new());
    let without_locale = Coho::with_options(config(None), options);
    assert!(
        without_locale
            .article
            .by_slug("nope")
            .await
            .unwrap()
            .is_none()
    );
    // A slug is unique per ref, not per type, so a typed read checks what it found.
    let coho = coho();
    assert!(
        coho.notice
            .by_slug("chain-1")
            .depth(1)
            .await
            .unwrap()
            .is_none()
    );
    let any = coho.by_slug("chain-1").depth(1).await.unwrap().unwrap();
    assert!(any.downcast_ref::<Article>().is_some());
}

#[test]
fn an_untranslated_field_is_none() {
    let entries = hydrated("entries-fr");
    let title = |slug: &str| {
        let entry = entries.iter().find(|entry| entry.slug == slug).unwrap();
        entry.downcast_ref::<Article>().unwrap().title.clone()
    };
    assert_eq!(title("chain-1"), None);
    assert!(title("entry-fr").is_some());
}

#[test]
fn every_recorded_answer_builds_without_an_issue() {
    let mut answers = 0;
    for (name, recorded) in recordings() {
        if recorded["response"]["status"] == 200 {
            assert_eq!(hydrated(&name).len(), graph(&name).roots.len(), "{name}");
            answers += 1;
        }
    }
    assert!(answers > 5);
}

/* ASSETS AND ITEMS */
/* ASSETS AND ITEMS */
/* ASSETS AND ITEMS */

fn figure(recording: &str) -> coho_delivery::Entry<Figure> {
    hydrated(recording)[0].downcast().unwrap()
}

#[test]
fn assets_are_embedded_and_a_gone_one_is_none_or_left_out() {
    let figure = figure("entry-with-assets");
    let image = figure.image.as_ref().unwrap();
    assert_eq!(image.slug.as_deref(), Some("bridge"));
    assert_eq!(image.alt.as_deref(), Some("A suspension bridge at dusk"));
    assert!(figure.poster.is_none());
    let gallery: Vec<_> = figure
        .gallery
        .iter()
        .filter_map(|each| each.slug.as_deref())
        .collect();
    assert_eq!(gallery, ["bridge", "logo", "brochure"]);
    // The body names its figure by slug, and the entry carries what it named.
    assert_eq!(
        figure.prose(figure.body.as_deref().unwrap()),
        format!(
            "A figure, and the bridge: ![A bridge]({})",
            image.url.as_deref().unwrap()
        )
    );
}

#[test]
fn repeater_items_are_their_components() {
    let figure = figure("entry-with-repeater");
    let first: &Citation = &figure.sources[0];
    assert_eq!(
        (&*first.type_slug, &*first.authors, first.year),
        ("citation", "ASCE", 2022)
    );
    assert_eq!(figure.sources[1].url, None);
}

#[test]
fn localized_items_and_lists_are_read_as_the_locale_has_them() {
    let figure = figure("entry-with-localized-items");
    // German has the first step's label and not the second's.
    let labels: Vec<_> = figure
        .steps
        .iter()
        .map(|step| step.label.as_deref())
        .collect();
    assert_eq!(labels, [Some("Messen"), None]);
    // None on purpose in this locale: an empty list, which is not "untranslated".
    assert_eq!(figure.keywords, Some(Vec::new()));
    assert_eq!(figure.sizes, [3, 5]);
}

#[test]
fn items_inside_items_are_typed_at_every_level() {
    let outline = hydrated("entry-with-nested-items")[0]
        .downcast::<Outline>()
        .unwrap();
    let section = &outline.sections[0];
    assert_eq!(section.heading.as_deref(), Some("Plan"));
    let point = &section.points[0];
    assert_eq!(point.text.as_deref(), Some("Survey"));
    assert_eq!(point.children[0].text.as_deref(), Some("Measure"));
    // The third level is only in pt-BR, so it is here, with its text left out.
    assert_eq!(point.children[0].children[0].text, None);
    assert_eq!(section.notes.len(), 1);
}

#[test]
fn an_items_asset_and_reference_are_embedded_and_followed_as_an_entrys_are() {
    let figure = figure("entry-with-item-links");
    let [first, second] = &*figure.steps else {
        panic!("{} steps", figure.steps.len());
    };
    assert_eq!(
        first.image.as_ref().unwrap().slug.as_deref(),
        Some("bridge")
    );
    assert_eq!(first.related.found().unwrap().slug, "chain-1");
    assert!(second.image.is_none());
    assert_eq!(second.related.unresolved().unwrap().reason, "absent");
}

/* WHAT A TYPE SAYS CANNOT HAPPEN */
/* WHAT A TYPE SAYS CANNOT HAPPEN */
/* WHAT A TYPE SAYS CANNOT HAPPEN */

fn one(type_slug: &str, fields: Value) -> Value {
    json!({
        "roots": ["e1"],
        "entries": {"e1": {"id": "e1", "slug": "slug-e1", "type": type_slug, "fields": fields}},
        "unresolved": {},
    })
}

fn with_second(mut body: Value, type_slug: &str, fields: Value) -> Value {
    body["entries"]["e2"] = json!({"id": "e2", "slug": "two", "type": type_slug, "fields": fields});
    body
}

#[tokio::test]
async fn a_missing_field_its_type_always_has_reads_as_empty_and_is_reported_once() {
    let issues: Arc<Mutex<Vec<Issue>>> = Arc::default();
    let heard = issues.clone();
    let (config, options) = mounted(Answering::json(&one("tag", json!({}))));
    let options = options.on_issue(move |issue| heard.lock().unwrap().push(issue.clone()));
    let coho = cli_next_blog::Coho::with_options(config, options);

    let tag = coho.tag.by_slug("slug-e1").await.unwrap().unwrap();
    coho.tag.by_slug("slug-e1").await.unwrap();

    assert_eq!(tag.name, "");
    let issues = issues.lock().unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(
        (issues[0].kind, &*issues[0].field),
        (IssueKind::MissingField, "name")
    );
    assert_eq!(
        issues[0].message,
        "tag 'slug-e1' has no 'name', which its type requires"
    );
}

#[test]
fn a_value_its_struct_refuses_leaves_the_entry_out_and_a_link_to_it_is_an_invalid_stub() {
    let body = with_second(
        one("article", json!({"related": ["e2"]})),
        "article",
        json!({"rank": "first"}),
    );
    let mut both = body;
    both["roots"] = json!(["e1", "e2"]);
    let (entries, issues) = built(both, &Coho::shape());

    assert_eq!(entries.len(), 1);
    let article = entries[0].downcast_ref::<Article>().unwrap();
    assert_eq!(missing(&article.related[0]), ("e2", "invalid"));
    assert_eq!(
        (issues[0].kind, &*issues[0].field),
        (IssueKind::InvalidValue, "rank")
    );
    assert!(
        issues[0]
            .message
            .ends_with("does not match its type, and is left out: rank: is not a whole number"),
        "{}",
        issues[0].message
    );
}

#[test]
fn a_target_of_a_type_the_field_does_not_link_to_is_a_type_stub() {
    let body = with_second(
        one("article", json!({"related": ["e2"]})),
        "notice",
        json!({}),
    );
    let (entries, _) = built(body, &Coho::shape());
    let article = entries[0].downcast_ref::<Article>().unwrap();
    assert_eq!(missing(&article.related[0]), ("e2", "type"));
}

#[test]
fn an_item_of_a_component_the_code_has_no_struct_for_is_left_out_and_reported() {
    let body = one(
        "outline",
        json!({"sections": [{
            "_id": "s1", "_type": "outlineSection", "heading": "Plan",
            "points": [
                {"_id": "p1", "_type": "point", "text": "Kept", "children": [{"_id": "p2", "_type": "diagram"}]},
                {"_id": "p3", "_type": "diagram"},
            ],
        }]}),
    );
    let (entries, issues) = built(body, &Coho::shape());
    let outline = entries[0].downcast_ref::<Outline>().unwrap();
    assert_eq!(outline.sections[0].points.len(), 1);
    assert!(outline.sections[0].points[0].children.is_empty());
    let mut fields: Vec<_> = issues
        .iter()
        .map(|issue| (issue.kind, &*issue.field))
        .collect();
    fields.sort_by_key(|(_, field)| *field);
    assert_eq!(
        fields,
        [
            (IssueKind::UnknownItem, "sections/0/points"),
            (IssueKind::UnknownItem, "sections/0/points/0/children"),
        ]
    );
}

#[test]
fn without_a_shape_entries_are_untyped_and_references_stay_ids() {
    let entries = hydrate(&graph("entry-by-slug-depth-1"), &Shape::new(), &|_| {});
    let entry = entries[0].downcast_ref::<UntypedEntry>().unwrap();
    assert_eq!(entry.fields["title"], "Chain 1");
    assert_eq!(
        entry.fields["related"],
        json!(["00000000-0000-7000-8000-0000000000c2"])
    );
}

/* FAMILIES, TRAITS, AND SINGLETONS */
/* FAMILIES, TRAITS, AND SINGLETONS */
/* FAMILIES, TRAITS, AND SINGLETONS */

#[tokio::test]
async fn a_base_type_reads_its_family_and_keeps_each_entry_as_its_own_type() {
    use inheritance::{LandingPage, PremiumService, QuoteBlock, ServicePage, TextBlock};
    let (config, options) = mounted(Answering::json(&json!({
        "roots": ["s1", "p1", "l1", "m1"],
        "entries": {
            "s1": {"id": "s1", "slug": "surveys", "type": "servicePage", "fields": {
                "summary": "We survey.", "priceBand": "Modest", "related": ["p1"]}},
            "p1": {"id": "p1", "slug": "retainer", "type": "premiumService", "fields": {
                "summary": "On call.", "sla": 4, "blocks": [
                    {"_id": "b1", "_type": "textBlock", "heading": "One"},
                    {"_id": "b2", "_type": "quoteBlock", "heading": "Two", "quote": "Said."}]}},
            "l1": {"id": "l1", "slug": "spring", "type": "landingPage", "fields": {}},
            "m1": {"id": "m1", "slug": "main", "type": "menu", "fields": {
                "items": ["l1", "s1"], "featured": "l1"}},
        },
        "unresolved": {},
        "hasMore": false,
    })));
    let coho = inheritance::Coho::with_options(config, options.on_issue(|_| {}));

    let pages = coho.page.list().await.unwrap().items;
    assert_eq!(pages.len(), 3);
    // Every page has a page's fields, and is its own type too, and each type between.
    assert_eq!(pages[1].summary.as_deref(), Some("On call."));
    assert!(pages[0].downcast_ref::<PremiumService>().is_none());
    assert_eq!(pages[1].downcast_ref::<PremiumService>().unwrap().sla, 4);
    assert!(pages[1].downcast_ref::<ServicePage>().is_some());
    assert!(pages[2].downcast_ref::<LandingPage>().is_some());
    // A link to a base type holds a subtype, and so does a repeater of one.
    let related = pages[0].related[0].found().unwrap();
    assert!(related.downcast_ref::<PremiumService>().is_some());
    assert_eq!(pages[1].blocks[0].heading, "One");
    assert!(pages[1].blocks[0].downcast_ref::<TextBlock>().is_some());
    assert_eq!(
        pages[1].blocks[1]
            .downcast_ref::<QuoteBlock>()
            .unwrap()
            .quote,
        "Said."
    );
    // Service pages are premium services too, and never a landing page.
    assert_eq!(coho.service_page.list().await.unwrap().len(), 2);

    let menu = &coho.menu.list().await.unwrap().items[0];
    let slugs: Vec<&str> = menu.items.found().map(|page| &*page.slug).collect();
    assert_eq!(slugs, ["spring", "surveys"]);
    // `featured` links service pages, and a landing page is not one.
    assert_eq!(missing(&menu.featured), ("l1", "type"));
}

#[test]
fn an_entry_of_any_type_with_a_trait_goes_where_the_trait_is_taken() {
    use traits::{Article, Publishing, PublishingStatus, Seo};
    fn title(of: &impl Seo) -> Option<&str> {
        of.meta_title()
    }
    fn is_live(of: &impl Publishing) -> bool {
        of.status() == Some(&PublishingStatus::Live)
    }
    let body = one(
        "article",
        json!({
            "title": "News today", "metaTitle": "News", "publishedAt": "2026-10-01T09:00:00Z",
            "status": "live", "priority": 2,
        }),
    );
    let (entries, _) = built(body, &traits::Coho::shape());
    let article = entries[0].downcast::<Article>().unwrap();

    // The entry, and its struct.
    assert_eq!(title(&article), Some("News"));
    assert_eq!(title(&*article), Some("News"));
    assert!(is_live(&article));
    assert_eq!(
        article.published_at.to_rfc3339(),
        "2026-10-01T09:00:00+00:00"
    );
    assert!(matches!(article.author, Link::Empty));
}

#[test]
fn a_field_of_several_types_is_an_enum_of_them() {
    use item_links::{Landing, LandingBlocks, TeaserRelated};
    let body = json!({
        "roots": ["l1"],
        "entries": {
            "l1": {"id": "l1", "slug": "spring", "type": "landing", "fields": {"title": "Spring", "blocks": [
                {"_id": "b1", "_type": "hero"},
                {"_id": "b2", "_type": "teaser", "related": ["l2", "a1"]},
            ]}},
            "l2": {"id": "l2", "slug": "autumn", "type": "landing", "fields": {"title": "Autumn"}},
            "a1": {"id": "a1", "slug": "news", "type": "article", "fields": {"title": "News"}},
        },
        "unresolved": {},
    });
    let (entries, _) = built(body, &item_links::Coho::shape());
    let landing = entries[0].downcast_ref::<Landing>().unwrap();

    assert!(matches!(landing.blocks[0], LandingBlocks::Hero(_)));
    // Whatever its type, it has what every item has.
    assert_eq!(landing.blocks[1].id, "b2");
    let LandingBlocks::Teaser(teaser) = &landing.blocks[1] else {
        panic!("{:?}", landing.blocks[1]);
    };
    let related: Vec<String> = teaser
        .related
        .found()
        .map(|each| match each {
            TeaserRelated::Article(article) => format!("article {}", article.slug),
            TeaserRelated::Landing(landing) => format!("landing {}", landing.slug),
        })
        .collect();
    assert_eq!(related, ["landing autumn", "article news"]);
}

#[tokio::test]
async fn a_singleton_is_read_by_its_getter_at_its_fixed_slug() {
    let answering = Answering::json(&one("siteSettings", json!({"siteName": "Field notes"})));
    let (config, options) = mounted(answering.clone());
    let coho = singletons::Coho::with_options(config, options);

    let settings = coho.site_settings.get().await.unwrap().unwrap();

    assert_eq!(settings.site_name, "Field notes");
    assert_eq!(
        answering.urls()[0],
        format!("{BASE}/prod/entries-by-slug/site-settings")
    );
    // Another type's entry at that slug is not the singleton's.
    assert!(coho.home_page.get().await.unwrap().is_none());
}

#[test]
fn the_source_names_the_type_model() {
    assert_eq!(Coho::SOURCE.coho_ref, "v0.0.1");
    assert!(Coho::SOURCE.schema_hash.starts_with("sha256:"));
    assert_eq!(
        Coho::CONTENT_TYPES,
        ["article", "figure", "notice", "outline"]
    );
}
