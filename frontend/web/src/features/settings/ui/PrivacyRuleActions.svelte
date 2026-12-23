<script lang="ts">
  import { Plus, Trash2 } from '@lucide/svelte';
  import { isPrivacyAction } from '../logic/privacy-pure';
  import type { RuleActionProblem, RuleActionRow } from '../logic/privacy-pure';

  interface Props {
    rows: RuleActionRow[];
    busy: boolean;
    /** Problem found by the client check. */
    problem: RuleActionProblem | null;
    /** Reason from the last failed save that names ruleActions. */
    serverReason: string;
    onadd: () => void;
    onremove: (index: number) => void;
    onupdate: (index: number, patch: Partial<RuleActionRow>) => void;
  }

  let { rows, busy, problem, serverReason, onadd, onremove, onupdate }: Props = $props();

  function setAction(index: number, value: string) {
    if (isPrivacyAction(value)) onupdate(index, { action: value });
  }
</script>

<fieldset class="rule-actions" disabled={busy} data-testid="privacy-rule-actions">
  <legend class="rule-actions-legend">Per-rule actions</legend>
  <p class="rx-field-hint">Overrides the category action for one rule id.</p>

  {#each rows as row, index (index)}
    {@const error = problem?.index === index ? problem.message : ''}
    <div class="rule-actions-row">
      <input
        type="text"
        autocomplete="off"
        spellcheck="false"
        placeholder="catalog-github-pat"
        aria-label={`Rule id ${index + 1}`}
        aria-invalid={error ? 'true' : undefined}
        aria-describedby={error ? `rule-actions-error-${index}` : undefined}
        value={row.id}
        oninput={(e) => onupdate(index, { id: e.currentTarget.value })}
      />
      <select
        aria-label={`Action for rule ${index + 1}`}
        value={row.action}
        onchange={(e) => setAction(index, e.currentTarget.value)}
      >
        <option value="block">Block</option>
        <option value="redact">Redact</option>
        <option value="log_only">Log only</option>
      </select>
      <button
        class="rx-btn secondary rule-actions-remove"
        type="button"
        aria-label={`Remove rule action ${index + 1}`}
        onclick={() => onremove(index)}
      >
        <Trash2 size={15} />
      </button>
      {#if error}
        <p class="rule-actions-error" id={`rule-actions-error-${index}`} role="alert">{error}</p>
      {/if}
    </div>
  {/each}

  {#if serverReason}
    <p class="rule-actions-error" role="alert">{serverReason}</p>
  {/if}

  <div>
    <button class="rx-btn secondary" type="button" onclick={onadd}>
      <Plus size={15} />
      <span>Add rule action</span>
    </button>
  </div>
</fieldset>

<style>
  .rule-actions {
    display: grid;
    gap: 0.65rem;
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }

  .rule-actions-legend {
    padding: 0;
    margin-bottom: 0.25rem;
    font-size: 0.85rem;
    font-weight: 700;
    color: var(--rx-text-soft);
  }

  .rule-actions-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 8.5rem auto;
    gap: 0.5rem;
    min-width: 0;
  }

  .rule-actions-row input,
  .rule-actions-row select {
    min-width: 0;
    width: 100%;
    box-sizing: border-box;
  }

  .rule-actions-error {
    grid-column: 1 / -1;
    margin: 0;
    font-size: 0.82rem;
    color: var(--rx-danger);
    overflow-wrap: anywhere;
  }

  @media (max-width: 640px) {
    .rule-actions-row {
      grid-template-columns: minmax(0, 1fr) auto;
    }

    .rule-actions-row input {
      grid-column: 1 / -1;
    }
  }
</style>
