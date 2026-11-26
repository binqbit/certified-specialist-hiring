import { detectConcordiumProvider, type SmartContractParameters } from '@concordium/browser-wallet-api-helpers';
import { ConcordiumGRPCClient } from '@concordium/web-sdk/grpc';
import {
  AccountAddress, AccountTransactionType, BlockHash, CcdAmount, ContractAddress, Energy,
  ModuleReference, Parameter, ReceiveName, TransactionHash, isRejectTransaction, type InvokeContractSuccessResult,
} from '@concordium/web-sdk/types';
import { matchesDirectUpdate, type Challenge } from 'qualified-booking-wallet/src/booking.ts';
import type { Actor } from '../accounts/model';

export interface DeploymentPin {
  genesisHash: string;
  marketplace: Challenge['marketplace'];
  marketplaceModule: string;
}

export async function connection(state: DeploymentPin, actor: Actor, block?: BlockHash.Type) {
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
    block ?? consensus.lastFinalizedBlock,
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

export async function sendUpdate(
  state: DeploymentPin,
  actor: Actor,
  method: string,
  schema: string,
  parameter: Parameter.Type,
  args: SmartContractParameters,
  amount: CcdAmount.Type,
  contractName: 'marketplace' | 'auditor_registry' = 'marketplace',
  beforeSign?: (
    simulation: InvokeContractSuccessResult,
    address: ContractAddress.Type,
    recipient: AccountAddress.Type,
  ) => void | Promise<void>,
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
      'The contract rejected this preview. Refresh its finalized state and review the parameters before signing.',
    );
  await beforeSign?.(sim, address, AccountAddress.fromBase58(account));
  const { wallet, account: signer } = await connection(state, actor);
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
  const exact = matchesDirectUpdate(summary, hash, AccountAddress.toBase58(sender), address, expected);
  if (!exact)
    throw Error(
      'This transaction differs from the reviewed booking action. Check its hash in Wallet.',
    );
  return true;
}
