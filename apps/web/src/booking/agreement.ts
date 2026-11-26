import type { Proposal } from '../marketplace/model';
import type { FundingReview } from 'qualified-booking-wallet/src/funding.ts';
import { hex } from '../wallet/values';

// Keep the tuple in sync with the versioned Rust commitment in booking/terms.rs.
export async function checkAgreement(p: Proposal, r: FundingReview) {
  const q = p.versions.at(-1);
  const claim = p.requiredQualification;
  if (!q || !claim?.policyId)
    throw Error('Review the agreed Web3 ID requirement first.');
  const tuple = [
    p.id,
    p.clientId,
    p.specialistId,
    p.briefId,
    p.briefRevision,
    p.offerId,
    p.offerRevision,
    q.revision,
    q.scope,
    q.criteria,
    q.priceMicroCcd,
    q.minutes,
    q.deadline,
    claim.title,
    claim.issuer,
    claim.url,
    claim.policyId,
  ];
  const digest = await crypto.subtle.digest(
    'SHA-256',
    new TextEncoder().encode(
      'CSH:workspace-agreement:v1' + JSON.stringify(tuple),
    ),
  );
  const expected = hex(new Uint8Array(digest));
  if (
    expected !== r.agreementHash ||
    r.policyId !== claim.policyId ||
    'wallet:testnet:' + r.buyer !== p.clientId ||
    'wallet:testnet:' + r.specialist !== p.specialistId ||
    r.minutes !== q.minutes ||
    r.workPrice !== String(q.priceMicroCcd) ||
    Date.parse(r.deadline) !== Date.parse(q.deadline + 'T23:59:59.999Z')
  )
    throw Error(
      'The booking differs from the agreed version. Refresh the proposal before continuing.',
    );
}
