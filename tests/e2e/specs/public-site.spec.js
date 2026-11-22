import { test, expect } from '@playwright/test';

async function expectFooter(page) {
  const footer = page.getByRole('contentinfo');
  await expect(footer).toHaveCount(1);
  const sections = {
    Marketplace: [
      ['Specialist directory', '/#/directory'],
      ['Qualification guide', '/#/guide'],
      ['My workspace', '/#/workspace'],
    ],
    Help: [
      ['How it works', '/how-it-works/'],
      ['binqbit@gmail.com', 'mailto:binqbit@gmail.com'],
    ],
    Legal: [
      ['Privacy policy', '/privacy/'],
      ['Terms of use', '/terms/'],
    ],
  };
  for (const [name, links] of Object.entries(sections)) {
    const nav = footer.getByRole('navigation', { name, exact: true });
    for (const [label, href] of links) {
      const link = nav.getByRole('link', { name: label, exact: true });
      await expect(link).toBeVisible();
      await expect(link).toHaveAttribute('href', href);
    }
  }
  const outsideViewport = await footer.getByRole('link').evaluateAll(links => links
    .filter(link => {
      const { left, right } = link.getBoundingClientRect();
      return left < 0 || right > document.documentElement.clientWidth;
    })
    .map(link => link.textContent.trim()));
  expect(outsideViewport).toEqual([]);
}

test('public information and contact are accessible without JavaScript or an account on mobile', async ({ browser, baseURL }) => {
  const context = await browser.newContext({ javaScriptEnabled: false, baseURL, viewport: { width: 320, height: 700 } });
  try {
    const page = await context.newPage();
    await page.goto('/');
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Certified Specialist Hiring');
    await expectFooter(page);

    for (const [path, title] of [
      ['/how-it-works/', 'How Certified works'],
      ['/privacy/', 'Privacy policy'],
      ['/terms/', 'Terms of use'],
    ]) {
      const response = await page.goto(path);
      expect(response.status()).toBe(200);
      await expect(page.locator('html')).toHaveAttribute('lang', 'en');
      await expect(page.getByRole('heading', { level: 1 })).toHaveText(title);
      await expect(page.getByRole('article')).toBeVisible();
      await expectFooter(page);
      await expect(page.getByRole('contentinfo').locator('a[aria-current="page"]')).toHaveAttribute('href', path);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    }
  } finally { await context.close(); }
});

test('footer connects the directory, public policy, qualifications and private workspace', async ({ page }) => {
  await page.goto('/#/directory');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Specialist directory');
  await expectFooter(page);
  const footer = page.getByRole('contentinfo');
  await footer.getByRole('link', { name: 'Privacy policy' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Privacy policy');
  await footer.getByRole('link', { name: 'Qualification guide' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Qualification guide');
  await expect(page.getByRole('heading', { name: 'Recommended programmes' })).toBeVisible();
  await footer.getByRole('link', { name: 'My workspace' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('My workspace');
  await expect(page.getByRole('button', { name: 'Open workspace' })).toBeVisible();
});
