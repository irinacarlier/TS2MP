use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::discovery::{self, DISCOVER_TIMEOUT, ServerInfo};
use crate::game::{self, GameError, GameInfo};
use crate::handoff::{HANDOFF_VERSION, Handoff};
use crate::launch::{self, SysProbe};
use crate::packs::{self, PACKS, REQUIRED};
use crate::registry;
use crate::settings::{self, Settings};
use crate::updates::{self, Release};

pub const GAME_EXITED_EVENT: &str = "game-exited";

#[derive(Debug, Clone, Serialize)]
pub struct PackDto {
    pub number: u8,
    pub folder: String,
    pub name: String,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppState {
    pub settings: Settings,
    pub game: Option<GameInfo>,
    pub game_error: Option<GameError>,
    pub mod_version: Option<String>,
    pub packs: Vec<PackDto>,
}

fn resolve_game(s: &Settings) -> Result<GameInfo, GameError> {
    match s.game_dir.clone().or_else(game::find_install_dir) {
        Some(dir) => game::validate_game_dir(&dir),
        None => Err(GameError::ExeMissing),
    }
}

pub(crate) fn packs_for(language: &str, installed: &[String]) -> Vec<PackDto> {
    let idx = packs::LANGUAGES
        .iter()
        .position(|l| *l == language)
        .or_else(|| packs::LANGUAGES.iter().position(|l| *l == "en"))
        .unwrap_or(0);
    PACKS
        .iter()
        .filter(|p| !p.kit)
        .map(|p| PackDto {
            number: p.number,
            folder: p.folder.to_string(),
            name: p.names[idx].to_string(),
            installed: installed.iter().any(|f| f == p.folder),
        })
        .collect()
}

pub(crate) fn sanitize_disabled(disabled: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = disabled
        .iter()
        .copied()
        .filter(|n| (1..=31).contains(n) && *n != REQUIRED && !packs::is_kit(*n))
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn mod_version(game: &GameInfo) -> Option<String> {
    // Dev builds only: pretend a mod version is installed ("none" pretends it is missing), to preview the UI either way.
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("TS2MP_FAKE_MOD_VERSION") {
        return (v != "none").then_some(v);
    }
    game::file_version(&game::mod_dll_path(&game.dir))
}

#[tauri::command]
pub fn get_state() -> AppState {
    let settings = settings::load(&settings::settings_path());
    let resolved = resolve_game(&settings);
    let packs = resolved
        .as_ref()
        .map(|g| packs_for(&settings.language, &g.installed_pack_folders))
        .unwrap_or_default();
    let mod_version = resolved.as_ref().ok().and_then(mod_version);
    let (game, game_error) = match resolved {
        Ok(g) => (Some(g), None),
        Err(e) => (None, Some(e)),
    };
    AppState {
        settings,
        game,
        game_error,
        mod_version,
        packs,
    }
}

#[tauri::command]
pub fn save_settings(settings: Settings) -> Result<(), String> {
    settings::save(&settings::settings_path(), &settings).map_err(|e| e.to_string())
}

/// Ok(None) = dialog cancelled. Err = folder chosen but not a valid install (GameError name).
#[tauri::command]
pub async fn pick_game_dir(app: AppHandle) -> Result<Option<GameInfo>, GameError> {
    let Some(picked) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let Ok(dir) = picked.into_path() else { return Err(GameError::ExeMissing) };
    let info = game::validate_game_dir(&dir)?;
    let path = settings::settings_path();
    let mut s = settings::load(&path);
    s.game_dir = Some(dir);
    let _ = settings::save(&path, &s);
    Ok(Some(info))
}

#[tauri::command]
pub async fn discover() -> Vec<ServerInfo> {
    discovery::discover_lan(DISCOVER_TIMEOUT).await
}

/// Internet servers from the online list. Err("RegistryUnavailable") when the list cannot be read.
#[tauri::command]
pub async fn discover_online() -> Result<Vec<ServerInfo>, String> {
    let ips = registry::fetch_list().await.ok_or_else(|| "RegistryUnavailable".to_string())?;
    Ok(discovery::discover_online(&ips, DISCOVER_TIMEOUT).await)
}

#[tauri::command]
pub async fn query_server(host: String) -> Option<ServerInfo> {
    discovery::query(&host, DISCOVER_TIMEOUT).await
}

/// Error strings are stable keys the front end translates.
/// Protocol v2 limit on the password sent in `hello`.
const PASSWORD_MAX: usize = 64;

#[tauri::command]
pub fn join_server(app: AppHandle, server: String, disabled: Vec<u8>, password: String) -> Result<(), String> {
    let s = settings::load(&settings::settings_path());
    if !settings::validate_nickname(&s.nickname) {
        return Err("NicknameInvalid".into());
    }
    if password.chars().count() > PASSWORD_MAX {
        return Err("PasswordTooLong".into());
    }
    let game = resolve_game(&s).map_err(|_| "GameNotFound".to_string())?;
    let disabled = sanitize_disabled(&disabled);
    let handoff = Handoff {
        v: HANDOFF_VERSION,
        server,
        nickname: s.nickname.trim().to_string(),
        disabled_packs: disabled.clone(),
        launcher_version: env!("CARGO_PKG_VERSION").to_string(),
        password,
    };
    let mut child = launch::launch(&game.dir, &disabled, &handoff, &SysProbe).map_err(|e| match e {
        launch::LaunchError::Io(_) => "Io".to_string(),
        other => format!("{other:?}"),
    })?;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    std::thread::spawn(move || {
        let _ = child.wait();
        let _ = app.emit(GAME_EXITED_EVENT, ());
        show_main_window(&app);
    });
    Ok(())
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// `-prerelease` (or `--prerelease`) on the launcher command line offers pre-release updates.
fn wants_prereleases(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().skip(1).any(|a| a.trim_start_matches('-').eq_ignore_ascii_case("prerelease"))
}

#[tauri::command]
pub async fn check_update() -> Result<Option<updates::Update>, String> {
    let s = settings::load(&settings::settings_path());
    let current = resolve_game(&s).ok().and_then(|g| mod_version(&g));
    let releases = updates::fetch_releases().await.map_err(|_| "Network".to_string())?;
    let Some(mut update) = updates::pick_combined(&releases, current.as_deref(), env!("CARGO_PKG_VERSION"), wants_prereleases(std::env::args())) else {
        return Ok(None);
    };
    if let Some(url) = update.banner_url.clone() {
        update.banner = updates::fetch_banner(&url).await;
    }
    Ok(Some(update))
}

/// Installs the DLL part, then the launcher part. Returns "Restarting" when the launcher installer was started and the app is closing.
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle, version: String) -> Result<String, String> {
    let err = |e: updates::UpdateError| match e {
        updates::UpdateError::GameRunning => "GameRunning".to_string(),
        updates::UpdateError::Network(_) => "Network".to_string(),
        updates::UpdateError::Io(_) => "Io".to_string(),
    };
    let s = settings::load(&settings::settings_path());
    let game = resolve_game(&s).ok();
    let current = game.as_ref().and_then(mod_version);
    let releases = updates::fetch_releases().await.map_err(err)?;
    let update = updates::pick_combined(&releases, current.as_deref(), env!("CARGO_PKG_VERSION"), wants_prereleases(std::env::args()))
        .filter(|u| u.version == version)
        .ok_or_else(|| "Network".to_string())?;
    if let Some(mod_version) = &update.mod_version {
        let dir: PathBuf = game.ok_or_else(|| "GameNotFound".to_string())?.dir;
        let release: Release = updates::release_for_version(&releases, mod_version).ok_or_else(|| "Network".to_string())?;
        updates::install(&dir, &release, &SysProbe).await.map_err(err)?;
    }
    if let Some(launcher_version) = &update.launcher_version {
        let launcher = updates::launcher_release_for_version(&releases, launcher_version).ok_or_else(|| "Network".to_string())?;
        let installer = updates::download_installer(&launcher).await.map_err(err)?;
        // NSIS flags from the Tauri installer template: /P passive (progress only), /R relaunch when done.
        std::process::Command::new(installer).args(["/P", "/R"]).spawn().map_err(|_| "Io".to_string())?;
        app.exit(0);
        return Ok("Restarting".to_string());
    }
    Ok("Done".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prerelease_flag_accepts_dash_and_double_dash() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(wants_prereleases(args(&["TS2MP.exe", "-prerelease"])));
        assert!(wants_prereleases(args(&["TS2MP.exe", "--PreRelease"])));
        assert!(!wants_prereleases(args(&["TS2MP.exe"])));
        assert!(!wants_prereleases(args(&["-prerelease"])), "argv[0] is the program, not a flag");
    }

    #[test]
    fn packs_for_uses_language_and_installed_folders() {
        let installed = vec!["EP1".to_string(), "EP2".to_string()];
        let fr = packs_for("fr", &installed);
        assert_eq!(fr.len(), 8, "kits are always on and hidden");
        assert_eq!(fr[0].name, "Académie");
        assert!(fr[0].installed);
        assert_eq!(fr.iter().filter(|p| p.installed).count(), 2);
        assert_eq!(packs_for("en", &installed)[0].name, "University");
        assert_eq!(packs_for("es", &installed)[0].name, "Universitarios");
        assert_eq!(packs_for("de", &installed)[0].name, "Wilde Campus-Jahre");
        assert_eq!(packs_for("xx", &installed)[0].name, "University");
    }

    #[test]
    fn sanitize_disabled_drops_17_out_of_range_and_duplicates() {
        assert_eq!(sanitize_disabled(&[4, 17, 0, 32, 1, 4, 9, 15]), vec![1, 4]);
    }
}
