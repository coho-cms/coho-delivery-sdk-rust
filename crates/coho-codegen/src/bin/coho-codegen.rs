//! The `coho-codegen` command.

use std::{
    env,
    io::{self, BufRead, IsTerminal, Write},
    process::ExitCode,
};

use coho_codegen::{UreqHttp, cli::Cli};

fn main() -> ExitCode {
    let directory = match env::current_dir() {
        Ok(directory) => directory,
        Err(error) => {
            eprintln!("error: cannot read the current directory: {error}");
            return ExitCode::FAILURE;
        }
    };
    let ask = |question: &str, fallback: &str| {
        let hint = if fallback.is_empty() {
            String::new()
        } else {
            format!(" [{fallback}]")
        };
        print!("{question}{hint}: ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().lock().read_line(&mut line);
        match line.trim() {
            "" => fallback.to_owned(),
            answer => answer.to_owned(),
        }
    };
    let ask_secret = |question: &str| {
        rpassword::prompt_password(format!("{question}: "))
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    let cli = Cli {
        directory,
        environ: &|name| env::var(name).ok(),
        out: &|line| println!("{line}"),
        err: &|line| eprintln!("{line}"),
        http: &UreqHttp::default(),
        ask: terminal.then_some(&ask),
        ask_secret: terminal.then_some(&ask_secret),
    };
    let arguments: Vec<String> = env::args().skip(1).collect();
    if cli.run(&arguments) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
