//! Webhook signatures, against the spec's cases.

mod support;

use coho_delivery::webhooks::{Event, Reason, WebhookError, verify_at};
use http::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;
use support::json_file;

struct Case {
    name: String,
    secret: String,
    headers: HeaderMap,
    body: String,
    now: u64,
    valid: bool,
    reason: Option<String>,
}

fn cases() -> Vec<Case> {
    let spec = json_file("webhooks/signatures.json");
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let cases = spec["cases"].as_array().unwrap();
    cases
        .iter()
        .map(|case| Case {
            name: text(&case["name"]),
            secret: text(&case["secret"]),
            headers: case["headers"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, value)| {
                    let name: HeaderName = name.parse().unwrap();
                    (
                        name,
                        HeaderValue::from_str(value.as_str().unwrap()).unwrap(),
                    )
                })
                .collect(),
            body: text(&case["body"]),
            now: case["now"].as_u64().unwrap(),
            valid: case["valid"].as_bool().unwrap(),
            reason: case["reason"].as_str().map(str::to_owned),
        })
        .collect()
}

fn named(name: &str) -> Case {
    cases().into_iter().find(|case| case.name == name).unwrap()
}

fn verify(case: &Case, secrets: &[&str]) -> Result<Event, WebhookError> {
    verify_at(case.body.as_bytes(), &case.headers, secrets, case.now, 300)
}

#[test]
fn the_specs_cases() {
    let cases = cases();
    assert!(cases.len() > 5);
    for case in cases {
        let answer = verify(&case, &[&case.secret]);
        match answer {
            Ok(_) => assert!(case.valid, "{} was accepted", case.name),
            Err(refused) => {
                assert!(!case.valid, "{}: {refused}", case.name);
                let reason = match refused.reason {
                    Reason::Headers => "headers",
                    Reason::Timestamp => "timestamp",
                    Reason::Signature => "signature",
                    other => panic!("{}: {other:?}", case.name),
                };
                assert_eq!(case.reason.as_deref(), Some(reason), "{}", case.name);
            }
        }
    }
}

#[test]
fn an_accepted_request_answers_its_event() {
    let case = named("coho-event");
    let event = verify(&case, &[&case.secret]).unwrap();
    assert_eq!(case.headers["webhook-id"], *event.id);
    assert_eq!(event.kind, "environment.promoted");
    assert_eq!(event.created_at, "2026-11-02T14:03:11.204Z");
    assert_eq!(event.project["name"], "Café Zürich — site");
    assert_eq!(event.actor["kind"], "person");
    assert_eq!(event.data["environment"], "prod");
}

#[test]
fn a_request_signed_with_any_one_of_the_secrets_is_accepted() {
    let case = named("coho-event");
    let other = named("wrong-secret").secret;
    assert!(verify(&case, &[&other, &case.secret]).is_ok());
    assert!(verify(&case, &[&case.secret, &other]).is_ok());
    assert_eq!(
        verify(&case, &[&other]).unwrap_err().reason,
        Reason::Signature
    );
}

#[test]
fn a_secret_that_is_not_a_webhook_secret_is_the_receivers_mistake() {
    let case = named("coho-event");
    let bare = case.secret.trim_start_matches("whsec_");
    for secrets in [&[bare][..], &["whsec_not base64"], &[]] {
        let refused = verify(&case, secrets).unwrap_err();
        assert_eq!(refused.reason, Reason::Secret);
        assert!(refused.to_string().starts_with("Coho: "));
    }
}

#[test]
fn an_empty_header_is_a_missing_one_and_the_refusal_names_it() {
    let mut case = named("coho-event");
    case.headers
        .insert("webhook-id", HeaderValue::from_static(""));
    let refused = verify(&case, &[&case.secret]).unwrap_err();
    assert_eq!(refused.reason, Reason::Headers);
    assert!(refused.to_string().contains("webhook-id"));
}

#[test]
fn a_timestamp_that_is_not_a_number_is_refused_for_its_timestamp() {
    let mut case = named("coho-event");
    case.headers.insert(
        "webhook-timestamp",
        HeaderValue::from_static("1793628191.0"),
    );
    assert_eq!(
        verify(&case, &[&case.secret]).unwrap_err().reason,
        Reason::Timestamp
    );
}
