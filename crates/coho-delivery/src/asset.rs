use std::{fmt, ops::Deref};

use serde::{Deserialize, Serialize};

/// The widths the edge serves. A requested width snaps up to the next one.
pub const IMAGE_WIDTHS: [u32; 23] = [
    16, 32, 48, 64, 96, 128, 192, 256, 320, 384, 480, 640, 750, 828, 960, 1080, 1200, 1440, 1600,
    1920, 2048, 2560, 3840,
];

/// An asset, as delivery embeds it in the entry that links it, and its URLs: an image resized
/// on request, a set of widths for `srcset`, and a file to download. Built from what the asset
/// carries, with no request and no secret.
///
/// The edge serves an asset two ways: `url`, the original bytes of any file, and for raster
/// images only `image_url`, which resizes on request from query parameters. The edge
/// normalizes what it is sent, so these only spell the request; they never resize.
///
/// An asset is as public as its URL, drafts included, and deleting it does not stop its URL
/// working.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Asset {
    /// The asset's id: what the entry's field links.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The asset's slug: what prose names it by, as `asset:<slug>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// Its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Its text alternative.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    /// Where a crop centres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focal_point: Option<FocalPoint>,
    /// What the file is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<AssetFile>,
    /// The original bytes, from the asset CDN. `None` when the deployment serving it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Raster images only: the base that resizes on request. Use [`image`](Self::image) to
    /// build a URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
}

/// An asset's file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetFile {
    /// Its media type, such as `image/png`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Its size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub byte_size: Option<u64>,
    /// Raster images only, as is `height`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Raster images only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// The name it was uploaded with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
}

/// Where a crop centres, as fractions of the width and height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FocalPoint {
    /// From the left, 0 to 1.
    pub x: f64,
    /// From the top, 0 to 1.
    pub y: f64,
}

/// How an image fits the width and height asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fit {
    /// Keeps the aspect ratio: the default.
    #[default]
    Scale,
    /// Fits the image inside them and fills the rest, with a colour the deployment sets.
    Pad,
    /// Crops to exactly the width and height, around the focal point.
    Fill,
    /// The same as `Fill`.
    Crop,
    /// The same as `Fill`.
    Thumb,
}

impl Fit {
    fn as_str(self) -> &'static str {
        match self {
            Self::Scale => "scale",
            Self::Pad => "pad",
            Self::Fill => "fill",
            Self::Crop => "crop",
            Self::Thumb => "thumb",
        }
    }

    fn crops(self) -> bool {
        matches!(self, Self::Fill | Self::Crop | Self::Thumb)
    }
}

/// The format an image is sent in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// The edge picks AVIF, WebP, or JPEG from what the browser accepts.
    Auto,
    /// AVIF.
    Avif,
    /// WebP.
    Webp,
    /// JPEG.
    Jpg,
    /// PNG.
    Png,
}

impl Format {
    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Avif => "avif",
            Self::Webp => "webp",
            Self::Jpg => "jpg",
            Self::Png => "png",
        }
    }
}

/// How to resize an image: `Resize::new().width(800).format(Format::Auto)`. With nothing set,
/// an image is its original.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Resize {
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) fit: Fit,
    pub(crate) format: Option<Format>,
    pub(crate) quality: Option<u8>,
}

impl Resize {
    /// The original, until something is set.
    pub const fn new() -> Self {
        Self {
            width: None,
            height: None,
            fit: Fit::Scale,
            format: None,
            quality: None,
        }
    }

    /// The width, in pixels.
    pub const fn width(mut self, width: u32) -> Self {
        self.width = Some(width);
        self
    }

    /// The height, in pixels.
    pub const fn height(mut self, height: u32) -> Self {
        self.height = Some(height);
        self
    }

    /// How it fits the width and height.
    pub const fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }

    /// The format it is sent in.
    pub const fn format(mut self, format: Format) -> Self {
        self.format = Some(format);
        self
    }

    /// 1 to 100, which the edge rounds to a multiple of 5; its default is 75.
    pub const fn quality(mut self, quality: u8) -> Self {
        self.quality = Some(quality);
        self
    }

    /// The same at another width, keeping a crop's shape.
    fn at(mut self, width: u32) -> Self {
        if let (Some(was), Some(height)) = (self.width, self.height) {
            if was > 0 {
                let height = f64::from(width) * f64::from(height) / f64::from(was);
                self.height = Some(height.round() as u32);
            }
        }
        self.width = Some(width);
        self
    }

    /// The query the edge resizes from, in a fixed order, so equal options make equal URLs.
    fn query(&self, focal_point: Option<FocalPoint>) -> String {
        let mut parts = Vec::new();
        let mut set = |name: &str, value: Option<&dyn fmt::Display>| {
            if let Some(value) = value {
                parts.push(format!("{name}={value}"));
            }
        };
        set("w", self.width.as_ref().map(|value| value as _));
        set("h", self.height.as_ref().map(|value| value as _));
        // Scale is the edge's own default, so it is left out.
        if self.fit != Fit::Scale {
            set("fit", Some(&self.fit.as_str()));
        }
        if let Some(format) = self.format {
            set("fm", Some(&format.as_str()));
        }
        set("q", self.quality.as_ref().map(|value| value as _));
        // The edge cannot look the focal point up, so a crop is told where to centre.
        if let Some(focal_point) = focal_point.filter(|_| self.fit.crops()) {
            let rounded = |value: f64| (value * 100.0).round() / 100.0;
            set("fx", Some(&rounded(focal_point.x)));
            set("fy", Some(&rounded(focal_point.y)));
        }
        parts.join("&")
    }
}

impl Asset {
    /// Whether the edge resizes it: a raster image.
    pub fn is_image(&self) -> bool {
        self.image_url.is_some()
    }

    /// The image's URL, resized. A file that is not a raster image, such as an SVG or a PDF,
    /// has no resizing, so its original is returned whatever is asked. `None` for an asset
    /// with no URL.
    pub fn image(&self, resize: Resize) -> Option<String> {
        let query = resize.query(self.focal_point);
        match &self.image_url {
            Some(base) if !query.is_empty() => Some(format!("{base}?{query}")),
            _ => self.url.clone(),
        }
    }

    /// A `srcset` for an image shown at a width the page's layout sets: `url 640w, url 750w, …`.
    /// Offers the edge's widths from 640 up, and none beyond the original, since the edge never
    /// enlarges. A file that is not a raster image has one candidate, its original.
    pub fn srcset(&self, resize: Resize) -> Option<String> {
        let widths: Vec<u32> = IMAGE_WIDTHS
            .into_iter()
            .filter(|width| *width >= 640)
            .collect();
        self.srcset_of(resize, &widths)
    }

    /// The same, offering `widths`.
    pub fn srcset_of(&self, resize: Resize, widths: &[u32]) -> Option<String> {
        if !self.is_image() {
            return self.url.clone();
        }
        let largest = self.file.as_ref().and_then(|file| file.width);
        let mut offered: Vec<u32> = widths
            .iter()
            .copied()
            .filter(|width| largest.is_none_or(|largest| *width <= largest))
            .collect();
        offered.sort_unstable();
        offered.dedup();
        // An image smaller than every width offered is still offered, at its own size.
        if offered.is_empty() {
            offered.extend(largest);
        }
        let candidates: Option<Vec<String>> = offered
            .into_iter()
            .map(|width| Some(format!("{} {width}w", self.image(resize.at(width))?)))
            .collect();
        candidates.map(|candidates| candidates.join(", "))
    }

    /// A `srcset` for an image shown at a fixed `width`, for ordinary screens and for ones with
    /// twice the pixels: `url 1x, url 2x`.
    pub fn srcset_2x(&self, resize: Resize, width: u32) -> Option<String> {
        if !self.is_image() {
            return self.url.clone();
        }
        let resize = if resize.width.is_none() {
            resize.width(width)
        } else {
            resize
        };
        Some(format!(
            "{} 1x, {} 2x",
            self.image(resize.at(width))?,
            self.image(resize.at(width.saturating_mul(2)))?
        ))
    }

    /// A URL that downloads the asset rather than opening it: the original, with `dl=1` asking
    /// the edge to send it as an attachment under its filename. A browser ignores the
    /// `download` attribute on a link to another origin, which the asset CDN is, so the edge
    /// has to say it.
    pub fn download(&self) -> Option<String> {
        let url = self.url.as_deref()?;
        let separator = if url.contains('?') { '&' } else { '?' };
        Some(format!("{url}{separator}dl=1"))
    }
}

/// An asset whose field accepts only raster images, so it always has dimensions and resizes at
/// the edge. It dereferences to its [`Asset`]. A field that also accepts SVG, or any image, is
/// an [`Asset`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ImageAsset {
    /// The asset.
    pub asset: Asset,
    /// The original's width, in pixels.
    pub width: u32,
    /// The original's height, in pixels.
    pub height: u32,
}

impl ImageAsset {
    /// `asset` as an image, or `None` when it has no dimensions, or the edge does not resize it.
    pub fn new(asset: Asset) -> Option<Self> {
        let file = asset.file.as_ref().filter(|_| asset.is_image())?;
        let (width, height) = (file.width?, file.height?);
        Some(Self {
            asset,
            width,
            height,
        })
    }
}

impl Deref for ImageAsset {
    type Target = Asset;

    fn deref(&self) -> &Asset {
        &self.asset
    }
}
