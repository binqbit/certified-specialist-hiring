import type { SmartContractParameters, WalletApi } from '@concordium/browser-wallet-api-helpers';
import { AccountAddress, AccountTransactionType, CcdAmount, ContractAddress, Energy, Parameter, ReceiveName, TransactionHash, isUpdateContractSummary, type BlockItemSummary } from '@concordium/web-sdk/types';
import { ConcordiumGRPCClient } from '@concordium/web-sdk/grpc';
import type { CredentialStatements } from '@concordium/web-sdk';

type Address = { index: string; subindex: string };
export type Challenge = {
  requestId: string; challenge: string; genesisHash: string; network: string;
  marketplace: Address; registry: Address; specialist: string; credentialType: string;
  qualificationCode: string; termsDigest: string; specialistDeposit: string; expiresAt: number;
  buyer: string; workPrice: string; minutes: number; deadline: number;
};
export type Authorization = {
  requestId: string; termsDigest: string; parameter: string; specialistDeposit: string; expiresAt: number;
};

export interface WalletCall {
  receiveName: string;
  parameter: string;
  amount: string;
}

const reveals = ['qualificationCode', 'specialistAccountPrefix', 'specialistAccountSuffix'];
const digest = /^[a-f0-9]{64}$/;
function contract({ index, subindex }: Address) {
  return ContractAddress.create(BigInt(index), BigInt(subindex));
}

export function formatCCD(microCCD: string): string {
  if (!/^(0|[1-9][0-9]*)$/.test(microCCD)) throw Error('Invalid CCD amount.');
  const value = BigInt(microCCD);
  const units = value / 1_000_000n;
  const fraction = (value % 1_000_000n).toString().padStart(6, '0').replace(/0+$/, '');
  return `${units}${fraction ? '.' + fraction : ''} CCD`;
}

export function statements(registry: Address): CredentialStatements {
  return [{
    idQualifier: { type: 'sci', issuers: [contract(registry)] },
    statement: reveals.map(attributeTag => ({ type: 'RevealAttribute', attributeTag })),
  }];
}

export async function checkWallet(wallet: WalletApi, challenge: Challenge): Promise<string> {
  const genesis = await wallet.getSelectedChain();
  if (!digest.test(challenge.genesisHash) || genesis?.toLowerCase() !== challenge.genesisHash) {
    throw Error('Select the network shown for this booking in the Concordium Wallet.');
  }
  const selected = await wallet.getMostRecentlySelectedAccount();
  if (!selected || !AccountAddress.isAlias(AccountAddress.fromBase58(selected), AccountAddress.fromBase58(challenge.specialist))) {
    throw Error('Select the specialist account shown for this booking in the Concordium Wallet.');
  }
  return selected;
}

export async function present(wallet: WalletApi, challenge: Challenge) {
  if (!digest.test(challenge.challenge) || Date.now() >= challenge.expiresAt) {
    throw Error('Request a fresh challenge.');
  }
  await checkWallet(wallet, challenge);
  return wallet.requestVerifiablePresentation(challenge.challenge, statements(challenge.registry));
}

export function confirmationParameters(challenge: Challenge, auth: Authorization, schemaBase64: string): SmartContractParameters {
  if (auth.requestId !== challenge.requestId || auth.termsDigest !== challenge.termsDigest ||
      auth.specialistDeposit !== challenge.specialistDeposit || !digest.test(auth.requestId) ||
      !digest.test(auth.termsDigest) || !Number.isSafeInteger(auth.expiresAt) || auth.expiresAt > challenge.expiresAt || Date.now() >= auth.expiresAt) {
    throw Error('The authorization expired or refers to different booking terms.');
  }
  if (!/^(?:[a-f0-9]{2})+$/.test(auth.parameter)) throw Error('Invalid contract parameter.');
  const encoded = Parameter.fromHexString(auth.parameter);
  const decoded = Parameter.parseWithSchemaTypeBase64(encoded, schemaBase64) as {
    id: bigint[]; terms_digest: bigint[]; attestation: { nonce: bigint[]; expires_at: string }; overtime: unknown[];
  };
  const hex = (array: bigint[]) => array.map(n => Number(n).toString(16).padStart(2, '0')).join('');
  if (hex(decoded.id) !== auth.requestId || hex(decoded.terms_digest) !== auth.termsDigest ||
      hex(decoded.attestation.nonce) !== challenge.challenge || decoded.overtime.length !== 0 || Date.parse(decoded.attestation.expires_at) !== auth.expiresAt) {
    throw Error('The transaction payload differs from the reviewed booking.');
  }
  const roundTrip = Parameter.fromBase64SchemaType(schemaBase64, decoded);
  if (Parameter.toHexString(roundTrip) !== auth.parameter) throw Error('Noncanonical contract parameter.');
  return decoded as SmartContractParameters;
}

export type Overtime = { day: number; minutes: number };

// The verifier authorizes the credential. Only the specialist chooses overtime
// for this particular request. Start with the verified, empty-overtime payload.
export function specialistConfirmation(challenge: Challenge, auth: Authorization, schema: string,
  overtime: readonly Overtime[] = []) {
  const verified = confirmationParameters(challenge, auth, schema);
  const days = [...overtime].sort((a, b) => a.day - b.day);
  let total = 0;
  for (const [index, entry] of days.entries()) {
    if (!Number.isSafeInteger(entry.day) || entry.day < 0 || entry.day > 0xffffffff ||
        !Number.isSafeInteger(entry.minutes) || entry.minutes <= 0 || entry.minutes > 0xffffffff ||
        days[index - 1]?.day === entry.day) throw Error('Choose distinct dates and positive whole minutes.');
    total += entry.minutes;
  }
  if (days.length > 366 || total > challenge.minutes) throw Error('Overtime exceeds the booked effort.');
  const args = { ...verified as Record<string, unknown>, overtime: days } as SmartContractParameters;
  const parameter = Parameter.fromBase64SchemaType(schema, args);
  return { args, parameter };
}

export async function confirm(wallet: WalletApi, challenge: Challenge, auth: Authorization, schema: string,
  overtime: readonly Overtime[] = [], beforeSign?: (call: WalletCall) => Promise<void>) {
  const signer = await checkWallet(wallet, challenge);
  const { args, parameter } = specialistConfirmation(challenge, auth, schema, overtime);
  const address = contract(challenge.marketplace);
  const amount = CcdAmount.fromMicroCcd(BigInt(challenge.specialistDeposit));
  const receiveName = ReceiveName.fromString('marketplace.confirmRequest');
  const client = new ConcordiumGRPCClient(await wallet.grpcTransport);
  const estimate = await client.invokeContract({
    invoker: AccountAddress.fromBase58(signer), contract: address, amount, method: receiveName,
    parameter,
  });
  if (estimate.tag !== 'success') throw Error('The contract would reject this confirmation. Review the booking again.');
  await beforeSign?.({
    receiveName: ReceiveName.toString(receiveName),
    parameter: Parameter.toHexString(parameter),
    amount: String(amount.microCcdAmount),
  });
  await checkWallet(wallet, challenge);
  return wallet.sendTransaction(signer, AccountTransactionType.Update, {
    address, amount, receiveName,
    maxContractExecutionEnergy: Energy.create(estimate.usedEnergy.value * 12n / 10n + 1n),
  }, args, { type: 'parameter', value: schema });
}

export function matchesConfirmation(summary: BlockItemSummary | null, transactionHash: string, challenge: Challenge, authorization: Authorization): boolean {
  return matchesDirectUpdate(summary, transactionHash, challenge.specialist, contract(challenge.marketplace), {
    receiveName: 'marketplace.confirmRequest', amount: challenge.specialistDeposit, parameter: authorization.parameter,
  });
}

export function matchesDirectUpdate(
  summary: BlockItemSummary | null, transactionHash: string, signer: string, address: ContractAddress.Type,
  reviewed: WalletCall,
): boolean {
  if (!summary || !isUpdateContractSummary(summary) ||
      !TransactionHash.equals(summary.hash, TransactionHash.fromHexString(transactionHash))) return false;
  const account = AccountAddress.fromBase58(signer);
  if (!AccountAddress.isAlias(summary.sender, account)) return false;
  return summary.events.some(event =>
    event?.tag === 'Updated' && event.contractVersion === 1 &&
    event.instigator.type === 'AddressAccount' && AccountAddress.isAlias(event.instigator.address, account) &&
    ContractAddress.equals(event.address, address) &&
    ReceiveName.toString(event.receiveName) === reviewed.receiveName &&
    event.amount.microCcdAmount === BigInt(reviewed.amount) &&
    Parameter.toHexString(event.message) === reviewed.parameter
  );
}
