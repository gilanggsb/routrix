<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import RuleSwitch from '../../settings/ui/RuleSwitch.svelte';
  import {
    NER_CONCURRENCY_DEFAULT,
    NER_CONCURRENCY_OPTIONS,
    NER_IDLE_UNLOAD_DEFAULT,
    NER_IDLE_UNLOAD_OPTIONS
  } from '../../settings/logic/privacy-ner-config';
  import { formatIdleMinutes } from '../logic/ner-format';
  import {
    NER_THRESHOLD_MAX,
    NER_THRESHOLD_MIN,
    type NerThresholdErrors
  } from '../logic/ner-thresholds';

  interface Props {
    model: string;
    license: string;
    enabled: boolean;
    busy: boolean;
    /** Lock for the remove button, which does not write the policy. Falls back to `busy`. */
    removeBusy?: boolean;
    /** True while the thresholds save runs. */
    saving?: boolean;
    personDraft: string;
    addressDraft: string;
    errors: NerThresholdErrors;
    dirty: boolean;
    idleUnloadMinutes: number;
    concurrency: number;
    onidleunload: (minutes: number) => void;
    onconcurrency: (count: number) => void;
    ontoggle: (checked: boolean) => void;
    onperson: (value: string) => void;
    onaddress: (value: string) => void;
    onsavethresholds: () => void;
    onremove: () => void;
  }

  let {
    model,
    license,
    enabled,
    busy,
    removeBusy,
    saving = false,
    personDraft,
    addressDraft,
    errors,
    dirty,
    idleUnloadMinutes,
    concurrency,
    onidleunload,
    onconcurrency,
    ontoggle,
    onperson,
    onaddress,
    onsavethresholds,
    onremove
  }: Props = $props();
</script>

<div class="ner-ready">
  <div class="ner-toggle-row">
    <div class="ner-toggle-meta">
      <strong>Enable name and address detection</strong>
      <span class="rx-field-hint">
        Model <span class="rx-mono">{model}</span> ({license}) is installed on this server.
      </span>
    </div>
    <RuleSwitch
      checked={enabled}
      disabled={busy}
      label="Enable name and address detection"
      onchange={ontoggle}
    />
  </div>

  <div class="rx-field ner-idle">
    <label for="ner-idle-unload">Free RAM after idle</label>
    <select
      id="ner-idle-unload"
      value={String(idleUnloadMinutes)}
      disabled={busy}
      aria-describedby="ner-idle-unload-hint"
      onchange={(e) => onidleunload(Number(e.currentTarget.value))}
    >
      {#each NER_IDLE_UNLOAD_OPTIONS as minutes (minutes)}
        <option value={String(minutes)}>
          After {formatIdleMinutes(minutes)}{minutes === NER_IDLE_UNLOAD_DEFAULT ? ' (default)' : ''}
        </option>
      {/each}
    </select>
    <span id="ner-idle-unload-hint" class="rx-field-hint">
      The model leaves memory after this much idle time. The next scan loads it again.
    </span>
  </div>

  <div class="rx-field ner-idle">
    <label for="ner-concurrency">Parallel scans</label>
    <select
      id="ner-concurrency"
      value={String(concurrency)}
      disabled={busy}
      aria-describedby="ner-concurrency-hint"
      onchange={(e) => onconcurrency(Number(e.currentTarget.value))}
    >
      {#each NER_CONCURRENCY_OPTIONS as count (count)}
        <option value={String(count)}>
          {count}{count === NER_CONCURRENCY_DEFAULT ? ' (default)' : ''}
        </option>
      {/each}
    </select>
    <span id="ner-concurrency-hint" class="rx-field-hint">
      1 uses less RAM, 2 is faster when busy.
    </span>
  </div>

  <div class="ner-thresholds">
    <div class="rx-field">
      <label for="ner-threshold-person">Person threshold</label>
      <input
        id="ner-threshold-person"
        type="text"
        inputmode="decimal"
        value={personDraft}
        disabled={busy}
        aria-invalid={errors.person ? 'true' : undefined}
        aria-describedby="ner-threshold-person-hint"
        oninput={(e) => onperson(e.currentTarget.value)}
      />
      <span id="ner-threshold-person-hint" class="rx-field-hint">
        Valid range {NER_THRESHOLD_MIN.toFixed(2)} to {NER_THRESHOLD_MAX.toFixed(2)} (default 0.5).
      </span>
      {#if errors.person}
        <span class="ner-field-error" role="alert">{errors.person}</span>
      {/if}
    </div>

    <div class="rx-field">
      <label for="ner-threshold-address">Address threshold</label>
      <input
        id="ner-threshold-address"
        type="text"
        inputmode="decimal"
        value={addressDraft}
        disabled={busy}
        aria-invalid={errors.address ? 'true' : undefined}
        aria-describedby="ner-threshold-address-hint"
        oninput={(e) => onaddress(e.currentTarget.value)}
      />
      <span id="ner-threshold-address-hint" class="rx-field-hint">
        Valid range {NER_THRESHOLD_MIN.toFixed(2)} to {NER_THRESHOLD_MAX.toFixed(2)} (default 0.3).
      </span>
      {#if errors.address}
        <span class="ner-field-error" role="alert">{errors.address}</span>
      {/if}
    </div>
  </div>

  <div class="ner-ready-actions">
    <Button
      disabled={busy || !dirty}
      loading={saving}
      loadingLabel="Saving…"
      onclick={onsavethresholds}
    >
      Save thresholds
    </Button>
    <Button variant="danger" disabled={removeBusy ?? busy} onclick={onremove}>
      Remove model
    </Button>
  </div>
</div>

<style>
  .ner-ready {
    display: grid;
    gap: 0.9rem;
    min-width: 0;
  }

  .ner-toggle-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem 1rem;
    align-items: center;
    justify-content: space-between;
  }

  .ner-toggle-meta {
    display: grid;
    gap: 0.2rem;
    flex: 1 1 16rem;
    min-width: 0;
  }

  .ner-toggle-meta strong {
    color: var(--rx-text);
    font-size: 0.92rem;
  }

  .ner-thresholds {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.85rem;
  }

  .ner-thresholds .rx-field {
    min-width: 0;
  }

  .ner-idle select {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
  }

  .ner-thresholds input {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
  }

  .ner-field-error {
    color: var(--rx-danger);
    font-size: 0.82rem;
  }

  .ner-ready-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6rem;
    align-items: center;
    justify-content: space-between;
  }

  @media (max-width: 640px) {
    .ner-thresholds {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
