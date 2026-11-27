import { randomUUID } from 'node:crypto';
import { test, expect } from '@playwright/test';

async function chooseAccount(page, name) {
  await page.getByRole('dialog').getByRole('button', { name: new RegExp(name) }).click();
  await expect(page.getByRole('button', { name, exact: true })).toBeVisible();
}

async function signIn(page, name) {
  await page.goto('/');
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await chooseAccount(page, name);
}

async function noHorizontalScroll(page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBeTruthy();
}

async function chooseOption(page, field, optionName) {
  await field.click();
  await page.getByRole('listbox').getByRole('option', { name: optionName, exact: true }).click();
  await expect(field).toHaveAttribute('aria-expanded', 'false');
}

test('directory choices distinguish keyboard focus from the applied specialty and sort', async ({ page }) => {
  await page.goto('/');
  const specialty = page.getByRole('combobox', { name: 'Specialty', exact: true });
  const sort = page.getByRole('combobox', { name: 'Sort services' });
  const aws = page.getByRole('link', { name: 'AWS architecture readiness review' });
  const csv = page.getByRole('link', { name: 'CSV data quality review' });
  await expect(aws).toBeVisible();
  await expect(csv).toBeVisible();

  const list = page.getByRole('listbox');
  await specialty.press('Space');
  const all = list.getByRole('option', { name: 'All specialties' });
  await expect(all).toHaveAttribute('aria-selected', 'true');
  await expect(all.locator('svg.lucide-check')).toBeVisible();
  const cloud = list.getByRole('option', { name: 'Cloud architecture' });
  const data = list.getByRole('option', { name: 'Data quality' });
  const platform = list.getByRole('option', { name: 'Platform engineering' });
  const icons = [];
  for (const option of [cloud, data, platform]) {
    const icon = option.locator('svg').first();
    await expect(icon).toBeVisible();
    icons.push(await icon.getAttribute('class'));
  }
  expect(new Set(icons).size).toBe(3);
  await specialty.press('ArrowDown');
  await expect(specialty).toHaveAttribute('aria-activedescendant', await cloud.getAttribute('id'));
  await expect(cloud).toHaveAttribute('aria-selected', 'false');
  await expect(csv).toBeVisible();
  await specialty.press('Escape');
  await expect(list).toBeHidden();
  await expect(specialty).toBeFocused();
  await expect(specialty).toContainText('All specialties');
  await expect(page).not.toHaveURL(/specialty=/);

  await specialty.press('Enter');
  await page.keyboard.type('cl');
  await expect(specialty).toHaveAttribute('aria-activedescendant', await cloud.getAttribute('id'));
  await specialty.press('Enter');
  await expect(specialty).toContainText('Cloud architecture');
  await expect(page).toHaveURL(/specialty=Cloud(?:%20|\+)architecture/);
  await expect(aws).toBeVisible();
  await expect(csv).toBeHidden();
  await specialty.click();
  await expect(cloud.locator('svg.lucide-check')).toBeVisible();
  await page.getByRole('searchbox').click();
  await expect(list).toBeHidden();
  await chooseOption(page, specialty, 'All specialties');
  await chooseOption(page, sort, 'Lowest rate');
  await expect(page).toHaveURL(/sort=rate/);
  const titles = page.getByRole('article').getByRole('heading', { level: 3 })
    .filter({ hasText: /^(CSV data quality review|Kubernetes deployment review|AWS architecture readiness review)$/ });
  await expect(titles).toHaveText(['CSV data quality review', 'Kubernetes deployment review', 'AWS architecture readiness review']);
});

test('directory choices and their selected labels fit compact screens', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('link', { name: 'Kubernetes deployment review' })).toBeVisible();
  const specialty = page.getByRole('combobox', { name: 'Specialty', exact: true });
  const sort = page.getByRole('combobox', { name: 'Sort services' });
  await chooseOption(page, specialty, 'Platform engineering');
  await chooseOption(page, sort, 'Lowest rate');
  await page.evaluate(() => document.fonts.ready);
  for (const width of [280, 320, 361, 375, 390, 431, 768]) {
    await page.setViewportSize({ width, height: 844 });
    await noHorizontalScroll(page);
    for (const [field, selected] of [[specialty, 'Platform engineering'], [sort, 'Lowest rate']]) {
      const label = field.getByText(selected, { exact: true });
      await expect(label).toBeVisible();
      const singleLine = await label.evaluate(el => {
        const text = document.createRange();
        text.selectNodeContents(el);
        return el.scrollWidth <= el.clientWidth + 1 && text.getClientRects().length === 1;
      });
      expect(singleLine, `Selected option should fit on one line at ${width}px`).toBe(true);
      await field.click();
      const list = page.getByRole('listbox');
      const option = list.getByRole('option', { name: selected, exact: true });
      await expect(option).toHaveAttribute('aria-selected', 'true');
      await expect(option.locator('svg.lucide-check')).toBeVisible();
      const box = await list.boundingBox();
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(width + 1);
      await field.press('Escape');
    }
  }
});

test('directory search, issuer sources and qualification guide are usable on a narrow screen', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto('/?specialty=Data+quality&q=csv');
  await expect(page.getByRole('heading', { name: 'Specialist directory' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'CSV data quality review' })).toBeVisible();
  const search = page.getByRole('searchbox');
  const specialty = page.getByRole('combobox', { name: 'Specialty' });
  await expect(search).toHaveValue('csv');
  await expect(specialty).toContainText('Data quality');
  await page.getByRole('button', { name: 'Clear search' }).click();
  await expect(search).toHaveValue('');
  await expect(search).toBeFocused();
  await expect(specialty).toContainText('Data quality');
  await expect(page).toHaveURL(url => !url.searchParams.has('q') && url.searchParams.get('specialty') === 'Data quality');
  await search.fill('no such service in this workspace');
  await expect(page.getByRole('heading', { name: 'No matching services' })).toBeVisible();
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(page).toHaveURL('/');
  await chooseOption(page, specialty, 'Data quality');
  await search.fill('ISTQB');
  await expect(page.getByRole('article')).toHaveCount(1);
  await noHorizontalScroll(page);
  await page.getByRole('link', { name: 'CSV data quality review' }).click();
  await expect(page.getByRole('heading', { name: 'CSV data quality review' })).toBeVisible();
  await expect(page.getByRole('link', { name: /View source/ })).toHaveAttribute('href', /^https:\/\/istqb\.org\//);
  await page.getByRole('main').getByRole('link', { name: 'Directory', exact: true }).click();
  await expect(search).toHaveValue('ISTQB');
  await page.getByRole('banner').getByRole('link', { name: /^Certified/ }).click();
  await expect(search).toHaveValue('');
  await expect(page.getByRole('combobox', { name: 'Specialty' })).toContainText('All specialties');
  await expect(page).toHaveURL('/');
  await page.goBack();
  await expect(search).toHaveValue('ISTQB');
  await expect(page.getByRole('combobox', { name: 'Specialty' })).toContainText('Data quality');
  await expect(page).toHaveURL(url => url.pathname === '/' && !url.hash &&
    url.searchParams.get('q') === 'ISTQB' && url.searchParams.get('specialty') === 'Data quality');
  await page.goForward();
  await expect(page).toHaveURL('/');
  await expect(search).toHaveValue('');
  const menu = page.getByRole('button', { name: /navigation/i });
  const guide = page.getByRole('link', { name: 'Qualifications', exact: true });
  await expect(guide).toBeHidden();
  await menu.press('Enter');
  await expect(guide).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(menu).toBeFocused();
  await expect(guide).toBeHidden();
  await menu.press('Enter');
  await guide.press('Enter');
  await expect(page.getByRole('heading', { name: 'Qualification guide' })).toBeVisible();
  await expect(menu).toHaveAttribute('aria-expanded', 'false');
  await expect(page.getByRole('link', { name: 'Issuer verification' }).first()).toBeVisible();
  await noHorizontalScroll(page);
});

test('returning from a service restores the mobile reader to that result', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 680 });
  await page.goto('/');
  const result = page.locator('.offer-card h3 a').last();
  const offer = await result.getAttribute('href');
  await result.press('Enter');
  await expect(page).toHaveURL(offer);
  await expect(page.locator('.service-sheet h1')).toBeVisible();
  await page.goBack();
  await expect(result).toBeFocused();
  await expect(result).toBeInViewport();
});

test('offering a service from the mobile directory resumes after sign-in', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 700 });
  await page.goto('/');
  const offer = page.getByRole('button', { name: 'Offer a service', exact: true });
  await offer.press('Enter');
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(offer).toBeFocused();
  await offer.press('Enter');
  await chooseAccount(page, 'Olena Kovalenko');
  await expect(page.getByRole('heading', { name: 'Create an offer' })).toBeVisible();
  await expect(page.getByRole('main')).toBeFocused();
  await expect(page).toHaveTitle('Create an offer · Certified');
  await page.getByRole('banner').getByRole('link', { name: 'My workspace', exact: true }).click();
  await page.getByRole('link', { name: 'My offers', exact: true }).click();
  await expect(page.getByRole('link', { name: /CSV data quality review/ })).toBeVisible();
  await noHorizontalScroll(page);
});

test('booking form requires an explicit fallback auditor and retains the full address', async ({ page }) => {
  const id = 'choice-reviewer';
  const member = '2xdTv8awN1BjgYEw8W1BVXVtiEwG2b29U8KoZQqJr9VH76ZLbo';
  const fallback = '31iyK22Ee9YLhPcXZ5WybGXooRhPfC2QNKakzScQX8qXMahrZA';
  await signIn(page, 'Maya Chen');
  // Supply booking data locally so this form test never requires wallet funds or a node.
  await page.route('**/api/proposals/' + id, route => route.fulfill({ json: {
    id, clientId: 'local:client', specialistId: 'local:specialist', specialistName: 'Olena Kovalenko',
    status: 'agreed', title: 'Reviewer choice', offerTitle: 'Data quality', deadline: '2031-02-01',
    description: 'Review records', criteria: 'Report errors', qualifications: [], versions: [],
  } }));
  let workFunding;
  await page.route('**/api/proposals/' + id + '/booking', route => route.fulfill({ json: {
    mode: 'testnet', genesisHash: 'bd'.repeat(32), marketplace: { index: '1', subindex: '0' },
    request: null, qualification: { code: 'QA', registry: '42,0' },
    workFunding,
    list: { name: 'Reviewers', revision: '1', members: [member, fallback] },
  } }));
  const submissions = [];
  await page.route('**/api/proposals/' + id + '/booking/prepare', async route => {
    submissions.push(route.request().postDataJSON());
    await route.fulfill({ status: 409, json: { error: 'Fixture ends at funding review.' } });
  });
  await page.setViewportSize({ width: 320, height: 650 });
  await page.goto('/proposals/' + id);
  await expect(page.getByText(/New funding is unavailable on this marketplace/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Review funding and fees' })).toHaveCount(0);
  expect(submissions).toHaveLength(0);
  workFunding = {deliveryKey:'39'.repeat(32)};
  await page.getByRole('button', { name: 'Refresh finalized state' }).click();
  await page.getByRole('checkbox', { name: member }).check();
  await page.getByLabel(/Votes required/).fill('1');
  await page.getByLabel(/Dispute policy/).fill('Review both reports.');
  for (const label of ['Response', 'First round', 'Repeat round', 'Fallback']) {
    await page.getByRole('spinbutton', { name: label, exact: true }).fill('24');
  }
  await expect(page.getByLabel(/Client review period/)).toHaveValue('72');
  await page.getByLabel(/Included corrections/).fill('0');
  const field = page.getByRole('combobox', { name: 'Fallback auditor' });
  const review = page.getByRole('button', { name: 'Review funding and fees' });
  await review.click();
  await expect(field).toBeFocused();
  await expect(field).toHaveAttribute('aria-invalid', 'true');
  expect(submissions).toHaveLength(0);
  await field.press('Space');
  const candidate = page.getByRole('option', { name: fallback, exact: true });
  await expect(candidate).toBeVisible();
  const text = candidate.getByText(fallback);
  expect(await text.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await candidate.click();
  await expect(field).toContainText(fallback);
  await noHorizontalScroll(page);
  await review.click();
  await expect.poll(() => submissions.length).toBe(1);
  expect(submissions[0]).toMatchObject({ members: [member], fallback, threshold: 1,
    delivery:{deliveryKey:'39'.repeat(32),reviewHours:72,maxCorrections:0} });
});

test('specialist and client agree to the same quote and a third account cannot see the brief', async ({ browser, baseURL }) => {
  const clientCtx = await browser.newContext({ baseURL });
  const specialistCtx = await browser.newContext({ baseURL });
  const observerCtx = await browser.newContext({ baseURL });
  try {
    const [client, specialist, observer] = await Promise.all([clientCtx.newPage(), specialistCtx.newPage(), observerCtx.newPage()]);
    await Promise.all([signIn(client, 'Maya Chen'), signIn(specialist, 'Olena Kovalenko')]);
    const run = randomUUID().slice(0, 8);
    const service = 'Import file review ' + run;
    const brief = 'Client import ' + run;
    const nextMonth = new Date(Date.now() + 30 * 86400_000).toISOString().slice(0, 10);

    await specialist.getByRole('banner').getByRole('link', { name: 'My workspace', exact: true }).click();
    await specialist.getByRole('link', { name: 'My offers', exact: true }).click();
    await specialist.getByRole('link', { name: 'Create offer' }).click();
    await specialist.getByLabel('Service title').fill(service);
    await specialist.getByLabel('Specialty', { exact: true }).fill('Import validation');
    await specialist.getByLabel('Hourly rate (CCD)').fill('68.25');
    await specialist.getByLabel('Service description').fill('Check a customer import and document invalid rows.');
    await specialist.getByRole('button', { name: 'Add deadline rate' }).click();
    await specialist.getByLabel(/Due within/).fill('2');
    await specialist.getByLabel(/Percentage of base rate/).fill('125.5');
    await specialist.getByRole('button', { name: 'Add qualification' }).click();
    await specialist.getByLabel('Qualification title').fill('Import methods');
    await specialist.getByLabel('Issuer', { exact: true }).fill('Example training centre');
    await specialist.getByLabel('Source URL').fill('https://example.invalid/course');
    const policy = 'ab'.repeat(32);
    await specialist.getByLabel(/Web3 ID policy ID/).fill(policy);
    await specialist.getByRole('checkbox', { name: /Publish in directory/ }).check();
    await specialist.getByRole('button', { name: 'Save published offer' }).click();
    await expect(specialist.getByRole('link', { name: new RegExp(service) })).toBeVisible();

    await client.getByRole('link', { name: 'Create a brief' }).click();
    await client.getByLabel('Brief title').fill(brief);
    await client.getByLabel('Scope of work').fill('Review 500 rows of customer records.');
    await client.getByLabel('Acceptance criteria').fill('Deliver the invalid row numbers.');
    await client.getByLabel(/Private target budget/).fill('195');
    await client.getByLabel(/Private budget limit/).fill('997.567');
    await client.locator('summary').filter({ hasText: 'Specialist matching preferences' }).click();
    await client.getByLabel(/Estimated effort/).fill('100');
    await client.getByLabel(/Acceptable Web3 ID policies/).fill(policy);
    await client.getByLabel(/Deadline \(UTC\)/).fill(nextMonth);
    await client.getByRole('button', { name: 'Save private brief' }).click();
    await expect(client.getByRole('heading', { name: brief, level: 1 })).toBeVisible();
    await expect(client.getByText('997.567 CCD', { exact: true })).toBeVisible();
    const briefUrl = client.url();
    await observer.goto(briefUrl);
    await expect(observer.getByRole('button', { name: 'Open workspace' })).toBeVisible();
    await observer.getByRole('button', { name: 'Sign in', exact: true }).click();
    await chooseAccount(observer, 'Alex Morgan');
    await expect(observer).toHaveURL(briefUrl);
    await expect(observer.getByRole('alert')).toContainText('Record not found');
    await expect(observer.getByText('997.567 CCD')).toHaveCount(0);

    await client.getByRole('main').getByRole('link', { name: 'Find a specialist' }).click();
    const matchList = client.locator('details').filter({has:client.getByText('Check offers against this brief',{exact:true})});
    await matchList.locator('summary').click();
    await expect(matchList.getByText('Available hours have not been confirmed.').first()).toBeVisible();
    await matchList.locator('summary').click();
    const customSpecialty = client.getByRole('combobox', { name: 'Specialty', exact: true });
    await chooseOption(client, customSpecialty, 'Import validation');
    await expect(customSpecialty.locator('svg.choice-leading')).toBeVisible();
    await client.getByRole('searchbox').fill(service);
    await client.getByRole('link', { name: service, exact: true }).click();
    await expect(client.getByText('Policy ' + policy)).toBeVisible();
    await client.getByRole('button', { name: 'Share a brief' }).click();
    await chooseOption(client, client.getByRole('combobox', { name: 'Private brief', exact: true }), brief);
    await chooseOption(client, client.getByRole('combobox', { name: 'Required qualification', exact: true }), 'Import methods · Example training centre');
    await client.getByRole('button', { name: 'Share brief', exact: true }).click();
    await expect(client.getByRole('heading', { name: brief, level: 1 })).toBeVisible();
    const sharedUrl = client.url();
    await observer.goto(sharedUrl);
    await expect(observer.getByRole('alert')).toContainText('Record not found');

    await specialist.getByRole('link', { name: 'Proposals', exact: true }).click();
    const inboxRow = specialist.getByRole('link', { name: new RegExp(brief) });
    await expect(inboxRow).toContainText('Brief to review');
    await inboxRow.click();
    await expect(specialist.getByRole('heading', { name: 'Import methods' })).toBeVisible();
    await expect(specialist.getByText('997.567')).toHaveCount(0);
    await specialist.getByRole('link', { name: 'Prepare quote' }).click();
    await specialist.getByLabel('Scope of work').fill('Check and return 500 row-level decisions.');
    await specialist.getByLabel('Acceptance criteria').fill('Return one CSV with reasons.');
    await specialist.getByLabel('Fixed price (CCD)').fill('1700.5');
    await specialist.getByLabel('Estimated effort (minutes)').fill('110');
    await specialist.getByRole('button', { name: 'Send quote' }).click();
    await expect(specialist.getByText('1,700.5 CCD', { exact: true })).toBeVisible();
    await specialist.getByRole('link', { name: 'Shared proposals', exact: true }).click();
    await expect(inboxRow).toContainText('Awaiting client approval');
    await inboxRow.click();
    await client.getByRole('button', { name: 'Refresh proposal' }).click();
    await expect(client.getByRole('complementary').filter({ has: client.getByRole('heading', { name: 'Proposal actions' }) }).getByText(/exceeds your remaining budget/)).toBeVisible();
    await expect(client.getByRole('button', { name: 'Agree to terms' })).toBeDisabled();
    await expect(specialist.getByText(/exceeds your remaining budget/)).toHaveCount(0);
    await specialist.getByRole('link', { name: 'Revise quote' }).click();
    await specialist.getByLabel('Fixed price (CCD)').fill('170.5');
    await specialist.getByRole('button', { name: 'Send quote' }).click();
    await expect(specialist.getByText('170.5 CCD', { exact: true })).toBeVisible();
    await client.getByRole('button', { name: 'Refresh proposal' }).click();
    await client.getByRole('button', { name: 'Agree to terms' }).click();
    const confirmation = client.getByRole('dialog');
    await expect(confirmation).toContainText('170.5 CCD');
    await expect(confirmation).toContainText('Return one CSV with reasons.');
    await confirmation.getByRole('button', { name: 'Confirm agreement' }).click();
    await expect(client.getByRole('heading', { name: 'Agreed terms' })).toBeVisible();
    await expect(client.getByRole('heading', { name: 'Booking', exact: true })).toBeVisible();
    await expect(client.getByText(/Terms agreed in the local workspace/)).toBeVisible();
    await expect(client.getByRole('button', { name: /Fund request in Wallet/i })).toHaveCount(0);
    await specialist.getByRole('button', { name: 'Refresh proposal' }).click();
    await expect(specialist.getByRole('heading', { name: 'Agreed terms' })).toBeVisible();
    await expect(specialist.getByRole('link', { name: 'Revise quote' })).toHaveCount(0);
  } finally {
    await Promise.all([clientCtx.close(), specialistCtx.close(), observerCtx.close()]);
  }
});
