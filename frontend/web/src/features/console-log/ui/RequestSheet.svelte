<script lang="ts">
  import { onMount } from 'svelte';
  import { Check, Copy, Filter, X } from '@lucide/svelte';
  import type { SheetModel } from '../logic/console-log-sheet';

  interface Props {
    sheet: SheetModel;
    onclose: () => void;
    onfilter: (apiKey: string) => void;
  }

  let { sheet, onclose, onfilter }: Props = $props();

  let view = $state<'timeline' | 'raw'>('timeline');
  let copied = $state(false);
  let closeButton: HTMLButtonElement | undefined = $state();
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    closeButton?.focus();
    return () => {
      if (copyTimer) clearTimeout(copyTimer);
    };
  });

  async function copyJson() {
    try {
      await navigator.clipboard?.writeText(sheet.rawJson);
    } catch {
      // Ignore clipboard failures in restricted contexts.
    }
    copied = true;
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copied = false;
    }, 1500);
  }
</script>

<aside class="cl-sheet" aria-label="Request detail">
  <div class="cl-sh-head">
    <div class="cl-sh-top">
      <span class={`cl-pill ${sheet.tone}`}><i aria-hidden="true"></i>{sheet.statusLabel}</span>
      <button
        type="button"
        class="rx-icon-btn"
        aria-label="Close detail"
        bind:this={closeButton}
        onclick={onclose}
      >
        <X size={16} aria-hidden="true" />
      </button>
    </div>
    <h2 class="cl-sh-title">{sheet.title}</h2>
    <p class="cl-sh-meta">{sheet.meta}</p>
  </div>

  <dl class="cl-stats">
    {#each sheet.stats as stat (stat.label)}
      <div>
        <dt>{stat.label}</dt>
        <dd>{stat.value}</dd>
      </div>
    {/each}
  </dl>

  <div class="cl-sh-tabs" role="tablist" aria-label="Detail view">
    <button
      type="button"
      class="cl-tab"
      role="tab"
      aria-selected={view === 'timeline'}
      onclick={() => (view = 'timeline')}
    >
      Timeline
    </button>
    <button
      type="button"
      class="cl-tab"
      role="tab"
      aria-selected={view === 'raw'}
      onclick={() => (view = 'raw')}
    >
      Raw JSON
    </button>
  </div>

  <div class="cl-sh-body" role="tabpanel" aria-label={view === 'timeline' ? 'Timeline' : 'Raw JSON'}>
    {#if view === 'timeline'}
      <ol class="cl-tl">
        {#each sheet.timeline as item (item.seq)}
          <li class={item.level} aria-current={item.selected ? 'true' : undefined}>
            <span class="cl-tl-offset">{item.offset}</span>
            <i aria-hidden="true"></i>
            <span class="cl-tl-msg">
              <span class="cl-sr-only">{item.level}: </span>{item.message}
            </span>
          </li>
        {/each}
      </ol>
      {#if sheet.details.length > 0}
        <dl class="cl-kv">
          {#each sheet.details as detail (detail.label)}
            <dt>{detail.label}</dt>
            <dd>{detail.value}</dd>
          {/each}
        </dl>
      {/if}
    {:else}
      <pre class="cl-raw">{sheet.rawJson}</pre>
    {/if}
  </div>

  <div class="cl-sh-foot">
    <button type="button" class="rx-btn secondary small" onclick={copyJson}>
      {#if copied}
        <Check size={15} aria-hidden="true" /><span>Copied</span>
      {:else}
        <Copy size={15} aria-hidden="true" /><span>Copy JSON</span>
      {/if}
    </button>
    {#if sheet.filterKey}
      {@const apiKey = sheet.filterKey}
      <button type="button" class="rx-btn small" onclick={() => onfilter(apiKey)}>
        <Filter size={15} aria-hidden="true" /><span>Filter this key</span>
      </button>
    {/if}
  </div>
</aside>
