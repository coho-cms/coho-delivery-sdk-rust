//! What the generator reads and writes: the type model from Coho, and the generated code on
//! disk.

use std::{fs, path::Path, time::Duration};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{CodegenError, Config, GENERATED_MARK, GeneratedFile, config::cannot, model};

/// An answer from Coho.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    /// The HTTP status.
    pub status: u16,
    /// The body.
    pub body: String,
}

impl Answer {
    pub(crate) fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// What asks Coho: [`UreqHttp`], or a test's stand-in.
pub trait Http {
    /// Gets `url` with a bearer `token`, and an `If-None-Match` when there is one. An error is
    /// a request that got no answer.
    fn get(&self, url: &str, token: &str, if_none_match: Option<&str>) -> Result<Answer, String>;
}

/// Asks over HTTPS.
#[derive(Debug, Clone)]
pub struct UreqHttp(ureq::Agent);

impl Default for UreqHttp {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build();
        Self(config.into())
    }
}

impl Http for UreqHttp {
    fn get(&self, url: &str, token: &str, if_none_match: Option<&str>) -> Result<Answer, String> {
        let mut request = self
            .0
            .get(url)
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {token}"));
        if let Some(etag) = if_none_match {
            request = request.header("If-None-Match", etag);
        }
        let mut response = request.call().map_err(|error| error.to_string())?;
        Ok(Answer {
            status: response.status().as_u16(),
            body: response
                .body_mut()
                .with_config()
                .limit(100 * 1024 * 1024)
                .read_to_string()
                .map_err(|error| error.to_string())?,
        })
    }
}

/// Fetches the type model for the configured ref and writes it to `path` as it arrived, so the
/// committed file is exactly what the server sent. Answers whether it changed, and the ref it
/// describes.
///
/// The server's ETag is the SHA-256 of the body, and the file is the body, so the file's own
/// hash asks whether anything changed; an unchanged model costs a `304`. A model this generator
/// cannot read is refused before anything is written.
pub(crate) fn pull(
    config: &Config,
    path: &Path,
    token: &str,
    http: &dyn Http,
) -> Result<(bool, String), CodegenError> {
    let (Some(url), Some(account), Some(project), Some(coho_ref)) = (
        &config.url,
        &config.account,
        &config.project,
        &config.coho_ref,
    ) else {
        return Err(CodegenError::new(
            "pull needs url, account, project, and ref in the config",
        ));
    };
    let endpoint = format!(
        "{}/api/v1/accounts/{}/projects/{}/refs/{}/type-model",
        url.trim_end_matches('/'),
        encode(account),
        encode(project),
        encode(coho_ref)
    );

    let existing = fs::read_to_string(path).ok();
    let etag = existing.as_ref().map(|text| {
        let digest = Sha256::digest(text.as_bytes());
        let hash = digest
            .iter()
            .fold(String::new(), |hash, byte| format!("{hash}{byte:02x}"));
        format!("\"{hash}\"")
    });
    let answer = ask(http, &endpoint, token, etag.as_deref(), url)?;
    let (changed, body) = match existing {
        Some(existing) if answer.status == 304 => (false, existing),
        _ if answer.is_success() => (true, answer.body),
        _ => {
            return Err(CodegenError::new(failure(
                &answer,
                "Pulling the type model",
            )));
        }
    };
    let model = model::parse(&body, &endpoint)?;
    if changed {
        // Written beside the file and renamed over it, so a failure never leaves half a model.
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory).map_err(|error| cannot("make", directory, &error))?;
        }
        let part = path.with_extension("json.tmp");
        fs::write(&part, body)
            .and_then(|()| fs::rename(&part, path))
            .map_err(|error| cannot("write", path, &error))?;
    }
    let of = model["source"]["ref"].as_str().unwrap_or(coho_ref);
    Ok((changed, of.to_owned()))
}

pub(crate) fn ask(
    http: &dyn Http,
    url: &str,
    token: &str,
    etag: Option<&str>,
    origin: &str,
) -> Result<Answer, CodegenError> {
    http.get(url, token, etag)
        .map_err(|error| CodegenError::new(format!("Cannot reach Coho at {origin}: {error}")))
}

/// What Coho said when it refused, for a person to read.
pub(crate) fn failure(answer: &Answer, doing: &str) -> String {
    let problem: Value = serde_json::from_str(&answer.body).unwrap_or_default();
    let said = |key: &str| problem[key].as_str();
    let parts: Vec<&str> = [said("code"), said("detail").or_else(|| said("title"))]
        .into_iter()
        .flatten()
        .collect();
    let detail = if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(": "))
    };
    let hint = if matches!(answer.status, 401 | 403) {
        " Check COHO_TOKEN: it needs read access to the project."
    } else {
        ""
    };
    format!("{doing} failed with {}{detail}.{hint}", answer.status)
}

fn encode(value: &str) -> String {
    const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    utf8_percent_encode(value, UNRESERVED).to_string()
}

/// Writes `files` into `out_dir`, and removes the files an earlier run generated that this one
/// does not, so a type taken off the ref takes its file with it. A file without the generated
/// header is never removed, and one a generated file would replace is refused.
pub fn write(files: &[GeneratedFile], out_dir: &Path) -> Result<(), CodegenError> {
    for file in files {
        let path = out_dir.join(&file.path);
        if path.is_file() && !is_generated(&path) {
            return Err(CodegenError::new(format!(
                "{} was not generated, and generating would replace it. Move it, or set outDir \
                 to another directory",
                path.display()
            )));
        }
    }
    fs::create_dir_all(out_dir).map_err(|error| cannot("make", out_dir, &error))?;
    for file in files {
        let path = out_dir.join(&file.path);
        // Left alone when it is as it would be, so nothing is built again for it.
        if fs::read_to_string(&path).is_ok_and(|text| text == file.contents) {
            continue;
        }
        fs::write(&path, &file.contents).map_err(|error| cannot("write", &path, &error))?;
    }
    for name in leftovers(files, out_dir) {
        let path = out_dir.join(name);
        fs::remove_file(&path).map_err(|error| cannot("remove", &path, &error))?;
    }
    Ok(())
}

/// How `out_dir` differs from `files`: each file missing or different, and each generated file
/// there that nothing generates. Empty when the generated code is up to date.
///
/// A file of your own in the directory is left alone, as [`write()`] leaves it: only files with
/// the generated header are the generator's to account for.
pub fn drift(files: &[GeneratedFile], out_dir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files {
        match fs::read_to_string(out_dir.join(&file.path)) {
            Err(_) => problems.push(format!("{} is missing", file.path)),
            // Git on Windows may check a file out with its line endings changed.
            Ok(text) if text.replace("\r\n", "\n") != file.contents => problems.push(format!(
                "{} differs from what the type model generates",
                file.path
            )),
            Ok(_) => {}
        }
    }
    problems.extend(
        leftovers(files, out_dir)
            .into_iter()
            .map(|name| format!("{name} is in the output directory, but nothing generates it")),
    );
    problems
}

/// The generated files in `out_dir` that are not in `files`, by name.
fn leftovers(files: &[GeneratedFile], out_dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(out_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".rs"))
        .filter(|name| !files.iter().any(|file| file.path == *name))
        .filter(|name| is_generated(&out_dir.join(name)))
        .collect();
    names.sort_unstable();
    names
}

fn is_generated(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|text| text.starts_with(GENERATED_MARK))
}
