import { test, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

const source = JSON.parse(
  readFileSync(
    new URL('../../fixtures/wallet/work-funding-review.json', import.meta.url),
  ),
);
const confirmSchema =
  'FAAEAAAAAgAAAGlkEyAAAAACDAAAAHRlcm1zX2RpZ2VzdBMgAAAAAgsAAABhdHRlc3RhdGlvbhQABAAAAAYAAABob2xkZXIeIAAAAAUAAABub25jZRMgAAAAAgoAAABleHBpcmVzX2F0DQkAAABzaWduYXR1cmUeQAAAAAgAAABvdmVydGltZRACFAACAAAAAwAAAGRheQQHAAAAbWludXRlcwQ=';
const hex = (bytes) => Buffer.from(bytes).toString('hex');
const bookedDay = 23000,
  path = '/proposals/overtime';
const date = (day) => new Date(day * 86400000).toISOString().slice(0, 10);
const price = 10000000;

// The wallet transport supplies the exact public gRPC shapes consumed by the SDK.
// Recording sendTransaction lets the test stop at the Wallet boundary without a node or funds.
async function wallet(page, account, genesisHash, marketplaceModule) {
  await page.addInitScript(
    ({ account, genesisHash, marketplaceModule }) => {
      const bytes = (value) =>
        Uint8Array.from(value.match(/../g), (v) => parseInt(v, 16));
      const hash = { value: bytes(genesisHash) },
        counter = { value: 1n };
      window.proofRequests = [];
      window.walletUpdates = [];
      const consensus = {
        bestBlock: hash,
        genesisBlock: hash,
        currentEraGenesisBlock: hash,
        lastFinalizedBlock: hash,
        epochDuration: counter,
        bestBlockHeight: counter,
        lastFinalizedBlockHeight: counter,
        finalizationCount: 1n,
        blocksVerifiedCount: 1n,
        blocksReceivedCount: 1n,
        blockArriveLatencyEma: 0,
        blockArriveLatencyEmsd: 0,
        blockReceiveLatencyEma: 0,
        blockReceiveLatencyEmsd: 0,
        transactionsPerBlockEma: 0,
        transactionsPerBlockEmsd: 0,
        genesisTime: counter,
        currentEraGenesisTime: counter,
        genesisIndex: { value: 0 },
        protocolVersion: 5,
        currentTimeoutDuration: counter,
        currentRound: counter,
        currentEpoch: counter,
        triggerBlockTime: counter,
      };
      const instance = {
        version: {
          oneofKind: 'v1',
          v1: {
            amount: counter,
            sourceModule: { value: bytes(marketplaceModule) },
            owner: hash,
            methods: [],
            name: { value: 'init_marketplace' },
          },
        },
      };
      window.concordium = {
        on() {},
        removeListener() {},
        getSelectedChain: async () => genesisHash,
        getMostRecentlySelectedAccount: async () => account,
        requestVerifiablePresentation: async (challenge) => {
          window.proofRequests.push(challenge);
          return { fixture: 'synthetic presentation' };
        },
        grpcTransport: {
          mergeOptions: () => ({}),
          unary(method, input) {
            if (method.name === 'GetConsensusInfo')
              return { response: Promise.resolve(consensus) };
            if (method.name === 'GetInstanceInfo')
              return { response: Promise.resolve(instance) };
            if (method.name === 'InvokeInstance') {
              window.simulatedBytes = Array.from(input.parameter.value, (v) =>
                v.toString(16).padStart(2, '0'),
              ).join('');
              return {
                response: Promise.resolve({
                  result: {
                    oneofKind: 'success',
                    success: { usedEnergy: counter, effects: [] },
                  },
                }),
              };
            }
            throw Error('Unsupported fixture RPC ' + method.name);
          },
        },
        sendTransaction: async (signer, _type, payload, args) => {
          window.walletUpdates.push({
            signer,
            receiveName: payload.receiveName.toString(),
            amount: payload.amount.microCcdAmount.toString(),
            days: (args.overtime ?? []).map((d) => ({
              day: Number(d.day),
              minutes: Number(d.minutes),
            })),
          });
          throw Error('Wallet fixture stopped after recording the request.');
        },
      };
    },
    { account, genesisHash, marketplaceModule },
  );
}

async function pending(page, attempts = [], role = 'specialist') {
  const review = structuredClone(source.review);
  const account = role === 'client' ? review.buyer : review.specialist,
    clientId = 'wallet:testnet:' + review.buyer,
    specialistId = 'wallet:testnet:' + review.specialist;
  const deadline = date(bookedDay + 1),
    quote = {
      revision: 1,
      scope: 'Review the CSV',
      criteria: 'List missing entries',
      priceMicroCcd: price,
      minutes: 60,
      deadline,
      clientApproved: true,
      specialistApproved: true,
      proposedBy: 'specialist',
    };
  const credential = {
    title: 'Data quality',
    issuer: 'Registry',
    url: 'https://example.org/issuer',
    policyId: review.policyId,
  };
  const p = {
    id: 'overtime',
    title: 'Requested review',
    offerTitle: 'Data quality',
    description: quote.scope,
    criteria: quote.criteria,
    clientId,
    specialistId,
    specialistName: 'Specialist',
    briefId: 'b',
    briefRevision: 1,
    offerId: 'o',
    offerRevision: 1,
    revision: 2,
    qualifications: [credential],
    requiredQualification: credential,
    deadline,
    status: 'agreed',
    versions: [quote],
  };
  const tuple = [
    p.id,
    clientId,
    specialistId,
    p.briefId,
    1,
    p.offerId,
    1,
    1,
    quote.scope,
    quote.criteria,
    price,
    60,
    deadline,
    credential.title,
    credential.issuer,
    credential.url,
    credential.policyId,
  ];
  review.agreementHash = createHash('sha256')
    .update('CSH:workspace-agreement:v1' + JSON.stringify(tuple))
    .digest('hex');
  Object.assign(review, {
    deadline: deadline + 'T23:59:59.999Z',
    expiresAt: new Date(Date.now() + 86400000).toISOString(),
    minutes: 60,
    workPrice: String(price),
    amount: (BigInt(price) + BigInt(review.buyerDeposit)).toString(),
  });
  const genesisHash = 'ab'.repeat(32),
    marketplaceModule = 'bc'.repeat(32),
    expiresAt = Date.now() + 300000;
  const booking = {
    mode: 'testnet',
    requestId: review.requestId,
    genesisHash,
    marketplaceModule,
    marketplace: { index: '123', subindex: '0' },
    confirmSchema,
    digestSchema: 'EyAAAAAC',
    workAvailable: true,
    review,
    capacity: {
      deadlineValid: true,
      shortfall: 25,
      eligibleDays: [bookedDay, bookedDay + 1],
    },
    request: {
      ...review,
      status: 'Pending',
      reserves: {
        client: review.buyerDeposit,
        specialist: '0',
        work: review.workPrice,
      },
    },
  };
  const challenge = {
    ...review,
    genesisHash,
    marketplaceModule,
    marketplace: booking.marketplace,
    registry: { index: '111', subindex: '0' },
    network: 'testnet',
    credentialType: 'Data',
    qualificationCode: 'QA',
    challenge: '66'.repeat(32),
    deadline: Date.parse(review.deadline),
    expiresAt,
  };
  const timestamp = Buffer.alloc(8);
  timestamp.writeBigUInt64LE(BigInt(expiresAt));
  const baseBytes =
    review.requestId +
    review.termsDigest +
    '55'.repeat(32) +
    challenge.challenge +
    hex(timestamp) +
    '44'.repeat(64);
  await wallet(page, account, genesisHash, marketplaceModule);
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url());
    const journal = '/api' + path + '/wallet-attempts';
    if (url.pathname === journal) {
      const req = route.request();
      if (req.method() === 'GET') return route.fulfill({json: attempts});
      expect(req.headers()['x-csh-actor']).toBe('wallet:testnet:' + account);
      const intent = req.postDataJSON();
      expect(intent.targetModule).toBe(marketplaceModule);
      if (intent.receiveName === 'marketplace.withdrawRequest' || intent.receiveName === 'marketplace.expireRequest') {
        expect(intent.parameter).toBe(booking.requestId);
        expect(intent.amount).toBe('0');
        return route.fulfill({json:{id:intent.id,created:true}});
      }
      expect(intent.receiveName).toBe('marketplace.confirmRequest');
      expect(intent.parameter.startsWith(baseBytes)).toBe(true);
      const encoded=Buffer.from(intent.parameter.slice(baseBytes.length),'hex');
      const overtime=Array.from({length:encoded.readUInt32LE(0)},(_,i)=>({
        day:encoded.readUInt32LE(4+i*8),minutes:encoded.readUInt32LE(8+i*8),
      }));
      attempts.unshift({id:intent.id,receiveName:intent.receiveName,amount:intent.amount,overtime,status:'awaiting',
        hash:null,block:null,transactionIndex:null,reason:null});
      return route.fulfill({json:{id:intent.id,created:true}});
    }
    if (url.pathname.startsWith(journal+'/')) {
      const input=route.request().postDataJSON();
      expect(input.action).toBe('recover');
      expect(input.hash).toBe('88'.repeat(32));
      Object.assign(attempts[0],{status:'rejected',hash:input.hash,block:'ef'.repeat(32),transactionIndex:0,reason:'Contract rejection -15'});
      return route.fulfill({json:attempts});
    }
    const values = {
      '/api/session': {
        actor: { id: 'wallet:testnet:' + account, name: role },
        localPersonas: [],
        walletNetwork: 'testnet',
      },
      '/api/chain': { genesisHash },
      ['/api' + path]: p,
      ['/api' + path + '/booking']: { ...booking, walletAttempts:attempts },
      ['/api' + path + '/eligibility']: { eligible: null },
      '/api/chain/challenges': challenge,
      '/api/chain/presentations': {
        ...challenge,
        parameter: baseBytes + '00000000',
      },
    };
    if (url.pathname === '/api/chain/presentations')
      expect(route.request().postDataJSON().presentation).toEqual({
        fixture: 'synthetic presentation',
      });
    return url.pathname in values
      ? route.fulfill({ json: values[url.pathname] })
      : route.abort();
  });
  return { booking, baseBytes };
}
test('specialist reviews dated overtime before disclosure, then the wallet receives the exact approved capacity and deposit', async ({
  page, browser, baseURL,
}) => {
  const attempts = [];
  const { booking, baseBytes } = await pending(page, attempts);
  await page.goto(path);
  await expect(page.getByRole('link', { name: 'Client account' })).toHaveAttribute('href', '/accounts/' + booking.review.buyer);
  await expect(page.getByRole('link', { name: 'Specialist account' })).toHaveAttribute('href', '/accounts/' + booking.review.specialist);
  const submit = page.getByRole('button', {
    name: 'Prove qualification in Wallet',
  });
  await expect(submit).toBeDisabled();
  await expect(page.getByText(/short by 25 minutes/)).toBeVisible();
  await page.getByRole('button', { name: 'Add overtime date' }).click();
  const choose = async (i, d) => {
    await page.getByRole('combobox', { name: 'Overtime date ' + i }).click();
    await page.getByRole('option', { name: date(d), exact: true }).click();
  };
  await choose(1, bookedDay + 1);
  await page.getByLabel('Extra minutes 1').fill('10');
  await expect(submit).toBeDisabled();
  await page.getByRole('button', { name: 'Add overtime date' }).click();
  const secondDay = page.getByRole('combobox', { name: 'Overtime date 2' });
  await secondDay.click();
  await expect(page.getByRole('option', {name: date(bookedDay + 1), exact: true})).toHaveCount(0);
  await secondDay.press('Escape');
  await expect(page.getByText('15 extra minutes still to allocate.')).toBeVisible();
  await page.getByLabel('Extra minutes 2').fill('15');
  await expect(submit).toBeDisabled();
  await choose(2, bookedDay);
  await expect(submit).toBeEnabled();
  expect(await page.evaluate(() => window.proofRequests)).toEqual([]);
  await submit.click();
  const confirm = page.getByRole('button', {
    name: 'Confirm booking and deposit in Wallet',
  });
  await expect(confirm).toBeEnabled();
  await expect(page.getByText(/Proof ready.*attaches your .* dispute deposit/)).toBeVisible();
  expect(await page.evaluate(() => window.walletUpdates)).toEqual([]);
  await expect(page.getByLabel('Extra minutes 1')).toHaveValue('10');
  await confirm.click();
  await expect
    .poll(() => page.evaluate(() => window.walletUpdates.length))
    .toBe(1);
  const added = [
    { day: bookedDay, minutes: 15 },
    { day: bookedDay + 1, minutes: 10 },
  ];
  expect(await page.evaluate(() => window.walletUpdates[0])).toEqual({
    signer: booking.review.specialist,
    receiveName: 'marketplace.confirmRequest',
    amount: booking.review.specialistDeposit,
    days: added,
  });
  const trailing = Buffer.alloc(20);
  trailing.writeUInt32LE(2);
  added.forEach((entry, i) => {
    trailing.writeUInt32LE(entry.day, 4 + i * 8);
    trailing.writeUInt32LE(entry.minutes, 8 + i * 8);
  });
  expect(await page.evaluate(() => window.simulatedBytes)).toBe(
    baseBytes + hex(trailing),
  );
  await expect(page.getByText(date(bookedDay) + ' · 15 minutes')).toBeVisible();
  await page.reload();
  await expect(
    page.getByLabel('Transaction hash from Wallet (if available)'),
  ).toBeVisible();
  await expect(
    page.getByText(date(bookedDay + 1) + ' · 10 minutes'),
  ).toBeVisible();
  expect(await page.evaluate(() => window.walletUpdates.length)).toBe(0);
  await expect(
    page.getByRole('button', { name: 'Check finalized result' }),
  ).toBeVisible();
  const second = await browser.newContext({baseURL});
  try {
    const device = await second.newPage();
    await pending(device, attempts);
    await device.goto(path);
    await expect(device.getByText(date(bookedDay)+' · 15 minutes')).toBeVisible();
    await device.getByLabel('Transaction hash from Wallet (if available)').fill('88'.repeat(32));
    await device.getByRole('button',{name:'Check finalized result'}).click();
    await device.getByText('Recent wallet activity · Rejected').click();
    await expect(device.getByText(/Contract rejection -15/)).toBeVisible();
    expect(await device.evaluate(()=>window.walletUpdates.length)).toBe(0);
  } finally { await second.close(); }

});

test('historical pending bookings keep refunds available without a saved funding review', async ({ page }) => {
  const { booking } = await pending(page, [], 'client');
  booking.workAvailable = false;
  booking.review = null;
  await page.goto(path);
  const refund = page.getByRole('button', { name: 'Withdraw pending request in Wallet' });
  await expect(refund).toBeVisible();
  await refund.click();
  await expect.poll(() => page.evaluate(() => window.walletUpdates.map(update => update.receiveName)))
    .toEqual(['marketplace.withdrawRequest']);

  booking.request.expiresAt = new Date(Date.now() - 60_000).toISOString();
  await page.reload();
  await page.getByRole('button', { name: 'Return expired request funds in Wallet' }).click();
  await expect.poll(() => page.evaluate(() => window.walletUpdates.map(update => update.receiveName)))
    .toEqual(['marketplace.expireRequest']);
});

test('the confirmed booking links to work only when that specific request has a finalized work record', async ({
  page,
}) => {
  const { booking } = await pending(page);
  booking.workAvailable = false;
  await page.goto(path);
  await expect(page.getByText('This request has no verified delivery and payout record.', {exact:false})).toBeVisible();
  await expect(page.getByRole('button', {name:'Prove qualification in Wallet'})).toHaveCount(0);

  booking.request.status = 'Confirmed';
  const link = page.getByRole('link', { name: 'Open work and review' });
  for (const workAvailable of [undefined, false, true]) {
    booking.workAvailable = workAvailable;
    await page.goto(path);
    await expect(
      page.getByRole('heading', { name: 'Confirmed', exact: true }),
    ).toBeVisible();
    if (workAvailable)
      await expect(link).toHaveAttribute('href', path + '/work');
    else await expect(link).toHaveCount(0);
  }
});

test('booking and work show saved wallet activity during a node outage', async ({ page }) => {
  const hash = 'ae'.repeat(32);
  const attempts = [{
    id: 'c50e7d29-5525-462f-b40e-41e51c4ad728',
    receiveName: 'marketplace.confirmRequest',
    status: 'rejected',
    hash,
    reason: 'Contract rejection -15',
  }];
  const { booking } = await pending(page, attempts);
  const reads = [];
  await page.route('**/wallet-attempts', async route => {
    const req = route.request();
    reads.push(req.method());
    expect(req.headers()['x-csh-actor']).toBe('wallet:testnet:' + booking.review.specialist);
    await route.fulfill({ json: attempts });
  });
  let code = 503;
  const unavailable = route => route.fulfill({ status: code, json: {error: 'Live booking unavailable.'} });
  await page.route('**/api' + path + '/booking', unavailable);
  await page.route('**/api' + path + '/work', unavailable);
  for (const route of [path, path + '/work']) {
    await page.goto(route);
    const history = page.getByRole('region', {name:'Last recorded wallet activity'});
    await expect(history).toContainText('Rejected');
    await expect(history).toContainText(hash);
    await expect(history).toContainText('Contract rejection -15');
    await expect(history.getByRole('button')).toHaveCount(0);
    await expect(page.getByRole('button',{name:/in Wallet|Check finalized result/})).toHaveCount(0);
  }
  code = 403;
  await page.reload();
  await expect(page.getByRole('alert')).toContainText('Live booking unavailable.');
  await expect(page.getByRole('region',{name:'Last recorded wallet activity'})).toHaveCount(0);
  expect(reads).toEqual(['GET','GET']);
});
