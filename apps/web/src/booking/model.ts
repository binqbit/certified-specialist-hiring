import type { WalletAttempt } from '../wallet/WalletAttempts';
import type { Challenge } from 'qualified-booking-wallet/src/booking.ts';
import type { DeploymentPin } from '../wallet/transactions';
export type Address = Challenge['marketplace'];
export interface Reviewer {
  account: string;
  revision: string;
  termsHash: string;
  first: string;
  repeat: string;
  fallback: string;
}
export interface Panel {
  members: Reviewer[];
  threshold: number;
  fallback: Reviewer;
  first: string;
  repeat: string;
  budget: string;
}
export interface Review {
  delivery?: {
    deliveryKey: string;
    reviewHours: number;
    maxCorrections: number;
  };
  requestId: string;
  agreementHash: string;
  termsDigest: string;
  policy: string;
  policyHash: string;
  policyId: string;
  windowsHours: number[];
  buyer: string;
  specialist: string;
  minutes: number;
  deadline: string;
  expiresAt: string;
  workPrice: string;
  buyerDeposit: string;
  specialistDeposit: string;
  amount: string;
  panel: Panel;
}
export interface Prepared {
  method?: 'submitWorkRequest';
  schema: string;
  termsSchema: string;
  quoteSchema: string;
  audit: { index: string; subindex: string; module: string };
  parameter: string;
  review: Review;
}
export interface Booking extends DeploymentPin {
  walletAttempts?: WalletAttempt[];
  mode: 'testnet';
  block: string;
  confirmSchema: string;
  digestSchema: string;
  capacity?: { shortfall: number; eligibleDays: number[]; deadlineValid: boolean };
  workAvailable?: boolean;
  workFunding?: { deliveryKey: string | null };
  requestId?: string;
  review?: Review;
  list?: { name: string; revision: string; members: string[] };
  qualification?: {
    id: string;
    code: string;
    registry: string;
    issuerKey: string;
  };
  request: null | {
    status: 'Pending' | 'Confirmed' | 'Withdrawn' | 'Expired';
    policyHash: string;
    termsDigest: string;
    agreementHash: string;
    policyId: string;
    workPrice: string;
    buyerDeposit: string;
    specialistDeposit: string;
    expiresAt: string;
    deadline: string;
    firstDay: number;
    lastDay: number;
    allocations: {
      day: number;
      ordinaryMinutes: number;
      overtimeMinutes: number;
    }[];
    reserves: { work: string; client: string; specialist: string };
  };
}
export type PinnedChallenge = Challenge & {
  agreementHash: string;
  policyId: string;
  marketplaceModule: string;
};
