import { test, expect } from '@playwright/test';
import { installWithdrawalNode } from '../fixtures/withdrawal-node.js';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

const schema = JSON.parse(
  readFileSync(
    new URL('../../../apps/web/src/work/schemas.json', import.meta.url),
  ),
);
const accounts = {
  buyer: '2xdTv8awN1BjgYEw8W1BVXVtiEwG2b29U8KoZQqJr9VH76ZLbo',
  specialist: '2y57FyMyqAfY7X1SuSWJ5VMt1Z3ZgxbKt9w5mGoTwiYAvmf2qr',
  panel: '2zqgdLU9hpajqS5W1CWkRLoqCoUnLSt3YGNCaig6Kzjjrrp5np',
};
const hash = (data) => createHash('sha256').update(data).digest('hex');
const raw = (hex) => Buffer.from(hex, 'hex');
function u64(value) {
  const b = Buffer.alloc(8);
  b.writeBigUInt64LE(BigInt(value));
  return b;
}
const origin = '/api/proposals/work-check/work';
function snapshot(role) {
  return {
    supported: true,
    mode: 'testnet',
    role,
    genesisHash: 'ab'.repeat(32),
    marketplace: { index: '123', subindex: '0' },
    marketplaceModule: 'bc'.repeat(32),
    audit: { index: '124', subindex: '0', module: 'cb'.repeat(32) },
    block: 'cd'.repeat(32),
    requestId: '11'.repeat(32),
    agreement: '22'.repeat(32),
    phase: 'Working',
    version: 1,
    deadline: '2030-01-02T23:59:59Z',
    minutes: 60,
    price: '5000000',
    firstDay: 21915,
    lastDay: 21916,
    completedMinutes: 0,
    invoiceSequence: 0,
    invoiceHash: null,
    invoice: null,
    corrections: 0,
    maxCorrections: 1,
    reviewMs: '86400000',
    claimable: '0',
    case: null,
    accessReceipt: null,
    directSettlement: null,
    settlementSequence: 0,
    latestDelivery: null,
    schemas: { ...schema },
    materials: [],
    reserves: { work: '5000000', buyer: '4000000', specialist: '4000000' },
    claimBalance: { credited: '0', withdrawn: '0' },
    outcome: null,
  };
}
function disputed(s) {
  s.phase = 'Disputed';
  const c = {
    id: '33'.repeat(32),
    phase: 'First',
    deadline: '2030-01-03T12:12:12Z',
    claimant: accounts.buyer,
    respondent: accounts.specialist,
    ground: 'Performance',
    compensation: '2000000',
    delivery: null,
    evidence: '45'.repeat(32),
    clause: '44'.repeat(32),
    response: null,
    first: { yes: 0, no: 0, insufficient: 0 },
    repeat: { yes: 0, no: 0, insufficient: 0 },
    activeFallback: accounts.panel,
    replacementRevision: 0,
    replacementProposal: null,
    settlementHash: null,
    settlementProposer: null,
    fallbackReport: null,
    ownFirstReport: null,
  };
  // The Rust contract commits canonical claimant, request, agreement, delivery option, ground, clause, evidence and remedy in declaration order.
  c.question = hash(
    Buffer.concat([
      Buffer.from('CSH:financial-question:v1'),
      raw(s.genesisHash),
      u64(123),
      u64(0),
      raw('02'.repeat(29) + '00'.repeat(3)),
      raw(s.requestId),
      raw(s.agreement),
      Buffer.from([0, 1]),
      raw(c.clause),
      raw(c.evidence),
      u64(c.compensation),
    ]),
  );
  s.case = c;
}
async function open(page, s, files = new Map(), entryPath = '/proposals/work-check/work') {
  const uploads = [];
  const account = accounts[s.role];
  await page.addInitScript(
    ({ account, genesisHash }) => {
      window.walletInvocations = 0;
      window.concordium = {
        on() {},
        removeListener() {},
        getSelectedChain: async () => genesisHash,
        getMostRecentlySelectedAccount: async () => account,
        get grpcTransport() {
          window.walletInvocations++;
          throw Error('End of wallet preflight fixture');
        },
      };
    },
    { account, genesisHash: s.genesisHash },
  );
  await page.route('**/api/**', async (route) => {
    const req = route.request(),
      path = new URL(req.url()).pathname;
    if (path === '/api/session')
      return route.fulfill({
        json: {
          actor: { id: 'wallet:testnet:' + account, name: account },
          localPersonas: [],
          walletNetwork: 'testnet',
        },
      });
    if (path === '/api/chain')
      return route.fulfill({ json: { genesisHash: s.genesisHash } });
    if (path === '/api/work/assignments') {
      expect(req.headers()['x-csh-actor']).toBe('wallet:testnet:' + account);
      return route.fulfill({ json: { items: [{ requestId: s.requestId, proposalId: 'work-check' }] } });
    }
    if (path === origin) return route.fulfill({ json: s });
    if (path.startsWith(origin + '/materials/')) {
      expect(req.headers()['x-csh-actor']).toBe('wallet:testnet:' + account);
      const digest = path.split('/').at(-1);
      if (req.method() === 'PUT') {
        const content = req.postDataBuffer();
        expect(req.headers()['x-csh-request']).toBe('1');
        expect(hash(content)).toBe(digest);
        uploads.push({ kind: path.split('/').at(-2), content, digest });
        files.set(digest, content);
        return route.fulfill({ json: { digest } });
      }
      if (files.has(digest))
        return route.fulfill({
          body: files.get(digest),
          contentType: 'application/octet-stream',
        });
    }
    return route.abort();
  });
  await page.goto(entryPath);
  await expect(page.getByRole('heading', {
    name: entryPath === '/workspace/audits' ? 'Assigned audit cases' : 'Work and review',
  })).toBeVisible();
  return uploads;
}

test('specialist uploads exact bytes and refuses a changed delivery schema before reaching Wallet', async ({
  page,
}) => {
  const s = snapshot('specialist');
  s.schemas.submitDelivery = s.schemas.withdraw;
  const uploads = await open(page, s);
  const work = Buffer.from('reviewed work\n');
  await page
    .getByLabel('Work file for the client')
    .setInputFiles({ name: 'work.txt', mimeType: 'text/plain', buffer: work });
  await page.getByRole('button', { name: 'Review delivery' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText(hash(work));
  expect(uploads).toHaveLength(1);
  expect(uploads[0].kind).toBe('delivery');
  await dialog.getByRole('button', { name: 'Confirm in Wallet' }).click();
  await expect(dialog.getByRole('alert')).toContainText(
    'contract parameters differ',
  );
  expect(await page.evaluate(() => window.walletInvocations)).toBe(0);
});
test('client can review exactly the accessible delivery and an included correction', async ({
  page,
}) => {
  await page.addInitScript(() => Object.defineProperty(window, 'localStorage', {
    get() { throw new DOMException('Site storage is disabled.', 'SecurityError'); },
  }));
  const desktop = page.viewportSize();
  await page.setViewportSize({ width: 320, height: 720 });
  const s = snapshot('buyer');
  const data = Buffer.from('completed report');
  const olderFile = Buffer.from('previous version');
  const uploads = await open(page, s, new Map([[hash(data), data], [hash(olderFile), olderFile]]));
  await expect(page.getByText(/specialist is preparing the delivery/)).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Delivery', exact: true })).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Changes to the agreement' })).toHaveCount(0);
  await page.getByText('Agreement version 1 and reserves').click();
  await expect(page.getByText('Agreement ' + s.agreement, { exact: true })).toBeVisible();

  s.phase = 'Review';
  s.latestDelivery = {
    content: hash(data),
    submittedAt: '2026-01-01T08:00:00Z',
    grantedAt: '2026-01-01T09:00:00Z',
    reviewEnds: '2030-01-01T09:00:00Z',
  };
  s.materials = [
    {
      kind: 'delivery',
      uploader: 'wallet:testnet:' + accounts.specialist,
      agreement: s.agreement,
      digest: hash(data),
      bytes: data.length,
      createdAt: '2026-01-01T08:00:00Z',
    },
  ];
  s.materials.unshift({ ...s.materials[0], digest: hash(olderFile), bytes: olderFile.length });
  await page.setViewportSize(desktop);
  await page.reload();
  const deliveryFile = page.getByRole('listitem').filter({has: page.getByText('Current delivery', {exact: true})});
  await expect(deliveryFile.getByText('Uploaded by ' + accounts.specialist)).toBeVisible();
  const download = page.waitForEvent('download');
  await deliveryFile.getByRole('button', { name: 'Download verified file' }).click();
  expect((await download).suggestedFilename()).toContain(hash(data));
  await page.getByRole('button', { name: 'Review acceptance' }).click();
  await expect(page.getByRole('dialog')).toContainText(hash(data));
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await page.getByText('Request an included correction').click();
  await page.getByLabel('Correction instructions').setInputFiles({
    name: 'reason.txt',
    mimeType: 'text/plain',
    buffer: Buffer.from('Fix the total'),
  });
  await page.getByRole('button', { name: 'Review correction request' }).click();
  await expect(page.getByRole('dialog')).toContainText('1 of 1');
  expect(uploads[0].kind).toBe('correction');
  await expect(
    page.getByRole('button', { name: 'Review delivery', exact: true }),
  ).toHaveCount(0);
});
test('assigned auditor reviews a verified financial question and cannot change the work or sign as a party', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 740 });
  const s = snapshot('panel');
  disputed(s);
  const uploads = await open(page, s, new Map(), '/workspace/audits');
  const nav = page.getByRole('navigation', { name: 'Workspace', exact: true });
  const selected = nav.getByRole('link', { name: 'Audit cases' });
  await expect(selected).toHaveAttribute('aria-current', 'page');
  for (const link of await nav.getByRole('link').all()) {
    const bounds = await link.boundingBox();
    expect(bounds.x).toBeGreaterThanOrEqual(0);
    expect(bounds.x + bounds.width).toBeLessThanOrEqual(320);
    expect(bounds.height).toBeGreaterThanOrEqual(44);
  }
  const booking = page.getByRole('link', { name: 'Review booking ' + s.requestId });
  await booking.press('Enter');
  await expect(page.getByRole('heading', { name: 'Work and review' })).toBeVisible();

  await page.setViewportSize({ width: 360, height: 800 });
  await page.reload();
  const answer = page.getByRole('radio', { name: 'No · dismiss the claim' });
  await expect(page.getByRole('radio', { checked: true })).toHaveCount(0);
  await expect(page.getByText('First panel review', { exact: true })).toBeVisible();
  await page.getByText('Parties, evidence and voting record').click();
  const identifiers = page.locator('.work-details dd');
  expect(await identifiers.evaluateAll((items) => items.every((el) =>
    el.getBoundingClientRect().right <= document.documentElement.clientWidth && el.scrollWidth <= el.clientWidth + 1
  ))).toBe(true);
  await page.getByLabel('Private audit report').setInputFiles({
    name: 'audit.txt',
    mimeType: 'text/plain',
    buffer: Buffer.from('checked evidence'),
  });
  await page.getByRole('button', { name: 'Review auditor decision' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(uploads).toHaveLength(0);
  const firstAnswer = page.getByRole('radio', { name: 'Yes · uphold the claim' });
  await expect(firstAnswer).toBeFocused();
  await expect(page.getByText('Choose an answer to the case question.')).toBeVisible();
  await firstAnswer.press('ArrowDown');
  await expect(answer).toBeChecked();
  await expect(page.getByText('Choose an answer to the case question.')).toHaveCount(0);
  await page.getByRole('button', { name: 'Review auditor decision' }).click();
  await expect(page.getByRole('dialog')).toContainText('Submit panel review');
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
  await expect(page.getByRole('dialog').getByText('No', { exact: true })).toBeVisible();
  expect(uploads[0].kind).toBe('report');
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(page.getByText('Settle by mutual agreement')).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Review acceptance', exact: true }),
  ).toHaveCount(0);
  s.case.compensation = '3000000';
  await page.getByRole('button', { name: 'Refresh finalized state' }).click();
  await page.getByLabel('Private audit report').setInputFiles({
    name: 'audit.txt',
    mimeType: 'text/plain',
    buffer: Buffer.from('checked evidence'),
  });
  await answer.check();
  await page.getByRole('button', { name: 'Review auditor decision' }).click();
  await expect(page.getByRole('alert')).toContainText(
    'differ from the committed financial question',
  );
  expect(uploads).toHaveLength(1);

  await page.setViewportSize({ width: 320, height: 740 });
  await page.getByRole('link', { name: 'My audit cases' }).press('Enter');
  await expect(booking).toBeVisible();
  await page.route('**/api/work/assignments', route => route.fulfill({ json: { items: [] } }));
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'No assigned audit cases' })).toBeVisible();
});
test('both parties can recover and check the exact financial settlement preimage', async ({
  page,
}) => {
  const s = snapshot('specialist');
  disputed(s);
  const files = new Map(),
    uploads = await open(page, s, files);
  await page.getByText('Settle by mutual agreement').click();
  await page.getByLabel('Work price allocated to specialist (CCD)').fill('2.5');
  await page.getByLabel('Compensation paid by client (CCD)').fill('0.25');
  await page.getByRole('button', { name: 'Review settlement terms' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Approve these settlement terms');
  const expected = Buffer.concat([
    Buffer.from('CSH:work-settlement:v1'),
    raw(s.genesisHash),
    u64(123),
    u64(0),
    raw(s.requestId),
    raw(s.agreement),
    u64(123),
    u64(0),
    raw(s.case.id),
    u64(2500000),
    u64(250000),
    u64(0),
  ]);
  expect(uploads[0].content).toEqual(expected);
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  s.case.phase = 'Settled';
  s.case.settlementHash = hash(expected);
  s.materials = [
    {
      kind: 'settlement',
      agreement: s.agreement,
      digest: hash(expected),
      bytes: expected.length,
      createdAt: '2026-01-01T08:00:00Z',
    },
  ];
  await page.getByRole('button', { name: 'Refresh finalized state' }).click();
  await page.getByText('Settle by mutual agreement').click();
  await page
    .getByRole('button', { name: 'Review agreed distribution' })
    .click();
  await expect(dialog).toContainText('Apply agreed settlement');
  await expect(dialog).toContainText('0.25 CCD');
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  files.set(hash(expected), Buffer.from('unrelated bytes'));
  await page
    .getByRole('button', { name: 'Review agreed distribution' })
    .click();
  await expect(page.getByRole('alert')).toContainText(
    'differs from its commitment',
  );
});

test('client verifies a Rust invoice with dated overtime and an amount beyond JavaScript integer precision', async ({
  page,
}) => {
  const commitments = JSON.parse(
    readFileSync(
      new URL('../../fixtures/wallet/work-commitments.json', import.meta.url),
    ),
  );
  const s = snapshot('buyer');
  s.invoiceHash = commitments.invoice;
  s.invoice = {
    id: [...raw(s.requestId)],
    agreement: [...raw(s.agreement)],
    expected_sequence: 0,
    document: [...Buffer.alloc(32, 0x66)],
    remaining_minutes: 45,
    added_minutes: 15,
    surcharge: '9007199254740993',
    first_day: 21915,
    last_day: 21916,
    deadline: '2030-01-02T23:59:59.999Z',
    overtime: [{ day: 21916, minutes: 15 }],
  };
  await open(page, s);
  await page.getByRole('button', { name: 'Review change approval' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Approve the amended agreement');
  await expect(dialog).toContainText('9007199254.740993 CCD');
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  s.invoice.surcharge = '9007199254740994';
  await page.getByRole('button', { name: 'Refresh finalized state' }).click();
  await page.getByRole('button', { name: 'Review change approval' }).click();
  await expect(page.getByRole('alert')).toContainText('change details differ');
});

test('specialist verifies a bilateral pre-dispute settlement pinned to its proposer', async ({
  page,
}) => {
  const commitments = JSON.parse(
    readFileSync(
      new URL('../../fixtures/wallet/work-commitments.json', import.meta.url),
    ),
  );
  const s = snapshot('specialist');
  s.directSettlement = {
    proposer: accounts.buyer,
    digest: commitments.direct,
    terms: {
      id: [...raw(s.requestId)],
      agreement: [...raw(s.agreement)],
      expected_sequence: 0,
      specialist_work: '2500000',
      buyer_compensation_paid: '250000',
      specialist_compensation_paid: '0',
    },
  };
  await open(page, s);
  await page.getByText('Settle by mutual agreement').click();
  await page.getByRole('button', { name: 'Review offered settlement' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Accept settlement');
  await expect(dialog).toContainText('2.5 CCD');
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  s.directSettlement.proposer = accounts.panel;
  await page.getByRole('button', { name: 'Refresh finalized state' }).click();
  await page.getByText('Settle by mutual agreement').click();
  await page.getByRole('button', { name: 'Review offered settlement' }).click();
  await expect(page.getByRole('alert')).toContainText(
    'differ from the committed offer',
  );
});

test('a reviewer can review or cancel a withdrawal when the wallet node cannot estimate its fee', async ({ page }) => {
  const s = snapshot('panel');
  Object.assign(s, { phase: 'Closed', outcome: 'VerdictYes', claimable: '1100',
    claimBalance: { credited: '1100', withdrawn: '0' } });
  let signingAttempts = 0;
  page.on('request', (req) => {
    if (req.method() === 'POST' && req.url().includes('wallet-attempt')) signingAttempts++;
  });
  await open(page, s);
  await page.getByRole('button', { name: 'Review withdrawal' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Gross withdrawal');
  await expect(dialog).toContainText('0.0011 CCD');
  await expect(dialog).toContainText('Withdrawal fee and net balance change are unavailable');
  await expect(dialog.getByRole('button', { name: 'Confirm in Wallet' })).toBeEnabled();
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  expect(signingAttempts).toBe(0);
});

test('reviewer sees the net wallet effect and a changed payout is caught before signing', async ({ page }) => {
  const s = snapshot('panel');
  Object.assign(s, { phase: 'Closed', outcome: 'VerdictYes', claimable: '1350',
    claimBalance: { credited: '1350', withdrawn: '0' } });
  await open(page, s);
  await page.evaluate(installWithdrawalNode, s);
  await page.getByRole('button', { name: 'Review withdrawal' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('0.002044 CCD');
  await expect(dialog).toContainText('−0.000694 CCD');
  await expect(dialog).toContainText('The network fee exceeds your withdrawal.');
  let attempts = 0;
  page.on('request', (r) => { if (r.method() === 'POST' && r.url().includes('wallet-attempts')) attempts++; });
  await page.evaluate(() => { window.fixtureWithdrawalAmount = '1500'; });
  await dialog.getByRole('button', { name: 'Confirm in Wallet' }).click();
  await expect(dialog).toContainText('The simulated withdrawal differs from this balance.');
  expect(attempts).toBe(0);
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  Object.assign(s, { claimable: '5000000', claimBalance: { credited: '5000000', withdrawn: '0' } });
  await page.evaluate((amount) => { window.fixtureWithdrawalAmount = amount; }, s.claimable);
  await page.getByRole('button', { name: 'Refresh finalized state' }).click();
  await page.getByRole('button', { name: 'Review withdrawal' }).click();
  await expect(dialog).toContainText('4.997956 CCD');
  await expect(dialog).not.toContainText('The network fee exceeds your withdrawal.');
});
