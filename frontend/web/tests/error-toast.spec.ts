import { expect, test, type Page } from '@playwright/test';

const HARNESS_URL = 'http://127.0.0.1:19482/tests/error-toast-harness.html';
const MOCKUP_URL = new URL('../../../.grimoire/mockups/error-toast.html', import.meta.url).href;

async function mockHarnessSession(page: Page) {
  await page.route('**/api/**', async (route) => {
    const pathname = new URL(route.request().url()).pathname;
    if (pathname === '/api/auth/session') return route.fulfill({ json: {} });
    if (pathname === '/api/settings/require-login') {
      return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
    }
    if (pathname === '/api/health') return route.fulfill({ status: 204 });
    return route.fulfill({ status: 404, json: { error: `unexpected ${pathname}` } });
  });
}

async function openHarness(page: Page, viewport = { width: 1440, height: 900 }) {
  await page.setViewportSize(viewport);
  await mockHarnessSession(page);
  await page.goto(HARNESS_URL);
  await expect(page.locator('#trigger-basic')).toBeVisible();
}

async function setSafeAreaBottom(page: Page, px: number) {
  await page.evaluate((value) => {
    document.documentElement.style.setProperty('--rx-safe-bottom', `${value}px`);
  }, px);
}

test.describe('T1 ErrorToast reusable component and layout matrix', () => {
  test('reproduces mockup replay.click() + Tab behavior and documents DOM/Tab order', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(MOCKUP_URL);
    const replay = page.locator('#replay');
    await replay.click();
    const afterClick = await page.evaluate(() => ({
      activeId: document.activeElement?.id ?? null,
      activeTag: document.activeElement?.tagName ?? null
    }));
    expect(afterClick.activeId).toBe('replay');

    await page.keyboard.press('Tab');
    const afterTab = await page.evaluate(() => ({
      activeId: document.activeElement?.id ?? null,
      activeTag: document.activeElement?.tagName ?? null,
      toastOrder: Array.from(document.querySelectorAll('button')).map((el) => el.id)
    }));
    // In the mockup, #dismiss immediately follows #replay in DOM button order; focus moves
    // from #replay into the toast (#dismiss) via normal Tab without stealing focus on click.
    expect(afterTab.toastOrder).toEqual(['load-list', 'replay', 'dismiss', 'reload-list']);
    expect(['dismiss', null]).toContain(afterTab.activeId);
  });

  test('persists without timers/requests, handles X dismiss and single-fire optional action', async ({ page }) => {
    const apiRequests: string[] = [];
    await openHarness(page);
    page.on('request', (req) => {
      if (req.url().includes('/api/')) apiRequests.push(req.url());
    });
    apiRequests.length = 0;

    // Empty message renders no alert or toast controls.
    await expect(page.getByRole('alert')).toHaveCount(0);
    await expect(page.locator('.rx-error-toast')).toHaveCount(0);

    // Basic error: no action button, no global Retry button, stays persistent after wait.
    await page.locator('#trigger-basic').click();
    const toast = page.locator('.rx-error-toast');
    await expect(toast).toBeVisible();
    await expect(page.getByRole('alert')).toHaveCount(1);
    await expect(toast).toContainText('Failed to load provider catalog.');
    await expect(toast.getByRole('button')).toHaveCount(1);
    await expect(toast.getByRole('button', { name: /retry/i })).toHaveCount(0);

    await page.waitForTimeout(450);
    await expect(toast).toBeVisible();

    // No-action desktop grid has strictly one row and zero row-gap.
    const gridStats = await toast.evaluate((el) => {
      const style = getComputedStyle(el);
      return {
        rowGap: parseFloat(style.rowGap) || 0,
        rowCount: style.gridTemplateRows.trim().split(/\s+/).length
      };
    });
    expect(gridStats.rowCount).toBe(1);
    expect(gridStats.rowGap).toBe(0);

    // Dismiss via X closes toast without triggering API calls.
    await toast.getByRole('button', { name: /dismiss|close|tutup/i }).click();
    await expect(toast).toHaveCount(0);
    await expect(page.getByRole('alert')).toHaveCount(0);
    await expect(page.locator('#dismiss-count')).toHaveText('1');
    expect(apiRequests).toEqual([]);

    // Optional action pair fires once on click and once on keyboard Enter, with zero auto-retry.
    await page.locator('#trigger-action').click();
    const actionBtn = toast.getByRole('button', { name: 'Reload list' });
    await expect(actionBtn).toBeVisible();
    await actionBtn.click();
    await expect(page.locator('#action-count')).toHaveText('1');
    await actionBtn.focus();
    await page.keyboard.press('Enter');
    await expect(page.locator('#action-count')).toHaveText('2');
    await page.waitForTimeout(300);
    await expect(page.locator('#action-count')).toHaveText('2');
    expect(apiRequests).toEqual([]);

    // Incomplete action pairs render only the close button.
    await page.locator('#trigger-label-only').click();
    await expect(toast.getByRole('button')).toHaveCount(1);
    await page.locator('#trigger-callback-only').click();
    await expect(toast.getByRole('button')).toHaveCount(1);

    // Notice in StatusBanner does not duplicate role="alert".
    await page.locator('#show-notice').click();
    await expect(page.getByRole('status')).toContainText('Saved successfully.');
    await expect(page.getByRole('alert')).toHaveCount(1);
  });

  test('does not steal focus, allows Tab navigation to X, restores surviving trigger, handles removed trigger safely, and leaves Escape to ModalDialog', async ({ page }) => {
    await openHarness(page);

    const trigger = page.locator('#trigger-basic');
    await trigger.click();
    await expect(trigger).toBeFocused();

    // Reach close button via keyboard Tab (or Shift+Tab depending on DOM order) and dismiss.
    const closeBtn = page.locator('.rx-error-toast-close');
    await expect(closeBtn).toBeVisible();
    let reachedClose = false;
    for (let i = 0; i < 20; i += 1) {
      await page.keyboard.press('Shift+Tab');
      if (await closeBtn.evaluate((el) => el === document.activeElement)) {
        reachedClose = true;
        break;
      }
    }
    expect(reachedClose).toBe(true);
    await page.keyboard.press('Enter');
    await expect(page.locator('.rx-error-toast')).toHaveCount(0);
    await expect(trigger).toBeFocused();

    // When trigger is removed from DOM, dismissing X moves focus to a safe connected element, not body.
    await page.locator('#trigger-removable').click();
    await expect(page.locator('#trigger-removable')).toHaveCount(0);
    await page.locator('.rx-error-toast-close').click();
    await expect(page.locator('.rx-error-toast')).toHaveCount(0);
    const activeInfo = await page.evaluate(() => ({
      tag: document.activeElement?.tagName ?? null,
      inMain: Boolean(document.activeElement && document.querySelector('.rx-main')?.contains(document.activeElement))
    }));
    expect(activeInfo.tag).not.toBe('BODY');
    expect(activeInfo.inMain).toBe(true);

    // Escape closes modal, not ErrorToast, and modal z-index > toast z-index.
    await page.locator('#trigger-basic').click();
    await page.locator('#open-modal').click();
    await expect(page.getByRole('dialog')).toBeVisible();
    const zIndexes = await page.evaluate(() => ({
      modal: Number(getComputedStyle(document.querySelector('.rx-modal-backdrop')!).zIndex),
      toast: Number(getComputedStyle(document.querySelector('.rx-error-toast')!).zIndex)
    }));
    expect(zIndexes.modal).toBeGreaterThan(zIndexes.toast);

    await page.keyboard.press('Escape');
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect(page.locator('.rx-error-toast')).toBeVisible();
  });

  test('desktop 1440x900 fixed visual contract, scroll-limit bottom-right control clearance, and unmount cleanup', async ({ page }) => {
    await openHarness(page, { width: 1440, height: 900 });
    const baselinePadding = await page.evaluate(() =>
      parseFloat(getComputedStyle(document.querySelector('.rx-main')!).paddingBottom)
    );

    await page.locator('#trigger-action').click();
    const toast = page.locator('.rx-error-toast');
    await expect(toast).toBeVisible();

    const styleCheck = await toast.evaluate((el) => {
      const cs = getComputedStyle(el);
      const closeCs = getComputedStyle(el.querySelector('.rx-error-toast-close')!);
      const closeRect = el.querySelector('.rx-error-toast-close')!.getBoundingClientRect();
      const actionRect = el.querySelector('.rx-error-toast-actions button')!.getBoundingClientRect();
      const rect = el.getBoundingClientRect();
      return {
        position: cs.position,
        borderTopStyle: cs.borderTopStyle,
        borderTopWidth: parseFloat(cs.borderTopWidth),
        closeBorderWidth: parseFloat(closeCs.borderTopWidth),
        closeWidth: closeRect.width,
        closeHeight: closeRect.height,
        actionHeight: actionRect.height,
        toastWidth: rect.width,
        toastRightGap: window.innerWidth - rect.right
      };
    });
    expect(styleCheck.position).toBe('fixed');
    expect(styleCheck.borderTopStyle).toBe('solid');
    expect(styleCheck.borderTopWidth).toBeGreaterThanOrEqual(1);
    expect(styleCheck.closeBorderWidth).toBe(0);
    expect(styleCheck.closeWidth).toBeGreaterThanOrEqual(44);
    expect(styleCheck.closeHeight).toBeGreaterThanOrEqual(44);
    expect(styleCheck.actionHeight).toBeGreaterThanOrEqual(44);
    expect(styleCheck.toastWidth).toBeLessThanOrEqual(432 + 1);
    expect(styleCheck.toastRightGap).toBeGreaterThanOrEqual(20);
    expect(styleCheck.toastRightGap).toBeLessThanOrEqual(32);

    // Scroll to bottom limit: right-aligned 44px control must be fully onscreen (y >= 0) and clickable.
    await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
    const bottomBtn = page.locator('#bottom-right-control');
    const bottomRect = await bottomBtn.boundingBox();
    expect(bottomRect).toBeTruthy();
    expect(bottomRect!.y).toBeGreaterThanOrEqual(0);
    expect(bottomRect!.y + bottomRect!.height).toBeLessThanOrEqual(900);
    await bottomBtn.click();
    await expect(page.locator('#bottom-clicks')).toHaveText('1');

    // Dismissing removes fixed clearance.
    await page.locator('.rx-error-toast-close').click();
    const afterDismissPadding = await page.evaluate(() =>
      parseFloat(getComputedStyle(document.querySelector('.rx-main')!).paddingBottom)
    );
    expect(afterDismissPadding).toBeCloseTo(baselinePadding, 1);

    // Unmounting removes toast and clearance cleanly.
    await page.locator('#trigger-action').click();
    await expect(toast).toBeVisible();
    await page.locator('#toggle-mount').click();
    await expect(toast).toHaveCount(0);
    const afterUnmountPadding = await page.evaluate(() =>
      parseFloat(getComputedStyle(document.querySelector('.rx-main')!).paddingBottom)
    );
    expect(afterUnmountPadding).toBeCloseTo(baselinePadding, 1);
  });

  test('mobile 375x750 fixed bottom-center layout with 34px safe-area and no horizontal overflow', async ({ page }) => {
    await openHarness(page, { width: 375, height: 750 });
    await setSafeAreaBottom(page, 34);
    await page.locator('#trigger-action').click();

    const toast = page.locator('.rx-error-toast');
    await expect(toast).toBeVisible();
    const metrics = await page.evaluate(() => {
      const rect = document.querySelector('.rx-error-toast')!.getBoundingClientRect();
      return {
        position: getComputedStyle(document.querySelector('.rx-error-toast')!).position,
        left: rect.left,
        rightGap: window.innerWidth - rect.right,
        bottomGap: window.innerHeight - rect.bottom,
        scrollWidth: document.documentElement.scrollWidth,
        clientWidth: document.documentElement.clientWidth
      };
    });
    expect(metrics.position).toBe('fixed');
    expect(Math.abs(metrics.left - metrics.rightGap)).toBeLessThanOrEqual(2);
    expect(metrics.bottomGap).toBeGreaterThanOrEqual(33);
    expect(metrics.scrollWidth).toBe(metrics.clientWidth);

    // Bottom control, menu button, action, and close button are all clickable without dismissing first.
    await page.locator('#bottom-right-control').click();
    await expect(page.locator('#bottom-clicks')).toHaveText('1');
    await page.getByRole('button', { name: 'Navigation menu' }).click();
    await page.getByRole('button', { name: 'Close menu' }).click();
    await toast.getByRole('button', { name: 'Reload list' }).click();
    await expect(page.locator('#action-count')).toHaveText('1');
    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(0);
  });

  for (const height of [160, 221, 240, 300, 421, 422, 481]) {
    test(`actual shell 375x${height} with 34px bottom inset keeps Menu, X, action, and bottom control clickable`, async ({ page }) => {
      await openHarness(page, { width: 375, height });
      await setSafeAreaBottom(page, 34);
      await page.locator('#trigger-action').click();

      const toast = page.locator('.rx-error-toast');
      await expect(toast).toBeVisible();

      const expectedPosition = height <= 480 ? 'static' : 'fixed';
      const layout = await page.evaluate(() => {
        const toastEl = document.querySelector('.rx-error-toast')!;
        const mainEl = document.querySelector('.rx-main')!;
        return {
          position: getComputedStyle(toastEl).position,
          mainPaddingBottom: parseFloat(getComputedStyle(mainEl).paddingBottom),
          scrollWidth: document.documentElement.scrollWidth,
          clientWidth: document.documentElement.clientWidth
        };
      });
      expect(layout.position).toBe(expectedPosition);
      expect(layout.scrollWidth).toBe(layout.clientWidth);
      if (height <= 480) {
        // Flow fallback must not apply fixed clearance padding.
        expect(layout.mainPaddingBottom).toBeLessThan(64);
      }

      // 1. Reach and click the 44px bottom in-flow control without dismissing toast.
      const bottomBtn = page.locator('#bottom-right-control');
      await bottomBtn.scrollIntoViewIfNeeded();
      await bottomBtn.click();
      await expect(page.locator('#bottom-clicks')).toHaveText('1');

      // 2. Click sticky mobile Menu toggle without dismissing toast.
      await page.getByRole('button', { name: 'Navigation menu' }).click();
      await page.getByRole('button', { name: 'Close menu' }).click();

      // 3. Reach and click action button inside toast.
      const actionBtn = toast.getByRole('button', { name: 'Reload list' });
      await actionBtn.scrollIntoViewIfNeeded();
      await actionBtn.click();
      await expect(page.locator('#action-count')).toHaveText('1');

      // 4. Reach and click X close button.
      const closeBtn = toast.locator('.rx-error-toast-close');
      await closeBtn.scrollIntoViewIfNeeded();
      await closeBtn.click();
      await expect(toast).toHaveCount(0);
    });
  }

  test('long message is keyboard-scrollable without input semantics and long action label never collapses body width or clips end', async ({ page }) => {
    await openHarness(page, { width: 375, height: 750 });

    // Long message: body scrolls via End key without input role.
    await page.locator('#trigger-long-msg').click();
    const body = page.locator('.rx-error-toast-body');
    await expect(body).toBeVisible();
    const bodyAttrs = await body.evaluate((el) => ({
      role: el.getAttribute('role'),
      tabIndex: el.tabIndex,
      scrollHeight: el.scrollHeight,
      clientHeight: el.clientHeight
    }));
    expect(bodyAttrs.role).not.toBe('textbox');
    expect(bodyAttrs.tabIndex).toBe(0);
    expect(bodyAttrs.scrollHeight).toBeGreaterThan(bodyAttrs.clientHeight);

    await body.focus();
    await page.keyboard.press('End');
    await expect.poll(async () =>
      body.evaluate((el) => el.scrollTop + el.clientHeight >= el.scrollHeight - 2)
    ).toBe(true);

    // Long action label: message body keeps positive readable width and end of action label is visible & clickable.
    await page.locator('#trigger-long-action').click();
    const toast = page.locator('.rx-error-toast');
    const actionBtn = toast.locator('.rx-error-toast-actions button');
    await expect(actionBtn).toBeVisible();

    const widths = await page.evaluate(() => {
      const bodyRect = document.querySelector('.rx-error-toast-body')!.getBoundingClientRect();
      const toastRect = document.querySelector('.rx-error-toast')!.getBoundingClientRect();
      const btnRect = document.querySelector('.rx-error-toast-actions button')!.getBoundingClientRect();
      return {
        bodyWidth: bodyRect.width,
        btnWidth: btnRect.width,
        btnHeight: btnRect.height,
        toastRight: toastRect.right,
        btnRight: btnRect.right
      };
    });
    expect(widths.bodyWidth).toBeGreaterThan(150);
    expect(widths.btnHeight).toBeGreaterThanOrEqual(44);
    expect(widths.btnRight).toBeLessThanOrEqual(widths.toastRight + 1);

    // Scroll toast to end with End key if scrollable and confirm end of action text is inside visible bounds.
    await toast.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    const endVisible = await actionBtn.evaluate((btn) => {
      const toastRect = btn.closest('.rx-error-toast')!.getBoundingClientRect();
      const range = document.createRange();
      const textNode = btn.firstChild;
      if (!textNode || textNode.nodeType !== Node.TEXT_NODE) return false;
      const len = textNode.textContent?.length ?? 0;
      range.setStart(textNode, Math.max(0, len - 8));
      range.setEnd(textNode, len);
      const endRect = range.getBoundingClientRect();
      return (
        endRect.width > 0 &&
        endRect.bottom <= toastRect.bottom + 1 &&
        endRect.right <= toastRect.right + 1 &&
        endRect.bottom <= window.innerHeight + 1
      );
    });
    expect(endVisible).toBe(true);

    await actionBtn.click();
    await expect(page.locator('#action-count')).toHaveText('1');
  });

  test('disables toast animation under prefers-reduced-motion: reduce', async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await openHarness(page, { width: 1440, height: 900 });
    await page.locator('#trigger-basic').click();
    const animName = await page.locator('.rx-error-toast').evaluate((el) => getComputedStyle(el).animationName);
    expect(animName).toBe('none');
  });
});

test.describe('T2 migrated management pages (providers, keys, models, proxy pools)', () => {
  test('providers: load/mutation errors use ErrorToast, modal form errors stay inline, same error reappears, different replaces, notice stays banner', async ({ page }) => {
    let providerGetCalls = 0;
    let validateCalls = 0;
    let postConnCalls = 0;
    let deleteCalls = 0;
    let failLoad = true;
    let deleteErr = 'Delete failed once';

    await page.route('**/health', (route) => route.fulfill({ status: 204 }));
    await page.route('**/api/**', async (route) => {
      const req = route.request();
      const pathname = new URL(req.url()).pathname;
      if (pathname === '/api/auth/session') return route.fulfill({ json: {} });
      if (pathname === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'tok' } });
      if (pathname === '/api/settings/require-login') {
        return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
      }
      if (pathname === '/api/health') return route.fulfill({ status: 204 });
      if (pathname === '/api/providers' && req.method() === 'GET') {
        providerGetCalls += 1;
        if (failLoad) return route.fulfill({ status: 500, json: { error: 'Providers load failed' } });
        return route.fulfill({
          json: {
            connections: [
              {
                id: 'conn-1',
                provider: 'openai',
                authType: 'apikey',
                name: 'Primary OpenAI',
                email: null,
                priority: 1,
                isActive: true,
                data: {
                  apiKey: '[REDACTED]',
                  baseUrl: 'https://api.openai.com/v1'
                },
                createdAt: '2026-12-24T00:00:00Z',
                updatedAt: '2026-12-24T00:00:00Z'
              }
            ]
          }
        });
      }
      if (pathname === '/api/providers' && req.method() === 'POST') {
        postConnCalls += 1;
        return route.fulfill({ status: 400, json: { error: 'Host blocked by policy' } });
      }
      if (pathname === '/api/providers/conn-1' && req.method() === 'DELETE') {
        deleteCalls += 1;
        return route.fulfill({ status: 500, json: { error: deleteErr } });
      }
      if (pathname === '/api/providers/validate' && req.method() === 'POST') {
        validateCalls += 1;
        return route.fulfill({ json: { valid: true, status: 200 } });
      }
      if (pathname === '/api/provider-nodes') return route.fulfill({ json: { nodes: [] } });
      if (pathname === '/api/models') return route.fulfill({ json: { aliases: {}, models: [] } });
      return route.fulfill({ status: 404, json: { error: `unexpected ${pathname}` } });
    });

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/dashboard/providers');

    // Load error shows in ErrorToast (not top StatusBanner) and without action button.
    const toast = page.locator('.rx-error-toast');
    await expect(toast).toBeVisible();
    await expect(toast).toContainText('Providers load failed');
    await expect(toast.getByRole('button')).toHaveCount(1);
    await expect(page.locator('.providers-page > .rx-banner.error')).toHaveCount(0);

    // Dismissing triggers no API request.
    const beforeDismissCalls = providerGetCalls;
    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(0);
    expect(providerGetCalls).toBe(beforeDismissCalls);

    // Reload with healthy list and navigate into provider detail.
    failLoad = false;
    await page.waitForLoadState('networkidle');
    const reloadRes = await page.reload({ waitUntil: 'domcontentloaded' });
    if (reloadRes && reloadRes.status() >= 500) {
      throw new Error(`Reload returned ${reloadRes.status()}: ${await reloadRes.text()}`);
    }
    await expect(toast).toHaveCount(0);
    await expect(page.locator('[data-provider-card="openai"]')).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-provider-card="openai"]').click();
    await expect(page.locator('.conn-row', { hasText: 'Primary OpenAI' })).toBeVisible();

    // Modal form error stays inline inside modal, NOT duplicated as ErrorToast.
    await page.getByRole('button', { name: 'Add Connection' }).first().click();
    await page.locator('#conn-name').fill('Bad Conn');
    await page.locator('#conn-base-url').fill('http://127.0.0.1:8080/v1');
    await page.locator('#conn-api-key').fill('sk-test');
    await page.getByRole('button', { name: 'Create Connection' }).click();
    await expect(page.locator('.rx-modal').getByRole('alert')).toContainText('Host blocked by policy');
    expect(postConnCalls).toBe(1);
    await expect(toast).toHaveCount(0);
    await page.locator('.rx-modal').getByRole('button', { name: 'Cancel' }).click();
    await expect(toast).toHaveCount(0);

    // Mutation failure: exact 1 request -> toast -> dismiss -> identical failure reappears -> different replaces.
    const connRow = page.locator('.conn-row', { hasText: 'Primary OpenAI' });
    await connRow.getByRole('button', { name: 'Delete' }).click();
    await expect(toast).toContainText('Delete failed once');
    expect(deleteCalls).toBe(1);
    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(0);
    expect(deleteCalls).toBe(1);

    await connRow.getByRole('button', { name: 'Delete' }).click();
    await expect(toast).toContainText('Delete failed once');
    expect(deleteCalls).toBe(2);

    deleteErr = 'Different delete error';
    await connRow.getByRole('button', { name: 'Delete' }).click();
    await expect(toast).toHaveCount(1);
    await expect(toast).toContainText('Different delete error');
    expect(deleteCalls).toBe(3);

    // Success notice stays in StatusBanner (role="status"), not ErrorToast.
    await connRow.getByRole('button', { name: 'Test' }).click();
    await expect(page.locator('.rx-banner.success[role="status"]')).toBeVisible();
    expect(validateCalls).toBe(1);
    await expect(toast).toHaveCount(0);
  });

  test('keys: in-flight dismiss does not wipe newer error, and navigation away/back does not carry old toast', async ({ page }) => {
    let deleteCount = 0;
    let resolveInFlight!: () => void;
    let catalogPending = false;

    await page.route('**/health', (route) => route.fulfill({ status: 204 }));
    await page.route('**/api/**', async (route) => {
      const req = route.request();
      const pathname = new URL(req.url()).pathname;
      if (pathname === '/api/auth/session') return route.fulfill({ json: {} });
      if (pathname === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'tok' } });
      if (pathname === '/api/settings/require-login') {
        return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
      }
      if (pathname === '/api/health') return route.fulfill({ status: 204 });
      if (pathname === '/api/keys' && req.method() === 'GET') {
        return route.fulfill({
          json: {
            apiKeys: [
              {
                id: 'k1',
                name: 'Key One',
                keyPrefix: 'sk-1',
                isActive: true,
                accessRestricted: true,
                accessAllow: null,
                dailyTokenLimit: null,
                monthlyTokenLimit: null,
                lifetimeTokenLimit: null,
                rpmLimit: 120,
                concurrentLimit: 10,
                usage: { dailyTokens: 0, monthlyTokens: 0, lifetimeTokens: 0 }
              }
            ]
          }
        });
      }
      if (pathname === '/api/keys/k1' && req.method() === 'DELETE') {
        deleteCount += 1;
        return route.fulfill({ status: 500, json: { error: 'First key delete error' } });
      }
      if (pathname === '/api/models' && req.method() === 'GET') {
        if (deleteCount === 1 && !catalogPending) {
          catalogPending = true;
          await new Promise<void>((r) => {
            resolveInFlight = r;
          });
          return route.fulfill({ status: 500, json: { error: 'Newer in-flight catalog error' } });
        }
        return route.fulfill({ json: { aliases: {}, models: [] } });
      }
      if (pathname === '/api/combos') return route.fulfill({ json: { combos: [] } });
      if (pathname === '/api/providers') return route.fulfill({ json: { connections: [] } });
      if (pathname === '/api/provider-nodes') return route.fulfill({ json: { nodes: [] } });
      return route.fulfill({ status: 404, json: { error: `unexpected ${pathname}` } });
    });

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/dashboard/keys');
    const row = page.locator('[data-key-row="Key One"]');
    await expect(row).toBeVisible({ timeout: 15_000 });

    await row.getByRole('button', { name: 'Delete Key One' }).click();
    const toast = page.locator('.rx-error-toast');
    await expect(toast).toContainText('First key delete error');
    expect(deleteCount).toBe(1);

    // Trigger an in-flight request (access picker catalog), dismiss the active error while it is
    // still in-flight, and verify the newer error still appears when the in-flight request fails.
    await row.getByRole('button', { name: 'Add combo or model' }).click();
    await expect.poll(() => catalogPending).toBe(true);
    await page.getByRole('button', { name: 'Close modal' }).click();
    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(0);
    resolveInFlight();
    await expect(toast).toContainText('Newer in-flight catalog error');

    // Navigating away and back does not carry over the old toast.
    await page.getByRole('link', { name: 'Combos & Model Alias' }).click();
    await expect(page).toHaveURL(/\/dashboard\/models$/);
    await expect(toast).toHaveCount(0);
    await page.getByRole('link', { name: 'API Keys' }).click();
    await expect(page).toHaveURL(/\/dashboard\/keys$/);
    await expect(toast).toHaveCount(0);
  });

  test('models & proxy pools: load/mutation errors use ErrorToast, dismiss makes zero API calls, notice stays StatusBanner', async ({ page }) => {
    let comboDeleteCalls = 0;
    let poolCreateCalls = 0;
    let failPoolCreate = true;

    await page.route('**/health', (route) => route.fulfill({ status: 204 }));
    await page.route('**/api/**', async (route) => {
      const req = route.request();
      const pathname = new URL(req.url()).pathname;
      if (pathname === '/api/auth/session') return route.fulfill({ json: {} });
      if (pathname === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'tok' } });
      if (pathname === '/api/settings/require-login') {
        return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
      }
      if (pathname === '/api/health') return route.fulfill({ status: 204 });
      if (pathname === '/api/models') return route.fulfill({ json: { aliases: {}, models: [] } });
      if (pathname === '/api/combos' && req.method() === 'GET') {
        return route.fulfill({
          json: { combos: [{ id: 'c1', name: 'combo-a', kind: 'fallback', models: ['openai/gpt-4o'] }] }
        });
      }
      if (pathname === '/api/combos/c1' && req.method() === 'DELETE') {
        comboDeleteCalls += 1;
        return route.fulfill({ status: 500, json: { error: 'Combo delete failed' } });
      }
      if (pathname === '/api/proxy-pools' && req.method() === 'GET') {
        return route.fulfill({ json: { proxyPools: [] } });
      }
      if (pathname === '/api/proxy-pools' && req.method() === 'POST') {
        poolCreateCalls += 1;
        if (failPoolCreate) {
          return route.fulfill({ status: 400, json: { error: 'Loopback proxy rejected' } });
        }
        return route.fulfill({
          json: {
            proxyPool: {
              id: 'pool-1',
              isActive: true,
              testStatus: null,
              data: { proxyUrl: 'https://93.184.216.34:8443' }
            }
          }
        });
      }
      return route.fulfill({ status: 404, json: { error: `unexpected ${pathname}` } });
    });

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/dashboard/models');
    const comboRow = page.locator('[data-combo-row="combo-a"]');
    await expect(comboRow).toBeVisible({ timeout: 15_000 });
    await comboRow.getByRole('button', { name: /delete/i }).click();
    const toast = page.locator('.rx-error-toast');
    await expect(toast).toContainText('Combo delete failed');
    expect(comboDeleteCalls).toBe(1);
    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(0);
    expect(comboDeleteCalls).toBe(1);

    await page.goto('/dashboard/proxy-pools');
    await page.locator('#pool-id').fill('pool-bad');
    await page.locator('#pool-url').fill('http://127.0.0.1:8080');
    await page.getByRole('button', { name: 'Create Proxy Pool' }).click();
    await expect(toast).toContainText('Loopback proxy rejected');
    expect(poolCreateCalls).toBe(1);
    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(0);
    expect(poolCreateCalls).toBe(1);

    failPoolCreate = false;
    await page.locator('#pool-id').fill('pool-1');
    await page.locator('#pool-url').fill('https://93.184.216.34:8443');
    await page.getByRole('button', { name: 'Create Proxy Pool' }).click();
    await expect(page.locator('.rx-banner.success[role="status"]')).toBeVisible();
    expect(poolCreateCalls).toBe(2);
    await expect(toast).toHaveCount(0);
  });
});

test.describe('T3 console log error priority and SSE lifecycle', () => {
  test('prioritizes loadError over ui.errorMsg, reveals action error on dismiss, re-shows identical failure, preserves SSE status and unmount close', async ({ page }) => {
    let clearCalls = 0;
    let failClear = true;

    await page.addInitScript(() => {
      const tracker = { created: 0, closed: 0, last: null as unknown };
      class MockEventSource {
        onmessage: ((event: { data: string }) => void) | null = null;
        onopen: (() => void) | null = null;
        onerror: (() => void) | null = null;
        constructor(public url: string) {
          tracker.created += 1;
          tracker.last = this;
          setTimeout(() => {
            this.onerror?.();
          }, 20);
        }
        addEventListener() {}
        close() {
          tracker.closed += 1;
        }
      }
      Object.assign(window, { EventSource: MockEventSource, __sseTracker: tracker });
    });

    await page.route('**/api/**', async (route) => {
      const req = route.request();
      const pathname = new URL(req.url()).pathname;
      if (pathname === '/api/auth/session') return route.fulfill({ json: {} });
      if (pathname === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'tok' } });
      if (pathname === '/api/settings/require-login') {
        return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
      }
      if (pathname === '/api/health') return route.fulfill({ status: 204 });
      if (pathname === '/api/console-logs' && req.method() === 'GET') {
        return route.fulfill({ status: 500, json: { error: 'Console log load failed' } });
      }
      if (pathname === '/api/console-logs' && req.method() === 'DELETE') {
        clearCalls += 1;
        if (failClear) {
          return route.fulfill({ status: 500, json: { error: 'Clear log failed' } });
        }
        return route.fulfill({ json: { cleared: true } });
      }
      if (pathname === '/api/keys') return route.fulfill({ json: { apiKeys: [] } });
      return route.fulfill({ status: 404, json: { error: `unexpected ${pathname}` } });
    });

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/dashboard/console-log');

    // Load failure produces one persistent ErrorToast; SSE reconnecting stays in .cl-conn.
    const toast = page.locator('.rx-error-toast');
    await expect(toast).toBeVisible({ timeout: 15_000 });
    await expect(toast).toHaveCount(1);
    await expect(toast).toContainText('Console log load failed');
    await expect(toast.getByRole('button')).toHaveCount(1);
    await expect(page.locator('.cl-page > .rx-banner.error')).toHaveCount(0);
    await expect(page.locator('.cl-conn')).toContainText('Reconnecting');

    // Clear failure while loadError is active keeps priority on loadError without stacking two toasts.
    await page.getByRole('button', { name: 'Clear console log' }).click();
    await expect.poll(() => clearCalls).toBe(1);
    await expect(toast).toHaveCount(1);
    await expect(toast).toContainText('Console log load failed');

    // Dismissing loadError reveals the still-relevant clear action error instead of hiding it.
    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(1);
    await expect(toast).toContainText('Clear log failed');

    // Dismissing the clear error closes the toast without calling DELETE again.
    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(0);
    expect(clearCalls).toBe(1);

    // Repeating the exact same clear failure shows the toast again.
    await page.getByRole('button', { name: 'Clear console log' }).click();
    await expect(toast).toContainText('Clear log failed');
    expect(clearCalls).toBe(2);

    // Successful clear shows notice in StatusBanner and clears the error toast.
    failClear = false;
    await page.getByRole('button', { name: 'Clear console log' }).click();
    await expect(page.locator('.rx-banner.success[role="status"]')).toContainText('Console log cleared.');
    await expect(toast).toHaveCount(0);
    expect(clearCalls).toBe(3);

    // Navigating away closes the SSE subscription cleanly.
    await page.getByRole('link', { name: 'API Keys' }).click();
    await expect(page).toHaveURL(/\/dashboard\/keys$/);
    const sseStats = await page.evaluate(
      () => (window as unknown as { __sseTracker: { created: number; closed: number } }).__sseTracker
    );
    expect(sseStats.created).toBeGreaterThanOrEqual(1);
    expect(sseStats.closed).toBeGreaterThanOrEqual(1);
  });
});

test.describe('T4 settings page migration with isolated backup modal and privacy inline errors', () => {
  test('settings: top-level save/load errors use ErrorToast, backup modal and privacy errors stay inline without duplicating toast', async ({ page }) => {
    let patchSettingsCalls = 0;
    let exportCalls = 0;
    let failSettingsSave = true;
    let failPrivacySave = false;

    await page.route('**/api/**', async (route) => {
      const req = route.request();
      const pathname = new URL(req.url()).pathname;
      if (pathname === '/api/auth/session') return route.fulfill({ json: {} });
      if (pathname === '/api/auth/csrf') return route.fulfill({ json: { csrfToken: 'tok' } });
      if (pathname === '/api/settings/require-login') {
        return route.fulfill({ json: { requireLogin: false, isDefaultPassword: false } });
      }
      if (pathname === '/api/health') return route.fulfill({ status: 204 });
      if (pathname === '/api/settings' && req.method() === 'GET') {
        return route.fulfill({
          json: {
            fallbackStrategy: 'fallback',
            mitmSudoConfigured: false,
            privacyFirewall: {
              mode: 'log_only',
              categories: {
                email: 'log_only',
                phone: 'log_only',
                nik: 'log_only',
                card: 'log_only',
                ip: 'log_only',
                credential: 'block'
              }
            }
          }
        });
      }
      if (pathname === '/api/settings' && req.method() === 'PATCH') {
        patchSettingsCalls += 1;
        const body = req.postDataJSON() as Record<string, unknown>;
        if ('privacyFirewall' in body && failPrivacySave) {
          return route.fulfill({ status: 400, json: { error: 'Privacy save rejected' } });
        }
        if (failSettingsSave && !('privacyFirewall' in body)) {
          return route.fulfill({ status: 500, json: { error: 'Settings save failed' } });
        }
        return route.fulfill({ json: {} });
      }
      if (pathname === '/api/pricing/sync') {
        return route.fulfill({
          json: {
            enabled: false,
            intervalHours: 24,
            lastSyncedAt: null,
            modelCount: 0,
            lastError: null,
            running: false
          }
        });
      }
      if (pathname === '/api/monitoring/history') {
        return route.fulfill({
          json: {
            storedRequests: 0,
            capacity: 100,
            checkpointBytes: 0,
            maxBytes: 1048576,
            lastSavedAtMs: null,
            lastCleanupAtMs: null,
            status: 'empty',
            error: null
          }
        });
      }
      if (pathname === '/api/settings/database' && req.method() === 'GET') {
        exportCalls += 1;
        return route.fulfill({ status: 401, json: { error: 'Wrong backup password' } });
      }
      if (pathname === '/api/settings/database' && req.method() === 'POST') {
        return route.fulfill({ json: { imported: true } });
      }
      return route.fulfill({ status: 404, json: { error: `unexpected ${pathname}` } });
    });

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/dashboard/settings');
    await expect(page.getByRole('button', { name: 'Save Settings' })).toBeVisible({ timeout: 15_000 });

    const toast = page.locator('.rx-error-toast');

    // Top-level Save Settings failure uses ErrorToast (not top-level error banner), dismiss makes 0 API calls.
    await page.getByRole('button', { name: 'Save Settings' }).click();
    await expect(toast).toBeVisible();
    await expect(toast).toContainText('Settings save failed');
    await expect(toast.getByRole('button')).toHaveCount(1);
    await expect(page.locator('.settings-page > .rx-banner.error')).toHaveCount(0);
    expect(patchSettingsCalls).toBe(1);

    await toast.locator('.rx-error-toast-close').click();
    await expect(toast).toHaveCount(0);
    expect(patchSettingsCalls).toBe(1);

    // Re-triggering identical failure shows ErrorToast again; succeeding clears toast and shows StatusBanner.
    await page.getByRole('button', { name: 'Save Settings' }).click();
    await expect(toast).toContainText('Settings save failed');
    expect(patchSettingsCalls).toBe(2);

    failSettingsSave = false;
    await page.getByRole('button', { name: 'Save Settings' }).click();
    await expect(page.locator('.settings-page > .rx-banner.success[role="status"]')).toContainText(
      'Saved server settings.'
    );
    await expect(toast).toHaveCount(0);
    expect(patchSettingsCalls).toBe(3);

    // Backup export modal failure stays inline inside the modal, never duplicating an ErrorToast.
    await page.getByRole('button', { name: 'Download Backup' }).click();
    const dialog = page.getByRole('dialog', { name: 'Download Backup' });
    await expect(dialog).toBeVisible();
    await dialog.locator('#reauth-password').fill('wrong-pass');
    await dialog.locator('#backup-passphrase').fill('valid-twelve-char-pass');
    await dialog.getByRole('button', { name: 'Export Database' }).click();
    await expect(dialog.getByRole('alert')).toContainText('Wrong backup password');
    expect(exportCalls).toBe(1);
    await expect(toast).toHaveCount(0);
    await dialog.getByRole('button', { name: 'Close', exact: true }).click();
    await expect(toast).toHaveCount(0);

    // Backup import success closes modal and promotes notice to page-level StatusBanner.
    await page.getByRole('button', { name: 'Import Backup' }).click();
    const importDialog = page.getByRole('dialog', { name: 'Import Backup' });
    await importDialog
      .locator('#db-import-json')
      .fill(JSON.stringify({ providerConnections: [], providerNodes: [], apiKeys: [], combos: [] }));
    await importDialog.locator('#reauth-password').fill('valid-pass');
    await importDialog.getByRole('button', { name: 'Import Database Atomically' }).click();
    await expect(importDialog).toHaveCount(0);
    await expect(page.locator('.settings-page > .rx-banner.success[role="status"]')).toContainText(
      'Imported encrypted database snapshot atomically.'
    );
    await expect(toast).toHaveCount(0);

    // Privacy Firewall failure stays inline in PrivacyFirewallCard without duplicating ErrorToast.
    failPrivacySave = true;
    await page.getByRole('button', { name: 'Save privacy settings' }).click();
    await expect(page.locator('.privacy-error[role="alert"]')).toContainText('Privacy save rejected');
    await expect(toast).toHaveCount(0);
  });
});
