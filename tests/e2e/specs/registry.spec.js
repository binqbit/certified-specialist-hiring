import { test, expect } from '@playwright/test';
import { createHash } from 'node:crypto';

const owner = '3GKDbmee6YMkugwU865iv3yQejHSVTuL3EeyjsZaiYA9AnBC2p';
const revision = '9007199254740993';
const genesis = 'ab'.repeat(32);
const pins = {
  genesisHash: genesis,
  marketplace: { index: '123', subindex: '0' },
  marketplaceModule: 'cd'.repeat(32),
  audit: { index: '45', subindex: '0', module: 'ef'.repeat(32) },
};
async function openRegistry(page, { registered = true } = {}) {
  await page.addInitScript(
    ({ owner, pins }) => {
      const bytes = (value) =>
        Uint8Array.from(value.match(/../g), (v) => parseInt(v, 16));
      const hash = { value: bytes(pins.genesisHash) },
        count = { value: 1n };
      const consensus = {
        bestBlock: hash,
        genesisBlock: hash,
        currentEraGenesisBlock: hash,
        lastFinalizedBlock: hash,
        epochDuration: count,
        bestBlockHeight: count,
        lastFinalizedBlockHeight: count,
        finalizationCount: 1n,
        blocksVerifiedCount: 1n,
        blocksReceivedCount: 1n,
        blockArriveLatencyEma: 0,
        blockArriveLatencyEmsd: 0,
        blockReceiveLatencyEma: 0,
        blockReceiveLatencyEmsd: 0,
        transactionsPerBlockEma: 0,
        transactionsPerBlockEmsd: 0,
        genesisTime: count,
        currentEraGenesisTime: count,
        genesisIndex: { value: 0 },
        protocolVersion: 5,
        currentTimeoutDuration: count,
        currentRound: count,
        currentEpoch: count,
        triggerBlockTime: count,
      };
      window.registryCalls = [];
      window.concordium = {
        on() {},
        removeListener() {},
        getSelectedChain: async () => pins.genesisHash,
        getMostRecentlySelectedAccount: async () => owner,
        grpcTransport: {
          mergeOptions: () => ({}),
          serverStreaming() {
            return { responses: [] };
          },
          unary(method, input) {
            if (method.name === 'GetConsensusInfo')
              return { response: Promise.resolve(consensus) };
            if (method.name === 'GetInstanceInfo') {
              const audit = String(input.address.index) === pins.audit.index;
              const obj = {
                amount: count,
                sourceModule: {
                  value: bytes(
                    audit ? pins.audit.module : pins.marketplaceModule,
                  ),
                },
                owner: hash,
                methods: [],
                name: {
                  value: audit ? 'init_auditor_registry' : 'init_marketplace',
                },
              };
              return {
                response: Promise.resolve({
                  version: { oneofKind: 'v1', v1: obj },
                }),
              };
            }
            if (method.name === 'GetBlockItemStatus') {
              const record = JSON.parse(
                sessionStorage.getItem('fixture-chain-update'),
              );
              const sender = { value: new Uint8Array(32).fill(42) };
              const exact = input.value[0] === 34;
              const updated = {
                contractVersion: 1,
                address: { index: BigInt(record.address), subindex: 0n },
                instigator: { type: { oneofKind: 'account', account: sender } },
                amount: { value: 0n },
                parameter: {
                  value: exact
                    ? Uint8Array.from(record.parameter)
                    : new Uint8Array(),
                },
                receiveName: { value: record.name },
                events: [],
              };
              const effects = {
                effect: {
                  oneofKind: 'contractUpdateIssued',
                  contractUpdateIssued: {
                    effects: [{ element: { oneofKind: 'updated', updated } }],
                  },
                },
              };
              const outcome = {
                index: { value: 0 },
                energyCost: count,
                hash: input,
                details: {
                  oneofKind: 'accountTransaction',
                  accountTransaction: { cost: count, sender, effects },
                },
              };
              return {
                response: Promise.resolve({
                  status: {
                    oneofKind: 'finalized',
                    finalized: { outcome: { blockHash: hash, outcome } },
                  },
                }),
              };
            }
            if (method.name === 'InvokeInstance') {
              sessionStorage.setItem(
                'fixture-chain-update',
                JSON.stringify({
                  address: String(input.instance.index),
                  parameter: Array.from(input.parameter.value),
                  name: input.entrypoint.value,
                }),
              );
              return {
                response: Promise.resolve({
                  result: {
                    oneofKind: 'success',
                    success: { usedEnergy: count, effects: [] },
                  },
                }),
              };
            }
            throw Error('Unexpected wallet RPC ' + method.name);
          },
        },
        async sendTransaction(signer, _type, payload, args) {
          window.registryCalls.push({
            signer,
            address: String(payload.address.index),
            name: payload.receiveName.toString(),
            amount: String(payload.amount.microCcdAmount),
            args: JSON.parse(
              JSON.stringify(args, (_key, v) =>
                typeof v === 'bigint' ? v.toString() : v,
              ),
            ),
          });
          throw Error('Stopped at the Wallet signature prompt.');
        },
      };
    },
    { owner, pins },
  );
  await page.route('**/api/**', async (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === '/api/session')
      return route.fulfill({
        json: {
          actor: { id: 'wallet:testnet:' + owner, name: owner },
          localPersonas: [],
          walletNetwork: 'testnet',
        },
      });
    if (path === '/api/chain')
      return route.fulfill({ json: { genesisHash: genesis } });
    if (path === '/api/offers/mine') return route.fulfill({ json: [] });
    if (path === '/api/specialist/setup')
      return route.fulfill({
        json: {
          ...pins,
          mode: 'testnet',
          offer: null,
          capacity: null,
          day: new URL(route.request().url()).searchParams.get('day'),
        },
      });
    if (path === '/api/registry/lists')
      return route.fulfill({
        json: {
          lists: [
            {
              publisher: owner,
              id: '7',
              revision,
              name: 'Peer reviewers',
              memberCount: 3,
            },
          ],
          more: false,
        },
      });
    if (path === '/api/registry/account')
      return route.fulfill({
        json: {
          ...pins,
          auditor: registered ? {
            revision,
            active: true,
            firstRound: '1200000',
            repeatRound: '2000000',
            fallback: '0',
            termsHash: '55'.repeat(32),
          } : null,
          profile: {
            revision,
            claims: [
              {
                kind: 'external',
                title: 'Prior qualification',
                issuer: 'Training centre',
                url: 'https://example.org/award',
              },
            ],
          },
        },
      });
    if (path === '/api/registry/lists/inspect') {
      expect(route.request().postDataJSON()).toEqual({
        publisher: owner,
        listId: '7',
      });
      return route.fulfill({
        json: {
          id: '7',
          publisher: owner,
          revision,
          name: 'Peer reviewers',
          members: [owner],
        },
      });
    }
    return route.abort();
  });
  await page.goto('/workspace/registry');
}
test('new auditors choose every tariff and can explicitly publish a zero fee', async ({ page }) => {
  await openRegistry(page, { registered: false });
  await page.getByText('Auditor terms', { exact: true }).click();
  const first = page.getByLabel('First round fee (CCD)');
  const repeat = page.getByLabel('Repeat round fee (CCD)');
  const fallback = page.getByLabel('Fallback arbitrator fee (CCD)');
  for (const field of [first, repeat, fallback]) {
    await expect(field).toHaveValue('');
    await expect(field).toHaveAttribute('required', '');
  }
  const terms = Buffer.from('Auditor terms v1\n');
  const termsFile = {name: 'terms.txt', mimeType: 'text/plain', buffer: terms};
  const termsField = page.getByLabel('Published terms SHA-256');
  await page.getByText('Calculate from the published terms document', { exact: true }).click();
  const fileControl = page.getByLabel('Published terms document', { exact: true });
  const picker = page.locator('label').filter({ has: fileControl });
  const [chosen] = await Promise.all([
    page.waitForEvent('filechooser'),
    picker.getByText('Choose file', { exact: true }).click(),
  ]);
  await chosen.setFiles(termsFile);
  await expect(termsField).toHaveValue(createHash('sha256').update(terms).digest('hex'));
  await expect(page.getByText('Calculated from terms.txt.')).toBeVisible();
  await expect(fileControl).toHaveValue(/terms\.txt$/);
  await termsField.fill('55'.repeat(32));
  await expect(fileControl).toHaveValue('');
  await expect(page.getByText('Calculated from terms.txt.')).toHaveCount(0);
  const [reopened] = await Promise.all([
    page.waitForEvent('filechooser'),
    fileControl.press('Enter'),
  ]);
  await reopened.setFiles(termsFile);
  await expect(termsField).toHaveValue(createHash('sha256').update(terms).digest('hex'));
  await first.fill('0');
  await repeat.fill('1.5');
  const register = page.getByRole('button', { name: 'Register as auditor in Wallet' });
  await register.click();
  await expect(fallback).toBeFocused();
  expect(await page.evaluate(() => window.registryCalls)).toEqual([]);
  await fallback.fill('2');
  await register.click();
  await expect.poll(() => page.evaluate(() => window.registryCalls[0]?.args.fees)).toEqual({
    first_round: '0', repeat_round: '1500000', fallback: '2000000',
  });
});

test('wallet account can update auditor terms and immutable list revisions at full precision', async ({
  page,
}) => {
  await openRegistry(page);
  await page.getByText('Auditor terms', { exact: true }).click();
  await expect(page.getByLabel('First round fee (CCD)')).toHaveValue('1.2');
  await expect(page.getByLabel('Fallback arbitrator fee (CCD)')).toHaveValue('0');
  await page.getByLabel('First round fee (CCD)').fill('17.000001');
  await page.getByLabel('Available for new panels').uncheck();
  await page
    .getByRole('button', { name: 'Update auditor terms in Wallet' })
    .click();
  await expect
    .poll(() => page.evaluate(() => window.registryCalls.length))
    .toBe(1);
  expect(await page.evaluate(() => window.registryCalls[0])).toMatchObject({
    signer: owner,
    address: '45',
    name: 'auditor_registry.setAuditor',
    amount: '0',
    args: {
      revision: '9007199254740994',
      active: false,
      fees: {
        first_round: '17000001',
        repeat_round: '2000000',
        fallback: '0',
      },
    },
  });
  await page.reload();
  await expect(page.getByLabel('Transaction hash from Wallet')).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Check finalization' }),
  ).toBeDisabled();
  await page.getByLabel('I checked my wallet history').check();
  await page
    .getByRole('button', { name: 'Clear unsigned or rejected publication' })
    .click();
  await page.getByText('Auditor lists', { exact: true }).click();
  await page.getByLabel('Your list ID').fill('7');
  await page.getByRole('button', { name: 'Open list ID' }).click();
  await expect(page.getByLabel('List name')).toHaveValue('Peer reviewers');
  await page
    .getByLabel('Registered auditor addresses')
    .fill(owner + '\n' + owner);
  await page.getByRole('button', { name: 'Publish list in Wallet' }).click();
  await expect(page.getByRole('alert')).toContainText('distinct');
  await page.getByLabel('Registered auditor addresses').fill(owner);
  await page.getByRole('button', { name: 'Publish list in Wallet' }).click();
  await expect
    .poll(() => page.evaluate(() => window.registryCalls.length))
    .toBe(1);
  expect(await page.evaluate(() => window.registryCalls[0])).toMatchObject({
    address: '45',
    name: 'auditor_registry.publishList',
    amount: '0',
    args: { id: '7', revision: '9007199254740994', name: 'Peer reviewers' },
  });
});
test('wallet portfolio publication preserves existing claims and qualification publication uses issuer pins', async ({
  page,
}) => {
  await openRegistry(page);
  await page.getByText('My qualification portfolio', { exact: true }).click();
  await expect(page.getByLabel('Award title')).toHaveValue(
    'Prior qualification',
  );
  await page.getByRole('button', { name: 'Add Web3 ID policy' }).click();
  await page.getByLabel('Published Web3 ID policy ID').fill('06'.repeat(32));
  await page
    .getByRole('button', { name: 'Publish portfolio in Wallet' })
    .click();
  await expect
    .poll(() => page.evaluate(() => window.registryCalls.length))
    .toBe(1);
  expect(await page.evaluate(() => window.registryCalls[0])).toMatchObject({
    address: '123',
    name: 'marketplace.setMyQualifications',
    amount: '0',
    args: {
      revision: '9007199254740994',
      claims: [
        {
          External: {
            title: 'Prior qualification',
            issuer: 'Training centre',
            verification_url: 'https://example.org/award',
          },
        },
        { Web3Id: { qualification: Array(32).fill('6') } },
      ],
    },
  });
  await page.getByLabel('I checked my wallet history').check();
  await page
    .getByRole('button', { name: 'Clear unsigned or rejected publication' })
    .click();
  await page
    .getByText('Publish a certification programme', { exact: true })
    .click();
  await page.getByLabel('Registry index').fill(revision);
  await page.getByLabel('Registry module reference').fill('12'.repeat(32));
  await page.getByLabel('Issuer public key').fill('56'.repeat(32));
  await page.getByLabel('Schema SHA-256').fill('ab'.repeat(32));
  await page.getByLabel('Credential type').fill('ProfessionalQualification');
  await page.getByLabel('Qualification code').fill('qa-review');
  await page
    .getByRole('button', { name: 'Publish programme in Wallet' })
    .click();
  await expect
    .poll(() => page.evaluate(() => window.registryCalls.length))
    .toBe(2);
  expect(await page.evaluate(() => window.registryCalls[1])).toMatchObject({
    address: '123',
    name: 'marketplace.publishQualification',
    amount: '0',
    args: {
      registry: { index: revision, subindex: '0' },
      issuer_key: '56'.repeat(32),
      registry_module: '12'.repeat(32),
      credential_type: 'ProfessionalQualification',
      qualification_code: 'qa-review',
    },
  });
});

test('discovered lists populate the specialist’s offer with the chosen immutable revision', async ({
  page,
}) => {
  await openRegistry(page);
  await page.getByRole('link', { name: 'My offers', exact: true }).click();
  await page
    .getByText('Browse published auditor lists', { exact: true })
    .click();
  await page.getByRole('button', { name: 'Select Peer reviewers' }).click();
  await expect(page.getByLabel('List publisher', { exact: true })).toHaveValue(
    owner,
  );
  await expect(page.getByLabel('Published list ID')).toHaveValue('7');
  await expect(page.getByLabel('List revision')).toHaveValue(revision);
});

test('an interrupted registry signature recovers only under the same wallet with an exact finalized call', async ({
  page,
}) => {
  await openRegistry(page);
  await page.getByText('Auditor terms', { exact: true }).click();
  await page
    .getByRole('button', { name: 'Update auditor terms in Wallet' })
    .click();
  await expect(page.getByLabel('Transaction hash from Wallet')).toBeVisible();
  await page.reload();
  const input = page.getByLabel('Transaction hash from Wallet');
  const verify = page.getByRole('button', { name: 'Check finalization' });
  await input.fill('22'.repeat(32));
  await page.evaluate(() => {
    window.concordium.getMostRecentlySelectedAccount = async () => null;
  });
  await verify.click();
  await expect(page.getByRole('alert')).toContainText(
    'Select the signed-in account',
  );
  await page.evaluate((owner) => {
    window.concordium.getMostRecentlySelectedAccount = async () => owner;
  }, owner);
  await input.fill('11'.repeat(32));
  await verify.click();
  await expect(page.getByRole('alert')).toContainText(
    'differs from the reviewed',
  );
  await input.fill('22'.repeat(32));
  await verify.click();
  await expect(
    page.getByText('Publication finalized in transaction ' + '22'.repeat(32)),
  ).toBeVisible();
  await expect(input).toHaveCount(0);
});
