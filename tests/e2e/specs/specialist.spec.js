import { test, expect } from '@playwright/test';

// A published-list fixture encoded by the generated marketplace.setOffer schema.
const publisher = '3GKDbmee6YMkugwU865iv3yQejHSVTuL3EeyjsZaiYA9AnBC2p';
const schema =
  'FAADAAAACAAAAHJldmlzaW9uBQcAAABlbmFibGVkAQwAAAB0cnVzdGVkX2xpc3QUAAIAAAADAAAAa2V5FAACAAAACQAAAHB1Ymxpc2hlcgsCAAAAaWQFCAAAAHJldmlzaW9uBQ==';
const parameter =
  '010000000000000001' + '2a'.repeat(32) + '07000000000000000200000000000000';

test('wallet workspace previews the published list and rejects a different encoded revision', async ({
  page,
}) => {
  const genesisHash = 'ab'.repeat(32);
  let wrongReview = false;
  let submissions = 0;
  await page.addInitScript(
    ({ publisher, genesisHash }) => {
      window.concordium = {
        getSelectedChain: async () => genesisHash,
        getMostRecentlySelectedAccount: async () => publisher,
        on() {},
        removeListener() {},
      };
    },
    { publisher, genesisHash },
  );
  await page.route('**/api/**', async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    let json;
    switch (url.pathname) {
      case '/api/session':
        json = {
          actor: { id: 'wallet:testnet:' + publisher, name: publisher },
          localPersonas: [],
          walletNetwork: 'testnet',
        };
        break;
      case '/api/chain':
        json = { genesisHash };
        break;
      case '/api/offers/mine':
        json = [];
        break;
      case '/api/specialist/setup':
        json = {
          mode: 'testnet',
          genesisHash,
          marketplace: { index: '123', subindex: '0' },
          marketplaceModule: 'cd'.repeat(32),
          day: url.searchParams.get('day'),
          offer: null,
          capacity: null,
        };
        break;
      case '/api/specialist/setup/offer':
        submissions++;
        expect(request.postDataJSON()).toEqual({
          publisher,
          listId: '7',
          listRevision: null,
          expectedRevision: '0',
          enabled: true,
        });
        json = {
          schema,
          parameter,
          review: {
            offer: {
              publisher,
              revision: '1',
              listId: '7',
              listRevision: wrongReview ? '3' : '2',
              enabled: true,
            },
            members: [publisher],
            listName: 'Peer reviewers',
          },
        };
        break;
      default:
        return route.abort();
    }
    await route.fulfill({ json });
  });
  await page.goto('/#/workspace/offers');
  await page.getByLabel('List publisher').fill(publisher);
  await page.getByLabel('Published list ID').fill('7');
  await page.getByRole('button', { name: 'Review offer update' }).click();
  await expect(
    page.getByRole('heading', { name: 'Review update' }),
  ).toBeVisible();
  await expect(page.getByText(/Peer reviewers.*revision 2/)).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Approve update in Wallet' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Back to settings' }).click();
  await expect(page.getByLabel('Published list ID')).toHaveValue('7');
  wrongReview = true;
  await page.getByRole('button', { name: 'Review offer update' }).click();
  await expect(page.getByRole('alert')).toContainText(
    'wallet parameters differ',
  );
  await expect(
    page.getByRole('button', { name: 'Approve update in Wallet' }),
  ).toHaveCount(0);
  expect(submissions).toBe(2);
});
