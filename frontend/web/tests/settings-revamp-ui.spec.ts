import { expect, test, type Page } from '@playwright/test';

async function mockSettingsApi(page: Page, options: { delaySettingsMs?: number } = {}) {
  let savedSettings: Record<string, unknown> = {
    fallbackStrategy: 'fallback',
    monitoringFlushMinutes: 5,
    monitoringRetentionHours: 24,
    pricingSyncEnabled: true,
    pricingSyncIntervalHours: 24
  };

  await page.route('**/api/**', async (route) => {
    const req = route.request();
    const pathname = new URL(req.url()).pathname;

    if (pathname === '/api/auth/session') {
      return route.fulfill({ json: { csrfToken: 'test-csrf-token', requireLogin: false } });
    }
    if (pathname === '/api/auth/csrf') {
      return route.fulfill({ json: { csrfToken: 'test-csrf-token' } });
    }
    if (pathname === '/api/settings/require-login') {
      return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
    }
    if (pathname === '/api/health') return route.fulfill({ status: 204 });

    if (pathname === '/api/settings' && req.method() === 'GET') {
      if (options.delaySettingsMs) {
        await new Promise((r) => setTimeout(r, options.delaySettingsMs));
      }
      return route.fulfill({
        json: {
          requireLogin: false,
          mitmSudoConfigured: false,
          ...savedSettings
        }
      });
    }

    if (pathname === '/api/settings' && req.method() === 'PATCH') {
      const body = req.postDataJSON() as Record<string, unknown>;
      savedSettings = { ...savedSettings, ...body };
      return route.fulfill({ json: { ok: true, settings: savedSettings } });
    }

    if (pathname === '/api/pricing/sync/status' || pathname === '/api/pricing/sync') {
      return route.fulfill({
        json: { enabled: true, intervalHours: 24, modelCount: 1284, running: false, lastSyncedAt: null, lastError: null }
      });
    }

    if (pathname === '/api/monitoring/history/status' || pathname === '/api/monitoring/history') {
      if (req.method() === 'DELETE') {
        return route.fulfill({ json: { ok: true } });
      }
      return route.fulfill({
        json: {
          status: 'saved',
          storedRequests: 12,
          capacity: 500,
          checkpointBytes: 4096,
          maxBytes: 16_777_216,
          lastSavedAtMs: Date.now(),
          lastCleanupAtMs: Date.now(),
          error: null
        }
      });
    }

    if (pathname === '/api/system/version') {
      return route.fulfill({ json: { version: '1.4.2', channel: 'release', commit: 'abc1234' } });
    }

    if (pathname === '/api/system/update/status' || pathname === '/api/system/update') {
      return route.fulfill({ json: { available: false, requested: false, status: null, helper: { available: false }, activeRun: null, lastOutcome: null } });
    }

    return route.fulfill({ status: 404, json: { error: `unexpected ${pathname}` } });
  });
}

test.describe('Settings revamp UI', () => {
  test('supports skeleton loading, 3-tab switching, draft preservation, drawer JSON, modal confirmations, and SuccessToast', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await mockSettingsApi(page, { delaySettingsMs: 250 });

    await page.goto('/dashboard/settings');
    await expect(page.locator('.settings-skeleton')).toBeVisible();
    await expect(page.locator('#settings-fallback-strategy')).toBeVisible();

    // General tab: edit draft, switch tabs, verify unsaved dot and draft preservation
    await page.locator('#settings-fallback-strategy').selectOption('round-robin');
    await expect(page.locator('#settings-tab-general .settings-unsaved-dot')).toBeVisible();

    // Keyboard navigation to Data & Sync tab
    await page.locator('#settings-tab-general').focus();
    await page.keyboard.press('ArrowRight');
    await expect(page).toHaveURL(/tab=data/);
    await expect(page.locator('#monitoring-flush')).toBeVisible();

    // Switch back to General: draft preserved
    await page.locator('#settings-tab-general').click();
    await expect(page.locator('#settings-fallback-strategy')).toHaveValue('round-robin');

    // Save General -> clears unsaved dot and shows SuccessToast
    await page.locator('#settings-handshake-timeout').selectOption('120');
    await page.locator('#settings-idle-timeout').selectOption('300');
    await page.getByRole('button', { name: 'Save Settings' }).click();
    await expect(page.locator('.rx-success-toast')).toBeVisible();
    await expect(page.locator('#settings-tab-general .settings-unsaved-dot')).toBeHidden();

    // Chat Assistant Permissions in General tab
    await page.locator('#chat-usage-access').selectOption('enabled');
    await expect(page.locator('.rx-success-toast')).toContainText('Playground can now read usage');
    await page.locator('#chat-privacy-access').selectOption('enabled');
    await expect(page.locator('.rx-success-toast')).toContainText('Playground can now use the privacy tools');

    // Advanced JSON opens in drawer placement
    await page.getByRole('button', { name: 'Advanced JSON' }).click();
    await expect(page.locator('.rx-modal.drawer')).toBeVisible();
    await page.getByRole('button', { name: 'Cancel' }).click();
    await expect(page.locator('.rx-modal.drawer')).toBeHidden();

    // Data & Sync tab: Off and Clear use ModalDialog confirmations
    await page.locator('#settings-tab-data').click();
    await page.locator('#monitoring-flush').selectOption('0');
    await page.getByRole('button', { name: 'Save retention' }).click();
    await expect(page.getByRole('dialog', { name: 'Turn disk persistence Off?' })).toBeVisible();
    await page.getByRole('button', { name: 'Cancel' }).click();
    await expect(page.locator('#monitoring-flush')).toHaveValue('5');

    await page.getByRole('button', { name: 'Clear history' }).click();
    await expect(page.getByRole('dialog', { name: 'Clear monitoring history?' })).toBeVisible();
    await page.getByRole('button', { name: 'Confirm clear' }).click();
    await expect(page.locator('.rx-success-toast')).toContainText('Monitoring history cleared.');

    // Security & System tab: UpdateCard, ChangePassword, Database, ServerRestart
    await page.locator('#settings-tab-security').click();
    await expect(page).toHaveURL(/tab=security/);
    await expect(page.getByRole('heading', { name: /In-App Updates/i })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Check for updates' })).toBeVisible();
  });

  test('has zero horizontal overflow at 375px and 1440px across all tabs', async ({ page }) => {
    await mockSettingsApi(page);

    for (const width of [375, 1440]) {
      await page.setViewportSize({ width, height: 850 });
      for (const tab of ['general', 'data', 'security'] as const) {
        await page.goto(tab === 'general' ? '/dashboard/settings' : `/dashboard/settings?tab=${tab}`);
        await expect(page.locator('.settings-tabs')).toBeVisible();
        const overflow = await page.evaluate(() => {
          return document.documentElement.scrollWidth > window.innerWidth;
        });
        expect(overflow, `overflow at ${width}px on tab=${tab}`).toBe(false);
      }
    }
  });
});
