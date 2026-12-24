# Design

## Product
Routrix (`Routrix Gateway · Core Control`): local AI/LLM gateway with a SvelteKit dashboard (`frontend/web`) for providers, API keys/quotas, combos/aliases, proxy pools, usage, chat, settings, and encrypted SQLite backups.

## Audience
Self-hosted operators on `127.0.0.1:20127` using an `HttpOnly` cookie session to configure routing, security flags, and backups.

## Style
Dark control plane: `.rx-dark-page` sets `#08111f` with a top-left cyan glow, translucent navy cards, 1px borders, and `#78d4ff` accents using `--rx-*` vars (`app.css`), feature CSS (`DashboardShell.css`, `login.css`, `LoginForm.css`, `SettingsPage.css`), `RoutrixMark.svelte` (3-beam CNC `R` brand mark with `#ffffff` pillar/portal + `#78d4ff` routing switch and automatic `<=22px` small-size optical cut), and `@lucide/svelte` icons (`app.css` imports Tailwind v4; views use `.rx-*` and feature classes). Web icons (`favicon.ico`, `favicon.svg`, `apple-touch-icon.png`, `icon-192/512.png`, `maskable-512.png`, `site.webmanifest`) live in `frontend/web/static/` and brand masters (`*-dark.svg` / `*-light.svg` with `#0b74b8` light-mode cyan) live in `docs/assets/brand/`.

## Tokens
- Color (`app.css`): `--rx-warning: #f6c86b`, `--rx-warning-bg: rgba(113,81,20,0.26)`, `--rx-purple: #c49bff`, `--rx-teal: #5eead4`, `--rx-slate-bar: #6e88a6`, `--rx-model-0..5` (`#78d4ff`, `#c49bff`, `#7ce8b4`, `#f6c86b`, `#5eead4`, `#ff8f9c`); `--rx-bg: #08111f` (`rgba(58,135,173,0.24)` glow), `--rx-surface: rgba(12,26,45,0.94)` (sidebar `rgba(8,17,31,0.96)`), `--rx-surface-solid: #0c1a2d`, `--rx-surface-muted: #0a1728`, `--rx-input-bg: #07101d`; `--rx-border: #29415f`, `--rx-border-strong: #526b88`; `--rx-text: #e6edf6` (`#fff` headings, `#f5f9ff` inputs), `--rx-text-soft: #c8d7e8`, `--rx-text-muted: #b6c7db`; `--rx-accent: #78d4ff` / `--rx-accent-ink: #06111d`; `--rx-danger: #ff8f9c` / `--rx-danger-bg: rgba(127,29,46,0.28)` (`.rx-btn.danger` `rgba(153,27,48,0.75)` / `#ffdce0`); `--rx-success: #7ce8b4` / `--rx-success-bg: rgba(16,85,57,0.28)` (`#d6fbe8`).
- Type: `ui-sans-serif, system-ui, sans-serif`; mono `ui-monospace, SFMono-Regular, Menlo, monospace` (`.settings-modal-textarea` adds `Monaco, Consolas`). Login `h1` `clamp(2rem,8vw,3.25rem)`, Dashboard `h1` `clamp(1.6rem,3vw,2.25rem)`, brand `1.25rem`, `h2` `1.1rem`, body `0.9–0.92rem`, muted `0.88rem`, labels `0.85rem` (`700`), eyebrows/`th` `0.72–0.78rem` (`700`, uppercase, `0.05–0.12em` tracking), hints/badges `0.75–0.76rem`, buttons `800`. Line height: `1.6` (login `<p>`), `1.5` (`.settings-modal-textarea`).
- Spacing: `.rx-shell` `16rem minmax(0,1fr)` (`1fr` `<=860px` with sticky `3.5rem` `.rx-mobile-bar` and slide-over `.rx-sidebar` drawer `min(18.5rem,86vw)`), `.rx-sidebar` `1.5rem 1rem` (`gap: 1.5rem`), `.rx-main` `clamp(1.25rem,3vw,2.5rem)` (`gap: 1.5rem`); `.login-shell` `2rem`, `.login-card` `min(100%,38rem)` / `clamp(1.5rem,5vw,3rem)`; `.rx-card` `1.25rem`; `.settings-page` `gap: 1.5rem`, `.settings-form` `gap: 1rem` / `max-width: 34rem`, `.rx-field` `gap: 0.35rem`, `.rx-actions` `gap: 0.6–0.7rem`.
- Radius: `1rem` (login card), `0.85rem` (`.rx-card`), `0.75rem` (`.backup-location-box`), `0.7rem` (`.file-drop-picker`), `0.55rem` (`.rx-nav-link`, login controls), `0.5rem` (`.rx-field` controls, `.rx-btn`), `0.45rem` (`.rx-banner`, `.rx-icon-btn`), `0.35rem` (`.rx-badge`), `999px` (`.rx-dot`, `.rx-pill-toggle`).
- Motion: `120ms–200ms ease` transitions (including `200ms ease` drawer `transform`); `1.4s ease-in-out infinite` `chat-pulse` opacity. `DashboardShell.css` disables transitions under `@media (prefers-reduced-motion: reduce)`.

## Component rules
- **Shell (`DashboardShell`)**: `16rem` desktop sidebar (`.rx-brand-head` with `.rx-brand-mark` `RoutrixMark` + brand copy, `.rx-health` dot `.ok`/`.down`, `.rx-nav-link.active`, `.rx-btn.secondary.full` sign-out); at `<=860px` renders sticky `.rx-mobile-bar` (`.rx-mobile-mark` `RoutrixMark` + health dot + `Routrix Gateway`, `44px` menu toggle or `Sign out` during `mustChangePassword`) and off-canvas `.rx-sidebar` drawer closing on route change, backdrop click, or `Escape`. Main gates on `sessionState`.
- **Cards (`rx-card`)**: `--rx-surface`, `1px solid var(--rx-border)`, `0 1rem 3rem rgba(0,0,0,0.25)`. Settings cards use `.settings-card-header` (icon, `h2`, `.settings-subtitle`, `.security-flags`).
- **Forms & Buttons**: `.rx-field` stacks bold labels, `2.5rem` `--rx-input-bg` controls (`--rx-border-strong`), `.rx-field-hint`. `.rx-btn` (`2.45rem`, `.small` `2rem`, `800`) has primary (`--rx-accent`), `.secondary` (`--rx-border`), `.danger`, `.full`; disabled uses `opacity: 0.55; cursor: wait` (`0.6` login).
- **Feedback & Modals**: `StatusBanner` uses `.rx-banner` (`0.25rem` left border, `.error`/`.success`); `.rx-badge` uses `.ok`/`.off`/`.redacted`. `ModalDialog` uses `.rx-modal-backdrop` (`blur(4px)`) + `.rx-modal.rx-card` (`40rem`, `.lg` `46rem`, `56rem` for `.lg` with `.settings-modal-form`), closing on `Escape`/backdrop unless `busy`.
- **Auth (`/dashboard/login`)**: `.login-shell` (`100vh`), `.login-card` (`0 1.5rem 5rem rgba(0,0,0,0.35)`), `.login-brand` (`.login-brand-mark` `RoutrixMark` + `Routrix`), `.login-form` (`gap: 0.75rem`, `2.75rem` input/button), `.status` live region (`0.25rem` `--rx-accent` border).
- **Settings (`/dashboard/settings`)**: `.settings-page` stacks `StatusBanner`, `SettingsConfigCard` (`.settings-form`, `Advanced JSON` modal), `DatabaseRecoveryCard` (`.backup-location-box`, export/import modals with `.file-drop-picker`, `.summary-chips`).

## Don'ts
- Avoid light surfaces or colors outside `--rx-*` tokens.
- Never omit `disabled` busy locks or `role="status"` / `role="alert"` feedback.
- Never set `outline: none` without `:focus-visible` (none exist yet).
