//! `coho-codegen`: point a crate at a Coho project, and generate its code.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde_json::Value;

use crate::{
    CodegenError, Config, Generated,
    config::OUT_DIR,
    dotenv, drift,
    files::{Http, ask, failure, pull},
    generate, model, write,
};

const USAGE: &str = "\
Usage: coho-codegen <command> [--config coho.config.json]

Commands:
  init      Point this crate at a Coho project: asks Coho which account and project a
            project token is for, and writes them to the config and the token to .env.
            --url <url>, --token <token> (or COHO_TOKEN), --ref <tag>, --out <directory>,
            -y to ask nothing.
  pull      Fetch the type model for the configured ref into the type model file.
            Needs COHO_TOKEN, from the environment or a .env beside the config.
            --ref <ref> pulls another tag or branch than the config names.
  generate  Write Rust for the type model into the output directory.
  check     Fail if the output directory differs from what generate would write.";

const OPTIONS: [&str; 5] = ["config", "ref", "url", "token", "out"];

/// How a project token announces itself.
const TOKEN_PREFIX: &str = "coho_pt_";

/// Asks a question, with a fallback.
pub type Ask = dyn Fn(&str, &str) -> String;

/// The command, and what it reads and writes besides files.
pub struct Cli<'a> {
    /// The directory the command runs in.
    pub directory: PathBuf,
    /// The environment, by name.
    pub environ: &'a dyn Fn(&str) -> Option<String>,
    /// Takes a line for a person to read.
    pub out: &'a dyn Fn(&str),
    /// Takes a warning or an error.
    pub err: &'a dyn Fn(&str),
    /// Asks Coho.
    pub http: &'a dyn Http,
    /// A question and its fallback, answered by whoever runs the command. `None` when there is
    /// no terminal to ask in.
    pub ask: Option<&'a Ask>,
    /// The same, for an answer that must not be shown.
    pub ask_secret: Option<&'a dyn Fn(&str) -> String>,
}

type Options = HashMap<&'static str, String>;

impl Cli<'_> {
    /// Runs the command its `arguments` name, without the command's own name, and answers
    /// whether it did what it was asked.
    pub fn run(&self, arguments: &[String]) -> bool {
        match self.dispatch(arguments) {
            Ok(done) => done,
            Err(error) => {
                (self.err)(&format!("error: {error}"));
                false
            }
        }
    }

    fn dispatch(&self, arguments: &[String]) -> Result<bool, CodegenError> {
        let (commands, options) = parse(arguments)?;
        if options.contains_key("help") {
            (self.out)(USAGE);
            return Ok(true);
        }
        let command = match commands.as_slice() {
            [] => {
                (self.err)(USAGE);
                return Ok(false);
            }
            [command] => command.as_str(),
            [one, other, ..] => {
                return Err(CodegenError::new(format!(
                    "One command at a time: '{one}', then '{other}'"
                )));
            }
        };
        let config_file = options
            .get("config")
            .map_or("coho.config.json", |file| file);
        let config_file = self.directory.join(config_file);
        match command {
            "init" => self.init(&options, &config_file),
            "pull" => self.pull(&options, &config_file),
            "generate" => {
                let config = Config::load(&config_file)?;
                let generated = generated(&config)?;
                write(&generated.files, &config.out_dir_path())?;
                for warning in &generated.warnings {
                    (self.err)(&format!("warning: {warning}"));
                }
                (self.out)(&format!(
                    "Wrote {} files to {}.",
                    generated.files.len(),
                    self.shown(&config.out_dir_path())
                ));
                Ok(true)
            }
            "check" => {
                let config = Config::load(&config_file)?;
                let problems = drift(&generated(&config)?.files, &config.out_dir_path());
                if problems.is_empty() {
                    (self.out)("Generated code is up to date.");
                    return Ok(true);
                }
                for problem in problems {
                    (self.err)(&format!(
                        "{}: {problem}",
                        self.shown(&config.out_dir_path())
                    ));
                }
                (self.err)("Generated code is out of date: run coho-codegen generate.");
                Ok(false)
            }
            other => {
                (self.err)(&format!("Unknown command '{other}'.\n\n{USAGE}"));
                Ok(false)
            }
        }
    }

    fn pull(&self, options: &Options, config_file: &Path) -> Result<bool, CodegenError> {
        let mut config = Config::load(config_file)?;
        // A .env beside the config may hold the token for local runs. CI sets the variable,
        // which wins.
        let token = set((self.environ)("COHO_TOKEN"))
            .or_else(|| set(dotenv::read(&beside(config_file, ".env"), "COHO_TOKEN")))
            .ok_or_else(|| {
                CodegenError::new(
                    "COHO_TOKEN is not set: pull needs a project token with read access",
                )
            })?;
        if let Some(coho_ref) = options.get("ref") {
            config.coho_ref = Some(coho_ref.clone());
        }
        let path = config.type_model_path();
        let (changed, from) = pull(&config, &path, &token, self.http)?;
        let shown = self.shown(&path);
        (self.out)(&if changed {
            format!("Updated {shown} from {from}.")
        } else {
            format!("{shown} is up to date.")
        });
        Ok(true)
    }

    /// Asks for what was not given, in a terminal, and checks the token with Coho before
    /// anything is written: a token Coho refuses leaves the crate as it was.
    fn init(&self, options: &Options, config_file: &Path) -> Result<bool, CodegenError> {
        let quiet = options.contains_key("yes");
        let ask = self.ask.filter(|_| !quiet);
        let ask_secret = self.ask_secret.filter(|_| !quiet);
        let existing = if config_file.is_file() {
            Config::load(config_file)?
        } else {
            Config::default()
        };
        let answer = |name: &str, question: &str, fallback: Option<&String>| {
            let fallback = fallback.map(String::as_str).unwrap_or_default();
            options.get(name).cloned().unwrap_or_else(|| {
                ask.map_or_else(|| fallback.to_owned(), |ask| ask(question, fallback))
            })
        };

        let url = answer(
            "url",
            "Coho URL, as `coho status` shows it",
            existing.url.as_ref(),
        );
        // COHO_TOKEN only with a URL to ask: the coho CLI reads the same variable, so it may
        // be set for that.
        let token = options.get("token").cloned().or_else(|| {
            if url.is_empty() {
                return None;
            }
            set((self.environ)("COHO_TOKEN")).or_else(|| {
                set(ask_secret.map(|ask| ask("Project token, coho_pt_… (blank to set it later)")))
            })
        });
        let described = match &token {
            Some(_) if url.is_empty() => {
                return Err(CodegenError::new(
                    "A token needs the Coho URL to ask: pass --url",
                ));
            }
            Some(token) => Some(describe_token(&url, token, self.http)?),
            None => None,
        };
        let coho_ref = answer("ref", "Tag to generate from", existing.coho_ref.as_ref());
        // Asked only of a crate that does not say yet: a starter's config already does.
        let out_dir = existing
            .out_dir
            .clone()
            .filter(|_| !options.contains_key("out"))
            .unwrap_or_else(|| {
                answer(
                    "out",
                    "Directory to generate into",
                    Some(&OUT_DIR.to_owned()),
                )
            });

        let (account, project) = described
            .as_ref()
            .map(|described| (&*described.account.id, &*described.project.id))
            .unwrap_or_default();
        Config::edit(
            config_file,
            &[
                ("url", &url),
                ("account", account),
                ("project", project),
                ("ref", &coho_ref),
                ("outDir", &out_dir),
            ],
        )?;
        if let Some(token) = &token {
            let env = beside(config_file, ".env");
            dotenv::write(
                &env,
                &beside(config_file, ".env.example"),
                "COHO_TOKEN",
                token,
            )
            .map_err(|error| crate::config::cannot("write", &env, &error))?;
        }

        let name = self.shown(config_file);
        (self.out)(&format!("Updated {name}."));
        if let Some(described) = &described {
            (self.out)(&format!(
                "It reads {}, in {}, with the token in .env.",
                described.project.shown(),
                described.account.shown()
            ));
            // The generator only reads types; a token that can do more is more to lose if it
            // leaks.
            if described.role != "viewer" {
                (self.out)(&format!(
                    "That token is a {}. Generating only reads, so a viewer token is enough: \
                     coho token create --role viewer",
                    described.role
                ));
            }
        }

        let config = Config::load(config_file)?;
        let unset: Vec<&str> = [
            ("url", &config.url),
            ("account", &config.account),
            ("project", &config.project),
            ("ref", &config.coho_ref),
        ]
        .into_iter()
        .filter(|(_, value)| value.is_none())
        .map(|(key, _)| key)
        .collect();
        (self.out)("\nNext:");
        if !unset.is_empty() {
            (self.out)(&format!("  set {} in {name}", unset.join(", ")));
        }
        if token.is_none() {
            (self.out)("  set COHO_TOKEN in .env: a project token with read access");
        }
        (self.out)("  coho-codegen pull");
        (self.out)("  coho-codegen generate");
        Ok(true)
    }

    fn shown(&self, path: &Path) -> String {
        let path = path.strip_prefix(&self.directory).unwrap_or(path);
        path.display().to_string()
    }
}

fn generated(config: &Config) -> Result<Generated, CodegenError> {
    let path = config.type_model_path();
    let body = std::fs::read_to_string(&path).map_err(|_| {
        CodegenError::new(format!(
            "No type model at {}: run coho-codegen pull",
            path.display()
        ))
    })?;
    generate(&model::parse(&body, &path.display().to_string())?)
}

fn beside(config_file: &Path, name: &str) -> PathBuf {
    config_file.with_file_name(name)
}

/// An empty value, such as `COHO_TOKEN=`, counts as unset.
fn set(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn parse(arguments: &[String]) -> Result<(Vec<String>, Options), CodegenError> {
    let mut commands = Vec::new();
    let mut options = Options::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" => {
                options.insert("help", String::new());
            }
            "-y" | "--yes" => {
                options.insert("yes", String::new());
            }
            command if !command.starts_with('-') => commands.push(command.to_owned()),
            option => {
                let (flag, inline) = match option.split_once('=') {
                    Some((flag, value)) => (flag, Some(value.to_owned())),
                    None => (option, None),
                };
                let long = if flag == "-c" { "--config" } else { flag };
                let name = OPTIONS
                    .into_iter()
                    .find(|name| long.strip_prefix("--") == Some(name))
                    .ok_or_else(|| {
                        CodegenError::new(format!(
                            "Unknown option '{flag}'. See coho-codegen --help."
                        ))
                    })?;
                let value = inline
                    .or_else(|| arguments.next().cloned())
                    .ok_or_else(|| CodegenError::new(format!("{flag} needs a value")))?;
                options.insert(name, value);
            }
        }
    }
    Ok((commands, options))
}

/* THE TOKEN */
/* THE TOKEN */
/* THE TOKEN */

struct Described {
    account: Named,
    project: Named,
    role: String,
}

struct Named {
    id: String,
    name: Option<String>,
}

impl Named {
    fn shown(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }
}

/// Asks Coho at `url` which account and project `token` is for. A token names its own project,
/// so nothing else is needed to find them: no account or project ids to copy.
fn describe_token(url: &str, token: &str, http: &dyn Http) -> Result<Described, CodegenError> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(CodegenError::new(format!(
            "'{url}' is not a URL, such as https://api.coho.example"
        )));
    }
    if !token.starts_with(TOKEN_PREFIX) {
        return Err(CodegenError::new(format!(
            "A project token starts {TOKEN_PREFIX}. Create one with: coho token create --role \
             viewer"
        )));
    }
    let endpoint = format!("{}/api/v1/token", url.trim_end_matches('/'));
    let answer = ask(http, &endpoint, token, None, url)?;
    if answer.is_success() {
        let body: Value = serde_json::from_str(&answer.body).unwrap_or_default();
        let named = |key: &str| {
            Some(Named {
                id: body[key]["id"].as_str()?.to_owned(),
                name: body[key]["name"].as_str().map(str::to_owned),
            })
        };
        let described = named("account").zip(named("project"));
        return described
            .zip(body["token"]["role"].as_str())
            .map(|((account, project), role)| Described {
                account,
                project,
                role: role.to_owned(),
            })
            .ok_or_else(|| {
                CodegenError::new("Coho's description of the token is not what this tool reads")
            });
    }
    let hint = match answer.status {
        401 => " Check that it is a current project token, not revoked or expired.",
        403 => " The account is suspended or closed.",
        404 => " Check the URL: it is Coho's, as `coho status` shows it, not delivery's.",
        _ => "",
    };
    let said = failure(&answer, "Asking Coho about the token");
    let said = said.replace(
        " Check COHO_TOKEN: it needs read access to the project.",
        "",
    );
    Err(CodegenError::new(format!(
        "Coho refused the token. {said}{hint}"
    )))
}
