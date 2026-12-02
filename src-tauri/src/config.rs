use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    /// CurseForge API key from https://console.curseforge.com
    pub api_key: String,
    /// Path to `.../World of Warcraft/_retail_/Interface/AddOns` (or the classic equivalent).
    pub addons_dir: String,
    /// CurseForge game version type (flavor), e.g. Retail or Classic. `None` = any flavor.
    pub game_version_type_id: Option<i64>,
}

fn config_path() -> Result<PathBuf> {
    let dir = dirs::config_dir().ok_or_else(|| Error::msg("could not find config directory"))?;
    Ok(dir.join("tuxpack").join("config.json"))
}

/// Where settings lived when the app was called LCF; read until the first save moves them.
fn legacy_config_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("lcf").join("config.json"))
}

pub fn load() -> Result<AppConfig> {
    let path = config_path()?;
    let path = match legacy_config_path() {
        Some(legacy) if !path.exists() && legacy.exists() => legacy,
        _ => path,
    };
    if !path.exists() {
        return Ok(AppConfig::default());
    }
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

pub fn save(cfg: &AppConfig) -> Result<()> {
    // A fresh client has `_forever_/` but no `Interface/AddOns` until the first addon is
    // added, so create it — but only inside a real game folder, never at an arbitrary typo.
    let addons = PathBuf::from(cfg.addons_dir.trim());
    if !cfg.addons_dir.trim().is_empty() && !addons.exists() {
        if let Some(game_dir) = addons.parent().and_then(|p| p.parent()) {
            if is_client_dir(game_dir) {
                std::fs::create_dir_all(&addons)?;
            }
        }
    }

    let path = config_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(cfg)?)?;
    if let Some(legacy) = legacy_config_path().filter(|p| p.exists()) {
        let _ = std::fs::remove_file(&legacy);
        if let Some(dir) = legacy.parent() {
            let _ = std::fs::remove_dir(dir); // only succeeds if empty
        }
    }
    Ok(())
}

/// True for a WoW client folder such as `World of Warcraft/_forever_` or `_retail_`.
fn is_client_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return false };
    name.len() > 2 && name.starts_with('_') && name.ends_with('_') && path.is_dir()
}

/// A WoW client found on disk by [`detect_installs`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedInstall {
    /// Client folder name, e.g. `_forever_` or `_classic_era_`.
    pub client: String,
    pub addons_dir: String,
    /// False when `Interface/AddOns` hasn't been created yet; saving it creates it.
    pub exists: bool,
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default()
}

/// `World of Warcraft` folders worth checking on this OS. Uses `cfg!` rather than
/// `#[cfg]` so every branch keeps compiling (and type-checking) on any platform.
fn wow_roots() -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut roots = Vec::new();

    if cfg!(windows) {
        // Battle.net's default, plus the usual spots people move games to on other drives.
        for drive in 'C'..='Z' {
            let drive = PathBuf::from(format!("{drive}:\\"));
            if !drive.exists() {
                continue;
            }
            for dir in ["Program Files (x86)", "Program Files", "", "Games"] {
                roots.push(drive.join(dir).join("World of Warcraft"));
            }
        }
    } else if cfg!(target_os = "macos") {
        roots.push(PathBuf::from("/Applications/World of Warcraft"));
        roots.push(home.join("Applications/World of Warcraft"));
    } else {
        // Linux: Battle.net runs in a Wine prefix (plain Wine, Lutris, Bottles or Proton).
        let mut prefixes = vec![home.join(".wine")];
        for parent in [
            home.join("Games"),
            home.join(".local/share/bottles/bottles"),
            home.join(".var/app/com.usebottles.bottles/data/bottles/bottles"),
        ] {
            prefixes.extend(subdirs(&parent));
        }
        for steam in [home.join(".steam/steam"), home.join(".local/share/Steam")] {
            prefixes.extend(subdirs(&steam.join("steamapps/compatdata")).into_iter().map(|p| p.join("pfx")));
        }
        for prefix in prefixes {
            roots.push(prefix.join("drive_c/Program Files (x86)/World of Warcraft"));
            roots.push(prefix.join("drive_c/Program Files/World of Warcraft"));
        }
    }
    roots
}

/// Looks for `World of Warcraft/_*_/` client folders in the usual install locations for
/// this OS. Forever installs are listed first.
pub fn detect_installs() -> Vec<DetectedInstall> {
    let mut found: Vec<DetectedInstall> = Vec::new();
    // Symlinks (e.g. ~/.steam/steam → ~/.local/share/Steam) can show one install twice.
    let mut seen = std::collections::HashSet::new();
    for wow in wow_roots() {
        for client in subdirs(&wow) {
            if !is_client_dir(&client) || !seen.insert(std::fs::canonicalize(&client).unwrap_or(client.clone())) {
                continue;
            }
            let addons = client.join("Interface").join("AddOns");
            found.push(DetectedInstall {
                client: client.file_name().unwrap().to_string_lossy().into_owned(),
                exists: addons.is_dir(),
                addons_dir: addons.to_string_lossy().into_owned(),
            });
        }
    }
    found.sort_by_key(|f| (f.client != "_forever_", f.addons_dir.clone()));
    found
}

impl AppConfig {
    pub fn require_api_key(&self) -> Result<&str> {
        if self.api_key.trim().is_empty() {
            return Err(Error::msg("Set your CurseForge API key in Settings first."));
        }
        Ok(self.api_key.trim())
    }

    pub fn require_addons_dir(&self) -> Result<PathBuf> {
        if self.addons_dir.trim().is_empty() {
            return Err(Error::msg("Choose your AddOns folder in Settings first."));
        }
        let dir = PathBuf::from(self.addons_dir.trim());
        if !dir.is_dir() {
            return Err(Error::msg(format!("AddOns folder does not exist: {}", dir.display())));
        }
        Ok(dir)
    }
}

#[cfg(test)]
mod tests {
    /// Lists the WoW installs found on this machine:
    /// `cargo test print_detected_installs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_detected_installs() {
        for install in super::detect_installs() {
            println!("{install:?}");
        }
    }
}
