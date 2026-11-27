import { expect, test } from '@playwright/test';

test.use({ viewport: { width: 360, height: 800 } });

const client = { id: 'local:client', name: 'Brief owner', avatarUrl: null };
const specialist = {
  id: 'local:specialist',
  name: 'CSV reviewer',
  avatarUrl: null,
};
const model = 'fixture-model';
const brief = {
  id: 'private-csv',
  ownerId: client.id,
  revision: 3,
  title: 'Review a CSV',
  description: 'Check monthly records',
  criteria: 'List missing entries',
  deadline: '2031-05-10',
  budgetMicroCcd: 30000000,
  remainingBudgetMicroCcd: 30000000,
};

async function session(page, actor) {
  await page.route('**/api/session', (route) =>
    route.fulfill({
      json: { actor, localPersonas: [actor], walletNetwork: null },
    }),
  );
}

test('the owner reviews a generated brief, keeps existing edits and alone decides when to save', async ({
  page,
}) => {
  await session(page, client);
  let status = 'idle',
    availableModel = 'previous-model',
    generated = 0,
    saved;
  const draft = {
    title: 'CSV inspection',
    description: 'Check the export for gaps.',
    criteria: 'Report each missing entry.',
    deadline: '2031-06-01',
    estimatedMinutes: 90,
    budgetMicroCcd: 42500000,
    questions: ['Which columns are required?'],
  };
  await page.route('**/api/agent/brief-draft', (route) => {
    if (route.request().method() === 'POST') {
      expect(route.request().headers()['x-csh-actor']).toBe(client.id);
      if (route.request().postDataJSON().expectedModel !== availableModel)
        return route.fulfill({
          status: 409,
          json: {
            error:
              'The available model changed. Refresh before generating a draft.',
          },
        });
      expect(route.request().postDataJSON()).toEqual({
        description: 'Review a CSV for 42.5 CCD by 2031-06-01.',
        expectedModel: model,
      });
      generated++;
      status = 'running';
      return route.fulfill({ json: { jobId: 'draft-1' } });
    }
    return route.fulfill({
      json: {
        jobId: generated ? 'draft-1' : null,
        availableModel,
        status,
        draft: status === 'completed' ? draft : null,
      },
    });
  });
  await page.route('**/api/briefs', (route) => {
    expect(route.request().method()).toBe('POST');
    saved = route.request().postDataJSON();
    return route.fulfill({ json: { ...brief, ...saved } });
  });
  await page.route('**/api/briefs/private-csv', (route) =>
    route.fulfill({ json: brief }),
  );
  await page.goto('/briefs/new');
  await page.getByLabel('Brief title').fill('My chosen title');
  await page.getByText('Draft from a description', { exact: true }).click();
  await page
    .getByLabel('What do you need done?')
    .fill('Review a CSV for 42.5 CCD by 2031-06-01.');
  const drafting = page.locator('summary').filter({ hasText: 'Draft from a description' });
  await drafting.press('Enter');
  await expect(page.getByLabel('What do you need done?')).toBeHidden();
  await drafting.press('Enter');
  await expect(page.getByLabel('What do you need done?')).toHaveValue(
    'Review a CSV for 42.5 CCD by 2031-06-01.',
  );
  await expect(
    page.getByText(/Your description will be sent to OpenAI/),
  ).toBeVisible();
  expect(generated).toBe(0);
  availableModel = model;
  await page.getByRole('button', { name: 'Generate brief draft' }).click();
  await expect(page.getByText(/The available model changed/)).toBeVisible();
  await page.getByRole('button', { name: 'Refresh draft settings' }).click();
  await expect(
    page.getByText(/will be sent to OpenAI \(fixture-model\)/),
  ).toBeVisible();
  await expect(page.getByLabel('What do you need done?')).toHaveValue(
    'Review a CSV for 42.5 CCD by 2031-06-01.',
  );
  expect(generated).toBe(0);
  await page.getByRole('button', { name: 'Generate brief draft' }).click();
  await expect(page.getByText('Preparing your brief draft…')).toBeVisible();
  status = 'completed';
  await expect(page.getByText(draft.questions[0])).toBeVisible({
    timeout: 8000,
  });
  await expect(page.getByLabel('Scope of work')).toHaveValue('');
  await page.getByRole('button', { name: 'Fill empty brief fields' }).click();
  await expect(page.getByLabel('Brief title')).toHaveValue('My chosen title');
  await expect(
    page.getByLabel('Private budget limit (CCD)', { exact: false }),
  ).toHaveValue('42.5');
  await expect(
    page.getByLabel('Estimated effort (minutes, optional)'),
  ).toHaveValue('90');
  expect(saved).toBeUndefined();
  await page.getByRole('button', { name: 'Save private brief' }).click();
  await expect(page).toHaveURL('/briefs/private-csv');
  expect(saved).toMatchObject({
    title: 'My chosen title',
    description: draft.description,
    criteria: draft.criteria,
    budgetMicroCcd: draft.budgetMicroCcd,
    deadline: draft.deadline,
    requirements: { estimatedMinutes: 90 },
  });
});

test('the client can search the catalogue beyond the visible page and inspect incomplete evidence', async ({
  page,
}) => {
  await session(page, client);
  const offerId = 'csv-review',
    title = 'CSV quality review';
  const match = {
    offerId: 'unrelated-offer',
    title: 'Unrelated first-page offer',
    assessment: {
      status: 'unknown',
      blockers: [],
      unknowns: ['capacityUnknown'],
      option: null,
      alternative: null,
      programmes: [],
      preferredPolicies: [],
      checkedAt: null,
      finalizedBlock: null,
    },
  };
  const item = {
    offerId,
    title,
    offerRevision: 4,
    status: 'unknown',
    briefExcerpt: 'monthly records',
    references: [
      {
        kind: 'source',
        label: 'Published review example',
        url: 'https://example.org/example',
      },
    ],
    reasonCodes: ['capacityUnknown'],
  };
  let queries = 0,
    candidateCount = 13,
    status = 'idle';
  await page.route('**/api/offers', (r) => r.fulfill({ json: [] }));
  await page.route('**/api/briefs/private-csv', (r) =>
    r.fulfill({ json: brief }),
  );
  await page.route('**/api/briefs/private-csv/matches?**', (r) =>
    r.fulfill({
      json: { briefRevision: brief.revision, items: [match], next: null },
    }),
  );
  await page.route('**/api/briefs/private-csv/matches/analysis', (route) => {
    if (route.request().method() === 'POST') {
      expect(route.request().headers()['x-csh-actor']).toBe(client.id);
      expect(route.request().postDataJSON()).toEqual({
        expectedBriefRevision: brief.revision,
        expectedModel: model,
      });
      queries++;
      status = 'pending';
      return route.fulfill({ json: { jobId: 'compare-1' } });
    }
    return route.fulfill({
      json: {
        availableModel: model,
        jobId: queries ? 'compare-1' : null,
        briefRevision: 3,
        candidateCount,
        assessedCount: Math.min(8, candidateCount),
        examinedCount: status === 'completed' ? 10 : undefined,
        status,
        items: status === 'completed' ? [item] : undefined,
      },
    });
  });
  await page.goto('/?brief=' + brief.id);
  await page
    .getByText('Check offers against this brief', { exact: true })
    .click();
  await expect(page.getByText('Unrelated first-page offer')).toBeVisible();
  await page.getByText('Find specialists with AI', { exact: true }).click();
  const panel = page.getByRole('region', { name: 'Private AI comparison' });
  await expect(panel.getByText(/13 published offers match/)).toBeVisible();
  await expect(panel.getByText(/up to 8 shortlisted offers/)).toBeVisible();
  expect(queries).toBe(0);
  await panel
    .getByRole('button', { name: 'Search marketplace with AI' })
    .click();
  await expect(panel.getByText('Comparison queued.')).toBeVisible();
  status = 'completed';
  await expect(panel.getByText('Checks incomplete')).toBeVisible({
    timeout: 8000,
  });
  await expect(panel.getByText(/Checked 10 of 13 matching offers/)).toContainText('Additional offers may fit');
  await expect(panel.getByRole('link', { name: title })).toHaveAttribute(
    'href',
    '/offers/csv-review?brief=private-csv',
  );
  await expect(
    panel.getByRole('link', { name: 'Published review example' }),
  ).toHaveAttribute('href', item.references[0].url);
  await expect(
    panel.getByText('Available hours have not been confirmed.'),
  ).toBeVisible();
  await page.reload();
  await page.getByText('Find specialists with AI', { exact: true }).click();
  await expect(panel.getByRole('link', { name: title })).toBeVisible();
  candidateCount = 0;
  status = 'stale';
  await page.getByText('Find specialists with AI', { exact: true }).click();
  await page.getByText('Find specialists with AI', { exact: true }).click();
  await expect(
    panel.getByRole('link', { name: 'Review brief requirements' }),
  ).toHaveAttribute('href', '/briefs/private-csv/edit');
  await expect(panel.getByRole('link', { name: title })).toHaveCount(0);
  await expect(panel.getByRole('button', { name: /Search.*AI/ })).toHaveCount(
    0,
  );
  expect(queries).toBe(1);
});

test('a specialist can opt into model turns, see a private result and stop future decisions', async ({
  page,
}) => {
  await session(page, specialist);
  const id = 'model-invitation';
  const routePath = '/api/proposals/' + id,
    agent = routePath + '/agent';
  const ownerSettings = {
    policyRevision: 2,
    mandateRevision: 3,
    minPriceMicroCcd: 1000000,
    maxPriceMicroCcd: 10000000,
    maxMinutes: 60,
    latestDeadline: '2031-05-10',
    expiresAt: '2031-05-01T00:00:00Z',
    canProposeQuote: true,
    canClarify: true,
  };
  const proposal = {
    ...brief,
    id,
    briefId: brief.id,
    briefRevision: 3,
    clientId: client.id,
    specialistId: specialist.id,
    specialistName: specialist.name,
    offerTitle: 'CSV review',
    offerId: 'csv-review',
    offerRevision: 4,
    status: 'invited',
    versions: [],
    revision: 1,
    qualifications: [],
    requiredQualification: null,
  };
  let availableModel = null,
    authorizedModel = null,
    enabled = false,
    jobs = [],
    toggles = [];
  await page.route('**' + routePath, (r) => r.fulfill({ json: proposal }));
  let contextUnavailable = false;
  await page.route('**' + agent + '/context', (r) => {
    if (contextUnavailable)
      return r.fulfill({ status: 503, json: { error: 'Proposal context unavailable.' } });
    return r.fulfill({
      json: {
        role: 'specialist',
        status: 'invited',
        revision: 1,
        settings: ownerSettings,
        ownerReviews: [],
        shared: {
          brief: { deadline: brief.deadline },
          clarifications: [],
          quotes: [],
        },
        modelNegotiation: {
          enabled: enabled && availableModel === authorizedModel,
          remainingTurns: enabled ? 2 : 0,
          availableModel,
          authorizedModel,
        },
      },
    });
  });
  await page.route('**' + agent + '/intents', (r) =>
    r.fulfill({ json: { items: [] } }),
  );
  await page.route('**' + agent + '/jobs', (r) =>
    r.fulfill({ json: { items: jobs } }),
  );
  await page.route('**' + agent + '/model', (r) => {
    const payload = r.request().postDataJSON();
    expect(r.request().headers()['x-csh-actor']).toBe(specialist.id);
    expect(payload).toEqual({
      enabled: !enabled,
      ...(!enabled && { expectedModel: availableModel }),
      expectedProposalRevision: 1,
      expectedPolicyRevision: 2,
      expectedMandateRevision: 3,
    });
    enabled = payload.enabled;
    authorizedModel = enabled ? payload.expectedModel : null;
    toggles.push(enabled);
    if (enabled)
      jobs = [
        {
          jobId: 'turn-1',
          source: 'model',
          status: 'running',
          createdAt: '2026-11-24T00:00:00Z',
          explanation: null,
          failure: null,
        },
      ];
    return r.fulfill({ json: { enabled, remainingTurns: enabled ? 2 : 0 } });
  });
  await page.goto('/proposals/' + id);
  await page
    .getByText('Private agent settings and activity', { exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'AI negotiation' });
  await expect(
    panel.getByText(/AI negotiation is currently unavailable/),
  ).toBeVisible();
  const queueHeading = page.getByRole('heading', { name: 'Background turns' });
  await expect(queueHeading).toBeVisible();
  contextUnavailable = true;
  await panel.getByRole('button', { name: 'Check availability' }).click();
  const offline = page.getByRole('alert').filter({ hasText: 'Proposal context unavailable.' });
  await expect(offline).toBeVisible();
  await expect(queueHeading).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Your agent activity' })).toBeVisible();
  contextUnavailable = false;
  availableModel = model;
  await offline.getByRole('button', { name: 'Try again' }).click();
  await expect(panel.getByText(/fixture-model/)).toBeVisible();
  await expect(queueHeading).toBeVisible();
  expect(toggles).toEqual([]);
  await panel.getByRole('button', { name: 'Start AI negotiation' }).click();
  const history = page.getByRole('list', { name: 'Your background turns' });
  await expect(history.getByText(/AI negotiation · Processing/)).toBeVisible();
  jobs[0] = {
    ...jobs[0],
    status: 'completed',
    explanation: 'The acceptance criteria need a sample row.',
    receipt: { outcome: 'ownerReview' },
  };
  await expect(history.getByText(/Your review is needed/)).toBeVisible({
    timeout: 8000,
  });
  await expect(history.getByText(jobs[0].explanation)).toBeVisible();
  availableModel = 'new-fixture-model';
  await expect(
    panel.getByText(/Paused · You authorized fixture-model/),
  ).toBeVisible({ timeout: 8000 });
  await panel.getByRole('button', { name: 'Stop AI negotiation' }).click();
  await expect(
    panel.getByRole('button', { name: 'Start AI negotiation' }),
  ).toBeVisible();
  expect(toggles).toEqual([true, false]);
});
