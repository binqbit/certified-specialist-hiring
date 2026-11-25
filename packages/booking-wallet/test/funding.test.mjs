import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { getUpdateContractParameterSchema } from '@concordium/web-sdk/schema';
import { AccountAddress, ContractName, EntrypointName, Parameter } from '@concordium/web-sdk/types';
import { fundingParameters } from '../src/funding.ts';

// The Rust endpoint builds this same vector in wallet_funding_vector_matches_the_preparation_endpoint.
const fixture = JSON.parse(readFileSync(new URL('../../../tests/fixtures/wallet/funding-review.json', import.meta.url), 'utf8'));
const actualSchema = readFileSync(new URL('../../../target/concordium/marketplace.schema.bin', import.meta.url));
const auditedRequestSchema = Buffer.from(getUpdateContractParameterSchema(
  Uint8Array.from(actualSchema).buffer, ContractName.fromString('marketplace'), EntrypointName.fromString('submitAuditableRequest'),
)).toString('base64');

const encode = args => Parameter.toHexString(Parameter.fromBase64SchemaType(auditedRequestSchema, args));
const decode = hex => Parameter.parseWithSchemaTypeBase64(Parameter.fromHexString(hex), auditedRequestSchema);
const add = (obj, key) => { obj[key] = (BigInt(obj[key]) + 1n).toString(); };
const changedDigest = 'ef'.repeat(32);

test('the marketplace Wasm ABI, Rust funding response and wallet agree on the bytes to sign', async () => {
  assert.equal(fixture.schema, auditedRequestSchema);
  const alias = AccountAddress.toBase58(AccountAddress.getAlias(AccountAddress.fromBase58(fixture.review.buyer), 147));
  const args = await fundingParameters(fixture, alias);
  assert.equal(encode(args), fixture.parameter);
  assert.deepEqual(args, decode(fixture.parameter));
  assert.equal(BigInt(fixture.review.amount), BigInt(fixture.review.workPrice) + BigInt(fixture.review.buyerDeposit));
  assert.ok(BigInt(fixture.review.amount) > BigInt(Number.MAX_SAFE_INTEGER));
  assert.ok(BigInt(fixture.review.panel.members[0].revision) > BigInt(Number.MAX_SAFE_INTEGER));
  assert.ok(BigInt(fixture.audit.index) > BigInt(Number.MAX_SAFE_INTEGER));
  await assert.rejects(fundingParameters(fixture, fixture.review.specialist));
});

test('changing a displayed term, panel member, reviewer tariff or deployment invalidates funding', async () => {
  const changes = [];
  for (const key of ['requestId', 'agreementHash', 'termsDigest', 'policyId', 'policyHash']) {
    changes.push([key, p => { p.review[key] = changedDigest; }]);
  }
  for (const key of ['workPrice', 'buyerDeposit', 'specialistDeposit', 'amount']) {
    changes.push([key, p => add(p.review, key)]);
  }
  for (const key of ['deadline', 'expiresAt']) {
    changes.push([key, p => { p.review[key] = new Date(Date.parse(p.review[key]) + 1).toISOString(); }]);
  }
  for (const key of ['first', 'repeat', 'budget']) {
    changes.push(['panel ' + key, p => add(p.review.panel, key)]);
  }
  for (const role of ['member', 'fallback']) {
    const person = p => role === 'member' ? p.review.panel.members[1] : p.review.panel.fallback;
    for (const key of ['revision', 'first', 'repeat', 'fallback']) {
      changes.push([role + ' ' + key, p => add(person(p), key)]);
    }
    changes.push([role + ' terms hash', p => { person(p).termsHash = changedDigest; }]);
    changes.push([role + ' address', p => { person(p).account = p.review.buyer; }]);
  }
  changes.push(
    ['buyer', p => { p.review.buyer = p.review.specialist; }],
    ['specialist', p => { p.review.specialist = p.review.buyer; }],
    ['work minutes', p => { p.review.minutes++; }],
    ['dispute policy bytes', p => { p.review.policy += ' '; }],
    ['threshold', p => { p.review.panel.threshold--; }],
    ['member count', p => { p.review.panel.members.pop(); }],
    ['member order', p => { p.review.panel.members.reverse(); }],
    ['missing window', p => { p.review.windowsHours.pop(); }],
    ['extra window', p => { p.review.windowsHours.push(4); }],
    ['audit contract index', p => add(p.audit, 'index')],
    ['audit contract subindex', p => add(p.audit, 'subindex')],
    ['wrapped audit index', p => { p.audit.index = (BigInt(p.audit.index) + (1n << 64n)).toString(); }],
    ['negative audit subindex', p => { p.audit.subindex = (BigInt(p.audit.subindex) - (1n << 64n)).toString(); }],
    ['audit module reference', p => { p.audit.module = changedDigest; }],
    ['terms schema', p => { p.termsSchema = p.quoteSchema; }],
    ['quote schema', p => { p.quoteSchema = p.schema; }],
    ['funding schema', p => { p.schema = p.termsSchema; }],
    ['bytes with trailing octet', p => { p.parameter += '00'; }],
  );
  for (let i = 0; i < 4; i++) {
    changes.push(['review window ' + i, p => { p.review.windowsHours[i]++; }]);
  }
  for (const [label, change] of changes) {
    const ed = structuredClone(fixture);
    change(ed);
    await assert.rejects(fundingParameters(ed, fixture.review.buyer), label);
  }
});

test('substituting sendable ABI parameters while preserving the reviewed values fails closed', async () => {
  const edits = [
    a => { a.request.salt[0] ^= 1n; },
    a => { a.request.id[0] ^= 1n; },
    a => { a.request.terms.offer_revision += 1n; },
    a => { a.request.terms.first_day += 1n; },
    a => { a.request.terms.last_day += 1n; },
    a => { a.request.terms.panel_digest[0] ^= 1n; },
    a => { a.request.terms.policy_hash[0] ^= 1n; },
    a => { a.request.panel.list.revision += 1n; },
    a => { a.request.panel.members.reverse(); },
    a => { a.policy_document[0] ^= 1n; },
    a => { a.windows.fallback_ms += 1n; },
  ];
  for (const edit of edits) {
    const args = decode(fixture.parameter);
    edit(args);
    const encoded = encode(args);
    assert.notEqual(encoded, fixture.parameter);
    await assert.rejects(fundingParameters({ ...fixture, parameter: encoded }, fixture.review.buyer));
  }
});

test('work funding binds the exact delivery signer, review period and correction limit', async () => {
  const work = JSON.parse(
    readFileSync(
      new URL(
        '../../../tests/fixtures/wallet/work-funding-review.json',
        import.meta.url,
      ),
    ),
  );
  const schema = Buffer.from(
    getUpdateContractParameterSchema(
      Uint8Array.from(actualSchema).buffer,
      ContractName.fromString('marketplace'),
      EntrypointName.fromString('submitWorkRequest'),
    ),
  ).toString('base64');
  assert.equal(work.schema, schema);
  const signed = await fundingParameters(work, work.review.buyer);
  assert.equal(
    Parameter.toHexString(Parameter.fromBase64SchemaType(schema, signed)),
    work.parameter,
  );
  for (const edit of [
    (p) => {
      delete p.method;
    },
    (p) => {
      delete p.review.delivery;
    },
    (p) => {
      p.review.delivery.maxCorrections++;
    },
    (p) => {
      p.review.delivery.deliveryKey = '1a'.repeat(32);
    },
    (p) => {
      p.review.delivery.reviewHours++;
    },
    (p) => {
      p.review.delivery.maxCorrections = 65538;
    },
    (p) => {
      const args = structuredClone(signed);
      args.work_policy.max_corrections += 1n;
      p.parameter = Parameter.toHexString(
        Parameter.fromBase64SchemaType(schema, args),
      );
    },
  ]) {
    const changed = structuredClone(work);
    edit(changed);
    await assert.rejects(fundingParameters(changed, work.review.buyer));
  }
});
