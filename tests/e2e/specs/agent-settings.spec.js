import { randomUUID } from 'node:crypto';
import { expect, test } from '@playwright/test';

test.use({ timezoneId: 'Asia/Kathmandu' });

test('specialist saves private limits, grants and revokes quote permission', async ({ page, request, baseURL }) => {
  const client = 'local:client';
  const specialist = 'local:specialist';
  const due = new Date(Date.now() + 30 * 86_400_000).toISOString().slice(0, 10);
  const path = '/api';

  async function post(session, endpoint, data, actor) {
    const headers = { Origin: baseURL, 'X-CSH-Request': '1', 'Idempotency-Key': randomUUID() };
    if (actor) headers['X-CSH-Actor'] = actor;
    const response = await session.post(path + endpoint, { headers, data });
    expect(response.ok(), await response.text()).toBeTruthy();
    return response.json();
  }

  await post(request, '/session/local', { id: client });
  const offer = await (await request.get(path + '/offers/sample-data-quality')).json();
  const brief = await post(request, '/briefs', {
    title: 'Quote permission ' + randomUUID().slice(0, 8),
    description: 'Review the CSV dataset.',
    criteria: 'Deliver a report identifying incomplete records.',
    budgetMicroCcd: 100_000_000, deadline: due,
  }, client);
  const proposal = await post(request, '/proposals', {
    briefId: brief.id, briefRevision: brief.revision,
    offerId: offer.id, offerRevision: offer.revision,
  }, client);

  await post(page.request, '/session/local', { id: specialist });
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto('/proposals/' + proposal.id);
  await page.getByText('Private agent settings and activity', { exact: true }).click();
  await expect(page.getByText('No agent activity for this proposal yet.')).toBeVisible();
  const save = page.getByRole('button', { name: 'Save quote limits' });
  const enable = page.getByRole('button', { name: 'Enable selected permissions' });
  const expiry = page.getByLabel('Permission expires (your local time)');
  await expect(enable).toHaveCount(0);
  await page.getByLabel('Minimum fixed price (CCD)').fill('25.500001');
  await page.getByLabel('Maximum fixed price (CCD)').fill('35');
  await page.getByLabel('Maximum effort (minutes)').fill('60');
  await page.getByLabel('Latest delivery date (UTC)').fill(due);
  await save.click();
  await expect(page.getByText('Private quote limits saved.', { exact: true })).toBeVisible();
  await expect(page.getByLabel('Minimum fixed price (CCD)')).toHaveValue('25.500001');
  await expect(enable).toBeDisabled();
  const olderTab = await page.context().newPage();
  await olderTab.goto(page.url());
  await olderTab.getByText('Private agent settings and activity', { exact: true }).click();
  await olderTab.getByLabel('Permission expires (your local time)').fill(due + 'T13:00');
  await expiry.fill(due + 'T09:00');
  await expiry.press('Alt+ArrowDown');
  const calendar = page.getByRole('dialog', { name: 'Permission expires (your local time)' });
  await calendar.getByLabel('Local time (24-hour)').fill('12:00');
  await calendar.getByRole('button', { name: 'Use date and time' }).click();
  await expect(expiry).toHaveValue(due + ' 12:00');
  const [mandate] = await Promise.all([
    page.waitForRequest(r => r.method() === 'PUT' && r.url().endsWith('/mandate')),
    enable.click(),
  ]);
  expect(mandate.postDataJSON().expiresAt).toBe(due + 'T06:15:00.000Z');
  await expect(page.getByText(/^Enabled until /)).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await olderTab.getByRole('button', { name: 'Enable selected permissions' }).click();
  await olderTab.getByRole('button', { name: 'Discard edits and reload settings' }).click();
  await expect(olderTab.getByText(/^Enabled until /)).toBeVisible();
  await olderTab.close();
  await page.getByRole('button', { name: 'Revoke permission' }).click();
  await expect(page.getByText('Agent permission revoked.', { exact: true })).toBeVisible();
  await expect(page.getByText('Permission is off.', { exact: true })).toBeVisible();

  const agent = '/proposals/' + proposal.id + '/agent';
  const draft = await post(page.request, agent + '/intents', {
    kind: 'proposeQuote', expectedProposalRevision: proposal.revision,
    expectedPolicyRevision: 1, expectedMandateRevision: 2,
    priceMicroCcd: 30_000_000, minutes: 45, deadline: due,
  }, specialist);
  expect(draft.outcome).toBe('draft');
  await page.getByRole('button', { name: 'Refresh activity' }).click();
  await expect(page.getByText('Private draft', { exact: true })).toBeVisible();

  await post(page.request, '/session/local', { id: client });
  await page.reload();
  await page.getByText('Private buyer agent settings and activity', { exact: true }).click();
  await expect(page.getByText('No agent activity for this proposal yet.')).toBeVisible();
  await expect(save).toBeVisible();
  await expect(page.getByLabel('Minimum fixed price (CCD)')).toHaveValue('');
  await expect(page.getByText('Private draft', { exact: true })).toHaveCount(0);
});
