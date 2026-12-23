//! `coho-codegen`: Rust types for a [Coho CMS](https://coho-cms.com) project's content types,
//! and a typed client that reads them with `coho-delivery`.
//!
//! This is a command-line tool: `cargo install coho-codegen`, then `coho-codegen --help`. Its
//! parts are public so a build tool can call them; their shape may change between releases.

pub mod cli;
mod config;
mod dotenv;
mod error;
mod files;
mod generator;
mod model;
mod names;

pub use config::Config;
pub use error::CodegenError;
pub use files::{Answer, Http, UreqHttp, drift, write};
pub use generator::{GENERATED_MARK, Generated, GeneratedFile, generate};
pub use model::parse as parse_model;
