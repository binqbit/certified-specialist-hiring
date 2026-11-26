import { test, expect } from '@playwright/test';

async function expectFooter(page) {
  const footer = page.getByRole('contentinfo');
  await expect(footer).toHaveCount(1);
  const sections = {
    Marketplace: [
      ['Specialist directory', '/'],
      ['Qualification guide', '/guide'],
      ['My workspace', '/workspace'],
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
  await page.goto('/');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Specialist directory');
  await expect(page).toHaveURL('/');
  await expectFooter(page);
  const footer = page.getByRole('contentinfo');
  await footer.getByRole('link', { name: 'Privacy policy' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Privacy policy');
  await page.getByRole('navigation', { name: 'On this page' }).getByRole('link', { name: 'Cookies and browser storage' }).click();
  await expect(page).toHaveURL('/privacy/#browser');
  await expect(page.locator('h2:target')).toHaveText('Cookies and browser storage');
  await footer.getByRole('link', { name: 'Qualification guide' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Qualification guide');
  await expect(page).toHaveURL('/guide');
  await expect(page.getByRole('heading', { name: 'Recommended programmes' })).toBeVisible();
  await footer.getByRole('link', { name: 'My workspace' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('My workspace');
  await expect(page).toHaveURL('/workspace');
  await expect(page.getByRole('button', { name: 'Open workspace' })).toBeVisible();
});

test('a browse-only deployment keeps public services usable and explains private links', async ({ page }) => {
  await page.route('**/api/session', route => route.fulfill({
    json: { actor: null, localPersonas: [], walletNetwork: null },
  }));
  await page.goto('/');
  const service = page.getByRole('link', { name: 'CSV data quality review', exact: true });
  await expect(service).toBeVisible();
  await expect(page.getByRole('button', { name: 'Sign in' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Create a brief' })).toHaveCount(0);
  await service.click();
  await expect(page.getByText('This workspace is open for browsing only.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Share a brief' })).toHaveCount(0);
  await page.getByRole('contentinfo').getByRole('link', { name: 'My workspace' }).click();
  await expect(page.getByRole('heading', { name: 'This workspace is browse-only' })).toBeVisible();
  await page.getByRole('link', { name: 'Browse directory' }).click();
  await expect(service).toBeVisible();
});

test('bookmarks from the hash router open the clean page and preserve its search', async ({ page }) => {
  await page.goto('/terms/');
  await page.goto('/#/directory?q=CSV');
  await expect(page.getByRole('searchbox')).toHaveValue('CSV');
  await expect(page).toHaveURL('/?q=CSV');
  await page.goBack();
  await expect(page).toHaveURL('/terms/');
  await page.goForward();
  await expect(page.getByRole('searchbox')).toHaveValue('CSV');

  await page.goto('/#/offers/sample-data-quality?q=CSV');
  const title = page.getByRole('heading', { name: 'CSV data quality review', level: 1 });
  await expect(title).toBeVisible();
  await expect(page).toHaveURL('/offers/sample-data-quality?q=CSV');
  const response = await page.reload();
  expect(response.status()).toBe(200);
  await expect(title).toBeVisible();
  await page.getByRole('main').getByRole('link', { name: 'Directory', exact: true }).click();
  await expect(page).toHaveURL('/?q=CSV');
  await expect(page.getByRole('searchbox')).toHaveValue('CSV');
});

test('unknown web paths, API endpoints and missing assets return HTTP 404', async ({ request }) => {
  for (const path of ['/missing-page', '/offers/sample-data-quality/unknown', '/api/missing-endpoint', '/assets/missing.js']) {
    const response = await request.get(path, { headers: { Accept: 'text/html' } });
    expect(response.status(), path).toBe(404);
  }
});

test('page aliases redirect to the clean path with its original query', async ({ request }) => {
  for (const [alias, canonical] of [
    ['/directory', '/'],
    ['/index.html', '/'],
    ['/workspace/offers/', '/workspace/offers'],
    ['/privacy', '/privacy/'],
    ['/terms/index.html', '/terms/'],
    ['/how-it-works/index.html', '/how-it-works/'],
  ]) {
    const query = '?source=a%2Fb&source=second';
    const response = await request.head(alias + query, { maxRedirects: 0 });
    expect(response.status(), alias).toBe(308);
    expect(response.headers().location).toBe(canonical + query);
  }
});
