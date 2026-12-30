<script lang="ts">
  interface Props {
    size?: number;
    variant?: 'color' | 'mono';
    small?: boolean;
    title?: string;
    class?: string;
  }

  let {
    size = 24,
    variant = 'color',
    small = undefined,
    title = undefined,
    class: className = ''
  }: Props = $props();

  let useSmallCut = $derived(small ?? size <= 22);
  let primaryFill = $derived(variant === 'mono' ? 'currentColor' : '#ffffff');
  let accentFill = $derived(variant === 'mono' ? 'currentColor' : '#78d4ff');
</script>

<svg
  xmlns="http://www.w3.org/2000/svg"
  viewBox="0 0 256 256"
  width={size}
  height={size}
  class={className || undefined}
  role={title ? 'img' : undefined}
  aria-label={title}
  aria-hidden={title ? undefined : 'true'}
  focusable="false"
>
  {#if title}
    <title>{title}</title>
  {/if}
  {#if useSmallCut}
    <path fill={primaryFill} d="M 30 20 H 78 V 236 H 30 Z" />
    <path
      fill={primaryFill}
      d="M 102 74 V 20 H 184 L 226 62 V 86 L 178 134 L 148 104 L 178 74 L 166 62 H 114 Z"
    />
    <path
      fill={accentFill}
      d="M 102 148 L 124 126 H 136 L 226 216 V 236 H 184 L 122 174 H 102 Z"
    />
  {:else}
    <path fill={primaryFill} d="M 37 26 H 81 V 230 H 37 Z" />
    <path
      fill={primaryFill}
      d="M 99 86 V 26 H 179 L 219 66 V 92 L 173 138 L 145 110 L 175 80 L 161 66 H 119 Z"
    />
    <path
      fill={accentFill}
      d="M 99 152 L 123 128 H 137 L 219 210 V 230 H 179 L 121 172 H 99 Z"
    />
  {/if}
</svg>
