<script lang="ts">
  import Button from './Button.svelte';
  import { onMount, tick, type Component, type Snippet } from 'svelte';
  import { page } from '$app/state';
  import type { DashboardState } from '../../auth/logic/session';
  import ChangePasswordForm from '../../auth/ui/ChangePasswordForm.svelte';
  import {
    DASHBOARD_NAV_ITEMS,
    healthStatusText,
    type NavIconKey
  } from '../logic/shell';
  import { dashboardSession } from '../state/dashboard-session.svelte';
  import RoutrixMark from '../../../lib/components/RoutrixMark.svelte';
  import {
    Activity,
    Cpu,
    FlaskConical,
    Globe,
    KeyRound,
    LayoutDashboard,
    LogOut,
    Menu,
    Radar,
    MessageSquare,
    Network,
    Settings,
    ShieldAlert,
    SquareTerminal,
    X
  } from '@lucide/svelte';
  import './DashboardShell.css';

  interface Props {
    title: string;
    subtitle: string;
    /** Buttons at the right of the page header. */
    headerActions?: Snippet;
    children: Snippet<[DashboardState]>;
  }

  const NAV_ICONS: Record<NavIconKey, Component> = {
    overview: LayoutDashboard,
    providers: Globe,
    keys: KeyRound,
    models: Cpu,
    'proxy-pools': Network,
    usage: Activity,
    privacy: ShieldAlert,
    'console-log': SquareTerminal,
    'live-monitoring': Radar,
    probe: FlaskConical,
    settings: Settings,
    chat: MessageSquare
  };

  let { title, subtitle, headerActions, children }: Props = $props();
  let isMobile = $state(false);
  let mobileNavOpen = $state(false);
  let drawerHiddenOnMobile = $derived.by(
    () => isMobile && (!mobileNavOpen || dashboardSession.mustChangePassword)
  );
  let visibleNavItems = $derived(
    DASHBOARD_NAV_ITEMS.filter((item) => item.iconKey !== 'probe' || dashboardSession.probeEnabled)
  );

  onMount(() => {
    const unmountSession = dashboardSession.mount();
    const mediaQuery = window.matchMedia('(max-width: 860px)');
    const syncViewport = () => {
      isMobile = mediaQuery.matches;
      if (!mediaQuery.matches) mobileNavOpen = false;
    };
    syncViewport();
    mediaQuery.addEventListener('change', syncViewport);
    return () => {
      mediaQuery.removeEventListener('change', syncViewport);
      unmountSession();
    };
  });

  // Close mobile drawer automatically after navigating or when password change is forced.
  $effect(() => {
    void page.url.pathname;
    if (dashboardSession.mustChangePassword || page.url.pathname) {
      mobileNavOpen = false;
    }
  });

  // Lock background scroll while the mobile navigation drawer is open.
  $effect(() => {
    if (!isMobile || !mobileNavOpen || dashboardSession.mustChangePassword) return;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = previousOverflow;
    };
  });

  async function openMobileNav() {
    if (dashboardSession.mustChangePassword) return;
    mobileNavOpen = true;
    await tick();
    document.getElementById('rx-drawer-close')?.focus();
  }

  function closeMobileNav(restoreFocus = true) {
    mobileNavOpen = false;
    if (restoreFocus) {
      queueMicrotask(() => document.getElementById('rx-mobile-menu')?.focus());
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (isMobile && mobileNavOpen && event.key === 'Escape') {
      event.preventDefault();
      closeMobileNav(true);
    }
  }

  function handleSignOut() {
    mobileNavOpen = false;
    void dashboardSession.signOut();
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="rx-shell rx-drawer-shell rx-dark-page">
  <header class="rx-mobile-bar">
    <div class="rx-mobile-brand">
      <span class="rx-mobile-mark" aria-hidden="true">
        <RoutrixMark size={18} />
      </span>
      <span
        class="rx-dot"
        class:ok={dashboardSession.healthOk === true}
        class:down={dashboardSession.healthOk === false}
        role="img"
        aria-label={healthStatusText(dashboardSession.healthOk)}
      ></span>
      <strong class="rx-mobile-title">Routrix Gateway</strong>
    </div>

    {#if dashboardSession.mustChangePassword}
      <Button
        type="button"
        variant="secondary" size="sm" class="rx-mobile-signout"
        onclick={handleSignOut}
        disabled={dashboardSession.signingOut}
      >
        <LogOut size={15} aria-hidden="true" />
        <span>Sign out</span>
      </Button>
    {:else}
      <Button
        unstyled
        id="rx-mobile-menu"
        type="button"
        class="rx-icon-btn rx-mobile-menu-btn"
        aria-label="Navigation menu"
        aria-expanded={mobileNavOpen}
        aria-controls="rx-dashboard-sidebar"
        onclick={() => (mobileNavOpen ? closeMobileNav(true) : openMobileNav())}
      >
        <Menu size={20} aria-hidden="true" />
      </Button>
    {/if}
  </header>

  {#if isMobile && mobileNavOpen && !dashboardSession.mustChangePassword}
    <div class="rx-drawer-backdrop" role="presentation" onclick={() => closeMobileNav(true)}></div>
  {/if}

  <aside
    id="rx-dashboard-sidebar"
    class="rx-sidebar"
    class:is-open={isMobile && mobileNavOpen && !dashboardSession.mustChangePassword}
    aria-hidden={drawerHiddenOnMobile ? 'true' : undefined}
    inert={drawerHiddenOnMobile || undefined}
  >
    <div class="rx-sidebar-head">
      <div class="rx-brand">
        <div class="rx-brand-head">
          <span class="rx-brand-mark" aria-hidden="true">
            <RoutrixMark size={22} />
          </span>
          <div class="rx-brand-copy">
            <p class="rx-eyebrow">Routrix Gateway</p>
            <strong>Core Control</strong>
          </div>
        </div>
        <div class="rx-health">
          <span
            class="rx-dot"
            class:ok={dashboardSession.healthOk === true}
            class:down={dashboardSession.healthOk === false}
          ></span>
          <span>{healthStatusText(dashboardSession.healthOk)}</span>
        </div>
      </div>

      {#if isMobile}
        <Button
          unstyled
          id="rx-drawer-close"
          type="button"
          class="rx-icon-btn rx-drawer-close"
          aria-label="Close menu"
          onclick={() => closeMobileNav(true)}
        >
          <X size={18} aria-hidden="true" />
        </Button>
      {/if}
    </div>

    {#if !dashboardSession.mustChangePassword}
      <nav class="rx-nav" aria-label="Dashboard navigation">
        {#each visibleNavItems as item}
          {@const Icon = NAV_ICONS[item.iconKey]}
          <a
            href={item.href}
            class="rx-nav-link"
            class:active={page.url.pathname === item.href}
            aria-current={page.url.pathname === item.href ? 'page' : undefined}
            onclick={() => {
              mobileNavOpen = false;
            }}
          >
            <Icon size={16} aria-hidden="true" />
            <span>{item.label}</span>
          </a>
        {/each}
      </nav>
    {/if}

    <div class="rx-sidebar-foot">
      <Button
        type="button"
        variant="secondary" class="full"
        onclick={handleSignOut}
        disabled={dashboardSession.signingOut}
      >
        <LogOut size={15} aria-hidden="true" />
        <span>Sign out</span>
      </Button>
    </div>
  </aside>

  <main class="rx-main">
    <header class="rx-header">
      <div>
        <p class="rx-eyebrow">Production Management</p>
        <h1>{dashboardSession.mustChangePassword ? 'Set a new password' : title}</h1>
        <p class="rx-subtitle">
          {dashboardSession.mustChangePassword
            ? 'Set a new password to continue to the dashboard.'
            : subtitle}
        </p>
      </div>
      {#if headerActions && !dashboardSession.mustChangePassword}
        <div class="rx-header-actions">{@render headerActions()}</div>
      {/if}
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
