<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Ellipsis } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';

  interface Props {
    /** Accessible name of the trigger, such as "More for acme-token". */
    label: string;
    disabled?: boolean;
    /** `boxed` matches a small secondary button, for a card header next to other buttons. */
    look?: 'plain' | 'boxed';
    /** Menu items. Call `close` after an item runs. */
    children: Snippet<[close: () => void]>;
  }

  let { label, disabled = false, look = 'plain', children }: Props = $props();

  let open = $state(false);
  let root = $state<HTMLDivElement>();

  function close() {
    open = false;
  }

  function toggle() {
    open = !open;
    if (open) queueMicrotask(() => root?.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus());
  }

  /** Arrow keys move between items; Escape closes and gives focus back to the trigger. */
  function onkeydown(event: KeyboardEvent) {
    if (!open) return;
    const items = [...(root?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
      root?.querySelector<HTMLElement>('[aria-haspopup]')?.focus();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      items[(at + step + items.length) % items.length]?.focus();
    }
  }

  function onwindowclick(event: MouseEvent) {
    if (open && root && !root.contains(event.target as Node)) close();
  }
</script>

<svelte:window onclick={onwindowclick} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="more-menu" class:boxed={look === 'boxed'} bind:this={root} {onkeydown}>
  <Button
    variant="ghost"
    size="sm"
    iconOnly
    icon={Ellipsis}
    {label}
    {disabled}
    aria-haspopup="menu"
    aria-expanded={open}
    onclick={toggle}
  />
  {#if open}
    <div class="more-menu-list" role="menu" aria-label={label}>
      {@render children(close)}
    </div>
  {/if}
</div>

<style>
  .more-menu {
    position: relative;
    display: inline-flex;
  }

  .more-menu.boxed :global(.rx-icon-btn) {
    width: 2rem;
    height: 2rem;
    border: 1px solid var(--rx-border-strong);
    border-radius: 0.5rem;
    background: var(--rx-surface-muted);
    color: var(--rx-text);
  }

  .more-menu-list {
    position: absolute;
    top: calc(100% + 0.3rem);
    right: 0;
    z-index: 20;
    display: grid;
    min-width: 10rem;
    padding: 0.3rem;
    border: 1px solid var(--rx-border-strong);
    border-radius: 0.55rem;
    background: var(--rx-surface-solid);
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
  }

  .more-menu-list :global(.menu-item) {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    width: 100%;
    min-height: 2.25rem;
    padding: 0.4rem 0.6rem;
    border: 0;
    border-radius: 0.35rem;
    background: none;
    color: var(--rx-text);
    font: inherit;
    font-size: 0.88rem;
    text-align: left;
    cursor: pointer;
    white-space: nowrap;
  }

  .more-menu-list :global(.menu-item:hover:not(:disabled)),
  .more-menu-list :global(.menu-item:focus-visible) {
    background: color-mix(in srgb, var(--rx-border) 55%, transparent);
    outline: none;
  }

  .more-menu-list :global(.menu-item:disabled) {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .more-menu-list :global(.menu-item.danger) {
    color: var(--rx-danger);
  }
</style>
