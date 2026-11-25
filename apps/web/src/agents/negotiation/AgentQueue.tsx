import { useCallback } from 'react';
import type { Actor } from '../../accounts/model';
import { useQuery } from '../../shared/api';
import { ErrorBox, Loading } from '../../shared/ui';

const labels = {
  pending: 'Queued',
  running: 'Processing',
  completed: 'Recorded',
  stale: 'Terms changed · review this proposal again',
  refused: 'Action declined',
};
const failures: Record<string, string> = {
  modelUnavailable: 'The AI worker is unavailable.',
  modelFailed: 'OpenAI could not complete this turn.',
  modelInvalid: 'The response did not contain a valid negotiation action.',
};
const outcomes: Record<string, string> = {
  quotePublished: 'Published terms',
  ownerReview: 'Your review is needed',
  answerShared: 'Clarification answered',
  questionShared: 'Clarification requested',
  draft: 'Saved privately',
};
type Turn = {
  jobId: string;
  createdAt: string;
  status: keyof typeof labels;
  source: 'model' | 'structured';
  explanation: string | null;
  failure: string | null;
  receipt?: { outcome: string } | null;
};
type Jobs = { items: Turn[] };

export function AgentQueue({
  actor,
  proposalId,
  enabled,
}: {
  actor: Actor;
  proposalId: string;
  enabled: boolean;
}) {
  const pending = useCallback(
    (jobs: Jobs) =>
      enabled ||
      jobs.items.some(
        (turn) => turn.status === 'pending' || turn.status === 'running',
      ),
    [enabled],
  );
  const queue = useQuery<Jobs>(
    '/proposals/' + encodeURIComponent(proposalId) + '/agent/jobs',
    actor.id,
    pending,
  );
  if (queue.error)
    return <ErrorBox retry={queue.reload}>{queue.error}</ErrorBox>;
  if (!queue.data) return <Loading />;
  return (
    <section className="stack compact">
      <div className="section-head">
        <h3>Background turns</h3>
        <button className="text-link" onClick={queue.reload}>
          Refresh turns
        </button>
      </div>
      {queue.data.items.length ? (
        <ul className="agent-receipts" aria-label="Your background turns">
          {queue.data.items.map((turn) => (
            <li key={turn.jobId}>
              <strong>
                {turn.source === 'model' ? 'AI negotiation · ' : ''}
                {(turn.receipt && outcomes[turn.receipt.outcome]) ||
                  labels[turn.status]}
              </strong>
              <small>{new Date(turn.createdAt).toLocaleString('en')}</small>
              {turn.failure ? (
                <p>
                  {failures[turn.failure] ??
                    'This turn could not be completed.'}
                </p>
              ) : (
                turn.explanation && <p>{turn.explanation}</p>
              )}
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted">No background turns for this proposal yet.</p>
      )}
    </section>
  );
}
