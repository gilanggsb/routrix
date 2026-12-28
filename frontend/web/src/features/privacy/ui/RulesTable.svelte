<script lang="ts">
  import { Lock, Pencil, Trash2 } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import {
    PRIVACY_CATEGORY_META,
    type PrivacyCategories,
    type PrivacyCustomRule
  } from '../../settings/logic/privacy-types';
  import { isPrivacyAction } from '../../settings/logic/privacy-config';
  import { ACTION_LABELS } from '../logic/privacy-summary';
  import {
    SOURCE_LABELS,
    findingCountText,
    type RuleChoice,
    type RuleListItem
  } from '../logic/rules-table';

  interface Props {
    /** Rows after the filters. */
    items: RuleListItem[];
    categories: PrivacyCategories;
    choice: (key: string) => RuleChoice;
    counts: Record<string, number> | null;
    busy: boolean;
    /** Changes with the filters, so the visible count starts again. */
    resetKey: string;
    /** Rule id (as shown) named by the last server error. */
    errorRuleId: string | null;
    errorText: string;
    onchoice: (key: string, choice: RuleChoice) => void;
    onedit: (rule: PrivacyCustomRule) => void;
    onremove: (id: string) => void;
  }

  let { items, categories, choice, counts, busy, resetKey, errorRuleId, errorText, onchoice, onedit, onremove }: Props =
    $props();

  // The catalog has hundreds of rules: show a page at a time.
  const PAGE = 50;
  let visibleCount = $state(PAGE);
  let visible = $derived(items.slice(0, visibleCount));
  $effect(() => {
    void resetKey;
    visibleCount = PAGE;
  });

  const typeLabels = new Map<string, string>(PRIVACY_CATEGORY_META.map((meta) => [meta.id, meta.label]));

  function defaultLabel(category: string): string {
    const action = categories[category as keyof PrivacyCategories];
    return action ? `Same as type (${ACTION_LABELS[action]})` : 'Same as type';
  }

  function pick(key: string, value: string) {
    if (value === 'default' || value === 'off') onchoice(key, value);
    else if (isPrivacyAction(value)) onchoice(key, value);
  }
</script>

<div class="rules-table-wrap">
  <table class="rules-table" data-testid="rules-table">
    <thead>
      <tr>
        <th scope="col">Rule</th>
        <th scope="col">Data type</th>
        <th scope="col">Findings, 7 days</th>
        <th scope="col">Action</th>
        <th scope="col"><span class="sr-only">Edit and delete</span></th>
      </tr>
    </thead>
    <tbody>
      {#each visible as item (item.key)}
        {@const current = choice(item.key)}
        <tr
          class:own={current !== 'default'}
          data-rule-id={item.name}
          data-rule-key={item.key}
          data-source={item.source}
        >
          <td class="cell-id">
            <code>{item.name}</code>
            <span class="rx-badge">{SOURCE_LABELS[item.source]}</span>
            {#if current !== 'default'}
              <span class="rx-badge own-badge">Own action</span>
            {/if}
            {#if errorRuleId === item.name && item.source === 'custom' && errorText}
              <p class="rule-error" role="alert">{errorText}</p>
            {/if}
          </td>
          <td data-label="Data type">{typeLabels.get(item.category) ?? '—'}</td>
          <td data-label="Findings, 7 days">
            <span data-testid="rule-finding-count">{findingCountText(counts, item.key)}</span>
          </td>
          <td data-label="Action">
            {#if item.locked}
              <span class="locked"><Lock size={14} aria-hidden="true" /> Always blocked</span>
            {:else}
              <div class="rx-field">
              <select
                aria-label={`Action for ${item.name}`}
                value={current}
                disabled={busy}
                onchange={(e) => pick(item.key, e.currentTarget.value)}
              >
                <option value="default">{defaultLabel(item.category)}</option>
                <option value="off">Off</option>
                <option value="log_only">Log only</option>
                <option value="redact">Redact</option>
                <option value="block">Block</option>
              </select>
              </div>
            {/if}
          </td>
          <td class="cell-actions">
            {#if item.custom}
              {@const rule = item.custom}
              <div class="row-actions">
                <Button variant="secondary" size="sm" disabled={busy} aria-label={`Edit rule ${rule.id}`} onclick={() => onedit(rule)}>
                  <Pencil size={14} />
                </Button>
                <Button variant="danger" size="sm" disabled={busy} aria-label={`Delete rule ${rule.id}`} onclick={() => onremove(rule.id)}>
                  <Trash2 size={14} />
                </Button>
              </div>
            {/if}
          </td>
        </tr>
      {:else}
        <tr class="empty-row">
          <td colspan="5">
            <span class="rx-muted">No rules match. Clear the search, or add a custom rule.</span>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

{#if items.length > visible.length}
  <div class="more">
    <span class="rx-muted" role="status">Showing {visible.length} of {items.length} rules.</span>
    <Button variant="secondary" size="sm" onclick={() => (visibleCount += PAGE)}>
      Show more
    </Button>
  </div>
{/if}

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

  tr.own {
    background: rgba(246, 200, 107, 0.06);
  }

  code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 0.82rem;
    color: var(--rx-text);
    overflow-wrap: anywhere;
  }

  .cell-id {
    overflow-wrap: anywhere;
  }

  .own-badge {
    background: var(--rx-warning-bg);
    color: var(--rx-warning);
  }

  .locked {
    display: inline-flex;
    gap: 0.35rem;
    align-items: center;
    color: var(--rx-text-soft);
    font-weight: 700;
  }

  td select {
    max-width: 100%;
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

  .more {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    justify-content: space-between;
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

    tr.own {
      background: rgba(246, 200, 107, 0.06);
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

    td[data-label='Action'] {
      grid-column: 1 / -1;
    }

    .cell-actions {
      grid-column: 2;
      grid-row: 1;
    }

    .empty-row td {
      grid-column: 1 / -1;
    }

    .row-actions :global(.rx-btn) {
      min-height: 2.75rem;
      min-width: 2.75rem;
    }
  }
</style>
