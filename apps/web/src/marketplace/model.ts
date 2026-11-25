import type { EvidenceSource } from '../evidence/model';
import type { Qualification } from '../qualifications/model';

export interface DeadlineRate {
  withinDays: number;
  multiplierBps: number;
}
export interface BriefRequirements {
  estimatedMinutes: number | null;
  latestDeadline: string | null;
  specialty: string | null;
  acceptedPolicyIds: string[];
  preferredPolicyIds: string[];
  sharedEvidence: EvidenceSource[];
}
export interface Offer {
  deadlineRates?: DeadlineRate[];
  evidence?: EvidenceSource[];
  id: string;
  ownerId: string;
  ownerName: string;
  ownerAvatarUrl: string | null;
  title: string;
  specialty: string;
  description: string;
  hourlyRateMicroCcd: number;
  qualifications: Qualification[];
  published: boolean;
  revision: number;
}
export interface Brief {
  requirements?: BriefRequirements;
  id: string;
  ownerId: string;
  title: string;
  description: string;
  criteria: string;
  targetBudgetMicroCcd?: number | null;
  budgetMicroCcd: number;
  remainingBudgetMicroCcd: number;
  deadline: string;
  revision: number;
}
export interface Terms {
  proposedBy: 'specialist' | 'specialistAgent' | 'clientAgent';
  clientApproved: boolean;
  specialistApproved: boolean;
  revision: number;
  scope: string;
  criteria: string;
  priceMicroCcd: number;
  minutes: number;
  deadline: string;
}
export interface Proposal {
  id: string;
  clientId: string;
  specialistId: string;
  offerId: string;
  offerTitle: string;
  specialistName: string;
  briefId: string;
  briefRevision: number;
  offerRevision: number;
  title: string;
  description: string;
  criteria: string;
  deadline: string;
  qualifications: Qualification[];
  requiredQualification: Qualification | null;
  status: 'invited' | 'quoted' | 'agreed' | 'declined' | 'legacyReview';
  revision: number;
  versions: Terms[];
}
