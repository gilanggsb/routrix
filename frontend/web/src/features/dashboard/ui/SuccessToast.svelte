<script lang="ts">
  import { CheckCircle2, X } from '@lucide/svelte';
  import Button from '../components/Button.svelte';

  interface Props {
    message: string;
    title?: string;
    durationMs?: number;
    ondismiss: () => void;
  }

  let { message, title, durationMs = 4500, ondismiss }: Props = $props();

  const uid = $props.id();
  const titleId = `${uid}-title`;
  const messageId = `${uid}-message`;

  let trimmedMessage = $derived(message.trim());
  let visible = $derived(trimmedMessage.length > 0);
  let trimmedTitle = $derived(title?.trim() ?? '');

  $effect(() => {
    if (!trimmedMessage || durationMs <= 0) return;
    const timer = window.setTimeout(() => {
      ondismiss();
    }, durationMs);
    return () => {
      window.clearTimeout(timer);
    };
  });
</script>

{#if visible}
  <aside
    class="rx-success-toast"
    role="status"
    aria-live="polite"
    aria-atomic="true"
    aria-labelledby={trimmedTitle ? titleId : undefined}
    aria-describedby={messageId}
  >
    <div class="rx-success-toast-icon" aria-hidden="true">
      <CheckCircle2 size={18} />
    </div>

    <div class="rx-success-toast-body">
      {#if trimmedTitle}
        <p class="rx-success-toast-title" id={titleId}>{trimmedTitle}</p>
      {/if}
      <p class="rx-success-toast-message" id={messageId}>{trimmedMessage}</p>
    </div>

    <Button
      unstyled
      type="button"
      class="rx-success-toast-close"
      aria-label="Dismiss notice"
      onclick={ondismiss}
    >
      <X size={18} aria-hidden="true" />
    </Button>
  </aside>
{/if}
