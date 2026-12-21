use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::game::mod_dll_path;
use crate::launch::{GAME_EXE, ProcessProbe};

pub const MOD_REPO: &str = "irinacarlier/TS2MP";
pub const DLL_ASSET: &str = "TSAutomation.dll";
const BANNER_ASSETS: [&str; 3] = ["banner.png", "banner.jpg", "banner.jpeg"];
const INSTALLER_SUFFIX: &str = "-setup.exe";
const MAX_BANNER_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub title: String,
    pub notes: String,
    pub prerelease: bool,
    pub dll_url: String,
    #[serde(default)]
    pub dll_sha_url: Option<String>,
    #[serde(default)]
    pub banner_url: Option<String>,
    /// `data:` URL of the banner, filled by the backend so the webview never fetches remote images.
    #[serde(default)]
    pub banner: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LauncherRelease {
    pub version: String,
    pub page_url: String,
    pub installer_url: String,
    pub installer_sha_url: Option<String>,
}

/// What the banner shows: the newest release that updates the DLL, the launcher, or both.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Update {
    pub version: String,
    pub title: String,
    pub notes: String,
    pub prerelease: bool,
    pub page_url: String,
    pub banner_url: Option<String>,
    /// `data:` URL of the banner, filled by the backend so the webview never fetches remote images.
    pub banner: Option<String>,
    pub mod_version: Option<String>,
    pub launcher_version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhAsset {
    pub name: String,
    pub browser_download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhRelease {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    pub prerelease: bool,
    pub draft: bool,
    #[serde(default)]
    pub assets: Vec<GhAsset>,
    #[serde(default)]
    pub html_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum UpdateError {
    GameRunning,
    Network(String),
    Io(String),
}

/// Each downloaded file must come with `<file>.sha256` in the same release.
fn checksum_url(r: &GhRelease, file: &str) -> Option<String> {
    let name = format!("{file}.sha256");
    r.assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&name))
        .map(|a| a.browser_download_url.clone())
}

/// `expected` is the checksum file: the hex digest first, as written by sha256sum or Get-FileHash.
fn check_sha256(bytes: &[u8], expected: &str) -> Result<(), UpdateError> {
    use sha2::{Digest, Sha256};
    let want = expected.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if want.len() != 64 || !want.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(UpdateError::Io("invalid checksum file".into()));
    }
    let got: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if got == want {
        Ok(())
    } else {
        Err(UpdateError::Io("checksum mismatch".into()))
    }
}

async fn download(url: &str) -> Result<Vec<u8>, UpdateError> {
    #[cfg(debug_assertions)]
    if let Some(path) = url.strip_prefix("file:///") {
        return std::fs::read(path).map_err(|e| UpdateError::Io(e.to_string()));
    }
    let net = |e: reqwest::Error| UpdateError::Network(e.to_string());
    let bytes = client()?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(net)?
        .bytes()
        .await
        .map_err(net)?;
    Ok(bytes.to_vec())
}

/// Downloads `url` and refuses it unless it matches the checksum file at `sha_url`.
async fn download_verified(url: &str, sha_url: Option<&str>) -> Result<Vec<u8>, UpdateError> {
    let sha_url = sha_url.ok_or_else(|| UpdateError::Io("release has no checksum file".into()))?;
    let expected = String::from_utf8_lossy(&download(sha_url).await?).into_owned();
    let bytes = download(url).await?;
    check_sha256(&bytes, &expected)?;
    Ok(bytes)
}

fn parse_version(s: &str) -> Option<semver::Version> {
    semver::Version::parse(s.trim().trim_start_matches(['v', 'V'])).ok()
}

pub fn pick_update(releases: &[GhRelease], current: Option<&str>, include_pre: bool) -> Option<Release> {
    let current = current.and_then(parse_version);
    releases
        .iter()
        .filter(|r| !r.draft && (include_pre || !r.prerelease))
        .filter_map(|r| {
            let asset = r.assets.iter().find(|a| a.name.eq_ignore_ascii_case(DLL_ASSET))?;
            Some((parse_version(&r.tag_name)?, r, asset))
        })
        .filter(|(v, _, _)| current.as_ref().is_none_or(|c| v > c))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(v, r, asset)| Release {
            version: v.to_string(),
            title: r.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| r.tag_name.clone()),
            notes: r.body.clone().unwrap_or_default(),
            prerelease: r.prerelease,
            dll_url: asset.browser_download_url.clone(),
            dll_sha_url: checksum_url(r, &asset.name),
            banner_url: r
                .assets
                .iter()
                .find(|a| BANNER_ASSETS.iter().any(|b| a.name.eq_ignore_ascii_case(b)))
                .map(|a| a.browser_download_url.clone()),
            banner: None,
        })
}

pub fn pick_launcher_update(releases: &[GhRelease], current: &str, include_pre: bool) -> Option<LauncherRelease> {
    let current = parse_version(current)?;
    releases
        .iter()
        .filter(|r| !r.draft && (include_pre || !r.prerelease))
        .filter_map(|r| {
            let asset = r.assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(INSTALLER_SUFFIX))?;
            Some((parse_version(&r.tag_name)?, r, asset))
        })
        .filter(|(v, _, _)| *v > current)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(v, r, a)| LauncherRelease {
            version: v.to_string(),
            page_url: r.html_url.clone(),
            installer_url: a.browser_download_url.clone(),
            installer_sha_url: checksum_url(r, &a.name),
        })
}

pub fn pick_combined(releases: &[GhRelease], mod_current: Option<&str>, launcher_current: &str, include_pre: bool) -> Option<Update> {
    let m = pick_update(releases, mod_current, include_pre);
    let l = pick_launcher_update(releases, launcher_current, include_pre);
    let shown = [m.as_ref().map(|r| r.version.clone()), l.as_ref().map(|r| r.version.clone())]
        .into_iter()
        .flatten()
        .filter_map(|v| parse_version(&v))
        .max()?;
    let r = releases.iter().find(|r| !r.draft && parse_version(&r.tag_name).as_ref() == Some(&shown))?;
    Some(Update {
        version: shown.to_string(),
        title: r.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| r.tag_name.clone()),
        notes: r.body.clone().unwrap_or_default(),
        prerelease: r.prerelease,
        page_url: r.html_url.clone(),
        banner_url: r
            .assets
            .iter()
            .find(|a| BANNER_ASSETS.iter().any(|b| a.name.eq_ignore_ascii_case(b)))
            .map(|a| a.browser_download_url.clone()),
        banner: None,
        mod_version: m.map(|r| r.version),
        launcher_version: l.map(|r| r.version),
    })
}

pub fn image_data_url(bytes: &[u8]) -> Option<String> {
    use base64::Engine;
    let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else {
        return None;
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

pub async fn fetch_banner(url: &str) -> Option<String> {
    #[cfg(debug_assertions)]
    if let Some(path) = url.strip_prefix("file:///") {
        return image_data_url(&std::fs::read(path).ok()?);
    }
    let bytes = client().ok()?.get(url).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    if bytes.len() > MAX_BANNER_BYTES {
        return None;
    }
    image_data_url(&bytes)
}

pub fn release_for_version(releases: &[GhRelease], version: &str) -> Option<Release> {
    let wanted = parse_version(version)?;
    releases
        .iter()
        .filter(|r| !r.draft && parse_version(&r.tag_name).as_ref() == Some(&wanted))
        .find_map(|r| pick_update(std::slice::from_ref(r), None, true))
}

pub fn launcher_release_for_version(releases: &[GhRelease], version: &str) -> Option<LauncherRelease> {
    let wanted = parse_version(version)?;
    releases
        .iter()
        .filter(|r| !r.draft && parse_version(&r.tag_name).as_ref() == Some(&wanted))
        .find_map(|r| pick_launcher_update(std::slice::from_ref(r), "0.0.0", true))
}

fn client() -> Result<reqwest::Client, UpdateError> {
    reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("ts2mp-launcher/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| UpdateError::Network(e.to_string()))
}

pub async fn fetch_releases() -> Result<Vec<GhRelease>, UpdateError> {
    #[cfg(debug_assertions)]
    if let Ok(path) = std::env::var("TS2MP_FAKE_RELEASES") {
        let raw = std::fs::read_to_string(path).map_err(|e| UpdateError::Io(e.to_string()))?;
        return serde_json::from_str(&raw).map_err(|e| UpdateError::Io(e.to_string()));
    }
    let url = format!("https://api.github.com/repos/{MOD_REPO}/releases");
    let net = |e: reqwest::Error| UpdateError::Network(e.to_string());
    client()?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(net)?
        .json()
        .await
        .map_err(net)
}

pub async fn install(dir: &Path, rel: &Release, probe: &(dyn ProcessProbe + Sync)) -> Result<(), UpdateError> {
    if probe.is_running(GAME_EXE) {
        return Err(UpdateError::GameRunning);
    }
    let bytes = download_verified(&rel.dll_url, rel.dll_sha_url.as_deref()).await?;
    if probe.is_running(GAME_EXE) {
        return Err(UpdateError::GameRunning);
    }
    replace_dll(dir, &bytes)
}

fn save_installer(dir: &Path, bytes: &[u8]) -> Result<std::path::PathBuf, UpdateError> {
    if !bytes.starts_with(b"MZ") || pelite::PeFile::from_bytes(bytes).is_err() {
        return Err(UpdateError::Io("downloaded file is not an executable".into()));
    }
    // Unique name: an older installer may still be running and lock its file.
    let path = dir.join(format!("TS2MP-setup-{}.exe", std::process::id()));
    std::fs::write(&path, bytes).map_err(|e| UpdateError::Io(e.to_string()))?;
    Ok(path)
}

/// Downloads the launcher installer into the temp folder and returns its path.
pub async fn download_installer(rel: &LauncherRelease) -> Result<std::path::PathBuf, UpdateError> {
    let bytes = download_verified(&rel.installer_url, rel.installer_sha_url.as_deref()).await?;
    save_installer(&std::env::temp_dir(), &bytes)
}

fn replace_dll(dir: &Path, bytes: &[u8]) -> Result<(), UpdateError> {
    let io = |e: std::io::Error| UpdateError::Io(e.to_string());
    if !bytes.starts_with(b"MZ") || pelite::PeFile::from_bytes(bytes).is_err() {
        return Err(UpdateError::Io("downloaded file is not a DLL".into()));
    }
    let dll = mod_dll_path(dir);
    let tmp = dll.with_extension("dll.new");
    std::fs::write(&tmp, bytes).map_err(io)?;
    std::fs::rename(&tmp, &dll).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn releases() -> Vec<GhRelease> {
        serde_json::from_str(
            r#"[
            {"tag_name":"v1.6.0-beta.1","name":"Beta","body":"b","prerelease":true,"draft":false,
             "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/160b"}]},
            {"tag_name":"v1.7.0","name":"Draft","body":"","prerelease":false,"draft":true,
             "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/170"}]},
            {"tag_name":"v1.8.0","name":"No dll","body":"","prerelease":false,"draft":false,
             "assets":[{"name":"notes.txt","browser_download_url":"https://x/180"}]},
            {"tag_name":"v1.5.0","name":"Lots","body":"Notes 1.5","prerelease":false,"draft":false,
             "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/150"}]},
            {"tag_name":"1.4.9","name":null,"body":null,"prerelease":false,"draft":false,
             "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/149"}]},
            {"tag_name":"v1.4.1","name":"Old","body":"","prerelease":false,"draft":false,
             "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/141"}]}
        ]"#,
        )
        .unwrap()
    }

    #[test]
    fn pick_update_reads_optional_banner_asset() {
        let raw = r#"[{"tag_name":"v2.0.0","name":"New","body":"","prerelease":false,"draft":false,
            "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/dll"},
                      {"name":"Banner.JPG","browser_download_url":"https://x/banner"}]}]"#;
        let rel: Vec<GhRelease> = serde_json::from_str(raw).unwrap();
        assert_eq!(pick_update(&rel, None, false).unwrap().banner_url.as_deref(), Some("https://x/banner"));
        assert_eq!(pick_update(&releases(), None, false).unwrap().banner_url, None);
    }

    #[test]
    fn pick_launcher_update_needs_newer_installer() {
        let raw = r#"[
            {"tag_name":"v0.3.0","name":"","body":"","prerelease":true,"draft":false,"html_url":"https://gh/pre",
             "assets":[{"name":"TS2MP_0.3.0_x64-setup.exe","browser_download_url":"https://x/s3"}]},
            {"tag_name":"v0.2.0","name":"","body":"","prerelease":false,"draft":false,"html_url":"https://gh/020",
             "assets":[{"name":"TS2MP_0.2.0_x64-setup.exe","browser_download_url":"https://x/s2"}]},
            {"tag_name":"v0.9.0","name":"","body":"","prerelease":false,"draft":false,"html_url":"https://gh/090",
             "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/d"}]}
        ]"#;
        let rel: Vec<GhRelease> = serde_json::from_str(raw).unwrap();
        let up = pick_launcher_update(&rel, "0.1.0", false).unwrap();
        assert_eq!((up.version.as_str(), up.page_url.as_str()), ("0.2.0", "https://gh/020"));
        assert_eq!(pick_launcher_update(&rel, "0.1.0", true).unwrap().version, "0.3.0");
        assert!(pick_launcher_update(&rel, "0.2.0", false).is_none());
    }

    #[test]
    fn launcher_release_for_version_ignores_newer_prerelease() {
        let raw = r#"[
            {"tag_name":"v0.3.0-beta.1","name":"","body":"","prerelease":true,"draft":false,"html_url":"https://gh/pre",
             "assets":[{"name":"TS2MP_0.3.0-beta.1_x64-setup.exe","browser_download_url":"https://x/s3"}]},
            {"tag_name":"v0.2.0","name":"","body":"","prerelease":false,"draft":false,"html_url":"https://gh/020",
             "assets":[{"name":"TS2MP_0.2.0_x64-setup.exe","browser_download_url":"https://x/s2"}]}
        ]"#;
        let rel: Vec<GhRelease> = serde_json::from_str(raw).unwrap();
        assert_eq!(pick_combined(&rel, None, "0.1.0", false).unwrap().launcher_version.as_deref(), Some("0.2.0"));
        assert_eq!(launcher_release_for_version(&rel, "0.2.0").unwrap().installer_url, "https://x/s2");
        assert!(launcher_release_for_version(&rel, "0.4.0").is_none());
    }

    #[test]
    fn image_data_url_accepts_only_png_and_jpeg() {
        assert_eq!(
            image_data_url(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x78, 0x78]).unwrap(),
            "data:image/png;base64,iVBORw0KGgp4eA=="
        );
        assert!(image_data_url(&[0xFF, 0xD8, 0xFF, 0x00]).unwrap().starts_with("data:image/jpeg;base64,"));
        assert!(image_data_url(b"<svg onload=x>").is_none());
    }

    fn unified() -> Vec<GhRelease> {
        serde_json::from_str(
            r#"[
            {"tag_name":"v0.3.0","name":"Launcher only","body":"","prerelease":false,"draft":false,"html_url":"https://gh/030",
             "assets":[{"name":"TS2MP_0.3.0_x64-setup.exe","browser_download_url":"https://x/s3"}]},
            {"tag_name":"v0.2.0","name":"Visites","body":"First line\nmore","prerelease":false,"draft":false,"html_url":"https://gh/020",
             "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/d2"},
                       {"name":"TS2MP_0.2.0_x64-setup.exe","browser_download_url":"https://x/s2"}]}
        ]"#,
        )
        .unwrap()
    }

    #[test]
    fn pick_combined_merges_mod_and_launcher_updates() {
        let u = pick_combined(&unified(), Some("0.1.0"), "0.1.0", false).unwrap();
        assert_eq!(
            (u.version.as_str(), u.title.as_str(), u.page_url.as_str()),
            ("0.3.0", "Launcher only", "https://gh/030")
        );
        assert_eq!(u.mod_version.as_deref(), Some("0.2.0"));
        assert_eq!(u.launcher_version.as_deref(), Some("0.3.0"));
        assert_eq!(pick_launcher_update(&unified(), "0.1.0", false).unwrap().installer_url, "https://x/s3");
    }

    #[test]
    fn pick_combined_skips_parts_already_up_to_date() {
        let u = pick_combined(&unified(), Some("0.1.0"), "0.3.0", false).unwrap();
        assert_eq!((u.version.as_str(), u.page_url.as_str()), ("0.2.0", "https://gh/020"));
        assert_eq!(u.launcher_version, None);
        assert!(pick_combined(&unified(), Some("0.2.0"), "0.3.0", false).is_none());
    }

    struct Probe(bool);
    impl ProcessProbe for Probe {
        fn is_running(&self, _: &str) -> bool {
            self.0
        }
    }

    #[test]
    fn pick_update_takes_highest_newer() {
        let r = pick_update(&releases(), Some("1.4.1"), false).unwrap();
        assert_eq!(r.version, "1.5.0");
        assert_eq!(r.title, "Lots");
        assert_eq!(r.notes, "Notes 1.5");
        assert_eq!(r.dll_url, "https://x/150");
        assert!(!r.prerelease);
    }

    #[test]
    fn pick_update_skips_prerelease_unless_asked() {
        assert_eq!(pick_update(&releases(), Some("1.5.0"), false), None);
        let r = pick_update(&releases(), Some("1.5.0"), true).unwrap();
        assert_eq!(r.version, "1.6.0-beta.1");
        assert!(r.prerelease);
    }

    #[test]
    fn pick_update_skips_drafts_and_missing_asset() {
        let r = pick_update(&releases(), None, true).unwrap();
        assert_eq!(r.version, "1.6.0-beta.1");
        let r = pick_update(&releases(), None, false).unwrap();
        assert_eq!(r.version, "1.5.0");
    }

    #[test]
    fn pick_update_none_when_up_to_date() {
        assert_eq!(pick_update(&releases(), Some("1.5.0"), false), None);
        assert_eq!(pick_update(&releases(), Some("2.0.0"), true), None);
    }

    #[test]
    fn pick_update_handles_bad_current_version() {
        assert_eq!(pick_update(&releases(), Some("garbage"), false).unwrap().version, "1.5.0");
    }

    fn fake_game_with_dll() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("EP9").join("TSBin")).unwrap();
        std::fs::write(mod_dll_path(tmp.path()), b"old").unwrap();
        tmp
    }

    #[tokio::test]
    async fn install_refuses_when_game_running() {
        let game = fake_game_with_dll();
        let rel = pick_update(&releases(), None, false).unwrap();
        assert_eq!(install(game.path(), &rel, &Probe(true)).await, Err(UpdateError::GameRunning));
        assert_eq!(std::fs::read(mod_dll_path(game.path())).unwrap(), b"old");
    }

    #[test]
    fn release_for_version_only_returns_published_release() {
        let r = release_for_version(&releases(), "1.5.0").unwrap();
        assert_eq!(r.dll_url, "https://x/150");
        assert!(release_for_version(&releases(), "1.7.0").is_none());
        assert!(release_for_version(&releases(), "9.9.9").is_none());
    }

    #[test]
    fn replace_dll_rejects_non_pe_bytes() {
        let game = fake_game_with_dll();
        assert!(matches!(replace_dll(game.path(), b"<html>not a dll</html>"), Err(UpdateError::Io(_))));
        assert_eq!(std::fs::read(mod_dll_path(game.path())).unwrap(), b"old");
    }

    #[test]
    fn checksum_accepts_sha256sum_output_and_rejects_mismatch() {
        // sha256("abc")
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(check_sha256(b"abc", &format!("{abc} *TSAutomation.dll\n")), Ok(()));
        assert_eq!(check_sha256(b"abc", &abc.to_uppercase()), Ok(()));
        assert!(matches!(check_sha256(b"abd", abc), Err(UpdateError::Io(_))));
        assert!(matches!(check_sha256(b"abc", "not a hash"), Err(UpdateError::Io(_))));
        assert!(matches!(check_sha256(b"abc", ""), Err(UpdateError::Io(_))));
    }

    #[test]
    fn checksum_assets_are_found_next_to_their_file() {
        let rel: Vec<GhRelease> = serde_json::from_str(
            r#"[{"tag_name":"v0.2.0","name":"x","body":"","prerelease":false,"draft":false,"html_url":"https://gh/020",
                "assets":[{"name":"TSAutomation.dll","browser_download_url":"https://x/d"},
                          {"name":"TSAutomation.dll.sha256","browser_download_url":"https://x/d.sha"},
                          {"name":"TS2MP_0.2.0_x64-setup.exe","browser_download_url":"https://x/s"},
                          {"name":"TS2MP_0.2.0_x64-setup.exe.sha256","browser_download_url":"https://x/s.sha"}]}]"#,
        )
        .unwrap();
        assert_eq!(pick_update(&rel, None, false).unwrap().dll_sha_url.as_deref(), Some("https://x/d.sha"));
        assert_eq!(
            pick_launcher_update(&rel, "0.1.0", false).unwrap().installer_sha_url.as_deref(),
            Some("https://x/s.sha")
        );
        assert_eq!(pick_update(&releases(), None, false).unwrap().dll_sha_url, None);
    }

    #[test]
    fn save_installer_keeps_only_real_executables() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(save_installer(dir.path(), b"<html>"), Err(UpdateError::Io(_))));
        let pe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let path = save_installer(dir.path(), &pe).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), pe);
    }

    #[test]
    fn replace_dll_swaps_content_and_leaves_no_temp() {
        let game = fake_game_with_dll();
        let pe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        replace_dll(game.path(), &pe).unwrap();
        let dll = mod_dll_path(game.path());
        assert_eq!(std::fs::read(&dll).unwrap(), pe);
        assert!(!dll.with_extension("dll.new").exists());
    }
}
