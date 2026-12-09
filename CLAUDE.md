# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

`swlsched` is a native egui dashboard for shortwave listeners, built on the EiBi broadcast
schedule. It is a Rust port of the Python/Textual **SWL Schedule Tool** (`swl-sched`, sibling
checkout at `../SWLScheduleTool`, GitHub `dielectric-coder/SWLScheduleTool`). Its look is
borrowed from **sdroxide**'s classic theme (`~/Workspace/GitSpace/sdroxide/crates/sdroxide-ui/src/theme.rs`
and `chrome.rs`).

Behaviour should stay in step with the Python tool unless a difference is deliberate. The
deliberate differences so far: QTH is a drop-down, column headers sort, ON AIR/NEXT refresh
every minute, tune accepts decimal kHz, errors go to the status line and messages pane
instead of a terminal bell, and schedule update runs in-process (no `updatesked` subprocess).
`checksked`/`updatesked` are subcommands (`swlsched check <kHz>`, `swlsched update <season>`),
not separate binaries: the Python package `eibi-swl-dashboard` owns `/usr/bin/checksked` and
`/usr/bin/updatesked`, and same-named files would conflict in pacman.

## Commands

```bash
cargo run --release                         # run the app
cargo run --release -- --host H --cat-port P --cat-proto rigctld   # saved to [radio] in config
cargo run -- check 9420                     # checksked equivalent
cargo run -- update b26                     # updatesked equivalent
cargo test                                  # unit + headless UI tests (hermetic)
cargo test -- --ignored live_update         # downloads b26 from eibispace.de into a temp dir
cargo clippy --all-targets                  # keep it warning-free
cd packaging/archlinux && makepkg -si       # Arch package (builds pushed main from GitHub)
```

## Architecture

Single binary crate, `src/`:

| Module | Role |
|---|---|
| `main.rs` | Dispatches `check`/`update` subcommands, else parses GUI flags (`--host`, `--cat-port`, `-V`, `-h`) and opens the window |
| `cli.rs` | `check` (port of `checksked.py`: same columns, French headings, status only on ON AIR rows) and `update` |
| `app.rs` | `SwlApp`: panels, `egui_extras` table, Detail/Log modals, actions, key handling |
| `theme.rs` | Palette constants, fonts, `angled_frame`, `chip`, cut-corner border, hazard stripes |
| `sked.rs` | `compute_on_air` (port of `_schedule.py`), haversine, bearing, compass |
| `data.rs` | EiBi CSV, `transmitter-sites.json`, country/target/language lookups, site resolution |
| `update.rs` | Downloader (`ureq`, plain HTTP, 10 MB cap, Latin-1→UTF-8) + README §IV site extractor |
| `ipc.rs` | CAT `FA<Hz:011>;` over TCP, non-blocking FIFO writes, detached map-app launch |
| `config.rs` | Minimal INI reader; `save_section` rewrites one section and keeps comments |
| `paths.rs` | XDG paths + first-run seeding |

Key flows in `app.rs`:
- `App::ui` only calls `SwlApp::draw(ui)`; tests drive `draw` directly.
- `handle_keys` runs **before** widgets each frame. Single-letter shortcuts fire only when no
  widget has focus and no modal is open; F5 works anywhere.
- Background work (schedule update, map-app startup errors) reports through `mpsc` channels drained
  in `poll_background`; workers call `ctx.request_repaint()`.
- `Row.zoom` marks neighbour rows inserted by `action_zoom`; sorting drops them.

### Paths and data

- Config: `~/.config/swlsched/swlconfig.conf` (same INI format as the Python tool:
  `[qth]`, `[qth:label]`, `[radio]`, `[logging]`).
- Data: `~/.local/share/swlsched/` (`sked-current.csv`, `README-current.TXT`, `transmitter-sites.json`).
- First run seeds config from `~/.config/eibi-swl/` and data from `~/.local/share/eibi-swl/`
  if present, else from `data/` compiled in with `include_bytes!`/`include_str!`.
- `data/countrycode.dat` and `data/targetcode` are always embedded, never read from disk.
- `SwlApp::with_ctx` takes `config_path` and `data_dir` via `Options`. **Tests must pass
  temp/bundled paths and must never touch the user's real config or data dirs.**

### External interfaces (must stay wire-compatible)

- CAT: TCP to `[radio] host:port` (default `localhost:4532`). `[radio] protocol`: `kenwood`
  (default) sends `FA%011d;` in Hz; `rigctld` sends `F <hz>\n`, expects `RPRT 0`, then `q`
  (sdroxide's built-in rigctld server, hamlib, gqrx).
- `$XDG_RUNTIME_DIR/swldemod-station.fifo`: `station\n` on tune.
- `$XDG_RUNTIME_DIR/azmap-target.fifo`: `lat,lon,Station (freq kHz)|station|freq kHz|country|site|lang|target\n`.
  Opened `O_NONBLOCK`, so ENXIO means no reader. On `m` with no reader, launch
  `<map> <lat> <lon> -t <name> -d <detail>` in a new session (`setsid`), where `<map>` is
  `[map] command` from the config, default `swlmap` (azmap-gtk has the same CLI). **Never pass a
  center**: the map reads it from its own config.
- Log CSV header: `date,time_utc,listener,station,frequency_khz,mode,bandwidth,sinpo,remarks`.

CLI output is buffered and written with errors ignored (`cli::flush`), because `println!` panics on a
closed pipe (`swlsched check 9420 | head`). Use that, not `println!`, for stdout in `cli.rs`.

## egui / eframe 0.36 gotchas

Pinned to eframe/egui 0.36 to match sdroxide. The API differs from most online examples:
- `eframe::App` requires `fn ui(&mut self, ui: &mut egui::Ui, frame)`, not `update(ctx, …)`.
- Panels are `egui::Panel::top/bottom(id).show(ui, …)` (no `TopBottomPanel`), sized with `default_size`.
- Headless frames: `ctx.run_ui(raw_input, |ui| …)`, then call `out.textures_delta.clear()`
  before dropping the output, or epaint panics.
- `ui.add_space` panics inside an `egui::Grid`; use an empty `ui.label("")` row.
- Custom font families (`chakra-bold`) must be installed before the first frame that uses them.
- Chakra Petch lacks `◄`; render ON AIR status text in the monospace font (Share Tech Mono).
- Modals use `egui::Modal` with `t::window_frame()`, then `t::paint_window_border` on the response.

## Theme

Use the constants in `theme.rs`; don't introduce ad-hoc colours. Roles: `CYAN` is the primary
accent (headings, selected chips, zoom rows), `PINK` is frame chrome, `GREEN` is ON AIR,
`TEXT_DIM` is inactive rows and hint text, `CYAN_DIM` is captions, `ALERT` is errors. Buttons are `t::chip`
(angled, cyan when selected), panels are `t::angled_frame`, field labels are `t::caption`.
Fonts in `assets/fonts/` are SIL OFL 1.1; keep their OFL texts alongside them.

## Verifying UI changes

Windows launched from Claude Code's shell can't be screenshotted (the compositor refuses screen
capture), and GUI behaviour seen from this shell is unreliable. To see the UI, copy the crate into
a scratch dir, add `egui_kittest = { version = "0.36", features = ["wgpu", "snapshot"] }` as a
dev-dependency **in the copy only** (it pulls wgpu; keep it out of this repo), and render with
`Harness::builder().with_size(..).build_ui_state(|ui, app| app.draw(ui), app)`, then
`h.render()?.save(path)`. On harness pass 0, call `theme::apply(ui.ctx())` and return without drawing.
Ask the user to check real-window behaviour, and anything involving the map app.

## Packaging

`packaging/archlinux/PKGBUILD` clones `https://github.com/dielectric-coder/swlsched.git`, so only
pushed commits get packaged. `pkgver()` derives `X.Y.Z.rN.gHASH` from `Cargo.toml` + git.
makepkg rewrites the `pkgver=` line in the PKGBUILD on every build. That diff is expected noise.
`RUSTFLAGS` remaps `$srcdir` to keep build paths out of the binary (makepkg warns otherwise).
Bump `version` in `Cargo.toml` for releases; `app::VERSION` reads it.

License: GPL-3.0-or-later. Schedule data © EiBi.
