import { CcdAmount, Parameter } from '@concordium/web-sdk/types';
import type { SmartContractParameters } from '@concordium/browser-wallet-api-helpers';
import type { Actor } from '../accounts/model';
import { sendUpdate, type DeploymentPin } from '../wallet/transactions';
import { hex } from '../wallet/values';
import type { Action, Method, RegistryAccount } from './model';
import schemas from './schemas.json';

export function target(
  account: RegistryAccount,
  method: Method,
): [DeploymentPin, 'marketplace' | 'auditor_registry'] {
  if (method === 'setAuditor' || method === 'publishList') {
    return [
      {
        genesisHash: account.genesisHash,
        marketplace: account.audit,
        marketplaceModule: account.audit.module,
      },
      'auditor_registry',
    ];
  }
  return [account, 'marketplace'];
}

export interface Pending {
  attemptId: string;
  method: Method;
  hash?: string;
  parameter: string;
  listId?: string;
  listRevision?: string;
  policyId?: string;
}

export async function publish(
  account: RegistryAccount,
  actor: Actor,
  action: Action,
  beforeSign: (item: Pending) => void,
): Promise<Pending> {
  const [pin, contract] = target(account, action.method);
  const scheme = schemas[action.method];
  const value = Parameter.fromBase64SchemaType(scheme, action.args);
  const display = Parameter.parseWithSchemaTypeBase64(value, scheme);
  const parameter = Parameter.toHexString(value);
  if (
    Parameter.toHexString(Parameter.fromBase64SchemaType(scheme, display)) !==
    parameter
  )
    throw Error('Wallet review differs from the encoded publication.');
  let policyId: string | undefined;
  if (action.method === 'publishQualification') {
    const bytes = new Uint8Array(Parameter.toBuffer(value));
    const prefix = new TextEncoder().encode('CSH:qualification:v1');
    const message = new Uint8Array(prefix.length + bytes.length);
    message.set(prefix);
    message.set(bytes, prefix.length);
    policyId = hex(
      new Uint8Array(await crypto.subtle.digest('SHA-256', message)),
    );
  }
  const item: Pending = {
    attemptId: crypto.randomUUID(),
    method: action.method,
    parameter,
    listId: action.listId,
    listRevision: action.listRevision,
    policyId,
  };
  const hash = await sendUpdate(
    pin,
    actor,
    action.method,
    scheme,
    value,
    display as SmartContractParameters,
    CcdAmount.fromMicroCcd(0n),
    contract,
    () => beforeSign(item),
  );
  return { ...item, hash };
}
