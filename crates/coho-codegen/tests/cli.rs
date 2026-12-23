//! The command, against a stand-in for Coho.

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
};

use coho_codegen::{Answer, GENERATED_MARK, Http, cli::Cli};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const TOKEN: &str = "coho_pt_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn fixture() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    root.join("../../spec/type-model/fixtures/cli-next-blog.json")
}

/// Coho's two answers codegen asks for: a token's description, and a ref's type model.
#[derive(Default)]
struct Coho {
    asked: RefCell<Vec<Option<String>>>,
}

impl Http for Coho {
    fn get(&self, url: &str, token: &str, if_none_match: Option<&str>) -> Result<Answer, String> {
        self.asked
            .borrow_mut()
            .push(if_none_match.map(str::to_owned));
        let answer = |status: u16, body: Value| {
            Ok(Answer {
                status,
                body: body.to_string(),
            })
        };
        if token != TOKEN {
            let body = json!({"code": "UNAUTHENTICATED", "title": "Unauthenticated"});
            return answer(401, body);
        }
        match url.strip_prefix("https://coho.test") {
            Some("/api/v1/token") => answer(
                200,
                json!({
                    "account": {"id": "acct-1", "name": "Acme"},
                    "project": {"id": "proj-1", "name": "blog-sample"},
                    "token": {"id": "t1", "label": "lib", "role": "viewer"},
                }),
            ),
            Some("/api/v1/accounts/acct-1/projects/proj-1/refs/dev/type-model") => {
                let body = fs::read_to_string(fixture()).unwrap();
                let etag = format!("\"{:x}\"", Sha256::digest(&body));
                if if_none_match == Some(&etag) {
                    return Ok(Answer {
                        status: 304,
                        body: String::new(),
                    });
                }
                Ok(Answer { status: 200, body })
            }
            _ => answer(404, json!({"code": "NOT_FOUND", "title": "Not found"})),
        }
    }
}

struct Project {
    directory: TempDir,
    coho: Coho,
    environ: Option<String>,
}

impl Project {
    fn new() -> Self {
        let directory = TempDir::new().unwrap();
        let config = json!({"url": "https://coho.test", "ref": "dev", "outDir": "src/content"});
        fs::write(
            directory.path().join("coho.config.json"),
            config.to_string(),
        )
        .unwrap();
        let example = "# The token.\nCOHO_TOKEN=\nCOHO_REF=\n";
        fs::write(directory.path().join(".env.example"), example).unwrap();
        Self {
            directory,
            coho: Coho::default(),
            environ: None,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    /// Whether it worked, and everything it said.
    fn run(&self, arguments: &[&str]) -> (bool, String) {
        let said = RefCell::new(String::new());
        let say = |line: &str| {
            said.borrow_mut().push_str(line);
            said.borrow_mut().push('\n');
        };
        let cli = Cli {
            directory: self.directory.path().to_owned(),
            environ: &|name| self.environ.clone().filter(|_| name == "COHO_TOKEN"),
            out: &say,
            err: &say,
            http: &self.coho,
            ask: None,
            ask_secret: None,
        };
        let arguments: Vec<String> = arguments.iter().map(|each| (*each).to_owned()).collect();
        let worked = cli.run(&arguments);
        assert!(!said.borrow().contains(TOKEN));
        (worked, said.into_inner())
    }

    #[track_caller]
    fn works(&self, arguments: &[&str]) -> String {
        let (worked, said) = self.run(arguments);
        assert!(worked, "{said}");
        said
    }

    #[track_caller]
    fn fails(&self, arguments: &[&str]) -> String {
        let (worked, said) = self.run(arguments);
        assert!(!worked, "{said}");
        said
    }

    fn has_model(&self) {
        fs::copy(fixture(), self.path("coho-ir.json")).unwrap();
    }
}

#[test]
fn init_asks_coho_whose_token_it_is_and_writes_the_config_and_the_env() {
    let project = Project::new();
    let said = project.works(&["init", "--token", TOKEN]);
    assert!(
        said.contains("It reads blog-sample, in Acme, with the token in .env."),
        "{said}"
    );
    let config: Value = serde_json::from_str(&project.read("coho.config.json")).unwrap();
    assert_eq!(
        config,
        json!({
            "url": "https://coho.test", "ref": "dev", "outDir": "src/content",
            "account": "acct-1", "project": "proj-1",
        })
    );
    // The example's other lines are kept.
    assert_eq!(
        project.read(".env"),
        format!("# The token.\nCOHO_TOKEN={TOKEN}\nCOHO_REF=\n")
    );
    only_its_owner_reads(&project.path(".env"));
}

#[cfg(unix)]
fn only_its_owner_reads(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[cfg(not(unix))]
fn only_its_owner_reads(_: &Path) {}

#[test]
fn init_writes_nothing_when_coho_refuses_the_token() {
    let project = Project::new();
    let before = project.read("coho.config.json");
    let said = project.fails(&["init", "--token", "coho_pt_revoked", "--ref", "v2.0.0"]);
    assert!(
        said.starts_with(
            "error: Coho refused the token. Asking Coho about the token failed with 401 \
             (UNAUTHENTICATED: Unauthenticated)."
        ),
        "{said}"
    );
    assert_eq!(project.read("coho.config.json"), before);
    assert!(!project.path(".env").exists());
}

#[test]
fn pull_then_generate_then_check() {
    let project = Project::new();
    project.works(&["init", "--token", TOKEN]);

    // The token comes from the .env init wrote; nothing is in the environment.
    assert_eq!(
        project.works(&["pull"]),
        "Updated coho-ir.json from v1.0.0.\n"
    );
    assert_eq!(
        project.read("coho-ir.json"),
        fs::read_to_string(fixture()).unwrap()
    );
    // A second pull names what it has, and costs a 304.
    assert_eq!(project.works(&["pull"]), "coho-ir.json is up to date.\n");
    assert!(project.coho.asked.borrow().last().unwrap().is_some());

    project.fails(&["check"]);
    let said = project.works(&["generate"]);
    assert!(said.ends_with(" files to src/content.\n"), "{said}");
    assert!(
        project
            .read("src/content/blog_post.rs")
            .contains("pub struct BlogPost {")
    );
    project.works(&["check"]);

    // A change made by hand is drift.
    let tag = project.read("src/content/tag.rs") + "\n";
    fs::write(project.path("src/content/tag.rs"), tag).unwrap();
    let said = project.fails(&["check"]);
    assert!(
        said.contains("src/content: tag.rs differs from what the type model generates"),
        "{said}"
    );
}

#[test]
fn generate_removes_what_it_no_longer_generates_and_nothing_else() {
    let project = Project::new();
    project.has_model();
    fs::create_dir_all(project.path("src/content")).unwrap();
    let retired = format!("{GENERATED_MARK} An earlier run's.\n");
    fs::write(project.path("src/content/retired.rs"), retired).unwrap();
    fs::write(project.path("src/content/mine.rs"), "// Written by hand.\n").unwrap();

    project.works(&["generate"]);

    assert!(!project.path("src/content/retired.rs").exists());
    assert!(project.path("src/content/mine.rs").exists());
    // A file of your own beside the generated ones is not drift either.
    project.works(&["check"]);
}

#[test]
fn generate_never_replaces_a_file_it_did_not_write() {
    let project = Project::new();
    project.has_model();
    fs::create_dir_all(project.path("src/content")).unwrap();
    fs::write(project.path("src/content/mod.rs"), "// Mine.\n").unwrap();
    let said = project.fails(&["generate"]);
    assert!(said.contains("was not generated"), "{said}");
    assert_eq!(project.read("src/content/mod.rs"), "// Mine.\n");
}

#[test]
fn pull_needs_a_token() {
    let mut project = Project::new();
    project.environ = Some(" ".to_owned());
    let said = project.fails(&["pull"]);
    assert_eq!(
        said,
        "error: COHO_TOKEN is not set: pull needs a project token with read access\n"
    );
}

#[test]
fn an_unknown_option_or_command_is_named() {
    let project = Project::new();
    let said = project.fails(&["generate", "--fast"]);
    assert_eq!(
        said,
        "error: Unknown option '--fast'. See coho-codegen --help.\n"
    );
    assert!(
        project
            .fails(&["deploy"])
            .starts_with("Unknown command 'deploy'.")
    );
    project.works(&["--help"]);
}
