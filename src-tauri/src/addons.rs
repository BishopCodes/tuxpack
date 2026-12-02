//! Local AddOns folder handling: the install manifest, `.toc` scanning and zip extraction.

use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const MANIFEST_FILE: &str = ".tuxpack-manifest.json";
/// The manifest's name from when the app was called LCF; read until the next save replaces it.
const LEGACY_MANIFEST_FILE: &str = ".lcf-manifest.json";

/// An addon installed (or adopted) through this app. One CurseForge project can ship
/// several folders, e.g. DBM installs `DBM-Core`, `DBM-StatusBarTimers`, ...
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tracked {
    pub mod_id: i64,
    pub name: String,
    pub file_id: i64,
    pub file_name: String,
    pub display_name: String,
    pub folders: Vec<String>,
    pub website_url: Option<String>,
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    /// Keyed by CurseForge mod id.
    pub addons: BTreeMap<i64, Tracked>,
}

impl Manifest {
    pub fn load(addons_dir: &Path) -> Result<Self> {
        let mut path = addons_dir.join(MANIFEST_FILE);
        if !path.exists() {
            path = addons_dir.join(LEGACY_MANIFEST_FILE);
        }
        if !path.exists() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
    }

    pub fn save(&self, addons_dir: &Path) -> Result<()> {
        let tmp = addons_dir.join(format!("{MANIFEST_FILE}.tmp"));
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(tmp, addons_dir.join(MANIFEST_FILE))?;
        let legacy = addons_dir.join(LEGACY_MANIFEST_FILE);
        if legacy.exists() {
            std::fs::remove_file(legacy)?;
        }
        Ok(())
    }
}

/// Metadata read from an addon folder's `.toc` file.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TocInfo {
    pub folder: String,
    pub title: String,
    pub version: Option<String>,
    pub curse_project_id: Option<i64>,
}

/// Removes WoW UI escape sequences (`|cffRRGGBB`, `|r`, `|T...|t` textures) from a title.
fn strip_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '|' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('c') => {
                for _ in 0..8 {
                    chars.next();
                }
            }
            Some('r') => {}
            Some('T') | Some('A') => {
                // Skip to the closing |t / |a.
                while let Some(n) = chars.next() {
                    if n == '|' && matches!(chars.peek(), Some('t') | Some('a')) {
                        chars.next();
                        break;
                    }
                }
            }
            Some(other) => {
                out.push('|');
                out.push(other);
            }
            None => out.push('|'),
        }
    }
    out.trim().to_string()
}

fn parse_toc(folder: &str, text: &str) -> TocInfo {
    let mut info = TocInfo { folder: folder.to_string(), ..Default::default() };
    for line in text.trim_start_matches('\u{feff}').lines() {
        let Some(rest) = line.strip_prefix("##") else { continue };
        let Some((key, value)) = rest.split_once(':') else { continue };
        let value = value.trim();
        match key.trim().to_ascii_lowercase().as_str() {
            "title" => info.title = strip_escapes(value),
            "version" => info.version = Some(value.to_string()),
            "x-curse-project-id" => info.curse_project_id = value.parse().ok(),
            _ => {}
        }
    }
    if info.title.is_empty() {
        info.title = folder.to_string();
    }
    info
}

/// The `.toc` suffix the game client loads ahead of the plain `Folder.toc`, derived from
/// the client folder the AddOns directory sits in (`_forever_` → `Folder_Forever.toc`).
pub fn toc_suffix(addons_dir: &Path) -> Option<&'static str> {
    let client = addons_dir.parent()?.parent()?.file_name()?.to_str()?;
    match client {
        "_forever_" => Some("forever"),
        "_retail_" | "_ptr_" | "_beta_" => Some("mainline"),
        "_classic_era_" => Some("vanilla"),
        _ => None,
    }
}

/// Reads the `.toc` for one addon folder, picking the file the client would load:
/// `Folder_<Flavor>.toc` / `Folder-<Flavor>.toc` first, then `Folder.toc`, then any other.
fn read_toc(dir: &Path, folder: &str, suffix: Option<&str>) -> Option<TocInfo> {
    let mut tocs: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("toc")))
        .collect();
    let folder_lc = folder.to_lowercase();
    tocs.sort_by_key(|p| {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_lowercase();
        let flavored = suffix.is_some_and(|sfx| {
            stem.strip_prefix(&folder_lc)
                .and_then(|rest| rest.strip_prefix(['_', '-']))
                .is_some_and(|rest| rest == sfx)
        });
        (!flavored, stem != folder_lc, stem.len())
    });
    let toc = tocs.first()?;
    let text = String::from_utf8_lossy(&std::fs::read(toc).ok()?).into_owned();
    Some(parse_toc(folder, &text))
}

/// Every addon folder in the AddOns directory that has a `.toc`.
pub fn scan_folders(addons_dir: &Path) -> Result<Vec<TocInfo>> {
    let suffix = toc_suffix(addons_dir);
    let mut out = Vec::new();
    for entry in std::fs::read_dir(addons_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let Some(folder) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if folder.starts_with('.') || folder.starts_with("Blizzard_") {
            continue;
        }
        if let Some(info) = read_toc(&entry.path(), &folder, suffix) {
            out.push(info);
        }
    }
    out.sort_by(|a, b| a.folder.to_lowercase().cmp(&b.folder.to_lowercase()));
    Ok(out)
}

/// Top-level folder names inside an addon zip.
fn zip_top_folders(archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<Vec<String>> {
    let mut folders = HashSet::new();
    for i in 0..archive.len() {
        let file = archive.by_index(i)?;
        let Some(path) = file.enclosed_name() else { continue };
        let mut comps = path.components();
        if let (Some(Component::Normal(first)), Some(_)) = (comps.next(), comps.next()) {
            folders.insert(first.to_string_lossy().into_owned());
        }
    }
    let mut folders: Vec<_> = folders.into_iter().collect();
    folders.sort();
    Ok(folders)
}

fn is_safe_folder_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
}

/// Replaces the folders of an addon with the contents of `zip_bytes`.
/// `old_folders` are folders from the previously installed version, removed so renamed
/// or dropped modules don't linger. Returns the folders the new version installed.
pub fn install_zip(addons_dir: &Path, zip_bytes: &[u8], old_folders: &[String]) -> Result<Vec<String>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))?;
    let new_folders = zip_top_folders(&mut archive)?;
    if new_folders.is_empty() {
        return Err(Error::msg("archive contains no addon folders"));
    }

    // Extract into a staging dir first so a broken download can't leave a half-removed addon.
    let staging = addons_dir.join(".tuxpack-staging");
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    std::fs::create_dir_all(&staging)?;
    if let Err(e) = archive.extract(&staging) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e.into());
    }

    for folder in old_folders.iter().chain(&new_folders) {
        if !is_safe_folder_name(folder) {
            continue;
        }
        let path = addons_dir.join(folder);
        if path.is_dir() {
            std::fs::remove_dir_all(&path)?;
        }
    }
    for folder in &new_folders {
        std::fs::rename(staging.join(folder), addons_dir.join(folder))?;
    }
    std::fs::remove_dir_all(&staging)?;
    Ok(new_folders)
}

pub fn remove_folders(addons_dir: &Path, folders: &[String]) -> Result<()> {
    for folder in folders {
        if !is_safe_folder_name(folder) {
            continue;
        }
        let path = addons_dir.join(folder);
        if path.is_dir() {
            std::fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_color_codes_and_textures() {
        assert_eq!(strip_escapes("|cff00ff00Deadly|r Boss Mods"), "Deadly Boss Mods");
        assert_eq!(strip_escapes("|TInterface\\Icons\\foo:16|t Details!"), "Details!");
    }

    #[test]
    fn parses_toc_fields() {
        let toc = "\u{feff}## Interface: 110005\n## Title: |cffffd200WeakAuras|r\n## Version: 5.17.0\n## X-Curse-Project-ID: 65387\nWeakAuras.lua\n";
        let info = parse_toc("WeakAuras", toc);
        assert_eq!(info.title, "WeakAuras");
        assert_eq!(info.version.as_deref(), Some("5.17.0"));
        assert_eq!(info.curse_project_id, Some(65387));
    }

    #[test]
    fn migrates_legacy_manifest_on_save() {
        let dir = std::env::temp_dir().join(format!("tuxpack-manifest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(LEGACY_MANIFEST_FILE),
            r#"{"addons":{"7":{"modId":7,"name":"Foo","fileId":1,"fileName":"f.zip","displayName":"1.0","folders":["Foo"],"websiteUrl":null,"thumbnailUrl":null}}}"#,
        )
        .unwrap();

        let manifest = Manifest::load(&dir).unwrap();
        assert_eq!(manifest.addons[&7].name, "Foo");
        manifest.save(&dir).unwrap();
        assert!(dir.join(MANIFEST_FILE).exists());
        assert!(!dir.join(LEGACY_MANIFEST_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn prefers_forever_toc() {
        let root = std::env::temp_dir().join(format!("tuxpack-toc-{}", std::process::id()));
        let addons = root.join("_forever_/Interface/AddOns");
        let dir = addons.join("Foo");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Foo.toc"), "## Title: Generic\n").unwrap();
        std::fs::write(dir.join("Foo_Vanilla.toc"), "## Title: Vanilla\n").unwrap();
        std::fs::write(dir.join("Foo-Forever.toc"), "## Title: Forever\n").unwrap();

        assert_eq!(toc_suffix(&addons), Some("forever"));
        assert_eq!(scan_folders(&addons).unwrap()[0].title, "Forever");
        std::fs::remove_file(dir.join("Foo-Forever.toc")).unwrap();
        assert_eq!(scan_folders(&addons).unwrap()[0].title, "Generic");
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn make_zip(files: &[&str]) -> Vec<u8> {
        use std::io::Write;
        let mut buf = Cursor::new(Vec::new());
        let mut w = zip::ZipWriter::new(&mut buf);
        for f in files {
            w.start_file(*f, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"## Title: Test\n").unwrap();
        }
        w.finish().unwrap();
        buf.into_inner()
    }

    #[test]
    fn install_replaces_old_folders() {
        let dir = std::env::temp_dir().join(format!("tuxpack-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Foo_Old")).unwrap();
        std::fs::create_dir_all(dir.join("Foo")).unwrap();
        std::fs::write(dir.join("Foo/stale.lua"), "").unwrap();
        std::fs::create_dir_all(dir.join("Unrelated")).unwrap();

        let zip = make_zip(&["Foo/Foo.toc", "Foo_Options/Foo_Options.toc"]);
        let folders = install_zip(&dir, &zip, &["Foo".into(), "Foo_Old".into()]).unwrap();

        assert_eq!(folders, vec!["Foo", "Foo_Options"]);
        assert!(dir.join("Foo/Foo.toc").exists());
        assert!(!dir.join("Foo/stale.lua").exists());
        assert!(dir.join("Foo_Options/Foo_Options.toc").exists());
        assert!(!dir.join("Foo_Old").exists());
        assert!(dir.join("Unrelated").exists());
        assert!(!dir.join(".tuxpack-staging").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
