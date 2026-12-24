<script lang="ts">
  import LoginForm from '../../../features/auth/ui/LoginForm.svelte';
  import RoutrixMark from '../../../lib/components/RoutrixMark.svelte';
  import './login.css';
</script>

<svelte:head>
  <title>Sign in | Routrix</title>
  <meta name="description" content="Sign in to the Routrix dashboard." />
</svelte:head>

<main class="login-shell rx-dark-page">
  <section class="login-card" aria-labelledby="login-title">
    <div class="login-brand">
      <span class="login-brand-mark" aria-hidden="true">
        <RoutrixMark size={22} />
      </span>
      <span class="login-brand-name">Routrix</span>
    </div>
    <p class="eyebrow">Production dashboard</p>
    <h1 id="login-title">Sign in</h1>
    <p>Your session is held by a same-origin, HttpOnly cookie. Credentials are never shown after submission.</p>
    <LoginForm />
  </section>
</main>
