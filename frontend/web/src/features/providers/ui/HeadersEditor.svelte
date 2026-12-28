<script lang="ts">
  import { Lock, Plus, Trash2 } from '@lucide/svelte';
  import { APP_ROUTES } from '../../../lib/routes';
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
    /** Closes the form when the user leaves for the Environment tab. */
    onleave: () => void;
  }

  let { rows = $bindable(), envVars, envLoading, envLoadError, disabled, onleave }: Props = $props();

  let open = $state(false);
  let errors = $derived(rows.map((_, i) => headerRowError(rows, i)));
  let full = $derived(rows.length >= MAX_CONNECTION_HEADERS);
  let envRefs = $derived(envVars.map((item) => `{{${item.name}}}`));

  // A collapsed section must not hide why the form cannot be saved.
  $effect(() => {
    if (errors.some(Boolean)) open = true;
  });

  function addRow(secret: boolean) {
    rows.push({ name: '', value: '', secret });
  }

  /** Keeps a stored value that is not in the list, such as `Bearer {{X}}`. */
  function refOptions(value: string): string[] {
    return hasHeaderRef(value) && !envRefs.includes(value) ? [value, ...envRefs] : envRefs;
  }

  function leave(event: MouseEvent) {
    if (disabled) event.preventDefault();
    else if (!event.metaKey && !event.ctrlKey && !event.shiftKey) onleave();
  }
</script>

<details class="headers-editor" bind:open>
  <summary>Headers ({rows.length})</summary>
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
      <a href={`${APP_ROUTES.providers}?tab=environment`} onclick={leave}>Create variable</a>
    </div>
    {#if full}
      <span class="rx-field-hint">A connection can have up to {MAX_CONNECTION_HEADERS} headers.</span>
    {/if}
  </div>
</details>
