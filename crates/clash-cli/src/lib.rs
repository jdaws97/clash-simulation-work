//! Command dispatch for the Clash-Lab v3 TH17 War/CWL Base Architect CLI.

#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

pub use clash_basesearch as basesearch;
pub use clash_data::catalog::Catalog;
pub use clash_engine::*;
pub use clash_plans::{armies, compile};
pub use clash_scoring::{scoring, scouting};

pub mod base_dossier;
pub mod jobs;
pub mod layout_cli;
pub mod layout_rules;
pub mod replay_html;
pub mod th17_cli;

fn text_arguments(arguments: Vec<OsString>) -> Result<Vec<String>, String> {
    arguments
        .into_iter()
        .map(|argument| {
            argument
                .into_string()
                .map_err(|_| "tool arguments must be valid UTF-8".to_owned())
        })
        .collect()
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

pub fn run(mut arguments: Vec<OsString>) -> Result<(), String> {
    let command = arguments.first().and_then(|value| value.to_str());
    match command {
        Some("--help" | "-h" | "help") | None => {
            println!(concat!(
                "Clash Lab v3 — Competitive TH17 War/CWL Base Architect & Red-Team Simulator\n\n",
                "Core Commands:\n",
                "  clash th17 <generate|mutate|batch-eval|audit|eval|dossier>\n",
                "  clash layout <admit|rules>            Validate and inspect base layouts\n",
                "  clash run|trace|jobs|bench-runner     Run deterministic battle simulations\n",
                "  clash dataimport <...>                Import static game catalog data\n",
            ));
            Ok(())
        }
        Some("th17") => {
            arguments.remove(0);
            th17_cli::run(&text_arguments(arguments)?)
        }
        Some("layout") => {
            arguments.remove(0);
            let paths: Vec<PathBuf> = arguments.into_iter().map(PathBuf::from).collect();
            let (catalog, catalog_path) = load_default_catalog()?;
            layout_cli::command(&paths, catalog, &catalog_path)
        }
        Some("dataimport") => {
            arguments.remove(0);
            clash_dataimport::cli(&text_arguments(arguments)?)
        }
        Some("run" | "trace" | "jobs" | "bench-runner" | "trace-job") => {
            let cmd = command.unwrap().to_owned();
            arguments.remove(0);
            let paths: Vec<PathBuf> = arguments.into_iter().map(PathBuf::from).collect();
            let (catalog, _) = load_default_catalog()?;
            jobs::command(&cmd, &paths, catalog)
        }
        Some(other) => Err(format!(
            "unknown command '{other}'; run `clash --help` for available commands"
        )),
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

pub fn main_exit() -> ExitCode {
    entry(std::env::args_os().skip(1).collect())
}
