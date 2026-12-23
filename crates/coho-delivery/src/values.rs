use std::{collections::BTreeMap, error::Error, fmt, sync::Arc};

use chrono::{DateTime, Utc};
use serde_json::{Map, Value};

use crate::{
    Asset, Content, EntryInfo, FromContent, ImageAsset, ItemInfo, Link, Links, Unresolved,
    UntypedItem,
};

/// A value its type refuses, such as text where a number belongs. Reading reports it, as an
/// [`Issue`](crate::Issue), and leaves the entry or item out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidValue {
    /// The field's id.
    pub field: String,
    /// What is wrong with it.
    pub what: String,
}

impl InvalidValue {
    pub(crate) fn new(field: &str, what: impl Into<String>) -> Self {
        Self {
            field: field.to_owned(),
            what: what.into(),
        }
    }
}

impl fmt::Display for InvalidValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.what)
    }
}

impl Error for InvalidValue {}

/// A link followed: its target, or why it is not here.
pub(crate) type Followed = Result<Arc<dyn Content>, Unresolved>;

/// One field's value, once its links are followed and its items built.
pub(crate) enum Held<'a> {
    Json(&'a Value),
    Link(Followed),
    Links(Vec<Followed>),
    Items(Vec<Arc<dyn Content>>),
}

/// An entry's or an item's values, as generated code reads them: one call per field, named
/// for the field's kind.
///
/// Each reader checks what it finds, and refuses a value of the wrong kind. A field that is
/// absent is never an error: a reader ending `_or_none` answers `None`, and any other answers
/// its kind's empty value, `""`, `0`, `false`, year 1, or an empty list.
pub struct Values<'a> {
    pub(crate) id: &'a str,
    pub(crate) type_slug: &'a str,
    pub(crate) slug: &'a str,
    pub(crate) locale: Option<&'a str>,
    pub(crate) fields: BTreeMap<&'a str, Held<'a>>,
}

type Read<T> = Result<T, InvalidValue>;

impl Values<'_> {
    /* SYSTEM VALUES */
    /* SYSTEM VALUES */
    /* SYSTEM VALUES */

    pub(crate) fn entry_info(&self) -> Read<EntryInfo> {
        Ok(EntryInfo {
            id: self.id.to_owned(),
            type_slug: self.type_slug.to_owned(),
            slug: self.slug.to_owned(),
            locale: self.locale.map(str::to_owned),
            body_assets: self.assets(crate::prose::BODY_ASSETS_FIELD)?,
        })
    }

    pub(crate) fn item_info(&self) -> ItemInfo {
        ItemInfo {
            id: self.id.to_owned(),
            type_slug: self.type_slug.to_owned(),
        }
    }

    /// Every value that is not a system value, as delivery sent it, by field id.
    pub(crate) fn fields(&self) -> Map<String, Value> {
        let mut fields = Map::new();
        for (name, held) in &self.fields {
            if let Held::Json(value) = held {
                if !name.starts_with('_') {
                    fields.insert((*name).to_owned(), (*value).clone());
                }
            }
        }
        fields
    }

    /* ONE VALUE */
    /* ONE VALUE */
    /* ONE VALUE */

    /// The value as it is, unchecked. `null` when absent.
    pub fn any(&self, name: &str) -> Value {
        match self.fields.get(name) {
            Some(Held::Json(value)) => (*value).clone(),
            _ => Value::Null,
        }
    }

    /// Text, or a choice's value.
    pub fn text<T: From<String> + Default>(&self, name: &str) -> Read<T> {
        Ok(self.text_or_none(name)?.unwrap_or_default())
    }

    /// Text, or a choice's value, if there is any.
    pub fn text_or_none<T: From<String>>(&self, name: &str) -> Read<Option<T>> {
        self.one(name, as_text)
    }

    /// A whole number.
    pub fn integer(&self, name: &str) -> Read<i64> {
        Ok(self.integer_or_none(name)?.unwrap_or_default())
    }

    /// A whole number, if there is one.
    pub fn integer_or_none(&self, name: &str) -> Read<Option<i64>> {
        self.one(name, as_integer)
    }

    /// A number.
    pub fn number(&self, name: &str) -> Read<f64> {
        Ok(self.number_or_none(name)?.unwrap_or_default())
    }

    /// A number, if there is one.
    pub fn number_or_none(&self, name: &str) -> Read<Option<f64>> {
        self.one(name, as_number)
    }

    /// True or false.
    pub fn boolean(&self, name: &str) -> Read<bool> {
        Ok(self.boolean_or_none(name)?.unwrap_or_default())
    }

    /// True or false, if it says.
    pub fn boolean_or_none(&self, name: &str) -> Read<Option<bool>> {
        self.one(name, |name, value| {
            value
                .as_bool()
                .ok_or_else(|| InvalidValue::new(name, "is not true or false"))
        })
    }

    /// A date and time.
    pub fn datetime(&self, name: &str) -> Read<DateTime<Utc>> {
        Ok(self.datetime_or_none(name)?.unwrap_or_else(year_one))
    }

    /// A date and time, if there is one.
    pub fn datetime_or_none(&self, name: &str) -> Read<Option<DateTime<Utc>>> {
        self.one(name, as_datetime)
    }

    /// An asset, which is `None` wherever the one it linked is gone, required or not.
    pub fn asset(&self, name: &str) -> Read<Option<Asset>> {
        self.one(name, as_asset)
    }

    /// An asset of a field that accepts only raster images.
    pub fn image(&self, name: &str) -> Read<Option<ImageAsset>> {
        self.one(name, as_image)
    }

    /* LISTS */
    /* LISTS */
    /* LISTS */

    /// A list of text, or of a multichoice's values.
    pub fn texts<T: From<String>>(&self, name: &str) -> Read<Vec<T>> {
        Ok(self.texts_or_none(name)?.unwrap_or_default())
    }

    /// A list of text, or `None` where the locale has no translation.
    pub fn texts_or_none<T: From<String>>(&self, name: &str) -> Read<Option<Vec<T>>> {
        self.each(name, as_text)
    }

    /// A list of whole numbers.
    pub fn integers(&self, name: &str) -> Read<Vec<i64>> {
        Ok(self.integers_or_none(name)?.unwrap_or_default())
    }

    /// A list of whole numbers, or `None` where the locale has no translation.
    pub fn integers_or_none(&self, name: &str) -> Read<Option<Vec<i64>>> {
        self.each(name, as_integer)
    }

    /// A list of numbers.
    pub fn numbers(&self, name: &str) -> Read<Vec<f64>> {
        Ok(self.numbers_or_none(name)?.unwrap_or_default())
    }

    /// A list of numbers, or `None` where the locale has no translation.
    pub fn numbers_or_none(&self, name: &str) -> Read<Option<Vec<f64>>> {
        self.each(name, as_number)
    }

    /// A list of dates and times.
    pub fn datetimes(&self, name: &str) -> Read<Vec<DateTime<Utc>>> {
        Ok(self.datetimes_or_none(name)?.unwrap_or_default())
    }

    /// A list of dates and times, or `None` where the locale has no translation.
    pub fn datetimes_or_none(&self, name: &str) -> Read<Option<Vec<DateTime<Utc>>>> {
        self.each(name, as_datetime)
    }

    /// A list whose values are kept as they are: one of a kind the generator did not know.
    pub fn values(&self, name: &str) -> Read<Vec<Value>> {
        Ok(self.values_or_none(name)?.unwrap_or_default())
    }

    /// The same, or `None` where the locale has no translation.
    pub fn values_or_none(&self, name: &str) -> Read<Option<Vec<Value>>> {
        self.each(name, |_, value| Ok(value.clone()))
    }

    /// A list of assets, without the ones that are gone.
    pub fn assets(&self, name: &str) -> Read<Vec<Asset>> {
        Ok(self.each(name, as_asset)?.unwrap_or_default())
    }

    /// The assets of a field that accepts only raster images.
    pub fn images(&self, name: &str) -> Read<Vec<ImageAsset>> {
        Ok(self.each(name, as_image)?.unwrap_or_default())
    }

    /* LINKS AND ITEMS */
    /* LINKS AND ITEMS */
    /* LINKS AND ITEMS */

    /// A reference: its target, or why it is not here.
    pub fn link<E: FromContent>(&self, name: &str) -> Read<Link<E>> {
        match self.fields.get(name) {
            None | Some(Held::Json(Value::Null)) => Ok(Link::Empty),
            Some(Held::Link(followed)) => as_link(name, followed),
            Some(_) => Err(InvalidValue::new(
                name,
                "is not a reference that was followed",
            )),
        }
    }

    /// A list of references.
    pub fn links<E: FromContent>(&self, name: &str) -> Read<Links<E>> {
        match self.fields.get(name) {
            None | Some(Held::Json(Value::Null)) => Ok(Links::default()),
            Some(Held::Links(followed)) => {
                let links: Read<Vec<Link<E>>> =
                    followed.iter().map(|each| as_link(name, each)).collect();
                Ok(links?.into())
            }
            Some(_) => Err(InvalidValue::new(
                name,
                "is not a list of references that were followed",
            )),
        }
    }

    /// A repeater's items. Hydration built the ones whose component the code has a type for,
    /// and left out the ones it has none for; where the repeater's components are not on the
    /// ref at all, each is an [`UntypedItem`].
    pub fn items<E: FromContent>(&self, name: &str) -> Read<Vec<E>> {
        let refused = || InvalidValue::new(name, "holds something that is not one of its items");
        let built: Vec<Arc<dyn Content>> = match self.fields.get(name) {
            None | Some(Held::Json(Value::Null)) => return Ok(Vec::new()),
            Some(Held::Items(items)) => items.clone(),
            Some(Held::Json(Value::Array(items))) => items
                .iter()
                .map(|item| {
                    let item = item.as_object().ok_or_else(refused)?;
                    let made: Arc<dyn Content> = Arc::new(UntypedItem::read(&raw_item(item))?);
                    Ok(made)
                })
                .collect::<Read<_>>()?,
            Some(_) => return Err(InvalidValue::new(name, "is not a list")),
        };
        built
            .into_iter()
            .map(|item| E::from_content(item).ok_or_else(refused))
            .collect()
    }

    fn one<T>(&self, name: &str, read: impl Fn(&str, &Value) -> Read<T>) -> Read<Option<T>> {
        match self.fields.get(name) {
            None | Some(Held::Json(Value::Null)) => Ok(None),
            Some(Held::Json(value)) => read(name, value).map(Some),
            Some(_) => Err(InvalidValue::new(name, "is not a single value")),
        }
    }

    fn each<T>(&self, name: &str, read: impl Fn(&str, &Value) -> Read<T>) -> Read<Option<Vec<T>>> {
        match self.fields.get(name) {
            None | Some(Held::Json(Value::Null)) => Ok(None),
            Some(Held::Json(Value::Array(values))) => values
                .iter()
                .map(|value| read(name, value))
                .collect::<Read<_>>()
                .map(Some),
            Some(_) => Err(InvalidValue::new(name, "is not a list")),
        }
    }
}

/// An item's values as delivery sent them, before any link in it is followed.
pub(crate) fn raw_item(item: &Map<String, Value>) -> Values<'_> {
    let system = |name: &str| item.get(name).and_then(Value::as_str).unwrap_or_default();
    Values {
        id: system("_id"),
        type_slug: system("_type"),
        slug: "",
        locale: None,
        fields: item
            .iter()
            .map(|(name, value)| (name.as_str(), Held::Json(value)))
            .collect(),
    }
}

fn year_one() -> DateTime<Utc> {
    DateTime::from_timestamp(-62_135_596_800, 0).unwrap_or_default()
}

fn as_text<T: From<String>>(name: &str, value: &Value) -> Read<T> {
    match value {
        Value::String(text) => Ok(text.clone().into()),
        _ => Err(InvalidValue::new(name, "is not text")),
    }
}

fn as_integer(name: &str, value: &Value) -> Read<i64> {
    let whole = value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|number| number.fract() == 0.0 && number.abs() < i64::MAX as f64)
            .map(|number| number as i64)
    });
    whole.ok_or_else(|| InvalidValue::new(name, "is not a whole number"))
}

fn as_number(name: &str, value: &Value) -> Read<f64> {
    value
        .as_f64()
        .ok_or_else(|| InvalidValue::new(name, "is not a number"))
}

fn as_datetime(name: &str, value: &Value) -> Read<DateTime<Utc>> {
    value
        .as_str()
        .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
        .map(|at| at.with_timezone(&Utc))
        .ok_or_else(|| InvalidValue::new(name, "is not a date and time"))
}

fn as_asset(name: &str, value: &Value) -> Read<Asset> {
    if value.is_object() {
        if let Ok(asset) = serde_json::from_value(value.clone()) {
            return Ok(asset);
        }
    }
    Err(InvalidValue::new(name, "is not an asset"))
}

fn as_image(name: &str, value: &Value) -> Read<ImageAsset> {
    ImageAsset::new(as_asset(name, value)?).ok_or_else(|| {
        InvalidValue::new(
            name,
            "is an image with no dimensions, or none the edge resizes",
        )
    })
}

fn as_link<E: FromContent>(name: &str, followed: &Followed) -> Read<Link<E>> {
    match followed {
        Ok(target) => E::from_content(target.clone())
            .map(Link::Found)
            .ok_or_else(|| InvalidValue::new(name, "links a type it does not link to")),
        Err(why) => Ok(Link::Unresolved(why.clone())),
    }
}
