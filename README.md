# swlsched

A shortwave broadcast schedule dashboard for SWLs: a Rust/egui port of
[SWL Schedule Tool](https://github.com/dielectric-coder/SWLScheduleTool) (`swl-sched`). It uses the
[EiBi](http://eibispace.de/) schedule database and borrows its look from
sdroxide's classic theme: navy panels, cyan accents, hot-pink cut-corner frames,
and Chakra Petch / Share Tech Mono type.

![screenshot](docs/screenshot.png)

## Features

- Search by **frequency** (kHz) or **station name** (case-insensitive substring).
  Each search auto-fills the other field from the first result, and typing in
  one field clears the other.
- Results are sorted with **ON AIR** first (by time remaining), then **NEXT** (by
  time until start). Statuses refresh every minute. Click a column header to sort
  by that column.
- **Distance and bearing** from your QTH to each transmitter site. Pick between
  several QTHs from the drop-down.
- **Station detail** (Enter or double-click): country, transmitter site and
  coordinates, language and target area, with names spelled out.
- **Tune** (`t`): tunes the radio over TCP CAT, either Kenwood-style
  `FA<Hz>;` or the hamlib rigctld protocol (`[radio] protocol = rigctld`, for
  sdroxide's built-in rigctld server, hamlib, gqrx…), sends the station name to SWLDemodTool's FIFO, and updates the map if it is running.
- **Map** (`m`): sends the target to a running map through
  `$XDG_RUNTIME_DIR/azmap-target.fifo`, or launches a new instance (detached,
  keeping the map's own center). The map app is
  [swlmap](https://github.com/dielectric-coder/swlmap) by default; set
  `[map] command = azmap-gtk` in the config to use azmap-gtk instead.
- **Zoom** (`z`): inserts the nearest on-air stations below and above the
  selected frequency, shown in cyan.
- **Log** (`l`): a log-entry form that appends to a CSV file
  (`~/Documents/swl-log.csv` by default).
- **Update** (F5 or UPDATE): downloads a season (`a26`, `b26`, …) from
  eibispace.de, converts it to UTF-8 and re-extracts the transmitter sites. The
  download runs on a background thread, with progress shown in the messages pane.

## Command line

The terminal equivalents of the Python tool's `checksked` and `updatesked`:

```bash
swlsched check 9420     # every broadcast on 9420 kHz; ON AIR rows in green
swlsched update b26     # download season b26 into the data dir
```

`check` prints the same columns as `checksked`. `update` exits non-zero if any
file fails. Colour is only used on a terminal, and `NO_COLOR` turns it off.

## Keys

| Key | Action |
|---|---|
| `/` | Focus frequency field |
| Enter | Search (in a field) / open detail (on table) |
| ↑ ↓ PgUp PgDn Home End (or `j`/`k`) | Move selection |
| `t` `m` `z` `l` | Tune, map, zoom, log |
| F5 | Update schedules |
| Esc | Leave field / close dialog |
| `q`, Ctrl+Q | Quit |

## Build & run

```bash
cargo run --release
cargo run --release -- --host 192.168.1.50 --cat-port 4532   # saved to config
cargo run --release -- --cat-proto rigctld                    # tune sdroxide
cargo test                                # unit + headless UI tests
cargo test -- --ignored live_update       # downloads b26 from eibispace.de
```

Install: `cargo install --path .`, then optionally
`cp packaging/swlsched.desktop ~/.local/share/applications/`.

### Arch Linux

```bash
cd packaging/archlinux && makepkg -si
```

This builds the latest `main` from GitHub (push first to package your changes)
and installs `/usr/bin/swlsched`, a desktop entry, and the licenses. The version
comes from git, e.g. `0.1.0.r3.g1a2b3c4`.

## Files

| What | Where |
|---|---|
| Config (INI: `[qth]`, `[qth:label]`, `[radio]`, `[logging]`, `[map]`) | `~/.config/swlsched/swlconfig.conf` |
| Schedule data | `~/.local/share/swlsched/` |

On first run the config is copied from the Python tool's
`~/.config/eibi-swl/swlconfig.conf` if it exists, otherwise from
`data/swlconfig.conf.sample`. Schedule data is copied from
`~/.local/share/eibi-swl/` if present, otherwise from the b26 snapshot built into
the binary. The config format is the same as the Python tool's.

## Layout

```
src/main.rs     CLI args, subcommand dispatch, window setup
src/cli.rs      `check` and `update` subcommands
src/app.rs      UI: panels, table, modals, actions, key handling
src/theme.rs    palette, fonts, cut-corner frames, chips (from sdroxide)
src/sked.rs     ON AIR / NEXT arithmetic, haversine, bearing
src/data.rs     EiBi CSV, sites JSON, country/target/language lookups
src/update.rs   downloader + README §IV transmitter-site extractor
src/ipc.rs      CAT tune, FIFOs, map app launch
src/config.rs   INI read / section-preserving write
src/paths.rs    XDG paths and first-run seeding
data/           bundled country/target codes, sample config, b26 snapshot
assets/fonts/   Chakra Petch, Share Tech Mono (SIL OFL 1.1)
```

## License

GPLv3. The fonts are under the SIL Open Font License 1.1 (see `assets/fonts/`).
Schedule data © EiBi.
