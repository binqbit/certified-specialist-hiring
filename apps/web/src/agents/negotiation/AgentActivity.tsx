import type { Actor } from '../../accounts/model';
import { useQuery } from '../../shared/api';
import { ccd, dateLabel, duration, timestamp } from '../../shared/format';
import { ErrorBox, Loading } from '../../shared/ui';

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

export function AgentActivity({ path, actor }: { path: string; actor: Actor }) {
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
