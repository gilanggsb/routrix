<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import {
    PRIVACY_TABS,
    nextPrivacyTab,
    type PrivacyTabId
  } from '../logic/tabs';

  interface Props {
    active: PrivacyTabId;
    onselect: (id: PrivacyTabId) => void;
  }

  let { active, onselect }: Props = $props();

  // The bar scrolls on narrow screens. Keep the active tab in view, also after a hash load.
  $effect(() => {
    document
      .getElementById(`privacy-tab-${active}`)
      ?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  });

  function handleKeydown(event: KeyboardEvent): void {
    const next = nextPrivacyTab(active, event.key);
    if (!next) return;
    event.preventDefault();
    onselect(next);
    document.getElementById(`privacy-tab-${next}`)?.focus();
  }
</script>

<div class="privacy-tabs" role="tablist" aria-label="Privacy sections">
  {#each PRIVACY_TABS as tab (tab.id)}
    <Button
      variant="ghost"
      class="privacy-tab"
      role="tab"
      id={`privacy-tab-${tab.id}`}
      aria-controls={`privacy-panel-${tab.id}`}
      aria-selected={active === tab.id}
      tabindex={active === tab.id ? 0 : -1}
      onclick={() => onselect(tab.id)}
      onkeydown={handleKeydown}
    >
      {tab.label}
    </Button>
  {/each}
</div>

<style>
  .privacy-tabs {
    display: flex;
    gap: 0.35rem;
    margin-bottom: 1.15rem;
    overflow-x: auto;
    border-bottom: 1px solid var(--rx-border);
    scrollbar-width: thin;
  }

  .privacy-tabs :global(.privacy-tab.rx-btn) {
    display: inline-block;
    flex: none;
    min-height: 2.75rem;
    padding: 0 1rem;
    border: 1px solid transparent;
    border-bottom: 0;
    border-radius: 0.55rem 0.55rem 0 0;
    background: transparent;
    color: var(--rx-text-muted);
    font-size: 0.9rem;
    font: revert;
    font-size: 0.9rem;
    font-weight: 700;
    cursor: pointer;
  }

  .privacy-tabs :global(.privacy-tab.rx-btn:hover) {
    color: #fff;
    background: rgba(41, 65, 95, 0.35);
  }

  .privacy-tabs :global(.privacy-tab.rx-btn[aria-selected='true']) {
    color: var(--rx-accent);
    background: rgba(120, 212, 255, 0.1);
    border-color: rgba(120, 212, 255, 0.32);
  }

  .privacy-tabs :global(.privacy-tab.rx-btn:focus-visible) {
    outline: 2px solid var(--rx-accent);
    outline-offset: -2px;
  }
</style>
