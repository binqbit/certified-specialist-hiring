import { publish, target, type Pending } from './transaction';
import { useEffect, useRef, useState } from 'react';
import type { Actor } from '../accounts/model';
import { message, useQuery } from '../shared/api';
import { ErrorBox, Field, Loading } from '../shared/ui';
import { finalized } from '../wallet/transactions';
import { AuditorSettings, ListSettings } from './Auditors';
import { PortfolioSettings, ProgrammeSettings } from './Qualifications';
import { inspectList, type Action, type RegistryAccount } from './model';

export default function RegistryWorkspace({ actor }: { actor: Actor }) {
  const query = useQuery<RegistryAccount>('/registry/account', actor.id);
  const [result, setResult] = useState('');
  if (query.error)
    return <ErrorBox retry={query.reload}>{query.error}</ErrorBox>;
  return (
    <section className="listing stack">
      <h2>Public registry settings</h2>
      <p>
        Publications use your signed-in Testnet wallet. Review the network fee
        in Wallet before signing.
      </p>
      {result && (
        <p className="notice" role="status">
          {result}
        </p>
      )}
      {query.data ? (
        <Publications
          key={[
            actor.id,
            query.data.genesisHash,
            query.data.marketplace.index,
            query.data.marketplace.subindex,
            query.data.marketplaceModule,
          ].join('/')}
          account={query.data}
          actor={actor}
          onFinal={(text) => {
            setResult(text);
            query.reload();
          }}
        />
      ) : (
        <Loading />
      )}
    </section>
  );
}
function readPending(key: string): Pending | null {
  try {
    return JSON.parse(localStorage.getItem(key) || 'null');
  } catch {
    return null;
  }
}

function Publications({
  actor,
  account,
  onFinal,
}: {
  actor: Actor;
  account: RegistryAccount;
  onFinal: (text: string) => void;
}) {
  const forms = [
    ['Auditor terms', AuditorSettings],
    ['Auditor lists', ListSettings],
    ['My qualification portfolio', PortfolioSettings],
    ['Publish a certification programme', ProgrammeSettings],
  ] as const;
  const storageKey = [
    'csh:registry',
    actor.id,
    account.genesisHash,
    account.marketplace.index,
    account.marketplace.subindex,
    account.marketplaceModule,
  ].join('/');
  const [pending, setPending] = useState(() => readPending(storageKey));
  const [manualHash, setManualHash] = useState('');
  const [checkedWallet, setCheckedWallet] = useState(false);
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    const sync = (event: StorageEvent) => {
      if (event.key === storageKey) {
        setPending(readPending(storageKey));
        setCheckedWallet(false);
        setManualHash('');
      }
    };
    window.addEventListener('storage', sync);
    return () => {
      mounted.current = false;
      window.removeEventListener('storage', sync);
    };
  }, [storageKey]);
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const [error, setError] = useState('');
  function save(item: Pending) {
    const current = readPending(storageKey);
    if (current && current.attemptId !== item.attemptId) {
      throw Error(
        'Another publication is pending. Check its status and the transaction history in Wallet.',
      );
    }
    localStorage.setItem(storageKey, JSON.stringify(item));
    setPending(item);
  }
  function clear(item: Pending) {
    if (readPending(storageKey)?.attemptId === item.attemptId)
      localStorage.removeItem(storageKey);
    setPending(readPending(storageKey));
  }
  async function check(item: Pending) {
    const hash = item.hash || manualHash.trim();
    if (!/^[a-fA-F0-9]{64}$/.test(hash))
      throw Error('Enter the complete transaction hash from Wallet.');

    const [pin, contract] = target(account, item.method);
    const ok = await finalized(pin, actor, hash, {
      receiveName: contract + '.' + item.method,
      parameter: item.parameter,
      amount: '0',
      walletHash: !!item.hash,
    });
    if (!ok) {
      clear(item);
      throw Error(
        'The publication was rejected. Refresh the current revision before retrying.',
      );
    }
    if (item.listId !== undefined) {
      const list = await inspectList(
        actor,
        actor.id.replace(/^wallet:testnet:/, ''),
        item.listId,
      );
      if (!list || BigInt(list.revision) < BigInt(item.listRevision!))
        throw Error(
          'Publication finalized. The configured node has not returned the list yet.',
        );
    }
    clear(item);
    if (!mounted.current) return;
    onFinal(
      item.policyId
        ? 'Programme published. Policy ID ' + item.policyId
        : 'Publication finalized in transaction ' + hash,
    );
  }
  async function run(task: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError('');
    try {
      await task();
    } catch (e) {
      setError(message(e));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }
  function submit(make: () => Action) {
    void run(async () => {
      if (localStorage.getItem(storageKey))
        throw Error('Check the previous publication before continuing.');
      const item = await publish(account, actor, make(), (marker) => {
        if (!mounted.current || localStorage.getItem(storageKey))
          throw Error(
            'Wallet account or pending publication changed. Refresh before signing.',
          );
        save(marker);
      });
      save(item);
      await check(item);
    });
  }
  return (
    <div className="stack">
      {pending && (
        <div className="snapshot stack compact">
          <h3>Check publication in Wallet</h3>
          {pending.hash ? (
            <p className="prose">{pending.hash}</p>
          ) : (
            <Field
              label="Transaction hash from Wallet"
              help="If Wallet submitted the publication, use its hash to verify the exact contract call."
            >
              <input
                value={manualHash}
                onChange={(e) => setManualHash(e.target.value)}
              />
            </Field>
          )}
          <button
            className="button secondary fit"
            disabled={busy || !(pending.hash || manualHash.trim())}
            onClick={() => void run(() => check(pending))}
          >
            Check finalization
          </button>
          {!pending.hash && (
            <div className="stack compact">
              <label>
                <input
                  type="checkbox"
                  checked={checkedWallet}
                  onChange={(e) => setCheckedWallet(e.target.checked)}
                />{' '}
                I checked my wallet history and this publication was never
                submitted or was rejected.
              </label>
              <button
                className="button secondary fit"
                disabled={busy || !checkedWallet}
                onClick={() => {
                  clear(pending);
                  setManualHash('');
                  setCheckedWallet(false);
                  setError('');
                }}
              >
                Clear unsigned or rejected publication
              </button>
            </div>
          )}
        </div>
      )}
      {error && <ErrorBox>{error}</ErrorBox>}
      {busy && <p role="status">Checking Wallet and finalization…</p>}
      <fieldset className="stack registry-forms" disabled={busy || !!pending}>
        {forms.map(([label, Form]) => (
          <details key={label}>
            <summary>{label}</summary>
            <Form actor={actor} account={account} publish={submit} />
          </details>
        ))}
      </fieldset>
    </div>
  );
}
