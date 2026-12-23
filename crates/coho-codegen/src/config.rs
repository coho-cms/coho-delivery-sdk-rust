use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use crate::CodegenError;

/// Where the type model goes, unless the config says.
const TYPE_MODEL: &str = "coho-ir.json";

/// Where generated code goes, unless the config says: the module `content` of a crate whose
/// `main.rs` or `lib.rs` declares it.
pub(crate) const OUT_DIR: &str = "src/content";

/// `coho.config.json`, the same file every Coho generator reads. Paths are relative to it. The
/// token is never here: `pull` reads it from `COHO_TOKEN`, so the file can be committed.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Config {
    /// The Coho API's origin, such as `https://api.coho.example`. Only `pull` needs it.
    pub url: Option<String>,
    /// The account's id.
    pub account: Option<String>,
    /// The project's id.
    pub project: Option<String>,
    /// The tag or branch to generate from. Release builds should name a tag.
    pub coho_ref: Option<String>,
    /// The type model file. `coho-ir.json` by default.
    pub type_model: Option<String>,
    /// Where generated code goes. `src/content` by default.
    pub out_dir: Option<String>,
    /// The config file itself.
    pub file: PathBuf,
}

impl Config {
    /// Reads a config file.
    pub fn load(file: &Path) -> Result<Self, CodegenError> {
        let raw = read(file)?;
        let text = |key: &str| match raw.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone()).filter(|text| !text.is_empty())),
            Some(_) => Err(CodegenError::new(format!(
                "{}: {key} is not a string",
                file.display()
            ))),
        };
        Ok(Self {
            url: text("url")?,
            account: text("account")?,
            project: text("project")?,
            coho_ref: text("ref")?,
            type_model: text("typeModel")?,
            out_dir: text("outDir")?,
            file: file.to_owned(),
        })
    }

    /// The type model file, resolved.
    pub fn type_model_path(&self) -> PathBuf {
        self.resolve(self.type_model.as_deref().unwrap_or(TYPE_MODEL))
    }

    /// The output directory, resolved.
    pub fn out_dir_path(&self) -> PathBuf {
        self.resolve(self.out_dir.as_deref().unwrap_or(OUT_DIR))
    }

    fn resolve(&self, path: &str) -> PathBuf {
        self.file.parent().unwrap_or(Path::new("")).join(path)
    }

    /// Sets `values` in the config file, keeping everything else in it as it was.
    pub(crate) fn edit(file: &Path, values: &[(&str, &str)]) -> Result<(), CodegenError> {
        let mut raw = if file.is_file() {
            read(file)?
        } else {
            Map::new()
        };
        for (key, value) in values {
            if !value.is_empty() {
                raw.insert((*key).to_owned(), Value::String((*value).to_owned()));
            }
        }
        let text = format!("{:#}\n", Value::Object(raw));
        fs::write(file, text).map_err(|error| cannot("write", file, &error))
    }
}

fn read(file: &Path) -> Result<Map<String, Value>, CodegenError> {
    let text = fs::read_to_string(file).map_err(|error| cannot("read", file, &error))?;
    let raw: Value = serde_json::from_str(&text).map_err(|error| cannot("read", file, &error))?;
    match raw {
        Value::Object(raw) => Ok(raw),
        _ => Err(CodegenError::new(format!(
            "{} is not a JSON object",
            file.display()
        ))),
    }
}

pub(crate) fn cannot(what: &str, file: &Path, error: &dyn std::fmt::Display) -> CodegenError {
    CodegenError::new(format!("Cannot {what} {}: {error}", file.display()))
}
