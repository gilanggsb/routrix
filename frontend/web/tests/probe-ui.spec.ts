import { expect, test, type Page } from '@playwright/test';

async function mockProbeApis(page: Page) {
  let runStatus: 'running' | 'completed' = 'running';

  await page.route('**/api/**', async (route) => {
    const req = route.request();
    const url = new URL(req.url());
    const pathname = url.pathname;

    if (pathname === '/api/auth/session') {
      return route.fulfill({ json: { csrfToken: 'test-csrf', requireLogin: false } });
    }
    if (pathname === '/api/auth/csrf') {
      return route.fulfill({ json: { csrfToken: 'test-csrf' } });
    }
    if (pathname === '/api/settings/require-login') {
      return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
    }
    if (pathname === '/api/health') return route.fulfill({ status: 204 });

    if (pathname === '/api/probe/reference') {
      return route.fulfill({
        json: {
          enabled: true,
          dailyCheck: true,
          source: 'ikale',
          version: '8e451f3bc4b61389',
          builtAt: '2026-12-30T05:56:00Z',
          lastCheckedAt: '2026-12-31T00:00:00Z',
          lastError: null,
          running: false
        }
      });
    }

    if (pathname === '/api/probe/library') {
      return route.fulfill({
        json: {
          ready: true,
          version: '8e451f3b',
          models: [
            { id: 'gpt-4o', displayName: 'GPT-4o', family: 'gpt-4', familyName: 'GPT-4' },
            {
              id: 'claude-3-5-sonnet',
              displayName: 'Claude 3.5 Sonnet',
              family: 'claude-3.5',
              familyName: 'Claude 3.5'
            }
          ]
        }
      });
    }

    if (pathname === '/api/providers') {
      return route.fulfill({
        json: {
          connections: [
            {
              id: 'prov-openai',
              name: 'OpenAI Primary',
              provider: 'openai',
              authType: 'apikey',
              priority: 1,
              isActive: true,
              data: { prefix: 'openai', models: ['gpt-4o'] },
              createdAt: '2026-12-31T00:00:00Z',
              updatedAt: '2026-12-31T00:00:00Z'
            }
          ]
        }
      });
    }

    if (pathname === '/api/provider-nodes') {
      return route.fulfill({ json: { nodes: [] } });
    }

    if (pathname === '/api/combos') {
      return route.fulfill({
        json: { combos: [{ id: 'combo-1', name: 'fast-combo', models: ['openai/gpt-4o'] }] }
      });
    }

    if (pathname === '/api/models') {
      return route.fulfill({
        json: { aliases: {}, models: ['openai/gpt-4o'] }
      });
    }

    if (pathname === '/api/probe/custom/models' && req.method() === 'POST') {
      return route.fulfill({
        json: { models: [{ id: 'gpt-4o', ownedBy: 'openai' }] }
      });
    }

    if (pathname === '/api/probe/runs' && req.method() === 'POST') {
      runStatus = 'running';
      return route.fulfill({ status: 202, json: { id: 'probe-e2e-1' } });
    }

    if (pathname === '/api/probe/runs/probe-e2e-1' && req.method() === 'GET') {
      if (runStatus === 'running') {
        runStatus = 'completed';
        return route.fulfill({
          json: {
            id: 'probe-e2e-1',
            status: 'running',
            mode: 'provider',
            target: 'openai/gpt-4o',
            protocol: 'chat_completions',
            claim: 'gpt-4o',
            currentRound: 1,
            samples: [
              { index: 0, state: 'complete', parsedCount: 300, expectedCount: 300, error: null },
              { index: 1, state: 'streaming', parsedCount: 140, expectedCount: 300, error: null },
              { index: 2, state: 'waiting', parsedCount: 0, expectedCount: 300, error: null }
            ],
            rounds: [],
            verdict: null,
            referenceVersion: '8e451f3b',
            startedAt: '2026-12-31T00:00:00Z',
            finishedAt: null,
            error: null
          }
        });
      }
      return route.fulfill({
        json: {
          id: 'probe-e2e-1',
          status: 'completed',
          mode: 'provider',
          target: 'openai/gpt-4o',
          protocol: 'chat_completions',
          claim: 'gpt-4o',
          currentRound: 1,
          samples: [],
          rounds: [
            {
              round: 1,
              validSamples: 3,
              totalSamples: 3,
              error: null,
              analysis: {
                decision: 'scored',
                prediction: 'gpt-4o',
                predictionName: 'GPT-4o',
                familyPrediction: 'gpt-4',
                familyPredictionName: 'GPT-4',
                probability: 0.97,
                usedOutputs: 3,
                error: null,
                results: [
                  {
                    model: 'gpt-4o',
                    displayName: 'GPT-4o',
                    family: 'gpt-4',
                    familyName: 'GPT-4',
                    score: 1.0,
                    probability: 0.97
                  }
                ]
              }
            }
          ],
          verdict: {
            level: 'verified',
            confident: true,
            detectedModel: 'gpt-4o',
            detectedName: 'GPT-4o',
            detectedFamily: 'gpt-4',
            confidence: 0.97,
            reason: 'Detected model matches claimed identity.'
          },
          referenceVersion: '8e451f3b',
          startedAt: '2026-12-31T00:00:00Z',
          finishedAt: '2026-12-31T00:00:03Z',
          error: null
        }
      });
    }

    if (pathname === '/api/probe/history') {
      return route.fulfill({
        json: {
          items: [
            {
              id: 'probe-e2e-1',
              createdAt: '2026-12-31T00:00:00Z',
              mode: 'provider',
              target: 'openai/gpt-4o',
              protocol: 'chat_completions',
              claim: 'gpt-4o',
              verdict: 'verified',
              topModel: 'gpt-4o',
              confidence: 0.97,
              rounds: 1,
              validSamples: 3,
              referenceVersion: '8e451f3b',
              roundsDetail: null
            }
          ],
          total: 1,
          page: 1,
          pageSize: 10,
          totalPages: 1
        }
      });
    }

    if (pathname === '/api/settings') {
      return route.fulfill({
        json: {
          requireLogin: false,
          mitmSudoConfigured: false,
          probeModel: { enabled: true, dailyCheck: true, source: 'ikale', customSourceUrl: '', localDir: '' }
        }
      });
    }

    return route.fulfill({ json: {} });
  });
}

for (const width of [1440, 375]) {
  test(`probe page renders and runs probe cleanly at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await mockProbeApis(page);

    await page.goto('/dashboard/probe');
    await expect(page.getByTestId('probe-mode-provider')).toBeVisible();
    await expect(page.getByTestId('probe-start-btn')).toBeEnabled();

    await page.getByTestId('probe-start-btn').click();
    await expect(page.getByTestId('probe-result-card')).toBeVisible();
    await expect(page.getByText('Verified')).toBeVisible({ timeout: 5000 });

    await page.getByTestId('probe-tab-history').click();
    await expect(page.getByText('openai/gpt-4o')).toBeVisible();

    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth + 1
    );
    expect(overflow).toBe(false);
  });

  test(`probe 3-step form, closed settings, and Other API model loading at ${width}px`, async ({
    page
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await mockProbeApis(page);

    await page.goto('/dashboard/probe');

    await expect(page.getByRole('heading', { name: 'What do you want to check?' })).toBeVisible();
    await expect(page.getByRole('heading', { name: 'Pick the model' })).toBeVisible();
    await expect(page.getByRole('heading', { name: 'Run the check' })).toBeVisible();

    await expect(page.getByTestId('probe-settings-toggle')).toHaveAttribute(
      'aria-expanded',
      'false'
    );
    await expect(page.getByTestId('probe-advanced-settings')).toHaveCount(0);

    await page.getByTestId('probe-mode-custom').click();
    const loadBtn = page.getByTestId('probe-custom-load-btn');
    await expect(loadBtn).toBeDisabled();
    await expect(page.locator('#probe-custom-model-select')).toBeDisabled();

    await page.locator('#probe-custom-url').fill('https://api.example.com/v1');
    await page.locator('#probe-custom-key').fill('sk-test-key');
    await expect(loadBtn).toBeEnabled();

    await loadBtn.click();
    await expect(page.locator('#probe-custom-model-select')).toBeEnabled();
    await expect(page.locator('#probe-custom-model-select')).toContainText('gpt-4o');
    await expect(loadBtn).toHaveAttribute('aria-label', 'Reload models');

    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth + 1
    );
    expect(overflow).toBe(false);
  });
}
