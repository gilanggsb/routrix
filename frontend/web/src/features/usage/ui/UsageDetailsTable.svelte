<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { RequestDetailItem } from '../../../lib/api-client';
  import { formatUserDateTime, formatUserTimeZoneLabel } from '../../../lib/datetime';
  import { toggleSelectedDetail } from '../logic/usage-pure';
  import { extractPrivacyBadgeInfo, inlineFindings, pickPrivacyChip } from '../../settings/logic/privacy-pure';

  interface Props {
    details: RequestDetailItem[];
    selectedDetail: RequestDetailItem | null;
  }

  let { details, selectedDetail = $bindable() }: Props = $props();

  const timeZoneLabel = formatUserTimeZoneLabel();
</script>

<div class="rx-table-wrap details-table-wrap">
  <table class="rx-table usage-details-table">
    <thead>
      <tr>
        <th>Detail ID</th>
        <th title={`Local time (${timeZoneLabel})`}>Time</th>
        <th>Provider</th>
        <th>Model</th>
        <th class="center">Status</th>
        <th class="right">Inspect</th>
      </tr>
    </thead>
    <tbody>
      {#each details as det}
        {@const reqMeta = det.data && typeof det.data === 'object' ? (det.data as Record<string, unknown>).request : null}
        {@const requestedModel = reqMeta && typeof reqMeta === 'object' && typeof (reqMeta as Record<string, unknown>).requestedModel === 'string' ? ((reqMeta as Record<string, unknown>).requestedModel as string) : null}
        {@const privacyInfo = extractPrivacyBadgeInfo(det.data)}
        {@const privacyChip = pickPrivacyChip(privacyInfo)}
        {@const found = privacyInfo ? inlineFindings(privacyInfo.findings) : null}
        <tr>
          <td class="rx-mono detail-id-cell" title={det.id}>{det.id}</td>
          <td class="rx-mono usage-time-cell" title={det.timestamp}>
            {formatUserDateTime(det.timestamp)}
          </td>
          <td class="rx-mono detail-provider-cell" title={det.provider ?? '-'}>
            {det.provider ?? '-'}
          </td>
          <td class="rx-mono">
            <div class="usage-model-inline">
              <span class="usage-model-text" title={det.model ?? '-'}>{det.model ?? '-'}</span>
              {#if requestedModel && requestedModel !== det.model}
                <span class="via-badge">via {requestedModel}</span>
              {/if}
            </div>
          </td>
          <td class="center">
            <div class="detail-status-badges">
              <span class="rx-badge">{det.status}</span>
              {#if privacyChip}
                <span
                  class="rx-badge privacy-badge"
                  class:privacy-badge-danger={privacyChip.tone === 'danger'}
                  class:privacy-badge-info={privacyChip.tone === 'info'}
                  role={privacyChip.isError ? 'status' : undefined}
                  title={privacyChip.title}
                >
                  {privacyChip.label}
                </span>
              {/if}
              {#if privacyInfo?.nerPartial}
                <span
                  class="rx-badge privacy-badge privacy-badge-info"
                  title="The NER model could not scan this request. Only the regex detectors ran."
                >
                  NER partial
                </span>
              {/if}
              {#if found && found.shown.length > 0}
                <div class="finding-labels" data-testid="privacy-finding-labels">
                  {#each found.shown as item (item.key)}
                    <span class="rx-badge finding-label finding-{item.source}" title={item.key}>{item.label}</span>
                  {/each}
                  {#if found.more > 0}<span class="rx-badge finding-label">+{found.more}</span>{/if}
                </div>
              {/if}
            </div>
          </td>
          <td class="right">
            <Button
              variant="secondary" size="sm" class="detail-inspect-btn"
              type="button"
              onclick={() => (selectedDetail = toggleSelectedDetail(selectedDetail, det))}
            >
              Inspect JSON
            </Button>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .detail-status-badges {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 0.35rem;
    max-width: 100%;
  }

  .privacy-badge {
    white-space: nowrap;
    max-width: 14rem;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .privacy-badge-info {
    background: rgba(120, 212, 255, 0.14);
    color: var(--rx-accent);
  }

  .finding-labels {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    justify-content: center;
    flex-basis: 100%;
    max-width: 14rem;
  }

  .finding-label {
    white-space: nowrap;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .finding-catalog {
    background: rgba(120, 212, 255, 0.14);
    color: var(--rx-accent);
  }

  .finding-heuristic {
    background: var(--rx-warning-bg);
    color: var(--rx-warning);
  }

  .finding-custom {
    background: color-mix(in srgb, var(--rx-purple) 14%, transparent);
    color: var(--rx-purple);
  }

  .finding-pii {
    background: color-mix(in srgb, var(--rx-teal) 14%, transparent);
    color: var(--rx-teal);
  }

  .privacy-badge-danger {
    background: var(--rx-danger-bg);
    color: var(--rx-danger);
  }
</style>
