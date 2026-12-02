import { listen } from "@tauri-apps/api/event";
import { api, type AppConfig, type InstallProgress, type InstalledAddon } from "./api";

/** App-wide state shared by the Installed, Browse and Settings tabs. */
class Store {
  config = $state<AppConfig>({ apiKey: "", addonsDir: "", gameVersionTypeId: null });
  installed = $state<InstalledAddon[]>([]);
  scanning = $state(false);
  checkedRemote = $state(false);
  /** What each busy addon is doing, by mod id. While set, only Cancel is offered for it. */
  tasks = $state<Record<number, "install" | "remove">>({});
  /** Latest progress event per installing addon. */
  progress = $state<Record<number, InstallProgress>>({});
  message = $state<{ kind: "error" | "info"; text: string } | null>(null);

  get configured() {
    return this.config.apiKey.trim() !== "" && this.config.addonsDir.trim() !== "";
  }

  /** Starts listening for install progress from the backend. Call once at startup. */
  async listenProgress() {
    await listen<InstallProgress>("install-progress", (e) => {
      if (this.tasks[e.payload.modId] === "install") this.progress[e.payload.modId] = e.payload;
    });
  }

  get installing() {
    return Object.values(this.tasks).some((t) => t === "install");
  }

  get updates() {
    return this.installed.filter((a) => a.updateAvailable);
  }

  /** Mod id → installed addon, for showing install state in search results. */
  get byModId() {
    return new Map(this.installed.filter((a) => a.modId != null).map((a) => [a.modId!, a]));
  }

  error(e: unknown) {
    this.message = { kind: "error", text: String(e) };
  }

  info(text: string) {
    this.message = { kind: "info", text };
  }

  async loadConfig() {
    try {
      this.config = await api.getConfig();
    } catch (e) {
      this.error(e);
    }
  }

  async scan(checkRemote = this.config.apiKey.trim() !== "") {
    if (!this.config.addonsDir.trim()) return;
    this.scanning = true;
    try {
      const managedBefore = this.installed.filter((a) => a.status === "tracked").length;
      this.installed = await api.scan(checkRemote);
      this.checkedRemote = checkRemote;
      // Remote scans fingerprint unmanaged folders and adopt exact CurseForge matches.
      const adopted = this.installed.filter((a) => a.status === "tracked").length - managedBefore;
      if (checkRemote && adopted > 0) {
        this.info(`Identified ${adopted} addon${adopted === 1 ? "" : "s"} on CurseForge`);
      }
    } catch (e) {
      this.error(e);
    } finally {
      this.scanning = false;
    }
  }

  private async withTask(modId: number, task: "install" | "remove", fn: () => Promise<void>) {
    if (this.tasks[modId]) return;
    this.tasks[modId] = task;
    try {
      await fn();
    } finally {
      delete this.tasks[modId];
      delete this.progress[modId];
    }
  }

  /** Installs or updates one addon. Resolves to true if it finished (not failed or cancelled). */
  async install(modId: number, rescan = true): Promise<boolean> {
    let ok = false;
    await this.withTask(modId, "install", async () => {
      const name = this.byModId.get(modId)?.name;
      try {
        const t = await api.install(modId);
        ok = true;
        if (rescan) {
          this.info(`Installed ${t.name} (${t.displayName})`);
          await this.scan();
        }
      } catch (e) {
        if (String(e) === "Cancelled") this.info(`Cancelled ${name ?? "install"}`);
        else this.error(e);
      }
    });
    return ok;
  }

  cancel(modId: number) {
    api.cancelInstall(modId);
  }

  cancelAll() {
    for (const [id, task] of Object.entries(this.tasks)) if (task === "install") this.cancel(Number(id));
  }

  /** Queues installs at once (the backend runs them one at a time), then rescans. */
  async installMany(ids: number[], verb = "Installed") {
    const results = await Promise.all(ids.map((id) => this.install(id, false)));
    await this.scan();
    const done = results.filter(Boolean).length;
    if (done) this.info(`${verb} ${done} addon${done === 1 ? "" : "s"}`);
  }

  async updateAll() {
    await this.installMany(
      this.updates.map((a) => a.modId!),
      "Updated",
    );
  }

  async uninstall(addon: InstalledAddon) {
    const run = async () => {
      try {
        await api.uninstall(addon.modId, addon.folders);
        this.info(`Removed ${addon.name}`);
        await this.scan();
      } catch (e) {
        this.error(e);
      }
    };
    if (addon.modId != null) await this.withTask(addon.modId, "remove", run);
    else await run();
  }
}

export const store = new Store();
