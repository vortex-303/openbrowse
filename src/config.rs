//! OpenBrowse configuration.
//!
//! Every setting is an `OPENBROWSE_*` environment variable. The legacy `PARITY_*`
//! spelling is still accepted as a fallback so the engine can be shared with Parity
//! without duplicating configuration.

use std::path::PathBuf;

/// Read `OPENBROWSE_<name>`, falling back to `PARITY_<name>`.
pub fn var(name: &str) -> Option<String> {
    let primary = format!("OPENBROWSE_{name}");
    if let Ok(value) = std::env::var(&primary) {
        if !value.is_empty() {
            return Some(value);
        }
    }
    std::env::var(format!("PARITY_{name}"))
        .ok()
        .filter(|v| !v.is_empty())
}

/// True when an OpenBrowse/legacy boolean variable is set to something other than 0/false/off.
pub fn flag(name: &str, default: bool) -> bool {
    match var(name) {
        Some(value) => !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        None => default,
    }
}

/// `OPENBROWSE_CONFIG_DIR` → `PARITY_CONFIG_DIR` → `~/.openbrowse`.
pub fn config_dir() -> PathBuf {
    var("CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".openbrowse")))
        .unwrap_or_else(|| PathBuf::from(".openbrowse"))
}

/// `OPENBROWSE_OUTPUT_DIR` → `PARITY_OUTPUT_DIR` → `<config>/browser`.
/// Every agent artifact (screenshots, comparisons, recordings, activity journal) lives here.
pub fn artifacts_dir() -> PathBuf {
    var("OUTPUT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| config_dir().join("browser"))
}
