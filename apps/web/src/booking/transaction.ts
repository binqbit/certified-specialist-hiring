import {
  detectConcordiumProvider,
  type SmartContractParameters,
} from '@concordium/browser-wallet-api-helpers';
import { ConcordiumGRPCClient } from '@concordium/web-sdk/grpc';
import {
  AccountAddress,
  AccountTransactionType,
  BlockHash,
  CcdAmount,
  ContractAddress,
  Energy,
  ModuleReference,
  Parameter,
  ReceiveName,
  TransactionHash,
  isRejectTransaction,
  isUpdateContractSummary,
  TransactionEventTag,
} from '@concordium/web-sdk/types';
import {
  checkWallet,
  confirm,
  confirmationParameters,
  present,
  type Authorization,
} from 'qualified-booking-wallet/src/booking.ts';
import {
  fundingParameters,
  reviewedPolicyHash,
} from 'qualified-booking-wallet/src/funding.ts';
import { api } from '../api';
import { checkAgreement } from './agreement';
import type { Actor, Proposal } from '../api';
import type { Booking, Prepared, PinnedChallenge } from './model';

export type DeploymentPin = Pick<
  Booking,
  'genesisHash' | 'marketplace' | 'marketplaceModule'
>;

async function connection(state: DeploymentPin, actor: Actor) {
  const wallet = await detectConcordiumProvider(2500);
  const account = await wallet.getMostRecentlySelectedAccount();
  const expected = actor.id.replace(/^wallet:testnet:/, '');
  if (
    !account ||
    !AccountAddress.isAlias(
      AccountAddress.fromBase58(account),
      AccountAddress.fromBase58(expected),
    ) ||
    (await wallet.getSelectedChain())?.toLowerCase() !== state.genesisHash
  )
    throw Error('Select the signed-in account and Testnet in your wallet.');
  const client = new ConcordiumGRPCClient(await wallet.grpcTransport);
  const consensus = await client.getConsensusStatus();
  const address = ContractAddress.create(
    BigInt(state.marketplace.index),
    BigInt(state.marketplace.subindex),
  );
  const instance = await client.getInstanceInfo(
    address,
    consensus.lastFinalizedBlock,
  );
  if (
    BlockHash.toHexString(consensus.genesisBlock) !== state.genesisHash ||
    ModuleReference.toHexString(instance.sourceModule) !==
      state.marketplaceModule
  )
    throw Error(
      'The wallet node returned a different network or marketplace module.',
    );
  return { wallet, client, account, address, methods: instance.methods };
}

export async function submit(
  state: Booking,
  actor: Actor,
  method:
    | 'submitAuditableRequest'
    | 'submitWorkRequest'
    | 'withdrawRequest'
    | 'expireRequest',
  prepared?: Prepared,
) {
  if (prepared) {
    const expected = state.workFunding
      ? 'submitWorkRequest'
      : 'submitAuditableRequest';
    if (
      method !== expected ||
      (prepared.method ?? 'submitAuditableRequest') !== expected ||
      (state.workFunding &&
        (!state.workFunding.deliveryKey ||
          prepared.review.delivery?.deliveryKey !==
            state.workFunding.deliveryKey))
    )
      throw Error(
        'Refresh the booking and review its funding method and delivery key.',
      );
  }
  const schema = prepared?.schema || state.digestSchema;
  const parameter = prepared
    ? Parameter.fromHexString(prepared.parameter)
    : Parameter.fromBase64SchemaType(
        schema,
        state.requestId!.match(/../g)!.map((b) => parseInt(b, 16)),
      );
  const args = prepared
    ? await fundingParameters(
        prepared,
        actor.id.replace(/^wallet:testnet:/, ''),
      )
    : Parameter.parseWithSchemaTypeBase64(parameter, schema);
  const amount = CcdAmount.fromMicroCcd(BigInt(prepared?.review.amount || '0'));
  return sendUpdate(
    state,
    actor,
    method,
    schema,
    parameter,
    args as SmartContractParameters,
    amount,
  );
}

export async function walletUpdate(
  state: DeploymentPin,
  actor: Actor,
  method: 'setDayAvailability' | 'setOffer',
  schema: string,
  encoded: string,
) {
  const parameter = Parameter.fromHexString(encoded);
  const args = Parameter.parseWithSchemaTypeBase64(parameter, schema);
  if (
    Parameter.toHexString(Parameter.fromBase64SchemaType(schema, args)) !==
    encoded
  )
    throw Error('Invalid contract parameter.');
  return sendUpdate(
    state,
    actor,
    method,
    schema,
    parameter,
    args as SmartContractParameters,
    CcdAmount.fromMicroCcd(0n),
  );
}
export async function sendUpdate(
  state: DeploymentPin,
  actor: Actor,
  method: string,
  schema: string,
  parameter: Parameter.Type,
  args: SmartContractParameters,
  amount: CcdAmount.Type,
  contractName: 'marketplace' | 'auditor_registry' = 'marketplace',
  beforeSign?: () => void,
) {
  const { client, account, address, methods } = await connection(state, actor);
  if (
    method === 'submitAuditableRequest' &&
    methods.some(
      (name) => ReceiveName.toString(name) === 'marketplace.submitWorkRequest',
    )
  ) {
    throw Error(
      'This marketplace requires reviewing its delivery terms before funding.',
    );
  }
  const receiveName = ReceiveName.fromString(contractName + '.' + method);
  const sim = await client.invokeContract({
    contract: address,
    invoker: AccountAddress.fromBase58(account),
    method: receiveName,
    amount,
    parameter,
  });
  if (sim.tag !== 'success')
    throw Error(
      'The contract rejected the preview. Refresh the booking and review capacity, the selected policy and panel rates.',
    );
  const { wallet, account: signer } = await connection(state, actor);
  beforeSign?.();
  return wallet.sendTransaction(
    signer,
    AccountTransactionType.Update,
    {
      address,
      amount,
      receiveName,
      maxContractExecutionEnergy: Energy.create(
        (sim.usedEnergy.value * 12n) / 10n + 1n,
      ),
    },
    args as SmartContractParameters,
    { type: 'parameter', value: schema },
  );
}
export async function prove(state: Booking, p: Proposal, actor: Actor) {
  const q = state.request;
  if (!q || !state.requestId || !state.review)
    throw Error('Refresh the funded request and review its terms.');
  if ((await reviewedPolicyHash(state.review)) !== q.policyHash)
    throw Error(
      'The displayed review and delivery terms differ from the funded booking.',
    );
  await checkAgreement(p, state.review);
  const challenge = await api<PinnedChallenge>(
    '/chain/challenges',
    { method: 'POST', body: JSON.stringify({ requestId: state.requestId }) },
    actor.id,
  );
  if (
    challenge.requestId !== state.requestId ||
    challenge.termsDigest !== q.termsDigest ||
    challenge.agreementHash !== q.agreementHash ||
    challenge.policyId !== q.policyId ||
    challenge.genesisHash !== state.genesisHash ||
    challenge.marketplaceModule !== state.marketplaceModule ||
    challenge.marketplace.index !== state.marketplace.index ||
    challenge.marketplace.subindex !== state.marketplace.subindex ||
    challenge.workPrice !== q.workPrice ||
    challenge.specialistDeposit !== q.specialistDeposit ||
    challenge.buyer !== state.review.buyer ||
    challenge.specialist !== state.review.specialist ||
    challenge.minutes !== p.versions.at(-1)?.minutes ||
    challenge.deadline !== Date.parse(q.deadline)
  )
    throw Error(
      'The verifier returned different terms. Refresh before continuing.',
    );
  const { wallet } = await connection(state, actor);
  const presentation = await present(wallet, challenge);
  const auth = await api<Authorization>(
    '/chain/presentations',
    {
      method: 'POST',
      body: JSON.stringify({ challenge: challenge.challenge, presentation }),
    },
    actor.id,
  );
  confirmationParameters(challenge, auth, state.confirmSchema);
  return { challenge, auth };
}
export async function confirmFunded(
  state: Booking,
  actor: Actor,
  proof: Awaited<ReturnType<typeof prove>>,
) {
  const { wallet } = await connection(state, actor);
  await checkWallet(wallet, proof.challenge);
  return confirm(wallet, proof.challenge, proof.auth, state.confirmSchema);
}
export async function finalized(
  state: DeploymentPin,
  actor: Actor,
  hash: string,
  expected?: {
    receiveName: string;
    parameter: string;
    amount: string;
    walletHash: boolean;
  },
) {
  const { client, address } = await connection(state, actor);
  const { summary } = await client.waitForTransactionFinalization(
    TransactionHash.fromHexString(hash),
    60_000,
  );
  if (
    !summary ||
    !('hash' in summary) ||
    !TransactionHash.equals(summary.hash, TransactionHash.fromHexString(hash))
  )
    throw Error('Finalized transaction could not be identified.');
  if (!expected) return !isRejectTransaction(summary);
  const sender = AccountAddress.fromBase58(
    actor.id.replace(/^wallet:testnet:/, ''),
  );
  if (!('sender' in summary) || !AccountAddress.isAlias(sender, summary.sender))
    throw Error('This transaction belongs to another account.');
  if (isRejectTransaction(summary)) {
    if (!expected.walletHash)
      throw Error(
        'This transaction was rejected. Check its details in Wallet before clearing the pending action.',
      );
    return false;
  }
  const exact =
    isUpdateContractSummary(summary) &&
    summary.events.some(
      (e) =>
        e?.tag === TransactionEventTag.Updated &&
        e.instigator.type === 'AddressAccount' &&
        AccountAddress.isAlias(sender, e.instigator.address) &&
        ContractAddress.equals(address, e.address) &&
        ReceiveName.toString(e.receiveName) === expected.receiveName &&
        e.amount.microCcdAmount.toString() === expected.amount &&
        Parameter.toHexString(e.message) === expected.parameter,
    );
  if (!exact)
    throw Error(
      'This transaction differs from the reviewed booking action. Check its hash in Wallet.',
    );
  return true;
}
