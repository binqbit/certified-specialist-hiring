import { ChevronRight } from 'lucide-react';
import type { Actor } from '../accounts/model';
import { useQuery } from '../shared/api';
import { Empty, ErrorBox, Loading } from '../shared/ui';

interface Assignment {
  proposalId: string;
  requestId: string;
}

export function AuditAssignments({ actor }: { actor: Actor }) {
  const q = useQuery<{ items: Assignment[] }>('/work/assignments', actor.id);
  return (
    <section className="listing">
      <div className="section-head">
        <h2>Assigned audit cases</h2>
        <button className="button secondary" onClick={q.reload}>Refresh</button>
      </div>
      {q.error ? <ErrorBox retry={q.reload}>{q.error}</ErrorBox> : !q.data ? <Loading /> :
        q.data.items.length ? (
          <ul className="rows audit-rows">
            {q.data.items.map(({ requestId, proposalId }) => (
              <li key={requestId}>
                <a href={'/proposals/' + proposalId + '/work'}>
                  <div>
                    <strong>Review booking</strong>
                    <small>{requestId}</small>
                  </div>
                  <ChevronRight className="row-arrow" size={17} aria-hidden="true" />
                </a>
              </li>
            ))}
          </ul>
        ) : (
          <Empty title="No assigned audit cases">
            Bookings appear here when this account is assigned to a review.
          </Empty>
        )}
    </section>
  );
}
