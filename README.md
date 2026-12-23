# coho-delivery-sdk-rust

Read content from [Coho CMS](https://coho-cms.com) in Rust: the delivery client, typed reads
of your own content types, and the generator that writes them. Two crates:

| Crate | |
|---|---|
| `coho-delivery` | The library an application reads content with |
| `coho-codegen` | The command that generates an application's types |

They are not on crates.io yet, so for now they come from this repository:

```bash
cargo add coho-delivery --git https://github.com/coho-cms/coho-delivery-sdk-rust --branch v2026.3.1
```

```bash
cargo install coho-codegen --locked --git https://github.com/coho-cms/coho-delivery-sdk-rust --branch v2026.3.1
```

Rust 1.85 or later, and the Tokio runtime.

> **Delivery, not management.** These crates read published and preview content with a
> delivery key or a project token, and cannot change anything. Authoring, branching, and
> releasing are the `coho` CLI's and the management SDK's, which take a person's credential
> and belong in tools and CI, never in a website.

## Generate your types

`coho-codegen` turns your project's content types into Rust: a struct per content type, with
a typed field per field, and a `Coho` client with a reader per type.

```bash
coho-codegen init --url https://api.coho-cms.com --ref v1.0.0
coho-codegen pull
coho-codegen generate
```

`init` asks for a project token (`coho token create --role viewer`), asks Coho which account
and project it is for, and writes them to `coho.config.json`, and the token to `.env` as
`COHO_TOKEN`. `pull` fetches the type model for the ref into `coho-ir.json`, and `generate`
writes the Rust. Commit all three: the config, the type model, and the generated code.
`coho-codegen check` fails when the code is not what the type model generates, which is a
check for CI.

```json
{
  "url": "https://api.coho-cms.com",
  "account": "your-account-id",
  "project": "your-project-id",
  "ref": "v1.0.0",
  "typeModel": "coho-ir.json",
  "outDir": "src/content"
}
```

The generated code is a module of your crate. Declare it in `main.rs` or `lib.rs`:

```rust
mod content;
```

rustfmt leaves the generated files as they are, so formatting your crate is never a change
to them.

## Read your content

```rust
use coho_delivery::ContentConfig;
use content::Coho;

let coho = Coho::new(ContentConfig::from_env()?);

// Newest first. Depth 1 brings each post's author and tags in the same request.
let posts = coho.blog_post.list().order("-publishedAt").depth(1).await?;
for post in &posts {
    println!("{} · {}", post.slug, post.published_at.format("%B %-d, %Y"));
    if let Some(author) = post.author.found() {
        println!("  by {}", author.full_name);
    }
}

// `None` when there is none.
let post = coho.blog_post.by_slug("elm-street-drainage").depth(1).await?;
```

A `Coho` is cheap to clone, and its clones share one cache, so make one and share it.

What a read gives you:

- **Typed fields.** `String`, `i64`, `f64`, `bool`, `DateTime<Utc>`, a `Vec`, an `Asset`. A
  field that can be absent, such as a localized one with no translation in the locale, is an
  `Option`.
- **Choices as enums**, with an `Other(String)` for a value added after your code was
  generated.
- **References as their targets.** A reference is a `Link`: the entry it links, nothing, or
  an `Unresolved` saying why the entry is not here: `depth` beyond what you asked for,
  `absent` from the ref, `cycle`, `type`, or `invalid`. `post.author.found()` is the entry if
  it is here, and `post.tags.found()` iterates the tags that are.
- **Repeater items as their components**, at every level, with an item of a component your
  code was generated before left out and reported.
- **Type inheritance.** A read of a base type returns each entry with the base type's
  fields, whatever its own type. `post.downcast_ref::<CaseStudy>()` is the entry as the type
  that extends it, if it is one.
- **Traits as Rust traits**, so a function that takes `&impl Seo` takes an entry of any type
  with the trait.
- **Singletons** by one getter: `coho.site_settings.get().await?`.

Something about an entry that its type says cannot happen, such as a required field an old
entry lacks, is logged as a `tracing` warning and never an error, so one odd entry does not
take a page down. `ClientOptions::on_issue` handles it yourself.

### Where it reads from

`ContentConfig::from_env()` reads the variables every Coho SDK reads, so a deployment chooses
what an app reads without a code change:

| Variable | |
|---|---|
| `COHO_PROJECT`, `COHO_REF` | Always. The ref is a tag or an environment, or with a preview token, a branch or `dev` |
| `COHO_LOCALE` | Optional |
| `COHO_DELIVERY_URL`, `COHO_DELIVERY_KEY` | Released content, from delivery. The key may be left out for a public environment |
| `COHO_PREVIEW_TOKEN`, `COHO_URL`, `COHO_ACCOUNT` | Unreleased content, live through Coho: a project token, Coho's URL, and the project's account |

Or build one in code:
`ContentConfig::new(DeliveryConfig::released(url, project).with_key(key), "prod").with_locale("en-US")`.

### Caching

The client follows delivery's `Cache-Control` and `ETag`: a tag is fetched once, and an
environment is revalidated when its short freshness runs out, which costs a `304` rather than
a body when nothing was promoted. Answers are kept in memory, up to 1,000 of them. A preview
is never cached, and `ClientOptions::without_cache` keeps nothing.

Requests go through [reqwest](https://docs.rs/reqwest). For a proxy, or a fake in tests,
implement `Transport` and pass it as `ClientOptions::transport`. With
`default-features = false`, reqwest is left out altogether.

### Images and files

An asset field is an `Asset`, with its URLs built from what it carries:

```rust
use coho_delivery::{Format, Resize};

let wide = Resize::new().width(800).format(Format::Auto);
image.image(wide);        // resized at the edge
image.srcset(wide);       // "… 640w, … 750w, …"
datasheet.download();     // sent as an attachment
```

The `html` module writes the tags, for any template engine. `Img` shows an image at the size
given and twice it for high-density screens, cropped around the asset's focal point, and
`FileLink` links to a file, which downloads under its own name:

```rust
use coho_delivery::{Fit, html::{FileLink, Img}};

Img::new().size(800, 200).fit(Fit::Fill).class("hero").html(image);
FileLink::new().html(datasheet);
```

Both escape what they write, so a template shows them as HTML, such as with `|safe` in
Askama.

A Markdown or HTML field names an asset by slug, `![A bridge](asset:bridge-at-dusk)`.
`post.prose(body)` is the body with each reference replaced by its asset's URL: what to hand
a renderer. It is for showing, never for saving.

## Webhooks

```rust
use coho_delivery::webhooks;

let event = webhooks::verify(&body, &headers, &[&secret])?;
```

Pass the body exactly as it was received, and both secrets while one is being rotated.

## Without generated types

`DeliveryClient` is the delivery API as it is; `ContentClient` builds entries from its answers
with an empty `Shape`, as `UntypedEntry`s whose fields are JSON and whose references stay ids.
Generated code is built on both.

## Development

```bash
cargo test
cargo clippy --all-targets
cargo fmt
```

`spec/` is a copy of [coho-sdk-spec](https://github.com/coho-cms/coho-sdk-spec): recorded
delivery responses, type model fixtures, and webhook signatures, produced by the Coho server.
The tests run against it, so these crates agree with the server and with Coho's other SDKs.
Don't edit it by hand.

`crates/coho-codegen/tests/expected` holds what the generator writes for each type model
fixture. The tests compare the generator's output with it byte for byte, compile it, and read
the recordings through it, so generated code is checked on every change. After changing the
generator, rewrite it and review the diff:

```bash
UPDATE_EXPECTED=1 cargo test -p coho-codegen --test generate
```

## License

Apache-2.0
