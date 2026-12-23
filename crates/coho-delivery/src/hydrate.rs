use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use serde_json::{Map, Value};

use crate::{
    AnyEntry, Content, FromContent, Graph, InvalidValue, RawEntry, Unresolved, UntypedEntry,
    Values,
    values::{Followed, Held, raw_item},
};

/* SHAPES */
/* SHAPES */
/* SHAPES */

/// What hydration needs to know about each content and component type, by slug. Generated
/// code writes it from the type model.
pub type Shape = HashMap<&'static str, TypeShape>;

/// What hydration needs to know about one content or component type.
#[derive(Debug, Clone, Copy)]
pub struct TypeShape {
    /// Reads an entry or an item of the type.
    pub read: fn(&Values<'_>) -> Result<Arc<dyn Content>, InvalidValue>,
    /// The reference fields, by field id.
    pub links: &'static [(&'static str, LinkShape)],
    /// The fields delivery always includes. An entry without one, as older entries may be
    /// after a field becomes required, is reported, and reads as its kind's empty value.
    pub always: &'static [&'static str],
    /// The repeater fields, by field id, each with the component types its code knows. An
    /// item of any other component is left out, and reported.
    pub items: &'static [(&'static str, &'static [&'static str])],
}

/// A reference field: one link or a list, and the types its targets may be.
#[derive(Debug, Clone, Copy)]
pub struct LinkShape {
    /// Whether it is a list.
    pub many: bool,
    /// The concrete types a target may be, a base type's descendants included. A target of any
    /// other type is unresolved, for its `type`. Empty accepts any.
    pub targets: &'static [&'static str],
}

impl TypeShape {
    /// The shape of a type read as `T`, with no links or repeaters.
    pub const fn of<T: Content>() -> Self {
        Self {
            read: read_as::<T>,
            links: &[],
            always: &[],
            items: &[],
        }
    }
}

fn read_as<T: Content>(values: &Values<'_>) -> Result<Arc<dyn Content>, InvalidValue> {
    Ok(Arc::new(T::read(values)?))
}

fn named<T: Copy>(pairs: &[(&'static str, T)], name: &str) -> Option<T> {
    pairs
        .iter()
        .find(|(each, _)| *each == name)
        .map(|(_, value)| *value)
}

/* ISSUES */
/* ISSUES */
/* ISSUES */

/// Something about an entry that its type says cannot happen. Reported, never an error, so
/// one odd entry does not take a page down.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Issue {
    /// What happened.
    pub kind: IssueKind,
    /// The entry's id.
    pub id: String,
    /// The entry's slug.
    pub slug: String,
    /// The slug of the entry's type.
    pub type_slug: String,
    /// The field's id, or for one inside a repeater item, its path from the entry:
    /// `sections/0/points/1/children`.
    pub field: String,
    /// The same, for a person to read.
    pub message: String,
}

/// A kind of [`Issue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IssueKind {
    /// A field the type always has is absent, as old entries are after a field becomes
    /// required. It reads as its kind's empty value.
    MissingField,
    /// One link where the type says many, or the other way round.
    UnexpectedValue,
    /// A link delivery neither resolved nor reported.
    UnlistedLink,
    /// A repeater item of a component the code has no type for, left out.
    UnknownItem,
    /// A value its type refuses, such as text where a number belongs. The entry or item is
    /// left out, and a link to the entry is unresolved, as `invalid`.
    InvalidValue,
}

/* HYDRATION */
/* HYDRATION */
/* HYDRATION */

/// The graph's roots, in order, as the types `shape` names, with each reference replaced by
/// its target or by why it is not here.
///
/// Each root gets its own pass, so its tree holds everything reachable from it. Within a pass
/// an entry is built once and shared, and a link back to an entry still being built is
/// unresolved, as a `cycle`, so the result has none. Entries are built from the leaves up.
pub fn hydrate(graph: &Graph, shape: &Shape, on_issue: &dyn Fn(&Issue)) -> Vec<AnyEntry> {
    let hydration = Hydration {
        graph,
        shape,
        on_issue,
        reported: RefCell::default(),
    };
    graph
        .roots
        .iter()
        .filter_map(|id| graph.entries.get(id))
        .filter_map(|root| hydration.build(root, &mut Pass::default()).ok())
        .filter_map(AnyEntry::from_content)
        .collect()
}

/// One root's tree under way.
#[derive(Default)]
struct Pass<'a> {
    /// What this pass has built, by id.
    built: HashMap<&'a str, Followed>,
    /// The entries being built, from the root down to this one.
    building: HashSet<&'a str>,
}

struct Hydration<'a> {
    graph: &'a Graph,
    shape: &'a Shape,
    on_issue: &'a dyn Fn(&Issue),
    /// What this hydration has reported, so each issue is reported once.
    reported: RefCell<HashSet<(IssueKind, String, String)>>,
}

impl<'a> Hydration<'a> {
    fn report(&self, kind: IssueKind, entry: &RawEntry, field: &str, what: &str) {
        let key = (kind, entry.id.clone(), field.to_owned());
        if self.reported.borrow_mut().insert(key) {
            (self.on_issue)(&Issue {
                kind,
                id: entry.id.clone(),
                slug: entry.slug.clone(),
                type_slug: entry.type_slug.clone(),
                field: field.to_owned(),
                message: format!("{} '{}' {what}", entry.type_slug, entry.slug),
            });
        }
    }

    /// One entry of a root's tree.
    fn build(&self, entry: &'a RawEntry, pass: &mut Pass<'a>) -> Followed {
        pass.building.insert(&entry.id);
        let shape = self.shape.get(entry.type_slug.as_str());
        let values = Values {
            id: &entry.id,
            type_slug: &entry.type_slug,
            slug: &entry.slug,
            locale: entry.locale.as_deref(),
            fields: self.fields(entry, &entry.fields, shape, "", pass),
        };
        let read = shape.map_or(read_as::<UntypedEntry> as _, |shape| shape.read);
        let result = read(&values).map_err(|error| {
            self.report(
                IssueKind::InvalidValue,
                entry,
                &error.field,
                &format!("does not match its type, and is left out: {error}"),
            );
            Unresolved::new(&entry.id, "invalid")
        });

        pass.building.remove(entry.id.as_str());
        pass.built.insert(&entry.id, result.clone());
        result
    }

    /// An entry's or an item's fields, with links followed and items built. `at` is an item's
    /// path from the entry, `sections/0/`, so an issue inside one says where.
    fn fields(
        &self,
        entry: &'a RawEntry,
        values: &'a Map<String, Value>,
        shape: Option<&TypeShape>,
        at: &str,
        pass: &mut Pass<'a>,
    ) -> BTreeMap<&'a str, Held<'a>> {
        let mut out = BTreeMap::new();
        for (name, value) in values {
            let link = shape.and_then(|shape| named(shape.links, name));
            let components = shape.and_then(|shape| named(shape.items, name));
            let field = format!("{at}{name}");
            let held = match (value, link, components) {
                (Value::Array(items), _, Some(components)) => Held::Items(
                    items
                        .iter()
                        .enumerate()
                        .filter_map(|(index, item)| {
                            self.item(entry, &field, index, item, components, pass)
                        })
                        .collect(),
                ),
                (Value::Null, _, _) | (_, None, _) => Held::Json(value),
                (Value::Array(ids), Some(link), _) if link.many => {
                    // Something that is not an id is left as delivery sent it, and refused
                    // when the field is read.
                    let ids: Option<Vec<&str>> = ids.iter().map(Value::as_str).collect();
                    ids.map_or(Held::Json(value), |ids| {
                        Held::Links(
                            ids.into_iter()
                                .map(|id| self.follow(entry, &field, id, link, pass))
                                .collect(),
                        )
                    })
                }
                (Value::String(id), Some(link), _) if !link.many => {
                    Held::Link(self.follow(entry, &field, id, link, pass))
                }
                (_, Some(link), _) => {
                    let (have, want) = if link.many {
                        ("one link", "several")
                    } else {
                        ("several links", "one")
                    };
                    self.report(
                        IssueKind::UnexpectedValue,
                        entry,
                        &field,
                        &format!("has {have} in '{field}', where its type has {want}"),
                    );
                    Held::Json(value)
                }
            };
            out.insert(name.as_str(), held);
        }

        for name in shape.map_or(&[][..], |shape| shape.always) {
            if !values.contains_key(*name) {
                let field = format!("{at}{name}");
                self.report(
                    IssueKind::MissingField,
                    entry,
                    &field,
                    &format!("has no '{field}', which its type requires"),
                );
            }
        }
        out
    }

    fn follow(
        &self,
        entry: &RawEntry,
        field: &str,
        id: &'a str,
        link: LinkShape,
        pass: &mut Pass<'a>,
    ) -> Followed {
        let target = self.graph.entries.get(id);
        if let Some(target) = target {
            if !link.targets.is_empty() && !link.targets.contains(&target.type_slug.as_str()) {
                return Err(Unresolved::new(id, "type"));
            }
        }
        if let Some(done) = pass.built.get(id) {
            return done.clone();
        }
        if pass.building.contains(id) {
            return Err(Unresolved::new(id, "cycle"));
        }
        if let Some(target) = target {
            return self.build(target, pass);
        }
        let reason = self.graph.unresolved.get(id).map_or_else(
            || {
                self.report(
                    IssueKind::UnlistedLink,
                    entry,
                    field,
                    &format!(
                        "links '{field}' to {id}, which delivery neither returned nor reported"
                    ),
                );
                "absent"
            },
            String::as_str,
        );
        Err(Unresolved::new(id, reason))
    }

    /// One item of the repeater at `field`, or `None` when it is left out. Its own links and
    /// repeaters are followed and built the same way, so the recursion goes as deep as the
    /// data does and no deeper: delivery nests items 5 deep at most.
    fn item(
        &self,
        entry: &'a RawEntry,
        field: &str,
        index: usize,
        item: &'a Value,
        components: &[&str],
        pass: &mut Pass<'a>,
    ) -> Option<Arc<dyn Content>> {
        let object = item.as_object();
        let component = object
            .and_then(|item| item.get("_type"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let known = object
            .filter(|_| components.contains(&component))
            .zip(self.shape.get(component));
        let Some((object, shape)) = known else {
            self.report(
                IssueKind::UnknownItem,
                entry,
                field,
                &format!(
                    "has an item of '{component}' in '{field}', which this code has no type \
                     for; it is left out"
                ),
            );
            return None;
        };

        let at = format!("{field}/{index}");
        let mut values = raw_item(object);
        values.fields = self.fields(entry, object, Some(shape), &format!("{at}/"), pass);
        match (shape.read)(&values) {
            Ok(item) => Some(item),
            Err(error) => {
                self.report(
                    IssueKind::InvalidValue,
                    entry,
                    &format!("{at}/{}", error.field),
                    &format!(
                        "has an item in '{field}' that does not match '{component}', and is \
                         left out: {error}"
                    ),
                );
                None
            }
        }
    }
}
