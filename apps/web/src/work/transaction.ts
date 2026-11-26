import {
  AccountAddress,
  CcdAmount,
  Parameter,
} from '@concordium/web-sdk/types';
import type { SmartContractParameters } from '@concordium/browser-wallet-api-helpers';
import type { WalletCall } from 'qualified-booking-wallet/src/booking.ts';
import { verifyWithdrawal } from 'qualified-booking-wallet/src/withdrawal.ts';
import { sendUpdate, type DeploymentPin } from '../wallet/transactions';
import type { Actor } from '../accounts/model';
import { bytes, hex, type Action, type Method, type Work, key } from './model';
import schemas from './schemas.json';

const auditMethods: ReadonlySet<Method> = new Set([
  'respondCase',
  'submitReview',
  'submitFallback',
  'withdrawSettlement',
  'agreeReplacement',
  'withdrawReplacement',
]);
export function target(work: Work, method: Method): DeploymentPin {
  if (!auditMethods.has(method)) return work;
  return {
    genesisHash: work.genesisHash,
    marketplace: work.audit,
    marketplaceModule: work.audit.module,
  };
}
export function workSchema(work: Work, method: Method) {
  if (work.schemas[method] !== schemas[method])
    throw Error(
      'The contract parameters differ from this wallet version. Refresh the workspace.',
    );
  return schemas[method];
}

type CommittedMethod =
  | 'proposeChange'
  | 'agreeWorkSettlement'
  | 'proposeDirectSettlement'
  | 'openWorkDispute';
const domains: Record<CommittedMethod, string> = {
  proposeChange: 'CSH:change-invoice:v1',
  agreeWorkSettlement: 'CSH:work-settlement:v1',
  proposeDirectSettlement: 'CSH:direct-settlement:v1',
  openWorkDispute: 'CSH:financial-question:v1',
};
export function commitmentMessage(
  work: Work,
  method: CommittedMethod,
  args: unknown,
  proposer?: string,
) {
  const domain = domains[method];
  const extra =
    method === 'proposeDirectSettlement' || method === 'openWorkDispute'
      ? AccountAddress.toBuffer(
          AccountAddress.getAlias(AccountAddress.fromBase58(proposer!), 0),
        )
      : new Uint8Array();
  const prefix = new TextEncoder().encode(domain);
  const encoded = Parameter.toBuffer(
    Parameter.fromBase64SchemaType(workSchema(work, method), args),
  );
  const result = new Uint8Array(
    prefix.byteLength + 32 + 16 + extra.length + encoded.byteLength,
  );
  result.set(prefix);
  result.set(bytes(work.genesisHash), prefix.length);
  const view = new DataView(result.buffer, prefix.length + 32, 16);
  view.setBigUint64(0, BigInt(work.marketplace.index), true);
  view.setBigUint64(8, BigInt(work.marketplace.subindex), true);
  result.set(extra, prefix.length + 48);
  result.set(encoded, prefix.length + 48 + extra.length);
  return result;
}
export async function commitment(
  work: Work,
  method: CommittedMethod,
  args: unknown,
  proposer?: string,
) {
  return hex(
    new Uint8Array(
      await crypto.subtle.digest(
        'SHA-256',
        commitmentMessage(work, method, args, proposer),
      ),
    ),
  );
}
export interface Distribution {
  specialist_work: string;
  buyer_compensation_paid: string;
  specialist_compensation_paid: string;
}
export function settlementArgs(work: Work, amounts: Distribution) {
  return {
    id: bytes(work.requestId),
    agreement: bytes(work.agreement),
    case: key(work),
    ...amounts,
  };
}
export async function settlementFromMaterial(
  work: Work,
  material: ArrayBuffer,
  expected: string,
): Promise<Distribution> {
  const offset =
    new TextEncoder().encode(domains.agreeWorkSettlement).length + 32 + 16;
  const parsed = Parameter.parseWithSchemaTypeBase64(
    Parameter.fromBuffer(material.slice(offset)),
    workSchema(work, 'agreeWorkSettlement'),
  ) as unknown as Distribution;
  const {
    specialist_work,
    buyer_compensation_paid,
    specialist_compensation_paid,
  } = parsed;
  const amounts = {
    specialist_work,
    buyer_compensation_paid,
    specialist_compensation_paid,
  };
  if (
    (await commitment(
      work,
      'agreeWorkSettlement',
      settlementArgs(work, amounts),
    )) !== expected
  )
    throw Error('The settlement terms do not match this case and agreement.');
  return amounts;
}

export interface WorkUpdate extends WalletCall {
  method: Method;
}
export async function sign(
  work: Work,
  actor: Actor,
  action: Action,
  beforeSign: (update: WorkUpdate) => void | Promise<void>,
) {
  const type = workSchema(work, action.method);
  const encoded = Parameter.fromBase64SchemaType(type, action.args);
  const display = Parameter.parseWithSchemaTypeBase64(encoded, type);
  if (
    Parameter.toHexString(Parameter.fromBase64SchemaType(type, display)) !==
    Parameter.toHexString(encoded)
  )
    throw Error('Wallet review did not reproduce the original parameters.');
  if (action.amount && action.method !== 'approveChange')
    throw Error('Only a change approval can attach funds.');
  const contractName = auditMethods.has(action.method)
    ? 'auditor_registry'
    : 'marketplace';
  const update: WorkUpdate = {
    method: action.method,
    receiveName: contractName + '.' + action.method,
    parameter: Parameter.toHexString(encoded),
    amount: action.amount || '0',
  };
  return sendUpdate(
    target(work, action.method),
    actor,
    action.method,
    type,
    encoded,
    display as SmartContractParameters,
    CcdAmount.fromMicroCcd(BigInt(action.amount || '0')),
    contractName,
    (simulation, address, recipient) => {
      if (action.method === 'withdraw')
        verifyWithdrawal(simulation, address, recipient, BigInt(work.claimable));
      return beforeSign(update);
    },
  );
}
