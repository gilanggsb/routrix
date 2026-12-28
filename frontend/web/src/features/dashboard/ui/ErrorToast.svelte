<script lang="ts">
  import Button from '../components/Button.svelte';
  import { tick } from 'svelte';
  import { X } from '@lucide/svelte';

  interface Props {
    message: string;
    title?: string;
    actionLabel?: string;
    onaction?: () => void;
    ondismiss: () => void;
  }

  let { message, title, actionLabel, onaction, ondismiss }: Props = $props();

  const uid = $props.id();
  const titleId = `${uid}-title`;
  const messageId = `${uid}-message`;

  let toastEl = $state<HTMLElement | undefined>(undefined);
  let triggerEl: HTMLElement | null = null;

  let trimmedMessage = $derived(message.trim());
  let visible = $derived(trimmedMessage.length > 0);
  let trimmedTitle = $derived(title?.trim() ?? '');
  let trimmedActionLabel = $derived(actionLabel?.trim() ?? '');
  let hasAction = $derived(Boolean(trimmedActionLabel && onaction));

  $effect(() => {
    if (!trimmedMessage) {
      triggerEl = null;
      return;
    }
    const active = document.activeElement;
    if (
      active instanceof HTMLElement &&
      active !== document.body &&
      active !== document.documentElement &&
      !toastEl?.contains(active)
    ) {
      triggerEl = active;
    }
  });

  function isFocusableTarget(el: HTMLElement | null): el is HTMLElement {
    if (!el || !el.isConnected) return false;
    if ('disabled' in el && Boolean((el as HTMLButtonElement).disabled)) return false;
    if (el.closest('[inert], [aria-hidden="true"]')) return false;
    return el.getClientRects().length > 0;
  }

  function focusSafeFallback(mainEl: HTMLElement | null) {
    const candidate = mainEl?.querySelector<HTMLElement>('h1, [tabindex="-1"]') ?? mainEl;
    if (!candidate || !candidate.isConnected) return;
    if (!candidate.hasAttribute('tabindex')) {
      candidate.setAttribute('tabindex', '-1');
    }
    candidate.focus({ preventScroll: true });
  }

  async function handleDismiss() {
    const restoreTarget = triggerEl;
    const mainEl =
      toastEl?.closest<HTMLElement>('.rx-main') ?? document.querySelector<HTMLElement>('.rx-main');
    triggerEl = null;
    ondismiss();
    await tick();
    if (isFocusableTarget(restoreTarget)) {
      restoreTarget.focus();
      return;
    }
    focusSafeFallback(mainEl);
  }

  function handleAction() {
    onaction?.();
  }
</script>

{#if visible}
  <aside
    bind:this={toastEl}
    class="rx-error-toast"
    class:has-action={hasAction}
    role="alert"
    aria-atomic="true"
    aria-labelledby={trimmedTitle ? titleId : undefined}
    aria-describedby={messageId}
  >
    <!-- Static error text must stay keyboard-scrollable without input semantics or stealing focus. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="rx-error-toast-body" tabindex="0">
      {#if trimmedTitle}
        <p class="rx-error-toast-title" id={titleId}>{trimmedTitle}</p>
      {/if}
      <p class="rx-error-toast-message" id={messageId}>{trimmedMessage}</p>
    </div>

    <Button
      unstyled
      type="button"
      class="rx-error-toast-close"
      aria-label="Dismiss error"
      onclick={handleDismiss}
    >
      <X size={18} aria-hidden="true" />
    </Button>

    {#if hasAction}
      <div class="rx-error-toast-actions">
        <Button type="button" variant="secondary" onclick={handleAction}>
          {trimmedActionLabel}
        </Button>
      </div>
    {/if}
  </aside>
{/if}
