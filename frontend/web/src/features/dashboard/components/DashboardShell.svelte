<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { page } from '$app/state';
  import { endSession, requireSession, type DashboardState } from '../../auth/logic/session';
  import {
    Activity,
    Cpu,
    Globe,
    KeyRound,
    LayoutDashboard,
    LogOut,
    MessageSquare,
    Network,
    Settings
  } from '@lucide/svelte';
  import './DashboardShell.css';

  interface Props {
    title: string;
    subtitle: string;
    children: Snippet<[DashboardState]>;
  }

  let { title, subtitle, children }: Props = $props();
  let sessionState: DashboardState = $state('checking');
  let healthOk: boolean | null = $state(null);

  const navItems = [
    { href: '/dashboard', label: 'Overview', icon: LayoutDashboard },
    { href: '/dashboard/providers', label: 'Providers', icon: Globe },
    { href: '/dashboard/keys', label: 'API Keys', icon: KeyRound },
    { href: '/dashboard/models', label: 'Models & Combos', icon: Cpu },
    { href: '/dashboard/proxy-pools', label: 'Proxy Pools', icon: Network },
    { href: '/dashboard/usage', label: 'Usage', icon: Activity },
    { href: '/dashboard/settings', label: 'Settings', icon: Settings },
    { href: '/dashboard/chat', label: 'Local Chat', icon: MessageSquare }
  ];

  onMount(async () => {
    sessionState = await requireSession();
    try {
      const res = await fetch('/api/health', { cache: 'no-store' });
      healthOk = res.status === 204;
    } catch {
      healthOk = false;
    }
  });

  async function signOut() {
    sessionState = 'submitting';
    sessionState = await endSession();
  }
</script>

<div class="rx-shell rx-dark-page">
  <aside class="rx-sidebar" aria-label="Dashboard navigation">
    <div class="rx-brand">
      <p class="rx-eyebrow">Routrix Gateway</p>
      <strong>Core Control</strong>
      <div class="rx-health">
        <span class="rx-dot" class:ok={healthOk === true} class:down={healthOk === false}></span>
        <span>{healthOk === true ? 'API Healthy (204)' : healthOk === false ? 'Health Unreachable' : 'Checking…'}</span>
      </div>
    </div>

    <nav class="rx-nav">
      {#each navItems as item}
        {@const Icon = item.icon}
        <a
          href={item.href}
          class="rx-nav-link"
          class:active={page.url.pathname === item.href}
          aria-current={page.url.pathname === item.href ? 'page' : undefined}
        >
          <Icon size={16} />
          <span>{item.label}</span>
        </a>
      {/each}
    </nav>

    <div class="rx-sidebar-foot">
      <button type="button" class="rx-btn secondary full" onclick={signOut} disabled={sessionState === 'submitting'}>
        <LogOut size={15} />
        <span>Sign out</span>
      </button>
    </div>
  </aside>

  <main class="rx-main">
    <header class="rx-header">
      <div>
        <p class="rx-eyebrow">Production Management</p>
        <h1>{title}</h1>
        <p class="rx-subtitle">{subtitle}</p>
      </div>
    </header>

    {#if sessionState === 'checking'}
      <section class="rx-card" role="status" aria-live="polite">
        <p>Checking session…</p>
      </section>
    {:else if sessionState === 'auth-unavailable'}
      <section class="rx-card rx-banner error" role="alert">
        <strong>Authentication unavailable.</strong> The local server is not configured.
      </section>
    {:else if sessionState === 'authenticated' || sessionState === 'submitting'}
      {@render children(sessionState)}
    {/if}
  </main>
</div>
