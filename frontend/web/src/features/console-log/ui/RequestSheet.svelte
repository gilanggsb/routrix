<script lang="ts">
  import { onMount } from 'svelte';
  import { Check, Copy, Filter, X } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import type { SheetModel } from '../logic/console-log-sheet';

  interface Props {
    sheet: SheetModel;
    onclose: () => void;
    onfilter: (apiKey: string) => void;
  }

  let { sheet, onclose, onfilter }: Props = $props();

  let view = $state<'timeline' | 'raw'>('timeline');
  let copied = $state(false);
  let sheetEl: HTMLElement | undefined = $state();
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    sheetEl?.querySelector<HTMLElement>('.rx-icon-btn')?.focus();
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

<aside class="cl-sheet" aria-label="Request detail" bind:this={sheetEl}>
  <div class="cl-sh-head">
    <div class="cl-sh-top">
      <span class={`cl-pill ${sheet.tone}`}><i aria-hidden="true"></i>{sheet.statusLabel}</span>
      <Button iconOnly icon={X} label="Close detail" onclick={onclose} />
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
    <Button class="cl-tab" role="tab" aria-selected={view === 'timeline'} onclick={() => (view = 'timeline')}>
      Timeline
    </Button>
    <Button class="cl-tab" role="tab" aria-selected={view === 'raw'} onclick={() => (view = 'raw')}>
      Raw JSON
    </Button>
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
    <Button variant="secondary" size="sm" onclick={copyJson}>
      {#if copied}
        <Check size={15} aria-hidden="true" /><span>Copied</span>
      {:else}
        <Copy size={15} aria-hidden="true" /><span>Copy JSON</span>
      {/if}
    </Button>
    {#if sheet.filterKey}
      {@const apiKey = sheet.filterKey}
      <Button size="sm" onclick={() => onfilter(apiKey)}>
        <Filter size={15} aria-hidden="true" /><span>Filter this key</span>
      </Button>
    {/if}
  </div>
</aside>
