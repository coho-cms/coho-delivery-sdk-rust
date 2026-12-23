//! The type model: a language-neutral description of one ref's content types, produced by the
//! Coho server. See `type-model.schema.json` in coho-sdk-spec.
//!
//! It is read as the JSON it is, with accessors for what the generator needs. Readers ignore
//! keys they do not know, which is what lets a minor version add them.

use serde_json::Value;

use crate::CodegenError;

/// The type model's major version this generator reads.
const SUPPORTED_MAJOR: &str = "1";

/// Checks that `body` is a type model this generator can read, and returns it. An unknown
/// major version is refused: the shape may mean something this generator cannot know.
/// `source` says where it came from, for the refusal.
pub fn parse(body: &str, source: &str) -> Result<Value, CodegenError> {
    let model: Value = serde_json::from_str(body)
        .map_err(|_| CodegenError::new(format!("{source} is not JSON")))?;
    if !model.is_object() {
        return Err(CodegenError::new("The type model is not a JSON object"));
    }
    let version = model["irVersion"].as_str().unwrap_or_default();
    let number = |part: &str| !part.is_empty() && part.bytes().all(|each| each.is_ascii_digit());
    match version.split_once('.') {
        Some((major, minor)) if number(major) && number(minor) => {
            if major != SUPPORTED_MAJOR {
                return Err(CodegenError::new(format!(
                    "The type model is version {version}; this generator reads \
                     {SUPPORTED_MAJOR}.x. Upgrade coho-codegen."
                )));
            }
        }
        _ => {
            return Err(CodegenError::new(format!(
                "The type model has no valid irVersion: {}",
                model["irVersion"]
            )));
        }
    }
    if !model["source"].is_object() {
        return Err(CodegenError::new("The type model has no source"));
    }
    for (key, what) in [
        ("types", "Type"),
        ("components", "Component type"),
        ("traits", "Trait"),
    ] {
        let group = &model[key];
        if group.is_null() && key != "types" {
            continue;
        }
        let Some(group) = group.as_object() else {
            return Err(CodegenError::new(format!(
                "The type model's {key} are not an object"
            )));
        };
        for (slug, each) in group {
            if !each["fields"].is_array() {
                return Err(CodegenError::new(format!(
                    "{what} '{slug}' in the type model has no fields"
                )));
            }
        }
    }
    Ok(model)
}

/// A content type, a component type, or a trait.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Type<'a> {
    json: &'a Value,
    pub(crate) group: Group,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Content,
    Component,
    Trait,
}

impl<'a> Type<'a> {
    /// The model's types in one group, in the order of their slugs, so the output does not
    /// depend on the order the server listed them in.
    pub(crate) fn all(model: &'a Value, group: Group) -> Vec<Self> {
        let key = match group {
            Group::Content => "types",
            Group::Component => "components",
            Group::Trait => "traits",
        };
        let mut types: Vec<Self> = model[key]
            .as_object()
            .into_iter()
            .flat_map(|group| group.values())
            .map(|json| Self { json, group })
            .collect();
        types.sort_by_key(Self::slug);
        types
    }

    pub(crate) fn slug(&self) -> &'a str {
        text(self.json, "slug")
    }

    pub(crate) fn name(&self) -> &'a str {
        text(self.json, "name")
    }

    pub(crate) fn extends(&self) -> Option<&'a str> {
        self.json["extends"].as_str()
    }

    pub(crate) fn is_abstract(&self) -> bool {
        flag(self.json, "abstract")
    }

    pub(crate) fn is_singleton(&self) -> bool {
        flag(self.json, "singleton")
    }

    /// The slug a singleton's one entry answers to, or `None` for any other type.
    pub(crate) fn entry_slug(&self) -> Option<&'a str> {
        // Only a content type is a singleton: a component's items are stored in their entries.
        Some(text(self.json, "entrySlug"))
            .filter(|slug| self.group == Group::Content && self.is_singleton() && !slug.is_empty())
    }

    pub(crate) fn traits(&self) -> Vec<&'a str> {
        strings(self.json, "traits")
    }

    pub(crate) fn fields(&self) -> Vec<Field<'a>> {
        let fields = self.json["fields"].as_array();
        fields.into_iter().flatten().map(Field).collect()
    }
}

/// One field of a type.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Field<'a>(&'a Value);

impl<'a> Field<'a> {
    pub(crate) fn id(&self) -> &'a str {
        text(self.0, "id")
    }

    pub(crate) fn name(&self) -> &'a str {
        text(self.0, "name")
    }

    pub(crate) fn kind(&self) -> &'a str {
        text(self.0, "kind")
    }

    /// The kind of a `list`'s values.
    pub(crate) fn item(&self) -> &'a str {
        text(self.0, "item")
    }

    pub(crate) fn text_format(&self) -> &'a str {
        text(self.0, "textFormat")
    }

    /// The trait it came from.
    pub(crate) fn trait_slug(&self) -> Option<&'a str> {
        self.0["trait"].as_str()
    }

    /// Whether delivery always includes it.
    pub(crate) fn always(&self) -> bool {
        text(self.0, "presence") == "always"
    }

    pub(crate) fn many(&self) -> bool {
        flag(self.0, "many")
    }

    pub(crate) fn localized(&self) -> bool {
        flag(self.0, "localized")
    }

    pub(crate) fn sortable(&self) -> bool {
        flag(self.0, "sortable")
    }

    /// Whether it is as its parent type has it, neither added nor tightened.
    pub(crate) fn inherited(&self) -> bool {
        flag(self.0, "inherited")
    }

    /// The types a reference or a repeater takes.
    pub(crate) fn of(&self) -> Vec<&'a str> {
        strings(self.0, "of")
    }

    /// A choice's values.
    pub(crate) fn values(&self) -> Vec<&'a str> {
        strings(self.0, "values")
    }

    /// The media types an asset field accepts.
    pub(crate) fn accept(&self) -> Vec<&'a str> {
        strings(self.0, "accept")
    }
}

fn text<'a>(json: &'a Value, key: &str) -> &'a str {
    json[key].as_str().unwrap_or_default()
}

fn flag(json: &Value, key: &str) -> bool {
    json[key].as_bool().unwrap_or_default()
}

fn strings<'a>(json: &'a Value, key: &str) -> Vec<&'a str> {
    let values = json[key].as_array();
    values
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}
