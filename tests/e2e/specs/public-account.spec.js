import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';

const { buyer, specialist } = JSON.parse(
  readFileSync(
    new URL('../../fixtures/wallet/funding-review.json', import.meta.url),
  ),
).review;
// Alias 7 of the specialist in the shared funding fixture.
const alias = '2y57FyMyqAfY7X1SuSWJ5VMt1Z3ZgxbKt9w5mGoTwiYBeqaVh6';
const offer = {
  id: 'quality-review',
  ownerId: 'wallet:testnet:' + specialist,
  ownerName: specialist,
  ownerAvatarUrl: null,
  title: 'Independent quality review',
  specialty: 'Data quality',
  description: 'Review the supplied data.',
  hourlyRateMicroCcd: 7000000,
  qualifications: [],
  published: true,
  revision: 1,
};

test('visitors can find either participant by wallet address and share the canonical profile', async ({
  page,
}) => {
  await page.route('**/api/session', (route) =>
    route.fulfill({
      json: { actor: null, localPersonas: [], walletNetwork: null },
    }),
  );
  await page.route('**/api/chain', (route) =>
    route.fulfill({ json: { configured: false } }),
  );
  await page.route('**/api/offers', (route) =>
    route.fulfill({ json: [offer] }),
  );
  await page.route('**/api/offers/quality-review', (route) =>
    route.fulfill({ json: offer }),
  );
  await page.route('**/api/accounts/*', (route) => {
    const address = new URL(route.request().url()).pathname.split('/').at(-1);
    if (![buyer, specialist, alias].includes(address))
      return route.fulfill({
        status: 400,
        json: { error: 'Invalid Concordium account address.' },
      });
    return route.fulfill({
      json: {
        address: address === alias ? specialist : address,
        network: 'testnet',
        avatarUrl: null,
        offers: address === buyer ? [] : [offer],
      },
    });
  });

  await page.goto('/');
  await page.getByRole('link', { name: specialist, exact: true }).click();
  await expect(page).toHaveURL('/accounts/' + specialist);
  await page.getByRole('link', { name: new RegExp(offer.title) }).click();
  await expect(page.getByRole('heading', { name: offer.title })).toBeVisible();
  await expect(
    page.getByRole('link', { name: specialist, exact: true }),
  ).toHaveAttribute('href', '/accounts/' + specialist);

  await page.goto('/accounts/' + alias);
  await expect(page).toHaveURL('/accounts/' + specialist);
  await page.reload();
  await expect(
    page.getByRole('heading', { name: 'Published services' }),
  ).toBeVisible();
  await page.getByRole('link', { name: 'Directory', exact: true }).click();
  const search = page.getByRole('searchbox');
  await search.fill(alias);
  await expect(
    page.getByRole('link', { name: 'View account' }),
  ).toHaveAttribute('href', '/accounts/' + specialist);
  await expect(page.getByRole('heading', { name: offer.title })).toBeVisible();
  await search.fill(buyer);
  await expect(
    page.getByRole('link', { name: 'View account' }),
  ).toHaveAttribute('href', '/accounts/' + buyer);
  await expect(page.getByRole('heading', { name: offer.title })).toHaveCount(0);
  await search.press('Enter');
  await expect(page).toHaveURL('/accounts/' + buyer);
  await expect(
    page.getByText('No published services for this address.'),
  ).toBeVisible();
  await page.goBack();
  await expect(search).toHaveValue(buyer);
  await search.fill(buyer.slice(0, -1) + '1');
  await expect(
    page.getByRole('heading', { name: 'Check the account address' }),
  ).toBeVisible();
  await expect(page.getByRole('link', { name: 'View account' })).toHaveCount(0);
});

test('local directory personas keep their demo identity', async ({ page }) => {
  await page.goto('/');
  await expect(
    page.getByText('Olena Kovalenko', { exact: true }).first(),
  ).toBeVisible();
  await expect(page.locator('main a[href^="/accounts/"]')).toHaveCount(0);
});
