import type { Actor } from './api';
import { useQuery } from './api';
import { ErrorBox, Loading } from './ui';

const labels = {
  pending: 'Queued',
  running: 'Processing',
  completed: 'Recorded',
  stale: 'Terms changed · review this proposal again',
  refused: 'Action declined',
};
type Turn = { jobId: string; createdAt: string; status: keyof typeof labels };

export function AgentQueue({
  actor,
  proposalId,
}: {
  actor: Actor;
  proposalId: string;
}) {
  const queue = useQuery<{ items: Turn[] }>(
    '/proposals/' + encodeURIComponent(proposalId) + '/agent/jobs',
    actor.id,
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
        <ul className="agent-receipts">
          {queue.data.items.map((turn) => (
            <li key={turn.jobId}>
              <strong>{labels[turn.status]}</strong>
              <small>{new Date(turn.createdAt).toLocaleString('en')}</small>
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted">No background turns for this proposal yet.</p>
      )}
    </section>
  );
}
