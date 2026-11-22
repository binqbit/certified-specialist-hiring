import { lazy, Suspense } from 'react';
import { useQuery } from '../api';
import type { Actor, Proposal } from '../api';
import { ErrorBox, Loading } from '../ui';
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
        <ErrorBox retry={q.reload}>{q.error}</ErrorBox>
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
