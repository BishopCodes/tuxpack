import { invoke } from "@tauri-apps/api/core";

export interface AppConfig {
  apiKey: string;
  addonsDir: string;
  gameVersionTypeId: number | null;
}

export interface VersionType {
  id: number;
  name: string;
  slug: string;
}

export interface FileIndex {
  gameVersion: string;
  fileId: number;
  filename: string;
  releaseType: number;
  gameVersionTypeId: number | null;
}

export interface Mod {
  id: number;
  name: string;
  slug: string;
  summary: string;
  downloadCount: number;
  links: { websiteUrl: string | null };
  logo: { thumbnailUrl: string | null } | null;
  authors: { name: string }[];
  latestFilesIndexes: FileIndex[];
  dateModified: string;
}

export interface SearchPage {
  data: Mod[];
  pagination: { index: number; pageSize: number; resultCount: number; totalCount: number };
}

export interface Featured {
  featured: Mod[];
  popular: Mod[];
  recentlyUpdated: Mod[];
}

export type AddonStatus = "tracked" | "detected" | "unknown";

export interface InstalledAddon {
  modId: number | null;
  name: string;
  version: string | null;
  folders: string[];
  status: AddonStatus;
  websiteUrl: string | null;
  thumbnailUrl: string | null;
  latestFileId: number | null;
  latestVersion: string | null;
  updateAvailable: boolean;
}

export interface InstallProgress {
  modId: number;
  phase: "queued" | "resolving" | "downloading" | "installing";
  received: number;
  total: number | null;
}

export interface SharedAddons {
  gameVersionTypeId: number | null;
  mods: Mod[];
  missing: number;
}

export interface Tracked {
  modId: number;
  name: string;
  fileId: number;
  fileName: string;
  displayName: string;
  folders: string[];
}

export interface DetectedInstall {
  client: string;
  addonsDir: string;
  exists: boolean;
}

/** Display name for a WoW client folder like `_forever_` or `_classic_era_`. */
export function clientLabel(client: string) {
  const names: Record<string, string> = {
    _forever_: "WoW Forever",
    _retail_: "Retail",
    _classic_: "Classic",
    _classic_era_: "Classic Era",
    _ptr_: "PTR",
    _beta_: "Beta",
  };
  return names[client] ?? client.replace(/^_|_$/g, "").replace(/_/g, " ");
}

export const api = {
  getConfig: () => invoke<AppConfig>("get_config"),
  saveConfig: (config: AppConfig) => invoke<void>("save_config", { config }),
  platform: () => invoke<"linux" | "windows" | "macos" | string>("platform"),
  detectInstalls: () => invoke<DetectedInstall[]>("detect_installs"),
  getFlavors: () => invoke<VersionType[]>("get_flavors"),
  search: (query: string, index: number) => invoke<SearchPage>("search_addons", { query, index }),
  featured: () => invoke<Featured>("featured_addons"),
  getAddon: (modId: number) => invoke<Mod>("get_addon", { modId }),
  scan: (checkRemote: boolean) => invoke<InstalledAddon[]>("scan_addons", { checkRemote }),
  install: (modId: number) => invoke<Tracked>("install_addon", { modId }),
  cancelInstall: (modId: number) => invoke<void>("cancel_install", { modId }),
  createShareCode: (modIds: number[]) => invoke<string>("create_share_code", { modIds }),
  readShareCode: (code: string) => invoke<SharedAddons>("read_share_code", { code }),
  uninstall: (modId: number | null, folders: string[]) =>
    invoke<void>("uninstall_addon", { modId, folders }),
};
