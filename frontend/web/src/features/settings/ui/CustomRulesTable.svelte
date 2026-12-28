<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { Pencil, Trash2 } from '@lucide/svelte';
  import RuleSwitch from './RuleSwitch.svelte';
  import {
    PRIVACY_CATEGORY_META,
    privacyModeLabel,
    ruleFindingCountText,
    type PrivacyCategories,
    type PrivacyCustomRule
  } from '../logic/privacy-pure';

  interface Props {
    rules: PrivacyCustomRule[];
    /** Draft category actions. A rule follows the action of its category. */
    categories: PrivacyCategories;
    busy: boolean;
    /** Rule id named by the last server error, shown under that rule. */
    errorRuleId: string | null;
    errorText: string;
    /** 7-day findings per rule key, or null when the findings fetch failed. */
    counts: Record<string, number> | null;
    onedit: (rule: PrivacyCustomRule) => void;
    onremove: (id: string) => void;
    ontoggle: (id: string, enabled: boolean) => void;
  }

  let { rules, categories, busy, errorRuleId, errorText, counts, onedit, onremove, ontoggle }: Props =
    $props();

  function categoryLabel(id: string): string {
    return PRIVACY_CATEGORY_META.find((c) => c.id === id)?.label ?? id;
  }
</script>

<div class="rules-table-wrap">
  <table class="rules-table">
    <thead>
      <tr>
        <th scope="col">ID</th>
        <th scope="col">Keywords</th>
        <th scope="col">Regex</th>
        <th scope="col">Category</th>
        <th scope="col">Action</th>
        <th scope="col">Enabled</th>
        <th scope="col">Findings (7d)</th>
        <th scope="col"><span class="sr-only">Edit and delete</span></th>
      </tr>
    </thead>
    <tbody>
      {#each rules as rule (rule.id)}
        {@const action = categories[rule.category]}
        <tr data-rule-id={rule.id}>
          <td class="cell-id">
            <code>{rule.id}</code>
            {#if errorRuleId === rule.id && errorText}
              <p class="rule-error" role="alert">{errorText}</p>
            {/if}
          </td>
          <td data-label="Keywords">
            <span class="chips">
              {#each rule.keywords as keyword}
                <span class="rx-badge">{keyword}</span>
              {/each}
            </span>
          </td>
          <td data-label="Regex"><code class="regex">{rule.regex}</code></td>
          <td data-label="Category">{categoryLabel(rule.category)}</td>
          <td data-label="Action">
            <span class="rx-badge action-badge" data-action={action}>{privacyModeLabel(action)}</span>
          </td>
          <td data-label="Enabled">
            <RuleSwitch
              checked={rule.enabled}
              disabled={busy}
              label={`Enabled, rule ${rule.id}`}
              onchange={(enabled) => ontoggle(rule.id, enabled)}
            />
          </td>
          <td data-label="Findings (7d)">
            <span data-testid="rule-finding-count">{ruleFindingCountText(counts, rule.id)}</span>
          </td>
          <td class="cell-actions">
            <div class="row-actions">
              <Button
                variant="secondary"
                size="sm"
                disabled={busy}
                aria-label={`Edit rule ${rule.id}`}
                onclick={() => onedit(rule)}
              >
                <Pencil size={14} />
              </Button>
              <Button
                variant="danger"
                size="sm"
                disabled={busy}
                aria-label={`Delete rule ${rule.id}`}
                onclick={() => onremove(rule.id)}
              >
                <Trash2 size={14} />
              </Button>
            </div>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .rules-table-wrap {
    container-type: inline-size;
    min-width: 0;
  }

  .rules-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.88rem;
  }

  th {
    padding: 0.5rem 0.65rem;
    border-bottom: 1px solid var(--rx-border);
    color: var(--rx-accent);
    font-size: 0.74rem;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-align: left;
    text-transform: uppercase;
  }

  td {
    padding: 0.65rem;
    border-bottom: 1px solid var(--rx-border);
    vertical-align: middle;
    min-width: 0;
  }

  code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 0.82rem;
    color: var(--rx-text);
    overflow-wrap: anywhere;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
  }

  .action-badge {
    justify-self: start;
  }

  .action-badge[data-action='block'] {
    background: var(--rx-danger-bg);
    color: var(--rx-danger);
  }

  .action-badge[data-action='redact'] {
    background: rgba(120, 212, 255, 0.14);
    color: var(--rx-accent);
  }

  .rule-error {
    margin: 0.35rem 0 0;
    font-size: 0.82rem;
    color: var(--rx-danger);
    overflow-wrap: anywhere;
  }

  .row-actions {
    display: flex;
    gap: 0.4rem;
    justify-content: flex-end;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  @container (max-width: 46rem) {
    thead {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }

    .rules-table,
    tbody {
      display: block;
    }

    tr {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto;
      gap: 0.35rem 0.75rem;
      margin-bottom: 0.65rem;
      padding: 0.75rem;
      border: 1px solid var(--rx-border);
      border-radius: 0.6rem;
      background: var(--rx-surface-muted);
    }

    td {
      display: grid;
      gap: 0.15rem;
      padding: 0;
      border: 0;
    }

    td[data-label]::before {
      content: attr(data-label);
      color: var(--rx-text-muted);
      font-size: 0.72rem;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.05em;
    }

    .cell-id,
    .cell-actions {
      align-self: start;
    }

    td[data-label='Keywords'],
    td[data-label='Regex'] {
      grid-column: 1 / -1;
    }

    .cell-actions {
      grid-column: 2;
      grid-row: 1;
    }

    .row-actions :global(.rx-btn) {
      min-height: 2.75rem;
      min-width: 2.75rem;
    }
  }
</style>
