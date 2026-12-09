//! XDG locations for config and schedule data, seeded on first run.
//!
//! Config:  `$XDG_CONFIG_HOME/swlsched/swlconfig.conf`
//! Data:    `$XDG_DATA_HOME/swlsched/`
//!
//! On first run the config is copied from the Python tool's
//! `~/.config/eibi-swl/swlconfig.conf` when present (so QTHs, radio and log
//! settings carry over), else from the bundled sample. Schedule data is copied
//! from `~/.local/share/eibi-swl/` when present, else from the copy compiled
//! into the binary.

use std::fs;
use std::path::{Path, PathBuf};

const SAMPLE_CONF: &str = include_str!("../data/swlconfig.conf.sample");

/// Files the app reads from the data dir, with the bundled fallback for each.
const BUNDLED_DATA: &[(&str, &[u8])] = &[
    ("sked-current.csv", include_bytes!("../data/sked-current.csv")),
    ("README-current.TXT", include_bytes!("../data/README-current.TXT")),
    ("transmitter-sites.json", include_bytes!("../data/transmitter-sites.json")),
];

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => home().join(fallback),
    }
}

pub fn runtime_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })),
    }
}

pub fn config_file() -> PathBuf {
    let dir = xdg("XDG_CONFIG_HOME", ".config").join("swlsched");
    let file = dir.join("swlconfig.conf");
    if !file.is_file() {
        let _ = fs::create_dir_all(&dir);
        let legacy = xdg("XDG_CONFIG_HOME", ".config").join("eibi-swl/swlconfig.conf");
        if fs::copy(&legacy, &file).is_err() {
            let _ = fs::write(&file, SAMPLE_CONF);
        }
    }
    file
}

pub fn data_dir() -> PathBuf {
    let base = xdg("XDG_DATA_HOME", ".local/share");
    let dir = base.join("swlsched");
    let legacy = base.join("eibi-swl");
    let _ = fs::create_dir_all(&dir);
    for (name, bytes) in BUNDLED_DATA {
        let dst = dir.join(name);
        if dst.exists() {
            continue;
        }
        if fs::copy(legacy.join(name), &dst).is_err() {
            let _ = fs::write(&dst, bytes);
        }
    }
    dir
}

pub fn sked_csv(dir: &Path) -> PathBuf {
    dir.join("sked-current.csv")
}
pub fn readme(dir: &Path) -> PathBuf {
    dir.join("README-current.TXT")
}
pub fn sites_json(dir: &Path) -> PathBuf {
    dir.join("transmitter-sites.json")
}

/// Expand a leading `~/`.
pub fn expand_tilde(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(p),
    }
}
