# Tuxpack — WoW Addon Manager

A CurseForge-style addon manager for **World of Warcraft: Forever** (and the other WoW clients), built with Tauri v2 (Rust) and Svelte 5. Made for Linux first, with builds for Windows and macOS too.

- **Browse** — search CurseForge for WoW addons, filtered to your game version (Forever, Retail, Classic, …), and install with one click.
- **Installed** — scans your `Interface/AddOns` folder, checks for updates, and updates one addon or all of them.
- **Share** — a short `TUX1.…` code listing your CurseForge addons. Friends paste it into their Tuxpack (on any OS) to see your addons and install the ones they want.
- **Settings** — CurseForge API key, AddOns folder and game version. Tuxpack finds WoW installs in Wine, Lutris, Bottles and Steam/Proton prefixes on Linux, under `Program Files` on any drive on Windows, and in `/Applications` on macOS. Choosing a `_forever_/Interface/AddOns` folder selects CurseForge's Forever game version automatically.

## Setup

1. Get a free API key from the [CurseForge for Studios console](https://console.curseforge.com/).
2. Install Node.js 26 (see `.nvmrc`), pnpm and Rust, plus the system dependencies Tauri needs (Arch/CachyOS: `webkit2gtk-4.1`, `gtk3`, `libsoup3`; see the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/#linux) for other distros).
3. Run it:

```sh
pnpm install
pnpm tauri dev        # development, with hot reload
pnpm tauri build      # release: .deb, .rpm and AppImage in src-tauri/target/release/bundle
```

## How addons are tracked

- Addons installed through Tuxpack are recorded in `AddOns/.tuxpack-manifest.json`, which stores the CurseForge mod id, file id and the folders each addon installed. Updates compare file ids.
- Addons installed some other way are identified by **fingerprint** whenever Tuxpack checks for updates: each folder's files are hashed the way CurseForge does it (same rules as WowUp's scanner, MurmurHash2 over whitespace-stripped files) and sent to `POST /v1/fingerprints` (WoW results only). Exact matches are adopted with their real installed file, so update checks work straight away.
- Folders that don't match exactly (edited locally, or not from CurseForge) but have `## X-Curse-Project-ID` in their `.toc` are **Detected**. Click **Manage** to reinstall the latest version so Tuxpack can track it.
- When an addon ships several `.toc` files, Tuxpack reads the one the client loads (`Foo_Forever.toc` / `Foo-Forever.toc` for Forever).
- Folders without a CurseForge id show as **Not on CurseForge**. **Find** searches CurseForge for them, and installing the match replaces the folder and tracks it from then on.
- Updates are extracted to a staging folder first, then replace the old folders. Folders the previous version installed but the new one doesn't are removed.

Settings live in the OS config folder: `~/.config/tuxpack/` on Linux, `%APPDATA%\tuxpack\` on Windows, `~/Library/Application Support/tuxpack/` on macOS. Settings from the old `~/.config/lcf/` location are picked up and moved on the next save.

## Releases

GitHub Actions builds and tests every push on Linux, Windows and macOS (`.github/workflows/ci.yml`). To publish installers:

1. Bump `version` in `src-tauri/tauri.conf.json`.
2. Push a matching tag: `git tag v0.1.0 && git push --tags` (or run **Release** from the Actions tab).
3. The workflow attaches `.deb`/`.rpm`/`.AppImage`, an Arch Linux `.pkg.tar.zst` (install with `sudo pacman -U tuxpack-bin-*.pkg.tar.zst`), `.msi`/setup `.exe`, and Apple Silicon and Intel `.dmg` files to a **draft** release. Check it, then publish.

The Arch package is built from `packaging/arch/PKGBUILD`, which repackages the `.deb`. The release also carries that PKGBUILD with its checksum filled in, ready to push to the AUR as `tuxpack-bin`.

The Windows and macOS builds aren't code-signed yet. Windows SmartScreen will warn ("More info → Run anyway"), and macOS may refuse to open a downloaded app until it's cleared with `xattr -cr /Applications/Tuxpack.app`. Signing needs an Apple Developer account (the `APPLE_*` secrets are stubbed in `release.yml`) and, for Windows, a code-signing certificate.

## Layout

```
src-tauri/src/
  lib.rs         Tauri commands (search, scan, install, uninstall, config)
  curseforge.rs  CurseForge REST client
  addons.rs      manifest, .toc parsing, zip install
  fingerprint.rs CurseForge folder fingerprints
  config.rs      settings file
src/
  lib/state.svelte.ts   shared app state
  lib/components/       Installed, Browse, Settings tabs
```

## Possible next steps

- Per-addon release channel (beta/alpha), pinning and ignore lists
- Support for several WoW installs (Retail and Classic side by side)
