import type { WalletAttempt } from '../wallet/WalletAttempts';
import type { Challenge } from 'qualified-booking-wallet/src/booking.ts';
import type { FundingReview } from 'qualified-booking-wallet/src/funding.ts';
import type { DeploymentPin } from '../wallet/transactions';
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
  review?: FundingReview;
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
