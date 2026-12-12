<script lang="ts">
  import { Check, Copy } from '@lucide/svelte';

  interface Props {
    value: string;
    ariaLabel: string;
    title?: string;
    copiedTitle?: string;
    text?: string;
    size?: 'sm' | 'md';
  }

  let {
    value,
    ariaLabel,
    title = 'Copy',
    copiedTitle = 'Copied!',
    text = '',
    size = 'md'
  }: Props = $props();

  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    void value;
    copied = false;
  });

  async function handleCopy() {
    if (!value) return;
    try {
      await navigator.clipboard?.writeText(value);
    } catch {
      // Ignore clipboard failures in restricted contexts
    }
    copied = true;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      copied = false;
    }, 1500);
  }
</script>

{#if text}
  <button
    type="button"
    class="rx-btn secondary"
    aria-label={ariaLabel}
    title={copied ? copiedTitle : title}
    onclick={() => void handleCopy()}
  >
    {#if copied}
      <Check size={16} />
      <span>{copiedTitle}</span>
    {:else}
      <Copy size={16} />
      <span>{text}</span>
    {/if}
  </button>
{:else}
  <button
    type="button"
    class="rx-icon-btn"
    class:small={size === 'sm'}
    title={copied ? copiedTitle : title}
    aria-label={ariaLabel}
    onclick={() => void handleCopy()}
  >
    {#if copied}
      <Check size={size === 'sm' ? 14 : 16} />
    {:else}
      <Copy size={size === 'sm' ? 14 : 16} />
    {/if}
  </button>
{/if}
