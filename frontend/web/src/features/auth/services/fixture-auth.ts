const FIXTURE_CREDENTIAL = 'routrix-e2e-synthetic-dashboard';

export async function fixtureChat(): Promise<'synthetic' | 'denied' | 'unavailable'> {
  try {
    const response = await fetch('/api/dashboard/chat/completions', {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        'x-routrix-dashboard-auth': FIXTURE_CREDENTIAL
      },
      body: JSON.stringify({ requireLogin: true, modelAlias: 'synthetic-e2e' })
    });
    if (response.status === 401) return 'denied';
    if (!response.ok) return 'unavailable';
    const body: unknown = await response.json();
    return typeof body === 'object' && body !== null && 'synthetic' in body && body.synthetic === true
      ? 'synthetic'
      : 'denied';
  } catch {
    return 'unavailable';
  }
}
