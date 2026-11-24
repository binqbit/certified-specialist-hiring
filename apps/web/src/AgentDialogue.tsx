import { useState } from 'react';
import {
  MessageCircleQuestion,
  ReceiptText,
  Target,
  Clock,
  ListChecks,
  ClipboardCheck,
  BadgeCheck,
} from 'lucide-react';
import { ChoiceField } from './ChoiceField';
import type { FormEvent } from 'react';
import type { Actor, Proposal } from './api';
import { message, useWrite } from './api';
import {
  ccd,
  dateLabel,
  duration,
  ErrorBox,
  Field,
  micros,
  MoneyInput,
  today,
} from './ui';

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
interface OwnerReview {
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
  answer: 'confirmed' | 'needsRevision' | null;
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
const topics = {
  scope: 'Is the shared scope complete?',
  acceptanceCriteria: 'Are the acceptance criteria complete?',
  deadline: 'Is the proposed deadline suitable?',
  effort: 'Is the estimated effort suitable?',
  qualification: 'Is the selected qualification appropriate?',
};
const reviewReasons = {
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

type Props = {
  actor: Actor;
  path: string;
  ctx: AgentContext;
  refresh: () => void;
};

function TurnForm({
  actor,
  path,
  ctx,
  refresh,
  review,
}: Props & { review?: OwnerReview }) {
  const action = useWrite(actor);
  const [kind, setKind] = useState<'terms' | 'clarify'>(
    ctx.role === 'client' && ctx.status !== 'quoted' ? 'clarify' : 'terms',
  );
  const [topic, setTopic] = useState('scope');
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const stale =
    review &&
    (review.proposalRevision !== ctx.revision ||
      !['quoted', 'invited'].includes(ctx.status));
  const latest = review?.terms ?? ctx.shared.quotes.at(-1);
  const expected = {
    expectedProposalRevision: ctx.revision,
    expectedPolicyRevision: ctx.settings.policyRevision,
    expectedMandateRevision: ctx.settings.mandateRevision,
  };
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError('');
    setNotice('');
    const data = new FormData(event.currentTarget);
    try {
      const intent =
        kind === 'clarify'
          ? { ...expected, kind: 'askClarification', topic }
          : {
              ...expected,
              kind:
                ctx.role === 'client' ? 'proposeCounteroffer' : 'proposeQuote',
              priceMicroCcd: micros(String(data.get('price'))),
              minutes: Number(data.get('minutes')),
              deadline: data.get('deadline'),
            };
      const result = review
        ? await action.write(path + '/reviews/' + review.id + '/resolve', {
            expectedProposalRevision: ctx.revision,
            resolution: 'resume',
            nextIntent: intent,
          })
        : await action.write(path + '/jobs', intent);
      if (result) {
        setNotice('Turn queued.');
        refresh();
      }
    } catch (cause) {
      setError(message(cause));
    }
  }
  async function dismiss() {
    if (!review) return;
    const result = await action.write(
      path + '/reviews/' + review.id + '/resolve',
      { expectedProposalRevision: ctx.revision, resolution: 'end' },
    );
    if (result) refresh();
  }
  return (
    <section className="stack compact">
      {review && (
        <>
          <h4>{reviewReasons[review.reason]}</h4>
          <p>Quote or invitation revision {review.proposalRevision}.</p>
          {review.terms && (
            <p>
              {ccd(review.terms.priceMicroCcd)} CCD ·{' '}
              {duration(review.terms.minutes)} · due{' '}
              {dateLabel(review.terms.deadline)} UTC
            </p>
          )}
          {stale && (
            <p className="muted">
              The shared terms have changed or the negotiation has closed.
            </p>
          )}
        </>
      )}
      {!stale && (
        <form className="fields" onSubmit={submit}>
          <ChoiceField
            label="Next action"
            value={kind}
            onChange={(v) => setKind(v as typeof kind)}
            options={[
              ...(ctx.role === 'specialist' || ctx.status === 'quoted'
                ? [
                    {
                      value: 'terms',
                      label: 'Propose numeric terms',
                      icon: ReceiptText,
                    },
                  ]
                : []),
              {
                value: 'clarify',
                label: 'Ask for clarification',
                icon: MessageCircleQuestion,
              },
            ]}
          />
          {kind === 'clarify' ? (
            <ChoiceField
              label="Shared question"
              value={topic}
              onChange={setTopic}
              options={Object.entries(topics).map(([value, label]) => ({
                value,
                label,
                icon: (
                  {
                    scope: Target,
                    acceptanceCriteria: ListChecks,
                    deadline: Clock,
                    effort: ClipboardCheck,
                    qualification: BadgeCheck,
                  } as const
                )[value as keyof typeof topics],
              }))}
            />
          ) : (
            <div className="field-grid">
              <Field label="Proposed price (CCD)">
                <MoneyInput name="price" value={latest?.priceMicroCcd} />
              </Field>
              <Field label="Proposed effort (minutes)">
                <input
                  type="number"
                  name="minutes"
                  min="1"
                  max="2147483647"
                  required
                  defaultValue={latest?.minutes}
                />
              </Field>
              <Field label="Proposed delivery date (UTC)">
                <input
                  type="date"
                  name="deadline"
                  min={today()}
                  required
                  defaultValue={latest?.deadline ?? ctx.shared.brief.deadline}
                />
              </Field>
            </div>
          )}
          <button
            className="button secondary"
            disabled={action.busy || action.conflict}
          >
            {review ? 'Resume with this action' : 'Queue agent action'}
          </button>
        </form>
      )}
      {review && (
        <button
          className="text-link"
          onClick={dismiss}
          disabled={action.busy || action.conflict}
        >
          End this review
        </button>
      )}
      {(error || action.error) && (
        <ErrorBox retry={action.conflict ? refresh : undefined}>
          {error || action.error}
        </ErrorBox>
      )}
      {notice && <p role="status">{notice}</p>}
    </section>
  );
}

export function AgentDialogue(props: Props) {
  const { ctx, actor, path, refresh } = props;
  const reply = useWrite(actor);
  const open = ctx.status === 'quoted' || ctx.status === 'invited';
  async function answer(id: string, answer: 'confirmed' | 'needsRevision') {
    const result = await reply.write(path + '/intents', {
      kind: 'answerClarification',
      clarificationId: id,
      answer,
      expectedProposalRevision: ctx.revision,
      expectedPolicyRevision: ctx.settings.policyRevision,
      expectedMandateRevision: ctx.settings.mandateRevision,
    });
    if (result) refresh();
  }
  return (
    <>
      {ctx.ownerReviews.length > 0 && (
        <section className="stack compact">
          <h3>Decisions for you</h3>
          {ctx.ownerReviews.map((review) => (
            <TurnForm key={review.id} {...props} review={review} />
          ))}
        </section>
      )}
      {ctx.shared.clarifications.length > 0 && (
        <section className="stack compact">
          <h3>Shared clarifications</h3>
          {ctx.shared.clarifications.map((q) => (
            <div key={q.id}>
              <strong>{topics[q.topic]}</strong>
              <p className="muted">
                Revision {q.proposalRevision} ·{' '}
                {q.answer === 'confirmed'
                  ? 'Confirmed'
                  : q.answer === 'needsRevision'
                    ? 'Revision requested'
                    : q.proposalRevision !== ctx.revision
                      ? 'Superseded'
                      : 'Awaiting reply'}
              </p>
              {!q.answer &&
                q.askedBy !== actor.id &&
                q.proposalRevision === ctx.revision &&
                open &&
                (ctx.settings.canClarify ? (
                  <div className="form-actions">
                    <button
                      className="button secondary"
                      disabled={reply.busy}
                      onClick={() => answer(q.id, 'confirmed')}
                    >
                      Reply: confirmed
                    </button>
                    <button
                      className="text-link"
                      disabled={reply.busy}
                      onClick={() => answer(q.id, 'needsRevision')}
                    >
                      Request a revision
                    </button>
                  </div>
                ) : (
                  <p>
                    Enable clarification permission to reply through your agent.
                  </p>
                ))}
            </div>
          ))}
          {reply.error && <ErrorBox retry={refresh}>{reply.error}</ErrorBox>}
        </section>
      )}
      {open && (
        <details className="revision">
          <summary>Prepare an agent action</summary>
          <TurnForm {...props} />
        </details>
      )}
    </>
  );
}
