mod app;
mod cli;
mod config;
mod data;
mod ipc;
mod paths;
mod sked;
mod theme;
mod update;

use app::{Options, SwlApp, VERSION};
use config::Ini;

const USAGE: &str = "\
swlsched — shortwave broadcast schedule dashboard (EiBi data)

Usage: swlsched [--host HOST] [--cat-port PORT] [--cat-proto P]   open the dashboard
       swlsched check <kHz>                     list broadcasts on a frequency
       swlsched update <season>                 download EiBi data (a26, b26, …)

Options:
  --host HOST       Radio CAT server host (saved to config)
  --cat-port PORT   Radio CAT server port (saved to config)
  --cat-proto P     kenwood (FA…;) or rigctld (sdroxide, hamlib) (saved to config)
  -V, --version     Print version
  -h, --help        Print this help

Keys: / search · ↑↓ move · Enter detail · t tune · m map · z zoom
      l log · F5 update · Esc unfocus/close · q quit";

fn main() -> std::process::ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match argv.first().map(String::as_str) {
        Some("check") => return cli::check(&argv[1..]),
        Some("update") => return cli::update(&argv[1..]),
        _ => {}
    }
    match gui() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("swlsched: {e}");
            std::process::ExitCode::from(1)
        }
    }
}

fn gui() -> eframe::Result {
    let mut host: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut proto: Option<ipc::CatProto> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) => (f.to_string(), Some(v.to_string())),
            None => (a.clone(), None),
        };
        let mut value = |name: &str| {
            inline.clone().or_else(|| args.next()).unwrap_or_else(|| {
                eprintln!("{name} needs a value");
                std::process::exit(2)
            })
        };
        match flag.as_str() {
            "--host" => host = Some(value("--host")),
            "--cat-port" => {
                let v = value("--cat-port");
                port = Some(v.parse().unwrap_or_else(|_| {
                    eprintln!("invalid port: {v}");
                    std::process::exit(2)
                }));
            }
            "--cat-proto" => {
                let v = value("--cat-proto");
                proto = Some(ipc::CatProto::parse(&v).unwrap_or_else(|| {
                    eprintln!("invalid CAT protocol: {v} (kenwood or rigctld)");
                    std::process::exit(2)
                }));
            }
            "-V" | "--version" => {
                println!("swlsched {VERSION}");
                return Ok(());
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => {
                eprintln!("unknown argument: {other}\n\n{USAGE}");
                std::process::exit(2);
            }
        }
    }

    let config_path = paths::config_file();
    let ini = Ini::load(&config_path);
    let radio_host = host.clone().unwrap_or_else(|| ini.get("radio", "host").unwrap_or("localhost").to_string());
    let radio_port = port.unwrap_or_else(|| ini.get("radio", "port").and_then(|p| p.parse().ok()).unwrap_or(4532));
    let radio_proto = proto.unwrap_or_else(|| match ini.get("radio", "protocol") {
        None => ipc::CatProto::Kenwood,
        Some(v) => ipc::CatProto::parse(v).unwrap_or_else(|| {
            eprintln!("warning: unknown [radio] protocol {v:?}, using kenwood");
            ipc::CatProto::Kenwood
        }),
    });
    if (host.is_some() || port.is_some() || proto.is_some())
        && let Err(e) = config::save_section(
            &config_path,
            "radio",
            &[
                ("host", radio_host.clone()),
                ("port", radio_port.to_string()),
                ("protocol", radio_proto.name().to_string()),
            ],
        ) {
            eprintln!("warning: could not save radio config: {e}");
        }

    let data_dir = paths::data_dir();

    let native = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(format!("SWL Schedule v{VERSION}"))
            .with_app_id("swlsched")
            .with_inner_size([1320.0, 780.0])
            .with_min_inner_size([900.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "swlsched",
        native,
        Box::new(move |cc| Ok(Box::new(SwlApp::new(cc, Options { radio_proto, radio_host, radio_port, config_path, data_dir })))),
    )
}
