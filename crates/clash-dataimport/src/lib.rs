//! Data import tools: catalog and rules building from game data, account
//! utilities, and battle-log decoding/fetching (keyless sources only).
//! The simulation itself lives in clash-engine.

pub mod account;
pub mod battlelog;
pub mod catalog;

/// `clash dataimport <account|catalog|battlelog> ...`
pub fn cli(args: &[String]) -> Result<(), String> {
    let rest = args.get(1..).unwrap_or(&[]);
    match args.first().map(String::as_str) {
        Some("account") => account::cli(rest),
        Some("catalog") => catalog::cli(rest),
        Some("battlelog") => battlelog::cli(rest),
        _ => Err("usage: clash dataimport <account|catalog|battlelog> ...".to_owned()),
    }
}
