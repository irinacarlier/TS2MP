use std::path::{Path, PathBuf};

use serde::Serialize;

pub fn exe_path(dir: &Path) -> PathBuf {
    dir.join("EP9").join("TSBin").join("Sims2EP9.exe")
}

pub fn mod_dll_path(dir: &Path) -> PathBuf {
    dir.join("EP9").join("TSBin").join("TSAutomation.dll")
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GameInfo {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub game_version: Option<String>,
    pub installed_pack_folders: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub enum GameError {
    ExeMissing,
    NotLegacyCollection,
}

const INSTALL_FOLDER: &str = "The Sims 2 Legacy Collection";

pub fn validate_game_dir(dir: &Path) -> Result<GameInfo, GameError> {
    let exe = exe_path(dir);
    if !exe.is_file() {
        return Err(GameError::ExeMissing);
    }
    if !dir.join("Base").is_dir() {
        return Err(GameError::NotLegacyCollection);
    }
    let mut installed_pack_folders: Vec<String> = std::fs::read_dir(dir)
        .map_err(|_| GameError::ExeMissing)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_pack_folder(n))
        .collect();
    installed_pack_folders.sort();
    let game_version = file_version(&exe);
    Ok(GameInfo {
        dir: dir.to_path_buf(),
        exe,
        game_version,
        installed_pack_folders,
    })
}

fn is_pack_folder(name: &str) -> bool {
    let rest = name.strip_prefix("EP").or_else(|| name.strip_prefix("SP"));
    matches!(rest, Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

pub fn file_version(path: &Path) -> Option<String> {
    use pelite::pe32::{Pe, PeFile};
    let map = pelite::FileMap::open(path).ok()?;
    let pe = PeFile::from_bytes(&map).ok()?;
    let fixed = pe.resources().ok()?.version_info().ok()?.fixed()?;
    let v = fixed.dwFileVersion;
    Some(format!("{}.{}.{}", v.Major, v.Minor, v.Patch))
}

pub fn find_install_dir() -> Option<PathBuf> {
    from_uninstall_keys().or_else(from_steam_libraries)
}

fn from_uninstall_keys() -> Option<PathBuf> {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for root in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        let Ok(key) = hklm.open_subkey(root) else { continue };
        for name in key.enum_keys().filter_map(|k| k.ok()) {
            let Ok(sub) = key.open_subkey(&name) else { continue };
            let Ok(loc) = sub.get_value::<String, _>("InstallLocation") else { continue };
            let path = PathBuf::from(loc.trim_end_matches(['\\', '/']));
            if path.ends_with(INSTALL_FOLDER) && exe_path(&path).is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn steam_dir() -> Option<PathBuf> {
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    };
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|k| k.get_value::<String, _>("SteamPath"))
        .or_else(|_| {
            RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey(r"SOFTWARE\WOW6432Node\Valve\Steam")
                .and_then(|k| k.get_value::<String, _>("InstallPath"))
        })
        .ok()
        .map(PathBuf::from)
}

pub(crate) fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('"').collect();
            (parts.len() >= 4 && parts[1] == "path").then(|| PathBuf::from(parts[3].replace("\\\\", "\\")))
        })
        .collect()
}

fn from_steam_libraries() -> Option<PathBuf> {
    let steam = steam_dir()?;
    let vdf = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
    let mut libs = library_paths(&vdf);
    libs.push(steam);
    libs.into_iter()
        .map(|lib| lib.join("steamapps").join("common").join(INSTALL_FOLDER))
        .find(|p| exe_path(p).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fake_install(folders: &[&str]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for f in folders {
            fs::create_dir_all(tmp.path().join(f)).unwrap();
        }
        fs::create_dir_all(tmp.path().join("EP9").join("TSBin")).unwrap();
        fs::write(exe_path(tmp.path()), b"").unwrap();
        tmp
    }

    #[test]
    fn validate_game_dir_rejects_folder_without_exe() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(validate_game_dir(tmp.path()), Err(GameError::ExeMissing));
    }

    #[test]
    fn validate_game_dir_lists_pack_folders() {
        let tmp = fake_install(&["Base", "EP1", "SP4", "Support"]);
        let info = validate_game_dir(tmp.path()).unwrap();
        assert_eq!(info.installed_pack_folders, vec!["EP1", "EP9", "SP4"]);
        assert_eq!(info.game_version, None);
        assert_eq!(info.exe, exe_path(tmp.path()));
    }

    #[test]
    fn exe_path_points_to_ep9_tsbin() {
        let dir = Path::new(r"C:\Games\TS2");
        assert_eq!(exe_path(dir), PathBuf::from(r"C:\Games\TS2\EP9\TSBin\Sims2EP9.exe"));
        assert_eq!(mod_dll_path(dir), PathBuf::from(r"C:\Games\TS2\EP9\TSBin\TSAutomation.dll"));
    }

    #[test]
    fn library_paths_reads_vdf() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(
            library_paths(vdf),
            vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"D:\SteamLibrary")]
        );
    }

    #[test]
    fn validate_game_dir_rejects_folder_without_base() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("EP9").join("TSBin")).unwrap();
        std::fs::write(exe_path(tmp.path()), b"").unwrap();
        assert_eq!(validate_game_dir(tmp.path()), Err(GameError::NotLegacyCollection));
    }

    #[test]
    #[ignore]
    fn finds_real_install() {
        let dir = find_install_dir().expect("install not found");
        assert!(dir.ends_with("The Sims 2 Legacy Collection"), "{dir:?}");
        let info = validate_game_dir(&dir).unwrap();
        assert_eq!(info.installed_pack_folders.len(), 15, "{:?}", info.installed_pack_folders);
        println!("version = {:?}", info.game_version);
    }
}
