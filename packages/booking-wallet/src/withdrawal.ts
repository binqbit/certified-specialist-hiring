import type { ConcordiumGRPCClient } from '@concordium/web-sdk/grpc';
import {
  AccountAddress,
  AccountTransactionType,
  BlockHash,
  CcdAmount,
  ContractAddress,
  Parameter,
  ReceiveName,
  convertEnergyToMicroCcd,
  getEnergyCost,
  type InvokeContractSuccessResult,
} from '@concordium/web-sdk/types';

export class WithdrawalChanged extends Error {
  constructor() {
    super(
      'The simulated withdrawal differs from this balance. Refresh the finalized state before continuing.',
    );
  }
}

export function verifyWithdrawal(
  result: InvokeContractSuccessResult,
  address: ContractAddress.Type,
  recipient: AccountAddress.Type,
  gross: bigint,
) {
  const transfers = result.events.filter((event) => event?.tag === 'Transferred');
  const [transfer] = transfers;
  if (
    result.events.includes(null) ||
    transfers.length !== 1 ||
    !transfer ||
    !ContractAddress.equals(transfer.from, address) ||
    !AccountAddress.isAlias(transfer.to, recipient) ||
    transfer.amount.microCcdAmount !== gross
  ) {
    throw new WithdrawalChanged();
  }
}

export async function estimateWithdrawal(
  client: Pick<ConcordiumGRPCClient, 'invokeContract' | 'getAccountInfo' | 'getBlockChainParameters'>,
  block: BlockHash.Type,
  address: ContractAddress.Type,
  recipient: AccountAddress.Type,
  parameter: Parameter.Type,
  gross: bigint,
) {
  const receiveName = ReceiveName.fromString('marketplace.withdraw');
  const amount = CcdAmount.fromMicroCcd(0n);
  const [result, account, rates] = await Promise.all([
    client.invokeContract(
      { contract: address, invoker: recipient, method: receiveName, parameter, amount },
      block,
    ),
    client.getAccountInfo(recipient, block),
    client.getBlockChainParameters(block),
  ]);
  if (result.tag !== 'success') throw new WithdrawalChanged();
  verifyWithdrawal(result, address, recipient, gross);

  // The wallet chooses the signing keys. Use the cheapest valid credential combination.
  const thresholds = Object.values(account.accountCredentials)
    .map((credential) => credential.value.contents.credentialPublicKeys.threshold)
    .sort((a, b) => a - b);
  if (account.accountThreshold < 1 || thresholds.length < account.accountThreshold)
    throw Error('Account signing thresholds are unavailable.');
  const signatures = thresholds.slice(0, account.accountThreshold).reduce((sum, n) => sum + n, 0);
  const energy = getEnergyCost(
    AccountTransactionType.Update,
    {
      address,
      receiveName,
      amount,
      message: parameter,
      maxContractExecutionEnergy: result.usedEnergy,
    },
    BigInt(signatures),
  );
  const fee = convertEnergyToMicroCcd(energy, rates).microCcdAmount;
  return { fee, net: gross - fee, signatures };
}
