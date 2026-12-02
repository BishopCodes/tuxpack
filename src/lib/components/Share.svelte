<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, type Mod, type SharedAddons, type VersionType } from "$lib/api";
  import { store } from "$lib/state.svelte";
  import AddonTask from "./AddonTask.svelte";
  import Spinner from "./Spinner.svelte";

  let { onSettings }: { onSettings: () => void } = $props();

  // --- Your code ---
  let shareable = $derived(store.installed.filter((a) => a.modId != null));
  let unshareable = $derived(store.installed.length - shareable.length);
  let myCode = $state("");
  let copied = $state(false);
  let codeBox = $state<HTMLTextAreaElement>();

  $effect(() => {
    const ids = shareable.map((a) => a.modId!);
    if (!ids.length) {
      myCode = "";
      return;
    }
    api.createShareCode(ids).then((c) => (myCode = c), (e) => store.error(e));
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(myCode);
      copied = true;
      setTimeout(() => (copied = false), 2000);
    } catch {
      // Some webviews block clipboard access; leave it selected for Ctrl+C.
      codeBox?.select();
      store.info("Press Ctrl+C to copy the selected code");
    }
  }

  // --- Friend's code ---
  let friendCode = $state("");
  let friend = $state<SharedAddons | null>(null);
  let loading = $state(false);
  let selected = $state<Set<number>>(new Set());
  let installing = $state(false);
  let flavors = $state<VersionType[]>([]);

  $effect(() => {
    if (store.config.apiKey) api.getFlavors().then((f) => (flavors = f), () => {});
  });

  const flavorName = (id: number | null) =>
    id == null ? "any game version" : (flavors.find((f) => f.id === id)?.name ?? `game version ${id}`);

  /** Whether CurseForge has a build of this addon for your game version. */
  const availableForMe = (m: Mod) =>
    store.config.gameVersionTypeId == null ||
    m.latestFilesIndexes.some((f) => f.gameVersionTypeId === store.config.gameVersionTypeId);

  const isNew = (m: Mod) => !store.byModId.has(m.id) && availableForMe(m);

  /** New addons, updates, and ones Tuxpack doesn't manage yet can be picked; up-to-date ones can't. */
  function canSelect(m: Mod) {
    const mine = store.byModId.get(m.id);
    return availableForMe(m) && !store.tasks[m.id] && (mine?.status !== "tracked" || mine.updateAvailable);
  }

  async function loadFriend() {
    loading = true;
    try {
      friend = await api.readShareCode(friendCode);
      selected = new Set(friend.mods.filter(isNew).map((m) => m.id));
    } catch (e) {
      friend = null;
      store.error(e);
    } finally {
      loading = false;
    }
  }

  function toggle(id: number) {
    const next = new Set(selected);
    if (!next.delete(id)) next.add(id);
    selected = next;
  }

  async function installSelected() {
    installing = true;
    const ids = [...selected].filter((id) => !store.tasks[id]);
    selected = new Set();
    await store.installMany(ids);
    installing = false;
  }

  let newCount = $derived(friend?.mods.filter(isNew).length ?? 0);
</script>

{#if !store.configured}
  <div class="empty">
    <p>Set your CurseForge API key and AddOns folder to share addons.</p>
    <button class="primary" onclick={onSettings}>Open Settings</button>
  </div>
{:else}
  <div class="cols">
    <section class="panel">
      <h2>Your share code</h2>
      <p class="muted">
        Send this to a friend. They paste it below in their Tuxpack to see your addons and pick which to install.
      </p>
      {#if store.scanning && !myCode}
        <div class="empty small"><Spinner /> Reading your addons…</div>
      {:else if myCode}
        <textarea bind:this={codeBox} readonly rows="4" value={myCode} onfocus={(e) => e.currentTarget.select()}></textarea>
        <div class="row">
          <button class="primary" onclick={copy}>{copied ? "Copied!" : "Copy code"}</button>
          <span class="muted small">
            {shareable.length} addon{shareable.length === 1 ? "" : "s"} · {flavorName(store.config.gameVersionTypeId)}
          </span>
        </div>
        {#if unshareable}
          <p class="muted small">
            {unshareable} addon{unshareable === 1 ? " isn't" : "s aren't"} on CurseForge and can't be included.
          </p>
        {/if}
      {:else}
        <p class="muted">You don't have any CurseForge addons to share yet.</p>
      {/if}
    </section>

    <section class="panel">
      <h2>A friend's addons</h2>
      <form
        onsubmit={(e) => {
          e.preventDefault();
          loadFriend();
        }}
      >
        <textarea rows="4" placeholder="Paste a TUX1.… share code" bind:value={friendCode}></textarea>
        <div class="row">
          <button class="primary" type="submit" disabled={loading || !friendCode.trim()}>
            {#if loading}<Spinner /> Loading…{:else}Show addons{/if}
          </button>
        </div>
      </form>
    </section>
  </div>

  {#if friend}
    <div class="friend-head">
      <div>
        <strong>{friend.mods.length} addon{friend.mods.length === 1 ? "" : "s"}</strong>
        <span class="muted">· {newCount} you don't have</span>
        {#if friend.missing}<span class="muted">· {friend.missing} no longer on CurseForge</span>{/if}
      </div>
      <span class="spacer"></span>
      <button onclick={() => (selected = new Set(friend!.mods.filter(isNew).map((m) => m.id)))}>Select new</button>
      <button onclick={() => (selected = new Set())} disabled={!selected.size}>Clear</button>
      <button class="primary" onclick={installSelected} disabled={!selected.size || installing}>
        Install selected ({selected.size})
      </button>
    </div>
    {#if friend.gameVersionTypeId != null && store.config.gameVersionTypeId != null && friend.gameVersionTypeId !== store.config.gameVersionTypeId}
      <p class="warn">
        Your friend plays {flavorName(friend.gameVersionTypeId)} and you're set to {flavorName(store.config.gameVersionTypeId)}.
        Addons without a build for your version are marked and can't be selected.
      </p>
    {/if}

    <div class="list">
      {#each friend.mods as mod (mod.id)}
        {@const mine = store.byModId.get(mod.id)}
        {@const available = availableForMe(mod)}
        <label class="item" class:disabled={!canSelect(mod)}>
          <input type="checkbox" checked={selected.has(mod.id)} disabled={!canSelect(mod)} onchange={() => toggle(mod.id)} />
          {#if mod.logo?.thumbnailUrl}
            <img src={mod.logo.thumbnailUrl} alt="" />
          {:else}
            <div class="ph">{mod.name.charAt(0)}</div>
          {/if}
          <div class="body">
            <button type="button" class="link title" onclick={() => mod.links.websiteUrl && openUrl(mod.links.websiteUrl)}>
              {mod.name}
            </button>
            <div class="muted summary">{mod.summary}</div>
          </div>
          <div class="state">
            {#if store.tasks[mod.id]}
              <AddonTask modId={mod.id} />
            {:else if mine?.updateAvailable}
              <span class="badge gold">Update available</span>
            {:else if mine}
              <span class="badge green">Installed</span>
            {:else if !available}
              <span class="badge">Not for your version</span>
            {:else}
              <span class="badge blue">New</span>
            {/if}
          </div>
        </label>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
  }
  @media (max-width: 820px) {
    .cols {
      grid-template-columns: 1fr;
    }
  }
  .panel {
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 16px;
  }
  h2 {
    margin: 0 0 6px;
    font-size: 15px;
  }
  .panel p {
    margin: 0 0 10px;
    line-height: 1.5;
  }
  textarea {
    width: 100%;
    font: 12px/1.5 ui-monospace, "JetBrains Mono", monospace;
    color: var(--text);
    background: var(--panel-2);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 10px;
    resize: vertical;
    word-break: break-all;
  }
  textarea:focus {
    outline: none;
    border-color: var(--gold-dim);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 10px 0 0;
  }
  .small {
    font-size: 12px;
  }
  .empty.small {
    padding: 16px;
  }
  .friend-head {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 24px 0 10px;
  }
  .spacer {
    flex: 1;
  }
  .warn {
    color: var(--gold);
    font-size: 12px;
    margin: 0 0 10px;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    cursor: pointer;
  }
  .item.disabled {
    opacity: 0.6;
    cursor: default;
  }
  .item input {
    width: 16px;
    height: 16px;
    accent-color: var(--gold);
  }
  img,
  .ph {
    width: 40px;
    height: 40px;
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
  .body {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-weight: 600;
    color: var(--text);
    text-align: left;
  }
  .title:hover {
    color: var(--gold);
  }
  .summary {
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
