<script lang="ts">
  import LoginForm from '../../../features/auth/ui/LoginForm.svelte';
</script>

<svelte:head>
  <title>Sign in | Routrix</title>
  <meta name="description" content="Sign in to the Routrix dashboard." />
</svelte:head>

<main class="login-shell">
  <section class="login-card" aria-labelledby="login-title">
    <p class="eyebrow">Production dashboard</p>
    <h1 id="login-title">Sign in</h1>
    <p>Your session is held by a same-origin, HttpOnly cookie. Credentials are never shown after submission.</p>
    <LoginForm />
  </section>
</main>

<style>
  :global(body) {
    margin: 0;
    min-width: 320px;
    min-height: 100vh;
    color: #e6edf6;
    background: radial-gradient(circle at top left, rgba(58, 135, 173, 0.24), transparent 35rem), #08111f;
    font-family: ui-sans-serif, system-ui, sans-serif;
  }

  .login-shell { min-height: 100vh; display: grid; place-items: center; padding: 2rem; }
  .login-card { width: min(100%, 38rem); padding: clamp(1.5rem, 5vw, 3rem); border: 1px solid #29415f; border-radius: 1rem; background: rgba(12, 26, 45, 0.94); box-shadow: 0 1.5rem 5rem rgba(0, 0, 0, 0.35); }
  .eyebrow { margin: 0 0 0.5rem; color: #78d4ff; font-size: 0.78rem; font-weight: 700; letter-spacing: 0.12em; text-transform: uppercase; }
  h1 { margin: 0; font-size: clamp(2rem, 8vw, 3.25rem); }
  p { color: #b6c7db; line-height: 1.6; }
</style>
