import { useQuery } from '../shared/api';
import { ErrorBox, Loading } from '../shared/ui';
import type { WalletAttempt } from './WalletAttempts';

const status: Record<WalletAttempt['status'], string> = {
  awaiting: 'Awaiting a transaction hash',
  submitted: 'Submitted, awaiting finality',
  late: 'Submitted after being marked unsubmitted',
  succeeded: 'Finalized',
  rejected: 'Rejected',
  cancelled: 'Marked unsubmitted',
};

function RecordedAttempts({
  proposal,
  actor,
}: {
  proposal: string;
  actor: string;
}) {
  const query = useQuery<WalletAttempt[]>(
    '/proposals/' + encodeURIComponent(proposal) + '/wallet-attempts',
    actor,
  );
  return (
    <section
      className="record-reading stack compact"
      aria-label="Last recorded wallet activity"
    >
      <h3>Last recorded wallet activity</h3>
      {query.error ? (
        <p role="status">The saved wallet activity is also unavailable.</p>
      ) : !query.data ? (
        <Loading />
      ) : query.data.length === 0 ? (
        <p>
          No wallet activity has been recorded for this account and booking.
        </p>
      ) : (
        <ul>
          {query.data.map((entry) => (
            <li className="break" key={entry.id}>
              {entry.receiveName.split('.')[1]} · {status[entry.status]}
              {entry.reason && <> · {entry.reason}</>}
              {entry.hash && <div>Transaction {entry.hash}</div>}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

export function WalletReadError({
  proposal,
  actor,
  error,
  code,
  reload,
}: {
  proposal: string;
  actor: string;
  error: string;
  code?: number;
  reload: () => void;
}) {
  return (
    <>
      <ErrorBox retry={reload}>{error}</ErrorBox>
      {actor.startsWith('wallet:testnet:') &&
        code !== undefined &&
        code >= 500 &&
        code < 600 && <RecordedAttempts proposal={proposal} actor={actor} />}
    </>
  );
}
