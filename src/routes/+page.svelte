<script lang="ts">
  import { onMount } from "svelte";
  import { store } from "$lib/state.svelte";
  import Installed from "$lib/components/Installed.svelte";
  import Browse from "$lib/components/Browse.svelte";
  import Settings from "$lib/components/Settings.svelte";
  import Share from "$lib/components/Share.svelte";

  type Tab = "installed" | "browse" | "share" | "settings";
  let tab = $state<Tab>("installed");
  /** Search to run when Browse opens, e.g. from an unknown addon's Find button. */
  let browseQuery = $state("");

  function openBrowse(query = "") {
    browseQuery = query;
    tab = "browse";
  }

  onMount(async () => {
    await store.listenProgress();
    await store.loadConfig();
    if (!store.configured) tab = "settings";
    else await store.scan();
  });

  // Info messages fade on their own; errors stay until dismissed.
  $effect(() => {
    if (store.message?.kind !== "info") return;
    const t = setTimeout(() => (store.message = null), 4000);
    return () => clearTimeout(t);
  });
</script>

<div class="app">
  <header>
    <div class="brand">Tuxpack <span class="muted">WoW Addon Manager</span></div>
    <nav>
      <button class:active={tab === "installed"} onclick={() => (tab = "installed")}>
        Installed
        {#if store.updates.length}<span class="count">{store.updates.length}</span>{/if}
      </button>
      <button class:active={tab === "browse"} onclick={() => openBrowse()}>Browse</button>
      <button class:active={tab === "share"} onclick={() => (tab = "share")}>Share</button>
      <button class:active={tab === "settings"} onclick={() => (tab = "settings")}>Settings</button>
    </nav>
  </header>

  {#if store.message}
    <div class="message {store.message.kind}">
      <span>{store.message.text}</span>
      <button class="link" onclick={() => (store.message = null)}>Dismiss</button>
    </div>
  {/if}

  <main>
    {#if tab === "installed"}
      <Installed onBrowse={openBrowse} onSettings={() => (tab = "settings")} />
    {:else if tab === "browse"}
      <Browse initialQuery={browseQuery} onSettings={() => (tab = "settings")} />
    {:else if tab === "share"}
      <Share onSettings={() => (tab = "settings")} />
    {:else}
      <Settings onSaved={() => (tab = "installed")} />
    {/if}
  </main>
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 12px 20px;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
  }
  .brand {
    font-weight: 700;
    font-size: 18px;
    color: var(--gold);
  }
  .brand .muted {
    font-weight: 400;
    font-size: 14px;
    margin-left: 6px;
  }
  nav {
    display: flex;
    gap: 6px;
  }
  nav button {
    background: none;
    border-color: transparent;
  }
  nav button.active {
    background: var(--panel-2);
    border-color: var(--border);
    color: var(--gold);
  }
  .count {
    margin-left: 6px;
    background: var(--gold);
    color: #1a1306;
    border-radius: 999px;
    padding: 0 6px;
    font-size: 11px;
    font-weight: 700;
  }
  .message {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 20px;
    border-bottom: 1px solid var(--border);
  }
  .message.error {
    background: color-mix(in srgb, var(--red) 15%, var(--bg));
    color: #ffb4ae;
  }
  .message.info {
    background: color-mix(in srgb, var(--green) 12%, var(--bg));
    color: #b6f0c4;
  }
  main {
    flex: 1;
    overflow: auto;
    padding: 20px;
  }
</style>
