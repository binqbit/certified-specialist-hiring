import { useEffect, useState } from 'react';
import type { FormEvent, ReactNode, RefObject } from 'react';
import {
  ChevronDown,
  LockKeyhole,
  MessagesSquare,
  type LucideIcon,
} from 'lucide-react';
import type { Actor } from '../../accounts/model';
import type { Proposal } from '../../marketplace/model';
import { message, useQuery, useWrite } from '../../shared/api';
import { ccd, dateLabel, duration, micros, today } from '../../shared/format';
import { ErrorBox, Field, Loading, MoneyInput } from '../../shared/ui';
import { AgentDialogue } from './AgentDialogue';
import { SharedConversation } from './SharedConversation';
import type { AgentContext } from './context';
import { AgentQueue } from './AgentQueue';
import { NegotiationModel } from './NegotiationModel';
import './AgentNegotiation.css';

type Settings = AgentContext['settings'];
interface Receipt {
  outcome:
    | 'quotePublished'
    | 'draft'
    | 'ownerReview'
    | 'questionShared'
    | 'answerShared';
  reason: string;
  terms: { priceMicroCcd: number; minutes: number; deadline: string } | null;
  quoteRevision: number | null;
  createdAt: string;
}

const outcomes = {
  quotePublished: 'Quote published',
  draft: 'Private draft',
  ownerReview: 'Review requested',
  questionShared: 'Question shared',
  answerShared: 'Answer shared',
};
const reasons: Record<string, string> = {
  withinMandate: 'Within your limits and permission.',
  clarificationMandateRequired:
    'Permission is required to share clarifications.',
  bookingInfeasible: 'These terms cannot currently be booked.',
  bookingUnverified: 'The booking requirements could not be verified.',
  quoteMandateRequired: 'Your permission is required to publish this quote.',
  outsidePolicy: 'These terms exceed your saved limits.',
  requestedByOwnerAgent: 'Your agent requested a decision.',
};

function timestamp(value: string) {
  return new Date(value).toLocaleString('en', {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
    timeZoneName: 'short',
  });
}

function Activity({ path, actor }: { path: string; actor: Actor }) {
  const history = useQuery<{ items: Receipt[] }>(path + '/intents', actor.id);
  return (
    <section className="stack compact">
      <div className="section-head">
        <h3>Your agent activity</h3>
        <button className="text-link" onClick={history.reload}>
          Refresh activity
        </button>
      </div>
      {history.error ? (
        <ErrorBox retry={history.reload}>{history.error}</ErrorBox>
      ) : !history.data ? (
        <Loading />
      ) : history.data.items.length === 0 ? (
        <p className="muted">No agent activity for this proposal yet.</p>
      ) : (
        <ul className="agent-receipts">
          {history.data.items.map((receipt, index) => (
            <li key={receipt.createdAt + '-' + index}>
              <strong>{outcomes[receipt.outcome]}</strong>
              {receipt.quoteRevision != null && (
                <> · revision {receipt.quoteRevision}</>
              )}
              <small>{timestamp(receipt.createdAt)}</small>
              <p>{reasons[receipt.reason]}</p>
              {receipt.terms && (
                <p>
                  {ccd(receipt.terms.priceMicroCcd)} CCD ·{' '}
                  {duration(receipt.terms.minutes)} · due{' '}
                  {dateLabel(receipt.terms.deadline)} UTC
                </p>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function OwnerControls({
  ctx,
  path,
  actor,
  updated,
  refresh,
}: {
  ctx: AgentContext;
  path: string;
  actor: Actor;
  updated: (message: string) => void;
  refresh: () => void;
}) {
  const s = ctx.settings;
  const change = useWrite(actor);
  const [error, setError] = useState('');
  const [editedLimits, setEditedLimits] = useState(false);
  const [expiry, setExpiry] = useState('');
  const [allowTerms, setAllowTerms] = useState(true);
  const [allowClarify, setAllowClarify] = useState(false);
  const [now, setNow] = useState(Date.now);
  const until = Date.parse(s.expiresAt ?? '');
  const selected = Date.parse(expiry);
  const active = (s.canProposeQuote || s.canClarify) && until > now;
  const open = ctx.status === 'invited' || ctx.status === 'quoted';
  const canEnable =
    !editedLimits &&
    s.policyRevision > 0 &&
    !!s.latestDeadline &&
    s.latestDeadline >= today();

  // Update an open panel when the saved permission or the selected time expires.
  useEffect(() => {
    const clock = Date.now();
    const next = Math.min(...[until, selected].filter((t) => t > now));
    if (!Number.isFinite(next)) return;
    const timer = window.setTimeout(
      () => setNow(Date.now()),
      Math.min(2_147_483_647, Math.max(0, next - clock + 1)),
    );
    return () => window.clearTimeout(timer);
  }, [until, selected, now]);

  async function policy(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError('');
    const form = new FormData(event.currentTarget);
    try {
      const minPriceMicroCcd = micros(String(form.get('minPrice')));
      const maxPriceMicroCcd = micros(String(form.get('maxPrice')));
      if (minPriceMicroCcd > maxPriceMicroCcd)
        throw Error('Maximum price must cover the minimum price.');
      const result = await change.write<Settings>(
        path + '/policy',
        {
          expectedProposalRevision: ctx.revision,
          expectedPolicyRevision: s.policyRevision,
          minPriceMicroCcd,
          maxPriceMicroCcd,
          maxMinutes: Number(form.get('minutes')),
          latestDeadline: form.get('deadline'),
        },
        'PUT',
      );
      if (result) updated('Private quote limits saved.');
    } catch (err) {
      setError(message(err));
    }
  }

  async function mandate(allow: boolean) {
    setError('');
    if (allow && !(selected > Date.now())) {
      setError('Choose a future expiry in your local time.');
      return;
    }
    const result = await change.write<Settings>(
      path + '/mandate',
      {
        expectedProposalRevision: ctx.revision,
        expectedPolicyRevision: s.policyRevision,
        expectedMandateRevision: s.mandateRevision,
        allowProposeQuote: allow && allowTerms,
        allowClarification: allow && allowClarify,
        expiresAt: allow ? new Date(selected).toISOString() : null,
      },
      'PUT',
    );
    if (result)
      updated(
        allow ? 'Agent permission enabled.' : 'Agent permission revoked.',
      );
  }

  if (!open)
    return <p className="muted">Negotiation has ended for this proposal.</p>;
  return (
    <>
      <form
        className="fields"
        onSubmit={policy}
        onChange={() => setEditedLimits(true)}
      >
        <h3>Private quote limits</h3>
        <div className="field-grid">
          <Field label="Minimum fixed price (CCD)">
            <MoneyInput
              name="minPrice"
              value={s.minPriceMicroCcd ?? undefined}
            />
          </Field>
          <Field label="Maximum fixed price (CCD)">
            <MoneyInput
              name="maxPrice"
              value={s.maxPriceMicroCcd ?? undefined}
            />
          </Field>
          <Field label="Maximum effort (minutes)">
            <input
              name="minutes"
              type="number"
              min="1"
              max="2147483647"
              defaultValue={s.maxMinutes ?? ''}
              required
            />
          </Field>
          <Field label="Latest delivery date (UTC)">
            <input
              name="deadline"
              type="date"
              min={today()}
              defaultValue={s.latestDeadline ?? ''}
              required
            />
          </Field>
        </div>
        {active && (
          <p className="muted">
            Saving new limits revokes the current permission.
          </p>
        )}
        <div className="form-actions">
          <button
            className="button secondary"
            disabled={!editedLimits || change.busy || change.conflict}
          >
            Save quote limits
          </button>
        </div>
      </form>
      <section className="stack compact">
        <h3>What your agent may share</h3>
        <p>
          Choose whether your agent may share numeric terms, clarifications, or
          both. Your price and effort limits stay private. Changes to the shared
          scope or acceptance criteria require fresh permission.
        </p>
        {active ? (
          <>
            <p>Enabled until {timestamp(s.expiresAt!)}.</p>
            <p className="muted">
              {[
                s.canProposeQuote && 'Numeric terms',
                s.canClarify && 'Clarification questions and replies',
              ]
                .filter(Boolean)
                .join(' · ')}
            </p>
            <div className="form-actions">
              <button
                className="button secondary"
                disabled={change.busy || change.conflict}
                onClick={() => mandate(false)}
              >
                Revoke permission
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="muted">
              {s.expiresAt && until <= now
                ? 'Permission expired on ' + timestamp(s.expiresAt) + '.'
                : 'Permission is off.'}{' '}
              {!canEnable && 'Save current quote limits to enable it.'}
            </p>
            {canEnable && (
              <form
                className="fields"
                onSubmit={(event) => {
                  event.preventDefault();
                  void mandate(true);
                }}
              >
                <label>
                  <input
                    type="checkbox"
                    checked={allowTerms}
                    onChange={(e) => setAllowTerms(e.target.checked)}
                  />{' '}
                  Propose numeric terms
                </label>
                <label>
                  <input
                    type="checkbox"
                    checked={allowClarify}
                    onChange={(e) => setAllowClarify(e.target.checked)}
                  />{' '}
                  Share clarification questions and replies
                </label>
                <Field label="Permission expires (your local time)">
                  <input
                    required
                    type="datetime-local"
                    value={expiry}
                    onChange={(e) => setExpiry(e.target.value)}
                  />
                </Field>
                <div className="form-actions">
                  <button
                    className="button secondary"
                    disabled={
                      change.busy ||
                      change.conflict ||
                      (!allowTerms && !allowClarify) ||
                      !(selected > Date.now())
                    }
                  >
                    Enable selected permissions
                  </button>
                </div>
              </form>
            )}
          </>
        )}
      </section>
      {(error || change.error) && (
        <ErrorBox
          retry={change.conflict ? refresh : undefined}
          label="Discard edits and reload settings"
        >
          {error || change.error}
        </ErrorBox>
      )}
    </>
  );
}

const hasModelGrant = (ctx: AgentContext) =>
  !!(ctx.modelNegotiation?.enabled || ctx.modelNegotiation?.authorizedModel);

function NegotiationPanel({
  group,
  panelRef,
  icon: Icon,
  label,
  attention,
  children,
}: {
  group: string;
  panelRef: RefObject<HTMLDetailsElement | null>;
  icon: LucideIcon;
  label: string;
  attention: string;
  children: ReactNode;
}) {
  const [visited, setVisited] = useState(false);
  return (
    <details
      name={group}
      ref={panelRef}
      className="agent-negotiation record-history"
      onToggle={(event) => {
        if (event.currentTarget.open) setVisited(true);
      }}
    >
      <summary>
        <Icon size={19} aria-hidden="true" />
        <span>{label}</span>
        {attention && <small>{attention}</small>}
        <ChevronDown
          className="disclosure-arrow"
          size={17}
          aria-hidden="true"
        />
      </summary>
      {visited && children}
    </details>
  );
}

export function AgentNegotiation({
  panelRef,
  conversationRef,
  proposal,
  actor,
  reloadProposal,
  onSettingsChange,
}: {
  conversationRef: RefObject<HTMLDetailsElement | null>;
  panelRef: RefObject<HTMLDetailsElement | null>;
  onSettingsChange: () => void;
  proposal: Proposal;
  actor: Actor;
  reloadProposal: () => void;
}) {
  const path = '/proposals/' + encodeURIComponent(proposal.id) + '/agent';
  const context = useQuery<AgentContext>(
    path + '/context',
    actor.id,
    hasModelGrant,
  );
  // The parent keys this workspace by participant and revision. Keep forms
  // mounted while refreshing that same snapshot so a reply cannot erase
  // unsaved limits in the other panel.
  const [lastSnapshot, setLastSnapshot] = useState<AgentContext>();
  useEffect(() => {
    if (context.data) setLastSnapshot(context.data);
  }, [context.data]);
  const ctx = context.error ? undefined : (context.data ?? lastSnapshot);
  const [settingsReset, setSettingsReset] = useState(0);
  const [activityVersion, setActivityVersion] = useState(0);
  const [notice, setNotice] = useState('');
  const group = 'discussion-' + proposal.id;
  const negotiating =
    proposal.status === 'quoted' || proposal.status === 'invited';
  const stale =
    !ctx ||
    ctx.revision !== proposal.revision ||
    ctx.status !== proposal.status;
  const questions =
    negotiating && ctx && !stale
      ? ctx.shared.clarifications.filter(
          (q) =>
            !q.answer &&
            q.askedBy !== actor.id &&
            q.proposalRevision === ctx.revision,
        ).length
      : 0;
  const reviews =
    negotiating && ctx && !stale
      ? ctx.ownerReviews.filter(
          (review) => review.proposalRevision === ctx.revision,
        ).length
      : 0;
  const feedback = context.error ? (
    <ErrorBox retry={context.reload}>{context.error}</ErrorBox>
  ) : !ctx ? (
    <Loading />
  ) : stale ? (
    <ErrorBox retry={reloadProposal} label="Refresh proposal">
      The proposal changed. Refresh to review the current revision.
    </ErrorBox>
  ) : null;
  function refresh() {
    context.reload();
    setActivityVersion((version) => version + 1);
    onSettingsChange();
  }
  return (
    <>
      <NegotiationPanel
        group={group}
        panelRef={conversationRef}
        icon={MessagesSquare}
        label="Shared proposal conversation"
        attention={
          questions
            ? `${questions} ${questions === 1 ? 'question' : 'questions'} for you`
            : ''
        }
      >
        {feedback}
        {ctx && !stale && (
          <SharedConversation
            actor={actor}
            ctx={ctx}
            path={path}
            refresh={refresh}
            reload={context.reload}
          />
        )}
      </NegotiationPanel>
      <NegotiationPanel
        group={group}
        panelRef={panelRef}
        icon={LockKeyhole}
        label={
          proposal.specialistId === actor.id
            ? 'Private agent settings and activity'
            : 'Private buyer agent settings and activity'
        }
        attention={
          reviews
            ? `${reviews} ${reviews === 1 ? 'decision' : 'decisions'} for you`
            : ''
        }
      >
        <div className="agent-content stack">
          {notice && <p role="status">{notice}</p>}
          {feedback}
          {ctx && !stale && (
            <>
              <AgentDialogue
                actor={actor}
                path={path}
                ctx={ctx}
                refresh={refresh}
              />
              <OwnerControls
                key={[
                  ctx.settings.policyRevision,
                  ctx.settings.mandateRevision,
                  settingsReset,
                ].join(':')}
                ctx={ctx}
                actor={actor}
                path={path}
                refresh={() => {
                  setSettingsReset((n) => n + 1);
                  context.reload();
                }}
                updated={(text) => {
                  setNotice(text);
                  refresh();
                }}
              />
            </>
          )}
          {ctx && (
            <NegotiationModel
              ctx={ctx}
              actor={actor}
              path={path}
              refresh={context.reload}
              stale={stale}
            />
          )}
          {ctx && (
            <AgentQueue
              key={activityVersion}
              actor={actor}
              proposalId={proposal.id}
              enabled={!!ctx.modelNegotiation?.enabled}
            />
          )}
          <Activity key={activityVersion} path={path} actor={actor} />
        </div>
      </NegotiationPanel>
    </>
  );
}
