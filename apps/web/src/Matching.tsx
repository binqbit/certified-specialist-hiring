import { useState } from 'react';
import type {
  Actor,
  BriefRequirements,
  DeadlineRate,
  EvidenceSource,
} from './api';
import { useQuery } from './api';
import { ccd, dateLabel, ErrorBox, Field, Loading, today } from './ui';
import { CandidateAnalysis } from './CandidateAnalysis';

export const emptyRequirements: BriefRequirements = {
  estimatedMinutes: null,
  latestDeadline: null,
  specialty: null,
  acceptedPolicyIds: [],
  preferredPolicyIds: [],
  sharedEvidence: [],
};

function EvidenceFields({
  items,
  change,
}: {
  items: EvidenceSource[];
  change: (items: EvidenceSource[]) => void;
}) {
  return (
    <section className="stack compact">
      <h3>Sources approved for sharing</h3>
      {items.map((item, index) => (
        <fieldset key={index} className="qual-field">
          <legend>Source {index + 1}</legend>
          {(['title', 'url', 'observedOn'] as const).map((key) => (
            <Field
              key={key}
              label={
                {
                  title: 'What the source documents',
                  url: 'HTTPS source URL',
                  observedOn: 'Date checked',
                }[key]
              }
            >
              <input
                required
                type={{ title: 'text', url: 'url', observedOn: 'date' }[key]}
                maxLength={key === 'url' ? 2048 : 160}
                pattern={key === 'url' ? 'https://.+' : undefined}
                max={key === 'observedOn' ? today() : undefined}
                value={item[key]}
                onChange={(e) =>
                  change(
                    items.map((v, i) =>
                      i === index ? { ...v, [key]: e.target.value } : v,
                    ),
                  )
                }
              />
            </Field>
          ))}
          <button
            type="button"
            className="text-link"
            onClick={() => change(items.filter((_, i) => i !== index))}
          >
            Remove source
          </button>
        </fieldset>
      ))}
      {items.length < 16 && (
        <button
          type="button"
          className="button secondary fit"
          onClick={() =>
            change([...items, { title: '', url: '', observedOn: today() }])
          }
        >
          Add evidence source
        </button>
      )}
    </section>
  );
}
export function BriefMatchingFields({
  value,
  change,
}: {
  value: BriefRequirements;
  change: (v: BriefRequirements) => void;
}) {
  return (
    <section className="stack compact">
      <h2>Specialist matching</h2>
      <div className="field-grid">
        <Field label="Estimated effort (minutes, optional)">
          <input
            type="number"
            min="1"
            max="2147483647"
            value={value.estimatedMinutes ?? ''}
            onChange={(e) =>
              change({
                ...value,
                estimatedMinutes: e.target.value
                  ? Number(e.target.value)
                  : null,
              })
            }
          />
        </Field>
        <Field label="Latest acceptable date (optional)">
          <input
            type="date"
            min={today()}
            value={value.latestDeadline ?? ''}
            onChange={(e) =>
              change({ ...value, latestDeadline: e.target.value || null })
            }
          />
        </Field>
      </div>
      <Field label="Required specialty (optional)">
        <input
          maxLength={80}
          value={value.specialty ?? ''}
          onChange={(e) =>
            change({ ...value, specialty: e.target.value || null })
          }
        />
      </Field>
      {(['acceptedPolicyIds', 'preferredPolicyIds'] as const).map((k) => (
        <Field
          key={k}
          label={
            k === 'acceptedPolicyIds'
              ? 'Acceptable Web3 ID policies (any one)'
              : 'Preferred Web3 ID policies (optional)'
          }
          help="Enter one published policy ID per line. Each ID pins its issuer and programme."
        >
          <textarea
            rows={2}
            maxLength={1040}
            defaultValue={value[k].join('\n')}
            onChange={(e) =>
              change({
                ...value,
                [k]: e.target.value.split(/\s+/).filter(Boolean),
              })
            }
          />
        </Field>
      ))}
      <EvidenceFields
        items={value.sharedEvidence}
        change={(sharedEvidence) => change({ ...value, sharedEvidence })}
      />
    </section>
  );
}
export function OfferMatchingFields({
  rates,
  changeRates,
  evidence,
  changeEvidence,
}: {
  rates: DeadlineRate[];
  changeRates: (r: DeadlineRate[]) => void;
  evidence: EvidenceSource[];
  changeEvidence: (v: EvidenceSource[]) => void;
}) {
  return (
    <section className="stack compact">
      <h2>Deadline pricing</h2>
      <p className="muted">
        The base hourly rate applies outside these windows. For overlapping
        windows the shortest matching threshold applies.
      </p>
      {rates.map((r, index) => (
        <fieldset key={index} className="qual-field">
          <legend>Deadline rate {index + 1}</legend>
          <div className="field-grid">
            <Field label="Due within (days, 0 for today)">
              <input
                required
                type="number"
                min="0"
                max="365"
                value={r.withinDays}
                onChange={(e) =>
                  changeRates(
                    rates.map((v, i) =>
                      i === index
                        ? { ...v, withinDays: Number(e.target.value) }
                        : v,
                    ),
                  )
                }
              />
            </Field>
            <Field label="Percentage of base rate">
              <input
                required
                type="number"
                min=".01"
                max="42949672.95"
                step=".01"
                value={r.multiplierBps / 100}
                onChange={(e) =>
                  changeRates(
                    rates.map((v, i) =>
                      i === index
                        ? {
                            ...v,
                            multiplierBps: Math.round(
                              Number(e.target.value) * 100,
                            ),
                          }
                        : v,
                    ),
                  )
                }
              />
            </Field>
          </div>
          <button
            type="button"
            className="text-link"
            onClick={() => changeRates(rates.filter((_, i) => i !== index))}
          >
            Remove deadline rate
          </button>
        </fieldset>
      ))}
      {rates.length < 366 && (
        <button
          type="button"
          className="button secondary fit"
          onClick={() =>
            changeRates([
              ...rates,
              {
                withinDays: Math.min(365, (rates.at(-1)?.withinDays ?? -1) + 1),
                multiplierBps: 10000,
              },
            ])
          }
        >
          Add deadline rate
        </button>
      )}
      <EvidenceFields items={evidence} change={changeEvidence} />
    </section>
  );
}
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
    <details className="record-reading record-history catalogue-search" onToggle={(e) => setShowAI(e.currentTarget.open)}>
      <summary>Find specialists with AI</summary>
      {showAI && <CandidateAnalysis id={id} actor={actor} reasons={labels} />}
    </details>
    <details
      className="record-reading record-history"
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary>Check offers against this brief</summary>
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
