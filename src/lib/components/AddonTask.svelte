<script lang="ts">
  import { store } from "$lib/state.svelte";
  import Spinner from "./Spinner.svelte";

  /** Progress bar and Cancel button shown in place of an addon's actions while it's busy. */
  let { modId }: { modId: number } = $props();

  let task = $derived(store.tasks[modId]);
  let p = $derived(store.progress[modId]);
  let phase = $derived(p?.phase ?? "queued");
  let percent = $derived(
    phase === "downloading" && p?.total ? Math.min(100, (p.received / p.total) * 100) : null,
  );
  let cancelling = $state(false);

  const mb = (n: number) => (n / 1048576).toFixed(n < 10485760 ? 1 : 0);

  let label = $derived.by(() => {
    if (task === "remove") return "Removing…";
    if (cancelling) return "Cancelling…";
    switch (phase) {
      case "queued":
        return "Queued";
      case "resolving":
        return "Preparing…";
      case "downloading":
        return p?.total ? `${mb(p.received)} / ${mb(p.total)} MB` : `${mb(p?.received ?? 0)} MB`;
      case "installing":
        return "Installing…";
    }
  });

  function cancel() {
    cancelling = true;
    store.cancel(modId);
  }
</script>

<div class="task">
  <div class="info">
    <div class="label">
      {#if phase !== "queued" || task === "remove"}<Spinner size={11} />{/if}
      <span>{label}</span>
      {#if percent != null}<span class="pct">{Math.floor(percent)}%</span>{/if}
    </div>
    <div
      class="bar"
      class:indeterminate={percent == null && phase !== "queued"}
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent ?? undefined}
    >
      <div class="fill" style:width={percent != null ? `${percent}%` : phase === "queued" ? "0%" : undefined}></div>
    </div>
  </div>
  {#if task === "install"}
    <button
      class="danger"
      onclick={cancel}
      disabled={cancelling || phase === "installing"}
      title={phase === "installing" ? "Almost done. Files are being replaced and this step can't be stopped." : "Cancel"}
    >
      Cancel
    </button>
  {/if}
</div>

<style>
  .task {
    display: flex;
    align-items: center;
    gap: 10px;
    justify-content: flex-end;
  }
  .info {
    width: 170px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  .pct {
    margin-left: auto;
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }
  .bar {
    position: relative;
    height: 6px;
    border-radius: 999px;
    background: var(--panel-2);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    border-radius: inherit;
    background: var(--gold);
    transition: width 0.15s linear;
  }
  .indeterminate .fill {
    position: absolute;
    width: 35%;
    animation: slide 1.1s ease-in-out infinite;
  }
  @keyframes slide {
    from {
      left: -35%;
    }
    to {
      left: 100%;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .indeterminate .fill {
      animation-duration: 3s;
    }
  }
</style>
