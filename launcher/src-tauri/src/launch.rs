use std::io;
use std::path::Path;
use std::process::{Child, Command};

use serde::Serialize;

use crate::game::exe_path;
use crate::handoff::{Handoff, handoff_path, write_handoff};
use crate::packs::ep_arg;

pub const STEAM_APP_ID: &str = "3314070";
pub const GAME_EXE: &str = "Sims2EP9.exe";
const STEAM_EXE: &str = "steam.exe";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum LaunchError {
    SteamNotRunning,
    GameAlreadyRunning,
    ExeMissing,
    Io(String),
}

impl From<io::Error> for LaunchError {
    fn from(e: io::Error) -> Self {
        LaunchError::Io(e.to_string())
    }
}

pub trait ProcessProbe {
    fn is_running(&self, exe_name: &str) -> bool;
}

pub struct SysProbe;

impl ProcessProbe for SysProbe {
    fn is_running(&self, exe_name: &str) -> bool {
        use sysinfo::{ProcessRefreshKind, RefreshKind, System};
        let Ok(sys) = System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing())) else {
            return false;
        };
        sys.processes().values().any(|p| p.name().to_string_lossy().eq_ignore_ascii_case(exe_name))
    }
}

pub fn ensure_steam_appid(exe_dir: &Path) -> io::Result<()> {
    let file = exe_dir.join("steam_appid.txt");
    if std::fs::read(&file).ok().as_deref() == Some(STEAM_APP_ID.as_bytes()) {
        return Ok(());
    }
    std::fs::write(file, STEAM_APP_ID)
}

pub fn launch(dir: &Path, disabled: &[u8], handoff: &Handoff, probe: &dyn ProcessProbe) -> Result<Child, LaunchError> {
    launch_with(dir, disabled, handoff, &handoff_path(), probe)
}

fn launch_with(dir: &Path, disabled: &[u8], handoff: &Handoff, handoff_file: &Path, probe: &dyn ProcessProbe) -> Result<Child, LaunchError> {
    let exe = exe_path(dir);
    if !exe.is_file() {
        return Err(LaunchError::ExeMissing);
    }
    // Without Steam running, the SteamStub wrapper restarts the game through Steam and drops our arguments.
    if !probe.is_running(STEAM_EXE) {
        return Err(LaunchError::SteamNotRunning);
    }
    if probe.is_running(GAME_EXE) {
        return Err(LaunchError::GameAlreadyRunning);
    }
    let exe_dir = exe.parent().expect("exe has a parent");
    // steam_appid.txt next to the exe makes SteamStub keep our command line (verified 2026-12-21).
    ensure_steam_appid(exe_dir)?;
    write_handoff(handoff_file, handoff)?;
    Ok(Command::new(&exe).arg(ep_arg(disabled)).current_dir(exe_dir).spawn()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handoff::HANDOFF_VERSION;
    use std::fs;

    struct FakeProbe {
        running: Vec<&'static str>,
    }

    impl ProcessProbe for FakeProbe {
        fn is_running(&self, exe_name: &str) -> bool {
            self.running.iter().any(|r| r.eq_ignore_ascii_case(exe_name))
        }
    }

    fn handoff() -> Handoff {
        Handoff {
            v: HANDOFF_VERSION,
            server: "a:1".into(),
            nickname: "abc".into(),
            disabled_packs: vec![],
            launcher_version: "0.1.0".into(),
            password: String::new(),
        }
    }

    fn fake_game() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("EP9").join("TSBin")).unwrap();
        fs::write(exe_path(tmp.path()), b"").unwrap();
        tmp
    }

    #[test]
    fn launch_refuses_when_steam_not_running() {
        let game = fake_game();
        let hf = game.path().join("handoff.json");
        let r = launch_with(game.path(), &[], &handoff(), &hf, &FakeProbe { running: vec![] });
        assert_eq!(r.err(), Some(LaunchError::SteamNotRunning));
        assert!(!game.path().join("EP9").join("TSBin").join("steam_appid.txt").exists());
        assert!(!hf.exists());
    }

    #[test]
    fn launch_refuses_when_game_running() {
        let game = fake_game();
        let hf = game.path().join("handoff.json");
        let r = launch_with(
            game.path(),
            &[],
            &handoff(),
            &hf,
            &FakeProbe {
                running: vec!["steam.exe", "Sims2EP9.exe"],
            },
        );
        assert_eq!(r.err(), Some(LaunchError::GameAlreadyRunning));
        assert!(!hf.exists());
    }

    #[test]
    fn launch_refuses_when_exe_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("handoff.json");
        let r = launch_with(tmp.path(), &[], &handoff(), &hf, &FakeProbe { running: vec!["Steam.exe"] });
        assert_eq!(r.err(), Some(LaunchError::ExeMissing));
    }

    #[test]
    fn ensure_steam_appid_writes_exact_content() {
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("steam_appid.txt");
        fs::write(&f, "123\r\n").unwrap();
        ensure_steam_appid(tmp.path()).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"3314070");
        let before = fs::metadata(&f).unwrap().modified().unwrap();
        ensure_steam_appid(tmp.path()).unwrap();
        assert_eq!(fs::metadata(&f).unwrap().modified().unwrap(), before);
    }

    #[test]
    #[ignore]
    fn launches_real_game() {
        let dir = crate::game::find_install_dir().unwrap();
        let mut child = launch(&dir, &[], &handoff(), &SysProbe).unwrap();
        println!("pid = {}", child.id());
        std::thread::sleep(std::time::Duration::from_secs(20));
        let _ = child.try_wait();
    }
}
