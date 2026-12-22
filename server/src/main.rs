use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use ts2mp_server::announce::{self, Announcer, Registry};
use ts2mp_server::bans::Bans;
use ts2mp_server::console::Console;
use ts2mp_server::identity::{
    ACCEPTED_MOD_SHA256, ACCEPTED_MOD_VERSION, PLACEHOLDER_SHA256, SERVER_VERSION,
};
use ts2mp_server::server::{Server, ServerOptions, Timeouts};
use ts2mp_server::{config, console, discovery, log};

const SEND_BUFFER: usize = 1024 * 1024;

fn main() -> ExitCode {
    let dir = match program_dir() {
        Ok(dir) => dir,
        Err(e) => return fail_without_log(&e),
    };
    if let Err(e) = log::init(&dir) {
        return fail_without_log(&e);
    }
    ignore_background_input();
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(e) => return fail(&format!("cannot start: {e}")),
    };
    let result = runtime.block_on(run(&dir));
    runtime.shutdown_background();
    match result {
        Ok(()) => {
            log::flush();
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

async fn run(dir: &Path) -> Result<(), String> {
    log::line(&format!(
        "TS2MP server {SERVER_VERSION} (accepts mod {ACCEPTED_MOD_VERSION})"
    ));
    let Some((config, config_warnings)) = config::load_or_create(&dir.join("server.cfg"))? else {
        return Err(
            "Created server.cfg. Fill in game_version, then start the server again.".into(),
        );
    };
    config_warnings.iter().for_each(|w| warn(w));
    if lacks_release_checksum(ACCEPTED_MOD_SHA256, config.dev_mode) {
        return Err(
            "this build has no release mod checksum; set dev_mode = true for testing".into(),
        );
    }
    let bans = Bans::load(&dir.join("bans.json"))?;

    let (port, max_players, dev_mode, announce) = (
        config.port,
        config.max_players,
        config.dev_mode,
        config.announce,
    );
    let options = ServerOptions {
        config,
        tcp_addr: SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
        udp_addr: Some(SocketAddr::from((Ipv4Addr::UNSPECIFIED, discovery::PORT))),
        timeouts: Timeouts::default(),
        send_buffer: Some(SEND_BUFFER),
        bans,
    };
    let started = Instant::now();
    let (server, warnings) = Server::start(options).await?;
    let seconds = started.elapsed().as_secs_f64();
    warnings.iter().for_each(|w| warn(w));
    let (files, bytes) = server.hood_summary();
    let megabytes = bytes as f64 / (1024.0 * 1024.0);
    log::line(&format!(
        "Neighborhoods: {} neighborhoods, {files} files, {megabytes:.0} MB, hashed in {seconds:.1} s",
        server.neighborhood_count()
    ));
    log::line(&format!(
        "Discovery on UDP {}, game on TCP {}",
        discovery::PORT,
        server.tcp_port()
    ));
    if dev_mode {
        warn("dev_mode is on, the mod checksum is not checked");
    }
    let announcer = if announce { start_announcing() } else { None };
    let console = Console {
        players: server.players(),
        max: max_players,
        bans: server.bans(),
        recent_players: server.recent_players(),
    };

    tokio::select! {
        () = console::run(console) => {}
        () = interrupted() => {}
    }
    log::line("Stopping");
    match announcer {
        Some(announcer) => {
            let (withdrawn, ()) = tokio::join!(announcer.stop(), server.stop());
            if withdrawn {
                log::line("Removed from the public server list");
            }
        }
        None => server.stop().await,
    }
    Ok(())
}

fn lacks_release_checksum(sha256: &str, dev_mode: bool) -> bool {
    !dev_mode && sha256 == PLACEHOLDER_SHA256
}

fn start_announcing() -> Option<Announcer> {
    let variable = std::env::var(announce::URL_VARIABLE).ok();
    let (url, overridden) = announce::registry_url(variable.as_deref());
    let registry = match Registry::new(&url) {
        Ok(registry) => registry,
        Err(e) => {
            warn(&format!("the server is not announced: {e}"));
            return None;
        }
    };
    if overridden {
        log::line(&format!(
            "Announcing the server to the public server list at {url} ({} is set)",
            announce::URL_VARIABLE
        ));
    } else {
        log::line("Announcing the server to the public server list");
    }
    Some(Announcer::start(registry, announce::INTERVAL, |line| {
        log::line(&line);
    }))
}

fn program_dir() -> Result<PathBuf, String> {
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find the program folder: {e}"))?;
    exe.parent()
        .map(PathBuf::from)
        .ok_or_else(|| "cannot find the program folder".to_owned())
}

fn warn(text: &str) {
    log::at(log::Level::Warn, text);
}

fn fail(error: &str) -> ExitCode {
    log::at(log::Level::Error, error);
    log::flush();
    wait_for_enter();
    ExitCode::FAILURE
}

fn fail_without_log(error: &str) -> ExitCode {
    eprintln!("{error}");
    wait_for_enter();
    ExitCode::FAILURE
}

/// Windows closes a console window opened for the program as soon as it ends.
#[cfg(windows)]
fn wait_for_enter() {
    use std::io::IsTerminal;
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        println!("Press Enter to close.");
        let _ = stdin.read_line(&mut String::new());
    }
}

#[cfg(not(windows))]
fn wait_for_enter() {}

/// A background process that reads the terminal is stopped by SIGTTIN; ignored, the read fails
/// with EIO instead and the server runs without a console.
#[cfg(unix)]
fn ignore_background_input() {
    // SAFETY: SIG_IGN is a valid disposition for SIGTTIN.
    unsafe {
        libc::signal(libc::SIGTTIN, libc::SIG_IGN);
    }
}

#[cfg(not(unix))]
fn ignore_background_input() {}

/// Ctrl+C, or SIGTERM on Unix.
async fn interrupted() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                () = ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    ctrl_c().await;
}

async fn ctrl_c() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_placeholder_checksum_needs_dev_mode() {
        let release = "1f".repeat(32);
        assert!(lacks_release_checksum(PLACEHOLDER_SHA256, false));
        assert!(!lacks_release_checksum(PLACEHOLDER_SHA256, true));
        assert!(!lacks_release_checksum(&release, false));
        assert!(!lacks_release_checksum(&release, true));
    }
}
