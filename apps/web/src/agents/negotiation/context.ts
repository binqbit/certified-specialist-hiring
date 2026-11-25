import { BadgeCheck, ClipboardCheck, Clock, FileText, ListChecks, Target } from 'lucide-react';
import type { Proposal } from '../../marketplace/model';

export interface NumericTerms {
  priceMicroCcd: number;
  minutes: number;
  deadline: string;
}
interface AgentSettings {
  policyRevision: number;
  mandateRevision: number;
  minPriceMicroCcd: number | null;
  maxPriceMicroCcd: number | null;
  maxMinutes: number | null;
  latestDeadline: string | null;
  canProposeQuote: boolean;
  canClarify: boolean;
  expiresAt: string | null;
}
export interface OwnerReview {
  id: string;
  proposalRevision: number;
  reason: keyof typeof reviewReasons;
  terms: NumericTerms | null;
}
interface Clarification {
  id: string;
  proposalRevision: number;
  askedBy: string;
  topic: keyof typeof topics;
  answer: 'confirmed' | 'needsRevision' | 'notKnown' | null;
  answeredBy?: string | null;
  answeredAt?: string | null;
  note?: string | null;
  sourceUrl?: string | null;
  humanReply?: boolean;
  humanQuestion?: boolean;
  questionText?: string | null;
}
export interface AgentContext {
  role: 'client' | 'specialist';
  status: Proposal['status'];
  revision: number;
  settings: AgentSettings;
  modelNegotiation: {
    enabled: boolean;
    remainingTurns: number;
    availableModel: string | null;
    authorizedModel: string | null;
  };
  ownerReviews: OwnerReview[];
  shared: {
    clarifications: Clarification[];
    quotes: NumericTerms[];
    brief: { deadline: string };
  };
}
export const topics = {
  scope: 'Is the shared scope complete?',
  acceptanceCriteria: 'Are the acceptance criteria complete?',
  deadline: 'Is the proposed deadline suitable?',
  effort: 'Is the estimated effort suitable?',
  qualification: 'Is the selected qualification appropriate?',
  portfolioContribution:
    'Is the specialist’s contribution described in the shared portfolio evidence?',
  projectMaterials: 'Has the client shared project references?',
};
export function questionChoices(
  role: AgentContext['role'],
  revision: number,
  owner: string,
  history: Clarification[],
) {
  const icons = {
    scope: Target,
    acceptanceCriteria: ListChecks,
    deadline: Clock,
    effort: ClipboardCheck,
    qualification: BadgeCheck,
    portfolioContribution: ClipboardCheck,
    projectMaterials: FileText,
  };
  return (Object.keys(topics) as (keyof typeof topics)[])
    .filter(
      (topic) =>
        !(topic === 'portfolioContribution' && role === 'specialist') &&
        !(topic === 'projectMaterials' && role === 'client') &&
        !history.some(
          (q) =>
            q.topic === topic &&
            q.proposalRevision === revision &&
            q.askedBy === owner,
        ),
    )
    .map((topic) => ({
      value: topic,
      label: topics[topic],
      icon: icons[topic],
    }));
}
export const reviewReasons = {
  ownerDecision: 'Your agent needs your decision.',
  quoteMandateRequired: 'This offer requires your permission to publish.',
  outsidePolicy: 'The proposed terms exceed your limits.',
  bookingUnverified: 'Booking eligibility needs verification.',
  bookingInfeasible: 'The requested booking is unavailable.',
  reviewTerms: 'Review the proposed terms.',
  missingEvidence: 'Required evidence is missing.',
  clarifyScope: 'The scope needs clarification.',
  clarifyDeadline: 'The deadline needs clarification.',
};
