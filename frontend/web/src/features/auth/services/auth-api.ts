import { API_ROUTES, AUTH_HEADERS } from '../../../lib/routes';

export type AuthResult = 'authenticated' | 'denied' | 'unavailable';

export type MutationResult =
  | { kind: 'response'; response: Response }
  | { kind: 'denied' | 'unavailable' };

async function authState(response: Response): Promise<AuthResult> {
  if (response.ok) return 'authenticated';
  if (response.status === 503) return 'unavailable';
  return 'denied';
}

export async function getSession(): Promise<AuthResult> {
  try {
    return authState(
      await fetch(API_ROUTES.auth.session, {
        credentials: 'same-origin',
        cache: 'no-store'
      })
    );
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
  try {
    const csrf = await csrfToken();
    if (csrf.status !== 'ok') return { kind: csrf.status };
    const headers: Record<string, string> = {
      [AUTH_HEADERS.csrfToken]: csrf.token,
      ...extraHeaders
    };
    if (body !== undefined) {
      headers['content-type'] = 'application/json';
    }
    const response = await fetch(path, {
      method,
      credentials: 'same-origin',
      headers,
      body: body === undefined ? undefined : JSON.stringify(body)
    });
    return { kind: 'response', response };
  } catch {
    return { kind: 'unavailable' };
  }
}

export async function logout(): Promise<AuthResult> {
  const result = await authenticatedMutation(API_ROUTES.auth.logout, 'POST');
  if (result.kind !== 'response') return result.kind;
  if (result.response.status === 503) return 'unavailable';
  return 'denied';
}
