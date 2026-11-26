import { useState } from 'react';
import { ChevronDown, ListChecks, Sparkles } from 'lucide-react';
import type { Actor } from '../accounts/model';
import { useQuery } from '../shared/api';
import { ccd, dateLabel } from '../shared/format';
import { ErrorBox, Loading } from '../shared/ui';
import { CandidateAnalysis } from '../agents/matching/CandidateAnalysis';

interface DateOption {
  deadline: string;
  priceMicroCcd: number | null;
  multiplierBps: number | null;
  needsDeadlineChange: boolean;
}
interface Assessment {
  status: 'infeasible' | 'feasible' | 'alternative' | 'unknown';
  blockers: string[];
  unknowns: string[];
  option: DateOption | null;
  alternative: DateOption | null;
  finalizedBlock: string | null;
  checkedAt: string | null;
  programmes: {
    policyId: string;
    issuerKey: string;
    registry: string;
    qualificationCode: string;
    registryEvidence: { state: string };
  }[];
  preferredPolicies: string[];
}
const labels: Record<string, string> = {
  outsideBookingWindow: 'Date is outside the 366-day booking window.',
  outsideDeadline: 'Exceeds the client’s latest acceptable date.',
  effortNeeded: 'Set estimated effort to check availability.',
  capacityUnknown: 'Available hours have not been confirmed.',
  alternativeCapacityUnknown: 'A later date may fit the budget. Availability on those dates still needs confirmation.',
  calendarBoundary:
    'The deadline falls outside the specialist’s published calendar day.',
  insufficientCapacity: 'Too few free minutes by the deadline.',
  unsupportedPrice: 'The estimated price is outside the supported range.',
  aboveBudget: 'Exceeds your remaining work budget.',
  specialtyMismatch: 'Does not match your required specialty.',
  offerDisabled: 'On-chain booking is unavailable for this specialist.',
  offerNotChecked: 'On-chain booking settings could not be checked.',
  web3IdPolicyRequired: 'Wallet booking requires a selected Web3 ID policy.',
  noAcceptedPolicy:
    'No declared policy matches your required programmes and issuers.',
  registryUnavailable: 'Issuer registry evidence could not be confirmed.',
  registryMismatchOrMissing:
    'No matching published policy with a confirmed issuer registry.',
  verifierUnconfigured: 'The booking verifier is unavailable.',
};
function FitDetails({ a }: { a: Assessment }) {
  return (
    <div className="stack compact">
      <strong>
        {
          {
            infeasible: 'Requirements not met',
            alternative: 'Available within your flexible deadline',
            unknown: 'Checks incomplete',
            feasible: 'Feasible at the checked block',
          }[a.status]
        }
      </strong>
      {a.blockers.length + a.unknowns.length > 0 && (
        <ul>
          {[...a.blockers, ...a.unknowns].map((code) => (
            <li key={code}>{labels[code] ?? code}</li>
          ))}
        </ul>
      )}
      {a.option && a.option.priceMicroCcd != null && (
        <p>
          Work price for {dateLabel(a.option.deadline)}:{' '}
          {ccd(a.option.priceMicroCcd)} CCD
          {a.option.multiplierBps != null &&
            ' at ' + a.option.multiplierBps / 100 + '% of base rate'}
          .
        </p>
      )}
      {a.alternative && a.alternative.priceMicroCcd != null && (
        <p>
          Available date at this rate: {dateLabel(a.alternative.deadline)} ·{' '}
          {ccd(a.alternative.priceMicroCcd)} CCD
          {a.alternative.needsDeadlineChange
            ? ' (requires your approval to extend the brief).'
            : '.'}
        </p>
      )}
      {a.programmes.map((p) => (
        <p key={p.policyId}>
          {p.qualificationCode} · Registry {p.registry} ·{' '}
          {p.registryEvidence.state}
          {a.preferredPolicies.includes(p.policyId)
            ? ' · Preferred programme'
            : ''}
        </p>
      ))}
      {a.checkedAt && (
        <details>
          <summary>Verification details</summary>
          <small>
            Checked {new Date(a.checkedAt).toLocaleString()} · Block{' '}
            {a.finalizedBlock}. The specialist proves possession when confirming
            the booking.
          </small>
        </details>
      )}
    </div>
  );
}
export function ProposalEligibility({
  proposalId,
  actor,
}: {
  proposalId: string;
  actor: Actor;
}) {
  const [open, setOpen] = useState(false);
  return (
    <details
      className="record-reading record-history"
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary>Booking eligibility</summary>
      {open && <ProposalCheck id={proposalId} actor={actor} />}
    </details>
  );
}
function ProposalCheck({ id, actor }: { id: string; actor: Actor }) {
  const q = useQuery<Assessment>(
    '/proposals/' + encodeURIComponent(id) + '/eligibility',
    actor.id,
  );
  return q.error ? (
    <ErrorBox retry={q.reload}>{q.error}</ErrorBox>
  ) : q.data ? (
    <>
      <FitDetails a={q.data} />
      <button className="text-link" onClick={q.reload}>
        Refresh eligibility
      </button>
    </>
  ) : (
    <Loading />
  );
}
export function BriefMatches({ id, actor }: { id: string; actor: Actor }) {
  const [showAI, setShowAI] = useState(false);
  const [open, setOpen] = useState(false);
  return (
    <>
      <details
        className="record-reading record-history"
        onToggle={(e) => setShowAI(e.currentTarget.open)}
      >
        <summary>
          <Sparkles size={18} aria-hidden="true" />
          Find specialists with AI
          <ChevronDown size={16} aria-hidden="true" />
        </summary>
        {showAI && <CandidateAnalysis id={id} actor={actor} reasons={labels} />}
      </details>
      <details
        className="record-reading record-history"
        onToggle={(e) => setOpen(e.currentTarget.open)}
      >
        <summary>
          <ListChecks size={18} aria-hidden="true" />
          Check offers against this brief
          <ChevronDown size={16} aria-hidden="true" />
        </summary>
        {open && <MatchPage id={id} actor={actor} />}
      </details>
    </>
  );
}
function MatchPage({ id, actor }: { id: string; actor: Actor }) {
  const [pages, setPages] = useState(['']);
  const q = useQuery<{
    items: { offerId: string; title: string; assessment: Assessment }[];
    next: string | null;
  }>(
    '/briefs/' +
      encodeURIComponent(id) +
      '/matches?after=' +
      encodeURIComponent(pages.at(-1) ?? ''),
    actor.id,
  );
  if (q.error) return <ErrorBox retry={q.reload}>{q.error}</ErrorBox>;
  if (!q.data) return <Loading />;
  const result = q.data;
  return (
    <div className="stack compact">
      {!result.items.length && <p>No published offers available.</p>}
      {result.items.map((v) => (
        <section className="stack compact" key={v.offerId}>
          <h3>
            <a
              href={
                '/offers/' +
                encodeURIComponent(v.offerId) +
                '?brief=' +
                encodeURIComponent(id)
              }
            >
              {v.title}
            </a>
          </h3>
          <FitDetails a={v.assessment} />
        </section>
      ))}
      <div className="form-actions">
        {pages.length > 1 && (
          <button
            className="text-link"
            onClick={() => setPages(pages.slice(0, -1))}
          >
            Previous offers
          </button>
        )}
        {result.next && (
          <button
            className="text-link"
            onClick={() => setPages([...pages, result.next!])}
          >
            Next offers
          </button>
        )}
        <button className="text-link" onClick={q.reload}>
          Refresh checks
        </button>
      </div>
    </div>
  );
}
