use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::packs::{PackFilter, filter_hood};
use crate::protocol::{MAX_JSON, ManifestEntry, encode_json, msg_manifest};

const READ_CHUNK: usize = 1024 * 1024;

struct Source {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

impl Source {
    fn is_unchanged(&self, now: &Metadata) -> bool {
        now.len() == self.size && now.modified().is_ok_and(|time| time == self.modified)
    }
}

/// The served neighborhoods folder, as it was when scanned.
pub struct Hood {
    manifest: Vec<ManifestEntry>,
    /// Same order as `manifest`.
    sources: Vec<Source>,
}

impl Hood {
    /// Also returns one warning per neighborhood left out because of a disabled pack.
    pub fn scan(root: &Path, disabled: &[u8]) -> Result<(Hood, Vec<String>), String> {
        let mut found = BTreeMap::new();
        walk(root, "", &mut found).map_err(|(path, error)| {
            if path == root && error.kind() == io::ErrorKind::NotFound {
                format!("neighborhoods folder not found: {}", path.display())
            } else {
                format!("cannot read {}: {error}", path.display())
            }
        })?;
        let warnings = drop_disabled_hoods(&mut found, disabled);
        if found.is_empty() && warnings.is_empty() {
            return Err(format!("nothing to send: no files in {}", root.display()));
        }
        if !found.keys().any(|path| path.contains('/')) {
            return Err(if warnings.is_empty() {
                format!(
                    "nothing to send: no neighborhood folder in {}, copy the neighborhood folders \
                     (such as N001), not their contents",
                    root.display()
                )
            } else {
                format!(
                    "nothing to send: every neighborhood needs a disabled pack: {}",
                    warnings.join("; ")
                )
            });
        }
        check_names(&found)?;
        let (paths, sources): (Vec<String>, Vec<Source>) = found.into_iter().unzip();
        let manifest: Vec<ManifestEntry> = paths
            .into_iter()
            .zip(&sources)
            .zip(hash_all(&sources)?)
            .map(|((path, source), sha256)| ManifestEntry {
                path,
                size: source.size,
                sha256,
            })
            .collect();
        check_manifest_size(&manifest, MAX_JSON)?;
        Ok((Hood { manifest, sources }, warnings))
    }

    pub fn manifest(&self) -> &[ManifestEntry] {
        &self.manifest
    }

    /// Top folders in the manifest.
    pub fn neighborhood_count(&self) -> usize {
        let mut tops: Vec<&str> = self
            .manifest
            .iter()
            .filter_map(|entry| entry.path.split_once('/').map(|(top, _)| top))
            .collect();
        tops.dedup();
        tops.len()
    }

    pub fn total_bytes(&self) -> u64 {
        self.sources.iter().map(|source| source.size).sum()
    }

    pub fn size_of(&self, path: &str) -> Option<u64> {
        self.index_of(path).map(|at| self.sources[at].size)
    }

    /// Errors are the `file_error` reasons of the game protocol.
    pub fn open(&self, path: &str) -> Result<File, &'static str> {
        let source = &self.sources[self.index_of(path).ok_or("not_found")?];
        let file = File::open(&source.path).map_err(|_| "changed")?;
        match file.metadata() {
            Ok(now) if source.is_unchanged(&now) => Ok(file),
            _ => Err("changed"),
        }
    }

    fn index_of(&self, path: &str) -> Option<usize> {
        self.manifest
            .binary_search_by(|entry| entry.path.as_str().cmp(path))
            .ok()
    }
}

/// Collects the files under `dir`, keyed by their `/` separated path from the served root.
fn walk(
    dir: &Path,
    prefix: &str,
    found: &mut BTreeMap<String, Source>,
) -> Result<(), (PathBuf, io::Error)> {
    let fail = |error| (dir.to_path_buf(), error);
    for entry in fs::read_dir(dir).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        let path = entry.path();
        let name = entry.file_name();
        if name.as_encoded_bytes().starts_with(b".") || has_hidden_attribute(&entry) {
            continue;
        }
        let kind = entry.file_type().map_err(|error| (path.clone(), error))?;
        if !kind.is_dir() && !kind.is_file() {
            continue;
        }
        let Some(name) = name.to_str() else {
            let error =
                io::Error::new(io::ErrorKind::InvalidData, "file name is not valid Unicode");
            return Err((path, error));
        };
        let relative = format!("{prefix}{name}");
        if kind.is_dir() {
            walk(&path, &format!("{relative}/"), found)?;
        } else {
            let (size, modified) = entry
                .metadata()
                .and_then(|metadata| Ok((metadata.len(), metadata.modified()?)))
                .map_err(|error| (path.clone(), error))?;
            found.insert(
                relative,
                Source {
                    path,
                    size,
                    modified,
                },
            );
        }
    }
    Ok(())
}

#[cfg(windows)]
fn has_hidden_attribute(entry: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    entry
        .metadata()
        .is_ok_and(|metadata| metadata.file_attributes() & (HIDDEN | SYSTEM) != 0)
}

#[cfg(not(windows))]
fn has_hidden_attribute(_: &fs::DirEntry) -> bool {
    false
}

/// A neighborhood (top folder) is sent whole or not at all; files at the root are always sent.
fn drop_disabled_hoods(found: &mut BTreeMap<String, Source>, disabled: &[u8]) -> Vec<String> {
    let mut hoods: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for path in found.keys() {
        if let Some((hood, file)) = path.split_once('/') {
            hoods.entry(hood).or_default().push(file.to_string());
        }
    }
    let mut dropped = Vec::new();
    let mut warnings = Vec::new();
    for (hood, files) in hoods {
        let PackFilter::Drop { packs, reason_file } = filter_hood(hood, &files, disabled) else {
            continue;
        };
        let missing: Vec<String> = packs
            .iter()
            .filter(|pack| disabled.contains(pack))
            .map(u8::to_string)
            .collect();
        let plural = if missing.len() > 1 { "s" } else { "" };
        let cause = if reason_file == hood {
            String::new()
        } else {
            format!("{reason_file} ")
        };
        warnings.push(format!(
            "not sending neighborhood {hood} ({cause}needs pack{plural} {}, disabled in server.cfg)",
            missing.join(", ")
        ));
        dropped.push(format!("{hood}/"));
    }
    found.retain(|path, _| !dropped.iter().any(|prefix| path.starts_with(prefix)));
    warnings
}

fn check_names(found: &BTreeMap<String, Source>) -> Result<(), String> {
    for (relative, source) in found {
        if let Some(reason) = relative.split('/').find_map(refused_name) {
            return Err(format!("cannot send {}: {reason}", source.path.display()));
        }
    }
    if let Some((first, second)) = case_duplicate(found.keys().map(String::as_str)) {
        return Err(format!(
            "cannot send {} and {}: the names differ only by letter case",
            found[first].path.display(),
            found[second].path.display()
        ));
    }
    Ok(())
}

// DLL core/SafePath.cpp ResolveUnder refuses the whole manifest for any of these.
fn refused_name(name: &str) -> Option<String> {
    if name.chars().any(|c| c == '\\' || c == ':' || c < ' ') {
        return Some("the name contains \\, : or a control character".into());
    }
    if name.ends_with(['.', ' ']) {
        return Some("the name ends with a dot or a space".into());
    }
    let base = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let numbered = base.len() == 4
        && (base.starts_with("COM") || base.starts_with("LPT"))
        && matches!(base.as_bytes()[3], b'1'..=b'9');
    let reserved = numbered || matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL");
    reserved.then(|| format!("{name} is a reserved name on Windows"))
}

// DLL core/SyncPlan.cpp refuses a manifest with two paths equal once lowercased.
fn case_duplicate<'a>(paths: impl Iterator<Item = &'a str>) -> Option<(&'a str, &'a str)> {
    let mut seen = HashMap::new();
    for path in paths {
        if let Some(first) = seen.insert(path.to_lowercase(), path) {
            return Some((first, path));
        }
    }
    None
}

/// SHA-256 of every file, in the order of `sources`, using one thread per core.
fn hash_all(sources: &[Source]) -> Result<Vec<String>, String> {
    let threads = thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(sources.len());
    let next = AtomicUsize::new(0);
    let work = || {
        let mut buffer = vec![0; READ_CHUNK];
        let mut done = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(source) = sources.get(at) else {
                return done;
            };
            let hash = hash_file(&source.path, &mut buffer)
                .map_err(|e| format!("cannot read {}: {e}", source.path.display()));
            done.push((at, hash));
        }
    };
    let mut hashes: Vec<(usize, Result<String, String>)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("hashing does not panic"))
            .collect()
    });
    hashes.sort_unstable_by_key(|&(at, _)| at);
    hashes.into_iter().map(|(_, hash)| hash).collect()
}

fn hash_file(path: &Path, buffer: &mut [u8]) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    loop {
        match file.read(buffer) {
            Ok(0) => return Ok(hex(&hasher.finalize())),
            Ok(read) => hasher.update(&buffer[..read]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02x}").expect("writing to a String");
        text
    })
}

// DLL 0.0.3 refuses a manifest frame whose JSON is over `MAX_JSON`.
fn check_manifest_size(manifest: &[ManifestEntry], limit: usize) -> Result<(), String> {
    let length = encode_json(&msg_manifest(manifest)).len();
    if length > limit {
        return Err(format!(
            "too many files to send: the manifest is {length} bytes, the mod accepts {limit}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn tree(files: &[(&str, &[u8])]) -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, content) in files {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        dir
    }

    fn paths(hood: &Hood) -> Vec<&str> {
        hood.manifest().iter().map(|e| e.path.as_str()).collect()
    }

    fn scan_error(root: &Path, disabled: &[u8]) -> String {
        Hood::scan(root, disabled).err().unwrap()
    }

    #[test]
    fn manifest_uses_forward_slashes_and_real_sha() {
        let d = tree(&[
            ("N001/Lots/N001_Lot1.package", b"abc"),
            ("NeighborhoodManager.package", b""),
        ]);
        let (h, w) = Hood::scan(d.path(), &[]).unwrap();
        assert!(w.is_empty());
        let e = h
            .manifest()
            .iter()
            .find(|e| e.path == "N001/Lots/N001_Lot1.package")
            .unwrap();
        assert_eq!(
            (e.size, e.sha256.as_str()),
            (
                3,
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            )
        );
    }

    #[test]
    fn files_larger_than_one_read_are_hashed_whole() {
        let d = tree(&[("N001/big", &vec![b'a'; 3_000_000])]);
        let (h, _) = Hood::scan(d.path(), &[]).unwrap();
        assert_eq!(
            h.manifest()[0].sha256,
            hex(&Sha256::digest(vec![b'a'; 3_000_000]))
        );
    }

    #[test]
    fn manifest_is_sorted_and_sized() {
        let d = tree(&[("b", b"22"), ("a/z", b"1"), ("a/b", b"333"), ("a.x", b"")]);
        let (h, _) = Hood::scan(d.path(), &[]).unwrap();
        assert_eq!(paths(&h), ["a.x", "a/b", "a/z", "b"]);
        assert_eq!(h.neighborhood_count(), 1);
        assert_eq!(h.total_bytes(), 6);
        assert_eq!(h.size_of("a/b"), Some(3));
        assert_eq!(h.size_of("a"), None);
    }

    #[test]
    fn hidden_files_skipped() {
        let d = tree(&[("N001/a", b"x"), ("N001/.DS_Store", b"x"), (".git/x", b"x")]);
        assert_eq!(Hood::scan(d.path(), &[]).unwrap().0.manifest().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_skipped() {
        use std::os::unix::fs::symlink;
        let outside = tree(&[("secret", b"s")]);
        let d = tree(&[("N001/a", b"x")]);
        symlink(outside.path(), d.path().join("N002")).unwrap();
        symlink(outside.path().join("secret"), d.path().join("N001/b")).unwrap();
        assert_eq!(paths(&Hood::scan(d.path(), &[]).unwrap().0), ["N001/a"]);
    }

    #[test]
    fn hood_with_disabled_subhood_dropped_whole_root_kept() {
        let d = tree(&[
            ("N001/N001_University001.package", b"u"),
            ("N001/Lots/x", b"l"),
            ("N002/N002_Neighborhood.package", b"n"),
            ("NeighborhoodManager.package", b"m"),
        ]);
        let (h, w) = Hood::scan(d.path(), &[1]).unwrap();
        assert_eq!(
            paths(&h),
            [
                "N002/N002_Neighborhood.package",
                "NeighborhoodManager.package"
            ]
        );
        assert_eq!(h.neighborhood_count(), 1);
        assert_eq!(Hood::scan(d.path(), &[]).unwrap().0.neighborhood_count(), 2);
        assert_eq!(
            w,
            [
                "not sending neighborhood N001 (N001_University001.package needs pack 1, disabled in server.cfg)"
            ]
        );
    }

    #[test]
    fn second_requirement_drops_the_hood() {
        let d = tree(&[
            ("N001/N001_University001.package", b"u"),
            ("N001/N001_Downtown001.package", b"d"),
            ("N002/m", b"m"),
        ]);
        let (h, w) = Hood::scan(d.path(), &[2]).unwrap();
        assert_eq!(paths(&h), ["N002/m"]);
        assert_eq!(
            w,
            [
                "not sending neighborhood N001 (N001_Downtown001.package needs pack 2, disabled in server.cfg)"
            ]
        );
    }

    #[test]
    fn shipped_folder_dropped_others_kept() {
        let d = tree(&[("G001/G001_Neighborhood.package", b"g"), ("N001/a", b"x")]);
        let (h, w) = Hood::scan(d.path(), &[5]).unwrap();
        assert_eq!(paths(&h), ["N001/a"]);
        assert_eq!(
            w,
            ["not sending neighborhood G001 (needs pack 5, disabled in server.cfg)"]
        );
    }

    #[test]
    fn warning_names_only_the_disabled_candidates() {
        let d = tree(&[
            ("N001/Sub/N001_DependentNeighborhood001.package", b"s"),
            ("N002/m", b"m"),
        ]);
        let (_, w) = Hood::scan(d.path(), &[1, 4, 7]).unwrap();
        assert_eq!(
            w,
            [
                "not sending neighborhood N001 (N001_DependentNeighborhood001.package needs packs 4, 7, disabled in server.cfg)"
            ]
        );
    }

    #[test]
    fn root_files_are_never_filtered() {
        let d = tree(&[("N001_University001.package", b"u"), ("N002/a", b"a")]);
        let (h, w) = Hood::scan(d.path(), &[1]).unwrap();
        assert!(w.is_empty());
        assert_eq!(paths(&h), ["N001_University001.package", "N002/a"]);
    }

    #[test]
    fn everything_dropped_is_an_error_with_the_reasons() {
        let d = tree(&[
            ("E001/E001_Neighborhood.package", b"e"),
            ("N001/N001_University001.package", b"u"),
            ("NeighborhoodManager.package", b"m"),
        ]);
        assert_eq!(
            scan_error(d.path(), &[1, 8]),
            "nothing to send: every neighborhood needs a disabled pack: \
             not sending neighborhood E001 (needs pack 8, disabled in server.cfg); \
             not sending neighborhood N001 (N001_University001.package needs pack 1, disabled in server.cfg)"
        );
    }

    #[test]
    fn root_files_alone_are_an_error() {
        let d = tree(&[
            ("N001_Neighborhood.package", b"n"),
            ("NeighborhoodManager.package", b"m"),
        ]);
        assert_eq!(
            scan_error(d.path(), &[]),
            format!(
                "nothing to send: no neighborhood folder in {}, copy the neighborhood folders \
                 (such as N001), not their contents",
                d.path().display()
            )
        );
    }

    #[test]
    fn names_the_mod_refuses() {
        for name in [
            "a\\b",
            "a:b",
            "a\nb",
            "a\u{1f}b",
            "a.",
            "a ",
            "CON",
            "con.package",
            "Aux.x.y",
            "nul",
            "PRN.txt",
            "COM1",
            "lpt9.package",
        ] {
            assert!(refused_name(name).is_some(), "{name:?}");
        }
        for name in [
            "COM0",
            "LPT10",
            "CONSOLE",
            "console.package",
            "a.b",
            " a",
            "a\u{7f}",
            "Élodie",
            "N001_Lot1.package",
        ] {
            assert_eq!(refused_name(name), None, "{name:?}");
        }
    }

    #[test]
    fn case_duplicates_are_found() {
        assert_eq!(
            case_duplicate(["N001/a", "N001/B", "n001/A"].into_iter()),
            Some(("N001/a", "n001/A"))
        );
        assert_eq!(
            case_duplicate(["N001/É", "N001/é"].into_iter()),
            Some(("N001/É", "N001/é"))
        );
        assert_eq!(case_duplicate(["N001/a", "N001/b"].into_iter()), None);
    }

    #[cfg(unix)]
    #[test]
    fn scan_refuses_names_the_mod_refuses() {
        for (bad, error) in [
            (
                "N001/AUX.package",
                "N001/AUX.package: AUX.package is a reserved name on Windows",
            ),
            (
                "N001/a:b",
                "N001/a:b: the name contains \\, : or a control character",
            ),
            ("N001/a.", "N001/a.: the name ends with a dot or a space"),
        ] {
            let d = tree(&[("N001/ok", b"x"), (bad, b"x")]);
            let message = scan_error(d.path(), &[]);
            assert!(message.starts_with("cannot send "), "{message}");
            assert!(message.ends_with(error), "{message}");
        }
        let d = tree(&[("N001/Lot.package", b"x"), ("N001/lot.PACKAGE", b"x")]);
        let message = scan_error(d.path(), &[]);
        assert!(message.ends_with("differ only by letter case"), "{message}");
    }

    #[cfg(windows)]
    #[test]
    fn hidden_and_system_files_skipped() {
        let d = tree(&[
            ("N001/a", b"x"),
            ("N001/desktop.ini", b"x"),
            ("N001/Thumbs.db", b"x"),
            ("N001/Hidden/b", b"x"),
        ]);
        let mark = |flags: &[&str], path: &str| {
            let status = std::process::Command::new("attrib")
                .args(flags)
                .arg(d.path().join(path))
                .status()
                .unwrap();
            assert!(status.success());
        };
        mark(&["+s"], "N001\\desktop.ini");
        mark(&["+h"], "N001\\Thumbs.db");
        mark(&["+h"], "N001\\Hidden");
        assert_eq!(paths(&Hood::scan(d.path(), &[]).unwrap().0), ["N001/a"]);
    }

    #[test]
    fn empty_and_missing_folders_are_errors() {
        let d = tree(&[]);
        assert_eq!(
            scan_error(d.path(), &[]),
            format!("nothing to send: no files in {}", d.path().display())
        );
        let missing = d.path().join("nope");
        assert_eq!(
            scan_error(&missing, &[]),
            format!("neighborhoods folder not found: {}", missing.display())
        );
    }

    #[test]
    fn oversized_manifest_is_an_error() {
        let files = [ManifestEntry {
            path: "a".into(),
            size: 1,
            sha256: "b".into(),
        }];
        let length = encode_json(&msg_manifest(&files)).len();
        assert!(check_manifest_size(&files, length).is_ok());
        assert!(check_manifest_size(&files, length - 1).is_err());
    }

    #[test]
    fn open_refuses_unknown_and_hostile_paths() {
        let d = tree(&[("N001/a", b"x")]);
        let (h, _) = Hood::scan(d.path(), &[]).unwrap();
        for p in [
            "N001/b",
            "../N001/a",
            "N001\\a",
            "/N001/a",
            "C:/N001/a",
            "n001/a",
        ] {
            assert_eq!(h.open(p).err(), Some("not_found"), "{p}");
        }
        let mut content = String::new();
        h.open("N001/a")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, "x");
    }

    #[test]
    fn open_detects_changed_file() {
        let d = tree(&[("N001/a", b"x")]);
        let (h, _) = Hood::scan(d.path(), &[]).unwrap();
        std::fs::write(d.path().join("N001/a"), b"xy").unwrap();
        assert_eq!(h.open("N001/a").err(), Some("changed"));
    }

    #[test]
    fn open_detects_new_time_and_removal() {
        let d = tree(&[("N001/a", b"x")]);
        let (h, _) = Hood::scan(d.path(), &[]).unwrap();
        let file = File::options()
            .write(true)
            .open(d.path().join("N001/a"))
            .unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        drop(file);
        assert_eq!(h.open("N001/a").err(), Some("changed"));
        std::fs::remove_file(d.path().join("N001/a")).unwrap();
        assert_eq!(h.open("N001/a").err(), Some("changed"));
    }
}
