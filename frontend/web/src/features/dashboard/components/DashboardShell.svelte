<script lang="ts">
  import { onMount, type Component, type Snippet } from 'svelte';
  import { page } from '$app/state';
  import type { DashboardState } from '../../auth/logic/session';
  import ChangePasswordForm from '../../auth/ui/ChangePasswordForm.svelte';
  import {
    DASHBOARD_NAV_ITEMS,
    healthStatusText,
    type NavIconKey
  } from '../logic/shell';
  import { dashboardSession } from '../state/dashboard-session.svelte';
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

  const NAV_ICONS: Record<NavIconKey, Component> = {
    overview: LayoutDashboard,
    providers: Globe,
    keys: KeyRound,
    models: Cpu,
    'proxy-pools': Network,
    usage: Activity,
    settings: Settings,
    chat: MessageSquare
  };

  let { title, subtitle, children }: Props = $props();

  onMount(() => dashboardSession.mount());
</script>

<div class="rx-shell rx-dark-page">
  <aside class="rx-sidebar">
    <div class="rx-brand">
      <p class="rx-eyebrow">Routrix Gateway</p>
      <strong>Core Control</strong>
      <div class="rx-health">
        <span
          class="rx-dot"
          class:ok={dashboardSession.healthOk === true}
          class:down={dashboardSession.healthOk === false}
        ></span>
        <span>{healthStatusText(dashboardSession.healthOk)}</span>
      </div>
    </div>

    {#if !dashboardSession.mustChangePassword}
      <nav class="rx-nav" aria-label="Dashboard navigation">
        {#each DASHBOARD_NAV_ITEMS as item}
          {@const Icon = NAV_ICONS[item.iconKey]}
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
    {/if}

    <div class="rx-sidebar-foot">
      <button
        type="button"
        class="rx-btn secondary full"
        onclick={() => void dashboardSession.signOut()}
        disabled={dashboardSession.signingOut}
      >
        <LogOut size={15} />
        <span>Sign out</span>
      </button>
    </div>
  </aside>

  <main class="rx-main">
    <header class="rx-header">
      <div>
        <p class="rx-eyebrow">Production Management</p>
        <h1>{dashboardSession.mustChangePassword ? 'Change default password' : title}</h1>
        <p class="rx-subtitle">
          {dashboardSession.mustChangePassword
            ? 'Set a new password to continue to the dashboard.'
            : subtitle}
        </p>
      </div>
    </header>

    {#if dashboardSession.sessionState === 'checking'}
      <section class="rx-card" role="status" aria-live="polite">
        <p>Checking session…</p>
      </section>
    {:else if dashboardSession.mustChangePassword}
      <section class="rx-card" aria-labelledby="password-change-heading">
        <h2 id="password-change-heading">Change password</h2>
        <ChangePasswordForm onchanged={() => dashboardSession.markAuthenticated()} />
      </section>
    {:else if dashboardSession.sessionState === 'auth-unavailable'}
      <section class="rx-card rx-banner error" role="alert">
        <strong>Authentication unavailable.</strong> The local server is not configured.
      </section>
    {:else if dashboardSession.sessionState === 'authenticated' || dashboardSession.sessionState === 'submitting'}
      {@render children(dashboardSession.sessionState)}
    {/if}
  </main>
</div>
