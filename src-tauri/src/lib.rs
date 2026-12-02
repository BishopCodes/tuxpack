mod addons;
mod config;
mod curseforge;
mod error;
mod fingerprint;
mod share;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use addons::{Manifest, Tracked};
use config::AppConfig;
use curseforge::{Client, Featured, File, FingerprintMatch, SearchPage, VersionType};
use error::{Error, Result};

struct AppState {
    http: reqwest::Client,
    /// Serializes installs so concurrent updates can't race on the manifest or folders.
    install_lock: tokio::sync::Mutex<()>,
    /// Cancel flags for installs that are queued or running, by mod id.
    cancels: Mutex<HashMap<i64, Arc<CancelFlag>>>,
}

#[derive(Default)]
struct CancelFlag {
    set: AtomicBool,
    notify: tokio::sync::Notify,
}

impl CancelFlag {
    fn cancel(&self) {
        self.set.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    fn is_cancelled(&self) -> bool {
        self.set.load(Ordering::SeqCst)
    }

    /// Resolves once `cancel` is called (immediately if it already was).
    async fn cancelled(&self) {
        let notified = self.notify.notified();
        tokio::pin!(notified);
        // Register before checking the flag so a cancel in between isn't missed.
        notified.as_mut().enable();
        if !self.is_cancelled() {
            notified.await;
        }
    }
}

/// Progress of one install, sent to the frontend as the `install-progress` event.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallProgress {
    mod_id: i64,
    phase: Phase,
    received: u64,
    total: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    /// Waiting for another install to finish.
    Queued,
    /// Looking up the latest file.
    Resolving,
    Downloading,
    /// Replacing folders on disk. Can't be cancelled.
    Installing,
}

/// Removes an install's cancel flag however the install ends.
struct CancelGuard<'a> {
    state: &'a AppState,
    mod_id: i64,
}

impl Drop for CancelGuard<'_> {
    fn drop(&mut self) {
        self.state.cancels.lock().unwrap().remove(&self.mod_id);
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum AddonStatus {
    /// Installed through this app; we know the exact file id.
    Tracked,
    /// Has `X-Curse-Project-ID` in its .toc but wasn't installed by us.
    Detected,
    /// No CurseForge id; can only be removed or matched by searching.
    Unknown,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstalledAddon {
    mod_id: Option<i64>,
    name: String,
    version: Option<String>,
    folders: Vec<String>,
    status: AddonStatus,
    website_url: Option<String>,
    thumbnail_url: Option<String>,
    latest_file_id: Option<i64>,
    latest_version: Option<String>,
    update_available: bool,
}

#[tauri::command]
fn get_config() -> Result<AppConfig> {
    config::load()
}

#[tauri::command]
fn save_config(config: AppConfig) -> Result<()> {
    config::save(&config)
}

/// `linux`, `windows` or `macos`, for platform-specific hints in the UI.
#[tauri::command]
fn platform() -> &'static str {
    std::env::consts::OS
}

#[tauri::command]
async fn detect_installs() -> Vec<config::DetectedInstall> {
    tauri::async_runtime::spawn_blocking(config::detect_installs).await.unwrap_or_default()
}

#[tauri::command]
async fn get_flavors(state: State<'_, AppState>) -> Result<Vec<VersionType>> {
    let cfg = config::load()?;
    Client::new(&state.http, cfg.require_api_key()?).version_types().await
}

#[tauri::command]
async fn search_addons(state: State<'_, AppState>, query: String, index: i64) -> Result<SearchPage> {
    let cfg = config::load()?;
    Client::new(&state.http, cfg.require_api_key()?)
        .search(query.trim(), cfg.game_version_type_id, index, 30)
        .await
}

#[tauri::command]
async fn featured_addons(state: State<'_, AppState>) -> Result<Featured> {
    let cfg = config::load()?;
    Client::new(&state.http, cfg.require_api_key()?).featured(cfg.game_version_type_id).await
}

#[tauri::command]
async fn get_addon(state: State<'_, AppState>, mod_id: i64) -> Result<curseforge::Mod> {
    let cfg = config::load()?;
    let m = Client::new(&state.http, cfg.require_api_key()?).get_mod(mod_id).await?;
    if m.game_id != curseforge::WOW_GAME_ID {
        return Err(Error::msg(format!("Project {mod_id} isn't a World of Warcraft addon.")));
    }
    Ok(m)
}

/// A friend's addon list, decoded from their share code.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SharedAddons {
    game_version_type_id: Option<i64>,
    mods: Vec<curseforge::Mod>,
    /// Ids in the code that CurseForge no longer has (deleted projects).
    missing: usize,
}

#[tauri::command]
fn create_share_code(mod_ids: Vec<i64>) -> Result<String> {
    let cfg = config::load()?;
    Ok(share::encode(&share::ShareList { game_version_type_id: cfg.game_version_type_id, mod_ids }))
}

#[tauri::command]
async fn read_share_code(state: State<'_, AppState>, code: String) -> Result<SharedAddons> {
    let list = share::decode(&code)?;
    let cfg = config::load()?;
    let mut mods = Client::new(&state.http, cfg.require_api_key()?).get_mods(&list.mod_ids).await?;
    mods.retain(|m| m.game_id == curseforge::WOW_GAME_ID);
    mods.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(SharedAddons {
        game_version_type_id: list.game_version_type_id,
        missing: list.mod_ids.len().saturating_sub(mods.len()),
        mods,
    })
}

#[tauri::command]
async fn scan_addons(state: State<'_, AppState>, check_remote: bool) -> Result<Vec<InstalledAddon>> {
    let cfg = config::load()?;
    let dir = cfg.require_addons_dir()?;
    let mut manifest = Manifest::load(&dir)?;
    let folders = addons::scan_folders(&dir)?;
    let present: HashSet<&str> = folders.iter().map(|f| f.folder.as_str()).collect();

    // Forget addons the user deleted by hand.
    let before = manifest.addons.len();
    manifest.addons.retain(|_, t| t.folders.iter().any(|f| present.contains(f.as_str())));
    if manifest.addons.len() != before {
        manifest.save(&dir)?;
    }

    if check_remote {
        let client = Client::new(&state.http, cfg.require_api_key()?);
        adopt_by_fingerprint(&client, &dir, &mut manifest, &folders).await?;
    }

    let toc_version: HashMap<&str, Option<String>> =
        folders.iter().map(|f| (f.folder.as_str(), f.version.clone())).collect();
    let claimed: HashSet<&str> =
        manifest.addons.values().flat_map(|t| t.folders.iter().map(String::as_str)).collect();

    let mut out: Vec<InstalledAddon> = manifest
        .addons
        .values()
        .map(|t| InstalledAddon {
            mod_id: Some(t.mod_id),
            name: t.name.clone(),
            version: Some(t.display_name.clone()),
            folders: t.folders.clone(),
            status: AddonStatus::Tracked,
            website_url: t.website_url.clone(),
            thumbnail_url: t.thumbnail_url.clone(),
            latest_file_id: None,
            latest_version: None,
            update_available: false,
        })
        .collect();

    // Group untracked folders by CurseForge project id; the rest are unknown.
    let mut detected: BTreeMap<i64, Vec<&addons::TocInfo>> = BTreeMap::new();
    for info in folders.iter().filter(|f| !claimed.contains(f.folder.as_str())) {
        match info.curse_project_id {
            Some(id) if !manifest.addons.contains_key(&id) => detected.entry(id).or_default().push(info),
            Some(_) => {} // extra folder of a tracked project that the zip no longer ships
            None => out.push(InstalledAddon {
                mod_id: None,
                name: info.title.clone(),
                version: info.version.clone(),
                folders: vec![info.folder.clone()],
                status: AddonStatus::Unknown,
                website_url: None,
                thumbnail_url: None,
                latest_file_id: None,
                latest_version: None,
                update_available: false,
            }),
        }
    }
    for (id, infos) in detected {
        // The shortest folder name is usually the main module (e.g. "DBM-Core" over "DBM-Core-Extras").
        let main = infos.iter().min_by_key(|i| i.folder.len()).unwrap();
        out.push(InstalledAddon {
            mod_id: Some(id),
            name: main.title.clone(),
            version: toc_version.get(main.folder.as_str()).cloned().flatten(),
            folders: infos.iter().map(|i| i.folder.clone()).collect(),
            status: AddonStatus::Detected,
            website_url: None,
            thumbnail_url: None,
            latest_file_id: None,
            latest_version: None,
            update_available: false,
        });
    }

    if check_remote {
        let api_key = cfg.require_api_key()?;
        let ids: Vec<i64> = out.iter().filter_map(|a| a.mod_id).collect();
        let mods = Client::new(&state.http, api_key).get_mods(&ids).await?;
        let by_id: HashMap<i64, &curseforge::Mod> = mods.iter().map(|m| (m.id, m)).collect();
        for addon in &mut out {
            let Some(m) = addon.mod_id.and_then(|id| by_id.get(&id)) else { continue };
            addon.name = m.name.clone();
            addon.website_url = m.links.website_url.clone();
            addon.thumbnail_url = m.logo.as_ref().and_then(|l| l.thumbnail_url.clone());
            if let Some(latest) = m.latest_file(cfg.game_version_type_id) {
                addon.latest_file_id = Some(latest.file_id);
                addon.latest_version = Some(latest.filename.trim_end_matches(".zip").to_string());
                if let (AddonStatus::Tracked, Some(t)) = (&addon.status, manifest.addons.get(&m.id)) {
                    addon.update_available = latest.file_id > t.file_id;
                }
            }
        }

        // Keep names and links fresh for offline scans; fingerprint matches start with the .toc title.
        let mut changed = false;
        for t in manifest.addons.values_mut() {
            let Some(m) = by_id.get(&t.mod_id) else { continue };
            let thumb = m.logo.as_ref().and_then(|l| l.thumbnail_url.clone());
            if t.name != m.name || t.website_url != m.links.website_url || t.thumbnail_url != thumb {
                (t.name, t.website_url, t.thumbnail_url) = (m.name.clone(), m.links.website_url.clone(), thumb);
                changed = true;
            }
        }
        if changed {
            manifest.save(&dir)?;
        }
    }

    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

/// Assigns local addon folders to the CurseForge files whose modules match them by name
/// and fingerprint. Returns mod id → (file, local folders). When several projects claim a
/// folder (a library shipped standalone and embedded elsewhere, say), the project matching
/// the most folders wins.
fn assign_matches(local: &[(String, u32)], matches: &[FingerprintMatch]) -> BTreeMap<i64, (File, Vec<String>)> {
    let folders_of = |m: &FingerprintMatch| -> Vec<&str> {
        local
            .iter()
            .filter(|(folder, fp)| {
                m.file.modules.iter().any(|md| md.name.eq_ignore_ascii_case(folder) && md.fingerprint == *fp as i64)
            })
            .map(|(folder, _)| folder.as_str())
            .collect()
    };
    let covered: Vec<Vec<&str>> = matches.iter().map(folders_of).collect();

    let mut out: BTreeMap<i64, (File, Vec<String>)> = BTreeMap::new();
    for (folder, _) in local {
        let best = (0..matches.len())
            .filter(|&i| covered[i].contains(&folder.as_str()))
            .max_by_key(|&i| (covered[i].len(), std::cmp::Reverse(matches[i].id)));
        let Some(i) = best else { continue };
        let entry = out.entry(matches[i].id).or_insert_with(|| (matches[i].file.clone(), vec![]));
        // Folders from different files of one project: keep the older file id so the
        // next update reinstalls them all from one release.
        if matches[i].file.id < entry.0.id {
            entry.0 = matches[i].file.clone();
        }
        entry.1.push(folder.clone());
    }
    out
}

/// Fingerprints folders the manifest doesn't know and adopts exact CurseForge matches,
/// recording the installed file so update checks work without reinstalling.
async fn adopt_by_fingerprint(
    client: &Client<'_>,
    dir: &std::path::Path,
    manifest: &mut Manifest,
    folders: &[addons::TocInfo],
) -> Result<()> {
    let claimed: HashSet<&str> =
        manifest.addons.values().flat_map(|t| t.folders.iter().map(String::as_str)).collect();
    let unclaimed: Vec<String> =
        folders.iter().map(|f| f.folder.clone()).filter(|f| !claimed.contains(f.as_str())).collect();
    if unclaimed.is_empty() {
        return Ok(());
    }

    let base = dir.to_path_buf();
    let local: Vec<(String, u32)> = tauri::async_runtime::spawn_blocking(move || {
        unclaimed
            .into_iter()
            .filter_map(|f| fingerprint::folder_fingerprint(&base.join(&f)).map(|fp| (f, fp)))
            .collect()
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))?;

    let fps: Vec<u32> = local.iter().map(|(_, fp)| *fp).collect();
    let matches = client.fingerprint_matches(&fps).await?;
    let titles: HashMap<&str, &str> = folders.iter().map(|f| (f.folder.as_str(), f.title.as_str())).collect();

    let mut adopted = false;
    for (mod_id, (file, mut folders)) in assign_matches(&local, &matches) {
        if manifest.addons.contains_key(&mod_id) {
            continue;
        }
        folders.sort_by_key(|f| f.len());
        manifest.addons.insert(
            mod_id,
            Tracked {
                mod_id,
                name: titles.get(folders[0].as_str()).unwrap_or(&folders[0].as_str()).to_string(),
                file_id: file.id,
                file_name: file.file_name,
                display_name: file.display_name,
                folders,
                website_url: None,
                thumbnail_url: None,
            },
        );
        adopted = true;
    }
    if adopted {
        manifest.save(dir)?;
    }
    Ok(())
}

/// Installs the newest file of a CurseForge project for the configured flavor.
/// Used for fresh installs, updates and adopting detected addons alike. Reports
/// progress through `install-progress` events and stops early on `cancel_install`.
#[tauri::command]
async fn install_addon(app: AppHandle, state: State<'_, AppState>, mod_id: i64) -> Result<Tracked> {
    let cancel = Arc::new(CancelFlag::default());
    {
        let mut cancels = state.cancels.lock().unwrap();
        if cancels.contains_key(&mod_id) {
            return Err(Error::msg("That addon is already being installed."));
        }
        cancels.insert(mod_id, cancel.clone());
    }
    let _cleanup = CancelGuard { state: &state, mod_id };

    let emit = |phase, received, total| {
        let _ = app.emit("install-progress", InstallProgress { mod_id, phase, received, total });
    };

    // Waiting in the queue and the network work both stop as soon as Cancel is pressed;
    // dropping the future aborts any request in flight.
    emit(Phase::Queued, 0, None);
    let _guard = tokio::select! {
        guard = state.install_lock.lock() => guard,
        _ = cancel.cancelled() => return Err(Error::Cancelled),
    };
    emit(Phase::Resolving, 0, None);

    let cfg = config::load()?;
    let dir = cfg.require_addons_dir()?;
    let client = Client::new(&state.http, cfg.require_api_key()?);

    let fetch = async {
        let m = client.get_mod(mod_id).await?;
        let latest = m
            .latest_file(cfg.game_version_type_id)
            .ok_or_else(|| Error::msg(format!("{} has no files for the selected game flavor.", m.name)))?;
        let file = client.get_file(mod_id, latest.file_id).await?;

        // Chunks arrive far faster than the UI needs; send at most ~10 updates a second.
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let bytes = client
            .download(&file, |received, total| {
                if last_emit.elapsed() >= Duration::from_millis(100) || Some(received) == total {
                    last_emit = Instant::now();
                    emit(Phase::Downloading, received, total);
                }
                Ok(())
            })
            .await?;
        Ok::<_, Error>((m, file, bytes))
    };
    let (m, file, bytes) = tokio::select! {
        result = fetch => result?,
        _ = cancel.cancelled() => return Err(Error::Cancelled),
    };
    // Last chance to back out; from here the old folders get replaced.
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    emit(Phase::Installing, 0, None);

    let manifest = Manifest::load(&dir)?;
    let old_folders = manifest.addons.get(&mod_id).map(|t| t.folders.clone()).unwrap_or_default();
    let install_dir = dir.clone();
    let folders = tauri::async_runtime::spawn_blocking(move || {
        addons::install_zip(&install_dir, &bytes, &old_folders)
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))??;

    let tracked = Tracked {
        mod_id,
        name: m.name.clone(),
        file_id: file.id,
        file_name: file.file_name.clone(),
        display_name: file.display_name.clone(),
        folders,
        website_url: m.links.website_url.clone(),
        thumbnail_url: m.logo.as_ref().and_then(|l| l.thumbnail_url.clone()),
    };
    // Reload in case the manifest changed while downloading (e.g. an uninstall).
    let mut manifest = Manifest::load(&dir)?;
    manifest.addons.insert(mod_id, tracked.clone());
    manifest.save(&dir)?;
    Ok(tracked)
}

/// Asks a queued or running install to stop. Has no effect once it's replacing folders.
#[tauri::command]
fn cancel_install(state: State<'_, AppState>, mod_id: i64) {
    if let Some(flag) = state.cancels.lock().unwrap().get(&mod_id) {
        flag.cancel();
    }
}

#[tauri::command]
async fn uninstall_addon(
    state: State<'_, AppState>,
    mod_id: Option<i64>,
    folders: Vec<String>,
) -> Result<()> {
    let _guard = state.install_lock.lock().await;
    let cfg = config::load()?;
    let dir = cfg.require_addons_dir()?;
    let mut manifest = Manifest::load(&dir)?;
    let mut to_remove = folders;
    if let Some(t) = mod_id.and_then(|id| manifest.addons.remove(&id)) {
        to_remove.extend(t.folders);
    }
    addons::remove_folders(&dir, &to_remove)?;
    manifest.save(&dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use curseforge::Module;

    fn file_match(mod_id: i64, file_id: i64, modules: &[(&str, u32)]) -> FingerprintMatch {
        FingerprintMatch {
            id: mod_id,
            file: File {
                id: file_id,
                modules: modules
                    .iter()
                    .map(|(n, fp)| Module { name: n.to_string(), fingerprint: *fp as i64 })
                    .collect(),
                ..Default::default()
            },
        }
    }

    #[test]
    fn assigns_shared_folders_to_the_bigger_project() {
        let local = vec![
            ("Questie".to_string(), 1),
            ("QuestieDB".to_string(), 2),
            ("LibStub".to_string(), 3),
            ("Modified".to_string(), 4),
        ];
        let matches = vec![
            file_match(10, 100, &[("LibStub", 3)]),
            file_match(20, 200, &[("Questie", 1), ("QuestieDB", 2), ("LibStub", 3)]),
            // Same folder name, different fingerprint: the local copy was edited.
            file_match(30, 300, &[("Modified", 99)]),
        ];

        let assigned = assign_matches(&local, &matches);

        assert_eq!(assigned.keys().copied().collect::<Vec<_>>(), vec![20]);
        assert_eq!(assigned[&20].0.id, 200);
        assert_eq!(assigned[&20].1, vec!["Questie", "QuestieDB", "LibStub"]);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let http = reqwest::Client::builder()
        .user_agent(concat!("tuxpack/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("failed to build HTTP client");

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            http,
            install_lock: tokio::sync::Mutex::new(()),
            cancels: Mutex::new(HashMap::new()),
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            detect_installs,
            platform,
            get_flavors,
            search_addons,
            featured_addons,
            get_addon,
            scan_addons,
            install_addon,
            uninstall_addon,
            cancel_install,
            create_share_code,
            read_share_code,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// End-to-end install against the live API into a temp folder:
/// `TUXPACK_API_KEY=... cargo test live_install -- --ignored --nocapture`
#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    #[ignore]
    fn live_install() {
        let key = std::env::var("TUXPACK_API_KEY").expect("set TUXPACK_API_KEY");
        let http = reqwest::Client::new();
        let dir = std::env::temp_dir().join(format!("tuxpack-live-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        tauri::async_runtime::block_on(async {
            let client = Client::new(&http, &key);
            let forever = client.version_types().await.unwrap().into_iter().find(|v| v.slug == "wow-forever").unwrap();
            let featured = client.featured(Some(forever.id)).await.unwrap();
            println!("popular for {}: {:?}", forever.name, featured.popular.iter().map(|m| &m.name).collect::<Vec<_>>());

            for mod_id in [1733610, 1713547] {
                let m = client.get_mod(mod_id).await.unwrap();
                let latest = m.latest_file(Some(forever.id)).unwrap();
                let file = client.get_file(mod_id, latest.file_id).await.unwrap();
                let bytes = client.download(&file, |_, _| Ok(())).await.unwrap();
                let folders = addons::install_zip(&dir, &bytes, &[]).unwrap();
                println!("{} -> {} ({} bytes) -> {:?}", m.name, file.display_name, bytes.len(), folders);
            }
            let scanned = addons::scan_folders(&dir).unwrap();
            let local: Vec<(String, u32)> = scanned
                .iter()
                .filter_map(|f| fingerprint::folder_fingerprint(&dir.join(&f.folder)).map(|fp| (f.folder.clone(), fp)))
                .collect();
            let matches = client.fingerprint_matches(&local.iter().map(|l| l.1).collect::<Vec<_>>()).await.unwrap();
            let assigned = assign_matches(&local, &matches);
            println!("fingerprint-identified freshly installed: {:?}", assigned.iter().map(|(id, (_, f))| (id, f)).collect::<Vec<_>>());
        });
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod cancel_tests {
    use super::*;

    #[test]
    fn cancel_wakes_waiters_and_is_sticky() {
        tauri::async_runtime::block_on(async {
            let flag = Arc::new(CancelFlag::default());
            let lock = tokio::sync::Mutex::new(());
            let held = lock.lock().await;

            // A queued install waiting on the lock gives up as soon as it's cancelled.
            let waiter = async {
                tokio::select! {
                    _ = lock.lock() => "got lock",
                    _ = flag.cancelled() => "cancelled",
                }
            };
            let canceller = async {
                tokio::task::yield_now().await;
                flag.cancel();
            };
            let (outcome, _) = tokio::join!(waiter, canceller);
            assert_eq!(outcome, "cancelled");
            drop(held);

            // Cancelling before anyone waits still counts.
            flag.cancelled().await;
            assert!(flag.is_cancelled());
        });
    }
}
