//! The untyped client, against the spec's recordings.

mod support;

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use coho_delivery::{
    ContentConfig, DeliveryClient, DeliveryConfig, DeliveryError, EntriesQuery, Transport,
    TransportFuture,
};
use http::Request;
use support::{Answering, KEY, OTHER_KEY, Replay, body, json_file, recordings};

const TOKEN: &str = "coho_pt_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn released(transport: impl Transport + 'static, key: Option<&str>) -> DeliveryClient {
    let config = DeliveryConfig::released("https://delivery.test/", "p1");
    let config = match key {
        Some(key) => config.with_key(key),
        None => config,
    };
    DeliveryClient::new(config, Arc::new(transport), true)
}

fn preview(transport: impl Transport + 'static) -> DeliveryClient {
    let config = DeliveryConfig::preview("https://coho.test/", "acme", "p1", TOKEN).unwrap();
    DeliveryClient::new(config, Arc::new(transport), true)
}

/* REQUESTS */
/* REQUESTS */
/* REQUESTS */

#[tokio::test]
async fn requests_go_to_the_contracts_paths_with_the_key_in_a_header_and_parameters_in_order() {
    let answering = Answering::nothing();
    let client = released(answering.clone(), Some("secret"));

    let query = EntriesQuery {
        type_slug: Some("article".into()),
        order: Some("-rank".into()),
        limit: Some(3),
        locale: Some("en-US".into()),
        ..EntriesQuery::default()
    };
    client.entries("v1.0.0", &query).await.unwrap();
    client
        .entry_by_slug("release/1", "a b", None, None)
        .await
        .unwrap();
    client
        .entries_by_id("prod", &["id-2", "id-1"], Some(1), None)
        .await
        .unwrap();

    assert_eq!(
        answering.urls(),
        [
            "https://delivery.test/v1/projects/p1/v1.0.0/entries?limit=3&locale=en-US&order=-rank&type=article",
            "https://delivery.test/v1/projects/p1/release%2F1/entries-by-slug/a%20b",
            "https://delivery.test/v1/projects/p1/prod/entries-by-id?depth=1&ids=id-2,id-1",
        ]
    );
    for call in answering.calls() {
        assert_eq!(call.header("authorization"), Some("Bearer secret"));
        assert!(!call.url.contains("secret"));
    }
}

#[tokio::test]
async fn a_mount_replaces_the_url_and_project() {
    let answering = Answering::nothing();
    let config = DeliveryConfig::mounted("https://proxy.test/coho/v1/projects/p1/");
    let client = DeliveryClient::new(config, Arc::new(answering.clone()), false);

    client
        .entries("prod", &EntriesQuery::default())
        .await
        .unwrap();

    assert_eq!(
        answering.urls(),
        ["https://proxy.test/coho/v1/projects/p1/prod/entries"]
    );
    assert_eq!(answering.calls()[0].header("authorization"), None);
}

#[tokio::test]
async fn no_ids_asks_nothing() {
    let answering = Answering::nothing();
    let client = released(answering.clone(), None);

    let graph = client
        .entries_by_id::<&str>("prod", &[], None, None)
        .await
        .unwrap();

    assert!(graph.roots.is_empty());
    assert!(answering.calls().is_empty());
}

#[test]
fn a_config_never_prints_its_credential() {
    let released = DeliveryConfig::released("https://delivery.test", "p1").with_key("secret");
    assert!(!format!("{released:?}").contains("secret"));
    let preview = DeliveryConfig::preview("https://coho.test", "acme", "p1", TOKEN).unwrap();
    assert!(!format!("{preview:?}").contains(TOKEN));
}

/* PREVIEWS */
/* PREVIEWS */
/* PREVIEWS */

#[tokio::test]
async fn a_preview_reads_through_cohos_preview_mount_with_the_token_in_a_header() {
    let answering = Answering::nothing();
    let client = preview(answering.clone());

    client
        .entries("dev", &EntriesQuery::default())
        .await
        .unwrap();
    client
        .entry_by_slug("feature/x", "hello", None, None)
        .await
        .unwrap();

    assert_eq!(
        answering.urls(),
        [
            "https://coho.test/api/v1/accounts/acme/projects/p1/preview/dev/entries",
            "https://coho.test/api/v1/accounts/acme/projects/p1/preview/feature%2Fx/entries-by-slug/hello",
        ]
    );
    for call in answering.calls() {
        assert_eq!(
            call.header("authorization"),
            Some(&*format!("Bearer {TOKEN}"))
        );
    }
}

#[tokio::test]
async fn a_preview_is_never_answered_from_the_cache_even_one_that_says_it_may_be() {
    let headers = [("cache-control", "max-age=600"), ("etag", "\"a\"")];
    let answering = Answering::new(200, &headers, r#"{"roots": [], "entries": {}}"#);
    let client = preview(answering.clone());

    client
        .entries("dev", &EntriesQuery::default())
        .await
        .unwrap();
    client
        .entries("dev", &EntriesQuery::default())
        .await
        .unwrap();

    assert_eq!(answering.calls().len(), 2);
    assert_eq!(answering.calls()[1].header("if-none-match"), None);
}

#[test]
fn a_preview_takes_a_project_token() {
    let refused = DeliveryConfig::preview("https://coho.test", "acme", "p1", "eyJhbGciOi");
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("starting coho_pt_")
    );
}

/* REPLAYED */
/* REPLAYED */
/* REPLAYED */

#[tokio::test]
async fn reads_return_the_graph_as_delivery_sent_it() {
    let client = released(Replay::new(), Some(KEY));

    let entry = client
        .entry_by_slug("v0.0.1", "chain-1", Some(1), Some("en-US"))
        .await;
    let entry = entry.unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&*entry).unwrap(),
        body("entry-by-slug-depth-1")
    );
}

#[tokio::test]
async fn a_missing_entry_is_none_not_an_error() {
    let client = released(Replay::new(), Some(KEY));
    assert!(
        client
            .entry_by_slug("v0.0.1", "nope", None, None)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn every_refusal_carries_its_code_and_status() {
    let mut refused = 0;
    for (name, recorded) in recordings() {
        let status = recorded["response"]["status"].as_u64().unwrap() as u16;
        let problem = &recorded["response"]["body"];
        if status < 400 || problem["code"] == "ENTRY_NOT_FOUND" {
            continue;
        }
        let key = match recorded["request"]["auth"].as_str().unwrap() {
            "none" => None,
            "key" => Some(KEY),
            _ => Some(OTHER_KEY),
        };
        let client = released(Replay::new(), key);
        let error = ask(&client, recorded["request"]["path"].as_str().unwrap()).await;
        assert_eq!(problem["code"], error.code, "{name}");
        assert_eq!(error.status, status, "{name}");
        assert_eq!(error.problem.as_deref(), Some(problem), "{name}");
        assert!(
            error.to_string().starts_with(&format!("{}: ", error.code)),
            "{name}"
        );
        refused += 1;
    }
    assert!(refused >= 4);
}

/// The recorded path, asked through the read it belongs to.
async fn ask(client: &DeliveryClient, path: &str) -> DeliveryError {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let value = |name: &str| {
        query
            .split('&')
            .filter_map(|part| part.split_once('='))
            .find(|(each, _)| *each == name)
            .map(|(_, value)| value.to_owned())
    };
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let coho_ref = parts[0].replace("%2F", "/");
    let depth = value("depth").and_then(|depth| depth.parse().ok());
    let locale = value("locale");
    match (parts[1], parts.get(2)) {
        ("entries", None) => {
            let query = EntriesQuery {
                type_slug: value("type"),
                order: value("order"),
                limit: value("limit").and_then(|limit| limit.parse().ok()),
                offset: None,
                depth,
                locale,
            };
            client.entries(&coho_ref, &query).await.unwrap_err()
        }
        ("entries", Some(id)) => client
            .entry(&coho_ref, id, depth, locale.as_deref())
            .await
            .unwrap_err(),
        (_, slug) => client
            .entry_by_slug(&coho_ref, slug.unwrap(), depth, locale.as_deref())
            .await
            .unwrap_err(),
    }
}

#[tokio::test]
async fn a_ref_delivery_does_not_serve_says_to_preview_it() {
    let recorded = json_file("delivery/recordings/ref-not-found.json");
    let client = released(Replay::new(), Some(KEY));
    let error = ask(&client, recorded["request"]["path"].as_str().unwrap()).await;
    assert_eq!(error.code, "REF_NOT_FOUND");
    assert!(error.to_string().contains("with a project token"));
}

#[tokio::test]
async fn an_answer_that_is_not_a_problem_document_is_unexpected() {
    for (status, page) in [
        (502, "<html>Bad gateway</html>"),
        (200, "<html>Welcome</html>"),
    ] {
        let answering = Answering::new(status, &[("content-type", "text/html")], page);
        let client = released(answering, None);
        let error = client
            .entries("prod", &EntriesQuery::default())
            .await
            .unwrap_err();
        assert_eq!(
            (error.status, &*error.code),
            (status, "UNEXPECTED_RESPONSE")
        );
    }
}

#[tokio::test]
async fn a_request_that_gets_no_answer_is_unreachable_and_says_why() {
    struct Down;
    impl Transport for Down {
        fn send(&self, _: Request<()>) -> TransportFuture<'_> {
            Box::pin(async { Err("connection refused".into()) })
        }
    }
    let error = released(Down, None)
        .entries("prod", &EntriesQuery::default())
        .await
        .unwrap_err();
    assert_eq!((error.status, &*error.code), (0, "UNREACHABLE"));
    assert_eq!(
        error.to_string(),
        "Coho could not be reached: connection refused"
    );
}

/* CACHING */
/* CACHING */
/* CACHING */

#[tokio::test]
async fn a_tag_is_fetched_once() {
    let replay = Replay::new();
    let client = released(replay.clone(), Some(KEY));

    let first = client
        .entry_by_slug("v0.0.1", "chain-1", Some(1), Some("en-US"))
        .await
        .unwrap();
    let second = client
        .entry_by_slug("v0.0.1", "chain-1", Some(1), Some("en-US"))
        .await
        .unwrap();

    assert_eq!(first, second);
    assert_eq!(replay.calls().len(), 1);
}

#[tokio::test]
async fn a_stale_answer_is_revalidated_and_a_304_reuses_it() {
    let replay = Replay::new();
    let now = Arc::new(AtomicU64::new(1_800_000_000));
    let clock = now.clone();
    let client =
        released(replay.clone(), Some(KEY)).with_clock(move || clock.load(Ordering::SeqCst) as f64);
    client
        .entry_by_slug("v0.0.1", "chain-1", Some(1), Some("en-US"))
        .await
        .unwrap();

    // A year and a day later, the tag's answer is stale, so the client asks again.
    now.fetch_add(366 * 24 * 3600, Ordering::SeqCst);
    let again = client
        .entry_by_slug("v0.0.1", "chain-1", Some(1), Some("en-US"))
        .await;

    let again = again.unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&*again).unwrap(),
        body("entry-by-slug-depth-1")
    );
    let calls = replay.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1].header("if-none-match"),
        Some("\"entry-by-slug-depth-1\"")
    );
}

#[tokio::test]
async fn the_cache_can_be_turned_off() {
    let replay = Replay::new();
    let config = DeliveryConfig::released("https://delivery.test", "p1").with_key(KEY);
    let client = DeliveryClient::new(config, Arc::new(replay.clone()), false);

    client
        .entry_by_slug("v0.0.1", "chain-1", Some(1), Some("en-US"))
        .await
        .unwrap();
    client
        .entry_by_slug("v0.0.1", "chain-1", Some(1), Some("en-US"))
        .await
        .unwrap();

    assert_eq!(replay.calls().len(), 2);
}

/* THE ENVIRONMENT */
/* THE ENVIRONMENT */
/* THE ENVIRONMENT */

fn config(vars: &[(&str, &str)]) -> Result<ContentConfig, String> {
    ContentConfig::from_vars(|name| {
        vars.iter()
            .find(|(each, _)| *each == name)
            .map(|(_, value)| (*value).to_owned())
    })
    .map_err(|error| error.to_string())
}

#[test]
fn a_delivery_url_reads_released_content() {
    let config = config(&[
        ("COHO_DELIVERY_URL", "https://delivery.test"),
        ("COHO_DELIVERY_KEY", "secret"),
        ("COHO_PROJECT", "p1"),
        ("COHO_REF", "prod"),
        ("COHO_LOCALE", "en-US"),
    ]);
    let delivery = DeliveryConfig::released("https://delivery.test", "p1").with_key("secret");
    assert_eq!(
        config,
        Ok(ContentConfig::new(delivery, "prod").with_locale("en-US"))
    );
}

#[test]
fn a_preview_token_reads_a_preview() {
    let config = config(&[
        ("COHO_PREVIEW_TOKEN", TOKEN),
        ("COHO_URL", "https://coho.test"),
        ("COHO_ACCOUNT", "acme"),
        ("COHO_PROJECT", "p1"),
        ("COHO_REF", "dev"),
        // Set for the other side, and ignored: a preview does not read delivery.
        ("COHO_DELIVERY_URL", "https://delivery.test"),
    ])
    .unwrap();
    assert_eq!(
        config.delivery.base_url(),
        "https://coho.test/api/v1/accounts/acme/projects/p1/preview"
    );
    assert!(config.delivery.is_preview());
    assert_eq!((config.coho_ref.as_str(), config.locale), ("dev", None));
}

#[test]
fn a_token_and_a_key_together_are_refused() {
    let refused = config(&[
        ("COHO_PREVIEW_TOKEN", TOKEN),
        ("COHO_DELIVERY_KEY", "secret"),
    ]);
    assert!(refused.unwrap_err().contains("not both"));
}

#[test]
fn what_is_missing_is_named_and_an_empty_value_counts_as_unset() {
    let refused = config(&[
        ("COHO_DELIVERY_URL", "https://delivery.test"),
        ("COHO_PROJECT", " "),
        ("COHO_REF", ""),
    ]);
    assert_eq!(
        refused.unwrap_err(),
        "Coho: COHO_PROJECT, COHO_REF are needed to read released content"
    );
    let refused = config(&[
        ("COHO_PREVIEW_TOKEN", TOKEN),
        ("COHO_URL", "https://coho.test"),
        ("COHO_PROJECT", "p1"),
        ("COHO_REF", "dev"),
    ]);
    assert_eq!(
        refused.unwrap_err(),
        "Coho: COHO_ACCOUNT is needed to read a preview, since COHO_PREVIEW_TOKEN is set"
    );
}
