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
      await fetch('/api/auth/session', {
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
      await fetch('/api/auth/login', {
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
    const response = await fetch('/api/auth/csrf', {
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

export async function authenticatedMutation(
  path: string,
  method: 'POST' | 'PUT',
  body?: unknown
): Promise<MutationResult> {
  try {
    const csrf = await csrfToken();
    if (csrf.status !== 'ok') return { kind: csrf.status };
    const response = await fetch(path, {
      method,
      credentials: 'same-origin',
      headers: {
        'content-type': 'application/json',
        'x-csrf-token': csrf.token
      },
      body: body === undefined ? undefined : JSON.stringify(body)
    });
    return { kind: 'response', response };
  } catch {
    return { kind: 'unavailable' };
  }
}

export async function logout(): Promise<AuthResult> {
  const result = await authenticatedMutation('/api/auth/logout', 'POST');
  if (result.kind !== 'response') return result.kind;
  if (result.response.status === 503) return 'unavailable';
  return 'denied';
}
