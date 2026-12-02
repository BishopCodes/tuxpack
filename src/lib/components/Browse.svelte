<script lang="ts">
  import { untrack } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, type Featured, type Mod } from "$lib/api";
  import { store } from "$lib/state.svelte";
  import AddonTask from "./AddonTask.svelte";
  import Spinner from "./Spinner.svelte";

  let { initialQuery = "", onSettings }: { initialQuery?: string; onSettings: () => void } = $props();

  let query = $state(untrack(() => initialQuery));
  /** Search or Project ID results; null shows CurseForge's curated lists instead. */
  let results = $state<Mod[] | null>(null);
  let total = $state(0);
  let loading = $state(false);
  let featured = $state<Featured | null>(null);

  async function loadFeatured() {
    try {
      featured = await api.featured();
    } catch (e) {
      store.error(e);
    }
  }

  async function search(append = false) {
    const q = query.trim();
    if (!q) {
      results = null;
      return;
    }
    loading = true;
    try {
      // A Project ID (or a link containing one) looks the addon up directly.
      const id = q.match(/^\d+$/)?.[0] ?? q.match(/[?&/](?:projectId=|projects\/)(\d+)/)?.[1];
      if (id) {
        results = [await api.getAddon(Number(id))];
        total = 1;
      } else {
        const page = await api.search(q, append ? (results?.length ?? 0) : 0);
        results = append ? [...(results ?? []), ...page.data] : page.data;
        total = page.pagination.totalCount;
      }
    } catch (e) {
      store.error(e);
    } finally {
      loading = false;
    }
  }

  function formatCount(n: number) {
    if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
    if (n >= 1e3) return `${(n / 1e3).toFixed(0)}K`;
    return String(Math.round(n));
  }

  $effect(() => {
    if (!store.config.apiKey) return;
    untrack(() => {
      loadFeatured();
      if (query.trim()) search();
    });
  });
</script>

{#snippet card(mod: Mod)}
  {@const installed = store.byModId.get(mod.id)}
  <article>
    {#if mod.logo?.thumbnailUrl}
      <img src={mod.logo.thumbnailUrl} alt="" />
    {:else}
      <div class="ph">{mod.name.charAt(0)}</div>
    {/if}
    <div class="body">
      <div class="head">
        <button class="link title" onclick={() => mod.links.websiteUrl && openUrl(mod.links.websiteUrl)}>
          {mod.name}
        </button>
      </div>
      <div class="muted meta">
        by {mod.authors.map((a) => a.name).join(", ") || "unknown"} · {formatCount(mod.downloadCount)} downloads
      </div>
      <p>{mod.summary}</p>
    </div>
    <div class="action">
      {#if store.tasks[mod.id]}
        <AddonTask modId={mod.id} />
      {:else if installed?.updateAvailable}
        <button class="primary" onclick={() => store.install(mod.id)}>Update</button>
      {:else if installed?.status === "tracked"}
        <span class="badge green">Installed</span>
      {:else}
        <button class="primary" disabled={!store.config.addonsDir} onclick={() => store.install(mod.id)}>
          {installed ? "Reinstall" : "Install"}
        </button>
      {/if}
    </div>
  </article>
{/snippet}

{#if !store.config.apiKey}
  <div class="empty">
    <p>Add your CurseForge API key to browse addons.</p>
    <button class="primary" onclick={onSettings}>Open Settings</button>
  </div>
{:else}
  <form
    class="search"
    onsubmit={(e) => {
      e.preventDefault();
      search();
    }}
  >
    <input placeholder="Search CurseForge, or enter a Project ID…" bind:value={query} />
    <button class="primary" type="submit" disabled={loading}>
      {#if loading}<Spinner /> Searching…{:else}Search{/if}
    </button>
    {#if results}
      <button
        type="button"
        onclick={() => {
          query = "";
          results = null;
        }}>Clear</button
      >
    {/if}
  </form>

  {#if results}
    {#if results.length === 0 && !loading}
      <div class="empty">No addons found for “{query}”.</div>
    {/if}
    <div class="grid">
      {#each results as mod (mod.id)}
        {@render card(mod)}
      {/each}
    </div>
    {#if results.length < total}
      <div class="more">
        <button onclick={() => search(true)} disabled={loading}>
          {#if loading}<Spinner /> Loading…{:else}Load more{/if}
        </button>
      </div>
    {/if}
  {:else if featured}
    {#each [["Popular", featured.popular], ["Featured", featured.featured], ["Recently updated", featured.recentlyUpdated]] as const as [heading, mods] (heading)}
      {#if mods.length}
        <h2>{heading}</h2>
        <div class="grid">
          {#each mods as mod (mod.id)}
            {@render card(mod)}
          {/each}
        </div>
      {/if}
    {/each}
  {:else}
    <div class="empty"><Spinner size={22} /><p>Loading addons…</p></div>
  {/if}
{/if}

<style>
  .search {
    display: flex;
    gap: 8px;
    margin-bottom: 16px;
  }
  .search input {
    flex: 1;
  }
  h2 {
    font-size: 13px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
    margin: 20px 0 8px;
  }
  .grid {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  article {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    padding: 12px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  img,
  .ph {
    width: 56px;
    height: 56px;
    border-radius: 8px;
    object-fit: cover;
    flex-shrink: 0;
  }
  .ph {
    display: grid;
    place-items: center;
    background: var(--panel-2);
    color: var(--muted);
    font-size: 22px;
    font-weight: 700;
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-weight: 600;
    font-size: 15px;
    color: var(--text);
    text-align: left;
  }
  .title:hover {
    color: var(--gold);
  }
  .meta {
    font-size: 12px;
    margin-top: 2px;
  }
  p {
    margin: 6px 0 0;
    color: #c9c6c0;
    line-height: 1.4;
  }
  .action {
    align-self: center;
  }
  .more {
    text-align: center;
    margin: 16px 0;
  }
</style>
