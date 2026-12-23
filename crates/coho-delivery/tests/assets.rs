//! Asset URLs, HTML, and prose. The same cases as Coho's other SDKs, because the rules have to
//! be the same.

mod support;

use coho_delivery::{
    Asset, AssetFile, Fit, FocalPoint, Format, IMAGE_WIDTHS, ImageAsset, Resize, Shape,
    UntypedEntry,
    html::{FileLink, Img, link_text},
    hydrate, prose,
};
use serde_json::{Value, json};
use support::graph;

const PHOTO: &str = "https://assets.test/p1/i/abc/culvert.png";

fn photo() -> Asset {
    serde_json::from_value(json!({
        "url": "https://assets.test/p1/a/abc/culvert.png",
        "imageUrl": PHOTO,
        "file": {"filename": "culvert.png", "mediaType": "image/png", "width": 2000, "height": 1000},
        "focalPoint": {"x": 0.25, "y": 0.333},
        "alt": "A <long> culvert",
    }))
    .unwrap()
}

fn pdf() -> Asset {
    serde_json::from_value(json!({
        "url": "https://assets.test/p1/a/def/guide.pdf",
        "title": "How a \"roundabout\" works",
        "file": {"filename": "guide.pdf", "mediaType": "application/pdf", "byteSize": 52000},
    }))
    .unwrap()
}

/* URLS */
/* URLS */
/* URLS */

#[test]
fn an_image_with_no_options_is_its_original() {
    assert_eq!(photo().image(Resize::new()), photo().url);
}

#[test]
fn a_resize_goes_to_the_image_base_its_parameters_in_a_fixed_order() {
    let resize = Resize::new().quality(80).format(Format::Auto).width(800);
    assert_eq!(
        photo().image(resize),
        Some(format!("{PHOTO}?w=800&fm=auto&q=80"))
    );
}

#[test]
fn a_crop_centres_on_the_focal_point_rounded_to_two_decimals() {
    let crop = Resize::new().width(400).height(400).fit(Fit::Fill);
    assert_eq!(
        photo().image(crop),
        Some(format!("{PHOTO}?w=400&h=400&fit=fill&fx=0.25&fy=0.33"))
    );
    // A pad keeps the whole image, so it has nothing to centre.
    assert_eq!(
        photo().image(crop.fit(Fit::Pad)),
        Some(format!("{PHOTO}?w=400&h=400&fit=pad"))
    );
}

#[test]
fn a_file_that_is_not_a_raster_image_is_its_original_whatever_the_options() {
    let small = Resize::new().width(400);
    assert_eq!(pdf().image(small), pdf().url);
    assert_eq!(pdf().srcset(small), pdf().url);
    assert_eq!(pdf().srcset_2x(small, 400), pdf().url);
    assert!(!pdf().is_image());
}

#[test]
fn a_responsive_srcset_offers_the_edge_widths_from_640_up_to_the_original() {
    let srcset = photo().srcset(Resize::new().format(Format::Auto)).unwrap();
    let candidates: Vec<&str> = srcset.split(", ").collect();
    let expected: Vec<String> = IMAGE_WIDTHS
        .iter()
        .filter(|width| (640..=2000).contains(*width))
        .map(|width| format!("{PHOTO}?w={width}&fm=auto {width}w"))
        .collect();
    assert_eq!(candidates, expected);
}

#[test]
fn given_widths_are_sorted_and_deduplicated_and_a_crop_keeps_its_shape_at_each() {
    let crop = Resize::new().width(400).height(200).fit(Fit::Fill);
    assert_eq!(
        photo().srcset_of(crop, &[800, 400, 800]).unwrap(),
        format!(
            "{PHOTO}?w=400&h=200&fit=fill&fx=0.25&fy=0.33 400w, \
             {PHOTO}?w=800&h=400&fit=fill&fx=0.25&fy=0.33 800w"
        )
    );
}

#[test]
fn an_image_smaller_than_every_width_is_offered_at_its_own_size() {
    let icon = Asset {
        file: Some(AssetFile {
            width: Some(120),
            height: Some(120),
            ..AssetFile::default()
        }),
        ..photo()
    };
    assert_eq!(
        icon.srcset(Resize::new()),
        Some(format!("{PHOTO}?w=120 120w"))
    );
}

#[test]
fn a_fixed_width_is_offered_at_1x_and_2x() {
    assert_eq!(
        photo().srcset_2x(Resize::new(), 300),
        Some(format!("{PHOTO}?w=300 1x, {PHOTO}?w=600 2x"))
    );
}

#[test]
fn a_download_is_the_original_asked_for_as_an_attachment() {
    assert_eq!(
        pdf().download().as_deref(),
        Some("https://assets.test/p1/a/def/guide.pdf?dl=1")
    );
    let versioned = Asset {
        url: Some("https://assets.test/a?v=1".into()),
        ..Asset::default()
    };
    assert_eq!(
        versioned.download().as_deref(),
        Some("https://assets.test/a?v=1&dl=1")
    );
}

#[test]
fn an_asset_with_no_url_links_to_nothing() {
    let none = Asset::default();
    assert_eq!(
        (none.image(Resize::new().width(10)), none.download()),
        (None, None)
    );
    assert_eq!(Img::new().width(10).html(&none), "");
    assert_eq!(FileLink::new().html(&none), "");
}

#[test]
fn an_image_asset_always_has_dimensions() {
    let image = ImageAsset::new(photo()).unwrap();
    assert_eq!(
        (image.width, image.height, image.alt.as_deref()),
        (2000, 1000, Some("A <long> culvert"))
    );
    assert_eq!(ImageAsset::new(pdf()), None);
}

#[test]
fn an_asset_serializes_as_delivery_sent_it() {
    let sent = json!({"slug": "a", "focalPoint": {"x": 0.25, "y": 0.5}, "url": "https://a.test"});
    let asset: Asset = serde_json::from_value(sent.clone()).unwrap();
    assert_eq!(asset.focal_point, Some(FocalPoint { x: 0.25, y: 0.5 }));
    assert_eq!(serde_json::to_value(&asset).unwrap(), sent);
}

/* HTML */
/* HTML */
/* HTML */

#[test]
fn a_cropped_image_is_offered_at_its_size_and_twice_it() {
    assert_eq!(
        Img::new()
            .size(160, 120)
            .fit(Fit::Fill)
            .class("hero")
            .html(&photo()),
        format!(
            "<img class=\"hero\" alt=\"A &lt;long&gt; culvert\" \
             src=\"{PHOTO}?w=160&amp;h=120&amp;fit=fill&amp;fm=auto&amp;fx=0.25&amp;fy=0.33\" \
             srcset=\"{PHOTO}?w=160&amp;h=120&amp;fit=fill&amp;fm=auto&amp;fx=0.25&amp;fy=0.33 1x, \
             {PHOTO}?w=320&amp;h=240&amp;fit=fill&amp;fm=auto&amp;fx=0.25&amp;fy=0.33 2x\" \
             width=\"160\" height=\"120\">"
        )
    );
}

fn attribute(attributes: &[(String, String)], name: &str) -> Option<String> {
    let found = attributes.iter().find(|(each, _)| each == name);
    found.map(|(_, value)| value.clone())
}

#[test]
fn a_scaled_image_keeps_its_shape_and_sizes_offers_a_range() {
    let scaled = Img::new().width(400).attributes_of(&photo()).unwrap();
    assert_eq!(
        attribute(&scaled, "src"),
        Some(format!("{PHOTO}?w=400&fm=auto"))
    );
    assert_eq!(attribute(&scaled, "height").as_deref(), Some("200"));

    let ranged = Img::new().sizes("100vw").widths(&[640, 1200, 2048]);
    let ranged = ranged.attributes_of(&photo()).unwrap();
    assert_eq!(attribute(&ranged, "sizes").as_deref(), Some("100vw"));
    let srcset = attribute(&ranged, "srcset").unwrap();
    assert!(
        srcset.contains("?w=1200&") && srcset.ends_with(" 1200w"),
        "{srcset}"
    );
}

#[test]
fn alt_can_be_overridden() {
    let decorative = Img::new()
        .width(100)
        .alt("")
        .attributes_of(&photo())
        .unwrap();
    assert_eq!(attribute(&decorative, "alt").as_deref(), Some(""));
}

#[test]
fn a_link_downloads_the_file_under_its_name_or_opens_it() {
    assert_eq!(
        FileLink::new().html(&pdf()),
        "<a href=\"https://assets.test/p1/a/def/guide.pdf?dl=1\" download=\"guide.pdf\" \
         type=\"application/pdf\">How a &quot;roundabout&quot; works</a>"
    );
    assert_eq!(
        FileLink::new().opens().text("Read it").html(&pdf()),
        "<a href=\"https://assets.test/p1/a/def/guide.pdf\" type=\"application/pdf\">Read it</a>"
    );
    assert_eq!(link_text(&Asset::default()), "Download");
}

/* PROSE */
/* PROSE */
/* PROSE */

const BRIDGE: &str = "https://assets.test/a/h1/bridge.jpg";

fn assets() -> Vec<Asset> {
    let named = |slug: &str, url: Option<&str>| Asset {
        slug: Some(slug.into()),
        url: url.map(Into::into),
        ..Asset::default()
    };
    vec![
        named("bridge-at-dusk", Some(BRIDGE)),
        named("pending", None),
    ]
}

#[test]
fn an_image_a_link_a_directive_and_an_attribute_each_resolve() {
    for written in [
        "![A bridge](asset:bridge-at-dusk)",
        "[The bridge](asset:bridge-at-dusk)",
        "![A bridge](asset:bridge-at-dusk \"At dusk\")",
        "::video[The tour]{src=\"asset:bridge-at-dusk\"}",
        "<img src=\"asset:bridge-at-dusk\">",
        "<video poster='asset:bridge-at-dusk'>",
    ] {
        let resolved = written.replace("asset:bridge-at-dusk", BRIDGE);
        assert_eq!(prose::resolve(written, &assets()), resolved);
    }
}

#[test]
fn anything_else_is_left_exactly_as_written() {
    for written in [
        "<img alt=\"asset:bridge-at-dusk\">",
        "[x](https://other.test/asset:bridge-at-dusk)",
        "Write asset:bridge-at-dusk to name it.",
        "![Not here](asset:not-here-yet)",
        "![A](asset:pending)",
    ] {
        assert_eq!(prose::resolve(written, &assets()), written);
    }
}

#[test]
fn an_entry_resolves_its_prose_against_its_own_assets_and_stays_as_delivered() {
    let entries = hydrate(&graph("entry-with-assets"), &Shape::new(), &|issue| {
        panic!("{issue:?}")
    });
    let entry = entries[0].downcast_ref::<UntypedEntry>().unwrap();
    let Some(Value::String(body)) = entry.fields.get("body") else {
        panic!("the entry has no body");
    };
    let bridge = entry.body_assets[0].url.as_deref().unwrap();
    assert_eq!(
        entry.prose(body),
        format!("A figure, and the bridge: ![A bridge]({bridge})")
    );
    assert_eq!(body, "A figure, and the bridge: ![A bridge](asset:bridge)");
}

#[test]
fn a_reference_reads_back_as_the_slug_it_names() {
    assert_eq!(prose::reference("bridge"), "asset:bridge");
    assert_eq!(prose::referenced_slug("asset:bridge"), Some("bridge"));
    for not in [BRIDGE, "asset:", "asset:not a slug", "asset:bridge\n"] {
        assert_eq!(prose::referenced_slug(not), None, "{not:?}");
    }
}
