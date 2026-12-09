//! Talking to the outside world: CAT tuning, the SWLDemodTool and map
//! FIFOs, and launching the map app (swlmap by default, or azmap-gtk; both
//! read the same `azmap-target.fifo`).

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::paths::runtime_dir;

pub fn azmap_fifo() -> PathBuf {
    runtime_dir().join("azmap-target.fifo")
}
pub fn demod_fifo() -> PathBuf {
    runtime_dir().join("swldemod-station.fifo")
}

/// Send `FA<hz:011>;` to a Kenwood-style CAT server.
pub fn tune(host: &str, port: u16, freq_hz: u64) -> Result<(), String> {
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("{host}:{port}: {e}"))?
        .next()
        .ok_or_else(|| format!("{host}:{port}: no address"))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("CAT {host}:{port}: {e}"))?;
    s.set_write_timeout(Some(Duration::from_secs(2))).ok();
    s.write_all(format!("FA{freq_hz:011};").as_bytes()).map_err(|e| format!("CAT write: {e}"))
}

/// Write one line to a FIFO without blocking. Fails (ENXIO) when nobody is
/// reading, which is how we detect that the peer isn't running.
pub fn fifo_send(path: &PathBuf, line: &str) -> bool {
    let Ok(mut f) = OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(path) else {
        return false;
    };
    matches!(f.write(line.as_bytes()), Ok(n) if n == line.len())
}

pub struct MapTarget {
    pub lat: f64,
    pub lon: f64,
    /// `Station (freq kHz)`
    pub name: String,
    /// `station|freq kHz|country|site|lang|target`
    pub detail: String,
}

impl MapTarget {
    pub fn fifo_line(&self) -> String {
        format!("{},{},{}|{}\n", self.lat, self.lon, self.name, self.detail)
    }
}

const AZMAP_STARTUP: Duration = Duration::from_secs(3);

/// Default map program; `[map] command` in the config overrides it.
pub const DEFAULT_MAP_CMD: &str = "swlmap";

/// Launch the map app `prog` (swlmap or azmap-gtk — same CLI) detached, in
/// its own session. The center is deliberately not passed — the map reads it
/// from its own config. A watcher thread reaps the child and reports an
/// error through `errors` only if it dies during startup.
pub fn launch_map(prog: &str, t: &MapTarget, errors: Sender<String>, wake: impl Fn() + Send + 'static) {
    let prog = prog.to_string();
    let mut errfile = match tempfile() {
        Ok(f) => f,
        Err(e) => {
            let _ = errors.send(format!("{prog}: {e}"));
            return;
        }
    };
    let stderr = match errfile.try_clone() {
        Ok(f) => Stdio::from(f),
        Err(_) => Stdio::null(),
    };
    let mut cmd = Command::new(&prog);
    cmd.arg(t.lat.to_string())
        .arg(t.lon.to_string())
        .arg("-t")
        .arg(&t.name)
        .arg("-d")
        .arg(&t.detail)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr);
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let _ = errors.send(format!("{prog} not found on PATH."));
            wake();
            return;
        }
        Err(e) => {
            let _ = errors.send(format!("{prog}: {e}"));
            wake();
            return;
        }
    };
    std::thread::spawn(move || {
        let started = Instant::now();
        let status = child.wait();
        if started.elapsed() >= AZMAP_STARTUP {
            return;
        }
        let mut err = String::new();
        let _ = errfile.seek(SeekFrom::Start(0));
        let _ = errfile.read_to_string(&mut err);
        let err = err.trim();
        let failed = status.as_ref().map(|s| !s.success()).unwrap_or(true);
        if failed || !err.is_empty() {
            let reason = if !err.is_empty() {
                err.to_string()
            } else {
                match status {
                    Ok(s) => format!("exit {s}"),
                    Err(e) => e.to_string(),
                }
            };
            let _ = errors.send(format!("{prog} failed: {reason}"));
            wake();
        }
    });
}

/// An anonymous temp file (unlinked right after creation).
fn tempfile() -> std::io::Result<std::fs::File> {
    let dir = std::env::temp_dir();
    for n in 0..100u32 {
        let p = dir.join(format!("swlsched-map-{}-{n}", std::process::id()));
        match OpenOptions::new().read(true).write(true).create_new(true).open(&p) {
            Ok(f) => {
                let _ = std::fs::remove_file(&p);
                return Ok(f);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("could not create temp file"))
}

#[cfg(test)]
mod tests {

    #[test]
    fn launch_map_passes_azmap_cli() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("swlsched-maptest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("args");
        let stub = dir.join("fake-map");
        std::fs::write(&stub, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\n", out.display())).unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = MapTarget {
            lat: 52.3,
            lon: 5.1,
            name: "R. NL (6020 kHz)".into(),
            detail: "R. NL|6020 kHz|HOL|Flevoland|E|NAm".into(),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        launch_map(stub.to_str().unwrap(), &t, tx.clone(), || {});
        let deadline = Instant::now() + Duration::from_secs(3);
        while !out.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        let args = std::fs::read_to_string(&out).unwrap();
        assert_eq!(args, "52.3\n5.1\n-t\nR. NL (6020 kHz)\n-d\nR. NL|6020 kHz|HOL|Flevoland|E|NAm\n");
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err(), "no error expected");

        launch_map("swlsched-no-such-map", &t, tx, || {});
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), "swlsched-no-such-map not found on PATH.");
        let _ = std::fs::remove_dir_all(&dir);
    }
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn tune_sends_kenwood_fa() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = String::new();
            s.read_to_string(&mut buf).unwrap();
            buf
        });
        tune("127.0.0.1", port, 9_420_000).unwrap();
        assert_eq!(h.join().unwrap(), "FA00009420000;");
    }

    #[test]
    fn tune_reports_refused() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(tune("127.0.0.1", port, 1).is_err());
    }

    #[test]
    fn fifo_needs_a_reader() {
        let p = std::env::temp_dir().join(format!("swlsched-fifo-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let c = std::ffi::CString::new(p.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert!(!fifo_send(&p, "x\n"), "no reader → not delivered");
        let mut reader = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&p).unwrap();
        let t = MapTarget { lat: 52.5, lon: -1.25, name: "BBC (9410 kHz)".into(), detail: "BBC|9410 kHz|G|Woofferton|E|Eu".into() };
        assert!(fifo_send(&p, &t.fifo_line()));
        let mut got = String::new();
        reader.read_to_string(&mut got).unwrap();
        assert_eq!(got, "52.5,-1.25,BBC (9410 kHz)|BBC|9410 kHz|G|Woofferton|E|Eu\n");
        let _ = std::fs::remove_file(&p);
    }
}
