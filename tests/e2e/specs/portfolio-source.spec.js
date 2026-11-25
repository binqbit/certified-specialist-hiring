import { expect, test } from '@playwright/test';

test('the owner previews a GitHub record and chooses which portfolio evidence to publish', async ({
  page,
  baseURL,
}) => {
  const owner = 'local:specialist';
  await page.request.post('/api/session/local', {
    headers: { Origin: baseURL, 'X-CSH-Request': '1' },
    data: { id: owner },
  });
  const record = {
    id: 'snapshot-1',
    repository: 'example/quality',
    kind: 'pullRequest',
    pullRequest: 9,
    author: 'contributor',
    title: 'Test CSV imports',
    state: 'closed',
    checkedAt: '2026-01-02T12:00:00Z',
  };
  let reads = 0;
  await page.route('**/api/evidence/github', async (route) => {
    reads++;
    await route.fulfill({ json: record });
  });
  let submitted;
  await page.route('**/api/offers', async (route) => {
    if (route.request().method() !== 'POST') return route.continue();
    submitted = route.request().postDataJSON();
    await route.fulfill({
      json: { ...submitted, id: 'source-demo', ownerId: owner, revision: 1 },
    });
  });
  await page.goto('/offers/new');
  await page.getByLabel('Service title').fill('CSV review');
  await page.getByLabel('Specialty').fill('Data quality');
  await page.getByLabel('Hourly rate (CCD)').fill('48');
  await page
    .locator('textarea[name=description]')
    .fill('Check duplicate rows.');
  await page.getByRole('button', { name: 'Add evidence source' }).click();
  await page.getByLabel('What the source documents').fill('Validation code');
  const link = page.getByLabel('HTTPS source URL');
  await link.fill('https://github.com/example/quality/pull/9');
  await page.getByLabel('Your role').fill('Reviewer');
  await page
    .getByLabel('Your contribution')
    .fill('Tested duplicate-row handling.');
  expect(reads).toBe(0);
  await page.getByRole('button', { name: 'Check with GitHub' }).click();
  await expect(
    page.getByText('GitHub record · example/quality #9'),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Include checked record' }).click();
  await link.fill('https://github.com/example/new');
  await expect(
    page.getByText('GitHub record · example/quality #9'),
  ).toHaveCount(0);
  await link.fill('https://github.com/example/quality/pull/9');
  await page.getByRole('button', { name: 'Check with GitHub' }).click();
  await page.getByRole('button', { name: 'Include checked record' }).click();
  await page.getByLabel('Publish in directory').check();
  await page.getByRole('button', { name: 'Save published offer' }).click();
  await expect.poll(() => submitted?.evidence?.[0]?.github?.id).toBe(record.id);
  expect(submitted.evidence[0]).toMatchObject({
    role: 'Reviewer',
    contribution: 'Tested duplicate-row handling.',
  });
  expect(reads).toBe(2);
});

test('a client previews public page text before sharing it with a specialist', async ({
  page,
}) => {
  const actor = { id: 'local:client', name: 'Client', avatarUrl: null };
  const url = 'https://example.org/data-guide';
  const inspected = {
    id: 'page-one',
    url,
    finalUrl: 'https://docs.example.org/data-guide/acceptance',
    title: 'Acceptance examples',
    excerpt: 'A valid import contains exactly one row per customer.',
    observedAt: '2026-11-20T10:00:00Z',
  };
  const reads = [];
  await page.route('**/api/session', (r) =>
    r.fulfill({ json: { actor, localPersonas: [], walletNetwork: null } }),
  );
  await page.route('**/api/evidence/webpage', (r) => {
    const target = r.request().postDataJSON().url;
    expect(r.request().method()).toBe('POST');
    expect(r.request().headers()['x-csh-actor']).toBe(actor.id);
    reads.push(target);
    if (reads.length === 1)
      return r.fulfill({
        status: 422,
        json: { error: 'The page could not be read.' },
      });
    if (reads.length === 2)
      return r.fulfill({ json: { ...inspected, excerpt: '  ' } });
    return r.fulfill({ json: { ...inspected, url: target } });
  });
  let saved;
  await page.route('**/api/briefs', (r) => {
    if (r.request().method() === 'GET')
      return r.fulfill({ json: saved ? [saved] : [] });
    saved = {
      ...r.request().postDataJSON(),
      id: 'evidence-brief',
      ownerId: actor.id,
      revision: 1,
    };
    return r.fulfill({ json: saved });
  });
  await page.route('**/api/briefs/evidence-brief', (r) =>
    r.fulfill({ json: saved }),
  );
  await page.goto('/briefs/new');
  await page.getByLabel('Brief title').fill('Verify customer imports');
  await page.getByLabel('Scope of work').fill('Inspect the import rules.');
  await page
    .getByLabel('Acceptance criteria')
    .fill('Reproduce the documented import.');
  await page.getByLabel('Private budget limit (CCD)').fill('150');
  await page.getByLabel('Deadline (UTC)').fill('2032-02-11');
  const add = page.getByRole('button', { name: 'Add evidence source' });
  await add.click();
  const source = page.getByRole('group', { name: 'Source 1' });
  const link = source.getByLabel('HTTPS source URL');
  const check = source.getByRole('button', {
    name: 'Check public page',
    exact: true,
  });
  const include = source.getByRole('button', { name: 'Include checked page' });
  await link.fill(url);
  expect(reads).toHaveLength(0);
  await check.click();
  await expect(source.getByRole('alert')).toHaveText(
    'The page could not be read.',
  );
  await expect(include).toHaveCount(0);
  await check.click();
  await expect(source.getByRole('alert')).toContainText('No usable text');
  await expect(include).toHaveCount(0);
  await check.click();
  await expect(source.getByText(inspected.excerpt)).toBeVisible();
  await expect(
    source.getByRole('link', { name: inspected.finalUrl }),
  ).toHaveAttribute('href', inspected.finalUrl);
  await expect(
    source.locator('time[datetime="' + inspected.observedAt + '"]'),
  ).toBeVisible();
  await source.getByRole('button', { name: 'Discard preview' }).click();
  await expect(source.getByText(inspected.excerpt)).toHaveCount(0);
  await check.click();
  await include.click();
  await expect(source.getByLabel('What the source documents')).toHaveValue(
    inspected.title,
  );
  await link.fill('https://example.org/changed');
  await expect(source.getByText(inspected.excerpt)).toHaveCount(0);
  await expect(
    source.getByRole('button', { name: 'Remove checked page' }),
  ).toHaveCount(0);
  await link.fill(url);
  await check.click();
  await include.click();
  await add.click();
  const other = page.getByRole('group', { name: 'Source 2' });
  await other
    .getByLabel('HTTPS source URL')
    .fill('https://example.org/second-page');
  await other.getByLabel('What the source documents').fill('Other link only');
  await other
    .getByRole('button', { name: 'Check public page', exact: true })
    .click();
  await expect(
    other.getByRole('button', { name: 'Include checked page' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Save private brief' }).click();
  await expect(
    page.getByRole('heading', { name: 'Verify customer imports' }),
  ).toBeVisible();
  expect(reads).toEqual([
    url,
    url,
    url,
    url,
    url,
    'https://example.org/second-page',
  ]);
  expect(saved.requirements.sharedEvidence[0]).toMatchObject({
    url,
    title: inspected.title,
    webpage: inspected,
  });
  expect(saved.requirements.sharedEvidence[0]).not.toHaveProperty('excerpt');
  expect(saved.requirements.sharedEvidence[1]).not.toHaveProperty('webpage');
  const evidence = page.getByRole('list', { name: 'Project sources' });
  await expect(evidence.getByText(inspected.excerpt)).toBeVisible();
  await expect(
    evidence.getByRole('link', { name: 'Other link only' }),
  ).toBeVisible();
  await page.route('**/api/offers/published-source', (r) =>
    r.fulfill({
      json: {
        id: 'published-source',
        revision: 3,
        ownerId: 'local:specialist',
        ownerName: 'Specialist',
        title: 'Data reviews',
        qualifications: [],
        published: true,
      },
    }),
  );
  await page.goto('/share/published-source?brief=evidence-brief');
  const disclosure = page.getByRole('list', { name: 'Project sources' });
  await expect(disclosure.getByText(inspected.excerpt)).toBeVisible();
  await expect(
    disclosure.getByRole('link', { name: inspected.finalUrl }),
  ).toHaveAttribute('href', inspected.finalUrl);
});
