//! Command dispatch for Clash Lab (`clash` CLI) powered by `clap`.

#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand};

pub use clash_basesearch as basesearch;
pub use clash_data::catalog::Catalog;
pub use clash_engine::*;
pub use clash_plans::{armies, compile};
pub use clash_scoring::{scoring, scouting};

pub mod jobs;
pub mod lab_cli;
pub mod layout_cli;
pub mod layout_rules;
pub mod th17_cli;

#[derive(Parser, Debug)]
#[command(
    name = "clash",
    about = "Clash Lab — Deterministic Clash of Clans Simulator & Base/Army Architect"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// TH17 base generation, mutation, evaluation, probing, auditing, and polishing
    Th17 {
        #[command(subcommand)]
        cmd: th17_cli::Th17Cmd,
    },
    /// Co-evolution & Quality-Diversity Lab (generate-bases, evolve-armies, matrix)
    Lab {
        #[command(subcommand)]
        cmd: lab_cli::LabCmd,
    },
    /// Validate and inspect base layouts (import-rules|check|roundtrip)
    Layout {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<PathBuf>,
    },
    /// Import static game catalog data
    Dataimport {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run deterministic battle jobs from JSONL
    Jobs {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<PathBuf>,
    },
    /// Benchmark battle runner throughput
    #[command(name = "bench-runner")]
    BenchRunner {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<PathBuf>,
    },
    /// Emit a single deterministic battle trace
    #[command(name = "trace-job")]
    TraceJob {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<PathBuf>,
    },
}

pub fn default_catalog_path() -> PathBuf {
    for var in ["CLASH_CATALOG", "BASELAB_CATALOG"] {
        if let Some(p) = std::env::var_os(var) {
            if !p.is_empty() {
                return PathBuf::from(p);
            }
        }
    }
    PathBuf::from("data/generated/catalog.json")
}

pub fn load_default_catalog() -> Result<(Arc<Catalog>, PathBuf), String> {
    let path = default_catalog_path();
    let catalog = Arc::new(
        Catalog::load(&path)
            .map_err(|e| format!("failed to load catalog {}: {e}", path.display()))?,
    );
    Ok((catalog, path))
}

pub fn run(arguments: Vec<OsString>) -> Result<(), String> {
    let argv = std::iter::once(OsString::from("clash")).chain(arguments);
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(err) => {
            if err.use_stderr() {
                return Err(err.to_string());
            }
            print!("{err}");
            return Ok(());
        }
    };
    match cli.command {
        Command::Th17 { cmd } => th17_cli::run_cmd(cmd),
        Command::Lab { cmd } => lab_cli::run_cmd(cmd),
        Command::Layout { args } => {
            let (catalog, catalog_path) = load_default_catalog()?;
            layout_cli::command(&args, catalog, &catalog_path)
        }
        Command::Dataimport { args } => clash_dataimport::cli(&args),
        Command::Jobs { args } => {
            let (catalog, _) = load_default_catalog()?;
            jobs::command("jobs", &args, catalog)
        }
        Command::BenchRunner { args } => {
            let (catalog, _) = load_default_catalog()?;
            jobs::command("bench-runner", &args, catalog)
        }
        Command::TraceJob { args } => {
            let (catalog, _) = load_default_catalog()?;
            jobs::command("trace-job", &args, catalog)
        }
    }
}

pub fn entry(arguments: Vec<OsString>) -> ExitCode {
    match run(arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}
