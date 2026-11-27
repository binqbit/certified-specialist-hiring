import { expect, test } from '@playwright/test';

test('clearing directory search preserves specialty and returns focus to search', async ({ page }) => {
  await page.goto('/?specialty=Data+quality&q=csv');
  await page.getByRole('button', { name: 'Clear search' }).click();
  await expect(page.getByRole('searchbox')).toHaveValue('');
  await expect(page.getByRole('searchbox')).toBeFocused();
  await expect(page.getByRole('combobox', { name: 'Specialty' })).toContainText('Data quality');
  expect(new URL(page.url()).searchParams.has('q')).toBe(false);
});

test('offer controls preserve keyboard, decimal steps, bounds and field validation', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 800 });
  await page.goto('/');
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await page.getByRole('dialog').getByRole('button', { name: /Olena Kovalenko/ }).click();
  await page.goto('/offers/new');
  const publish = page.getByRole('checkbox', { name: /Publish in directory/ });
  await expect(publish).not.toBeChecked();
  await expect(publish).toHaveCSS('appearance', 'none');
  await publish.focus();
  await page.keyboard.press('Space');
  await expect(publish).toBeChecked();
  await page.getByRole('button', { name: 'Add deadline rate' }).click();
  const percent = page.getByRole('spinbutton', { name: 'Percentage of base rate' });
  const steps = page.locator('.field').filter({ has: percent });
  await percent.fill('0.01');
  await expect(steps.getByRole('button', { name: 'Decrease' })).toBeDisabled();
  await steps.getByRole('button', { name: 'Increase' }).click();
  await expect(percent).toHaveValue('0.02');
  await percent.press('ArrowUp');
  await expect(percent).toHaveValue('0.03');
  await steps.getByRole('button', { name: 'Decrease' }).click();
  await expect(percent).toHaveValue('0.02');
  await page.getByRole('button', { name: 'Save published offer' }).click();
  const title = page.getByRole('textbox', { name: 'Service title' });
  await expect(title).toBeFocused();
  await expect(title).toHaveAttribute('aria-invalid', 'true');
  await expect(title).toHaveAccessibleDescription(/.+/);
  await title.fill('Quarterly review');
  await expect(title).not.toHaveAttribute('aria-invalid', 'true');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
