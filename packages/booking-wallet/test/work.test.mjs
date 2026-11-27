import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { getUpdateContractParameterSchema } from '@concordium/web-sdk/schema';
import { AccountAddress, CcdAmount, ContractAddress, ContractName, EntrypointName, Parameter, ReceiveName, TransactionHash } from '@concordium/web-sdk/types';
import { matchesDirectUpdate } from '../src/booking.ts';

const auditMethods = new Set(['setAuditor','publishList','respondCase','submitReview','submitFallback','agreeReplacement','withdrawReplacement','withdrawSettlement']);
const schemaFrom = (path) => Uint8Array.from(readFileSync(new URL(path, import.meta.url))).buffer;

test('each wallet work or audit parameter schema matches its compiled Wasm export', () => {
  const files = {
    marketplace: schemaFrom('../../../target/concordium/marketplace.schema.bin'),
    auditor_registry: schemaFrom('../../../target/concordium/audit.schema.bin'),
  };
  const readSchemas = (feature) => JSON.parse(readFileSync(new URL('../../../apps/web/src/'+feature+'/schemas.json', import.meta.url)));
  const pinned = { ...readSchemas('work'), ...readSchemas('registry') };
  for (const [method,schema] of Object.entries(pinned)) {
    const contract = auditMethods.has(method) ? 'auditor_registry':'marketplace';
    const abi = getUpdateContractParameterSchema(files[contract],ContractName.fromString(contract),EntrypointName.fromString(method));
    assert.equal(Buffer.from(abi).toString('base64'),schema,contract+'.'+method);
  }
});

test('recovery binds the work transaction to the wallet account, exact V1 contract call and attached surcharge', () => {
  const signer = AccountAddress.fromBuffer(new Uint8Array(32).fill(2).buffer);
  const address = ContractAddress.create(9007199254740993n,2n);
  const hash = '11'.repeat(32);
  const expected = {receiveName:'marketplace.approveChange',amount:'9007199254740993',parameter:'23'.repeat(96)};
  const update = {tag:'Updated',contractVersion:1,address,receiveName:ReceiveName.fromString(expected.receiveName),
    instigator:{type:'AddressAccount',address:signer},message:Parameter.fromHexString(expected.parameter),amount:CcdAmount.fromMicroCcd(BigInt(expected.amount))};
  const summary = {type:'accountTransaction',transactionType:'update',hash:TransactionHash.fromHexString(hash),
    sender:AccountAddress.getAlias(signer,42),events:[null,update]};
  const foreign = AccountAddress.fromBuffer(new Uint8Array(32).buffer);
  const matches = (s) => matchesDirectUpdate(s,hash,AccountAddress.toBase58(signer),address,expected);
  assert.equal(matches(summary),true);
  for (const change of [
    {receiveName:ReceiveName.fromString('auditor_registry.approveChange')},{address:ContractAddress.create(9007199254740992n,2n)},
    {amount:CcdAmount.fromMicroCcd(9007199254740992n)}, {message:Parameter.fromHexString('24'.repeat(96))},
    {instigator:{type:'AddressContract',address}}, {instigator:{type:'AddressAccount',address:foreign}},
    {contractVersion:0},
  ]) assert.equal(matches({...summary,events:[{...update,...change}]}),false);
  for (const invalid of [
    { ...summary, hash: TransactionHash.fromHexString('12'.repeat(32)) }, { ...summary, sender: foreign },
    { ...summary, events: [] }, { ...summary, transactionType: 'failed' }, null,
  ]) assert.equal(matches(invalid), false);
});
