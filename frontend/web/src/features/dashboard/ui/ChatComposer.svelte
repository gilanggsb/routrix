<script lang="ts">
  import { Send, Square } from '@lucide/svelte';

  interface Props {
    value: string;
    streamEnabled: boolean;
    disabled?: boolean;
    sending?: boolean;
    onsubmit: () => void | Promise<void>;
    onstop: () => void;
  }

  let {
    value = $bindable(''),
    streamEnabled,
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
      <button class="rx-btn secondary composer-send-btn" type="button" onclick={onstop}>
        <Square size={15} />
        <span>Stop</span>
      </button>
    {:else}
      <button class="rx-btn composer-send-btn" type="submit" {disabled}>
        <Send size={15} />
        <span>Send Chat</span>
      </button>
    {/if}
  </div>
</form>

<div class="playground-tip-bar">
  <span class="rx-badge">tip</span>
  <span class="rx-muted">
    {streamEnabled
      ? 'Streaming active. Requests route through configured Routrix providers, combos, and aliases.'
      : 'Streaming disabled. Waiting for full completion response.'}
  </span>
</div>
