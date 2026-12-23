#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
use presentator_visual_lab::host::{request_external_shutdown, run, HostOptions};
use std::path::PathBuf;

#[cfg(windows)]
fn main() {
    if let Err(error) = real_main() {
        eprintln!("PRESENTATOR_VISUAL_LAB FAIL: {error}");
        std::process::exit(2);
    }
}

#[cfg(windows)]
fn real_main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut exe = PathBuf::from("target/release/presentator.exe");
    let mut agents = 3usize;
    let mut engines = Vec::new();
    let mut monitor = None;
    let mut out_root = std::env::current_dir()
        .map_err(|error| error.to_string())?
        .join("target/test-results/visual-lab");
    let mut run_id = None;
    let mut port = None;
    let mut auto_start = true;
    let mut automation = false;
    let mut stop = None;
    while let Some(argument) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name}: требуется значение"));
        match argument.as_str() {
            "--exe" => exe = PathBuf::from(value("--exe")?),
            "--agents" => {
                agents = value("--agents")?
                    .parse()
                    .map_err(|_| "--agents: ожидалось число 1..3".to_string())?
            }
            "--engines" => {
                engines = value("--engines")?
                    .split(',')
                    .map(|engine| engine.trim().to_ascii_lowercase())
                    .filter(|engine| !engine.is_empty())
                    .collect()
            }
            "--monitor" => monitor = Some(value("--monitor")?),
            "--out" => out_root = PathBuf::from(value("--out")?),
            "--run-id" => run_id = Some(value("--run-id")?),
            "--port" => {
                port = Some(
                    value("--port")?
                        .parse::<u16>()
                        .ok()
                        .filter(|port| *port > 0)
                        .ok_or_else(|| "--port: ожидался порт 1..65535".to_string())?,
                )
            }
            "--no-start" => auto_start = false,
            "--automation" | "--embedded-player-probe" => automation = true,
            "--stop" => stop = Some(PathBuf::from(value("--stop")?)),
            "--help" | "-h" => {
                println!(
                    "presentator-test-lab --exe <presentator.exe> [--agents 1..3] [--engines pse,native,raster] \
                     [--monitor <device|index>] [--out <dir>] [--run-id <id>] [--port <port>] \
                     [--no-start] [--automation]\npresentator-test-lab --stop <run-dir>"
                );
                return Ok(());
            }
            other => return Err(format!("неизвестный аргумент: {other}")),
        }
    }
    if let Some(run_dir) = stop {
        request_external_shutdown(&run_dir)?;
        println!("PRESENTATOR_VISUAL_LAB shutdown requested: {}", run_dir.display());
        return Ok(());
    }
    if engines.is_empty() {
        engines = ["pse", "native", "raster"]
            .into_iter()
            .take(agents)
            .map(str::to_string)
            .collect();
    }
    let options = HostOptions {
        exe,
        agents,
        engines,
        monitor,
        out_root,
        run_id,
        port,
        auto_start,
        automation,
        environment: Vec::new(),
    };
    let code = run(options)?;
    if code != 0 {
        return Err(format!("Visual Lab завершилась с кодом {code}"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("presentator-test-lab доступен только в Windows");
    std::process::exit(2);
}
