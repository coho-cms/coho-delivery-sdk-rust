//! A `.env` file: `NAME=value` lines, as Coho's other generators read them.

use std::{fs, io, path::Path};

/// The variable `name` in the file at `path`, if both are there.
pub(crate) fn read(path: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let mut found = None;
    for line in text.lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((each, value)) = line.split_once('=') else {
            continue;
        };
        if each.trim() != name {
            continue;
        }
        let value = value.trim();
        let quoted = ['"', '\'']
            .into_iter()
            .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote));
        found = Some(quoted.unwrap_or(value).to_owned());
    }
    found
}

/// Sets `name` to `value` in the file at `path`, keeping anything else it already set. A file
/// that is not there yet starts from `example`, and only its owner can read it.
pub(crate) fn write(path: &Path, example: &Path, name: &str, value: &str) -> io::Result<()> {
    let source = if path.is_file() { path } else { example };
    let text = match fs::read_to_string(source) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let set = format!("{name}={value}");
    let mut lines: Vec<&str> = text.lines().collect();
    let prefix = format!("{name}=");
    match lines.iter_mut().find(|line| line.starts_with(&prefix)) {
        Some(line) => *line = &set,
        None => lines.insert(0, &set),
    }
    private(path)?;
    fs::write(path, lines.join("\n") + "\n")
}

/// Makes a new file at `path` that only its owner can read, before anything secret is in it.
fn private(path: &Path) -> io::Result<()> {
    if path.is_file() {
        return Ok(());
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(drop)
}
