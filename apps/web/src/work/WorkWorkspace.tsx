import { useEffect, useRef, useState } from 'react';
import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import { message, useQuery } from '../shared/api';
import { type Actor } from '../accounts/model';
import { Back, Dialog, ErrorBox, GoLink, Loading } from '../shared/ui';
import { finalized } from '../wallet/transactions';
import { WalletReadError } from '../wallet/WalletReadError';
import { useWalletAttempts, WalletAttempts } from '../wallet/WalletAttempts';
import { CaseActions, Opening } from './Disputes';
import { Settlements } from './Settlements';
import { Changes } from './Amendments';
import { DeliveryActions } from './Delivery';
import { WorkForm } from './forms';
import { Materials, workPath } from './materials';
import { bytes, type Action, type Work, type WorkView } from './model';
import { sign, target, type WorkUpdate } from './transaction';

export function WorkAssignments({ actor }: { actor: Actor }) {
  const q = useQuery<{ items: { proposalId: string; requestId: string }[] }>(
    '/work/assignments',
    actor.id,
  );
  if (q.error) return <ErrorBox retry={q.reload}>{q.error}</ErrorBox>;
  if (!q.data?.items.length) return null;
  return (
    <section className="record-reading">
      <h2>Assigned audit cases</h2>
      <ul>
        {q.data.items.map((item) => (
          <li key={item.requestId}>
            <GoLink to={'/proposals/' + item.proposalId + '/work'}>
              Review booking {item.requestId.slice(0, 12)}
            </GoLink>
          </li>
        ))}
      </ul>
    </section>
  );
}
export function WorkWorkspace({ actor, id }: { actor: Actor; id: string }) {
  const q = useQuery<WorkView>(workPath(id), actor.id);
  return (
    <>
      <Back to="/workspace/proposals">My proposals</Back>
      <header className="page-title">
        <h1>Work and review</h1>
      </header>
      {q.error ? (
        <WalletReadError
          proposal={id}
          actor={actor.id}
          error={q.error}
          code={q.errorStatus}
          reload={q.reload}
        />
      ) : !q.data ? (
        <Loading />
      ) : !q.data.supported ? (
        <p>
          {q.data.reason || 'Work tracking is unavailable for this booking.'}
        </p>
      ) : (
        <WorkBody actor={actor} id={id} w={q.data} reload={q.reload} />
      )}
    </>
  );
}
const phaseText: Record<Work['phase'], string> = {
  AwaitingConfirmation: 'Awaiting booking confirmation',
  Working: 'Work in progress',
  AwaitingAccess: 'Delivery awaiting proof of access',
  Review: 'Client review',
  CorrectionRequested: 'Correction requested',
  Disputed: 'Dispute open',
  Closed: 'Closed',
};
interface Pending extends WorkUpdate {
  hash: string | null;
}
function WorkBody({
  w,
  actor,
  id,
  reload,
}: {
  w: Work;
  actor: Actor;
  id: string;
  reload: () => void;
}) {
  const storageKey =
    'csh:work:v1:' +
    w.genesisHash +
    ':' +
    w.marketplace.index +
    ':' +
    w.marketplace.subindex +
    ':' +
    actor.id +
    ':' +
    w.requestId;
  function stored(): Pending | null {
    const raw = localStorage.getItem(storageKey);
    if (!raw) return null;
    try {
      const item = JSON.parse(raw);
      return item &&
        Object.hasOwn(w.schemas, item.method) &&
        typeof item.parameter === 'string' &&
        typeof item.amount === 'string' &&
        typeof item.receiveName === 'string' &&
        (item.hash === null || typeof item.hash === 'string')
        ? item
        : null;
    } catch {
      return null;
    }
  }
  const [pending, setPending] = useState<Pending | null>(stored);
  useEffect(() => {
    const refresh = (e: StorageEvent) => {
      if (e.key === storageKey || e.key === null) setPending(stored());
    };
    window.addEventListener('storage', refresh);
    return () => window.removeEventListener('storage', refresh);
  }, [storageKey, w.schemas]);
  const [manualHash, setManualHash] = useState(''),
    [action, setAction] = useState<Action | null>(null),
    [error, setError] = useState(''),
    [busy, setBusy] = useState(false);
  const running = useRef(false);
  function persist(value: Pending | null) {
    if (value) localStorage.setItem(storageKey, JSON.stringify(value));
    else localStorage.removeItem(storageKey);
    setPending(value);
  }
  async function execute(task: () => Promise<void>) {
    if (running.current) return;
    running.current = true;
    setBusy(true);
    setError('');
    try {
      await task();
    } catch (cause) {
      setError(message(cause));
    } finally {
      running.current = false;
      setBusy(false);
    }
  }
  async function check(item: Pending) {
    const hash = item.hash || manualHash.trim();
    if (!/^[0-9a-f]{64}$/i.test(hash))
      throw Error('Enter the 64-character transaction hash from Wallet.');
    const success = await finalized(target(w, item.method), actor, hash, {
      ...item,
      walletHash: !!item.hash,
    });
    persist(null);
    if (!success) {
      throw Error(
        'The finalized transaction was rejected. Review the current state before retrying.',
      );
    }
    reload();
  }
  const journal = useWalletAttempts(id, actor.id, w, w.walletAttempts);
  async function send() {
    if (!action || pending || journal.pending) return;
    let attempt: string | undefined;
    const hash = await sign(w, actor, action, async (update) => {
      if (stored())
        throw Error('Check the earlier wallet action before continuing.');
      attempt = await journal.begin(target(w, action.method), update);
      setAction(null);
    });
    if (!attempt) throw Error('The wallet action was not prepared.');
    await journal.attach(attempt, hash);
  }
  const panel = {
    id,
    actor,
    w,
    preview: (a: Action) => {
      setError('');
      setAction(a);
    },
  };
  return (
    <article className="work-record stack">
      <section className="record-reading stack compact">
        <h2>{phaseText[w.phase]}</h2>
        <p>
          Version {w.version} · {formatCCD(w.price)} work price · {w.minutes}{' '}
          minutes · due {new Date(w.deadline).toLocaleString()}.
        </p>
        <p className="policy-id">Agreement {w.agreement}</p>
        {w.phase !== 'Closed' && (
          <p>
            Preparing a file for Wallet uploads it to this private booking. Both
            parties can open it from that point.
          </p>
        )}
        {w.phase === 'Closed' ? (
          <p>
            {{
              Accepted: 'The client accepted the delivery.',
              LateAcceptance:
                'The client accepted the delivery during the silence dispute.',
              Settlement: 'Both parties settled the work.',
              VerdictYes: 'The final verdict upheld the claim.',
              VerdictNo: 'The final verdict dismissed the claim.',
            }[w.outcome!] || 'The work has closed.'}{' '}
            Your credited balance is {formatCCD(w.claimBalance.credited)},
            including {formatCCD(w.claimBalance.withdrawn)} already withdrawn.
          </p>
        ) : (
          <p>
            Held in the contract · Work {formatCCD(w.reserves.work)} · Client
            deposit {formatCCD(w.reserves.buyer)} · Specialist deposit{' '}
            {formatCCD(w.reserves.specialist)}
          </p>
        )}
        {w.correctionReason && (
          <p className="policy-id">
            Correction instructions {w.correctionReason}
          </p>
        )}
        <button className="text-link" onClick={reload} disabled={busy}>
          Refresh finalized state
        </button>
      </section>
      <WalletAttempts journal={journal} reload={reload} signing={busy} />
      {pending && (
        <section className="record-actions stack compact">
          <h2>Check your wallet transaction</h2>
          <p>
            {pending.method} ·{' '}
            {pending.hash ?? 'Wallet did not return a transaction hash.'}
          </p>
          {!pending.hash && (
            <label>
              Transaction hash from Wallet
              <input
                value={manualHash}
                onChange={(e) => setManualHash(e.target.value)}
              />
            </label>
          )}
          <button
            className="button secondary"
            disabled={busy}
            onClick={() => execute(() => check(pending))}
          >
            Check finalized result
          </button>
          {!pending.hash && (
            <button
              className="text-link"
              disabled={busy}
              onClick={() => {
                persist(null);
                setAction(null);
                reload();
              }}
            >
              I checked Wallet and no transaction was submitted
            </button>
          )}
        </section>
      )}
      {error && <ErrorBox>{error}</ErrorBox>}
      <Materials actor={actor} id={id} items={w.materials} />
      {!pending && !journal.pending && (
        <>
          <DeliveryActions {...panel} />
          <Changes {...panel} />
          <CaseActions {...panel} />
          <Settlements {...panel} />
          <Opening {...panel} />
          {BigInt(w.claimable) > 0n && (
            <section className="record-reading">
              <h2>Available to withdraw</h2>
              <p>{formatCCD(w.claimable)} to your signed-in account.</p>
              <WorkForm
                title="Review withdrawal"
                preview={panel.preview}
                prepare={() => ({
                  method: 'withdraw',
                  args: bytes(w.requestId),
                  title: 'Withdraw your balance',
                  details: [
                    ['Available balance', formatCCD(w.claimable)],
                    ['Recipient', actor.id.replace(/^wallet:testnet:/, '')],
                  ],
                })}
              />
            </section>
          )}
        </>
      )}
      {action && (
        <Dialog
          title={action.title}
          onClose={() => {
            if (!busy) setAction(null);
          }}
        >
          <p>Concordium Testnet · Agreement version {w.version}</p>
          <dl className="funding-amounts">
            {action.details.map(([label, value], i) => (
              <div key={label + i}>
                <dt>{label}</dt>
                <dd className="policy-id">{value}</dd>
              </div>
            ))}
            <div>
              <dt>Amount attached</dt>
              <dd>{formatCCD(action.amount ?? '0')}</dd>
            </div>
          </dl>
          <p>Wallet shows the network fee separately.</p>
          {error && <ErrorBox>{error}</ErrorBox>}
          <div className="form-actions">
            <button
              className="button secondary"
              disabled={busy}
              onClick={() => setAction(null)}
            >
              Cancel
            </button>
            <button
              className="button primary"
              disabled={busy}
              onClick={() => execute(send)}
            >
              Confirm in Wallet
            </button>
          </div>
        </Dialog>
      )}
    </article>
  );
}
