<script lang="ts">
  import Button from '../components/Button.svelte';
  import { BarChart3, Send, Square } from '@lucide/svelte';
  import { APP_ROUTES } from '../../../lib/routes';

  interface Props {
    value: string;
    /** Global opt-in from Settings. Null until it is loaded. */
    usageAccess: boolean | null;
    usageToggles: { pane: 'A' | 'B'; suffix: string; attached: boolean }[];
    ontoggleusage: (pane: 'A' | 'B') => void;
    disabled?: boolean;
    sending?: boolean;
    onsubmit: () => void | Promise<void>;
    onstop: () => void;
  }

  let {
    value = $bindable(''),
    usageAccess,
    usageToggles,
    ontoggleusage,
    disabled = false,
    sending = false,
    onsubmit,
    onstop
  }: Props = $props();

  function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!disabled) void onsubmit();
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      if (!disabled) void onsubmit();
    }
  }
</script>

<form class="rx-card chat-composer-card" onsubmit={handleSubmit} novalidate>
  {#if usageAccess === true}
    <div class="composer-usage">
      {#each usageToggles as toggle (toggle.pane)}
        <Button
          size="sm"
          class="usage-toggle"
          aria-pressed={toggle.attached}
          disabled={sending}
          onclick={() => ontoggleusage(toggle.pane)}
        >
          <BarChart3 size={14} />
          <span>{toggle.attached ? 'Usage attached' : 'Attach usage'}{toggle.suffix}</span>
        </Button>
      {/each}
    </div>
  {:else if usageAccess === false}
    <div class="composer-usage">
      <Button size="sm" class="usage-toggle" disabled>
        <BarChart3 size={14} />
        <span>Usage off</span>
      </Button>
      <a class="usage-enable-link" href={APP_ROUTES.usage}>Turn on in Usage</a>
    </div>
  {/if}
  <div class="composer-row">
    <div class="rx-field composer-field">
      <label for="chat-prompt" class="sr-only">Message</label>
      <textarea
        id="chat-prompt"
        rows="1"
        bind:value
        onkeydown={handleKeydown}
        placeholder="Type a message... (Enter to send, Shift+Enter for new line)"
        {disabled}
      ></textarea>
    </div>
    {#if sending}
      <Button variant="secondary" class="composer-send-btn" type="button" onclick={onstop}>
        <Square size={15} />
        <span>Stop</span>
      </Button>
    {:else}
      <Button class="composer-send-btn" type="submit" {disabled}>
        <Send size={15} />
        <span>Send</span>
      </Button>
    {/if}
  </div>
</form>
