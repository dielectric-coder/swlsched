//! Terminal subcommands, the equivalents of the Python tool's `checksked` and
//! `updatesked`:
//!
//! - `swlsched check <kHz>`: every broadcast on a frequency, ON AIR rows in green
//! - `swlsched update <season>`: download an EiBi season into the data dir
//!
//! Colour is used only when stdout is a terminal and `NO_COLOR` is unset.

use std::io::IsTerminal;
use std::process::ExitCode;

use chrono::{Timelike, Utc};

use crate::{data, paths, sked, update};

struct Style {
    on: bool,
}

impl Style {
    fn detect() -> Self {
        Style { on: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() }
    }
    fn paint(&self, code: &str, s: &str) -> String {
        if self.on { format!("\x1b[{code}m{s}\x1b[0m") } else { s.to_string() }
    }
}

const BOLD: &str = "1";
const BOLD_GREEN: &str = "1;32";
const CYAN: &str = "36";
const YELLOW: &str = "33";
const RED: &str = "31";

/// Write to stdout, ignoring errors: a closed pipe (`| head`) is not a failure.
fn flush(s: &str) {
    use std::io::Write;
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(s.as_bytes()).and_then(|_| o.flush());
}

fn width(s: &str) -> usize {
    s.chars().count()
}

fn truncate(s: &str, max: usize) -> String {
    if width(s) <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

fn pad(s: &str, w: usize, right: bool) -> String {
    let fill = " ".repeat(w.saturating_sub(width(s)));
    if right { format!("{fill}{s}") } else { format!("{s}{fill}") }
}

/// The rows `check` prints for `freq` at UTC `now` (HHMM), in file order:
/// (cells, on_air). Pure so it can be tested.
pub fn check_rows(schedule: &[data::SkedRow], freq: &str, now: u32) -> Vec<([String; 9], bool)> {
    schedule
        .iter()
        .filter(|r| data::freq_matches(freq, &r.freq))
        .map(|r| {
            let on = sked::compute_on_air(&r.time, now);
            let site = if r.site_code.is_empty() { format!("/{}", r.itu) } else { r.site_code.clone() };
            let status = if on.active { on.status.clone() } else { String::new() };
            (
                [
                    r.freq.clone(),
                    r.time.clone(),
                    r.itu.clone(),
                    site,
                    truncate(&r.station, 20),
                    r.lng.clone(),
                    r.target.clone(),
                    on.duration.clone(),
                    status,
                ],
                on.active,
            )
        })
        .collect()
}

pub fn check(args: &[String]) -> ExitCode {
    let st = Style::detect();
    let mut out = String::new();
    macro_rules! emit {
        () => { out.push('\n') };
        ($($a:tt)*) => {{ out.push_str(&format!($($a)*)); out.push('\n'); }};
    }
    let Some(freq) = args.first().map(|s| s.trim()) else {
        eprintln!("{}", st.paint(RED, "Usage: swlsched check <frequency_in_kHz>"));
        return ExitCode::from(1);
    };
    let csv = paths::sked_csv(&paths::data_dir());
    let schedule = data::load_schedule(&csv);
    if schedule.is_empty() {
        eprintln!("{}", st.paint(RED, &format!("Error: no schedule in {}", csv.display())));
        return ExitCode::from(1);
    }

    let utc = Utc::now();
    let rows = check_rows(&schedule, freq, utc.hour() * 100 + utc.minute());

    const HEAD: [&str; 9] = ["kHz", "UTC", "Pays", "Site", "Station", "Lng", "Cible", "Dur.", "Status"];
    const RIGHT: [bool; 9] = [true, false, false, false, false, false, false, true, false];
    let mut w: [usize; 9] = HEAD.map(width);
    for (cells, _) in &rows {
        for (i, c) in cells.iter().enumerate() {
            w[i] = w[i].max(width(c));
        }
    }
    const GAP: &str = "   ";
    let table_w = w.iter().sum::<usize>() + GAP.len() * (w.len() - 1);

    // Header panel.
    let title = " SWL Schedule Check ";
    let body = format!(" {freq} kHz  —  {} UTC", utc.format("%H:%M"));
    let inner = table_w.max(width(&body) + 2).max(width(title) + 4);
    emit!("{}", st.paint(CYAN, &format!("╭─{title}{}╮", "─".repeat(inner - width(title) - 1))));
    emit!(
        "{}{}{}",
        st.paint(CYAN, "│"),
        st.paint(BOLD, &pad(&body, inner, false)),
        st.paint(CYAN, "│")
    );
    emit!("{}", st.paint(CYAN, &format!("╰{}╯", "─".repeat(inner))));

    let line = |cells: &[String]| {
        cells.iter().enumerate().map(|(i, c)| pad(c, w[i], RIGHT[i])).collect::<Vec<_>>().join(GAP)
    };
    emit!();
    emit!("{}", st.paint(BOLD, &line(&HEAD.map(String::from))));
    emit!("{}", "━".repeat(table_w));
    for (cells, active) in &rows {
        let l = line(cells);
        emit!("{}", if *active { st.paint(BOLD_GREEN, &l) } else { l });
    }

    if !rows.iter().any(|(_, a)| *a) {
        emit!();
        emit!("{}", st.paint(YELLOW, "Aucune station n'émet actuellement sur cette fréquence."));
    }
    flush(&out);
    ExitCode::SUCCESS
}

pub fn update(args: &[String]) -> ExitCode {
    let st = Style::detect();
    let Some(period) = args.first().map(|s| s.trim().to_lowercase()) else {
        eprintln!("{}", st.paint(RED, "Usage: swlsched update <season>   (e.g. a26, b26)"));
        return ExitCode::from(1);
    };
    let dir = paths::data_dir();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || update::run(&period, &dir, &tx));
    let mut ok = false;
    for msg in rx {
        match msg {
            update::Msg::Line(s) => flush(&format!("{s}\n")),
            update::Msg::Error(s) => eprintln!("{}", st.paint(RED, &s)),
            update::Msg::Done(d) => ok = d,
        }
    }
    let _ = worker.join();
    if ok {
        flush(&format!("\n{}\n", st.paint(BOLD_GREEN, "✓ All done!")));
        ExitCode::SUCCESS
    } else {
        eprintln!("\n{}", st.paint(RED, "Update finished with errors."));
        ExitCode::from(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_rows_match_python() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        let sched = data::load_schedule(&root.join("sked-current.csv"));
        let rows = check_rows(&sched, "9420", 1300);
        assert!(!rows.is_empty());
        for (cells, active) in &rows {
            assert_eq!(cells[0], "9420");
            assert!(width(&cells[4]) <= 20);
            // Status shown only for ON AIR rows, as in checksked.py.
            assert_eq!(cells[8].is_empty(), !active);
            assert!(!cells[3].is_empty());
        }
        assert!(check_rows(&sched, "9420.0", 1300).len() == rows.len());
        assert!(check_rows(&sched, "1", 1300).is_empty());
    }

    #[test]
    fn helpers() {
        assert_eq!(truncate("China National Radio 13", 10), "China Nat…");
        assert_eq!(truncate("BBC", 10), "BBC");
        assert_eq!(pad("ab", 4, true), "  ab");
        assert_eq!(pad("◄ x", 5, false), "◄ x  ");
    }
}
