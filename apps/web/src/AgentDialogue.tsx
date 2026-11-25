import { useState } from 'react';
import {
  MessageCircleQuestion,
  FileText,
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
  const questions = questionChoices(
    ctx.role,
    ctx.revision,
    actor.id,
    ctx.shared.clarifications,
  );
  const [chosenTopic, setTopic] = useState('');
  const topic = questions.some((q) => q.value === chosenTopic)
    ? chosenTopic
    : (questions[0]?.value ?? '');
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
              options={questions}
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
            disabled={
              action.busy || action.conflict || (kind === 'clarify' && !topic)
            }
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
  const { ctx } = props;
  const open = ctx.status === 'quoted' || ctx.status === 'invited';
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
      {open && (
        <details className="revision">
          <summary>Prepare an agent action</summary>
          <TurnForm {...props} />
        </details>
      )}
    </>
  );
}
