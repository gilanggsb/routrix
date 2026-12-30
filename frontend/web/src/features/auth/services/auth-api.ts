import { API_ROUTES, APP_ROUTES, AUTH_HEADERS } from '../../../lib/routes.ts';

export type AuthResult = 'authenticated' | 'denied' | 'unavailable';

export type MutationResult =
  | { kind: 'response'; response: Response }
  | { kind: 'denied' | 'unavailable' | 'password-change-required' };

export type ChangePasswordResult = { ok: true } | { ok: false; error: string };

let refreshInFlight: Promise<AuthResult> | null = null;
const passwordChangeListeners = new Set<() => void>();

/** Subscribe to the server demanding a password change. Returns the unsubscribe function. */
export function onPasswordChangeRequired(listener: () => void): () => void {
  passwordChangeListeners.add(listener);
  return () => {
    passwordChangeListeners.delete(listener);
  };
}

async function errorCode(response: Response): Promise<string> {
  try {
    const body: unknown = await response.clone().json();
    if (typeof body === 'object' && body !== null && 'error' in body && typeof body.error === 'string') {
      return body.error;
    }
  } catch {
    // Not a JSON error body.
  }
  return '';
}

async function toMutationResult(response: Response): Promise<MutationResult> {
  if (response.status === 403 && (await errorCode(response)) === 'password_change_required') {
    for (const listener of passwordChangeListeners) listener();
    return { kind: 'password-change-required' };
  }
  return { kind: 'response', response };
}

async function authState(response: Response): Promise<AuthResult> {
  if (response.ok) return 'authenticated';
  if (response.status === 503) return 'unavailable';
  return 'denied';
}

export async function refreshSession(fetchFn: typeof fetch = fetch): Promise<AuthResult> {
  if (refreshInFlight !== null) {
    return refreshInFlight;
  }
  refreshInFlight = (async () => {
    try {
      return await authState(
        await fetchFn(API_ROUTES.auth.refresh, {
          method: 'POST',
          credentials: 'same-origin',
          cache: 'no-store'
        })
      );
    } catch {
      return 'unavailable';
    } finally {
      refreshInFlight = null;
    }
  })();
  return refreshInFlight;
}

export async function getSession(): Promise<AuthResult> {
  try {
    const result = await authState(
      await fetch(API_ROUTES.auth.session, {
        credentials: 'same-origin',
        cache: 'no-store'
      })
    );
    if (result === 'denied') {
      return await refreshSession();
    }
    return result;
  } catch {
    return 'unavailable';
  }
}

export async function login(password: string): Promise<AuthResult> {
  try {
    return authState(
      await fetch(API_ROUTES.auth.login, {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ password })
      })
    );
  } catch {
    return 'unavailable';
  }
}

async function csrfToken(): Promise<{ status: 'ok'; token: string } | { status: 'denied' | 'unavailable' }> {
  try {
    const response = await fetch(API_ROUTES.auth.csrf, {
      credentials: 'same-origin',
      cache: 'no-store'
    });
    if (response.status === 503) return { status: 'unavailable' };
    if (!response.ok) return { status: 'denied' };
    const body: unknown = await response.json();
    if (
      typeof body !== 'object' ||
      body === null ||
      !('csrfToken' in body) ||
      typeof body.csrfToken !== 'string'
    ) {
      return { status: 'denied' };
    }
    return { status: 'ok', token: body.csrfToken };
  } catch {
    return { status: 'unavailable' };
  }
}

export async function authenticatedGet(
  path: string,
  extraHeaders?: Record<string, string>
): Promise<MutationResult> {
  try {
    const response = await fetch(path, {
      method: 'GET',
      credentials: 'same-origin',
      cache: 'no-store',
      headers: extraHeaders
    });
    if (response.status === 503) return { kind: 'unavailable' };
    if (response.status === 401 && (await refreshSession()) === 'authenticated') {
      const retryResponse = await fetch(path, {
        method: 'GET',
        credentials: 'same-origin',
        cache: 'no-store',
        headers: extraHeaders
      });
      if (retryResponse.status === 503) return { kind: 'unavailable' };
      return await toMutationResult(retryResponse);
    }
    return await toMutationResult(response);
  } catch {
    return { kind: 'unavailable' };
  }
}

export async function authenticatedMutation(
  path: string,
  method: 'POST' | 'PUT' | 'PATCH' | 'DELETE',
  body?: unknown,
  extraHeaders?: Record<string, string>,
  signal?: AbortSignal
): Promise<MutationResult> {
  const sendWithCsrf = async (token: string): Promise<Response> => {
    const headers: Record<string, string> = {
      [AUTH_HEADERS.csrfToken]: token,
      ...extraHeaders
    };
    if (body !== undefined) {
      headers['content-type'] = 'application/json';
    }
    return fetch(path, {
      method,
      credentials: 'same-origin',
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal
    });
  };

  try {
    let csrf = await csrfToken();
    if (csrf.status === 'denied') {
      const refreshed = await refreshSession();
      if (refreshed !== 'authenticated') {
        return { kind: refreshed };
      }
      csrf = await csrfToken();
    }
    if (csrf.status !== 'ok') return { kind: csrf.status };

    const response = await sendWithCsrf(csrf.token);
    if (response.status === 401 && (await refreshSession()) === 'authenticated') {
      const retryCsrf = await csrfToken();
      if (retryCsrf.status === 'ok') {
        return await toMutationResult(await sendWithCsrf(retryCsrf.token));
      }
    }
    return await toMutationResult(response);
  } catch {
    return { kind: 'unavailable' };
  }
}

function defaultLoginRedirect(url: string): void {
  if (typeof window !== 'undefined') {
    window.location.replace(url);
  }
}

/**
 * Confirm whether an auth/401 failure reflects an expired local session before redirecting.
 * Redirects only when `checkSession()` returns `'denied'`.
 */
export async function confirmSessionDenied(
  checkSession: () => Promise<AuthResult> = getSession,
  onRedirect: (url: string) => void = defaultLoginRedirect,
  loginPath = APP_ROUTES.login
): Promise<boolean> {
  if ((await checkSession()) === 'denied') {
    onRedirect(loginPath);
    return true;
  }
  return false;
}

export async function logout(): Promise<AuthResult> {
  const result = await authenticatedMutation(API_ROUTES.auth.logout, 'POST');
  // Logout is exempt from the password gate; treat that state as signed out.
  if (result.kind === 'password-change-required') return 'denied';
  if (result.kind !== 'response') return result.kind;
  if (result.response.status === 503) return 'unavailable';
  return 'denied';
}

/** Whether the server still runs on the default password. False when it cannot be read. */
export async function fetchDefaultPassword(): Promise<boolean> {
  try {
    const response = await fetch(API_ROUTES.settingsRequireLogin, {
      credentials: 'same-origin',
      cache: 'no-store'
    });
    if (!response.ok) return false;
    const body: unknown = await response.json();
    return (
      typeof body === 'object' &&
      body !== null &&
      'defaultPassword' in body &&
      body.defaultPassword === true
    );
  } catch {
    return false;
  }
}

/**
 * Change the dashboard password. The POST is never retried: a 401 also means a wrong
 * current password, and a retry would count twice against the login limiter.
 */
export async function changePassword(
  currentPassword: string,
  newPassword: string,
  redirect: (url: string) => void = defaultLoginRedirect
): Promise<ChangePasswordResult> {
  const expired = 'Session expired. Please sign in again.';
  try {
    let csrf = await csrfToken();
    if (csrf.status === 'denied' && (await refreshSession()) === 'authenticated') {
      csrf = await csrfToken();
    }
    if (csrf.status !== 'ok') {
      if (csrf.status === 'denied' && (await confirmSessionDenied(getSession, redirect))) {
        return { ok: false, error: expired };
      }
      return { ok: false, error: 'Server is unavailable.' };
    }

    const response = await fetch(API_ROUTES.auth.password, {
      method: 'POST',
      credentials: 'same-origin',
      headers: { [AUTH_HEADERS.csrfToken]: csrf.token, 'content-type': 'application/json' },
      body: JSON.stringify({ currentPassword, newPassword })
    });
    if (response.ok) return { ok: true };
    switch (response.status) {
      case 400:
        return {
          ok: false,
          error:
            'New password was rejected. Use 8 to 4096 bytes. Do not reuse the current or a default password.'
        };
      case 401:
        if (await confirmSessionDenied(getSession, redirect)) return { ok: false, error: expired };
        return { ok: false, error: 'Current password is incorrect.' };
      case 413:
        return { ok: false, error: 'Request is too large. Use shorter passwords.' };
      case 429:
        return { ok: false, error: 'Too many attempts. Wait a while, then try again.' };
      case 503:
        return { ok: false, error: 'Server is unavailable.' };
      default:
        return { ok: false, error: `Password change failed with status ${response.status}.` };
    }
  } catch {
    return { ok: false, error: 'Server is unavailable.' };
  }
}
