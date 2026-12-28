<script lang="ts">
  import { Lock, Plus, Trash2 } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import {
    MAX_CONNECTION_HEADERS,
    hasHeaderRef,
    headerRowError,
    isSensitiveHeaderName,
    type HeaderRow
  } from '../logic/providers-pure';
  import type { EnvVar } from '../services/env-api';

  interface Props {
    rows: HeaderRow[];
    envVars: EnvVar[];
    envLoading: boolean;
    envLoadError: string;
    disabled: boolean;
    /** Opens the variable form on top, so the connection draft stays. */
    oncreateVariable: () => void;
  }

  let { rows = $bindable(), envVars, envLoading, envLoadError, disabled, oncreateVariable }: Props = $props();

  let errors = $derived(rows.map((_, i) => headerRowError(rows, i)));
  let full = $derived(rows.length >= MAX_CONNECTION_HEADERS);
  let envRefs = $derived(envVars.map((item) => `{{${item.name}}}`));

  function addRow(secret: boolean) {
    rows.push({ name: '', value: '', secret });
  }

  /** Keeps a stored value that is not in the list, such as `Bearer {{X}}`. */
  function refOptions(value: string): string[] {
    return hasHeaderRef(value) && !envRefs.includes(value) ? [value, ...envRefs] : envRefs;
  }
</script>

<div class="headers-editor" role="group" aria-labelledby="headers-title">
  <p id="headers-title" class="form-group-title">Headers ({rows.length})</p>
  <div class="headers-body">
    {#each rows as row, i}
      {@const label = `Header ${i + 1}`}
      <div class="header-row">
        <div class="rx-field">
          <input
            type="text"
            bind:value={row.name}
            aria-label={`${label} name`}
            aria-invalid={Boolean(errors[i])}
            aria-describedby={errors[i] ? `header-error-${i}` : undefined}
            placeholder="x-team-id"
            autocomplete="off"
            spellcheck="false"
            {disabled}
          />
        </div>
        {#if row.secret || isSensitiveHeaderName(row.name)}
          <div class="rx-field header-secret">
            <Lock size={14} aria-hidden="true" />
            <select
              aria-label={`${label} variable`}
              value={hasHeaderRef(row.value) ? row.value : ''}
              onchange={(event) => (row.value = event.currentTarget.value)}
              {disabled}
            >
              <option value="">{envLoading ? 'Loading variables…' : 'Select a variable'}</option>
              {#each refOptions(row.value) as ref (ref)}
                <option value={ref}>{ref}</option>
              {/each}
            </select>
          </div>
        {:else}
          <div class="rx-field">
            <input
              type="text"
              bind:value={row.value}
              aria-label={`${label} value`}
              autocomplete="off"
              spellcheck="false"
              {disabled}
            />
          </div>
        {/if}
        <Button
          iconOnly
          icon={Trash2}
          label={`Remove ${label.toLowerCase()}`}
          {disabled}
          onclick={() => rows.splice(i, 1)}
        />
        {#if errors[i]}
          <span id={`header-error-${i}`} class="header-row-error" role="alert">{errors[i]}</span>
        {/if}
      </div>
    {/each}

    {#if envLoadError}
      <span class="header-row-error" role="alert">{envLoadError}</span>
    {:else if !envLoading && envVars.length === 0}
      <span class="rx-field-hint">No variables yet. A secret header needs one.</span>
    {/if}

    <div class="headers-actions">
      <Button
        variant="secondary"
        size="sm"
        icon={Plus}
        disabled={disabled || full}
        onclick={() => addRow(false)}
      >
        Header
      </Button>
      <Button
        variant="secondary"
        size="sm"
        icon={Lock}
        disabled={disabled || full}
        onclick={() => addRow(true)}
      >
        Secret header
      </Button>
      <Button
        unstyled
        class="link-btn headers-create-var"
        {disabled}
        onclick={oncreateVariable}
      >
        Create variable
      </Button>
    </div>
    {#if full}
      <span class="rx-field-hint">A connection can have up to {MAX_CONNECTION_HEADERS} headers.</span>
    {/if}
  </div>
</div>
