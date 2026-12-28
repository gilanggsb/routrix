<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { Check, ChevronDown, ChevronRight, Copy } from '@lucide/svelte';
  import type { RequestDetailItem } from '../../../lib/api-client';
  import { formatUserDateTime } from '../../../lib/datetime';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import { extractRequestDetailBlocks } from '../logic/detail-blocks';
  import { formatDetailJson } from '../logic/usage-pure';

  interface Props {
    detail: RequestDetailItem | null;
    onclose: () => void;
  }

  let { detail, onclose }: Props = $props();
  let copiedJson = $state(false);
  let openBlocks = $state<{
    provider: boolean;
    request: boolean;
    response: boolean;
    raw: boolean;
  }>({
    provider: false,
    request: false,
    response: false,
    raw: false
  });

  $effect(() => {
    detail;
    copiedJson = false;
    openBlocks = {
      provider: false,
      request: false,
      response: false,
      raw: false
    };
  });

  let blocks = $derived(detail ? extractRequestDetailBlocks(detail) : null);

  function toggleBlock(key: keyof typeof openBlocks) {
    openBlocks = {
      ...openBlocks,
      [key]: !openBlocks[key]
    };
  }

  async function copyDetailJson() {
    if (!detail || typeof navigator === 'undefined' || !navigator.clipboard) return;
    try {
      await navigator.clipboard.writeText(formatDetailJson(detail));
      copiedJson = true;
      setTimeout(() => {
        copiedJson = false;
      }, 1500);
    } catch {
      copiedJson = false;
    }
  }
</script>

<ModalDialog
  open={detail !== null}
  title={detail ? `Request Detail · ${detail.id}` : 'Request Detail'}
  size="lg"
  {onclose}
>
  {#if detail && blocks}
    <div class="detail-modal-topbar">
      <div class="detail-modal-status-row">
        <span class="rx-badge" class:ok={detail.status < 400} class:off={detail.status >= 400}>
          HTTP {detail.status}
        </span>
        {#if blocks.requestedModel}
          <span class="via-badge">via {blocks.requestedModel}</span>
        {/if}
      </div>
      <Button variant="secondary" size="sm" type="button" onclick={() => void copyDetailJson()}>
        {#if copiedJson}
          <Check size={14} />
          <span>Copied</span>
        {:else}
          <Copy size={14} />
          <span>Copy JSON</span>
        {/if}
      </Button>
    </div>

    <div class="detail-modal-summary-grid">
      <div class="detail-summary-item">
        <span class="detail-summary-label">Provider</span>
        <span class="rx-mono detail-summary-value" title={detail.provider ?? '-'}>
          {detail.provider ?? '—'}
        </span>
      </div>
      <div class="detail-summary-item">
        <span class="detail-summary-label">Model</span>
        <span class="rx-mono detail-summary-value" title={blocks.resolvedModel ?? '-'}>
          {blocks.resolvedModel ?? '—'}
        </span>
      </div>
      <div class="detail-summary-item span-all">
        <span class="detail-summary-label">Time</span>
        <span class="detail-summary-value" title={detail.timestamp}>
          {formatUserDateTime(detail.timestamp)}
        </span>
      </div>
    </div>

    {#if blocks.responseRows}
      <div class="detail-response-block">
        <span class="detail-summary-label">Response summary</span>
        <div class="detail-kv-list">
          {#each blocks.responseRows as row}
            <div class="detail-kv-row">
              <span>{row.label}</span>
              <span class="rx-mono">{row.value}</span>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    {#if blocks.errorBodyText}
      <div class="detail-error-callout">
        <span class="detail-summary-label">Upstream Error Body (Sanitized)</span>
        <pre class="detail-json modal-detail-json compact">{blocks.errorBodyText}</pre>
      </div>
    {/if}

    <div class="detail-accordions">
      <div class="detail-accordion">
        <Button
          unstyled
          type="button"
          class="detail-accordion-trigger"
          aria-expanded={openBlocks.provider}
          onclick={() => toggleBlock('provider')}
        >
          <span class="detail-accordion-title">
            {#if openBlocks.provider}<ChevronDown size={15} />{:else}<ChevronRight size={15} />{/if}
            <span>Provider</span>
          </span>
          <span class="detail-accordion-summary">{blocks.providerSummary}</span>
        </Button>
        {#if openBlocks.provider}
          <div class="detail-accordion-body">
            <div class="detail-kv-list">
              <div class="detail-kv-row">
                <span>Provider ID</span>
                <span class="rx-mono">{detail.provider ?? '—'}</span>
              </div>
              <div class="detail-kv-row">
                <span>Connection</span>
                <span>{blocks.providerDisconnected === true ? 'Disconnected' : blocks.providerDisconnected === false ? 'Connected' : '—'}</span>
              </div>
              <div class="detail-kv-row">
                <span>Response Status</span>
                <span class="rx-mono">HTTP {blocks.responseStatus}</span>
              </div>
            </div>
          </div>
        {/if}
      </div>

      <div class="detail-accordion">
        <Button
          unstyled
          type="button"
          class="detail-accordion-trigger"
          aria-expanded={openBlocks.request}
          onclick={() => toggleBlock('request')}
        >
          <span class="detail-accordion-title">
            {#if openBlocks.request}<ChevronDown size={15} />{:else}<ChevronRight size={15} />{/if}
            <span>Request</span>
          </span>
          <span class="detail-accordion-summary">{blocks.requestSummary}</span>
        </Button>
        {#if openBlocks.request}
          <div class="detail-accordion-body">
            <div class="detail-kv-list">
              <div class="detail-kv-row">
                <span>Requested Model</span>
                <span class="rx-mono">{blocks.requestedModel ?? blocks.resolvedModel ?? '—'}</span>
              </div>
              <div class="detail-kv-row">
                <span>Resolved Model</span>
                <span class="rx-mono">{blocks.resolvedModel ?? '—'}</span>
              </div>
            </div>
            {#if blocks.requestHeaders.length > 0}
              <p class="detail-subhead">Request Headers</p>
              <div class="detail-headers-list">
                {#each blocks.requestHeaders as [key, val]}
                  <div class="detail-header-row">
                    <span class="rx-mono detail-header-key">{key}</span>
                    <span class="rx-mono detail-header-val">{val}</span>
                  </div>
                {/each}
              </div>
            {:else if !blocks.requestData}
              <p class="rx-muted detail-empty-note">No request metadata captured for this entry.</p>
            {/if}
          </div>
        {/if}
      </div>

      <div class="detail-accordion">
        <Button
          unstyled
          type="button"
          class="detail-accordion-trigger"
          aria-expanded={openBlocks.response}
          onclick={() => toggleBlock('response')}
        >
          <span class="detail-accordion-title">
            {#if openBlocks.response}<ChevronDown size={15} />{:else}<ChevronRight size={15} />{/if}
            <span>Response</span>
          </span>
          <span class="detail-accordion-summary">{blocks.responseSummary}</span>
        </Button>
        {#if openBlocks.response}
          <div class="detail-accordion-body">
            {#if blocks.errorBodyText}
              <p class="detail-subhead">Sanitized Body</p>
              <pre class="detail-json modal-detail-json compact">{blocks.errorBodyText}</pre>
            {:else}
              <p class="rx-muted detail-empty-note">
                Response body is not stored for HTTP {blocks.responseStatus} to keep conversation payloads private.
              </p>
            {/if}
            {#if blocks.responseHeaders.length > 0}
              <p class="detail-subhead">Response Headers</p>
              <div class="detail-headers-list">
                {#each blocks.responseHeaders as [key, val]}
                  <div class="detail-header-row">
                    <span class="rx-mono detail-header-key">{key}</span>
                    <span class="rx-mono detail-header-val">{val}</span>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <div class="detail-accordion">
        <Button
          unstyled
          type="button"
          class="detail-accordion-trigger"
          aria-expanded={openBlocks.raw}
          onclick={() => toggleBlock('raw')}
        >
          <span class="detail-accordion-title">
            {#if openBlocks.raw}<ChevronDown size={15} />{:else}<ChevronRight size={15} />{/if}
            <span>Raw JSON</span>
          </span>
          <span class="detail-accordion-summary">Full sanitized payload</span>
        </Button>
        {#if openBlocks.raw}
          <div class="detail-accordion-body">
            <pre class="detail-json modal-detail-json">{formatDetailJson(detail)}</pre>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</ModalDialog>
