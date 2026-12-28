<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { Calendar } from '@lucide/svelte';
  import type { UsageDetailsFilters } from '../services/usage-api';

  interface Props {
    filters: UsageDetailsFilters;
    providerOptions: string[];
    modelOptions: string[];
    optionsLoading: boolean;
    optionsError: string;
    statusError: string;
    onupdate: (name: keyof UsageDetailsFilters, value: string) => void;
    onstatus: (value: string) => void;
    onopencalendar: (target: 'start' | 'end') => void;
  }

  let {
    filters,
    providerOptions,
    modelOptions,
    optionsLoading,
    optionsError,
    statusError,
    onupdate,
    onstatus,
    onopencalendar
  }: Props = $props();
</script>

<div class="usage-detail-filters" aria-label="Request detail filters">
  <label>
    Provider
    <select value={filters.provider ?? ''} disabled={optionsLoading || !!optionsError} onchange={(event) => onupdate('provider', (event.currentTarget as HTMLSelectElement).value)}>
      <option value="">All providers</option>
      {#each providerOptions as provider}
        <option value={provider}>{provider}</option>
      {/each}
    </select>
  </label>
  <label>
    Model
    <select value={filters.model ?? ''} disabled={optionsLoading || !!optionsError} onchange={(event) => onupdate('model', (event.currentTarget as HTMLSelectElement).value)}>
      <option value="">All models</option>
      {#each modelOptions as model}
        <option value={model}>{model}</option>
      {/each}
    </select>
  </label>
  <label>
    <span>Status (100–599)</span>
    <input
      id="request-detail-status"
      type="number"
      min="100"
      max="599"
      step="1"
      inputmode="numeric"
      placeholder="100–599"
      value={filters.status?.toString() ?? ''}
      aria-describedby={statusError ? 'request-detail-status-error' : undefined}
      onchange={(event) => onstatus((event.currentTarget as HTMLInputElement).value)}
    />
    {#if statusError}<span id="request-detail-status-error" class="field-error">{statusError}</span>{/if}
  </label>
  <div class="detail-date-field">
    <span class="detail-field-label" id="detail-start-date-label">Start date (UTC)</span>
    <Button
      unstyled
      type="button"
      class="detail-date-trigger"
      aria-labelledby="detail-start-date-label"
      aria-haspopup="dialog"
      onclick={() => onopencalendar('start')}
    >
      <span class:placeholder={!filters.startDate}>{filters.startDate ?? 'YYYY-MM-DD'}</span>
      <Calendar size={15} />
    </Button>
  </div>
  <div class="detail-date-field">
    <span class="detail-field-label" id="detail-end-date-label">End date (UTC)</span>
    <Button
      unstyled
      type="button"
      class="detail-date-trigger"
      aria-labelledby="detail-end-date-label"
      aria-haspopup="dialog"
      onclick={() => onopencalendar('end')}
    >
      <span class:placeholder={!filters.endDate}>{filters.endDate ?? 'YYYY-MM-DD'}</span>
      <Calendar size={15} />
    </Button>
  </div>
</div>
