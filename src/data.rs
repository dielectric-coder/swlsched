//! Loading the EiBi schedule and its lookup tables.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use regex::Regex;
use serde::Deserialize;

const COUNTRY_CODES: &str = include_str!("../data/countrycode.dat");
const TARGET_CODES: &str = include_str!("../data/targetcode");

#[derive(Debug, Clone)]
pub struct SkedRow {
    pub freq: String,
    pub time: String,
    pub days: String,
    pub itu: String,
    pub station: String,
    pub lng: String,
    pub target: String,
    pub site_code: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Site {
    pub country: String,
    pub site_code: String,
    #[serde(default)]
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// Resolved transmitter site for one schedule row.
#[derive(Debug, Clone)]
pub struct SiteInfo {
    pub name: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Default)]
pub struct Sites {
    by_key: HashMap<(String, String), Site>,
    /// First site per country, in file order — the last-resort fallback.
    first_by_country: HashMap<String, Site>,
}

impl Sites {
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    pub fn load(path: &Path) -> Self {
        let list: Vec<Site> = fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut s = Sites::default();
        for site in list {
            s.first_by_country.entry(site.country.clone()).or_insert_with(|| site.clone());
            s.by_key.insert((site.country.clone(), site.site_code.clone()), site);
        }
        s
    }

    /// Port of `resolve_site_info`: a site code of `/CCC` or `/CCC-x` means
    /// the transmitter is in another country.
    pub fn resolve(&self, row: &SkedRow) -> Option<SiteInfo> {
        let mut country = row.itu.as_str();
        let mut code = row.site_code.as_str();
        if let Some(part) = code.strip_prefix('/') {
            match part.split_once('-') {
                Some((c, s)) => (country, code) = (c, s),
                None => (country, code) = (part, ""),
            }
        }
        let hit = self
            .by_key
            .get(&(country.to_string(), code.to_string()))
            .or_else(|| self.by_key.get(&(country.to_string(), String::new())))
            .or_else(|| self.first_by_country.get(country))?;
        Some(SiteInfo { name: hit.name.clone(), country: country.to_string(), lat: hit.lat, lon: hit.lon })
    }
}

/// A frequency query matches exactly, or numerically (`9420` = `9420.0`).
pub fn freq_matches(query: &str, freq: &str) -> bool {
    query == freq
        || matches!((query.parse::<f64>(), freq.parse::<f64>()), (Ok(a), Ok(b)) if (a - b).abs() < 1e-6)
}

/// Semicolon-separated EiBi CSV (no quoting in practice). Header skipped.
pub fn load_schedule(path: &Path) -> Vec<SkedRow> {
    let Ok(bytes) = fs::read(path) else { return Vec::new() };
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split(';').map(str::trim).collect();
            if f.len() < 7 {
                return None;
            }
            Some(SkedRow {
                freq: f[0].into(),
                time: f[1].into(),
                days: f[2].into(),
                itu: f[3].into(),
                station: f[4].into(),
                lng: f[5].into(),
                target: f[6].into(),
                site_code: f.get(7).copied().unwrap_or("").into(),
            })
        })
        .collect()
}

pub fn country_names() -> HashMap<String, String> {
    COUNTRY_CODES
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            let (code, name) = l.split_once(char::is_whitespace)?;
            Some((code.to_string(), name.trim().to_string()))
        })
        .collect()
}

pub struct Targets {
    names: HashMap<String, String>,
    /// Single-letter directional prefixes: `C` → `Central`.
    prefixes: HashMap<char, String>,
    /// Two-letter base regions: `Af` → `Africa`.
    regions: HashMap<String, String>,
}

impl Targets {
    pub fn load() -> Self {
        let mut t = Targets { names: HashMap::new(), prefixes: HashMap::new(), regions: HashMap::new() };
        for line in TARGET_CODES.lines() {
            let Some((code, name)) = line.trim().split_once(" - ") else { continue };
            let (code, name) = (code.trim(), name.trim());
            if code.ends_with("..") {
                if let Some(c) = code.chars().next() {
                    t.prefixes.insert(c, name.trim_end_matches([' ', '.']).to_string());
                }
            } else {
                t.names.insert(code.into(), name.into());
                let cs: Vec<char> = code.chars().collect();
                if cs.len() == 2 && cs[0].is_uppercase() && cs[1].is_lowercase() {
                    t.regions.insert(code.into(), name.into());
                }
            }
        }
        t
    }

    /// Port of `resolve_target_name`.
    pub fn resolve(&self, code: &str, countries: &HashMap<String, String>) -> String {
        if code.is_empty() {
            return String::new();
        }
        if let Some(n) = self.names.get(code) {
            return n.clone();
        }
        let mut chars = code.chars();
        if code.chars().count() >= 3
            && let Some(first) = chars.next()
            && let Some(prefix) = self.prefixes.get(&first)
            && let Some(region) = self.regions.get(chars.as_str())
        {
            let region = region.split('(').next().unwrap_or("").trim();
            return format!("{prefix} {region}");
        }
        countries.get(code).cloned().unwrap_or_else(|| code.to_string())
    }
}

/// Language codes from README section I. Port of `load_language_names`.
pub fn language_names(readme: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(bytes) = fs::read(readme) else { return out };
    let text = String::from_utf8_lossy(&bytes);
    let name_re = Regex::new(r"^([^(:\[]+)").unwrap();
    let mut in_section = false;
    for line in text.lines() {
        let s = line.trim();
        if s.starts_with("I) Language codes") || s.starts_with("I)   Language codes") {
            in_section = true;
            continue;
        }
        if s.starts_with("II) Country codes") {
            break;
        }
        if !in_section
            || s.is_empty()
            || s.starts_with("Numbers")
            || s.starts_with("On the right")
            || s.starts_with("For more")
        {
            continue;
        }
        let Some((code, rest)) = s.split_once(char::is_whitespace) else { continue };
        if let Some(m) = name_re.captures(rest.trim_start()) {
            let name = m[1].trim().trim_end_matches('/').trim();
            if !name.is_empty() {
                out.insert(code.to_string(), name.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_compound() {
        let t = Targets::load();
        let c = country_names();
        assert_eq!(t.resolve("Af", &c), "Africa");
        assert_eq!(t.resolve("CAf", &c), "Central Africa");
        assert_eq!(c.get("AFG").map(String::as_str), Some("Afghanistan"));
    }

    #[test]
    fn site_resolution() {
        let json = r#"[{"country":"D","site_code":"n","name":"Nauen","lat":52.6,"lon":12.9},
                      {"country":"G","site_code":"","name":"UK","lat":51.0,"lon":-1.0}]"#;
        let p = std::env::temp_dir().join(format!("swlsched-sites-{}.json", std::process::id()));
        fs::write(&p, json).unwrap();
        let s = Sites::load(&p);
        let _ = fs::remove_file(&p);
        let row = |itu: &str, sc: &str| SkedRow {
            freq: "1".into(), time: String::new(), days: String::new(), itu: itu.into(),
            station: String::new(), lng: String::new(), target: String::new(), site_code: sc.into(),
        };
        assert_eq!(s.resolve(&row("D", "n")).unwrap().name, "Nauen");
        assert_eq!(s.resolve(&row("USA", "/D-n")).unwrap().country, "D");
        assert_eq!(s.resolve(&row("G", "zz")).unwrap().name, "UK");
        assert_eq!(s.resolve(&row("D", "x")).unwrap().name, "Nauen");
        assert!(s.resolve(&row("XYZ", "")).is_none());
    }
}
