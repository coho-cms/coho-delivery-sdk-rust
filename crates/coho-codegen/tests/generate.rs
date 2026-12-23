//! What the generator writes: for the spec's fixtures, byte for byte, and for the cases they
//! do not have.

use std::{env, fs, path::PathBuf};

use coho_codegen::{Generated, drift, generate, parse_model, write};
use serde_json::{Value, json};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/* THE FIXTURES */
/* THE FIXTURES */
/* THE FIXTURES */

/// After changing the generator, rewrite what is expected and review the diff:
/// `UPDATE_EXPECTED=1 cargo test -p coho-codegen --test generate`.
#[test]
fn each_fixture_generates_what_is_committed() {
    let mut fixtures = 0;
    for file in fs::read_dir(root().join("../../spec/type-model/fixtures")).unwrap() {
        let file = file.unwrap().path();
        let name = file
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .replace('-', "_");
        let body = fs::read_to_string(&file).unwrap();
        let generated = generate(&parse_model(&body, &name).unwrap()).unwrap();
        let expected = root().join("tests/expected").join(&name);
        if env::var_os("UPDATE_EXPECTED").is_some() {
            write(&generated.files, &expected).unwrap();
        }
        let differs = drift(&generated.files, &expected);
        assert!(
            differs.is_empty(),
            "{name}: {differs:?}. Run with UPDATE_EXPECTED=1, and review the diff"
        );
        fixtures += 1;
    }
    assert!(fixtures >= 10);
}

#[test]
fn generation_is_a_pure_function_of_the_model() {
    let file = root().join("../../spec/type-model/fixtures/cli-next-blog.json");
    let model: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    // The same types, listed in another order.
    let mut shuffled = model.clone();
    let types = model["types"].as_object().unwrap().clone();
    shuffled["types"] = types
        .into_iter()
        .rev()
        .collect::<serde_json::Map<_, _>>()
        .into();
    assert_ne!(model.to_string(), shuffled.to_string());
    assert_eq!(generate(&model), generate(&shuffled));
}

/* NAMES */
/* NAMES */
/* NAMES */

fn field(id: &str, kind: &str, more: Value) -> Value {
    let mut field = json!({
        "id": id, "name": id, "kind": kind,
        "presence": "maybe", "required": false, "localized": false, "sortable": false,
    });
    merge(&mut field, more);
    field
}

fn merge(into: &mut Value, more: Value) {
    if let Value::Object(more) = more {
        into.as_object_mut().unwrap().extend(more);
    }
}

fn model_of(slug: &str, fields: &[Value], more: Value) -> Value {
    let mut thing = json!({"slug": slug, "name": "Thing", "version": "1", "fields": fields});
    merge(&mut thing, more);
    json!({
        "irVersion": "1.8",
        "source": {"project": "p1", "ref": "v1.0.0", "immutable": true, "schemaHash": "sha256:0"},
        "types": {slug: thing},
    })
}

fn of(fields: &[Value]) -> Generated {
    generate(&model_of("thing", fields, json!({}))).unwrap()
}

#[track_caller]
fn has(generated: &Generated, path: &str, text: &str) {
    let found = generated.files.iter().find(|file| file.path == path);
    let contents = &found
        .unwrap_or_else(|| panic!("nothing generated {path}"))
        .contents;
    assert!(
        contents.contains(text),
        "{path} has no {text:?}:\n{contents}"
    );
}

#[test]
fn a_field_named_like_a_system_value_or_a_keyword_gets_an_underscore_and_keeps_its_id() {
    let generated = of(&[
        field("slug", "text", json!({})),
        field("type", "text", json!({})),
        field("base", "text", json!({})),
    ]);
    has(&generated, "thing.rs", "pub slug_: Option<String>,");
    has(
        &generated,
        "thing.rs",
        "slug_: values.text_or_none(\"slug\")?,",
    );
    has(
        &generated,
        "thing.rs",
        "type_: values.text_or_none(\"type\")?,",
    );
    has(&generated, "thing.rs", "pub base_: Option<String>,");
}

#[test]
fn a_type_named_like_rust_or_the_generated_code_gets_entry_after_it() {
    for (slug, name, file) in [
        ("option", "OptionEntry", "option_entry.rs"),
        ("coho", "CohoEntry", "coho_entry.rs"),
        ("string", "StringEntry", "string_entry.rs"),
    ] {
        let generated = generate(&model_of(slug, &[], json!({}))).unwrap();
        has(&generated, file, &format!("pub struct {name} {{"));
        assert!(generated.warnings[0].contains(&format!("is named {name}")));
    }
}

#[test]
fn a_type_read_like_a_member_of_the_client_is_read_with_type_after_it() {
    let generated = generate(&model_of("content", &[], json!({}))).unwrap();
    has(
        &generated,
        "coho.rs",
        "content_type: content.of_type(\"content\"),",
    );
    assert!(generated.warnings[0].contains("coho.content_type"));
}

#[test]
fn two_types_or_two_fields_with_one_name_are_refused() {
    let mut model = model_of("thing", &[], json!({}));
    model["types"]["Thing"] = json!({"slug": "Thing", "name": "Other", "fields": []});
    let refused = generate(&model).unwrap_err().to_string();
    assert!(
        refused.contains("would both be the type Thing"),
        "{refused}"
    );

    let fields = [
        field("heroImage", "text", json!({})),
        field("hero_image", "text", json!({})),
    ];
    let refused = generate(&model_of("thing", &fields, json!({})))
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("would both be hero_image in Rust"),
        "{refused}"
    );
}

/* KINDS */
/* KINDS */
/* KINDS */

#[test]
fn an_unknown_kind_is_untyped_with_a_warning_never_a_failure() {
    let generated = of(&[field("where", "geopoint", json!({}))]);
    has(&generated, "thing.rs", "pub where_: runtime::Json,");
    assert_eq!(generated.warnings.len(), 1);
    assert!(generated.warnings[0].contains("thing.where is a 'geopoint'"));

    let generated = of(&[field("spots", "list", json!({"item": "geopoint"}))]);
    has(&generated, "thing.rs", "spots: values.values(\"spots\")?,");
    assert!(generated.warnings[0].contains("is a list of 'geopoint'"));
}

#[test]
fn a_list_is_empty_when_absent_unless_it_is_localized() {
    let generated = of(&[
        field("names", "list", json!({"item": "text"})),
        field(
            "sizes",
            "list",
            json!({"item": "integer", "presence": "always"}),
        ),
        field(
            "keywords",
            "list",
            json!({"item": "text", "localized": true}),
        ),
    ]);
    has(&generated, "thing.rs", "pub names: Vec<String>,");
    has(
        &generated,
        "thing.rs",
        "sizes: values.integers(\"sizes\")?,",
    );
    has(&generated, "thing.rs", "pub keywords: Option<Vec<String>>,");
    has(
        &generated,
        "thing.rs",
        "Empty is a value: none in this locale.",
    );
}

#[test]
fn a_choice_is_an_open_enum() {
    let values = json!({"values": ["wide", "it's \"big\"", "16:9", "169", "other", "—"]});
    let mut values = values;
    merge(&mut values, json!({"presence": "always"}));
    let generated = of(&[field("layout", "choice", values)]);
    has(&generated, "thing.rs", "pub layout: ThingLayout,");
    has(&generated, "thing.rs", "Self::Wide => \"wide\",");
    has(
        &generated,
        "thing.rs",
        "\"it's \\\"big\\\"\" => Self::ItSBig,",
    );
    has(&generated, "thing.rs", "\"16:9\" => Self::V169,");
    has(&generated, "thing.rs", "\"169\" => Self::V1692,");
    has(&generated, "thing.rs", "\"other\" => Self::Other2,");
    has(&generated, "thing.rs", "\"—\" => Self::Value,");
    has(&generated, "thing.rs", "_ => Self::Other(value),");
}

#[test]
fn a_singleton_is_read_by_one_getter_at_the_slug_the_type_model_names() {
    let more = json!({"singleton": true, "entrySlug": "the-thing"});
    let generated = generate(&model_of("thing", &[], more)).unwrap();
    has(
        &generated,
        "coho.rs",
        "pub thing: runtime::SingletonReader<Thing>,",
    );
    has(
        &generated,
        "coho.rs",
        "thing: content.singleton(\"the-thing\"),",
    );

    let generated = generate(&model_of("thing", &[], json!({"singleton": true}))).unwrap();
    has(&generated, "coho.rs", "thing: content.of_type(\"thing\"),");
    assert!(generated.warnings[0].contains("singleton with no entrySlug"));
}

#[test]
fn sortable_fields_name_the_orders_a_list_takes() {
    let sortable = json!({"sortable": true});
    let generated = of(&[
        field("rank", "integer", sortable.clone()),
        field("publishedAt", "datetime", sortable),
    ]);
    // By their ids in Coho, which is what an order names.
    has(
        &generated,
        "coho.rs",
        "Order a list by `rank` or `publishedAt`,",
    );
}

/* WARNINGS AND REFUSALS */
/* WARNINGS AND REFUSALS */
/* WARNINGS AND REFUSALS */

#[test]
fn a_branch_warns_that_its_types_can_change() {
    let mut model = model_of("thing", &[], json!({}));
    merge(
        &mut model["source"],
        json!({"ref": "dev", "immutable": false}),
    );
    let generated = generate(&model).unwrap();
    assert!(generated.warnings[0].contains("Generated from 'dev', a branch"));
    has(
        &generated,
        "coho.rs",
        "ref dev, a branch, whose types can change",
    );
}

#[test]
fn a_name_cannot_end_its_comment() {
    let named = json!({"name": "Title\nfn evil() {} \r\n"});
    let generated = of(&[field("title", "text", named)]);
    has(&generated, "thing.rs", "    /// Title fn evil() {}.\n");
}

#[test]
fn a_model_this_cannot_read_is_refused() {
    for (body, why) in [
        (
            r#"{"irVersion": "2.0"}"#,
            "is version 2.0; this generator reads 1.x",
        ),
        (r#"{"irVersion": "one"}"#, "no valid irVersion"),
        (r#"{"irVersion": "1.8"}"#, "has no source"),
        (
            r#"{"irVersion": "1.8", "source": {}}"#,
            "types are not an object",
        ),
        ("[]", "is not a JSON object"),
        ("<html>", "is not JSON"),
    ] {
        let refused = parse_model(body, "the body").unwrap_err().to_string();
        assert!(refused.contains(why), "{body}: {refused}");
    }
}
