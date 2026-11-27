import { expect, test } from '@playwright/test';

async function openBrief(page) {
  await page.route('**/api/session', (route) =>
    route.fulfill({
      json: {
        actor: { id: 'local:client', name: 'Maya Chen' },
        localPersonas: [],
        walletNetwork: null,
      },
    }),
  );
  await page.goto('/briefs/new');
  await page.getByRole('heading', { name: 'Create a brief' }).waitFor();
  await page.evaluate(() => document.fonts.ready);
}

test('a mobile brief can set its UTC deadline by keyboard or calendar and recover from an invalid date', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 650 });
  await page.clock.setFixedTime(new Date('2032-02-28T12:00:00Z'));
  await openBrief(page);
  const date = page.getByRole('textbox', { name: 'Deadline (UTC)', exact: true });
  const calendar = page.getByRole('dialog', { name: 'Deadline (UTC)' });
  await date.fill('2032-02-30');
  await date.press('Tab');
  await expect(date).toHaveAttribute('aria-invalid', 'true');
  expect(await date.evaluate((el) => el.checkValidity())).toBe(false);
  await date.fill('2032-02-27');
  await expect(date).toHaveAccessibleDescription(/on or after 2032-02-28/);
  await date.fill('2032-02-28');
  await date.press('Alt+ArrowDown');
  const saturday = calendar.getByRole('button', { name: 'Saturday, February 28, 2032' });
  await expect(saturday).toBeFocused();
  await expect(calendar.getByRole('button', { name: 'Friday, February 27, 2032' })).toBeDisabled();
  await expect(calendar.getByRole('button', { name: 'Previous month' })).toBeDisabled();
  await saturday.press('ArrowRight');
  await expect(calendar.getByRole('button', { name: 'Sunday, February 29, 2032' })).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(calendar.getByRole('button', { name: 'Monday, March 1, 2032' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(calendar).toHaveCount(0);
  await expect(date).toHaveValue('2032-03-01');
  await expect(date).toBeFocused();
  expect(await date.evaluate((el) => new FormData(el.form).get('deadline'))).toBe('2032-03-01');

  const trigger = date.locator('..').getByRole('button', { name: 'Open calendar' });
  await trigger.click();
  await calendar.getByRole('button', { name: 'Next month' }).click();
  await page.keyboard.press('Escape');
  await expect(date).toHaveValue('2032-03-01');
  await expect(trigger).toBeFocused();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

async function expectAnchored(page, date, calendar, side) {
  await expect(calendar).toBeVisible();
  await expect(async () => {
    const anchor = await date.boundingBox();
    const popup = await calendar.boundingBox();
    expect(anchor).not.toBeNull();
    expect(popup).not.toBeNull();
    const viewport = page.viewportSize();
    const gap = side === 'below'
      ? popup.y - (anchor.y + anchor.height)
      : anchor.y - (popup.y + popup.height);
    expect(gap).toBeGreaterThanOrEqual(-1);
    expect(gap).toBeLessThan(16);
    expect(popup.x).toBeGreaterThanOrEqual(0);
    expect(popup.y).toBeGreaterThanOrEqual(0);
    expect(popup.x + popup.width).toBeLessThanOrEqual(viewport.width + 1);
    expect(popup.y + popup.height).toBeLessThanOrEqual(viewport.height + 1);
    // The trigger is at the field's right edge. On a phone the popup may need
    // to move slightly inward for its left edge to clear the viewport.
    const maxLeft = viewport.width - popup.width;
    const alignedLeft = Math.max(0, Math.min(anchor.x + anchor.width - popup.width, maxLeft));
    const nearEdge = alignedLeft < 16 || maxLeft - alignedLeft < 16;
    expect(Math.abs(popup.x - alignedLeft)).toBeLessThan(nearEdge ? 16 : 2);
  }).toPass({ timeout: 3000 });
}

for (const width of [1280, 320]) {
  test(`deadline calendar follows its field while scrolling at ${width}px`, async ({ page }) => {
    const height = 740;
    await page.setViewportSize({ width, height });
    await openBrief(page);
    await page.getByText('Specialist matching preferences', { exact: false }).click();
    const date = page.getByRole('textbox', { name: 'Deadline (UTC)', exact: true });
    const trigger = date.locator('..').getByRole('button', { name: 'Open calendar' });
    const calendar = page.getByRole('dialog', { name: 'Deadline (UTC)' });
    await date.evaluate(el => window.scrollBy(0, el.getBoundingClientRect().top - 140));
    await trigger.click();
    await expectAnchored(page, date, calendar, 'below');
    await date.evaluate((el, y) => window.scrollBy(0, el.getBoundingClientRect().top - y), height - 100);
    await expectAnchored(page, date, calendar, 'above');
    await trigger.click();
    await expect(calendar).toHaveCount(0);
    await expect(trigger).toBeFocused();

    await date.evaluate(el => window.scrollBy(0, el.getBoundingClientRect().top - 220));
    await trigger.click();
    const budget = page.getByRole('textbox', { name: 'Private budget limit (CCD)', exact: true });
    await budget.click();
    await expect(calendar).toHaveCount(0);
    await expect(budget).toBeFocused();
  });
}

test('keyboard selection stays visible inside a height-constrained calendar', async ({ page }) => {
  await page.setViewportSize({ width: 500, height: 320 });
  await page.clock.setFixedTime(new Date('2032-12-01T12:00:00Z'));
  await openBrief(page);
  const date = page.getByRole('textbox', { name: 'Deadline (UTC)', exact: true });
  const calendar = page.getByRole('dialog', { name: 'Deadline (UTC)' });
  await date.fill('2032-12-30');
  await date.evaluate(el => window.scrollBy(0, el.getBoundingClientRect().top - 130));
  const anchorY = (await date.boundingBox()).y;
  await date.press('Alt+ArrowDown');
  await expectAnchored(page, date, calendar, 'below');

  async function expectDayInView(name) {
    const day = calendar.getByRole('button', { name });
    await expect(day).toBeFocused();
    await expect(async () => {
      const region = await calendar.boundingBox();
      const button = await day.boundingBox();
      expect(button.y).toBeGreaterThanOrEqual(region.y);
      expect(button.y + button.height).toBeLessThanOrEqual(region.y + region.height);
    }).toPass({ timeout: 3000 });
  }
  await expectDayInView('Thursday, December 30, 2032');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await expectDayInView('Saturday, January 1, 2033');
  expect(Math.abs((await date.boundingBox()).y - anchorY)).toBeLessThan(1);
  await page.keyboard.press('Enter');
  await expect(date).toHaveValue('2033-01-01');
});
