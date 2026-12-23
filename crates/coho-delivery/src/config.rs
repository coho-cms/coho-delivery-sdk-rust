use std::{env, error::Error, fmt};

use crate::client::encode;

/// How a project token starts, by which Coho tells a token from a person's sign-in.
const TOKEN_PREFIX: &str = "coho_pt_";

/// A credential, which never shows in a debug print.
#[derive(Clone, PartialEq, Eq)]
struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// Where a client reads, and with which credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryConfig {
    base_url: String,
    credential: Option<Secret>,
    preview: bool,
}

impl DeliveryConfig {
    /// Released content: tags, and environments pointing at them, such as `prod`, from
    /// delivery at `url`. `project` selects the project; the key, from
    /// [`with_key`](Self::with_key), is what authorizes, and may be left out only for an
    /// environment the project has opened to keyless reads.
    pub fn released(url: &str, project: &str) -> Self {
        Self::mounted(&format!(
            "{}/v1/projects/{}",
            url.trim_end_matches('/'),
            encode(project)
        ))
    }

    /// Unreleased content: `dev` and branches, read live through Coho with a project token. The
    /// same answers in the same shapes as delivery, never cached, so a preview runs the code
    /// production runs.
    ///
    /// `url` is Coho's own, where you sign in, not delivery's. `token` is a project token,
    /// `coho_pt_…`; the viewer role is enough. It reads everything unreleased, so keep it on
    /// the server.
    pub fn preview(
        url: &str,
        account: &str,
        project: &str,
        token: &str,
    ) -> Result<Self, ConfigError> {
        if !token.starts_with(TOKEN_PREFIX) {
            return Err(ConfigError(format!(
                "Coho: a preview token is a project token, starting {TOKEN_PREFIX}"
            )));
        }
        Ok(Self {
            base_url: format!(
                "{}/api/v1/accounts/{}/projects/{}/preview",
                url.trim_end_matches('/'),
                encode(account),
                encode(project)
            ),
            credential: Some(Secret(token.to_owned())),
            preview: true,
        })
    }

    /// Delivery at a whole base URL, `…/v1/projects/{project}`, for a mount that a URL and a
    /// project cannot express.
    pub fn mounted(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            credential: None,
            preview: false,
        }
    }

    /// The same, read with a delivery key. It is sent in a header, never in a URL.
    pub fn with_key(mut self, key: &str) -> Self {
        self.credential = Some(Secret(key.to_owned()));
        self
    }

    /// The base every request's path is added to, with no trailing slash.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Whether this reads unreleased content, live through Coho.
    pub fn is_preview(&self) -> bool {
        self.preview
    }

    pub(crate) fn credential(&self) -> Option<&str> {
        self.credential.as_ref().map(|secret| secret.0.as_str())
    }
}

/// What a content client reads, and where from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentConfig {
    /// Where it reads, and with which credential.
    pub delivery: DeliveryConfig,
    /// The ref to read: an environment such as `prod`, or a tag. With a project token, a
    /// branch, or an environment pointing at one such as `dev`.
    pub coho_ref: String,
    /// The locale to project to, unless a read names its own. Without one, localized fields
    /// are absent.
    pub locale: Option<String>,
}

impl ContentConfig {
    /// Reads `coho_ref` from `delivery`, in no locale.
    pub fn new(delivery: DeliveryConfig, coho_ref: impl Into<String>) -> Self {
        Self {
            delivery,
            coho_ref: coho_ref.into(),
            locale: None,
        }
    }

    /// The same, in `locale`.
    pub fn with_locale(mut self, locale: impl Into<String>) -> Self {
        self.locale = Some(locale.into());
        self
    }

    /// A config from the environment, so whether an application reads released content or
    /// previews unreleased content is a deployment's choice, not a code change.
    ///
    /// | Variable | |
    /// |---|---|
    /// | `COHO_PROJECT`, `COHO_REF` | Always. The ref is a tag or an environment, or with a preview token, a branch or `dev` |
    /// | `COHO_LOCALE` | Optional |
    /// | `COHO_DELIVERY_URL`, `COHO_DELIVERY_KEY` | Released content, from delivery. The key may be left out for a public environment |
    /// | `COHO_PREVIEW_TOKEN`, `COHO_URL`, `COHO_ACCOUNT` | Unreleased content, live through Coho: a project token, Coho's URL, and the project's account |
    ///
    /// The names are the same in every Coho SDK, so one deployment's variables serve an
    /// application in any language. A preview token selects a preview. Setting it and a
    /// delivery key is refused rather than one quietly winning, since the two read different
    /// content. An empty variable, such as `COHO_DELIVERY_KEY=`, counts as unset.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_vars(|name| env::var(name).ok())
    }

    /// The same, from `var`, which answers a variable's value by its name.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let value = |name: &str| {
            var(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let token = value("COHO_PREVIEW_TOKEN");
        let key = value("COHO_DELIVERY_KEY");
        if token.is_some() && key.is_some() {
            return Err(ConfigError(
                "Coho: set COHO_PREVIEW_TOKEN to preview unreleased content, or \
                 COHO_DELIVERY_KEY to read released content, not both"
                    .to_owned(),
            ));
        }

        let needed: &[&str] = if token.is_some() {
            &["COHO_URL", "COHO_ACCOUNT", "COHO_PROJECT", "COHO_REF"]
        } else {
            &["COHO_DELIVERY_URL", "COHO_PROJECT", "COHO_REF"]
        };
        let missing: Vec<&str> = needed
            .iter()
            .copied()
            .filter(|name| value(name).is_none())
            .collect();
        if !missing.is_empty() {
            let reading = if token.is_some() {
                "a preview, since COHO_PREVIEW_TOKEN is set"
            } else {
                "released content"
            };
            let verb = if missing.len() == 1 { "is" } else { "are" };
            return Err(ConfigError(format!(
                "Coho: {} {verb} needed to read {reading}",
                missing.join(", ")
            )));
        }

        let set = |name: &str| value(name).unwrap_or_default();
        let project = set("COHO_PROJECT");
        let delivery = match token {
            Some(token) => {
                DeliveryConfig::preview(&set("COHO_URL"), &set("COHO_ACCOUNT"), &project, &token)?
            }
            None => {
                let released = DeliveryConfig::released(&set("COHO_DELIVERY_URL"), &project);
                match key {
                    Some(key) => released.with_key(&key),
                    None => released,
                }
            }
        };
        Ok(Self {
            delivery,
            coho_ref: set("COHO_REF"),
            locale: value("COHO_LOCALE"),
        })
    }
}

/// A config that cannot be read with, such as one with no project.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfigError(pub(crate) String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The message, as `Display` writes it: a `main` that returns this error prints it with `Debug`,
/// and what it prints is for a person to read.
impl fmt::Debug for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Error for ConfigError {}
