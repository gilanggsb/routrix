<script lang="ts">
  import { Search, X } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import { formatQueryToken } from '../logic/console-log-page';
  import type { QueryToken } from '../logic/console-log-view';

  interface Props {
    chips: ReadonlyArray<QueryToken>;
    value: string;
    oncommit: (force: boolean) => void;
    onremove: (index: number) => void;
  }

  let { chips, value = $bindable(''), oncommit, onremove }: Props = $props();

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      oncommit(true);
    } else if (event.key === 'Backspace' && value === '' && chips.length > 0) {
      onremove(chips.length - 1);
    }
  }
</script>

<div class="cl-search">
  <Search size={15} aria-hidden="true" />
  {#each chips as chip, index (`${chip.key}:${chip.value}:${index}`)}
    <span class="cl-chip">
      {formatQueryToken(chip)}
      <Button
        class="cl-chip-x"
        aria-label={`Remove filter ${formatQueryToken(chip)}`}
        onclick={() => onremove(index)}
      >
        <X size={12} aria-hidden="true" />
      </Button>
    </span>
  {/each}
  <input
    type="text"
    class="cl-search-input"
    bind:value
    placeholder="Search or filter: model:gpt-4.1 status:429"
    aria-label="Search and filter requests"
    autocomplete="off"
    spellcheck="false"
    oninput={() => oncommit(false)}
    onkeydown={onKeydown}
  />
</div>
