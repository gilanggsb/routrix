<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { ArrowDown, Check, Copy, Info, Pause, Play, Trash2, X } from '@lucide/svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    entryMetaChips,
    formatEntriesText,
    formatLogTime,
    isScrolledToBottom,
    pickFocusTarget
  } from '../logic/console-log-view';
  import { ConsoleLogState, LEVEL_FILTER_OPTIONS } from '../state/console-log-state.svelte';
  import LogDetailModal from './LogDetailModal.svelte';
  import {
    API_KEY_FILTER_ALL,
    API_KEY_FILTER_NONE,
    type LogEntry
  } from '../logic/console-log.ts';
  import './ConsoleLogPage.css';

  const log = new ConsoleLogState();

  let listEl: HTMLDivElement | undefined = $state();
  let atBottom = $state(true);
  let unseen = $state(0);
  let lastSeq = -1;
  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  let connectionLabel = $derived(
    log.connection === 'connected'
      ? 'Connected'
      : log.connection === 'reconnecting'
        ? 'Reconnecting…'
        : 'Connecting…'
  );
  let statusAnnouncement = $derived(
    `${connectionLabel}${log.paused ? ', paused' : ''}`
  );

  onMount(() => {
    const unsubscribe = log.mount();
    return () => {
      unsubscribe();
      if (copyTimer) clearTimeout(copyTimer);
    };
  });

  function onScroll() {
    if (!listEl) return;
    atBottom = isScrolledToBottom(listEl);
    if (atBottom) unseen = 0;
  }

  async function scrollToBottom() {
    await tick();
    if (!listEl) return;
    listEl.scrollTop = listEl.scrollHeight;
    atBottom = true;
    unseen = 0;
  }

  // Follow new lines only when the user is already at the bottom.
  $effect(() => {
    const rows = log.visibleEntries;
    const newest = rows.length > 0 ? rows[rows.length - 1].seq : -1;
    // Count by seq, not length: the buffer is capped, so length stays constant when full.
    const added =
      newest < lastSeq
        ? rows.length
        : rows.reduce((n, row) => (row.seq > lastSeq ? n + 1 : n), 0);
    // Empty list (clear) or a restarted seq counter resets the baseline.
    lastSeq = newest;
    if (added <= 0) return;
    if (atBottom) void scrollToBottom();
    else unseen += added;
  });

  async function copyVisible() {
    const text = formatEntriesText(log.visibleEntries);
    if (!text) return;
    try {
      await navigator.clipboard?.writeText(text);
    } catch {
      // Ignore clipboard failures in restricted contexts.
    }
    copied = true;
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copied = false;
    }, 1500);
  }

  let detailEntry: LogEntry | null = $state(null);
  let detailSeq: number | null = null;
  let chipEl: HTMLButtonElement | undefined = $state();
  let apiKeyChipEl: HTMLButtonElement | undefined = $state();
  let toolbarEl: HTMLDivElement | undefined = $state();

  function openDetail(entry: LogEntry) {
    detailSeq = entry.seq;
    detailEntry = entry;
  }

  /** Close the modal and return focus to the trigger, the filter chip, or the toolbar. */
  async function closeDetail() {
    const seq = detailSeq;
    detailEntry = null;
    detailSeq = null;
    await tick();
    const target = pickFocusTarget(
      seq,
      log.visibleEntries.map((e) => e.seq),
      log.requestId !== '' || log.apiKey !== API_KEY_FILTER_ALL
    );
    if (target === 'trigger') {
      listEl?.querySelector<HTMLElement>(`[data-info-seq="${seq}"]`)?.focus();
    } else if (target === 'chip') {
      (chipEl ?? apiKeyChipEl)?.focus();
    } else {
      toolbarEl?.focus();
    }
  }

  async function filterFromDetail(id: string) {
    log.requestId = id;
    await closeDetail();
  }

  function filterByRequest(id: string) {
    log.requestId = log.requestId === id ? '' : id;
  }
</script>

<section class="cl-page" aria-label="Console log">
  <StatusBanner notice={log.ui.notice} />
  <ErrorToast
    message={log.activeError?.message ?? ''}
    ondismiss={() => log.dismissError(log.activeError)}
  />

  <div class="cl-toolbar" bind:this={toolbarEl} tabindex="-1">
    <div class="cl-levels" role="group" aria-label="Filter by level">
      {#each LEVEL_FILTER_OPTIONS as option (option.value)}
        <button
          type="button"
          class="cl-level-btn"
          class:active={log.level === option.value}
          aria-pressed={log.level === option.value}
          onclick={() => (log.level = option.value)}
        >
          {option.label}
        </button>
      {/each}
    </div>

    <select
      class="cl-key-filter"
      aria-label="Filter by API key"
      bind:value={log.apiKey}
    >
      <option value={API_KEY_FILTER_ALL}>All</option>
      <option value={API_KEY_FILTER_NONE}>No key</option>
      {#if log.isMissingApiKeyFilter}
        <option value={log.apiKey}>{log.apiKey}</option>
      {/if}
      {#each log.apiKeyNames as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>

    <SearchInput
      bind:value={log.search}
      placeholder="Search logs..."
      ariaLabel="Search console log"
      className="cl-search"
    />

    <div class="cl-actions">
      <button
        type="button"
        class="rx-btn secondary small"
        aria-label={log.paused ? 'Resume stream' : 'Pause stream'}
        onclick={log.togglePause}
      >
        {#if log.paused}
          <Play size={15} aria-hidden="true" />
          <span>Resume{log.pendingCount > 0 ? ` (${log.pendingCount})` : ''}</span>
        {:else}
          <Pause size={15} aria-hidden="true" />
          <span>Pause</span>
        {/if}
      </button>
      <button
        type="button"
        class="rx-btn secondary small"
        aria-label="Copy visible lines"
        disabled={log.visibleEntries.length === 0}
        onclick={copyVisible}
      >
        {#if copied}
          <Check size={15} aria-hidden="true" />
          <span>Copied</span>
        {:else}
          <Copy size={15} aria-hidden="true" />
          <span>Copy</span>
        {/if}
      </button>
      <button
        type="button"
        class="rx-btn danger small"
        aria-label="Clear console log"
        disabled={log.ui.busy}
        onclick={log.clear}
      >
        <Trash2 size={15} aria-hidden="true" />
        <span>{log.ui.busy ? 'Clearing…' : 'Clear'}</span>
      </button>
      <span
        class="cl-conn"
        class:ok={log.connection === 'connected'}
        class:warn={log.connection !== 'connected'}
      >
        <span class="cl-dot" aria-hidden="true"></span>
        {connectionLabel}
      </span>
    </div>
  </div>

  <p class="cl-sr-only" aria-live="polite" aria-atomic="true">{statusAnnouncement}</p>

  {#if log.requestId || log.apiKey !== API_KEY_FILTER_ALL}
    <div class="cl-chips">
      {#if log.requestId}
        <button
          type="button"
          class="cl-chip"
          bind:this={chipEl}
          aria-label={`Clear request filter ${log.requestId}`}
          onclick={() => (log.requestId = '')}
        >
          <span>filter: {log.requestId}</span>
          <X size={13} aria-hidden="true" />
        </button>
      {/if}
      {#if log.apiKey !== API_KEY_FILTER_ALL}
        {@const keyLabel = log.apiKey === API_KEY_FILTER_NONE ? 'No key' : log.apiKey}
        <button
          type="button"
          class="cl-chip"
          bind:this={apiKeyChipEl}
          aria-label={`Clear API key filter ${keyLabel}`}
          onclick={() => (log.apiKey = API_KEY_FILTER_ALL)}
        >
          <span>key: {keyLabel}</span>
          <X size={13} aria-hidden="true" />
        </button>
      {/if}
    </div>
  {/if}

  {#if log.dropped > 0}
    <div class="cl-dropped">
      <span>{log.dropped} baris terlewat (stream terlalu lambat).</span>
      <button type="button" class="cl-link" onclick={log.dismissDropped}>Tutup</button>
    </div>
  {/if}

  <div class="cl-list-wrap">
    <!-- Scrollable region must be keyboard focusable. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="cl-list"
      bind:this={listEl}
      onscroll={onScroll}
      role="list"
      aria-label="Console log lines"
      tabindex="0"
    >
      {#if log.visibleEntries.length === 0}
        <div class="cl-empty">
          {#if log.entries.length === 0 && log.apiKey === API_KEY_FILTER_ALL && !log.requestId && !log.search && log.level === 'all'}
            <p class="cl-empty-title">No log lines yet</p>
            <p>Lines appear here live when Routrix starts or handles a request.</p>
          {:else}
            <p class="cl-empty-title">No lines match the filters</p>
            <p>Change the level, API key, search text, or request filter.</p>
          {/if}
        </div>
      {:else}
        {#each log.visibleEntries as entry (entry.seq)}
          {@const meta = entryMetaChips(entry)}
          <div class="cl-row" role="listitem">
            <time class="cl-time" datetime={entry.ts}>{formatLogTime(entry.ts)}</time>
            <span class={`cl-level ${entry.level}`}>{entry.level}</span>
            <span class="cl-source">{entry.source}</span>
            <span class="cl-msg">{entry.message}</span>
            {#if entry.api_key_name || meta.length > 0}
              <span class="cl-meta">
                {#if entry.api_key_name}
                  <span class="cl-mchip key" title={`API key: ${entry.api_key_name}`}>
                    {entry.api_key_name}
                  </span>
                {/if}
                {#each meta as chip (chip.kind)}
                  <span
                    class={`cl-mchip ${chip.kind}${chip.tone ? ` ${chip.tone}` : ''}`}
                    title={chip.title}>{chip.text}</span
                  >
                {/each}
              </span>
            {/if}
            <button
              type="button"
              class="cl-info"
              data-info-seq={entry.seq}
              title="Detail"
              aria-label="Detail"
              onclick={() => openDetail(entry)}
            >
              <Info size={14} aria-hidden="true" />
            </button>
            {#if entry.request_id}
              {@const rid = entry.request_id}
              <button
                type="button"
                class="cl-rid"
                class:active={log.requestId === rid}
                title={`Filter by request ${rid}`}
                aria-label={`Filter by request ${rid}`}
                aria-pressed={log.requestId === rid}
                onclick={() => filterByRequest(rid)}
              >
                {rid}
              </button>
            {/if}
          </div>
        {/each}
      {/if}
    </div>

    {#if !atBottom}
      <button
        type="button"
        class="rx-btn small cl-jump"
        aria-label="Scroll to newest lines"
        onclick={scrollToBottom}
      >
        <ArrowDown size={15} aria-hidden="true" />
        <span>{unseen > 0 ? `${unseen} baris baru` : 'ke bawah'}</span>
      </button>
    {/if}
  </div>
</section>

<LogDetailModal
  entry={detailEntry}
  entries={log.entries}
  onclose={closeDetail}
  onfilter={filterFromDetail}
/>

<style>
  .cl-key-filter {
    min-height: 2rem;
    max-width: 14rem;
    padding: 0 0.6rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.5rem;
    color: var(--rx-text);
    background: var(--rx-input-bg);
    font: inherit;
    font-size: 0.82rem;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cl-key-filter:focus-visible {
    outline: 2px solid var(--rx-accent);
    outline-offset: 2px;
  }

  .cl-mchip.key {
    color: var(--rx-accent);
    border-color: rgba(120, 212, 255, 0.35);
  }

  @media (max-width: 640px) {
    .cl-key-filter {
      min-height: 2.5rem;
      max-width: none;
      width: 100%;
    }
  }
</style>
