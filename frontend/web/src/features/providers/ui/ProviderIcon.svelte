<script lang="ts">
  import { getProviderIconSrc, markProviderIconMissing } from '../logic/provider-icon';

  interface Props {
    providerId: string;
    alt: string;
    shortCode: string;
    color?: string;
    size?: 'md' | 'lg';
    custom?: boolean;
  }

  let {
    providerId,
    alt,
    shortCode,
    color = '',
    size = 'md',
    custom = false
  }: Props = $props();

  let errored = $state(false);

  $effect(() => {
    void providerId;
    errored = false;
  });

  let src = $derived(getProviderIconSrc(providerId));
  let imgPx = $derived(size === 'lg' ? 30 : 24);
  let validColor = $derived(color && /^#[0-9a-f]{6}$/i.test(color) ? color : '');
  let tintBg = $derived(validColor ? `${validColor}1f` : undefined);
  let tintBorder = $derived(validColor ? `${validColor}4d` : undefined);

  function handleError() {
    markProviderIconMissing(providerId);
    errored = true;
  }
</script>

<span
  class="provider-avatar"
  class:lg={size === 'lg'}
  class:custom
  class:has-logo={Boolean(src && !errored)}
  style:background={tintBg}
  style:border-color={tintBorder}
>
  {#if src && !errored}
    <img
      {src}
      {alt}
      width={imgPx}
      height={imgPx}
      class="provider-avatar-img"
      loading="lazy"
      decoding="async"
      onerror={handleError}
    />
  {:else}
    {shortCode}
  {/if}
</span>
