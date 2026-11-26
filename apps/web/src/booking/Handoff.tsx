import { lazy, Suspense } from 'react';
import { useQuery } from '../shared/api';
import type { Actor } from '../accounts/model';
import type { Proposal } from '../marketplace/model';
import { Loading } from '../shared/ui';
import { WalletReadError } from '../wallet/WalletReadError';
import type { Booking } from './model';

const WalletBooking = lazy(() => import('./WalletBooking'));
export function BookingHandoff({
  proposal,
  actor,
}: {
  proposal: Proposal;
  actor: Actor;
}) {
  const q = useQuery<Booking | { mode: 'local' }>(
    '/proposals/' + proposal.id + '/booking',
    actor.id,
  );
  return (
    <section className="panel handoff-section">
      <h2>Booking</h2>
      {q.error ? (
        <WalletReadError
          proposal={proposal.id}
          actor={actor.id}
          error={q.error}
          code={q.errorStatus}
          reload={q.reload}
        />
      ) : !q.data ? (
        <Loading />
      ) : q.data.mode === 'local' ? (
        <p>
          Terms agreed in the local workspace. Funds and specialist hours are
          only reserved when the parties submit and confirm a booking with their
          Testnet wallets.
        </p>
      ) : (
        <Suspense fallback={<Loading />}>
          <WalletBooking
            s={q.data}
            p={proposal}
            actor={actor}
            reload={q.reload}
          />
        </Suspense>
      )}
    </section>
  );
}
