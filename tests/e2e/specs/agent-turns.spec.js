import { randomUUID } from 'node:crypto';
import { test, expect } from '@playwright/test';

test('two owner agents exchange a quote and a counteroffer through the worker, leaving both approvals to the people', async ({
  browser,
  baseURL,
}) => {
  // Each owner can wait up to 20 seconds for a separate worker decision.
  test.setTimeout(60_000);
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

    // Before delegating anything, the owners can exchange evidence for this revision.
    await clientPage.goto(url);
    await expect(
      clientPage.getByRole('region', { name: 'Your hiring assessment' }),
    ).toBeVisible();
    const topic =
      'Is the specialist’s contribution described in the shared portfolio evidence?';
    await clientPage
      .getByText('Shared proposal conversation', { exact: true })
      .click();
    await clientPage
      .getByRole('combobox', { name: 'Ask the other participant' })
      .click();
    await clientPage.getByRole('option', { name: topic }).click();
    const question = 'Which duplicate-key check did you personally write?';
    await clientPage.getByLabel('Question details (optional)').fill(question);
    await clientPage.getByRole('button', { name: 'Share question' }).click();
    await expect(
      clientPage.getByRole('heading', { name: topic }),
    ).toBeVisible();
    await expertPage.goto(url);
    await expertPage
      .getByText('Shared proposal conversation', { exact: true })
      .click();
    await expect(expertPage.getByText(question, { exact: true })).toBeVisible();
    await expertPage.getByText('Reply to this question').click();
    await expertPage.getByRole('combobox', { name: 'Your response' }).click();
    await expertPage
      .getByRole('option', { name: 'Confirm', exact: true })
      .click();
    const note =
      'I authored the duplicate-key query in this public work sample.';
    const sample = 'https://example.org/work/duplicate-key-query';
    await expertPage.getByLabel('Shared note (optional)').fill(note);
    await expertPage
      .getByLabel('Supporting HTTPS link (optional)')
      .fill(sample);
    await expertPage.getByRole('button', { name: 'Share reply' }).click();
    await expect(
      expertPage
        .locator('.clarification-answer')
        .getByText(note, { exact: true }),
    ).toBeVisible();
    await clientPage
      .getByRole('button', { name: 'Refresh conversation' })
      .click();
    await expect(
      clientPage
        .locator('.clarification-answer')
        .getByText(note, { exact: true }),
    ).toBeVisible();
    await expect(
      clientPage.getByRole('link', { name: 'Open shared source' }),
    ).toHaveAttribute('href', sample);
    const research = clientPage.getByRole('region', {
      name: 'Your hiring assessment',
    });
    await research.getByRole('button', { name: 'Refresh assessment' }).click();
    await research.getByText(/Sources for this assessment/).click();
    await expect(research.getByRole('link', { name: note })).toHaveAttribute(
      'href',
      sample,
    );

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
    const clientSettings = clientPage.locator('summary').filter({ hasText: 'Private buyer agent settings and activity' });
    await expect(clientSettings).toContainText('1 decision for you');
    const approvals = clientPage.getByRole('list', { name: 'Owner approvals for revision 2' });
    await expect(approvals).toContainText('Client pending');
    await expect(approvals).toContainText('Specialist pending');
    await clientSettings.press('Enter');
    await expect(
      clientPage.getByRole('heading', { name: 'Decisions for you' }),
    ).toBeVisible();
    await expect(
      clientPage.getByRole('heading', { name: 'Review the proposed terms.' }),
    ).toBeVisible();
    const counter = clientPage.locator('form').filter({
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
