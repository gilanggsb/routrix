import { expect, test, type Page } from '@playwright/test';

async function mockProbeApis(
  page: Page,
  options?: {
    onPostRun?: (count: number) => 'ok' | 'conflict';
  }
) {
  let runStatus: 'running' | 'completed' = 'running';
  let postCount = 0;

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
      postCount += 1;
      const mode = options?.onPostRun?.(postCount) ?? 'ok';
      if (mode === 'conflict') {
        return route.fulfill({
          status: 409,
          json: { error: 'Another probe is already running.', activeRunId: 'probe-other-1' }
        });
      }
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

  test(`probe result replaces form, Probe Another restores form, Re-run posts again and handles 409 at ${width}px`, async ({
    page
  }) => {
    let postRequests = 0;
    await page.setViewportSize({ width, height: 900 });
    await mockProbeApis(page, {
      onPostRun: (count) => {
        postRequests = count;
        return count === 3 ? 'conflict' : 'ok';
      }
    });

    await page.goto('/dashboard/probe');
    await expect(page.getByTestId('probe-setup-card')).toBeVisible();

    // 1st run: form disappears and Verified result is shown
    await page.getByTestId('probe-start-btn').click();
    await expect(page.getByText('Verified')).toBeVisible({ timeout: 5000 });
    await expect(page.getByTestId('probe-setup-card')).toHaveCount(0);
    expect(postRequests).toBe(1);

    // Re-run sends a second POST and shows Verified again
    const rerunCompleted = page.waitForResponse(
      async (res) =>
        res.url().includes('/api/probe/runs/probe-e2e-1') &&
        res.request().method() === 'GET' &&
        (await res.json().catch(() => null))?.status === 'completed'
    );
    await page.getByTestId('probe-rerun-btn').click();
    await expect.poll(() => postRequests).toBe(2);
    await rerunCompleted;
    await expect(page.getByText('Verified')).toBeVisible({ timeout: 5000 });

    // 3rd POST (via Re-run) returns 409: keeps old result and shows banner
    const conflictPost = page.waitForResponse(
      (res) =>
        res.url().endsWith('/api/probe/runs') &&
        res.request().method() === 'POST' &&
        res.status() === 409
    );
    await page.getByTestId('probe-rerun-btn').click();
    await conflictPost;
    await expect(page.getByTestId('probe-rerun-error')).toBeVisible();
    await expect(page.getByText('Verified')).toBeVisible();
    expect(postRequests).toBe(3);

    // Probe Another brings the form back
    await page.getByTestId('probe-another-btn').click();
    await expect(page.getByTestId('probe-setup-card')).toBeVisible();
    await expect(page.getByTestId('probe-result-card')).toHaveCount(0);

    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth + 1
    );
    expect(overflow).toBe(false);
  });
}

test('probe result shows no percentage for a round without a probability', async ({ page }) => {
  await mockProbeApis(page);
  await page.route('**/api/probe/runs/probe-e2e-1', (route) =>
    route.fulfill({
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
            validSamples: 2,
            totalSamples: 3,
            error: null,
            analysis: {
              decision: 'partial',
              prediction: 'gpt-4o',
              probability: null,
              results: [{ model: 'gpt-4o', score: 1.0, probability: null }]
            }
          }
        ],
        verdict: { level: 'inconclusive', confident: false, reason: 'Not enough evidence.' },
        startedAt: '2026-12-31T00:00:00Z',
        finishedAt: '2026-12-31T00:00:03Z',
        error: null
      }
    })
  );

  await page.goto('/dashboard/probe');
  await page.getByTestId('probe-start-btn').click();

  const result = page.getByTestId('probe-result-card');
  const round1 = result.getByTestId('probe-round-1');
  await expect(round1).toHaveAttribute('open', '');
  await expect(round1.locator('summary')).toContainText('Round 1');
  await expect(round1.locator('summary')).toContainText('gpt-4o');
  await expect(round1.locator('summary')).toContainText('No %');
  await expect(result.getByRole('listitem').filter({ hasText: 'gpt-4o' })).toBeVisible();
  await expect(result.getByText('Not enough valid answers in this round')).toBeVisible();
  await expect(result.locator('.probe-rank-pct')).toHaveCount(0);
  await expect(result.locator('.probe-rank-bar')).toHaveCount(0);
});

test('probe result shows accordion per round with only the last round open', async ({ page }) => {
  await mockProbeApis(page);
  await page.route('**/api/probe/runs/probe-e2e-1', (route) =>
    route.fulfill({
      json: {
        id: 'probe-e2e-1',
        status: 'completed',
        mode: 'provider',
        target: 'openai/gpt-4o',
        protocol: 'chat_completions',
        claim: 'glm-5.3-flash',
        currentRound: 3,
        samples: [],
        rounds: [
          {
            round: 1,
            validSamples: 2,
            totalSamples: 3,
            error: null,
            analysis: {
              decision: 'partial',
              prediction: 'glm-5.3-flash',
              probability: null,
              results: [
                { model: 'glm-5.3-flash', score: 1.0, probability: null },
                { model: 'glm-5.3-flashx', score: 0.8, probability: null }
              ]
            }
          },
          {
            round: 2,
            validSamples: 2,
            totalSamples: 3,
            error: null,
            analysis: {
              decision: 'partial',
              prediction: 'glm-5.3-flash',
              probability: null,
              results: [
                { model: 'glm-5.3-flash', score: 1.0, probability: null },
                { model: 'glm-5.3-flashx', score: 0.85, probability: null }
              ]
            }
          },
          {
            round: 3,
            validSamples: 3,
            totalSamples: 3,
            error: null,
            analysis: {
              decision: 'scored',
              prediction: 'glm-5.3-flashx',
              probability: 0.93,
              results: [
                { model: 'glm-5.3-flashx', score: 1.0, probability: 0.93 },
                { model: 'glm-5.3-flash', score: 0.4, probability: 0.07 }
              ]
            }
          }
        ],
        verdict: {
          level: 'likely_substituted',
          confident: true,
          detectedModel: 'glm-5.3-flashx',
          reason: 'Detected model differs from claim.'
        },
        startedAt: '2026-12-31T00:00:00Z',
        finishedAt: '2026-12-31T00:00:09Z',
        error: null
      }
    })
  );

  await page.goto('/dashboard/probe');
  await page.getByTestId('probe-start-btn').click();

  const result = page.getByTestId('probe-result-card');
  const round1 = result.getByTestId('probe-round-1');
  const round2 = result.getByTestId('probe-round-2');
  const round3 = result.getByTestId('probe-round-3');

  await expect(round1).not.toHaveAttribute('open', '');
  await expect(round2).not.toHaveAttribute('open', '');
  await expect(round3).toHaveAttribute('open', '');

  await expect(round1.locator('summary')).toContainText('Round 1');
  await expect(round1.locator('summary')).toContainText('glm-5.3-flash');
  await expect(round1.locator('summary')).toContainText('No %');

  await expect(round3.locator('summary')).toContainText('Round 3');
  await expect(round3.locator('summary')).toContainText('glm-5.3-flashx');
  await expect(round3.locator('summary')).toContainText('93%');

  await round1.locator('summary').click();
  await expect(round1).toHaveAttribute('open', '');
  await expect(round1.getByText('Not enough valid answers in this round')).toBeVisible();
});

test('how it works info button opens drawer with 3 steps, Esc closes it, and no overflow at 375px', async ({
  page
}) => {
  await page.setViewportSize({ width: 375, height: 900 });
  await mockProbeApis(page);

  await page.goto('/dashboard/probe');

  // The header renders before hydration; wait until the page answers clicks.
  await expect(page.getByTestId('probe-start-btn')).toBeEnabled();

  const infoBtn = page.getByRole('button', { name: 'How it works' });
  await infoBtn.click();

  const dialog = page.getByRole('dialog', { name: 'How it works' });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText('We ask for random numbers')).toBeVisible();
  await expect(dialog.getByText('We look at its habits')).toBeVisible();
  await expect(dialog.getByText('We compare with known models')).toBeVisible();
  await expect(dialog.locator('details')).toHaveCount(3);

  const overflowWhileOpen = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth + 1
  );
  expect(overflowWhileOpen).toBe(false);

  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);

  const overflowAfterClose = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth + 1
  );
  expect(overflowAfterClose).toBe(false);
});

test('clicking Question 2 shows its prompt and answer, and keeps drawer open after run finishes', async ({
  page
}) => {
  await mockProbeApis(page);
  let holdRunning = true;

  await page.route('**/api/probe/runs/probe-e2e-1', async (route) => {
    if (route.request().method() !== 'GET') return route.continue();
    if (holdRunning) {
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
    return route.fallback();
  });

  await page.route('**/api/probe/runs/probe-e2e-1/samples/1', async (route) => {
    return route.fulfill({
      json: {
        round: 1,
        index: 1,
        prompt: 'Write 300 random integers from 1 to 350.',
        text: '42, 17, 299, 88',
        textTruncated: false,
        elapsedMs: 4200,
        firstReplyMs: 1800
      }
    });
  });

  await page.goto('/dashboard/probe');
  await expect(page.getByTestId('probe-start-btn')).toBeEnabled();
  await page.getByTestId('probe-start-btn').click();

  const q2Btn = page.getByTestId('probe-sample-btn-1');
  await expect(q2Btn).toBeVisible();
  await q2Btn.click();

  const dialog = page.getByRole('dialog', { name: 'Question 2 · Round 1' });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByTestId('probe-sample-prompt')).toContainText(
    'Write 300 random integers from 1 to 350.'
  );
  await expect(dialog.getByTestId('probe-sample-answer')).toContainText('42, 17, 299, 88');

  // Finish the run and verify the drawer stays open with finished notice.
  holdRunning = false;
  await expect(page.getByTestId('probe-sample-finished')).toContainText('This check has finished');
});

test('closing the question detail drawer stops detail requests', async ({ page }) => {
  await mockProbeApis(page);
  let sampleRequests = 0;

  await page.route('**/api/probe/runs/probe-e2e-1', async (route) => {
    if (route.request().method() !== 'GET') return route.continue();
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
  });

  await page.route('**/api/probe/runs/probe-e2e-1/samples/1', async (route) => {
    sampleRequests += 1;
    return route.fulfill({
      json: {
        round: 1,
        index: 1,
        prompt: 'Write 300 random integers from 1 to 350.',
        text: '42, 17',
        textTruncated: false,
        elapsedMs: 2500,
        firstReplyMs: 1200
      }
    });
  });

  await page.goto('/dashboard/probe');
  await expect(page.getByTestId('probe-start-btn')).toBeEnabled();
  await page.getByTestId('probe-start-btn').click();

  await page.getByTestId('probe-sample-btn-1').click();
  const dialog = page.getByRole('dialog', { name: 'Question 2 · Round 1' });
  await expect(dialog).toBeVisible();
  await expect.poll(() => sampleRequests).toBeGreaterThanOrEqual(1);

  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);

  const countAtClose = sampleRequests;
  await page.waitForTimeout(1300);
  expect(sampleRequests).toBe(countAtClose);
});

test('the question drawer gives up after repeated detail errors', async ({ page }) => {
  await mockProbeApis(page);
  let sampleRequests = 0;

  await page.route('**/api/probe/runs/probe-e2e-1', async (route) => {
    if (route.request().method() !== 'GET') return route.continue();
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
  });

  await page.route('**/api/probe/runs/probe-e2e-1/samples/1', async (route) => {
    sampleRequests += 1;
    return route.fulfill({ status: 500, json: { error: 'boom' } });
  });

  await page.goto('/dashboard/probe');
  await expect(page.getByTestId('probe-start-btn')).toBeEnabled();
  await page.getByTestId('probe-start-btn').click();
  await page.getByTestId('probe-sample-btn-1').click();

  await page.waitForTimeout(11_000);
  const afterGivingUp = sampleRequests;
  await page.waitForTimeout(3_000);

  expect(sampleRequests).toBe(afterGivingUp);
  expect(afterGivingUp).toBe(5);
  await expect(page.getByTestId('probe-sample-drawer')).toContainText('open the question to try again');
});

test('a stopped check reads as stopped, not as a provider failure', async ({ page }) => {
  await mockProbeApis(page);
  await page.route('**/api/probe/runs/probe-e2e-1', async (route) => {
    if (route.request().method() !== 'GET') return route.continue();
    return route.fulfill({
      json: {
        id: 'probe-e2e-1',
        status: 'cancelled',
        mode: 'provider',
        target: 'openai/gpt-4o',
        protocol: 'chat_completions',
        claim: 'gpt-4o',
        currentRound: 1,
        samples: [],
        rounds: [],
        verdict: {
          level: 'failed',
          confident: false,
          detectedModel: null,
          detectedName: null,
          detectedFamily: null,
          confidence: null,
          reason: 'All probe rounds failed or returned unscorable replies.'
        },
        referenceVersion: '8e451f3b',
        startedAt: '2026-12-31T00:00:00Z',
        finishedAt: '2026-12-31T00:00:10Z',
        error: null
      }
    });
  });

  await page.goto('/dashboard/probe');
  await expect(page.getByTestId('probe-start-btn')).toBeEnabled();
  await page.getByTestId('probe-start-btn').click();

  const card = page.getByTestId('probe-result-card');
  await expect(card.locator('.probe-verdict-badge')).toHaveText('Stopped');
  await expect(card).toContainText('This check was stopped before it could judge the model.');
  await expect(card).not.toContainText('Failed');
  await expect(card).not.toContainText('What went wrong');
});

test('history columns do not run into each other at 375px', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 900 });
  await mockProbeApis(page);
  await page.goto('/dashboard/probe');
  await expect(page.getByTestId('probe-start-btn')).toBeEnabled();
  await page.getByTestId('probe-tab-history').click();
  await expect(page.locator('.probe-table tbody tr')).toHaveCount(1);

  const spilling = await page
    .locator('.probe-table td')
    .evaluateAll((cells) =>
      cells.filter((cell) => cell.scrollWidth > cell.clientWidth + 1).map((cell) => cell.textContent)
    );
  expect(spilling).toEqual([]);

  const pageOverflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth + 1
  );
  expect(pageOverflow).toBe(false);
});

