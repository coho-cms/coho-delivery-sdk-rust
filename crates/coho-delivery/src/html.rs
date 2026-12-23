//! An asset as HTML: the `img` that shows an image, and the `a` that links a file. Built from
//! the asset alone, with no request and no credential, for a template of any kind.
//!
//! ```
//! use coho_delivery::{Asset, Fit, html::Img};
//!
//! let image = Asset {
//!     alt: Some("A roundabout".into()),
//!     url: Some("https://assets.example/a/roundabout.png".into()),
//!     image_url: Some("https://assets.example/i/roundabout.png".into()),
//!     ..Asset::default()
//! };
//! let tag = Img::new().size(160, 120).fit(Fit::Fill).class("thumb").html(&image);
//! assert!(tag.starts_with(r#"<img class="thumb" alt="A roundabout" src="#));
//! ```

use crate::{Asset, Fit, Format, Resize};

/// How to show an image.
///
/// Given a width, the image is offered at that size and twice it, for high-density screens.
/// Given `sizes`, it is offered at a range of widths for the browser to choose from. The alt
/// text is the asset's unless one is set.
#[derive(Debug, Clone, Default)]
pub struct Img {
    resize: Resize,
    sizes: Option<String>,
    widths: Option<Vec<u32>>,
    alt: Option<String>,
    attributes: Attributes,
}

/// Attributes in order, by name.
type Attributes = Vec<(String, String)>;

impl Img {
    /// The image at its own size, in the best format the browser accepts.
    pub fn new() -> Self {
        Self {
            resize: Resize::new().format(Format::Auto),
            ..Self::default()
        }
    }

    /// The width it is shown at, in pixels, keeping its shape.
    pub fn width(mut self, width: u32) -> Self {
        self.resize = self.resize.width(width);
        self
    }

    /// The width and height it is shown at, in pixels.
    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.resize = self.resize.width(width).height(height);
        self
    }

    /// How it fits them: [`Fit::Fill`] crops around the focal point.
    pub fn fit(mut self, fit: Fit) -> Self {
        self.resize = self.resize.fit(fit);
        self
    }

    /// The format it is sent in.
    pub fn format(mut self, format: Format) -> Self {
        self.resize = self.resize.format(format);
        self
    }

    /// 1 to 100, which the edge rounds to a multiple of 5.
    pub fn quality(mut self, quality: u8) -> Self {
        self.resize = self.resize.quality(quality);
        self
    }

    /// The `sizes` attribute, `100vw` or `(min-width: 60rem) 30rem, 100vw`, for an image whose
    /// width the layout sets.
    pub fn sizes(mut self, sizes: impl Into<String>) -> Self {
        self.sizes = Some(sizes.into());
        self
    }

    /// The widths to offer with `sizes`.
    pub fn widths(mut self, widths: &[u32]) -> Self {
        self.widths = Some(widths.to_vec());
        self
    }

    /// Text in place of the asset's own alt text. Pass `""` for a decorative image.
    pub fn alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = Some(alt.into());
        self
    }

    /// The `class` attribute.
    pub fn class(self, class: impl Into<String>) -> Self {
        self.attribute("class", class)
    }

    /// Any other attribute.
    pub fn attribute(mut self, name: &str, value: impl Into<String>) -> Self {
        self.attributes.push((name.to_owned(), value.into()));
        self
    }

    /// The tag for `asset`, its attributes escaped. Empty for an asset with no URL.
    pub fn html(&self, asset: &Asset) -> String {
        self.attributes_of(asset)
            .map(|attributes| tag("img", &attributes))
            .unwrap_or_default()
    }

    /// The tag's attributes, unescaped, for a template that writes its own.
    pub fn attributes_of(&self, asset: &Asset) -> Option<Attributes> {
        let natural = asset
            .file
            .as_ref()
            .and_then(|file| Some((file.width?, file.height?)));
        let width = self.resize.width.or(natural.map(|(width, _)| width));
        // Shown at the original's aspect ratio unless a crop sets the shape.
        let height = self.resize.height.or_else(|| {
            let (across, down) = natural
                .filter(|(across, _)| *across > 0)
                .filter(|_| matches!(self.resize.fit, Fit::Scale | Fit::Pad))?;
            let height = f64::from(width?) * f64::from(down) / f64::from(across);
            Some(height.round() as u32)
        });
        let resize = Resize {
            width,
            ..self.resize
        };
        let srcset = match (&self.sizes, width) {
            _ if !asset.is_image() => None,
            (Some(_), _) => match &self.widths {
                Some(widths) => asset.srcset_of(resize, widths),
                None => asset.srcset(resize),
            },
            (None, Some(width)) => asset.srcset_2x(resize, width),
            (None, None) => None,
        };

        let mut attributes = self.attributes.clone();
        let mut set = |name: &str, value: Option<String>| {
            attributes.extend(value.map(|value| (name.to_owned(), value)));
        };
        let alt = self.alt.as_ref().or(asset.alt.as_ref());
        set("alt", Some(alt.cloned().unwrap_or_default()));
        set("src", Some(asset.image(resize)?));
        set("srcset", srcset);
        set("sizes", self.sizes.clone());
        set("width", width.map(|width| width.to_string()));
        set("height", height.map(|height| height.to_string()));
        Some(attributes)
    }
}

/// How to link a file. It downloads under its own name unless told to open.
#[derive(Debug, Clone, Default)]
pub struct FileLink {
    opens: bool,
    text: Option<String>,
    attributes: Attributes,
}

impl FileLink {
    /// A link that downloads the file.
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens the file in the browser rather than downloading it.
    pub fn opens(mut self) -> Self {
        self.opens = true;
        self
    }

    /// Text in place of the asset's title.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// The `class` attribute.
    pub fn class(self, class: impl Into<String>) -> Self {
        self.attribute("class", class)
    }

    /// Any other attribute.
    pub fn attribute(mut self, name: &str, value: impl Into<String>) -> Self {
        self.attributes.push((name.to_owned(), value.into()));
        self
    }

    /// The link to `asset`, escaped. Empty for an asset with no URL.
    pub fn html(&self, asset: &Asset) -> String {
        let Some(attributes) = self.attributes_of(asset) else {
            return String::new();
        };
        let text = self.text.as_deref().unwrap_or_else(|| link_text(asset));
        format!("{}{}</a>", tag("a", &attributes), escape(text))
    }

    /// The link's attributes, unescaped, for a template that writes its own.
    pub fn attributes_of(&self, asset: &Asset) -> Option<Attributes> {
        let file = asset.file.as_ref();
        let href = if self.opens {
            asset.url.clone()?
        } else {
            asset.download()?
        };
        let mut attributes = self.attributes.clone();
        attributes.push(("href".to_owned(), href));
        if !self.opens {
            // Honoured only on the site's own origin; the edge's dl=1 covers the rest.
            let name = file.and_then(|file| file.filename.clone());
            attributes.push(("download".to_owned(), name.unwrap_or_default()));
        }
        if let Some(kind) = file.and_then(|file| file.media_type.clone()) {
            attributes.push(("type".to_owned(), kind));
        }
        Some(attributes)
    }
}

/// A link's text when the page gives none: the asset's title, or else its filename.
pub fn link_text(asset: &Asset) -> &str {
    let filename = asset
        .file
        .as_ref()
        .and_then(|file| file.filename.as_deref());
    asset.title.as_deref().or(filename).unwrap_or("Download")
}

/// `text` with the characters HTML reads as markup escaped, for an attribute or for text.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for each in text.chars() {
        match each {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            each => escaped.push(each),
        }
    }
    escaped
}

fn tag(name: &str, attributes: &[(String, String)]) -> String {
    let mut html = format!("<{name}");
    for (attribute, value) in attributes {
        html.push_str(&format!(" {attribute}=\"{}\"", escape(value)));
    }
    html.push('>');
    html
}
