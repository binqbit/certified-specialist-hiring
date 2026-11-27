import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import { AccountAddress, CcdAmount, ContractAddress, ContractName, EntrypointName, Parameter, ReceiveName, TransactionHash } from '@concordium/web-sdk/types';
import { getUpdateContractParameterSchema } from '@concordium/web-sdk/schema';
import { present, confirmationParameters, specialistConfirmation, formatCCD, matchesConfirmation } from '../src/booking.ts';

const moduleSchema = readFileSync(new URL('../../../target/concordium/marketplace.schema.bin', import.meta.url));
const schema = Buffer.from(getUpdateContractParameterSchema(Uint8Array.from(moduleSchema).buffer,
  ContractName.fromString('marketplace'), EntrypointName.fromString('confirmRequest'))).toString('base64');
const account = AccountAddress.fromBuffer(Uint8Array.from({ length: 32 }, () => 2).buffer);
const challenge = {
  requestId: '01'.repeat(32), termsDigest: '02'.repeat(32), challenge: '03'.repeat(32),
  registry: { index: '9007199254740993', subindex: '2' }, specialistDeposit: '9500',
  specialist: AccountAddress.toBase58(AccountAddress.getAlias(account, 0)), genesisHash: 'aa'.repeat(32),
  expiresAt: Date.now() + 120_000,
};
const wallet = {
  getSelectedChain: async () => challenge.genesisHash,
  getMostRecentlySelectedAccount: async () => AccountAddress.toBase58(account),
  requestVerifiablePresentation: async (nonce, queries) => ({ nonce, queries }),
};

test('requests the exact three attributes from the pinned issuer and network', async () => {
  const { nonce, queries: [query] } = await present(wallet, challenge);
  assert.equal(nonce, challenge.challenge);
  assert.equal(query.idQualifier.type, 'sci');
  assert.equal(query.idQualifier.issuers[0].index, 9007199254740993n);
  assert.equal(query.idQualifier.issuers[0].subindex, 2n);
  assert.deepEqual(query.statement, ['qualificationCode', 'specialistAccountPrefix', 'specialistAccountSuffix']
    .map(attributeTag => ({ type: 'RevealAttribute', attributeTag })));
});

test('refuses a mismatching wallet network, account, or expired challenge', async () => {
  const foreign = AccountAddress.fromBuffer(new Uint8Array(32).buffer).toString();
  await assert.rejects(present({ ...wallet, getMostRecentlySelectedAccount: async () => foreign }, challenge), /specialist/);
  await assert.rejects(present({ ...wallet, getSelectedChain: async () => '00'.repeat(32) }, challenge), /network/);
  await assert.rejects(present(wallet, { ...challenge, expiresAt: 0 }), /fresh challenge/);
});

test('checks the reviewed values against the encoded confirmRequest from the verifier', () => {
  const expiresAt = Date.now() + 60_000;
  const payload = {
    id: Array(32).fill(1), terms_digest: Array(32).fill(2),
    attestation: { holder: '03'.repeat(32), nonce: Array(32).fill(3),
      signature: '04'.repeat(64), expires_at: new Date(expiresAt).toISOString() },
    overtime: [],
  };
  const encode = input => Parameter.toHexString(Parameter.fromBase64SchemaType(schema, input));
  const auth = { requestId: challenge.requestId, termsDigest: challenge.termsDigest,
    specialistDeposit: challenge.specialistDeposit, expiresAt, parameter: encode(payload) };
  const decoded = confirmationParameters(challenge, auth, schema);
  assert.equal(encode(decoded), auth.parameter);
  const booking = { ...challenge, minutes: 60 };
  const days = [{ day: 21002, minutes: 25 }, { day: 21000, minutes: 35 }];
  const reviewed = specialistConfirmation(booking, auth, schema, days);
  const expected = encode({ ...payload, overtime: [days[1], days[0]] });
  assert.equal(Parameter.toHexString(reviewed.parameter), expected);
  assert.equal(encode(reviewed.args), expected);
  assert.equal(Parameter.toHexString(specialistConfirmation(booking, auth, schema).parameter), auth.parameter);
  for (const invalid of [[days[0], days[0]], [{day: 21000, minutes: 0}], [{day: -1, minutes: 1}],
    [{day: 21000, minutes: 61}], [{day: 21000, minutes: 0.5}]]) {
    assert.throws(() => specialistConfirmation(booking, auth, schema, invalid));
  }
  for (const change of [
    { parameter: encode({ ...payload, id: Array(32).fill(3) }) },
    { parameter: encode({ ...payload, overtime: [{ day: 1, minutes: 30 }] }) },
    { parameter: encode({ ...payload, attestation: { ...payload.attestation, nonce: Array(32).fill(7) } }) },
    { expiresAt: challenge.expiresAt + 10000, parameter: encode({ ...payload, attestation: {
      ...payload.attestation, expires_at: new Date(challenge.expiresAt + 10000).toISOString() } }) },
    { parameter: auth.parameter + 'ff' }, { specialistDeposit: '9501' }, { expiresAt: expiresAt + 1000 },
  ]) assert.throws(() => confirmationParameters(challenge, { ...auth, ...change }, schema));
});

test('reviewed CCD amounts preserve all six decimal places and large integers', () => {
  assert.equal(formatCCD('9500'), '0.0095 CCD');
  assert.equal(formatCCD('1'), '0.000001 CCD');
  assert.equal(formatCCD('2000000'), '2 CCD');
  assert.equal(formatCCD('18446744073709551615'), '18446744073709.551615 CCD');
});

test('confirmation recovery uses the specialist, instance, deposit and parameters from the review', () => {
  const hash = '71'.repeat(32);
  const instance = { index: '91', subindex: '2' };
  const terms = { ...challenge, marketplace: instance };
  const auth = { parameter: '0a0b' };
  const expected = {
    tag: 'Updated', contractVersion: 1, address: ContractAddress.create(91n, 2n),
    receiveName: ReceiveName.fromString('marketplace.confirmRequest'),
    instigator: { type: 'AddressAccount', address: account },
    amount: CcdAmount.fromMicroCcd(9500n), message: Parameter.fromHexString(auth.parameter),
  };
  const summary = {
    type: 'accountTransaction', transactionType: 'update', hash: TransactionHash.fromHexString(hash),
    sender: AccountAddress.getAlias(account, 3), events: [null, { tag: 'Resumed', success: true }, expected],
  };
  const matches = (review = terms, authorization = auth, result = summary) =>
    matchesConfirmation(result, hash, review, authorization);
  assert.equal(matches(), true);
  assert.equal(matchesConfirmation(summary, '72'.repeat(32), terms, auth), false);
  assert.equal(matches({ ...terms, marketplace: { ...instance, subindex: '3' } }), false);
  assert.equal(matches({ ...terms, specialist: AccountAddress.fromBuffer(new Uint8Array(32).buffer).toString() }), false);
  assert.equal(matches({ ...terms, specialistDeposit: '9499' }), false);
  assert.equal(matches(terms, { parameter: '0a0c' }), false);
  const differentMethod = { ...expected, receiveName: ReceiveName.fromString('marketplace.submitRequest') };
  assert.equal(matches(terms, auth, { ...summary, events: [differentMethod] }), false);
});
