<script lang="ts">
  import LoginForm from '../../../features/auth/ui/LoginForm.svelte';
  import './login.css';
</script>

<svelte:head>
  <title>Sign in | Routrix</title>
  <meta name="description" content="Sign in to the Routrix dashboard." />
</svelte:head>

<main class="login-shell rx-dark-page">
  <section class="login-card" aria-labelledby="login-title">
    <p class="eyebrow">Production dashboard</p>
    <h1 id="login-title">Sign in</h1>
    <p>Your session is held by a same-origin, HttpOnly cookie. Credentials are never shown after submission.</p>
    <LoginForm />
  </section>
</main>
