//! Schedule downloader: port of `updatesked.py`, run on a worker thread with
//! progress lines sent back over a channel.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

const BASE_URL: &str = "http://eibispace.de/dx";
const MAX_DOWNLOAD_BYTES: u64 = 10 * 1024 * 1024;

pub static PERIOD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ab]\d{2}$").unwrap());

pub enum Msg {
    Line(String),
    Error(String),
    /// Finished; `true` if every file was fetched.
    Done(bool),
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let resp = ureq::get(url).call().map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    resp.into_body()
        .into_reader()
        .take(MAX_DOWNLOAD_BYTES)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

/// ISO-8859-1 → UTF-8: every byte is its own code point.
fn latin1_to_utf8(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

pub fn run(period: &str, dir: &Path, tx: &Sender<Msg>) {
    let say = |s: String| {
        let _ = tx.send(Msg::Line(s));
    };
    let err = |s: String| {
        let _ = tx.send(Msg::Error(s));
    };
    if !PERIOD_RE.is_match(period) {
        err(format!("Invalid period '{period}'. Use format: a25, b25, a26, …"));
        let _ = tx.send(Msg::Done(false));
        return;
    }
    let _ = fs::create_dir_all(dir);
    say(format!("Updating schedule {period} → {}", dir.display()));

    let files = [
        (format!("sked-{period}.csv"), "sked-current.csv"),
        (format!("freq-{period}.txt"), "freq-current.dat"),
        (format!("bc-{period}.txt"), "bc-current.dat"),
        ("README.TXT".to_string(), "README-current.TXT"),
    ];
    let mut ok = true;
    for (src, dst) in &files {
        say(format!("Downloading {src}…"));
        match fetch(&format!("{BASE_URL}/{src}")) {
            Ok(bytes) => {
                let _ = fs::write(dir.join(src), &bytes);
                if let Err(e) = fs::write(dir.join(dst), latin1_to_utf8(&bytes)) {
                    err(format!("Error writing {dst}: {e}"));
                    ok = false;
                }
            }
            Err(e) => {
                err(format!("Error fetching {src}: {e}"));
                ok = false;
            }
        }
    }

    match extract_transmitter_sites(&dir.join("README-current.TXT"), &dir.join("transmitter-sites.json")) {
        Ok(n) => say(format!("Extracted {n} transmitter sites")),
        Err(e) => {
            err(format!("Error extracting transmitter sites: {e}"));
            ok = false;
        }
    }
    let _ = tx.send(Msg::Done(ok));
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SiteOut {
    pub country: String,
    pub site_code: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

static DMS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^(\d+)([NSEW])(\d+)(?:'(\d+)(?:")?)?"#).unwrap());
static COORD_PAIR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(\d+[NS]\d+(?:'\d+"?)?)\s*-\s*(\d+[EW]\d+(?:'\d+"?)?)"#).unwrap()
});
static COUNTRY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^   ([A-Z][A-Za-z0-9 ]{0,4}):\s*(.*)").unwrap());
static CONT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^        \s*(.*)").unwrap());
static SITE_CODE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([a-zA-Z0-9]+)-(.*)$").unwrap());
static EXCEPT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+except:\s*$").unwrap());
static AND_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+and\s+").unwrap());

/// `34N32` or `26S07'40"` → decimal degrees, rounded to 4 places.
pub fn parse_dms(s: &str) -> Option<f64> {
    let m = DMS_RE.captures(s)?;
    let deg: f64 = m[1].parse().ok()?;
    let min: f64 = m[3].parse().ok()?;
    let sec: f64 = m.get(4).map_or(Some(0.0), |x| x.as_str().parse().ok())?;
    let mut d = deg + min / 60.0 + sec / 3600.0;
    if matches!(&m[2], "S" | "W") {
        d = -d;
    }
    Some((d * 10_000.0).round() / 10_000.0)
}

fn push_site(sites: &mut Vec<SiteOut>, country: &str, code: &str, name: &str, cm: &regex::Captures) {
    if let (Some(lat), Some(lon)) = (parse_dms(&cm[1]), parse_dms(&cm[2])) {
        sites.push(SiteOut {
            country: country.into(),
            site_code: code.into(),
            name: name.trim().into(),
            lat,
            lon,
        });
    }
}

fn parse_site_entry(sites: &mut Vec<SiteOut>, country: &str, text: &str) {
    let text = EXCEPT_RE.replace(text, "");
    if !COORD_PAIR_RE.is_match(&text) {
        return;
    }
    let (code, rest) = match SITE_CODE_RE.captures(&text) {
        Some(m) => (m[1].to_string(), m[2].to_string()),
        None => (String::new(), text.to_string()),
    };
    let matches: Vec<_> = COORD_PAIR_RE.captures_iter(&rest).collect();
    if matches.is_empty() {
        return;
    }
    if matches.len() > 1 && rest.contains(" and ") {
        for part in AND_RE.split(&rest) {
            if let Some(cm) = COORD_PAIR_RE.captures(part) {
                let name = &part[..cm.get(0).unwrap().start()];
                push_site(sites, country, &code, name, &cm);
            }
        }
    } else {
        let cm = &matches[0];
        let name = &rest[..cm.get(0).unwrap().start()];
        push_site(sites, country, &code, name, cm);
    }
}

/// Parse README section IV into `transmitter-sites.json`. Returns the count.
pub fn extract_transmitter_sites(readme: &Path, out: &Path) -> Result<usize, String> {
    let bytes = fs::read(readme).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.contains("IV)") && l.contains("ransmitter"))
        .ok_or("could not find transmitter site section in README")?;

    let mut sites = Vec::new();
    let mut country: Option<String> = None;
    for line in &lines[start..] {
        let line = line.trim_end();
        if let Some(m) = COUNTRY_RE.captures(line) {
            let c = m[1].trim().to_string();
            let rest = m[2].trim();
            if !rest.is_empty() {
                parse_site_entry(&mut sites, &c, rest);
            }
            country = Some(c);
            continue;
        }
        if let (Some(c), Some(m)) = (&country, CONT_RE.captures(line)) {
            let rest = m[1].trim();
            if !rest.is_empty() {
                parse_site_entry(&mut sites, c, rest);
            }
        }
    }
    let json = serde_json::to_string_pretty(&sites).map_err(|e| e.to_string())?;
    fs::write(out, json).map_err(|e| e.to_string())?;
    Ok(sites.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dms() {
        assert_eq!(parse_dms("34N32"), Some(34.5333));
        assert_eq!(parse_dms("26S07'40\""), Some(-26.1278));
        assert_eq!(parse_dms("69W20"), Some(-69.3333));
        assert_eq!(parse_dms("xx"), None);
    }

    #[test]
    fn periods() {
        assert!(PERIOD_RE.is_match("b25"));
        assert!(!PERIOD_RE.is_match("c25"));
        assert!(!PERIOD_RE.is_match("b2025"));
    }

    /// The Rust extractor must reproduce the bundled JSON (made by the Python
    /// tool) from the bundled README.
    #[test]
    fn extractor_matches_python_output() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        let out = std::env::temp_dir().join(format!("swlsched-x-{}.json", std::process::id()));
        extract_transmitter_sites(&root.join("README-current.TXT"), &out).unwrap();
        let ours: serde_json::Value = serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap();
        let _ = fs::remove_file(&out);
        let theirs: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(root.join("transmitter-sites.json")).unwrap()).unwrap();
        assert_eq!(ours, theirs);
    }

    /// Hits eibispace.de: `cargo test -- --ignored live_update`.
    #[test]
    #[ignore]
    fn live_update() {
        let dir = std::env::temp_dir().join(format!("swlsched-live-{}", std::process::id()));
        let (tx, rx) = std::sync::mpsc::channel();
        run("b26", &dir, &tx);
        let mut ok = false;
        for m in rx.try_iter() {
            match m {
                Msg::Line(s) | Msg::Error(s) => eprintln!("{s}"),
                Msg::Done(d) => ok = d,
            }
        }
        let rows = crate::data::load_schedule(&dir.join("sked-current.csv"));
        let sites = crate::data::Sites::load(&dir.join("transmitter-sites.json"));
        eprintln!("{} rows, {} sites", rows.len(), sites.len());
        let _ = fs::remove_dir_all(&dir);
        assert!(ok && rows.len() > 1000 && sites.len() > 500);
    }
}
