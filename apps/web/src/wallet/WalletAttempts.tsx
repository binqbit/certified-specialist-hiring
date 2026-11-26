import { useCallback, useEffect, useRef, useState } from 'react';
import { api, message } from '../shared/api';
import { ErrorBox, Field } from '../shared/ui';
import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import type { DeploymentPin } from './transactions';

export interface WalletCall {
  receiveName: string;
  amount: string;
  parameter: string;
}
export interface WalletAttempt {
  id: string;
  receiveName: string;
  amount: string;
  overtime: { day: number; minutes: number }[] | null;
  status:
    'awaiting' | 'submitted' | 'late' | 'succeeded' | 'rejected' | 'cancelled';
  hash: string | null;
  block: string | null;
  transactionIndex: number | null;
  reason: string | null;
}
const active = (a: WalletAttempt) =>
  a.status === 'awaiting' || a.status === 'submitted' || a.status === 'late';
const initialAttempts: WalletAttempt[] = [];

export function useWalletAttempts(
  proposal: string,
  actor: string,
  pin: DeploymentPin,
  initial: WalletAttempt[] = initialAttempts,
) {
  const path =
    '/proposals/' + encodeURIComponent(proposal) + '/wallet-attempts';
  const [rows, setRows] = useState(initial);
  const [error, setError] = useState('');
  const pending = rows.find(active);
  const prefix = [
    'csh:wallet-hash',
    pin.genesisHash,
    pin.marketplace.index,
    pin.marketplace.subindex,
    pin.marketplaceModule,
    actor,
    proposal,
    '',
  ].join(':');
  const [outboxVersion, retryOutbox] = useState(0);
  const refresh = useCallback(async () => {
    const latest = await api<WalletAttempt[]>(path, {}, actor);
    setRows(latest);
    setError('');
    return latest;
  }, [path, actor]);
  async function change(
    id: string,
    body: { action: 'attach' | 'recover'; hash: string } | { action: 'cancel' },
  ) {
    const updated = await api<WalletAttempt[]>(
      path + '/' + encodeURIComponent(id),
      {
        method: 'POST',
        body: JSON.stringify(body),
      },
      actor,
    );
    setRows(updated);
    setError('');
    return updated;
  }
  async function begin(pin: DeploymentPin, update: WalletCall) {
    const id = crypto.randomUUID();
    try {
      const { created } = await api<{ created: boolean }>(
        path,
        {
          method: 'POST',
          body: JSON.stringify({
            id,
            ...update,
            targetIndex: pin.marketplace.index,
            targetSubindex: pin.marketplace.subindex,
            targetModule: pin.marketplaceModule,
          }),
        },
        actor,
      );
      if (!created)
        throw Error('This wallet action has already been prepared.');
    } catch (e) {
      await refresh().catch(() => {});
      throw e;
    }
    setRows((previous) => [
      {
        id,
        receiveName: update.receiveName,
        amount: update.amount,
        overtime: null,
        status: 'awaiting',
        hash: null,
        block: null,
        transactionIndex: null,
        reason: null,
      },
      ...previous,
    ]);
    return id;
  }
  async function attach(id: string, hash: string) {
    // Keep the hash returned by the extension if the network drops before the
    // server acknowledges it. Recovery always checks the original signed bytes.
    try {
      localStorage.setItem(prefix + id, hash);
      retryOutbox((n) => n + 1);
    } catch {
      /* private browsing */
    }
    await change(id, { action: 'attach', hash });
    try {
      localStorage.removeItem(prefix + id);
    } catch {
      /* private browsing */
    }
  }
  useEffect(() => {
    let stopped = false;
    let timer: number;
    let controller: AbortController | undefined;
    const cached = () => {
      try {
        return Object.keys(localStorage).filter((key) =>
          key.startsWith(prefix),
        );
      } catch {
        return [];
      }
    };
    if (!pending && !cached().length) return;
    async function read() {
      controller = new AbortController();
      try {
        for (const key of cached()) {
          const hash = localStorage.getItem(key);
          if (!hash) continue;
          await api(
            path + '/' + encodeURIComponent(key.slice(prefix.length)),
            {
              method: 'POST',
              body: JSON.stringify({ action: 'attach', hash }),
              signal: controller.signal,
            },
            actor,
          );
          localStorage.removeItem(key);
        }
        const latest = await api<WalletAttempt[]>(
          path,
          { signal: controller.signal },
          actor,
        );
        if (!stopped) {
          setRows(latest);
          setError('');
        }
        if (!latest.some(active) && !cached().length) return;
      } catch (e) {
        if (!stopped) setError(message(e));
      }
      if (!stopped) timer = window.setTimeout(read, 3000);
    }
    timer = window.setTimeout(read, 1000);
    return () => {
      stopped = true;
      window.clearTimeout(timer);
      controller?.abort();
    };
  }, [path, actor, prefix, pending?.id, pending?.status, outboxVersion]);
  return { rows, pending, error, begin, attach, refresh, change };
}

type Journal = ReturnType<typeof useWalletAttempts>;

function Recovery({
  attempt,
  journal,
  signing,
}: {
  attempt: WalletAttempt;
  journal: Journal;
  signing: boolean;
}) {
  const [hash, setHash] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  async function act(f: () => Promise<unknown>) {
    setBusy(true);
    setError('');
    try {
      await f();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      {!attempt.hash && (
        <Field label="Transaction hash from Wallet (if available)">
          <input
            value={hash}
            onChange={(e) => setHash(e.target.value.trim())}
          />
        </Field>
      )}
      <button
        className="button secondary"
        disabled={busy || signing}
        onClick={() =>
          act(async () => {
            if (hash) {
              if (!/^[a-f0-9]{64}$/i.test(hash))
                throw Error(
                  'Enter the 64-character transaction hash from Wallet.',
                );
              await journal.change(attempt.id, { action: 'recover', hash });
            } else await journal.refresh();
          })
        }
      >
        Check finalized result
      </button>
      {attempt.status === 'awaiting' && (
        <button
          className="text-link"
          disabled={busy || signing}
          onClick={() =>
            act(() => journal.change(attempt.id, { action: 'cancel' }))
          }
        >
          I checked Wallet and no transaction was submitted
        </button>
      )}
      {error && <ErrorBox>{error}</ErrorBox>}
    </>
  );
}

export function WalletAttempts({
  journal,
  reload,
  signing,
}: {
  journal: Journal;
  reload: () => void;
  signing: boolean;
}) {
  const lastActive = useRef(
    new Set(journal.rows.filter(active).map((a) => a.id)),
  );
  useEffect(() => {
    const closed = journal.rows.some(
      (a) =>
        lastActive.current.has(a.id) &&
        (a.status === 'succeeded' || a.status === 'rejected'),
    );
    lastActive.current = new Set(journal.rows.filter(active).map((a) => a.id));
    if (closed) reload();
  }, [journal.rows, reload]);
  const history = journal.rows.filter((a) => !active(a));
  const labels = {
    cancelled: 'Marked unsubmitted',
    rejected: 'Rejected',
    succeeded: 'Finalized',
  };
  return (
    <>
      {journal.rows.filter(active).map((a) => (
        <section key={a.id} className="record-actions stack compact">
          <h3>Check your wallet transaction</h3>
          <p>
            {a.receiveName.split('.')[1]} · {formatCCD(a.amount)} attached
          </p>
          {a.overtime && a.overtime.length > 0 && (
            <ul>
              {a.overtime.map((d) => (
                <li key={d.day}>
                  {new Date(d.day * 86400000).toISOString().slice(0, 10)} ·{' '}
                  {d.minutes} minutes
                </li>
              ))}
            </ul>
          )}
          {a.status === 'late' && (
            <p>
              Wallet returned this transaction after the attempt was marked
              unsubmitted.
            </p>
          )}
          {a.reason && <p role="status">{a.reason}</p>}
          {a.hash && <p className="break">Waiting for finality · {a.hash}</p>}
          <Recovery attempt={a} journal={journal} signing={signing} />
        </section>
      ))}
      {journal.error && <ErrorBox>{journal.error}</ErrorBox>}
      {history.length > 0 && (
        <details className="record-reading">
          <summary>
            Recent wallet activity ·{' '}
            {labels[history[0].status as keyof typeof labels]}
          </summary>
          <ul>
            {history.map((a) => (
              <li key={a.id} className="break">
                {a.receiveName.split('.')[1]} ·{' '}
                {labels[a.status as keyof typeof labels]}
                {a.reason && ' · ' + a.reason}
                <br />
                {a.hash}
                {a.status === 'cancelled' && (
                  <details>
                    <summary>Recover a later Wallet submission</summary>
                    <Recovery attempt={a} journal={journal} signing={signing} />
                  </details>
                )}
              </li>
            ))}
          </ul>
        </details>
      )}
    </>
  );
}
