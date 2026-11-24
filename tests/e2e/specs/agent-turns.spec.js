import { randomUUID } from 'node:crypto';
import { test, expect } from '@playwright/test';

test('two owner agents exchange a quote and a counteroffer through the worker, leaving both approvals to the people', async ({
  browser,
  baseURL,
}) => {
  const buyer = 'local:client',
    specialist = 'local:specialist';
  const due = new Date(Date.now() + 30 * 86400000).toISOString().slice(0, 10);
  const expiresAt = new Date(Date.now() + 86400000).toISOString();
  const contexts = await Promise.all([
    browser.newContext({ baseURL }),
    browser.newContext({ baseURL }),
  ]);
  const [clientPage, expertPage] = await Promise.all(
    contexts.map((c) => c.newPage()),
  );
  async function change(page, path, data, actor, method = 'POST') {
    const headers = {
      Origin: baseURL,
      'X-CSH-Request': '1',
      'Idempotency-Key': randomUUID(),
    };
    if (actor) headers['X-CSH-Actor'] = actor;
    const res = await page.request.fetch('/api' + path, {
      method,
      data,
      headers,
    });
    expect(res.ok(), await res.text()).toBeTruthy();
    return res.json();
  }
  try {
    await Promise.all([
      change(clientPage, '/session/local', { id: buyer }),
      change(expertPage, '/session/local', { id: specialist }),
    ]);
    const offer = await (
      await clientPage.request.get('/api/offers/sample-data-quality')
    ).json();
    const brief = await change(
      clientPage,
      '/briefs',
      {
        title: 'Agent handover ' + randomUUID(),
        description: 'Review the CSV.',
        criteria: 'Identify duplicate rows.',
        budgetMicroCcd: 15000000,
        deadline: due,
      },
      buyer,
    );
    const proposal = await change(
      clientPage,
      '/proposals',
      {
        briefId: brief.id,
        briefRevision: brief.revision,
        offerId: offer.id,
        offerRevision: offer.revision,
      },
      buyer,
    );
    const url = '/proposals/' + proposal.id,
      agent = url + '/agent';
    for (const [p, actor] of [
      [clientPage, buyer],
      [expertPage, specialist],
    ]) {
      await change(
        p,
        agent + '/policy',
        {
          expectedProposalRevision: 1,
          expectedPolicyRevision: 0,
          minPriceMicroCcd: 1,
          maxPriceMicroCcd: 15000000,
          maxMinutes: 60,
          latestDeadline: due,
        },
        actor,
        'PUT',
      );
      await change(
        p,
        agent + '/mandate',
        {
          expectedProposalRevision: 1,
          expectedPolicyRevision: 1,
          expectedMandateRevision: 0,
          allowProposeQuote: true,
          expiresAt,
        },
        actor,
        'PUT',
      );
    }
    await expertPage.goto(url);
    await expertPage
      .getByText('Private agent settings and activity', { exact: true })
      .click();
    await expertPage
      .getByText('Prepare an agent action', { exact: true })
      .click();
    await expertPage.getByLabel('Proposed price (CCD)').fill('10');
    await expertPage.getByLabel('Proposed effort (minutes)').fill('45');
    await expertPage
      .getByRole('button', { name: 'Queue agent action' })
      .click();
    const context = async (p) =>
      (await p.request.get('/api' + agent + '/context')).json();
    await expect
      .poll(async () => (await context(clientPage)).ownerReviews.length, {
        timeout: 20000,
      })
      .toBe(1);
    await clientPage.goto(url);
    await clientPage
      .getByText('Private buyer agent settings and activity', { exact: true })
      .click();
    await expect(
      clientPage.getByRole('heading', { name: 'Decisions for you' }),
    ).toBeVisible();
    await expect(
      clientPage.getByRole('heading', { name: 'Review the proposed terms.' }),
    ).toBeVisible();
    const counter = clientPage
      .locator('form')
      .filter({
        has: clientPage.getByRole('button', {
          name: 'Resume with this action',
        }),
      });
    await expect(counter.getByLabel('Proposed price (CCD)')).toHaveValue('10');
    await counter.getByLabel('Proposed price (CCD)').fill('9');
    await counter
      .getByRole('button', { name: 'Resume with this action' })
      .click();
    await expect
      .poll(async () => (await context(expertPage)).ownerReviews.length, {
        timeout: 20000,
      })
      .toBe(1);
    await expertPage.reload();
    await expertPage
      .getByText('Private agent settings and activity', { exact: true })
      .click();
    await expect(
      expertPage.getByRole('heading', { name: 'Decisions for you' }),
    ).toBeVisible();
    await expertPage.getByRole('button', { name: 'End this review' }).click();
    await expect(
      expertPage.getByRole('heading', { name: 'Decisions for you' }),
    ).toHaveCount(0);
    const state = await (await clientPage.request.get('/api' + url)).json();
    expect(state.status).toBe('quoted');
    expect(
      state.versions.map((v) => [
        v.proposedBy,
        v.priceMicroCcd,
        v.clientApproved,
        v.specialistApproved,
      ]),
    ).toEqual([
      ['specialistAgent', 10000000, false, false],
      ['clientAgent', 9000000, false, false],
    ]);
  } finally {
    await Promise.all(contexts.map((c) => c.close()));
  }
});
