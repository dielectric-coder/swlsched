//! Minimal INI reader/writer for `swlconfig.conf`, compatible with the Python
//! tool's `configparser` usage: `[qth]`, `[qth:label]`, `[radio]`, `[logging]`.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Qth {
    pub lat: f64,
    pub lon: f64,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct Ini {
    /// Sections in file order: (name, [(key, value)]).
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

impl Ini {
    pub fn parse(text: &str) -> Self {
        let mut ini = Ini::default();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                ini.sections.push((name.trim().to_string(), Vec::new()));
                continue;
            }
            let Some((k, v)) = line.split_once('=').or_else(|| line.split_once(':')) else {
                continue;
            };
            if let Some((_, kvs)) = ini.sections.last_mut() {
                kvs.push((k.trim().to_lowercase(), v.trim().to_string()));
            }
        }
        ini
    }

    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.sections
            .iter()
            .filter(|(s, _)| s == section)
            .flat_map(|(_, kvs)| kvs.iter())
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Every `[qth]` / `[qth:label]` section with a valid lat/lon/name.
    pub fn qth_list(&self) -> Vec<Qth> {
        let mut out: Vec<Qth> = self
            .sections
            .iter()
            .filter(|(s, _)| s == "qth" || s.starts_with("qth:"))
            .filter_map(|(_, kvs)| {
                let get = |k: &str| kvs.iter().rev().find(|(kk, _)| kk == k).map(|(_, v)| v);
                Some(Qth {
                    lat: get("lat")?.parse().ok()?,
                    lon: get("lon")?.parse().ok()?,
                    name: get("name")?.clone(),
                })
            })
            .collect();
        if out.is_empty() {
            out.push(Qth { lat: 0.0, lon: 0.0, name: "Unknown QTH".into() });
        }
        out
    }
}

fn sanitize(v: &str) -> String {
    v.chars().filter(|c| !matches!(c, '\n' | '\r' | '[' | ']')).collect()
}

/// Replace (or append) one section in the config file, preserving the rest
/// of the file — comments included — verbatim. Port of `_save_config_section`.
pub fn save_section(path: &PathBuf, section: &str, kvs: &[(&str, String)]) -> std::io::Result<()> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();

    let header = format!("[{section}]");
    let start = lines.iter().position(|l| l.trim() == header);
    let mut block = vec![format!("{header}\n")];
    block.extend(kvs.iter().map(|(k, v)| format!("{k} = {}\n", sanitize(v))));

    match start {
        Some(i) => {
            let end = lines[i + 1..]
                .iter()
                .position(|l| {
                    let t = l.trim();
                    t.starts_with('[') && t.ends_with(']')
                })
                .map(|n| i + 1 + n)
                .unwrap_or(lines.len());
            block.push("\n".into());
            lines.splice(i..end, block);
        }
        None => {
            if lines.last().is_some_and(|l| !l.ends_with('\n')) {
                lines.push("\n".into());
            }
            lines.push("\n".into());
            lines.extend(block);
        }
    }
    fs::write(path, lines.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "[qth]\nlat = 45.5\nlon = -73.5\nname = Montreal, QC\n\n\
        # comment\n[qth:cottage]\nlat = 46\nlon = -74\nname = Cottage\n\n[radio]\nhost = rig\nport = 4533\n";

    #[test]
    fn parses_qths_and_radio() {
        let ini = Ini::parse(SAMPLE);
        let q = ini.qth_list();
        assert_eq!(q.len(), 2);
        assert_eq!(q[1].name, "Cottage");
        assert_eq!(ini.get("radio", "port"), Some("4533"));
    }

    #[test]
    fn save_replaces_section_keeps_rest() {
        let dir = std::env::temp_dir().join(format!("swlsched-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("c.conf");
        fs::write(&p, SAMPLE).unwrap();
        save_section(&p, "radio", &[("host", "localhost".into()), ("port", "4532".into())]).unwrap();
        save_section(&p, "logging", &[("listener", "VE2[x]".into())]).unwrap();
        let ini = Ini::load(&p);
        assert_eq!(ini.get("radio", "host"), Some("localhost"));
        assert_eq!(ini.get("logging", "listener"), Some("VE2x"));
        assert!(fs::read_to_string(&p).unwrap().contains("# comment"));
        assert_eq!(ini.qth_list().len(), 2);
        let _ = fs::remove_dir_all(dir);
    }
}
