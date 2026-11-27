import { expect, test } from '@playwright/test';

test('a mobile brief can set its UTC deadline by keyboard or calendar and recover from an invalid date', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 650 });
  await page.clock.setFixedTime(new Date('2032-02-28T12:00:00Z'));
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
  expect(await date.evaluate((el) => new FormData(el.form).get('deadline'))).toBe('2032-03-01');

  const trigger = date.locator('..').getByRole('button', { name: 'Open calendar' });
  await trigger.click();
  await calendar.getByRole('button', { name: 'Next month' }).click();
  await page.keyboard.press('Escape');
  await expect(date).toHaveValue('2032-03-01');
  await expect(trigger).toBeFocused();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
