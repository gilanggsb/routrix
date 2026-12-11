import { API_ROUTES, APP_ROUTES, AUTH_HEADERS } from '../../../lib/routes.ts';

export type AuthResult = 'authenticated' | 'denied' | 'unavailable';

export type MutationResult =
  | { kind: 'response'; response: Response }
  | { kind: 'denied' | 'unavailable' };

let refreshInFlight: Promise<AuthResult> | null = null;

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
      return { kind: 'response', response: retryResponse };
    }
    return { kind: 'response', response };
  } catch {
    return { kind: 'unavailable' };
  }
}

export async function authenticatedMutation(
  path: string,
  method: 'POST' | 'PUT' | 'PATCH' | 'DELETE',
  body?: unknown,
  extraHeaders?: Record<string, string>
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
      body: body === undefined ? undefined : JSON.stringify(body)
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
        return { kind: 'response', response: await sendWithCsrf(retryCsrf.token) };
      }
    }
    return { kind: 'response', response };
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
  if (result.kind !== 'response') return result.kind;
  if (result.response.status === 503) return 'unavailable';
  return 'denied';
}
