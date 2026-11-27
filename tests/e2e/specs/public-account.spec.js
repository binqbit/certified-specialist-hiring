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

test('wallet verification can be retried without losing the session and signs out a different account', async ({ page }) => {
  const genesisHash = 'ab'.repeat(32);
  let chainAvailable = false;
  let logouts = 0;
  let privateReads = 0;
  await page.addInitScript(({ specialist, genesisHash }) => {
    window.concordium = {
      getSelectedChain: async () => genesisHash,
      getMostRecentlySelectedAccount: async () => sessionStorage.getItem('selected-account') ?? specialist,
      on() {},
      removeListener() {},
    };
  }, { specialist, genesisHash });
  await page.route('**/api/session', (route) => {
    if (route.request().method() === 'DELETE') logouts++;
    return route.fulfill({ json: {
      actor: logouts ? null : { id: 'wallet:testnet:' + specialist, name: specialist },
      localPersonas: [], walletNetwork: 'testnet',
    } });
  });
  await page.route('**/api/chain', (route) => chainAvailable
    ? route.fulfill({ json: { genesisHash } })
    : route.fulfill({ status: 503, json: { error: 'Network settings temporarily unavailable.' } }));
  await page.route('**/api/briefs', (route) => {
    privateReads++;
    return route.fulfill({ json: [] });
  });

  await page.goto('/workspace/briefs');
  const alert = page.getByRole('alert');
  await expect.poll(async () => logouts > 0 || await alert.isVisible()).toBe(true);
  expect(logouts).toBe(0);
  expect(privateReads).toBe(0);
  await expect(alert).toContainText('Network settings temporarily unavailable.');

  chainAvailable = true;
  await alert.getByRole('button', { name: 'Try again' }).click();
  await expect(page.getByRole('heading', { name: 'No private briefs yet' })).toBeVisible();
  expect(privateReads).toBeGreaterThan(0);
  expect(logouts).toBe(0);

  const readsBeforeSwitch = privateReads;
  await page.evaluate((buyer) => sessionStorage.setItem('selected-account', buyer), buyer);
  await page.reload();
  await expect(page.getByRole('main').getByRole('button', { name: 'Open workspace' })).toBeVisible();
  expect(logouts).toBe(1);
  expect(privateReads).toBe(readsBeforeSwitch);
});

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
