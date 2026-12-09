import { test, expect } from '@playwright/test';

test.use({ viewport: { width: 360, height: 800 } });

const client = { id: 'local:client', name: 'Brief owner', avatarUrl: null };
const specialist = {
  id: 'local:specialist',
  name: 'Specialist',
  avatarUrl: null,
};
const brief = {
  id: 'data-brief',
  title: 'CSV audit',
  description: 'Identify duplicate rows',
  criteria: 'Supply a reproducible validation query',
  deadline: '2031-09-01',
  ownerId: client.id,
  revision: 1,
  budgetMicroCcd: 10000000,
  remainingBudgetMicroCcd: 10000000,
};
const proposal = {
  ...brief,
  id: 'invitation',
  briefId: brief.id,
  briefRevision: 1,
  clientId: client.id,
  specialistId: specialist.id,
  specialistName: specialist.name,
  offerTitle: 'Data quality audit',
  offerId: 'quality',
  offerRevision: 2,
  status: 'invited',
  versions: [],
  qualifications: [],
};
const checkedPage = {
  id: 'page-234',
  url: 'https://work.example.org/portfolio',
  finalUrl: 'https://work.example.org/cases/duplicates',
  title: 'Import review case study',
  excerpt: 'The import review covered two CSV formats.',
  observedAt: '2026-11-20T11:00:00Z',
};
const roleStatement = {
  kind: 'source',
  provenance: 'specialistSource',
  label: 'Deduplication query',
  url: 'https://github.com/example/quality/pull/8',
  observedOn: '2026-10-21',
  role: 'Data engineer',
  contribution: 'Implemented a duplicate detection query.',
  excerpt: 'The query flags repeated identifiers across all imported rows.',
  webpage: {
    ...checkedPage,
    url: 'https://github.com/example/quality/pull/8',
    finalUrl: 'https://github.com/example/quality/pull/8',
    title: 'Pull request discussion',
  },
  github: {
    id: '234',
    kind: 'pullRequest',
    repository: 'example/quality',
    checkedAt: '2026-11-20T12:00:00Z',
    pullRequest: 8,
    title: 'Detect duplicate rows',
    author: 'query-author',
    state: 'closed',
    mergedAt: '2026-11-19T12:00:00Z',
  },
};

async function workspace(page, actor) {
  const writes = [];
  await page.route('**/api/**', (r) =>
    r.fulfill({ status: 404, json: { error: 'Fixture route unavailable.' } }),
  );
  page.on('request', (request) => {
    if (
      !['GET', 'HEAD'].includes(request.method()) &&
      new URL(request.url()).pathname.startsWith('/api/')
    )
      writes.push(request.method() + ' ' + request.url());
  });
  await page.route('**/api/session', (r) =>
    r.fulfill({
      json: { actor, localPersonas: [client, specialist], walletNetwork: null },
    }),
  );
  await page.route('**/api/briefs/' + brief.id, (r) =>
    r.fulfill({ json: brief }),
  );
  await page.route('**/api/proposals/' + proposal.id, (r) =>
    r.fulfill({ json: proposal }),
  );
  return writes;
}

test('a candidate recommendation traces brief requirements to work samples and identifies unresolved evidence', async ({
  page,
}) => {
  const writes = await workspace(page, client);
  await page.route('**/api/offers', (r) => r.fulfill({ json: [] }));
  let response = {
    status: 'completed',
    jobId: 'search-one',
    availableModel: null,
    briefRevision: 1,
    candidateCount: 1,
    assessedCount: 1,
    checkedAt: '2026-11-21T18:00:00Z',
    items: [
      {
        offerId: proposal.offerId,
        offerRevision: 2,
        title: proposal.offerTitle,
        status: 'unknown',
        recommendation: 'verifyBeforeInviting',
        unknowns: ['capacityUnknown'],
        blockers: [],
        reasonCodes: [],
        references: [roleStatement],
        experienceEvidence: [roleStatement],
        alignments: [
          { briefExcerpt: brief.description, reference: roleStatement },
        ],
        unansweredBriefPoints: [brief.criteria],
        estimate: { priceMicroCcd: 9250000, deadline: brief.deadline },
        holderProof: 'presentationRequiredAtBooking',
      },
    ],
  };
  await page.route('**/api/briefs/' + brief.id + '/matches/analysis', (r) =>
    r.fulfill({ json: response }),
  );
  await page.goto('/?brief=' + brief.id);
  const toggle = page.getByText('Find specialists with AI', { exact: true });
  await toggle.click();
  const view = page.getByRole('region', { name: 'Private AI comparison' });
  await expect(
    view.getByText('Verify the open questions before inviting'),
  ).toBeVisible();
  await expect(
    view.getByRole('link', { name: proposal.offerTitle }),
  ).toHaveAttribute('href', '/offers/quality?brief=data-brief');
  const match = view.locator('.fit-alignment');
  await expect(
    match.getByText(brief.description, { exact: false }),
  ).toBeVisible();
  await expect(
    match.getByRole('link', { name: roleStatement.label }),
  ).toHaveAttribute('href', roleStatement.url);
  await expect(
    match.getByText(roleStatement.role, { exact: false }),
  ).toBeVisible();
  await expect(match.getByText(roleStatement.contribution)).toBeVisible();
  await expect(match.getByText(checkedPage.excerpt)).toBeVisible();
  await expect(match.getByText('Excerpt retrieved from the page')).toBeVisible();
  await expect(
    match.getByText(roleStatement.excerpt, { exact: false }),
  ).toBeVisible();
  await expect(
    match.getByText('Excerpt supplied by the participant'),
  ).toBeVisible();
  await expect(
    match.getByText(/GitHub record · example\/quality #8/),
  ).toBeVisible();
  await expect(match.getByText(/@query-author/)).toBeVisible();
  await expect(match.getByText(/Attribution of this work/)).toBeVisible();
  await expect(match.locator('time[datetime="2026-10-21"]')).toBeVisible();
  await expect(view.getByText(brief.criteria, { exact: true })).toBeVisible();
  await expect(view.getByText(/Estimated work price · 9.25 CCD/)).toBeVisible();
  await expect(
    view.getByText('Available hours have not been confirmed.'),
  ).toBeVisible();
  await expect(view.getByText(/More experience sources/)).toHaveCount(0);
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
  await toggle.click();
  response = {
    ...response,
    status: 'idle',
    candidateCount: 0,
    assessedCount: 0,
    items: [],
    emptyReason: 'noAcceptedQualification',
  };
  await toggle.click();
  await expect(
    view.getByText(/No matching offer lists one of the qualifications/),
  ).toBeVisible();
  await expect(
    view.getByRole('link', { name: 'Review brief requirements' }),
  ).toHaveAttribute('href', '/briefs/data-brief/edit');
  await toggle.click();
  response.emptyReason = 'noPublishedOffers';
  await toggle.click();
  await expect(
    view.getByRole('button', { name: 'Check the catalogue again' }),
  ).toBeVisible();
  await expect(
    view.getByRole('link', { name: 'Review brief requirements' }),
  ).toHaveCount(0);
  expect(writes).toEqual([]);
});

for (const role of ['client', 'specialist']) {
  test(
    role +
      ' can inspect a private hiring assessment without granting negotiation authority',
    async ({ page }) => {
      const buyer = role === 'client';
      const actor = buyer ? client : specialist;
      const writes = await workspace(page, actor);
      const label = buyer
        ? 'Your hiring assessment'
        : 'Your project assessment';
      const rationale = buyer
        ? 'Inspect the specialist’s sample before deciding whether to proceed.'
        : 'The shared scope and acceptance criteria support a fixed quote.';
      const source = buyer
        ? roleStatement
        : {
            label: 'Client acceptance example',
            url: 'https://example.org/sample',
            observedOn: '2026-10-10',
            webpage: { ...checkedPage, url: 'https://example.org/sample' },
          };
      let revision = 1;
      await page.route('**/api/proposals/invitation/agent/assessment', (r) =>
        r.fulfill({
          json: {
            role,
            proposalRevision: revision,
            checkedAt: '2026-11-21T18:00:00Z',
            finalizedBlock: null,
            recommendation: buyer ? 'requestClarification' : 'discussTerms',
            summary: rationale,
            findings: [
              {
                state: 'known',
                topic: 'scope',
                detail: 'The scope covers three reporting periods.',
              },
              {
                state: 'unknown',
                topic: 'access',
                detail:
                  'Access to the source records still needs confirmation.',
              },
            ],
            sources: [
              {
                ...source,
                kind: buyer ? 'portfolio' : 'brief',
                title: source.label,
              },
            ],
          },
        }),
      );
      await page.goto('/proposals/invitation');
      const assessment = page.getByRole('region', { name: label });
      await expect(assessment.getByText(rationale)).toBeVisible();
      await expect(
        assessment.getByText('Private to you', { exact: false }),
      ).toBeVisible();
      await expect(
        assessment.getByText(
          'Access to the source records still needs confirmation.',
        ),
      ).toBeVisible();
      await expect(
        assessment.getByText('The scope covers three reporting periods.'),
      ).toBeVisible();
      await assessment.getByText('Sources for this assessment (1)').click();
      await expect(
        assessment.getByRole('link', { name: source.label }),
      ).toHaveAttribute('href', source.url);
      if (buyer) {
        await expect(assessment.getByText(/@query-author/)).toBeVisible();
        await assessment
          .getByRole('button', { name: 'Open shared conversation' })
          .click();
        await expect(
          page.locator('summary').filter({ hasText: 'Shared proposal conversation' }),
        ).toBeFocused();
      } else {
        await expect(assessment.getByText(checkedPage.excerpt)).toBeVisible();
        await expect(
          assessment.getByRole('link', { name: checkedPage.finalUrl }),
        ).toHaveAttribute('href', checkedPage.finalUrl);
        await expect(
          assessment.locator('time[datetime="' + checkedPage.observedAt + '"]'),
        ).toBeVisible();
        await expect(
          assessment.getByRole('link', { name: 'Draft terms for this brief' }),
        ).toHaveAttribute('href', '/proposals/invitation/quote');
      }
      revision++;
      await assessment
        .getByRole('button', { name: 'Refresh assessment' })
        .click();
      await expect(
        assessment.getByRole('button', { name: 'Refresh proposal' }),
      ).toBeVisible();
      await expect(assessment.getByText(rationale)).toHaveCount(0);
      expect(writes).toEqual([]);
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
      ).toBe(true);
    },
  );
}

test('a specialist replies with a shared source while model permissions are off', async ({
  page,
}) => {
  const writes = await workspace(page, specialist);
  const question = {
    id: 'work-sample',
    topic: 'portfolioContribution',
    askedBy: client.id,
    proposalRevision: 1,
    answer: null,
  };
  const shared = {
    note: 'The example covers the deduplication query. Sample outcomes are unavailable.',
    sourceUrl: 'https://example.org/query',
  };
  const history = [question];
  const path = '**/api/proposals/invitation/agent';
  await page.route(path + '/context', (route) =>
    route.fulfill({
      json: {
        role: 'specialist',
        revision: 1,
        status: 'invited',
        modelNegotiation: {
          enabled: false,
          availableModel: null,
          authorizedModel: null,
          remainingTurns: 0,
        },
        settings: {
          policyRevision: 0,
          mandateRevision: 0,
          canClarify: false,
          canProposeQuote: false,
        },
        ownerReviews: [],
        shared: {
          brief: { deadline: brief.deadline },
          quotes: [],
          clarifications: history,
        },
      },
    }),
  );
  for (const suffix of ['/intents', '/jobs'])
    await page.route(path + suffix, (route) =>
      route.fulfill({ json: { items: [] } }),
    );
  let answerConflict = true;
  await page.route(path + '/clarifications/work-sample/answer', (route) => {
    expect(route.request().method()).toBe('POST');
    expect(route.request().headers()['x-csh-actor']).toBe(specialist.id);
    const payload = route.request().postDataJSON();
    if (answerConflict) {
      answerConflict = false;
      return route.fulfill({ status: 409, json: { error: 'Refresh the current question before retrying.' } });
    }
    expect(payload).toEqual({
      expectedProposalRevision: 1,
      answer: 'notKnown',
      ...shared,
    });
    Object.assign(question, {
      answer: payload.answer,
      ...shared,
      humanReply: true,
      answeredBy: specialist.id,
      answeredAt: '2026-11-25T08:00:00Z',
    });
    return route.fulfill({ json: { clarificationId: question.id } });
  });
  await page.route(path + '/clarifications', (route) => {
    expect(route.request().method()).toBe('POST');
    expect(route.request().headers()['x-csh-actor']).toBe(specialist.id);
    expect(route.request().postDataJSON()).toEqual({
      expectedProposalRevision: 1,
      topic: 'projectMaterials',
      questionText: null,
    });
    history.push({
      id: 'client-project',
      topic: 'projectMaterials',
      askedBy: specialist.id,
      proposalRevision: 1,
      humanQuestion: true,
      answer: null,
    });
    return route.fulfill({ json: { clarificationId: 'client-project' } });
  });
  await page.goto('/proposals/invitation');
  const conversation = page.locator('summary').filter({ hasText: 'Shared proposal conversation' });
  await expect(conversation).toContainText('1 question for you');
  await conversation.press('Enter');
  await page.getByText('Reply to this question').click();
  await page.getByRole('combobox', { name: 'Your response' }).click();
  await page.getByRole('option', { name: 'I don’t know yet' }).click();
  await page
    .getByLabel('Supporting HTTPS link (optional)')
    .fill(shared.sourceUrl);
  await page.getByRole('button', { name: 'Share reply' }).click();
  await expect(
    page.getByText(/Add a note describing the source/),
  ).toBeVisible();
  expect(writes).toEqual([]);
  await page.getByLabel('Shared note (optional)').fill(shared.note);
  await page.locator('summary').filter({ hasText: 'Private agent settings and activity' }).press('Enter');
  await expect(page.getByLabel('Shared note (optional)')).toBeHidden();
  await page.getByLabel('Maximum effort (minutes)').fill('95');
  await conversation.press('Enter');
  await expect(page.getByLabel('Shared note (optional)')).toHaveValue(shared.note);
  await expect(page.getByLabel('Supporting HTTPS link (optional)')).toHaveValue(shared.sourceUrl);
  await page.getByRole('button', { name: 'Share reply' }).click();
  await expect(page.getByText('Refresh the current question before retrying.')).toBeVisible();
  await page.getByRole('button', { name: 'Refresh question', exact: true }).click();
  await expect(page.getByLabel('Shared note (optional)')).toHaveValue(shared.note);
  await page.getByRole('button', { name: 'Share reply' }).click();
  await expect(conversation).not.toContainText('1 question for you');
  await expect(page.getByText('Still unknown', { exact: true })).toBeVisible();
  await expect(page.getByText(shared.note)).toBeVisible();
  await expect(
    page.getByRole('link', { name: 'Open shared source' }),
  ).toHaveAttribute('href', shared.sourceUrl);
  await expect(page.getByText('Reply to this question')).toHaveCount(0);
  expect(writes.length).toBe(2);
  const ask = page.getByRole('combobox', { name: 'Ask the other participant' });
  await ask.click();
  await expect(
    page.getByRole('option', { name: /specialist’s contribution/ }),
  ).toHaveCount(0);
  await page
    .getByRole('option', { name: 'Has the client shared project references?' })
    .click();
  await page.getByRole('button', { name: 'Share question' }).click();
  await expect(
    page.getByRole('heading', {
      name: 'Has the client shared project references?',
    }),
  ).toBeVisible();
  const asked = page
    .locator('.shared-question')
    .filter({ hasText: 'Has the client shared project references?' });
  await expect(asked.getByText('You asked', { exact: false })).toBeVisible();
  await expect(asked.getByText('Awaiting reply')).toBeVisible();
  await ask.click();
  await expect(
    page.getByRole('option', {
      name: 'Has the client shared project references?',
    }),
  ).toHaveCount(0);
  expect(writes.length).toBe(3);
  await page.locator('summary').filter({ hasText: 'Private agent settings and activity' }).press('Enter');
  await expect(page.getByLabel('Maximum effort (minutes)')).toHaveValue('95');
});

test('a specialist researches the task and its sourced gaps without enabling negotiation', async ({
  page,
}) => {
  const writes = await workspace(page, specialist);
  const agent = '**/api/proposals/invitation/agent';
  const recommendation = {
    role: 'specialist',
    proposalRevision: 1,
    checkedAt: '2026-11-20T12:00:00Z',
    finalizedBlock: null,
    recommendation: 'requestClarification',
    summary: 'Ask about access to the identifier glossary.',
    findings: [
      {
        state: 'unknown',
        topic: 'scope',
        detail: 'Glossary access is unspecified.',
      },
    ],
    sources: [],
  };
  await page.route(agent + '/assessment', (r) =>
    r.fulfill({ json: recommendation }),
  );
  let status = 'idle',
    calls = 0,
    availableModel = 'gpt-6-luna';
  await page.route(agent + '/research', (r) => {
    if (r.request().method() === 'POST') {
      expect(r.request().postDataJSON()).toEqual({
        expectedProposalRevision: 1,
        expectedModel: availableModel,
      });
      expect(r.request().headers()['x-csh-actor']).toBe(specialist.id);
      calls++;
      if (calls === 1) {
        availableModel = 'different-consent-model';
        return r.fulfill({
          status: 409,
          json: { error: 'The configured research model changed.' },
        });
      }
      status = calls === 2 ? 'failed' : 'completed';
      return r.fulfill({ json: { jobId: 'run-one' } });
    }
    return r.fulfill({
      json: {
        status,
        ...(status === 'failed' && { reason: 'invalidEvidence', inputsChanged: true }),
        ...(status === 'unavailable' && { reason: 'eligibilityUnavailable' }),
        proposalRevision: 1,
        availableModel,
        jobId: status === 'idle' ? null : 'run-one',
        ...(status === 'completed' && {
          model: availableModel,
          checkedAt: recommendation.checkedAt,
          report: {
            ...recommendation,
            alignments: [
              {
                briefExcerpt: 'Identify duplicate rows',
                source: {
                  kind: 'brief',
                  title: 'Sample dataset description',
                  url: 'https://example.org/dataset',
                },
              },
              {
                briefExcerpt: 'Return the issue list',
                source: {
                  kind: 'offer',
                  title: 'CSV service',
                  suppliedBy: 'specialist',
                  scope: 'Provide a downloadable CSV report.',
                },
              },
            ],
            unansweredBriefPoints: ['Who provides the identifier glossary?'],
          },
        }),
      },
    });
  });
  await page.goto('/proposals/invitation');
  await page
    .getByText('Research this proposal with AI', { exact: true })
    .click();
  expect(calls).toBe(0);
  await page.getByRole('button', { name: 'Compare evidence with AI' }).click();
  await expect(
    page.getByText('The configured research model changed.'),
  ).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Compare evidence with AI' }),
  ).toBeDisabled();
  await page.getByRole('button', { name: 'Refresh comparison' }).click();
  await expect(
    page.getByText(/OpenAI \(different-consent-model\)/),
  ).toBeVisible();
  expect(calls).toBe(1);
  await page.getByRole('button', { name: 'Compare evidence with AI' }).click();
  await expect(page.getByRole('alert')).toContainText('references could not be matched');
  await expect(page.getByRole('alert')).toContainText('proposal context also changed');
  expect(calls).toBe(2);
  await page.getByRole('button', { name: 'Run comparison again' }).click();
  await expect(
    page.getByText('Who provides the identifier glossary?', { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole('link', { name: /Sample dataset description/ }),
  ).toHaveAttribute('href', 'https://example.org/dataset');
  expect(calls).toBe(3);
  await expect(page.getByText('Scope offered by the specialist', { exact: true })).toBeVisible();
  await expect(page.getByText('Provide a downloadable CSV report.', { exact: true })).toBeVisible();
  status = 'unavailable';
  await page.reload();
  await page.getByText('Research this proposal with AI', { exact: true }).click();
  const recheck = page.getByRole('button', { name: 'Recheck saved comparison' });
  await expect(recheck).toBeVisible();
  await expect(page.getByRole('button', { name: 'Run comparison again' })).toHaveCount(0);
  await expect(page.getByText('Who provides the identifier glossary?', {exact: true})).toHaveCount(0);
  status = 'completed';
  await recheck.click();
  await expect(page.getByText('Who provides the identifier glossary?', {exact: true})).toBeVisible();
  expect(calls).toBe(3);
  expect(writes).toEqual(
    Array(3).fill(
      expect.stringMatching(
        /^POST .*\/api\/proposals\/invitation\/agent\/research$/,
      ),
    ),
  );
});
