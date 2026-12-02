<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { store } from "$lib/state.svelte";
  import type { InstalledAddon } from "$lib/api";
  import AddonTask from "./AddonTask.svelte";
  import Spinner from "./Spinner.svelte";

  let {
    onBrowse,
    onSettings,
  }: { onBrowse: (query?: string) => void; onSettings: () => void } = $props();

  let filter = $state("");

  let shown = $derived(
    store.installed.filter(
      (a) =>
        !filter ||
        a.name.toLowerCase().includes(filter.toLowerCase()) ||
        a.folders.some((f) => f.toLowerCase().includes(filter.toLowerCase())),
    ),
  );

  async function remove(addon: InstalledAddon) {
    const what = addon.folders.length > 1 ? `${addon.folders.length} folders` : addon.folders[0];
    if (!confirm(`Remove ${addon.name}? This deletes ${what} from your AddOns folder.`)) return;
    await store.uninstall(addon);
  }

  const statusLabel = { tracked: "Managed", detected: "Detected", unknown: "Not on CurseForge" };
</script>

{#if !store.configured}
  <div class="empty">
    <p>Set your CurseForge API key and AddOns folder to get started.</p>
    <button class="primary" onclick={onSettings}>Open Settings</button>
  </div>
{:else}
  <div class="toolbar">
    <input placeholder="Filter installed addons…" bind:value={filter} />
    <span class="spacer"></span>
    <button onclick={() => store.scan(true)} disabled={store.scanning || store.installing}>
      {#if store.scanning}<Spinner /> Checking…{:else}Check for updates{/if}
    </button>
    {#if store.installing}
      <button class="danger" onclick={() => store.cancelAll()}>Cancel all</button>
    {:else}
      <button class="primary" onclick={() => store.updateAll()} disabled={!store.updates.length || store.scanning}>
        Update all ({store.updates.length})
      </button>
    {/if}
  </div>

  {#if store.installed.length === 0 && store.scanning}
    <div class="empty"><Spinner size={22} /><p>Scanning your addons…</p></div>
  {:else if store.installed.length === 0}
    <div class="empty">
      <p>No addons found in <code>{store.config.addonsDir}</code>.</p>
      <button class="primary" onclick={() => onBrowse()}>Browse CurseForge</button>
    </div>
  {:else}
    <table>
      <thead>
        <tr>
          <th>Addon</th>
          <th>Installed</th>
          <th>Latest</th>
          <th>Status</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each shown as addon (addon.modId ?? addon.folders[0])}
          <tr class:has-update={addon.updateAvailable}>
            <td class="name">
              {#if addon.thumbnailUrl}
                <img src={addon.thumbnailUrl} alt="" />
              {:else}
                <div class="ph">{addon.name.charAt(0)}</div>
              {/if}
              <div>
                {#if addon.websiteUrl}
                  <button class="link title" onclick={() => openUrl(addon.websiteUrl!)}>{addon.name}</button>
                {:else}
                  <span class="title">{addon.name}</span>
                {/if}
                <div class="muted folders" title={addon.folders.join("\n")}>
                  {addon.folders.length > 1 ? `${addon.folders[0]} +${addon.folders.length - 1} more` : addon.folders[0]}
                </div>
              </div>
            </td>
            <td class="ver">{addon.version ?? "—"}</td>
            <td class="ver">
              {#if addon.latestVersion}
                <span class:gold={addon.updateAvailable}>{addon.latestVersion}</span>
              {:else}
                <span class="muted">{store.checkedRemote || addon.modId == null ? "—" : "?"}</span>
              {/if}
            </td>
            <td>
              <span
                class="badge"
                class:green={addon.status === "tracked" && !addon.updateAvailable}
                class:gold={addon.updateAvailable}
                class:blue={addon.status === "detected"}
              >
                {addon.updateAvailable ? "Update available" : statusLabel[addon.status]}
              </span>
            </td>
            <td class="actions">
              {#if addon.modId != null && store.tasks[addon.modId]}
                <AddonTask modId={addon.modId} />
              {:else if addon.updateAvailable}
                <button class="primary" onclick={() => store.install(addon.modId!)}>Update</button>
              {:else if addon.status === "detected"}
                <button
                  title="Reinstall the latest version so Tuxpack can track updates"
                  onclick={() => store.install(addon.modId!)}
                >
                  Manage
                </button>
              {:else if addon.status === "unknown"}
                <button
                  title="Search CurseForge for this addon. Installing it from there lets Tuxpack track updates."
                  onclick={() => onBrowse(addon.name)}
                >
                  Find
                </button>
              {/if}
              {#if addon.modId == null || !store.tasks[addon.modId]}
                <button class="danger" onclick={() => remove(addon)}>Remove</button>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

<style>
  .toolbar {
    display: flex;
    gap: 8px;
    margin-bottom: 16px;
  }
  .toolbar input {
    width: 280px;
  }
  .spacer {
    flex: 1;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
  }
  th {
    text-align: left;
    font-weight: 500;
    color: var(--muted);
    font-size: 12px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--border);
  }
  td {
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
  }
  tr:last-child td {
    border-bottom: none;
  }
  tr.has-update {
    background: color-mix(in srgb, var(--gold) 5%, transparent);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .name img,
  .ph {
    width: 36px;
    height: 36px;
    border-radius: 6px;
    object-fit: cover;
    flex-shrink: 0;
  }
  .ph {
    display: grid;
    place-items: center;
    background: var(--panel-2);
    color: var(--muted);
    font-weight: 700;
  }
  .title {
    font-weight: 600;
    color: var(--text);
    text-align: left;
  }
  button.title:hover {
    color: var(--gold);
  }
  .folders {
    font-size: 12px;
  }
  .ver {
    font-size: 12px;
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .gold {
    color: var(--gold);
  }
  .actions {
    text-align: right;
    white-space: nowrap;
  }
  .actions button {
    margin-left: 4px;
  }
</style>
