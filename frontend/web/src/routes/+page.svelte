<script lang="ts">
  import { ArrowRight } from '@lucide/svelte';
  import RoutrixMark from '../lib/components/RoutrixMark.svelte';
  import { APP_ROUTES } from '../lib/routes';
  import RouteDiagram from './RouteDiagram.svelte';
  import './home.css';

  const MODULE_LINKS = [
    { href: APP_ROUTES.providers, label: 'Providers' },
    { href: APP_ROUTES.keys, label: 'API Keys' },
    { href: APP_ROUTES.models, label: 'Combos & Aliases' },
    { href: APP_ROUTES.usage, label: 'Usage' },
    { href: APP_ROUTES.playground, label: 'Local Chat' }
  ] as const;
</script>

<svelte:head>
  <title>Routrix</title>
  <meta
    name="description"
    content="Routrix local AI model gateway with OpenAI, Anthropic, and Responses API compatibility."
  />
</svelte:head>

<div class="home-shell rx-dark-page">
  <div class="home-frame">
    <header class="home-topbar">
      <div class="home-brand">
        <span class="home-brand-mark" aria-hidden="true">
          <RoutrixMark size={20} />
        </span>
        <span class="home-brand-name">Routrix</span>
      </div>

      <span class="home-top-pill">OpenAI, Anthropic &amp; Responses</span>
    </header>

    <main class="home-stage">
      <section class="home-editorial" aria-labelledby="home-title">
        <p class="home-eyebrow">Local AI Model Router</p>
        <h1 id="home-title">Routrix</h1>
        <p class="home-lead">One local gateway for every model provider.</p>
        <p class="home-subtitle">
          Route OpenAI, Anthropic, and Responses traffic through a single self-hosted control
          plane with model aliases, failover combos, proxy pools, and per-key token quotas.
        </p>

        <div class="home-actions">
          <a class="rx-btn" href={APP_ROUTES.dashboard}>
            <span>Get Started</span>
            <ArrowRight size={16} />
          </a>
        </div>

        <nav class="home-module-strip" aria-label="Dashboard modules">
          {#each MODULE_LINKS as item (item.href)}
            <a class="home-module-link" href={item.href}>{item.label}</a>
          {/each}
        </nav>
      </section>

      <RouteDiagram />
    </main>
  </div>
</div>
