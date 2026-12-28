<script lang="ts">
  import type { Component, Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';
  import { LoaderCircle } from '@lucide/svelte';

  interface Props extends Omit<HTMLButtonAttributes, 'children' | 'class'> {
    loading?: boolean;
    loadingLabel?: string;
    variant?: 'primary' | 'secondary' | 'danger' | 'ghost';
    size?: 'sm' | 'md';
    icon?: Component<{ size?: number | string; class?: string }>;
    iconOnly?: boolean;
    /** Drops the rx-btn base class. For buttons that carry their own styling class. */
    unstyled?: boolean;
    /** Required with `iconOnly`. Used for aria-label and tooltip. */
    label?: string;
    class?: string;
    children?: Snippet;
  }

  let {
    loading = false,
    loadingLabel,
    disabled = false,
    variant = 'primary',
    size = 'md',
    icon,
    iconOnly = false,
    unstyled = false,
    label,
    type = 'button',
    onclick,
    class: className = '',
    children,
    ...rest
  }: Props = $props();

  const Icon = $derived(icon);
  const iconSize = $derived(size === 'sm' ? 14 : 16);
</script>

<button
  {...rest}
  {type}
  class={[
    !unstyled && (iconOnly ? 'rx-icon-btn' : 'rx-btn'),
    !unstyled && !iconOnly && variant !== 'primary' && variant,
    size === 'sm' && 'small',
    className
  ]}
  disabled={disabled || loading}
  aria-busy={loading || undefined}
  aria-label={label ?? rest['aria-label']}
  title={label ?? rest.title}
  {onclick}
>
  {#if loading}
    <LoaderCircle size={iconSize} class="rx-spin" aria-hidden="true" />
  {:else if Icon}
    <Icon size={iconSize} />
  {/if}
  {#if !iconOnly}
    {#if loading && loadingLabel}
      <span>{loadingLabel}</span>
    {:else}
      {@render children?.()}
    {/if}
  {/if}
</button>
