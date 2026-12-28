<script lang="ts">
  import { tick } from 'svelte';
  import { Activity, ChevronDown, ChevronUp, Ellipsis, Pencil, Trash2 } from '@lucide/svelte';
  import type { ProviderConnection } from '../../../lib/api-client';
  import Button from '../../dashboard/components/Button.svelte';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import {
    connectionMeta,
    connectionStatus,
    type ConnectionTestResult
  } from '../logic/providers-pure';

  interface Props {
    connection: ProviderConnection;
    /** Position in the list, from 1. */
    order: number;
    testResult?: ConnectionTestResult;
    /** This connection or its provider is busy. Locks the row actions. */
    locked?: boolean;
    /** A provider-wide action runs (reorder, bulk delete, toggle all). Locks selection and reorder. */
    providerBusy?: boolean;
    selected?: boolean;
    isFirst?: boolean;
    isLast?: boolean;
    ontest: (id: string) => void;
    onedit: (item: ProviderConnection) => void;
    ondelete: (id: string) => void;
    ontoggle: (item: ProviderConnection, nextActive: boolean) => void;
    ontoggleSelect?: (id: string, nextSelected: boolean) => void;
    onmoveUp?: (id: string) => void;
    onmoveDown?: (id: string) => void;
  }

  let {
    connection,
    order,
    testResult,
    locked = false,
    providerBusy = false,
    selected = false,
    isFirst = true,
    isLast = true,
    ontest,
    onedit,
    ondelete,
    ontoggle,
    ontoggleSelect,
    onmoveUp,
    onmoveDown
  }: Props = $props();

  let menuOpen = $state(false);
  let menuBox: HTMLDivElement | undefined = $state();

  let status = $derived(connectionStatus(connection.isActive, testResult));
  let meta = $derived(connectionMeta(connection.data));

  function menuItems(): HTMLElement[] {
    return [...(menuBox?.querySelectorAll<HTMLElement>('[role="menuitem"]:not([disabled])') ?? [])];
  }

  function focusTrigger() {
    menuBox?.querySelector<HTMLElement>('[aria-haspopup]')?.focus();
  }

  async function toggleMenu() {
    menuOpen = !menuOpen;
    if (!menuOpen) return;
    await tick();
    menuItems()[0]?.focus();
  }

  /** Closes the menu first, so a dialog can give the focus back to the trigger. */
  function choose(action: () => void) {
    menuOpen = false;
    focusTrigger();
    action();
  }

  function handleWindowClick(event: MouseEvent) {
    if (menuOpen && !menuBox?.contains(event.target as Node)) menuOpen = false;
  }

  function handleMenuKeydown(event: KeyboardEvent) {
    if (!menuOpen) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      menuOpen = false;
      focusTrigger();
    } else if (event.key === 'Tab') {
      menuOpen = false;
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const items = menuItems();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      const index = items.indexOf(document.activeElement as HTMLElement);
      items[(index + step + items.length) % items.length]?.focus();
    }
  }
</script>

<svelte:window onclick={handleWindowClick} />

<li class="conn-row" class:is-paused={!connection.isActive} data-connection-id={connection.id}>
  <div class="conn-row-select">
    {#if ontoggleSelect}
      <input
        type="checkbox"
        checked={selected}
        disabled={providerBusy}
        aria-label={`Select ${connection.name}`}
        onchange={(event) => ontoggleSelect(connection.id, event.currentTarget.checked)}
      />
    {/if}
    <span class="conn-order">{order}</span>
  </div>

  <div class="conn-row-info">
    <strong title={connection.name}>{connection.name}</strong>
    <code class="rx-mono conn-url">
      {typeof connection.data.baseUrl === 'string' ? connection.data.baseUrl : '-'}
    </code>
  </div>

  <div class="conn-row-meta">
    {#if meta.length}<span>{meta.join(' · ')}</span>{/if}
    {#if connection.data.apiKey}
      <span class="rx-badge redacted">apiKey: {connection.data.apiKey}</span>
    {/if}
    {#if connection.data.accessToken}
      <span class="rx-badge redacted">token: {connection.data.accessToken}</span>
    {/if}
  </div>

  <span class="conn-status {status.tone}">{status.text}</span>

  <div class="conn-row-actions">
    <PillToggle
      checked={connection.isActive}
      disabled={locked}
      label={connection.isActive ? `Disable ${connection.name}` : `Enable ${connection.name}`}
      ontoggle={(next) => ontoggle(connection, next)}
    />
    <Button variant="ghost" size="sm" icon={Activity} disabled={locked} onclick={() => ontest(connection.id)}>
      Test
    </Button>
    <div class="conn-menu" bind:this={menuBox} onkeydown={handleMenuKeydown} role="presentation">
      <Button
        iconOnly
        size="sm"
        icon={Ellipsis}
        label={`More actions for ${connection.name}`}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        onclick={() => void toggleMenu()}
      />
      {#if menuOpen}
        <div class="conn-menu-pop" role="menu">
          <Button
            unstyled
            role="menuitem"
            class="conn-menu-item"
            icon={Pencil}
            disabled={locked}
            onclick={() => choose(() => onedit(connection))}
          >
            Edit
          </Button>
          <Button
            unstyled
            role="menuitem"
            class="conn-menu-item"
            icon={ChevronUp}
            disabled={providerBusy || locked || isFirst}
            onclick={() => choose(() => onmoveUp?.(connection.id))}
          >
            Move up
          </Button>
          <Button
            unstyled
            role="menuitem"
            class="conn-menu-item"
            icon={ChevronDown}
            disabled={providerBusy || locked || isLast}
            onclick={() => choose(() => onmoveDown?.(connection.id))}
          >
            Move down
          </Button>
          <Button
            unstyled
            role="menuitem"
            class="conn-menu-item danger"
            icon={Trash2}
            disabled={locked}
            onclick={() => choose(() => ondelete(connection.id))}
          >
            Delete
          </Button>
        </div>
      {/if}
    </div>
  </div>
</li>
