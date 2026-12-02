<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { untrack } from "svelte";
  import { api, clientLabel, type AppConfig, type DetectedInstall, type VersionType } from "$lib/api";
  import { store } from "$lib/state.svelte";
  import Spinner from "./Spinner.svelte";

  let { onSaved }: { onSaved: () => void } = $props();

  // Edit a copy so unsaved changes don't leak into the rest of the app.
  let draft = $state<AppConfig>({ ...store.config });
  let showKey = $state(false);
  let flavors = $state<VersionType[]>([]);
  let flavorError = $state("");
  let saving = $state(false);
  let installs = $state<DetectedInstall[]>([]);
  let platform = $state("linux");

  /** Short label for where an install lives: the Wine prefix on Linux, the WoW folder elsewhere. */
  function installPlace(dir: string) {
    if (/[\\/]drive_c[\\/]/.test(dir)) return dir.replace(/[\\/]drive_c[\\/].*$/, "").replace(/^\/home\/[^/]+/, "~");
    return dir.replace(/[\\/]_[a-z_]+_[\\/]Interface[\\/]AddOns[\\/]?$/i, "");
  }

  const isForever = (f: VersionType) => /forever/i.test(f.name) || /forever/i.test(f.slug);

  async function loadFlavors() {
    flavorError = "";
    if (!store.config.apiKey) return;
    try {
      flavors = await api.getFlavors();
    } catch (e) {
      flavorError = String(e);
    }
  }

  $effect(() => {
    loadFlavors();
  });

  $effect(() => {
    api.platform().then((p) => (platform = p));
    api.detectInstalls().then((found) => {
      installs = found;
      // First run: point straight at the Forever client if there is one.
      if (!draft.addonsDir.trim() && found[0]?.client === "_forever_") draft.addonsDir = found[0].addonsDir;
    });
  });

  // The WoW client folder in the chosen path, e.g. "_forever_".
  let client = $derived(draft.addonsDir.match(/[\\/](_[a-z_]+_)[\\/]Interface[\\/]AddOns[\\/]?$/i)?.[1]?.toLowerCase());
  let foreverFlavor = $derived(flavors.find(isForever));
  let selectedFlavor = $derived(flavors.find((f) => f.id === draft.gameVersionTypeId));

  // Picking a Forever folder selects CurseForge's Forever version so searches and
  // updates don't pull Retail or Classic builds into it.
  $effect(() => {
    if (client === "_forever_" && foreverFlavor) {
      untrack(() => (draft.gameVersionTypeId = foreverFlavor!.id));
    }
  });

  async function browse() {
    const dir = await open({ directory: true, title: "Select your WoW Interface/AddOns folder" });
    if (typeof dir === "string") draft.addonsDir = dir;
  }

  async function save() {
    saving = true;
    try {
      await api.saveConfig(draft);
      store.config = { ...draft };
      store.info("Settings saved");
      if (store.configured) {
        await store.scan();
        onSaved();
      }
    } catch (e) {
      store.error(e);
    } finally {
      saving = false;
    }
  }

  let looksLikeUploadToken = $derived(
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(draft.apiKey.trim()),
  );
  let looksLikeAddons =$derived(/[\\/]Interface[\\/]AddOns[\\/]?$/i.test(draft.addonsDir.trim()));
</script>

<form
  class="settings"
  onsubmit={(e) => {
    e.preventDefault();
    save();
  }}
>
  <section>
    <label for="key">CurseForge API key</label>
    <div class="row">
      <input id="key" type={showKey ? "text" : "password"} bind:value={draft.apiKey} autocomplete="off" />
      <button type="button" onclick={() => (showKey = !showKey)}>{showKey ? "Hide" : "Show"}</button>
    </div>
    <p class="hint">
      Free from the
      <button type="button" class="link" onclick={() => openUrl("https://console.curseforge.com/")}>
        CurseForge for Studios console
      </button>
      (sign in → API keys). It's only stored in Tuxpack's settings file on this computer.
    </p>
    {#if looksLikeUploadToken}
      <p class="warn">
        This looks like a CurseForge <em>upload</em> token (from your account's API Tokens page), which only works for
        uploading your own projects. Searching and downloading needs a Core API key from the console above. Those start
        with <code>$2a$10$</code>.
      </p>
    {/if}
  </section>

  <section>
    <label for="dir">AddOns folder</label>
    <div class="row">
      <input id="dir" bind:value={draft.addonsDir} placeholder="…/World of Warcraft/_forever_/Interface/AddOns" />
      <button type="button" onclick={browse}>Browse…</button>
    </div>
    {#if installs.length}
      <div class="installs">
        <span class="hint">Found on this PC:</span>
        {#each installs as inst (inst.addonsDir)}
          <button
            type="button"
            class:selected={inst.addonsDir === draft.addonsDir}
            title={inst.addonsDir}
            onclick={() => (draft.addonsDir = inst.addonsDir)}
          >
            {clientLabel(inst.client)}
            <span class="muted">{installPlace(inst.addonsDir)}</span>
          </button>
        {/each}
      </div>
    {/if}
    <p class="hint">
      Addons are installed and updated here. For WoW Forever it's the <code>_forever_</code> client folder, e.g.<br />
      {#if platform === "windows"}
        <code>C:\Program Files (x86)\World of Warcraft\_forever_\Interface\AddOns</code>
      {:else if platform === "macos"}
        <code>/Applications/World of Warcraft/_forever_/Interface/AddOns</code>
      {:else}
        <code>~/Games/battlenet/drive_c/Program Files (x86)/World of Warcraft/_forever_/Interface/AddOns</code> (Lutris)<br />
        <code>~/.steam/steam/steamapps/compatdata/&lt;id&gt;/pfx/drive_c/…/World of Warcraft/_forever_/Interface/AddOns</code> (Steam/Proton)
      {/if}
    </p>
    {#if installs.some((i) => i.addonsDir === draft.addonsDir && !i.exists)}
      <p class="hint">The AddOns folder doesn't exist yet. It'll be created when you save.</p>
    {/if}
    {#if draft.addonsDir.trim() && !looksLikeAddons}
      <p class="warn">This path doesn't end in <code>Interface/AddOns</code>. Double-check that it's the right folder.</p>
    {/if}
  </section>

  <section>
    <label for="flavor">Game version</label>
    <select id="flavor" bind:value={draft.gameVersionTypeId} disabled={!flavors.length}>
      <option value={null}>Any version</option>
      {#each flavors as f (f.id)}
        <option value={f.id}>{f.name}</option>
      {/each}
    </select>
    <p class="hint">
      {#if flavorError}
        <span class="warn">{flavorError}</span>
      {:else if !store.config.apiKey}
        Save an API key to load the list of game versions.
      {:else if client === "_forever_" && flavors.length && !foreverFlavor}
        <span class="warn">CurseForge didn't list a Forever game version, so pick one manually or leave it on Any.</span>
      {:else if client === "_forever_" && selectedFlavor && !isForever(selectedFlavor)}
        <span class="warn">Your folder is the Forever client but {selectedFlavor.name} is selected. Addons may not load.</span>
      {:else}
        Searches and updates only use files built for this version. Choosing a <code>_forever_</code> folder selects WoW Forever automatically.
      {/if}
    </p>
  </section>

  <div>
    <button class="primary" type="submit" disabled={saving}>{#if saving}<Spinner /> Saving…{:else}Save{/if}</button>
  </div>
</form>

<style>
  .settings {
    max-width: 720px;
    display: flex;
    flex-direction: column;
    gap: 24px;
  }
  label {
    display: block;
    font-weight: 600;
    margin-bottom: 6px;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .row input {
    flex: 1;
  }
  select {
    min-width: 280px;
  }
  .installs {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
  }
  .installs .hint {
    margin: 0;
  }
  .installs button {
    font-size: 12px;
    padding: 4px 10px;
  }
  .installs button.selected {
    border-color: var(--gold);
    color: var(--gold);
  }
  .installs .muted {
    margin-left: 4px;
  }
  .hint {
    color: var(--muted);
    font-size: 12px;
    margin: 6px 0 0;
    line-height: 1.6;
  }
  .hint .link {
    font-size: 12px;
  }
  .warn {
    color: var(--gold);
    font-size: 12px;
    margin: 6px 0 0;
  }
  code {
    font-size: 11px;
    background: var(--panel-2);
    padding: 1px 4px;
    border-radius: 4px;
    word-break: break-all;
  }
</style>
