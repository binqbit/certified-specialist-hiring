import { test, expect } from '@playwright/test';

test.use({ viewport: { width: 360, height: 800 } });

test('an invitation keeps the search context and explains how to resolve incompatible programmes or an expired brief', async ({ page }) => {
  const day = (offset) => new Date(Date.now() + offset * 86_400_000).toISOString().slice(0, 10);
  const deadline = day(30);
  const revisedDeadline = day(33);
  const actor = { id: 'local:client', name: 'Client' };
  const policy = 'aa'.repeat(32);
  const claim = { title: 'CSV review', issuer: 'Data centre', url: 'https://example.org/csv', policyId: policy };
  const offer = { id: 'review', title: 'Monthly review', ownerId: 'local:specialist', ownerName: 'Reviewer', specialty: 'Data', description: 'Check records.', qualifications: [claim, { ...claim, title: 'External award', policyId: null }], hourlyRateMicroCcd: 5000000, revision: 1, published: true };
  const brief = { id: 'restricted', title: 'Monthly export', ownerId: actor.id, description: 'Inspect missing IDs.', criteria: 'List source rows.', budgetMicroCcd: 10000000, remainingBudgetMicroCcd: 10000000, deadline, revision: 1, requirements: { acceptedPolicyIds: ['bb'.repeat(32)] } };
  const expired = { ...brief, id: 'old', title: 'Previous export', deadline: day(-2), requirements: { acceptedPolicyIds: [] } };
  const compatible = { ...brief, id: 'current', title: 'Current export', requirements: { acceptedPolicyIds: [policy] } };
  const writes = [];
  await page.route('**/api/session', r => r.fulfill({ json: { actor, localPersonas: [actor], walletNetwork: null } }));
  await page.route('**/api/offers/review', r => r.fulfill({ json: offer }));
  await page.route('**/api/briefs', r => r.fulfill({ json: [brief, expired, compatible] }));
  await page.route('**/api/briefs/old', r => {
    if (r.request().method() === 'PUT') {
      writes.push(r.request().postDataJSON());
      Object.assign(expired, { deadline: writes[0].deadline, revision: 2 });
    }
    return r.fulfill({ json: expired });
  });
  await page.goto('/offers/review?brief=restricted&q=monthly');
  await page.getByRole('button', { name: 'Share a brief' }).click();
  await expect(page.getByRole('main').getByRole('link', { name: 'Offer details' })).toHaveAttribute('href', '/offers/review?brief=restricted&q=monthly');
  await expect(page.getByRole('link', { name: 'Find another specialist' })).toHaveAttribute('href', '/?brief=restricted');
  const share = page.getByRole('button', { name: 'Share brief', exact: true });
  const field = page.getByRole('combobox', { name: 'Private brief' });
  const required = page.getByRole('combobox', { name: 'Required qualification' });
  await expect(share).toBeDisabled();
  await expect(required).toHaveCount(0);
  await field.click();
  await page.getByRole('option', { name: 'Current export' }).click();
  await expect(share).toBeDisabled();
  await required.click();
  await expect(page.getByRole('option', { name: /External award/ })).toHaveCount(0);
  await page.getByRole('option', { name: 'CSV review · Data centre' }).click();
  await expect(share).toBeEnabled();
  await field.click();
  await page.getByRole('option', { name: 'Previous export' }).click();
  await expect(required).toContainText('No specified qualification');
  await expect(share).toBeDisabled();
  await page.getByRole('link', { name: 'Update the deadline' }).click();
  await expect(page).toHaveURL('/briefs/old/edit?offer=review');
  await page.getByLabel('Deadline (UTC)').fill(revisedDeadline);
  await page.getByRole('button', { name: 'Save private brief' }).click();
  await expect(page).toHaveURL('/share/review?brief=old');
  await expect(field).toContainText('Previous export');
  await expect(share).toBeEnabled();
  expect(writes).toHaveLength(1);
  expect(writes[0]).toMatchObject({ expectedRevision: 1, deadline: revisedDeadline });
});
