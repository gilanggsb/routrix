<script lang="ts">
  import { Search } from '@lucide/svelte';

  interface Props {
    id?: string;
    value: string;
    placeholder?: string;
    ariaLabel: string;
    className?: string;
  }

  let {
    id,
    value = $bindable(''),
    placeholder = 'Search...',
    ariaLabel,
    className = ''
  }: Props = $props();
</script>

<div class={`rx-search-wrap ${className}`.trim()}>
  <Search size={15} class="rx-search-icon" />
  <input
    {id}
    type="search"
    class="rx-search-input"
    bind:value
    {placeholder}
    aria-label={ariaLabel}
  />
</div>
