import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  AccountAddress,
  BlockHash,
  CcdAmount,
  ContractAddress,
  Energy,
  Parameter,
  ReceiveName,
} from '@concordium/web-sdk/types';
import { estimateWithdrawal, verifyWithdrawal, WithdrawalChanged } from '../src/withdrawal.ts';

const block = BlockHash.fromHexString('ab'.repeat(32));
const contract = ContractAddress.create(9007199254740993n, 2n);
const owner = AccountAddress.fromBuffer(new Uint8Array(32).fill(12).buffer);
const parameter = Parameter.fromHexString('bc'.repeat(32));
const rate = (numerator, denominator) => ({ numerator, denominator });
const credentials = (...thresholds) =>
  Object.fromEntries(
    thresholds.map((threshold, index) => [
      index,
      { value: { contents: { credentialPublicKeys: { threshold } } } },
    ]),
  );

function simulation(gross) {
  return {
    tag: 'success',
    usedEnergy: Energy.create(1803n),
    events: [
      {
        tag: 'Transferred',
        from: contract,
        to: AccountAddress.getAlias(owner, 42),
        amount: CcdAmount.fromMicroCcd(gross),
      },
    ],
  };
}
function node(gross) {
  return {
    async invokeContract(call, at) {
      assert.equal(at, block);
      assert.equal(call.contract, contract);
      assert.equal(call.invoker, owner);
      assert.equal(call.parameter, parameter);
      assert.equal(call.amount.microCcdAmount, 0n);
      assert.equal(ReceiveName.toString(call.method), 'marketplace.withdraw');
      return simulation(gross);
    },
    async getAccountInfo(account, at) {
      assert.equal(at, block);
      assert.equal(account, owner);
      return { accountThreshold: 1, accountCredentials: credentials(1) };
    },
    async getBlockChainParameters(at) {
      assert.equal(at, block);
      return { euroPerEnergy: rate(2n, 3n), microGTUPerEuro: rate(7n, 5n) };
    },
  };
}
const quote = (client, gross) => estimateWithdrawal(client, block, contract, owner, parameter, gross);

test('withdrawal quotes include the exact update payload, signature and rounded block exchange rate', async () => {
  // 60-byte header + 100 per signature + 29 + 20-byte receive name + 32-byte parameter + execution.
  const energy = 60n + 100n + 29n + 20n + 32n + 1803n;
  const expectedFee = (energy * 14n + 14n) / 15n;
  for (const gross of [1n, expectedFee, 9007199254740993n]) {
    assert.deepEqual(await quote(node(gross), gross), {
      fee: expectedFee,
      net: gross - expectedFee,
      signatures: 1,
    });
  }
});

test('measured Wasm withdrawal reproduces the charged local fee and reprices at a finalized Testnet rate', async () => {
  const gross = 1350n;
  const client = node(gross);
  client.getBlockChainParameters = async () => ({
    euroPerEnergy: rate(1n, 1n),
    microGTUPerEuro: rate(1n, 1n),
  });
  assert.deepEqual(await quote(client, gross), { fee: 2044n, net: -694n, signatures: 1 });
  // Read-only Testnet block 51,333,547. Execution energy is from the local deployed Wasm.
  client.getBlockChainParameters = async () => ({
    euroPerEnergy: rate(1n, 50000n),
    microGTUPerEuro: rate(1559289428212480000n, 3886204641n),
  });
  assert.equal((await quote(client, gross)).fee, 16402573n);
});

test('multisignature estimate uses the smallest valid credential combination', async () => {
  const client = node(1000n);
  client.getAccountInfo = async () => ({
    accountThreshold: 2,
    accountCredentials: credentials(3, 2, 1),
  });
  const result = await quote(client, 1000n);
  assert.equal(result.signatures, 3);
  assert.equal(result.fee, (2244n * 14n + 14n) / 15n);
});

test('changed withdrawal, rejected simulation and unavailable rates cannot yield a fee quote', async () => {
  await assert.rejects(quote(node(1099n), 1100n), WithdrawalChanged);
  const client = node(1100n);
  client.invokeContract = async () => ({ tag: 'failure' });
  await assert.rejects(quote(client, 1100n), WithdrawalChanged);
  client.getBlockChainParameters = async () => {
    throw Error('node offline');
  };
  await assert.rejects(quote(client, 1100n), /node offline/);
  const result = simulation(1100n);
  for (const events of [
    [],
    [null, ...result.events],
    [...result.events, ...result.events],
    [{ ...result.events[0], from: ContractAddress.create(1n, 0n) }],
    [{ ...result.events[0], to: AccountAddress.fromBuffer(new Uint8Array(32).buffer) }],
  ]) {
    assert.throws(
      () => verifyWithdrawal({ ...result, events }, contract, owner, 1100n),
      WithdrawalChanged,
    );
  }
});
