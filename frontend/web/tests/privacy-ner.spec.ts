import { expect, test, type Page } from '@playwright/test';
import {
  assertNoHorizontalOverflow,
  DEFAULT_CATEGORIES,
  DEFAULT_NER_STATUS,
  mockApi
} from './privacy-firewall-helpers';

type NerStatus = {
  state: string;
  model: string;
  license: string;
  installedVersion: string | null;
  version?: string;
  downloadBytes?: number;
  bytes?: number;
  total?: number;
  reason?: string;
};

type NerConfig = {
  enabled: boolean;
  thresholds: { person: number; address: number };
  idleUnloadMinutes: number;
  concurrency: number;
};

interface MockNerOptions {
  initialStatus?: Partial<NerStatus>;
  initialNer?: NerConfig;
  pollSequence?: Partial<NerStatus>[];
  cancelNextState?: string;
}

async function mockNerApi(page: Page, options: MockNerOptions = {}) {
  await mockApi(page);
  let status: NerStatus = { ...DEFAULT_NER_STATUS, ...options.initialStatus };
  let ner: NerConfig = options.initialNer ?? {
    enabled: false,
    thresholds: { person: 0.5, address: 0.3 },
    idleUnloadMinutes: 5,
    concurrency: 2
  };
  const pollQueue = [...(options.pollSequence ?? [])];
  const calls = {
    starts: [] as unknown[],
    deletes: 0,
    patches: [] as Array<{ privacyFirewall: { ner?: NerConfig } & Record<string, unknown> }>
  };

  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;

    if (path === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'test-token' } });

    if (path === '/api/settings' && request.method() === 'GET') {
      return route.fulfill({
        json: {
          fallbackStrategy: 'fallback',
          mitmSudoConfigured: false,
          privacyFirewall: {
            mode: 'log_only',
            categories: DEFAULT_CATEGORIES,
            onGuardFailure: 'fail_closed',
            ner
          }
        }
      });
    }

    if (path === '/api/settings' && request.method() === 'PATCH') {
      const body = request.postDataJSON() as {
        privacyFirewall: { ner?: NerConfig } & Record<string, unknown>;
      };
      calls.patches.push(body);
      if (body.privacyFirewall.ner) ner = body.privacyFirewall.ner;
      return route.fulfill({ json: {} });
    }

    if (path === '/api/privacy/ner') {
      if (request.method() === 'GET') {
        if (pollQueue.length > 0 && (status.state === 'downloading' || status.state === 'verifying')) {
          status = { ...status, ...pollQueue.shift()! };
        }
        return route.fulfill({ json: status });
      }
      if (request.method() === 'POST') {
        const body = request.postDataJSON();
        calls.starts.push(body);
        status = {
          ...status,
          state: 'downloading',
          bytes: 0,
          total: status.downloadBytes ?? 213284648,
          reason: undefined
        };
        return route.fulfill({ status: 202, json: status });
      }
      if (request.method() === 'DELETE') {
        calls.deletes += 1;
        const wasActive = status.state === 'downloading' || status.state === 'verifying';
        status = {
          ...status,
          state: wasActive ? (options.cancelNextState ?? 'not_installed') : 'not_installed',
          installedVersion: wasActive && options.cancelNextState === 'update_available' ? status.installedVersion : null,
          bytes: undefined,
          total: undefined,
          reason: undefined
        };
        return route.fulfill({ json: status });
      }
    }

    return route.fallback();
  });

  return calls;
}

const NER_LABEL = 'Also look for names and addresses';
const unsaved = (page: Page) => page.getByTestId('privacy-unsaved');

test('confirm dialog gates download, shows API size and facts, and polls to ready', async ({ page }) => {
  const calls = await mockNerApi(page, {
    initialStatus: { state: 'not_installed', downloadBytes: 213_284_648 },
    pollSequence: [
      { state: 'downloading', bytes: 106_642_324, total: 213_284_648 },
      { state: 'verifying' },
      { state: 'ready', installedVersion: '1' }
    ]
  });

  await page.goto('/dashboard/privacy');
  const section = page.getByTestId('privacy-ner-section');
  await expect(section).toContainText(NER_LABEL);
  await expect(section).toContainText('Optional. Needs a small model');
  await expect(section.getByTestId('ner-cues-note')).toContainText('Jl., RT/RW, Kel./Kec., postal code');
  await expect(page.getByText(/coming later/i)).toHaveCount(0);

  await section.getByRole('button', { name: 'Download', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Enable name and address detection' });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('knowledgator/gliner-pii-base-v1.0 (int8)');
  await expect(dialog).toContainText('203.4 MB');
  await expect(dialog).toContainText('~223.4 MB');
  await expect(dialog).toContainText('about 0.5 GB while loaded');
  await expect(dialog).toContainText('stays on this server');
  await expect(dialog).toContainText('Apache-2.0');

  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toHaveCount(0);
  expect(calls.starts).toHaveLength(0);

  await section.getByRole('button', { name: 'Download', exact: true }).click();
  await dialog.getByRole('button', { name: 'Download and enable' }).click();

  await expect.poll(() => calls.starts.length).toBe(1);
  expect(calls.starts[0]).toEqual({ confirm: true });
  await expect(section.getByRole('progressbar', { name: 'Model download progress' })).toBeVisible();
  const toggle = section.getByRole('checkbox', { name: NER_LABEL });
  await expect(toggle).toBeChecked({ timeout: 10_000 });
  // Enabling is a draft: nothing is saved until the Save bar is used.
  expect(calls.patches).toHaveLength(0);
  await expect(unsaved(page)).toContainText('1 unsaved change.');
  await page.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => calls.patches.length).toBe(1);
  expect(calls.patches[0].privacyFirewall.ner?.enabled).toBe(true);
});

test('downloading shows progress bytes and Cancel sends DELETE', async ({ page }) => {
  const calls = await mockNerApi(page, {
    initialStatus: { state: 'downloading', bytes: 52_428_800, total: 209_715_200 }
  });

  await page.goto('/dashboard/privacy');
  const section = page.getByTestId('privacy-ner-section');
  await expect(section.getByTestId('ner-progress-bytes')).toContainText('50.0 MB / 200.0 MB (25%)');
  await expect(section.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '25');

  await section.getByRole('button', { name: 'Cancel' }).click();
  await expect.poll(() => calls.deletes).toBe(1);
  await expect(section.getByRole('button', { name: 'Download', exact: true })).toBeVisible();
});

test('ready state: the toggle, sensitivity and memory are drafts saved by the Save bar', async ({ page }) => {
  const calls = await mockNerApi(page, {
    initialStatus: { state: 'ready', installedVersion: '1' },
    initialNer: { enabled: false, thresholds: { person: 0.5, address: 0.3 }, idleUnloadMinutes: 30, concurrency: 2 }
  });

  await page.goto('/dashboard/privacy');
  const section = page.getByTestId('privacy-ner-section');
  const toggle = section.getByRole('checkbox', { name: NER_LABEL });
  await expect(toggle).not.toBeChecked();
  await expect(page.getByRole('button', { name: 'Customize per type' })).toBeVisible();
  await page.getByRole('button', { name: 'Customize per type' }).click();
  await expect(page.getByRole('radiogroup', { name: 'Person name' })).toHaveCount(0);

  await toggle.click();
  await expect(toggle).toBeChecked();
  expect(calls.patches).toHaveLength(0);
  await expect(unsaved(page)).toContainText('1 unsaved change.');
  await expect(page.getByRole('radiogroup', { name: 'Person name' })).toBeVisible();
  await expect(page.getByRole('radiogroup', { name: 'Address', exact: true })).toBeVisible();

  await section.getByRole('button', { name: 'Model settings' }).click();
  await expect(section.getByLabel('Free RAM after idle')).toHaveCount(0);
  const sensitivity = section.getByLabel('Sensitivity');
  await expect(sensitivity.locator('option')).toHaveText(['Fewer false alarms', 'Balanced', 'Catch more']);
  await expect(sensitivity).toHaveValue('balanced');
  await sensitivity.selectOption('more');
  const memory = section.getByLabel('Memory');
  await expect(memory.locator('option')).toHaveText(['Faster (default)', 'Lower memory']);
  await memory.selectOption('1');
  await expect(unsaved(page)).toContainText('3 unsaved changes.');
  expect(calls.patches).toHaveLength(0);

  await page.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => calls.patches.length).toBe(1);
  expect(calls.patches[0].privacyFirewall.ner).toEqual({
    enabled: true,
    thresholds: { person: 0.35, address: 0.15 },
    idleUnloadMinutes: 30,
    concurrency: 1
  });
  await expect(unsaved(page)).toContainText('No unsaved changes.');
});

test('discard puts the NER draft back, and a custom sensitivity is shown and kept', async ({ page }) => {
  const calls = await mockNerApi(page, {
    initialStatus: { state: 'ready', installedVersion: '1' },
    initialNer: { enabled: true, thresholds: { person: 0.45, address: 0.15 }, idleUnloadMinutes: 15, concurrency: 2 }
  });

  await page.goto('/dashboard/privacy');
  const section = page.getByTestId('privacy-ner-section');
  const toggle = section.getByRole('checkbox', { name: NER_LABEL });
  await toggle.click();
  await expect(unsaved(page)).toContainText('1 unsaved change.');
  await page.getByRole('button', { name: 'Discard changes' }).click();
  await expect(toggle).toBeChecked();
  await expect(unsaved(page)).toContainText('No unsaved changes.');

  await section.getByRole('button', { name: 'Model settings' }).click();
  const sensitivity = section.getByLabel('Sensitivity');
  await expect(sensitivity).toHaveValue('custom');
  await expect(sensitivity.locator('option')).toHaveText(['Fewer false alarms', 'Balanced', 'Catch more', 'Custom']);
  await section.getByLabel('Memory').selectOption('1');
  await page.getByRole('button', { name: 'Save privacy settings' }).click();
  await expect.poll(() => calls.patches.length).toBe(1);
  expect(calls.patches[0].privacyFirewall.ner).toEqual({
    enabled: true,
    thresholds: { person: 0.45, address: 0.15 },
    idleUnloadMinutes: 15,
    concurrency: 1
  });
});

test('Remove model asks first and removes at once', async ({ page }) => {
  const calls = await mockNerApi(page, { initialStatus: { state: 'ready', installedVersion: '1' } });

  await page.goto('/dashboard/privacy');
  const section = page.getByTestId('privacy-ner-section');
  await section.getByRole('button', { name: 'Model settings' }).click();
  await section.getByRole('button', { name: 'Remove model' }).click();
  const removeDialog = page.getByRole('dialog', { name: 'Remove name and address model' });
  await expect(removeDialog).toBeVisible();
  await removeDialog.getByRole('button', { name: 'Cancel' }).click();
  expect(calls.deletes).toBe(0);

  await section.getByRole('button', { name: 'Remove model' }).click();
  await removeDialog.getByRole('button', { name: 'Remove model' }).click();
  await expect.poll(() => calls.deletes).toBe(1);
  await expect(section.getByRole('button', { name: 'Download', exact: true })).toBeVisible();
  expect(calls.patches).toHaveLength(0);
});

test('update_available uses the same confirm dialog and failed shows reason with Retry', async ({ page }) => {
  const updateCalls = await mockNerApi(page, {
    initialStatus: { state: 'update_available', installedVersion: '1', version: '2', downloadBytes: 213_284_648 }
  });

  await page.goto('/dashboard/privacy');
  const section = page.getByTestId('privacy-ner-section');
  await expect(section).toContainText('Update available');
  await section.getByRole('button', { name: 'Update model' }).click();
  const dialog = page.getByRole('dialog', { name: 'Update name and address model' });
  await expect(dialog).toContainText('203.4 MB');
  await expect(dialog).toContainText('Apache-2.0');
  await dialog.getByRole('button', { name: 'Download update' }).click();
  await expect.poll(() => updateCalls.starts.length).toBe(1);
  expect(updateCalls.starts[0]).toEqual({ confirm: true });

  await page.unrouteAll({ behavior: 'ignoreErrors' });
  const failCalls = await mockNerApi(page, {
    initialStatus: {
      state: 'failed',
      reason: 'The file did not match its checksum. It was removed.'
    }
  });
  await page.goto('/dashboard/privacy');
  await expect(section.getByTestId('ner-failed-banner')).toContainText(
    'The file did not match its checksum. It was removed.'
  );
  await section.getByRole('button', { name: 'Retry' }).click();
  await expect.poll(() => failCalls.starts.length).toBe(1);
  expect(failCalls.starts[0]).toEqual({ confirm: true });
});

test('NER row has no horizontal overflow at 375 px', async ({ page }) => {
  await mockNerApi(page, {
    initialStatus: { state: 'ready', installedVersion: '1' },
    initialNer: { enabled: true, thresholds: { person: 0.5, address: 0.3 }, idleUnloadMinutes: 5, concurrency: 2 }
  });
  await page.goto('/dashboard/privacy');
  await page.getByTestId('privacy-ner-section').getByRole('button', { name: 'Model settings' }).click();
  await expect(page.getByTestId('ner-model-settings')).toBeVisible();
  await page.getByRole('button', { name: 'Customize per type' }).click();
  await assertNoHorizontalOverflow(page, 375);
});
