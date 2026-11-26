import type { WalletAttempt } from '../wallet/WalletAttempts';
import { AccountAddress } from '@concordium/web-sdk/types';
import type schemas from './schemas.json';
import type { DeploymentPin } from '../wallet/transactions';

export type Method = keyof typeof schemas;
export type MaterialKind =
  | 'delivery'
  | 'change'
  | 'correction'
  | 'clause'
  | 'evidence'
  | 'response'
  | 'report'
  | 'settlement';
export interface Material {
  uploader: string;
  digest: string;
  kind: MaterialKind;
  bytes: number;
  agreement: string;
  createdAt: string;
}
export type Tally = { yes: number; no: number; insufficient: number };
export interface ReplacementTerms {
  auditor: { account: string; revision: string };
  fee: string;
  window_ms: string;
}
export interface WorkCase {
  id: string;
  phase:
    | 'Response'
    | 'First'
    | 'Repeat'
    | 'Fallback'
    | 'Decided'
    | 'Settled'
    | 'Unresolved';
  deadline: string;
  claimant: string;
  respondent: string;
  question: string;
  evidence: string;
  clause?: string;
  response: string | null;
  replacementRevision: number;
  activeFallback: string;
  settlementHash: string | null;
  settlementProposer: string | null;
  first: Tally;
  repeat: Tally;
  decision?: 'Yes' | 'No';
  fallbackReport: string | null;
  ground: 'Silence' | 'Performance';
  compensation: string;
  delivery: string | null;
  ownFirstReport?: string | null;
  ownRepeatReport?: string | null;
  replacementProposal?: { proposer: string; terms: ReplacementTerms } | null;
}
export interface Invoice {
  id: number[];
  agreement: number[];
  expected_sequence: number;
  document: number[];
  remaining_minutes: number;
  added_minutes: number;
  surcharge: string;
  first_day: number;
  last_day: number;
  deadline: string;
  overtime: { day: number; minutes: number }[];
}
export interface Work extends DeploymentPin {
  walletAttempts?: WalletAttempt[];
  supported: true;
  mode: 'testnet';
  role: 'buyer' | 'specialist' | 'panel' | 'fallback';
  audit: { index: string; subindex: string; module: string };
  block: string;
  requestId: string;
  agreement: string;
  version: number;
  deadline: string;
  minutes: number;
  price: string;
  firstDay: number;
  lastDay: number;
  completedMinutes: number;
  settlementSequence: number;
  directSettlement: null | {
    digest: string;
    proposer: string;
    terms: {
      id: number[];
      agreement: number[];
      expected_sequence: number;
      specialist_work: string;
      buyer_compensation_paid: string;
      specialist_compensation_paid: string;
    };
  };
  invoiceSequence: number;
  invoiceHash: string | null;
  invoice: Invoice | null;
  latestDelivery: {
    content: string;
    submittedAt: string;
    grantedAt: string | null;
    reviewEnds: string | null;
  } | null;
  corrections: number;
  maxCorrections: number;
  reviewMs: string;
  correctionReason: string | null;
  reserves: { work: string; buyer: string; specialist: string };
  claimable: string;
  outcome:
    | 'Accepted'
    | 'LateAcceptance'
    | 'Settlement'
    | 'VerdictYes'
    | 'VerdictNo'
    | null;
  claimBalance: { credited: string; withdrawn: string };
  phase:
    | 'AwaitingConfirmation'
    | 'Working'
    | 'AwaitingAccess'
    | 'Review'
    | 'CorrectionRequested'
    | 'Disputed'
    | 'Closed';
  case: WorkCase | null;
  schemas: Record<Method, string>;
  materials: Material[];
  accessReceipt: {
    id: number[];
    agreement: number[];
    content: number[];
    granted_at: string;
    signature: string;
  } | null;
}
export type WorkView =
  | Work
  | { supported: false; mode: string; reason: string };
export interface Action {
  method: Method;
  title: string;
  args: unknown;
  amount?: string;
  details: [string, string][];
}
export type Preview = (action: Action) => void;
export const dateDay = (date: string) =>
  Math.floor(Date.parse(date + 'T00:00:00Z') / 86_400_000);
export const dayDate = (day: number) =>
  new Date(day * 86_400_000).toISOString().slice(0, 10);
export function bytes(hex: string) {
  if (!/^[0-9a-f]{64}$/.test(hex)) throw Error('Invalid 32-byte commitment.');
  return Array.from(hex.match(/../g)!, (value) => parseInt(value, 16));
}
export const hex = (raw: ArrayLike<number>) =>
  Array.from(raw, (v) => Number(v).toString(16).padStart(2, '0')).join('');
export const optional = (value: string | null | undefined) =>
  value ? { Some: [bytes(value)] } : { None: [] };
export const key = (work: Work) => ({
  consumer: {
    index: BigInt(work.marketplace.index),
    subindex: BigInt(work.marketplace.subindex),
  },
  id: bytes(work.case!.id),
});
export const delivery = (w: Work) => ({
  id: bytes(w.requestId),
  agreement: bytes(w.agreement),
  content: bytes(w.latestDelivery!.content),
});
export const invoiceRef = (w: Work) => ({
  id: bytes(w.requestId),
  agreement: bytes(w.agreement),
  invoice: bytes(w.invoiceHash!),
});
export function money(input: string) {
  const m = /^(0|[1-9]\d*)(?:\.(\d{1,6}))?$/.exec(input.trim());
  if (!m) throw Error('Enter a CCD amount with up to six decimal places.');
  const n = BigInt(m[1]) * 1000000n + BigInt((m[2] || '').padEnd(6, '0'));
  if (n > 18446744073709551615n)
    throw Error('The amount exceeds the maximum supported by the contract.');
  return n.toString();
}
export function sameAccount(left: string | null, right: string) {
  return (
    !!left &&
    AccountAddress.isAlias(
      AccountAddress.fromBase58(left),
      AccountAddress.fromBase58(right),
    )
  );
}
