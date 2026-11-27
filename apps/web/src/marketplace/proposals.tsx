import { DateField } from '../shared/DateField';
import { NumberInput } from '../shared/NumberInput';
import './proposals.css';
import { lazy, Suspense, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { ArrowRight, CircleCheck, Clock3, FileText, History, LockKeyhole } from 'lucide-react';
import { go } from '../app/navigation';
import { accountPath, walletAddress } from '../accounts/account-links';
import type { Actor } from '../accounts/model';
import type { Brief, Proposal, Terms } from './model';
import { message, useQuery, useWrite } from '../shared/api';
import { AgentNegotiation } from '../agents/negotiation/AgentNegotiation';
import { ProposalEligibility } from './Matching';
import { ProposalAssessment } from '../agents/research/ProposalAssessment';
import { Back, Dialog, ErrorBox, Field, Fields, GoLink, Loading, MoneyInput } from '../shared/ui';
import { ClaimList } from '../qualifications/Qualifications';
import { ccd, dateLabel, duration, micros, today } from '../shared/format';
import { Status } from './labels';

const BookingHandoff = lazy(() =>
  import('../booking/Handoff').then((module) => ({
    default: module.BookingHandoff,
  })),
);

function TermsBody({ terms }: { terms: Terms }) {
  return (
    <div className="stack compact">
      <dl className="term-metrics">
        <div>
          <dt>Fixed price</dt>
          <dd>{ccd(terms.priceMicroCcd)} CCD</dd>
        </div>
        <div>
          <dt>Estimated effort</dt>
          <dd>{duration(terms.minutes)}</dd>
        </div>
        <div>
          <dt>Deadline (UTC)</dt>
          <dd>{dateLabel(terms.deadline)}</dd>
        </div>
      </dl>
      <div>
        <h3>Scope of work</h3>
        <p className="prose">{terms.scope}</p>
      </div>
      <div>
        <h3>Acceptance criteria</h3>
        <p className="prose">{terms.criteria}</p>
      </div>
    </div>
  );
}

function QuoteApprovals({ terms }: { terms: Terms }) {
  const author = {
    specialist: 'the specialist',
    specialistAgent: 'the specialist’s agent',
    clientAgent: 'the client’s agent',
  }[terms.proposedBy];
  const approvals = [
    { label: 'Client', approved: terms.clientApproved },
    { label: 'Specialist', approved: terms.specialistApproved },
  ];
  return (
    <div className="quote-approvals">
      <p>Proposed by {author}</p>
      <ul aria-label={'Owner approvals for revision ' + terms.revision}>
        {approvals.map(({ label, approved }) => {
          const Icon = approved ? CircleCheck : Clock3;
          return (
            <li key={label} className={approved ? 'approved' : undefined}>
              <Icon size={15} aria-hidden="true" /> {label} {approved ? 'approved' : 'pending'}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function QuoteForm({
  p,
  actor,
  reload,
}: {
  p: Proposal;
  actor: Actor;
  reload: () => void;
}) {
  const latest = p.versions.at(-1);
  const change = useWrite(actor);
  const [error, setError] = useState('');
  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    setError('');
    const data = new FormData(e.currentTarget);
    try {
      const next = await change.write<Proposal>(
        '/proposals/' + p.id + '/quote',
        {
          expectedRevision: p.revision,
          scope: data.get('scope'),
          criteria: data.get('criteria'),
          priceMicroCcd: micros(String(data.get('price'))),
          minutes: Number(data.get('minutes')),
          deadline: data.get('deadline'),
        },
      );
      if (next) go('/proposals/' + p.id);
    } catch (err) {
      setError(message(err));
    }
  }
  return (
    <>
      <Back to={'/proposals/' + p.id}>Proposal details</Back>
      <div className="page-title">
        <h1>{latest ? 'Revise quote' : 'Prepare a quote'}</h1>
        <p>
          {p.title} · {p.offerTitle}
        </p>
      </div>
      <form className="form-panel workspace-form" onSubmit={submit}>
        <Fields>
          <Field label="Scope of work">
            <textarea
              name="scope"
              required
              maxLength={4000}
              rows={4}
              defaultValue={latest?.scope || p.description}
            />
          </Field>
          <Field label="Acceptance criteria">
            <textarea
              name="criteria"
              required
              maxLength={4000}
              rows={3}
              defaultValue={latest?.criteria || p.criteria}
            />
          </Field>
          <div className="field-grid">
            <Field label="Fixed price (CCD)">
              <MoneyInput name="price" value={latest?.priceMicroCcd} />
            </Field>
            <Field label="Estimated effort (minutes)">
              <NumberInput
                name="minutes"
                min="1"
                max="2147483647"
                required
                defaultValue={latest?.minutes}
              />
            </Field>
          </div>
          <DateField
            label="Deadline (UTC)"
            help="Through the end of this date."
            name="deadline"
            min={today()}
            required
            defaultValue={latest?.deadline || p.deadline}
          />
        </Fields>
        {(error || change.error) && (
          <ErrorBox
            retry={change.conflict ? reload : undefined}
            label="Discard edits and reload"
          >
            {error || change.error}
          </ErrorBox>
        )}
        <p className="quote-consent">
          Sending records your approval of these terms.{' '}
          {latest
            ? 'This replaces the previous quote and the client must approve the new revision.'
            : 'The client must agree to this quote before booking.'}
        </p>
        <div className="form-actions">
          <a className="button secondary" href={'/proposals/' + p.id}>
            Cancel
          </a>
          <button className="button primary" disabled={change.busy || change.conflict}>
            {change.busy ? 'Sending…' : 'Send quote'}
            <ArrowRight size={15} />
          </button>
        </div>
      </form>
    </>
  );
}

function BudgetDecision({
  actor,
  p,
  terms,
  onAgree,
}: {
  actor: Actor;
  p: Proposal;
  terms: Terms;
  onAgree: () => void;
}) {
  const q = useQuery<Brief>('/briefs/' + p.briefId, actor.id);
  if (q.error) return <ErrorBox retry={q.reload}>{q.error}</ErrorBox>;
  if (!q.data) return <Loading />;
  const brief = q.data,
    over = terms.priceMicroCcd > brief.remainingBudgetMicroCcd;
  return (
    <>
      <div className="budget-review">
        <strong>Your private work budget</strong>
        <p>
          {brief.targetBudgetMicroCcd
            ? 'Target ' + ccd(brief.targetBudgetMicroCcd) + ' CCD · '
            : ''}
          Limit {ccd(brief.budgetMicroCcd)} CCD
          {brief.remainingBudgetMicroCcd < brief.budgetMicroCcd && (
            <> · Available {ccd(brief.remainingBudgetMicroCcd)} CCD</>
          )}
        </p>
        {over && (
          <p>
            The quoted work price exceeds your remaining budget. Review your
            private brief or ask the specialist for a revised price.
          </p>
        )}
        <a
          className="text-link"
          href={
            '/briefs/' +
              brief.id +
              '/edit?proposal=' +
              encodeURIComponent(p.id)
          }
        >
          Edit private budget
        </a>
      </div>
      <button className="button primary" disabled={over} onClick={onAgree}>
        Agree to terms
      </button>
    </>
  );
}
function Review({
  actor,
  p,
  reload,
}: {
  actor: Actor;
  p: Proposal;
  reload: () => void;
}) {
  const change = useWrite(actor);
  const [confirm, setConfirm] = useState<'agree' | 'decline'>();
  const [assessmentVersion, refreshAssessment] = useState(0);
  const actionsRef = useRef<HTMLElement>(null);
  const agentRef = useRef<HTMLDetailsElement>(null);
  const conversationRef = useRef<HTMLDetailsElement>(null);
  function showPanel(panel: HTMLDetailsElement | null) {
    if (panel) {
      panel.open = true;
      panel.querySelector('summary')?.focus();
    }
  }
  const latest = p.versions.at(-1);
  const client = p.clientId === actor.id;
  const clientAccount = walletAddress(p.clientId);
  const specialistAccount = walletAddress(p.specialistId);
  const open = p.status === 'quoted' || p.status === 'invited';
  const legacy = p.status === 'legacyReview';
  const mineApproved = client ? latest?.clientApproved : latest?.specialistApproved;
  let action = 'This proposal is closed.';
  if (legacy) action = 'This earlier agent quote still needs the specialist’s approval.';
  else if (p.status === 'agreed') action = 'Both parties have agreed to the latest quoted terms.';
  else if (open && !latest) action = client
    ? 'The specialist can now send you a quote.'
    : 'Review the shared brief and prepare your quote.';
  else if (open && latest) action = mineApproved
    ? `You approved revision ${latest.revision}. Waiting for the ${client ? 'specialist' : 'client'} to agree.`
    : `Review revision ${latest.revision} before you agree${client ? '.' : ' or send a revised quote.'}`;
  async function decide() {
    const result = await change.write<Proposal>(
      '/proposals/' + p.id + '/decision',
      { expectedRevision: p.revision, decision: confirm },
    );
    if (result) {
      setConfirm(undefined);
      reload();
    }
  }
  const required = p.requiredQualification;
  const sharedBrief = (
    <section className="record-reading stack compact">
      <h2>
        <FileText size={19} />
        Shared brief
      </h2>
      <p className="prose">{p.description}</p>
      <div>
        <h3>Acceptance criteria</h3>
        <p className="prose">{p.criteria}</p>
      </div>
      <p className="muted">
        Requested deadline · {dateLabel(p.deadline)} (UTC)
      </p>
    </section>
  );
  return (
    <>
      <Back to="/workspace/proposals">Shared proposals</Back>
      <article className="work-record">
        <header className="page-title record-heading">
          <Status value={p.status} />
          <h1>{p.title}</h1>
          <p><span className="wallet-address">{p.specialistName}</span> · {p.offerTitle}</p>
          {(clientAccount || specialistAccount) && (
            <div className="inline-links">
              {clientAccount && <a href={accountPath(clientAccount)}>Client account <ArrowRight size={14} /></a>}
              {specialistAccount && <a href={accountPath(specialistAccount)}>Specialist account <ArrowRight size={14} /></a>}
            </div>
          )}
        </header>
        <div className="record-lead">
          {latest ? (
            <section className="record-reading">
              <div className="section-head">
                <h2>
                  {p.status === 'agreed' ? 'Agreed terms' : 'Latest quote'}
                </h2>
                <span className="quiet">Revision {latest.revision}</span>
              </div>
              <TermsBody terms={latest} />
              <QuoteApprovals terms={latest} />
            </section>
          ) : (
            sharedBrief
          )}
          <aside className="record-actions" ref={actionsRef} tabIndex={-1}>
            <div className="section-head">
              <h2>Proposal actions</h2>
              <button className="text-link" onClick={reload}>
                Refresh proposal
              </button>
            </div>
            <p>{action}</p>
            <div className="record-controls">
              {open && !client && (
                <GoLink to={'/proposals/' + p.id + '/quote'} kind={latest && !mineApproved ? 'secondary' : 'primary'}>
                  {latest ? 'Revise quote' : 'Prepare quote'}
                </GoLink>
              )}
              {client && !mineApproved && p.status === 'quoted' && latest && (
                <BudgetDecision
                  actor={actor}
                  p={p}
                  terms={latest}
                  onAgree={() => setConfirm('agree')}
                />
              )}
              {!client && !mineApproved && latest && (p.status === 'quoted' || legacy) && (
                <button className="button primary" onClick={() => setConfirm('agree')}>
                  Agree to terms
                </button>
              )}
              {open && (
                <button
                  className="button secondary"
                  onClick={() => setConfirm('decline')}
                >
                  Close proposal
                </button>
              )}
            </div>
            <div className="info-note">
              <LockKeyhole size={16} />
              <span>
                This workspace records off-chain terms. Funding and holder
                verification require a separate wallet action.
              </span>
            </div>
          </aside>
        </div>
        {(p.status === 'agreed' || legacy) && (
          <Suspense fallback={<Loading />}>
            <BookingHandoff proposal={p} actor={actor} />
          </Suspense>
        )}
        <AgentNegotiation
          key={actor.id + ':' + p.id + ':' + p.revision}
          proposal={p}
          actor={actor}
          reloadProposal={reload}
          panelRef={agentRef}
          conversationRef={conversationRef}
          onSettingsChange={() => refreshAssessment((version) => version + 1)}
        />
        {open && <ProposalAssessment
          key={p.id + ':' + p.revision + ':' + assessmentVersion}
          proposal={p} actor={actor}
          showControls={() => showPanel(agentRef.current)}
          showConversation={() => showPanel(conversationRef.current)}
          showActions={() => actionsRef.current?.focus()}
          refreshProposal={reload}
        />}
        <div className="record-evidence">
          {latest && sharedBrief}
          <section className="record-reading">
            <h2>Required qualification</h2>
            {required ? (
              <>
                <h3>{required.title}</h3>
                <p className="muted">
                  {required.issuer} · Holder verification pending
                </p>
                {required.policyId && (
                  <p className="policy-id">Policy {required.policyId}</p>
                )}
                <a
                  className="text-link"
                  href={required.url}
                  target="_blank"
                  rel="noreferrer"
                >
                  Issuer source ↗
                </a>
              </>
            ) : (
              <p>No qualification selected for this proposal.</p>
            )}
            {p.qualifications.length > 0 && (
              <details className="revision">
                <summary>
                  Qualifications listed when shared · offer revision{' '}
                  {p.offerRevision}
                </summary>
                <ClaimList claims={p.qualifications} />
              </details>
            )}
          </section>
        </div>
        {open && latest && <ProposalEligibility proposalId={p.id} actor={actor} />}
        {p.versions.length > 1 && (
          <section className="record-reading record-history">
            <h2>
              <History size={18} />
              Previous quotes
            </h2>
            {p.versions
              .slice(0, -1)
              .reverse()
              .map((v) => (
                <details key={v.revision} className="revision">
                  <summary>
                    Revision {v.revision} · {ccd(v.priceMicroCcd)} CCD
                  </summary>
                  <TermsBody terms={v} />
                </details>
              ))}
          </section>
        )}
      </article>
      {confirm && (
        <Dialog
          title={
            confirm === 'agree'
              ? 'Agree to these terms?'
              : 'Close this proposal?'
          }
          onClose={() => {
            if (!change.busy) setConfirm(undefined);
          }}
        >
          {confirm === 'agree' && latest ? (
            <>
              <p>
                You are accepting revision {latest.revision} for{' '}
                {ccd(latest.priceMicroCcd)} CCD. No payment will be taken.
              </p>
              <TermsBody terms={latest} />
              <QuoteApprovals terms={latest} />
            </>
          ) : (
            <p>
              Neither party can revise or accept this proposal after closing it.
            </p>
          )}
          {change.error && (
            <ErrorBox retry={reload} label="Refresh proposal and budget">
              {change.error}
            </ErrorBox>
          )}
          <div className="form-actions">
            <button
              className="button secondary"
              disabled={change.busy}
              onClick={() => setConfirm(undefined)}
            >
              Cancel
            </button>
            <button
              className="button primary"
              disabled={change.busy || change.conflict}
              onClick={decide}
            >
              {change.busy
                ? 'Saving…'
                : confirm === 'agree'
                  ? 'Confirm agreement'
                  : 'Confirm closure'}
            </button>
          </div>
        </Dialog>
      )}
    </>
  );
}

export default function ProposalView({
  actor,
  id,
  quote,
}: {
  actor: Actor;
  id: string;
  quote: boolean;
}) {
  const q = useQuery<Proposal>('/proposals/' + id, actor.id);
  if (q.error) return <ErrorBox retry={q.reload}>{q.error}</ErrorBox>;
  if (!q.data) return <Loading />;
  const p = q.data;
  if (
    quote &&
    p.specialistId === actor.id &&
    ['invited', 'quoted'].includes(p.status)
  )
    return <QuoteForm actor={actor} p={p} reload={q.reload} />;
  return <Review actor={actor} p={p} reload={q.reload} />;
}
