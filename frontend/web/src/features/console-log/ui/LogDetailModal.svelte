<script lang="ts">
  import { Check, Copy, Filter } from '@lucide/svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import { extractEntryContext, type LogEntry } from '../logic/console-log.ts';
  import {
    buildTimeline,
    formatDetailText,
    formatDuration,
    displayRequestedModel,
    formatFullTime,
    nodeLabel
  } from '../logic/console-log-view';

  interface Props {
    entry: LogEntry | null;
    entries: ReadonlyArray<LogEntry>;
    onclose: () => void;
    onfilter: (requestId: string) => void;
  }

  let { entry, entries, onclose, onfilter }: Props = $props();

  let copiedKey = $state('');
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  let timeline = $derived(entry ? buildTimeline(entries, entry) : []);
  let node = $derived(entry ? nodeLabel(entry) : '');
  let requestedModel = $derived(entry ? displayRequestedModel(entry) : null);
  let context = $derived(entry ? extractEntryContext(entry) : { operation: null, category: null });

  async function copy(key: string, text: string) {
    try {
      await navigator.clipboard?.writeText(text);
    } catch {
      // Ignore clipboard failures in restricted contexts.
    }
    copiedKey = key;
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copiedKey = '';
    }, 1500);
  }
</script>

<ModalDialog open={entry !== null} title="Log detail" size="lg" {onclose}>
  {#if entry}
    <div class="cl-dm">
      <div class="cl-dm-scroll">
        <div class="cl-dm-head">
          <span class={`cl-level ${entry.level}`}>{entry.level}</span>
          <time datetime={entry.ts}>{formatFullTime(entry.ts)}</time>
          <span class="cl-source">{entry.source}</span>
        </div>

        <dl class="cl-dm-summary">
          {#if entry.api_key_name}
            <dt>API key</dt>
            <dd>{entry.api_key_name}</dd>
          {/if}
          {#if context.operation}
            <dt>Operation</dt>
            <dd><code>{context.operation}</code></dd>
          {/if}
          {#if context.category}
            <dt>Category</dt>
            <dd><code>{context.category}</code></dd>
          {/if}
          {#if node}
            <dt>Node</dt>
            <dd>{node}</dd>
          {/if}
          {#if entry.provider}
            <dt>Node id</dt>
            <dd class="cl-dm-id">
              <code>{entry.provider}</code>
              <button
                type="button"
                class="rx-icon-btn"
                aria-label="Copy node id"
                onclick={() => copy('id', entry.provider ?? '')}
              >
                {#if copiedKey === 'id'}
                  <Check size={14} aria-hidden="true" />
                {:else}
                  <Copy size={14} aria-hidden="true" />
                {/if}
              </button>
            </dd>
          {/if}
          {#if requestedModel}
            <dt>Requested model</dt>
            <dd>{requestedModel}</dd>
          {/if}
          {#if entry.model}
            <dt>Model</dt>
            <dd>{entry.model}</dd>
          {/if}
          {#if typeof entry.status === 'number'}
            <dt>Status</dt>
            <dd>{entry.status}</dd>
          {/if}
          {#if typeof entry.duration_ms === 'number'}
            <dt>Duration</dt>
            <dd>{formatDuration(entry.duration_ms)}</dd>
          {/if}
          {#if entry.request_id}
            <dt>Request</dt>
            <dd class="cl-dm-id">
              <code>{entry.request_id}</code>
              <button
                type="button"
                class="rx-icon-btn"
                aria-label="Copy request id"
                onclick={() => copy('request_id', entry.request_id ?? '')}
              >
                {#if copiedKey === 'request_id'}
                  <Check size={14} aria-hidden="true" />
                {:else}
                  <Copy size={14} aria-hidden="true" />
                {/if}
              </button>
            </dd>
          {/if}
        </dl>

        <h3 class="cl-dm-title">Message</h3>
        <pre class="cl-dm-pre">{entry.message}</pre>

        {#if entry.detail}
          <h3 class="cl-dm-title">Detail</h3>
          <pre class="cl-dm-pre cl-dm-detail">{entry.detail}</pre>
        {/if}

        <h3 class="cl-dm-title">Timeline</h3>
        <ol class="cl-dm-timeline">
          {#each timeline as item (item.seq)}
            <li class:selected={item.selected} aria-current={item.selected ? 'true' : undefined}>
              <span class="cl-dm-offset">{item.offset}</span>
              <span class={`cl-level ${item.level}`}>{item.level}</span>
              <span class="cl-dm-tmsg">{item.message}</span>
            </li>
          {/each}
        </ol>
      </div>

      <div class="cl-dm-actions">
        <button
          type="button"
          class="rx-btn secondary small"
          onclick={() => copy('detail', formatDetailText(entry))}
        >
          {#if copiedKey === 'detail'}
            <Check size={15} aria-hidden="true" /><span>Copied</span>
          {:else}
            <Copy size={15} aria-hidden="true" /><span>Copy detail</span>
          {/if}
        </button>
        {#if entry.request_id}
          {@const rid = entry.request_id}
          <button type="button" class="rx-btn small" onclick={() => onfilter(rid)}>
            <Filter size={15} aria-hidden="true" /><span>Filter this request</span>
          </button>
        {/if}
      </div>
    </div>
  {/if}
</ModalDialog>
