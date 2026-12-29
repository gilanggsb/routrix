<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import { Ellipsis } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';

  interface Props {
    /** Accessible name of the trigger. */
    label: string;
    size?: 'sm' | 'md';
    /** The menu items. Run each action through `choose`. */
    children: Snippet<[(action: () => void) => void]>;
  }

  let { label, size = 'sm', children }: Props = $props();

  let menuOpen = $state(false);
  let menuBox: HTMLDivElement | undefined = $state();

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

<div class="conn-menu" bind:this={menuBox} onkeydown={handleMenuKeydown} role="presentation">
  <Button
    iconOnly
    {size}
    icon={Ellipsis}
    {label}
    aria-haspopup="menu"
    aria-expanded={menuOpen}
    onclick={() => void toggleMenu()}
  />
  {#if menuOpen}
    <div class="conn-menu-pop" role="menu">
      {@render children(choose)}
    </div>
  {/if}
</div>
