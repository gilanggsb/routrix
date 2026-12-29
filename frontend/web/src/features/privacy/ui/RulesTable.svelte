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
  import MoreMenu from './MoreMenu.svelte';
  import RulesPager from './RulesPager.svelte';
  import {
    SOURCE_LABELS,
    findingCountText,
    type RuleChoice,
    paginate,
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

  // The catalog has hundreds of rules: show ten at a time. A filter change goes back to page 1.
  const PAGE_SIZE = 10;
  let page = $state(1);
  let shown = $derived(paginate(items, page, PAGE_SIZE));
  let visible = $derived(shown.rows);
  $effect(() => {
    void resetKey;
    page = 1;
  });

  const typeLabels = new Map<string, string>(PRIVACY_CATEGORY_META.map((meta) => [meta.id, meta.label]));

  function defaultLabel(category: string): string {
    const action = categories[category as keyof PrivacyCategories];
    return action ? `Default · ${ACTION_LABELS[action]}` : 'Default';
  }

  /** 7-day count as a number, or null when findings did not load. */
  function countOf(key: string): number | null {
    const text = findingCountText(counts, key);
    return text === '—' ? null : Number(text);
  }

  function pick(key: string, value: string) {
    if (value === 'default' || value === 'off') onchoice(key, value);
    else if (isPrivacyAction(value)) onchoice(key, value);
  }
</script>

<div class="rules-list" data-testid="rules-table">
  <div class="list-head" aria-hidden="true"><span>Rule</span><span>Action</span></div>
  <ul>
    {#each visible as item (item.key)}
      {@const current = choice(item.key)}
      {@const count = countOf(item.key)}
      <li
        class="rule-row"
        class:own={current !== 'default'}
        data-rule-id={item.name}
        data-rule-key={item.key}
        data-source={item.source}
      >
        <div class="rule-main">
          <code class="rule-name">{item.name}</code>
          <p class="rule-meta">
            <span>{typeLabels.get(item.category) ?? '—'}</span>
            <span class="dot" aria-hidden="true">·</span>
            <span>{SOURCE_LABELS[item.source]}</span>
            <span class="dot" aria-hidden="true">·</span>
            {#if count === null}
              <span><span data-testid="rule-finding-count">—</span> findings unavailable</span>
            {:else if count === 0}
              <span>No findings in 7 days</span>
            {:else}
              <span>
                <strong data-testid="rule-finding-count">{count}</strong>
                {count === 1 ? 'finding' : 'findings'} in 7 days
              </span>
            {/if}
            {#if current !== 'default'}
              <span class="rx-badge own-badge">Own action</span>
            {/if}
          </p>
          {#if errorRuleId === item.name && item.source === 'custom' && errorText}
            <p class="rule-error" role="alert">{errorText}</p>
          {/if}
        </div>
        <div class="rule-action">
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
        </div>
        <div class="rule-more">
          {#if item.custom}
            {@const rule = item.custom}
            <MoreMenu label={`More for ${rule.id}`} disabled={busy}>
              {#snippet children(close)}
                <Button unstyled class="menu-item" role="menuitem" icon={Pencil} size="sm" onclick={() => { close(); onedit(rule); }}>
                  Edit rule
                </Button>
                <Button unstyled class="menu-item danger" role="menuitem" icon={Trash2} size="sm" onclick={() => { close(); onremove(rule.id); }}>
                  Delete rule
                </Button>
              {/snippet}
            </MoreMenu>
          {/if}
        </div>
      </li>
    {:else}
      <li class="empty-row rx-muted">No rules match. Clear the search, or add a custom rule.</li>
    {/each}
  </ul>
</div>

{#if shown.pages > 1}
  <RulesPager
    page={shown.page}
    pages={shown.pages}
    from={shown.from}
    to={shown.to}
    total={shown.total}
    onpage={(next) => (page = next)}
  />
{/if}

<style>
  .rules-list {
    container-type: inline-size;
    min-width: 0;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .list-head,
  .rule-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 13rem 2.25rem;
    gap: 0.35rem 1rem;
    align-items: center;
  }

  .list-head {
    padding: 0.55rem 0.75rem;
    border-bottom: 1px solid var(--rx-border);
    color: var(--rx-text-muted);
    font-size: 0.8rem;
    font-weight: 600;
  }

  .rule-row {
    padding: 0.7rem 0.75rem;
    border-bottom: 1px solid color-mix(in srgb, var(--rx-border) 60%, transparent);
  }

  .rule-row.own {
    box-shadow: inset 3px 0 0 var(--rx-warning);
  }

  .rule-main {
    min-width: 0;
  }

  .rule-name {
    font: 0.88rem/1.35 ui-monospace, SFMono-Regular, Menlo, monospace;
    color: var(--rx-text);
    overflow-wrap: anywhere;
  }

  .rule-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.15rem 0.4rem;
    align-items: center;
    margin: 0.15rem 0 0;
    color: var(--rx-text-muted);
    font-size: 0.8rem;
  }

  .rule-meta strong {
    color: var(--rx-text);
  }

  .dot {
    opacity: 0.5;
  }

  .own-badge {
    background: var(--rx-warning-bg);
    color: var(--rx-warning);
    font-size: 0.72rem;
  }

  .rule-action .rx-field select {
    min-height: 2.25rem;
  }

  .locked {
    display: inline-flex;
    gap: 0.35rem;
    align-items: center;
    color: var(--rx-text-soft);
    font-size: 0.88rem;
    font-weight: 700;
  }

  .rule-more {
    display: flex;
    justify-content: flex-end;
  }

  .rule-error {
    margin: 0.35rem 0 0;
    font-size: 0.82rem;
    color: var(--rx-danger);
    overflow-wrap: anywhere;
  }

  .empty-row {
    padding: 2rem 0.75rem;
    text-align: center;
  }

  @container (max-width: 40rem) {
    .list-head {
      display: none;
    }

    .rule-row {
      grid-template-columns: minmax(0, 1fr) 2.25rem;
      padding: 0.75rem 0.25rem;
    }

    .rule-row.own {
      padding-left: 0.75rem;
    }

    .rule-action {
      grid-column: 1 / -1;
    }

    .rule-more {
      grid-row: 1;
      grid-column: 2;
      align-self: start;
    }
  }
</style>
