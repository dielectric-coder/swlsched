//! The dashboard: inputs strip, schedule table, detail and log-entry modals.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use chrono::{Timelike, Utc};
use eframe::egui::{
    self, Align, Color32, Key, Layout, Modifiers, RichText, Sense, Stroke, TextEdit, Ui, vec2,
};
use egui_extras::{Column, TableBuilder};

use crate::config::{self, Ini, Qth};
use crate::data::{self, SiteInfo, Sites, SkedRow, Targets};
use crate::ipc::{self, MapTarget};
use crate::sked::{self, OnAir, UNPARSEABLE};
use crate::theme::{self as t, caption, chip, mono};
use crate::{paths, update};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const HEADERS: [&str; 11] =
    ["kHz", "UTC", "ITU", "Site", "Station", "Lng", "Target", "Dur.", "Dist km", "Bearing", "Status"];

#[derive(Clone)]
struct Row {
    sked: SkedRow,
    on: OnAir,
    site: Option<SiteInfo>,
    dist: Option<f64>,
    brg: Option<f64>,
    /// Neighbour inserted by zoom.
    zoom: bool,
}

impl Row {
    fn site_display(&self) -> String {
        if self.sked.site_code.is_empty() { format!("/{}", self.sked.itu) } else { self.sked.site_code.clone() }
    }
    fn dist_str(&self) -> String {
        self.dist.map_or("—".into(), |d| format!("{d:.0}"))
    }
    fn brg_str(&self) -> String {
        self.brg.map_or("—".into(), |b| format!("{b:03.0}° {}", sked::compass_label(b)))
    }
    fn same(&self, o: &Row) -> bool {
        self.sked.freq == o.sked.freq && self.sked.time == o.sked.time && self.sked.station == o.sked.station
    }
    fn map_target(&self) -> Option<MapTarget> {
        let si = self.site.as_ref()?;
        let s = &self.sked;
        Some(MapTarget {
            lat: si.lat,
            lon: si.lon,
            name: format!("{} ({} kHz)", s.station, s.freq),
            detail: format!("{}|{} kHz|{}|{}|{}|{}", s.station, s.freq, s.itu, si.name, s.lng, s.target),
        })
    }
}

#[derive(Default)]
struct LogForm {
    listener: String,
    station: String,
    freq: String,
    mode: String,
    bw: String,
    sinpo: String,
    remarks: String,
    focused_once: bool,
}

enum Modal {
    None,
    Detail(usize),
    Log(LogForm),
}

#[derive(Clone, Copy, PartialEq)]
enum Level {
    Info,
    Ok,
    Error,
}

impl Level {
    fn color(self) -> Color32 {
        match self {
            Level::Info => t::TEXT,
            Level::Ok => t::GREEN,
            Level::Error => t::ALERT,
        }
    }
}

pub struct Options {
    pub radio_proto: ipc::CatProto,
    pub radio_host: String,
    pub radio_port: u16,
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
}

pub struct SwlApp {
    data_dir: PathBuf,
    config_path: PathBuf,
    qths: Vec<Qth>,
    qth_idx: usize,
    sites: Sites,
    schedule: Vec<SkedRow>,
    countries: HashMap<String, String>,
    targets: Targets,
    languages: HashMap<String, String>,

    freq_input: String,
    station_input: String,
    period_input: String,
    focus_freq: bool,

    rows: Vec<Row>,
    cursor: Option<usize>,
    scroll_to_cursor: bool,
    sort: Option<(usize, bool)>,
    /// UTC minute the statuses in `rows` were computed for.
    status_minute: u32,

    radio_proto: ipc::CatProto,
    radio_host: String,
    radio_port: u16,
    /// Map program launched by `m` when none is listening on the FIFO.
    map_cmd: String,
    log_file: PathBuf,
    log_listener: String,

    messages: Vec<(Level, String)>,
    show_log_pane: bool,
    flash: Option<(Level, String)>,
    update_rx: Option<Receiver<update::Msg>>,
    err_tx: Sender<String>,
    err_rx: Receiver<String>,

    modal: Modal,
}

fn utc_hhmm() -> u32 {
    let now = Utc::now();
    now.hour() * 100 + now.minute()
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

impl SwlApp {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> Self {
        Self::with_ctx(&cc.egui_ctx, opts)
    }

    pub fn with_ctx(ctx: &egui::Context, opts: Options) -> Self {
        t::apply(ctx);
        let Options { radio_proto, radio_host, radio_port, config_path, data_dir } = opts;
        let ini = Ini::load(&config_path);
        let (err_tx, err_rx) = mpsc::channel();
        let log_file =
            paths::expand_tilde(ini.get("logging", "log_file").unwrap_or("~/Documents/swl-log.csv"));
        let mut app = SwlApp {
            qths: ini.qth_list(),
            qth_idx: 0,
            sites: Sites::load(&paths::sites_json(&data_dir)),
            schedule: data::load_schedule(&paths::sked_csv(&data_dir)),
            countries: data::country_names(),
            targets: Targets::load(),
            languages: data::language_names(&paths::readme(&data_dir)),
            data_dir,
            config_path,
            freq_input: String::new(),
            station_input: String::new(),
            period_input: String::new(),
            focus_freq: true,
            rows: Vec::new(),
            cursor: None,
            scroll_to_cursor: false,
            sort: None,
            status_minute: utc_hhmm(),
            radio_proto,
            radio_host,
            radio_port,
            map_cmd: ini
                .get("map", "command")
                .filter(|c| !c.trim().is_empty())
                .unwrap_or(ipc::DEFAULT_MAP_CMD)
                .trim()
                .to_string(),
            log_file,
            log_listener: ini.get("logging", "listener").unwrap_or("").to_string(),
            messages: Vec::new(),
            show_log_pane: false,
            flash: None,
            update_rx: None,
            err_tx,
            err_rx,
            modal: Modal::None,
        };
        if app.schedule.is_empty() {
            app.error("No schedule loaded — enter a season (e.g. b26) and press UPDATE.");
        }
        app
    }

    fn qth(&self) -> &Qth {
        &self.qths[self.qth_idx.min(self.qths.len() - 1)]
    }

    // ── messages ────────────────────────────────────────────────────────────

    fn say(&mut self, level: Level, msg: impl Into<String>) {
        let msg = msg.into();
        self.flash = Some((level, msg.clone()));
        self.messages.push((level, msg));
        if self.messages.len() > 500 {
            self.messages.drain(..100);
        }
    }
    fn error(&mut self, msg: impl Into<String>) {
        self.say(Level::Error, msg);
    }

    // ── search ──────────────────────────────────────────────────────────────

    fn build_row(&self, s: &SkedRow, now: u32, zoom: bool) -> Row {
        let on = sked::compute_on_air(&s.time, now);
        let site = self.sites.resolve(s);
        let q = self.qth();
        let (dist, brg) = match &site {
            Some(si) => (
                Some(sked::haversine(q.lat, q.lon, si.lat, si.lon)),
                Some(sked::bearing(q.lat, q.lon, si.lat, si.lon)),
            ),
            None => (None, None),
        };
        Row { sked: s.clone(), on, site, dist, brg, zoom }
    }

    fn do_search(&mut self) {
        let freq = self.freq_input.trim().to_string();
        let query = self.station_input.trim().to_lowercase();
        if freq.is_empty() && query.is_empty() {
            return;
        }
        let now = utc_hhmm();
        let mut rows: Vec<Row> = self
            .schedule
            .iter()
            .filter(|r| freq.is_empty() || data::freq_matches(&freq, &r.freq))
            .filter(|r| query.is_empty() || r.station.to_lowercase().contains(&query))
            .map(|r| self.build_row(r, now, false))
            .collect();
        rows.sort_by_key(|r| {
            let tier = if r.on.active { 0 } else if r.on.sort_minutes == UNPARSEABLE { 2 } else { 1 };
            (tier, r.on.sort_minutes)
        });

        if let Some(first) = rows.first() {
            if !freq.is_empty() && query.is_empty() {
                self.station_input = first.sked.station.clone();
            } else if !query.is_empty() && freq.is_empty() {
                self.freq_input = first.sked.freq.clone();
            }
        } else {
            self.say(Level::Info, "No matching broadcasts.");
        }
        self.cursor = if rows.is_empty() { None } else { Some(0) };
        self.rows = rows;
        self.sort = None;
        self.status_minute = now;
        self.scroll_to_cursor = true;
    }

    /// Recompute ON AIR / NEXT for the rows on screen, keeping their order.
    fn refresh_statuses(&mut self) {
        let now = utc_hhmm();
        if now == self.status_minute {
            return;
        }
        self.status_minute = now;
        for r in &mut self.rows {
            r.on = sked::compute_on_air(&r.sked.time, now);
        }
    }

    /// Recompute distance/bearing after a QTH change.
    fn refresh_geometry(&mut self) {
        let now = utc_hhmm();
        let rows = std::mem::take(&mut self.rows);
        self.rows = rows.iter().map(|r| self.build_row(&r.sked, now, r.zoom)).collect();
    }

    fn sort_by(&mut self, col: usize) {
        let asc = match self.sort {
            Some((c, a)) if c == col => !a,
            _ => true,
        };
        self.sort = Some((col, asc));
        let keep = self.cursor.and_then(|i| self.rows.get(i)).cloned();
        self.rows.retain(|r| !r.zoom);
        let num = |s: &str| s.parse::<f64>().unwrap_or(f64::MAX);
        self.rows.sort_by(|a, b| {
            let o = match col {
                0 => num(&a.sked.freq).total_cmp(&num(&b.sked.freq)),
                1 => a.sked.time.cmp(&b.sked.time),
                2 => a.sked.itu.cmp(&b.sked.itu),
                3 => a.site_display().cmp(&b.site_display()),
                4 => a.sked.station.to_lowercase().cmp(&b.sked.station.to_lowercase()),
                5 => a.sked.lng.cmp(&b.sked.lng),
                6 => a.sked.target.cmp(&b.sked.target),
                7 => a.on.duration.cmp(&b.on.duration),
                8 => a.dist.unwrap_or(f64::MAX).total_cmp(&b.dist.unwrap_or(f64::MAX)),
                9 => a.brg.unwrap_or(f64::MAX).total_cmp(&b.brg.unwrap_or(f64::MAX)),
                _ => (!a.on.active, a.on.sort_minutes).cmp(&(!b.on.active, b.on.sort_minutes)),
            };
            if asc { o } else { o.reverse() }
        });
        self.cursor = keep.and_then(|k| self.rows.iter().position(|r| r.same(&k))).or(self.cursor.map(|_| 0));
        self.scroll_to_cursor = true;
    }

    fn selected(&self) -> Option<&Row> {
        self.cursor.and_then(|i| self.rows.get(i))
    }

    // ── actions ─────────────────────────────────────────────────────────────

    fn action_zoom(&mut self) {
        let Some(cur) = self.selected().cloned() else {
            return self.error("Zoom: no row selected.");
        };
        let Ok(cur_f) = cur.sked.freq.parse::<f64>() else {
            return self.error("Zoom: frequency not numeric.");
        };
        self.rows.retain(|r| !r.zoom);
        let Some(idx) = self.rows.iter().position(|r| r.same(&cur)) else {
            self.cursor = if self.rows.is_empty() { None } else { Some(0) };
            return self.error("Zoom: selected row vanished.");
        };

        let now = utc_hhmm();
        let mut below: Option<(f64, &SkedRow)> = None;
        let mut above: Option<(f64, &SkedRow)> = None;
        for s in &self.schedule {
            let Ok(f) = s.freq.parse::<f64>() else { continue };
            if !sked::compute_on_air(&s.time, now).active {
                continue;
            }
            if f < cur_f && below.is_none_or(|(d, _)| cur_f - f < d) {
                below = Some((cur_f - f, s));
            } else if f > cur_f && above.is_none_or(|(d, _)| f - cur_f < d) {
                above = Some((f - cur_f, s));
            }
        }
        if below.is_none() && above.is_none() {
            self.cursor = Some(idx);
            return self.error("Zoom: no on-air neighbours.");
        }
        let below = below.map(|(_, s)| self.build_row(s, now, true));
        let above = above.map(|(_, s)| self.build_row(s, now, true));
        let mut target = idx;
        if let Some(r) = above {
            self.rows.insert(idx + 1, r);
        }
        if let Some(r) = below {
            self.rows.insert(idx, r);
            target = idx + 1;
        }
        self.cursor = Some(target);
        self.scroll_to_cursor = true;
    }

    fn action_tune(&mut self) {
        let Some(row) = self.selected().cloned() else {
            return self.error("Tune: no row selected.");
        };
        let Ok(khz) = row.sked.freq.parse::<f64>() else {
            return self.error("Tune: frequency not numeric.");
        };
        let hz = (khz * 1000.0).round() as u64;
        if let Err(e) = ipc::tune(self.radio_proto, &self.radio_host, self.radio_port, hz) {
            return self.error(e);
        }
        ipc::fifo_send(&ipc::demod_fifo(), &format!("{}\n", row.sked.station));
        if let Some(mt) = row.map_target() {
            ipc::fifo_send(&ipc::azmap_fifo(), &mt.fifo_line());
        }
        self.say(Level::Ok, format!("Tuned to {} kHz — {}", row.sked.freq, row.sked.station));
    }

    fn action_map(&mut self, ctx: &egui::Context) {
        let Some(row) = self.selected() else {
            return self.error("Map: no row selected.");
        };
        let Some(mt) = row.map_target() else {
            return self.error("Map: no transmitter site coordinates for this row.");
        };
        if ipc::fifo_send(&ipc::azmap_fifo(), &mt.fifo_line()) {
            return;
        }
        let ctx = ctx.clone();
        ipc::launch_map(&self.map_cmd, &mt, self.err_tx.clone(), move || ctx.request_repaint());
    }

    fn open_log(&mut self) {
        let (station, freq) =
            self.selected().map(|r| (r.sked.station.clone(), r.sked.freq.clone())).unwrap_or_default();
        self.modal = Modal::Log(LogForm { listener: self.log_listener.clone(), station, freq, ..Default::default() });
    }

    fn save_log(&mut self, f: &LogForm) {
        self.log_listener = f.listener.clone();
        let _ = config::save_section(
            &self.config_path,
            "logging",
            &[("listener", f.listener.clone()), ("log_file", self.log_file.display().to_string())],
        );
        let res = (|| -> std::io::Result<()> {
            if let Some(dir) = self.log_file.parent() {
                fs::create_dir_all(dir)?;
            }
            let header = !self.log_file.exists();
            let mut out = OpenOptions::new().create(true).append(true).open(&self.log_file)?;
            if header {
                writeln!(out, "date,time_utc,listener,station,frequency_khz,mode,bandwidth,sinpo,remarks")?;
            }
            let now = Utc::now();
            let fields = [
                now.format("%Y-%m-%d").to_string(),
                now.format("%H:%M").to_string(),
                f.listener.clone(),
                f.station.clone(),
                f.freq.clone(),
                f.mode.clone(),
                f.bw.clone(),
                f.sinpo.clone(),
                f.remarks.clone(),
            ];
            let line: Vec<String> = fields.iter().map(|s| csv_field(s)).collect();
            writeln!(out, "{}", line.join(","))
        })();
        match res {
            Ok(()) => self.say(Level::Ok, format!("Log entry saved to {}", self.log_file.display())),
            Err(e) => self.error(format!("Log write failed: {e}")),
        }
    }

    fn start_update(&mut self, ctx: &egui::Context) {
        if self.update_rx.is_some() {
            return;
        }
        let period = self.period_input.trim().to_lowercase();
        if !update::PERIOD_RE.is_match(&period) {
            self.show_log_pane = true;
            return self.error(format!("Invalid period '{period}'. Use a25, b25, a26, …"));
        }
        self.messages.clear();
        self.show_log_pane = true;
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        let dir = self.data_dir.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            struct Waker(egui::Context);
            impl Drop for Waker {
                fn drop(&mut self) {
                    self.0.request_repaint();
                }
            }
            let _w = Waker(ctx.clone());
            let (itx, irx) = mpsc::channel();
            let fwd = std::thread::spawn({
                let ctx = ctx.clone();
                move || {
                    for m in irx {
                        if tx.send(m).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
            });
            update::run(&period, &dir, &itx);
            drop(itx);
            let _ = fwd.join();
        });
        self.say(Level::Info, "Starting schedule update…");
    }

    fn poll_background(&mut self) {
        while let Ok(e) = self.err_rx.try_recv() {
            self.show_log_pane = true;
            self.error(e);
        }
        let Some(rx) = &self.update_rx else { return };
        let mut done = None;
        let mut msgs = Vec::new();
        while let Ok(m) = rx.try_recv() {
            match m {
                update::Msg::Line(s) => msgs.push((Level::Info, s)),
                update::Msg::Error(s) => msgs.push((Level::Error, s)),
                update::Msg::Done(ok) => done = Some(ok),
            }
        }
        for (l, s) in msgs {
            self.say(l, s);
        }
        if let Some(ok) = done {
            self.update_rx = None;
            self.sites = Sites::load(&paths::sites_json(&self.data_dir));
            self.schedule = data::load_schedule(&paths::sked_csv(&self.data_dir));
            self.languages = data::language_names(&paths::readme(&self.data_dir));
            if ok {
                self.say(Level::Ok, format!("Update complete — {} schedules reloaded.", self.schedule.len()));
            } else {
                self.error("Update finished with errors (see above).");
            }
            if !self.rows.is_empty() {
                self.do_search();
            }
        }
    }

    // ── keyboard ────────────────────────────────────────────────────────────

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some());
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            self.start_update(ctx);
        }
        if !matches!(self.modal, Modal::None) {
            return;
        }
        if typing {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
            return;
        }
        let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let n = self.rows.len();
        let mut mv = |d: isize| {
            if n > 0 {
                let c = self.cursor.unwrap_or(0) as isize;
                self.cursor = Some((c + d).clamp(0, n as isize - 1) as usize);
                self.scroll_to_cursor = true;
            }
        };
        if key(Key::ArrowDown) || key(Key::J) {
            mv(1);
        }
        if key(Key::ArrowUp) || key(Key::K) {
            mv(-1);
        }
        if key(Key::PageDown) {
            mv(20);
        }
        if key(Key::PageUp) {
            mv(-20);
        }
        if key(Key::Home) {
            mv(-(n as isize));
        }
        if key(Key::End) {
            mv(n as isize);
        }
        if key(Key::Enter)
            && let Some(i) = self.cursor.filter(|&i| i < n) {
                self.modal = Modal::Detail(i);
            }
        if key(Key::Slash) {
            self.focus_freq = true;
        }
        if key(Key::T) {
            self.action_tune();
        }
        if key(Key::M) {
            self.action_map(ctx);
        }
        if key(Key::Z) {
            self.action_zoom();
        }
        if key(Key::L) {
            self.open_log();
        }
        if key(Key::Q) || ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Q)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // ── panels ──────────────────────────────────────────────────────────────

    fn title_bar(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 22.0), Sense::hover());
            t::hazard_stripes(ui.painter(), r, 5.0);
            ui.label(RichText::new("SWL SCHEDULE").family(t::bold()).size(20.0).color(t::CYAN));
            ui.label(RichText::new(format!("v{VERSION}")).size(12.0).color(t::TEXT_DIM));
            ui.label(RichText::new("· EiBi").size(12.0).color(t::TEXT_DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("UTC").family(t::bold()).size(13.0).color(t::PINK));
                ui.label(
                    RichText::new(Utc::now().format("%H:%M:%S").to_string())
                        .font(mono(24.0))
                        .color(t::TEXT_STRONG),
                );
                ui.add_space(18.0);
                ui.label(RichText::new(&self.qth().name).size(14.0).color(t::TEXT));
                ui.label(RichText::new("QTH").family(t::bold()).size(12.0).color(t::CYAN_DIM));
            });
        });
    }

    fn controls(&mut self, ui: &mut Ui) {
        t::angled_frame(ui, t::PINK, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;

                // QTH
                ui.vertical(|ui| {
                    ui.label(caption("QTH"));
                    let before = self.qth_idx;
                    egui::ComboBox::from_id_salt("qth")
                        .width(190.0)
                        .selected_text(self.qth().name.clone())
                        .show_ui(ui, |ui| {
                            for (i, q) in self.qths.iter().enumerate() {
                                ui.selectable_value(&mut self.qth_idx, i, &q.name);
                            }
                        });
                    if self.qth_idx != before {
                        self.refresh_geometry();
                    }
                });

                // Frequency
                ui.vertical(|ui| {
                    ui.label(caption("Frequency kHz"));
                    let r = ui.add(
                        TextEdit::singleline(&mut self.freq_input)
                            .hint_text("e.g. 9420")
                            .font(mono(16.0))
                            .desired_width(110.0),
                    );
                    if std::mem::take(&mut self.focus_freq) {
                        r.request_focus();
                    }
                    if r.changed() {
                        self.station_input.clear();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.station_input.clear();
                        self.do_search();
                    }
                });

                // Station
                ui.vertical(|ui| {
                    ui.label(caption("Station"));
                    let r = ui.add(
                        TextEdit::singleline(&mut self.station_input)
                            .hint_text("name contains…")
                            .font(mono(16.0))
                            .desired_width(240.0),
                    );
                    if r.changed() {
                        self.freq_input.clear();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.freq_input.clear();
                        self.do_search();
                    }
                });

                ui.vertical(|ui| {
                    ui.label(caption(" "));
                    if chip(ui, true, RichText::new("SEARCH").family(t::bold())).clicked() {
                        self.do_search();
                    }
                });

                ui.separator();

                // Update
                ui.vertical(|ui| {
                    ui.label(caption("Season"));
                    ui.horizontal(|ui| {
                        let r = ui.add(
                            TextEdit::singleline(&mut self.period_input)
                                .hint_text("b26")
                                .font(mono(16.0))
                                .desired_width(56.0),
                        );
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let busy = self.update_rx.is_some();
                        let label = if busy { "UPDATING…" } else { "UPDATE" };
                        if (chip(ui, busy, label).on_hover_text("Download EiBi schedule (F5)").clicked() || enter)
                            && !busy
                        {
                            self.start_update(ui.ctx());
                        }
                    });
                });

                ui.separator();

                // Row actions
                ui.vertical(|ui| {
                    ui.label(caption("Selected row"));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let has = self.selected().is_some();
                        ui.add_enabled_ui(has, |ui| {
                            if chip(ui, false, "TUNE").on_hover_text("Tune radio via CAT (t)").clicked() {
                                self.action_tune();
                            }
                            if chip(ui, false, "MAP").on_hover_text(format!("Show in {} (m)", self.map_cmd)).clicked() {
                                self.action_map(ui.ctx());
                            }
                            if chip(ui, false, "ZOOM").on_hover_text("Nearest on-air neighbours (z)").clicked() {
                                self.action_zoom();
                            }
                            if chip(ui, false, "DETAIL").on_hover_text("Station detail (Enter)").clicked() {
                                self.modal = Modal::Detail(self.cursor.unwrap_or(0));
                            }
                        });
                        if chip(ui, false, "LOG").on_hover_text("New log entry (l)").clicked() {
                            self.open_log();
                        }
                    });
                });
            });
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let dim = |s: String| RichText::new(s).size(12.0).color(t::TEXT_DIM);
            ui.label(dim(format!("{} sites", self.sites.len())));
            ui.label(dim("·".into()));
            ui.label(dim(format!("{} schedules", self.schedule.len())));
            ui.label(dim("·".into()));
            ui.label(dim(format!("CAT {} {}:{}", self.radio_proto.name(), self.radio_host, self.radio_port)));
            if !self.rows.is_empty() {
                ui.label(dim("·".into()));
                let on = self.rows.iter().filter(|r| r.on.active).count();
                ui.label(RichText::new(format!("{on} on air")).size(12.0).color(t::GREEN));
                ui.label(dim(format!("/ {} shown", self.rows.len())));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.show_log_pane { "HIDE LOG" } else { "MESSAGES" };
                if chip(ui, false, RichText::new(label).size(11.0)).clicked() {
                    self.show_log_pane = !self.show_log_pane;
                }
                if let Some((lvl, msg)) = &self.flash {
                    ui.add(egui::Label::new(RichText::new(msg).size(12.5).color(lvl.color())).truncate());
                }
            });
        });
    }

    fn log_pane(&mut self, ui: &mut Ui) {
        t::angled_frame(ui, t::CYAN_DIM, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                for (lvl, m) in &self.messages {
                    ui.label(RichText::new(m).font(mono(13.0)).color(lvl.color()));
                }
            });
        });
    }

    fn table(&mut self, ui: &mut Ui) {
        if self.rows.is_empty() {
            ui.add_space(ui.available_height() * 0.35);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("NO RESULTS").family(t::bold()).size(22.0).color(t::LINE_LIT));
                ui.label(
                    RichText::new("Enter a frequency or station name and press Enter.  Press / to jump to frequency.")
                        .color(t::TEXT_DIM),
                );
            });
            return;
        }
        let row_h = 22.0;
        ui.visuals_mut().selection.bg_fill = t::FILL_ACTIVE;
        ui.visuals_mut().selection.stroke = Stroke::new(1.0, t::CYAN);

        let mut tb = TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(Sense::click())
            .auto_shrink([false, false])
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::initial(70.0).at_least(50.0))
            .column(Column::initial(90.0).at_least(70.0))
            .column(Column::initial(44.0).at_least(36.0))
            .column(Column::initial(56.0).at_least(40.0))
            .column(Column::remainder().at_least(160.0).clip(true))
            .column(Column::initial(44.0).at_least(36.0))
            .column(Column::initial(60.0).at_least(40.0))
            .column(Column::initial(50.0).at_least(40.0))
            .column(Column::initial(70.0).at_least(50.0))
            .column(Column::initial(84.0).at_least(60.0))
            .column(Column::initial(130.0).at_least(110.0));
        if std::mem::take(&mut self.scroll_to_cursor)
            && let Some(c) = self.cursor
        {
            tb = tb.scroll_to_row(c, Some(Align::Center));
        }

        let mut clicked: Option<usize> = None;
        let mut double: Option<usize> = None;
        let mut sort_col: Option<usize> = None;
        let sort = self.sort;
        let cursor = self.cursor;
        let rows = &self.rows;

        tb.header(24.0, |mut h| {
            for (i, name) in HEADERS.iter().enumerate() {
                h.col(|ui| {
                    let arrow = match sort {
                        Some((c, true)) if c == i => " ▲",
                        Some((c, false)) if c == i => " ▼",
                        _ => "",
                    };
                    let r = ui.add(
                        egui::Label::new(
                            RichText::new(format!("{}{arrow}", name.to_uppercase()))
                                .family(t::bold())
                                .size(12.0)
                                .color(if arrow.is_empty() { t::CYAN_DIM } else { t::CYAN }),
                        )
                        .sense(Sense::click())
                        .selectable(false),
                    );
                    if r.clicked() {
                        sort_col = Some(i);
                    }
                });
            }
        })
        .body(|body| {
            body.rows(row_h, rows.len(), |mut row| {
                let i = row.index();
                let r = &rows[i];
                row.set_selected(cursor == Some(i));
                let (color, strong) = if r.zoom {
                    (t::CYAN, true)
                } else if r.on.active {
                    (t::GREEN, true)
                } else {
                    (t::TEXT_DIM, false)
                };
                let cell = |text: String, mono_font: bool| {
                    let mut rt = RichText::new(text).color(color);
                    rt = if mono_font { rt.font(mono(15.0)) } else { rt.size(14.0) };
                    if strong && !mono_font {
                        rt = rt.family(t::bold());
                    }
                    egui::Label::new(rt).selectable(false).truncate()
                };
                let cells = [
                    (r.sked.freq.clone(), true),
                    (r.sked.time.clone(), true),
                    (r.sked.itu.clone(), false),
                    (r.site_display(), false),
                    (r.sked.station.clone(), false),
                    (r.sked.lng.clone(), false),
                    (r.sked.target.clone(), false),
                    (r.on.duration.clone(), true),
                    (r.dist_str(), true),
                    (r.brg_str(), true),
                    (r.on.status.clone(), true),
                ];
                for (text, m) in cells {
                    row.col(|ui| {
                        ui.add(cell(text, m));
                    });
                }
                let resp = row.response();
                if resp.clicked() {
                    clicked = Some(i);
                }
                if resp.double_clicked() {
                    double = Some(i);
                }
            });
        });

        if let Some(i) = clicked {
            self.cursor = Some(i);
            ui.ctx().memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        if let Some(i) = double {
            self.modal = Modal::Detail(i);
        }
        if let Some(c) = sort_col {
            self.sort_by(c);
        }
    }

    // ── modals ──────────────────────────────────────────────────────────────

    fn modal_frame<R>(
        ctx: &egui::Context,
        id: &str,
        width: f32,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> egui::ModalResponse<R> {
        let resp = egui::Modal::new(egui::Id::new(id))
            .frame(t::window_frame())
            .backdrop_color(Color32::from_black_alpha(170))
            .show(ctx, |ui| {
                ui.set_width(width);
                add(ui)
            });
        t::paint_window_border(ctx, &resp.response);
        resp
    }

    fn detail_modal(&mut self, ctx: &egui::Context, idx: usize) {
        let Some(r) = self.rows.get(idx).cloned() else {
            self.modal = Modal::None;
            return;
        };
        let country = |c: &str| self.countries.get(c).cloned().unwrap_or_else(|| c.to_string());
        let mut fields: Vec<(&str, String, Color32)> = vec![
            ("Frequency", format!("{} kHz", r.sked.freq), t::TEXT_STRONG),
            ("Schedule", format!("{} UTC   (dur. {})", r.sked.time, r.on.duration), t::TEXT),
        ];
        if !r.sked.days.is_empty() {
            fields.push(("Days", r.sked.days.clone(), t::TEXT));
        }
        fields.push(("Status", r.on.status.clone(), if r.on.active { t::GREEN } else { t::TEXT_DIM }));
        fields.push(("", String::new(), t::TEXT));
        fields.push(("Country", format!("{} ({})", country(&r.sked.itu), r.sked.itu), t::TEXT));
        let tx = match &r.site {
            Some(si) => {
                let name = if si.name.is_empty() { "Unknown" } else { &si.name };
                let ll = format!(
                    "{:.2}°{}, {:.2}°{}",
                    si.lat.abs(),
                    if si.lat >= 0.0 { 'N' } else { 'S' },
                    si.lon.abs(),
                    if si.lon >= 0.0 { 'E' } else { 'W' }
                );
                if si.country != r.sked.itu {
                    format!("{name}, {} ({ll})", country(&si.country))
                } else {
                    format!("{name} ({ll})")
                }
            }
            None => "—".into(),
        };
        fields.push(("Tx site", tx, t::TEXT));
        fields.push(("Distance", r.dist.map_or("—".into(), |d| format!("{d:.0} km")), t::TEXT));
        fields.push(("Bearing", r.brg_str(), t::TEXT));
        fields.push(("", String::new(), t::TEXT));
        let lang = if r.sked.lng.is_empty() {
            "—".into()
        } else {
            format!("{} ({})", self.languages.get(&r.sked.lng).cloned().unwrap_or(r.sked.lng.clone()), r.sked.lng)
        };
        fields.push(("Language", lang, t::TEXT));
        let target = if r.sked.target.is_empty() {
            "—".into()
        } else {
            format!("{} ({})", self.targets.resolve(&r.sked.target, &self.countries), r.sked.target)
        };
        fields.push(("Target", target, t::TEXT));

        let mut act: Option<&str> = None;
        let resp = Self::modal_frame(ctx, "detail", 520.0, |ui| {
            ui.label(caption("Station detail"));
            ui.label(RichText::new(&r.sked.station).family(t::bold()).size(22.0).color(t::CYAN));
            ui.add_space(8.0);
            egui::Grid::new("detail-grid").num_columns(2).spacing(vec2(16.0, 5.0)).show(ui, |ui| {
                for (k, v, c) in &fields {
                    if k.is_empty() {
                        ui.label("");
                        ui.end_row();
                        continue;
                    }
                    ui.label(caption(k));
                    let mut rt = RichText::new(v).color(*c);
                    if *k == "Status" {
                        // Chakra Petch has no ◄ glyph; Share Tech Mono does.
                        rt = rt.font(mono(15.0));
                    }
                    ui.add(egui::Label::new(rt).wrap());
                    ui.end_row();
                }
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if chip(ui, false, "TUNE").clicked() {
                    act = Some("tune");
                }
                if chip(ui, false, "MAP").clicked() {
                    act = Some("map");
                }
                if chip(ui, false, "LOG").clicked() {
                    act = Some("log");
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if chip(ui, true, "CLOSE").clicked() {
                        act = Some("close");
                    }
                    ui.label(RichText::new("Esc / Enter to close").size(11.0).color(t::TEXT_DIM));
                });
            });
        });
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        if resp.should_close() || enter {
            act = act.or(Some("close"));
        }
        match act {
            Some("close") => self.modal = Modal::None,
            Some("tune") => {
                self.cursor = Some(idx);
                self.action_tune();
            }
            Some("map") => {
                self.cursor = Some(idx);
                self.action_map(ctx);
            }
            Some("log") => {
                self.cursor = Some(idx);
                self.open_log();
            }
            _ => {}
        }
    }

    fn log_modal(&mut self, ctx: &egui::Context) {
        let Modal::Log(mut f) = std::mem::replace(&mut self.modal, Modal::None) else { return };
        let mut submit = false;
        let mut cancel = false;
        let resp = Self::modal_frame(ctx, "log", 460.0, |ui| {
            ui.label(RichText::new("LOG ENTRY").family(t::bold()).size(20.0).color(t::CYAN));
            ui.label(
                RichText::new(format!("{} UTC  →  {}", Utc::now().format("%Y-%m-%d %H:%M"), self.log_file.display()))
                    .size(11.5)
                    .color(t::TEXT_DIM),
            );
            ui.add_space(8.0);
            let mut field = |ui: &mut Ui, label: &str, v: &mut String, hint: &str, w: f32, focus: bool| {
                ui.vertical(|ui| {
                    ui.label(caption(label));
                    let r = ui.add(TextEdit::singleline(v).hint_text(hint).desired_width(w));
                    if focus {
                        r.request_focus();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                });
            };
            let full = ui.available_width();
            let first = !f.focused_once;
            f.focused_once = true;
            field(ui, "Listener", &mut f.listener, "", full, false);
            field(ui, "Station", &mut f.station, "", full, false);
            ui.horizontal(|ui| {
                let w = (full - 2.0 * ui.spacing().item_spacing.x) / 3.0;
                field(ui, "Freq kHz", &mut f.freq, "", w, false);
                field(ui, "Mode", &mut f.mode, "e.g. AM", w, first);
                field(ui, "BW", &mut f.bw, "Hz", w, false);
            });
            field(ui, "SINPO", &mut f.sinpo, "e.g. 45444", full, false);
            field(ui, "Remarks", &mut f.remarks, "free text", full, false);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Tab: next · Enter: save · Esc: cancel").size(11.0).color(t::TEXT_DIM));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if chip(ui, true, "SAVE").clicked() {
                        submit = true;
                    }
                    if chip(ui, false, "CANCEL").clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if submit {
            self.save_log(&f);
        } else if !(cancel || resp.should_close()) {
            self.modal = Modal::Log(f);
        }
    }
}

impl eframe::App for SwlApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl SwlApp {
    pub fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        self.poll_background();
        self.refresh_statuses();
        self.handle_keys(ctx);

        let bar = |y: i8| egui::Frame::new().fill(t::BG_DEEP).inner_margin(egui::Margin::symmetric(12, y));
        egui::Panel::top("title").frame(bar(8)).show(ui, |ui| self.title_bar(ui));
        egui::Panel::top("controls").frame(bar(2)).show(ui, |ui| self.controls(ui));
        egui::Panel::bottom("status").frame(bar(5)).show(ui, |ui| self.status_bar(ui));
        if self.show_log_pane {
            egui::Panel::bottom("log-pane")
                .resizable(true)
                .default_size(150.0)
                .frame(bar(4))
                .show(ui, |ui| self.log_pane(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t::BG_DEEP).inner_margin(egui::Margin::symmetric(12, 6)))
            .show(ui, |ui| {
                t::angled_frame(ui, t::PINK, |ui| {
                    ui.set_min_height(ui.available_height());
                    self.table(ui);
                });
            });

        match self.modal {
            Modal::Detail(i) => self.detail_modal(ctx, i),
            Modal::Log(_) => self.log_modal(ctx),
            Modal::None => {}
        }

        // Tick the clock on the second.
        let ms = Utc::now().timestamp_subsec_millis() as u64;
        ctx.request_repaint_after(Duration::from_millis(1000 - ms.min(999)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(ctx: &egui::Context) -> SwlApp {
        // Hermetic: the bundled data and a config that doesn't exist.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        let mut a = SwlApp::with_ctx(
            ctx,
            Options {
                radio_proto: ipc::CatProto::Kenwood,
                radio_host: "localhost".into(),
                radio_port: 1,
                config_path: std::env::temp_dir().join("swlsched-test-nonexistent.conf"),
                data_dir: root,
            },
        );
        a.log_file = std::env::temp_dir().join("swlsched-test-log.csv");
        a.qths = vec![Qth { lat: 45.5017, lon: -73.5673, name: "Montreal, QC".into() }];
        a
    }

    #[test]
    fn search_zoom_sort() {
        let ctx = egui::Context::default();
        let mut a = app(&ctx);
        a.freq_input = "9420".into();
        a.do_search();
        assert!(!a.rows.is_empty());
        assert!(!a.station_input.is_empty(), "auto-filled from first result");
        // ON AIR rows first, then NEXT.
        let first_inactive = a.rows.iter().position(|r| !r.on.active).unwrap_or(a.rows.len());
        assert!(a.rows[first_inactive..].iter().all(|r| !r.on.active));

        let n = a.rows.len();
        a.action_zoom();
        let z = a.rows.iter().filter(|r| r.zoom).count();
        assert!(z >= 1 && a.rows.len() == n + z);
        assert!(!a.rows[a.cursor.unwrap()].zoom, "cursor stays on the original row");
        a.action_zoom();
        assert_eq!(a.rows.iter().filter(|r| r.zoom).count(), z, "zoom replaces, not stacks");

        a.sort_by(0);
        assert!(a.rows.iter().all(|r| !r.zoom));
        a.station_input = "radio".into();
        a.freq_input.clear();
        a.do_search();
        assert!(a.rows.iter().all(|r| r.sked.station.to_lowercase().contains("radio")));
    }

    /// Lay out every screen for a few frames: catches layout panics and
    /// egui's debug-build id-clash checks.
    #[test]
    fn frames_render() {
        let ctx = egui::Context::default();
        let mut a = app(&ctx);
        let frame = |a: &mut SwlApp| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1320.0, 780.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| a.draw(ui));
            out.textures_delta.clear();
        };
        frame(&mut a);
        a.freq_input = "9420".into();
        a.do_search();
        a.show_log_pane = true;
        a.say(Level::Error, "test error");
        for _ in 0..3 {
            frame(&mut a);
        }
        a.modal = Modal::Detail(0);
        frame(&mut a);
        frame(&mut a);
        a.open_log();
        frame(&mut a);
        frame(&mut a);
        assert!(matches!(a.modal, Modal::Log(_)));
    }
}
