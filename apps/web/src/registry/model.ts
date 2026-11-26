import { api } from '../shared/api';
import type { Actor } from '../accounts/model';
import type { DeploymentPin } from '../wallet/transactions';
import type schemas from './schemas.json';

export type Method = keyof typeof schemas;
export type Claim =
  | { kind: 'web3Id'; policy: string }
  | { kind: 'external'; title: string; issuer: string; url: string };
export interface RegistryAccount extends DeploymentPin {
  audit: DeploymentPin['marketplace'] & { module: string };
  auditor: {
    revision: string;
    active: boolean;
    firstRound: string;
    repeatRound: string;
    fallback: string;
    termsHash: string;
  } | null;
  profile: { revision: string; claims: Claim[] } | null;
}
export interface ListReference {
  publisher: string;
  id: string;
  revision: string;
  name: string;
}
export interface AuditorList extends ListReference {
  members: string[];
}
export function inspectList(actor: Actor, publisher: string, listId: string) {
  return api<AuditorList | null>(
    '/registry/lists/inspect',
    {
      method: 'POST',
      body: JSON.stringify({ publisher, listId }),
    },
    actor.id,
  );
}
export function unsigned(input: string) {
  if (!/^\d+$/.test(input) || BigInt(input) > 18446744073709551615n)
    throw Error('Enter an unsigned 64-bit integer.');
  return BigInt(input);
}
export const nextRevision = (revision?: string) =>
  unsigned((BigInt(revision || '0') + 1n).toString());
export function digest(value: string) {
  const result = value.trim().toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(result) || /^0+$/.test(result))
    throw Error('Enter a nonzero 32-byte hexadecimal value.');
  return result;
}
export function bounded(value: string, max: number, label: string) {
  const v = value.trim();
  if (!v || new TextEncoder().encode(v).length > max)
    throw Error(label + ' must contain 1–' + max + ' UTF-8 bytes.');
  return v;
}
export interface Action {
  method: Method;
  args: object;
  listId?: string;
  listRevision?: string;
}
export interface Publisher {
  actor: Actor;
  account: RegistryAccount;
  publish: (makeAction: () => Action) => void;
}

export async function importList(actor: Actor, publisher: string, id: string) {
  const list = await inspectList(
    actor,
    publisher.trim(),
    unsigned(id).toString(),
  );
  if (!list) throw Error('No published list exists at these coordinates.');
  return list;
}
