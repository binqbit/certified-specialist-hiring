import { test, expect } from '@playwright/test';

const title = 'CSV data quality review';

async function photoFile(page, type, color) {
  const encoded = await page.evaluate(({ type, color }) => {
    const canvas = document.createElement('canvas');
    canvas.width = 80;
    canvas.height = 40;
    const ctx = canvas.getContext('2d');
    ctx.fillStyle = color;
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    return canvas.toDataURL(type).split(',')[1];
  }, { type, color });
  return { name: 'photo.' + type.split('/')[1], mimeType: type, buffer: Buffer.from(encoded, 'base64') };
}

async function expectPhoto(container, url) {
  const img = container.locator('img').filter({ visible: true });
  await expect(img).toHaveAttribute('src', url);
  await expect.poll(() => img.evaluate(el => [el.naturalWidth, el.naturalHeight])).toEqual([256, 256]);
}

test('specialist can change a public profile photo and restore the initials', async ({ page, browser, baseURL }) => {
  const visitor = await browser.newPage({ baseURL });
  let restoreInitials = false;
  try {
    await page.goto('/');
    await page.getByRole('button', { name: 'Sign in', exact: true }).click();
    await page.getByRole('dialog').getByRole('button', { name: /Olena Kovalenko/ }).click();
    await expect(page.getByRole('button', { name: 'Olena Kovalenko', exact: true })).toBeVisible();
    await page.getByRole('banner').getByRole('link', { name: 'My workspace', exact: true }).click();
    await page.getByRole('link', { name: 'My offers', exact: true }).click();
    const editor = page.getByRole('region', { name: 'Profile photo' });
    const input = editor.getByLabel('Choose profile photo');
    await expect(editor.getByText('OK', { exact: true })).toBeVisible();

    async function upload(type, color) {
      const file = await photoFile(page, type, color);
      const saved = page.waitForResponse(r =>
        r.url().endsWith('/api/profile/avatar') && r.request().method() === 'PUT');
      await input.setInputFiles(file);
      const response = await saved;
      expect(response.status()).toBe(200);
      return (await response.json()).avatarUrl;
    }

    restoreInitials = true;
    const first = await upload('image/jpeg', '#f08844');
    await expectPhoto(editor, first);
    await input.setInputFiles({ name: 'notes.txt', mimeType: 'text/plain', buffer: Buffer.from('not a photo') });
    await expect(editor.getByRole('alert')).toContainText('Choose a JPEG, PNG or WebP image.');
    await expectPhoto(editor, first);
    await page.reload();
    await expectPhoto(editor, first);
    const activeAccount = page.getByRole('button', { name: 'Olena Kovalenko', exact: true });
    await expectPhoto(activeAccount, first);
    await activeAccount.click();
    const picker = page.getByRole('dialog');
    await expectPhoto(picker.getByRole('button', { name: /Olena Kovalenko/ }), first);
    await expect(picker.getByRole('button', { name: /Daniel Okafor/ }).getByText('DO', { exact: true })).toBeVisible();
    await page.keyboard.press('Escape');
    await visitor.goto('/');
    const card = visitor.getByRole('article').filter({ has: visitor.getByRole('link', { name: title, exact: true }) });
    await expectPhoto(card, first);
    const other = visitor.getByRole('article').filter({ hasText: 'Daniel Okafor' }).first();
    await expect(other.getByText('DO', { exact: true })).toBeVisible();
    await card.getByRole('link', { name: title }).click();
    await expectPhoto(visitor.getByRole('main'), first);

    const next = await upload('image/webp', '#2266cc');
    expect(next).not.toBe(first);
    await expectPhoto(editor, next);
    await visitor.reload();
    await expectPhoto(visitor.getByRole('main'), next);
    await visitor.route('**/api/avatars/**', route => route.fulfill({ status: 404 }));
    await visitor.reload();
    await expect(visitor.getByRole('main').getByText('OK', { exact: true })).toBeVisible();
    await expect(visitor.getByRole('main').locator('img')).toBeHidden();
    await visitor.unroute('**/api/avatars/**');

    await editor.getByRole('button', { name: 'Remove photo', exact: true }).click();
    await expect(editor.getByRole('button', { name: 'Upload photo', exact: true })).toBeVisible();
    await expect(editor.getByText('OK', { exact: true })).toBeVisible();
    await expect(editor.locator('img')).toHaveCount(0);
    restoreInitials = false;
    await visitor.goto('/');
    await expect(card.getByText('Olena Kovalenko', { exact: true })).toBeVisible();
    await expect(visitor.locator('main a[href^="/accounts/"]')).toHaveCount(0);
    await expect(card.getByText('OK', { exact: true })).toBeVisible();
    await card.getByRole('link', { name: title }).click();
    await expect(visitor.getByRole('main').getByText('OK', { exact: true })).toBeVisible();
  } finally {
    if (restoreInitials) {
      await page.request.delete('/api/profile/avatar', {
        headers: { 'X-CSH-Actor': 'local:specialist', 'X-CSH-Request': '1', Origin: baseURL },
      });
    }
    await visitor.close();
  }
});
