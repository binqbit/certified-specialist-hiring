import { ListDirectory } from '../registry/ListDirectory';
import { useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { api, message, useQuery } from '../shared/api';
import type { Actor } from '../accounts/model';
import { ErrorBox, Field, Fields, Loading } from '../shared/ui';
import type { DeploymentPin } from '../wallet/transactions';

interface ChainOffer {
  revision: string;
  enabled: boolean;
  publisher: string;
  listId: string;
  listRevision: string;
}
interface Capacity {
  startsAt: number;
  endsAt: number;
  freeMinutes: number;
  reservedMinutes: string;
}
interface Setup extends DeploymentPin {
  mode: 'testnet';
  day: string;
  offer: ChainOffer | null;
  capacity: Capacity | null;
}
type Change =
  | { action: 'offer'; offer: ChainOffer; listName: string; members: string[] }
  | { action: 'availability'; day: string; capacity: Capacity };
interface Preview {
  schema: string;
  parameter: string;
  change: Change;
  body: string;
}
interface Pending {
  hash: string;
  change: Change;
}

function localDate() {
  const now = new Date();
  return [
    now.getFullYear(),
    String(now.getMonth() + 1).padStart(2, '0'),
    String(now.getDate()).padStart(2, '0'),
  ].join('-');
}
function dayBounds(day: string) {
  const [year, month, date] = day.split('-').map(Number);
  return {
    startsAt: new Date(year, month - 1, date).valueOf(),
    endsAt: new Date(year, month - 1, date + 1).valueOf(),
  };
}
function sameOffer(a: ChainOffer | null, b: ChainOffer) {
  return (
    a?.revision === b.revision &&
    a.enabled === b.enabled &&
    a.publisher === b.publisher &&
    a.listId === b.listId &&
    a.listRevision === b.listRevision
  );
}
function pendingKey(actor: Actor, s: Setup) {
  return [
    'csh-specialist-update',
    actor.id,
    s.genesisHash,
    s.marketplace.index,
    s.marketplace.subindex,
    s.marketplaceModule,
  ].join('/');
}
function stored(key: string): Pending | null {
  try {
    const p = JSON.parse(sessionStorage.getItem(key) || 'null');
    return p &&
      /^[a-f0-9]{64}$/i.test(p.hash) &&
      ['offer', 'availability'].includes(p.change?.action)
      ? p
      : null;
  } catch {
    return null;
  }
}
function remember(key: string, item: Pending | null) {
  // Keep tracking in memory when a browser blocks session storage.
  try {
    if (item) sessionStorage.setItem(key, JSON.stringify(item));
    else sessionStorage.removeItem(key);
  } catch {
    /* the pending hash remains visible in the workspace */
  }
}

async function prepare(
  actor: Actor,
  action: Change['action'],
  body: string,
): Promise<Preview> {
  const route = '/specialist/setup/' + action;
  const req = { method: 'POST', body };
  if (action === 'offer') {
    const p = await api<{
      schema: string;
      parameter: string;
      review: { offer: ChainOffer; listName: string; members: string[] };
    }>(route, req, actor.id);
    const { offer, listName, members } = p.review;
    return { ...p, body, change: { action, offer, listName, members } };
  }
  const p = await api<{
    schema: string;
    parameter: string;
    review: Capacity & { day: string };
  }>(route, req, actor.id);
  return {
    ...p,
    body,
    change: { action, day: p.review.day, capacity: p.review },
  };
}

async function verifyParameter(p: Preview) {
  const Parameter = await import('@concordium/web-sdk/types/Parameter');
  const data = Parameter.parseWithSchemaTypeBase64(
    Parameter.fromHexString(p.parameter),
    p.schema,
  );
  if (p.change.action === 'offer') {
    const a = data as {
      enabled: boolean;
      revision: bigint;
      trusted_list: {
        revision: bigint;
        key: { publisher: string; id: bigint };
      };
    };
    const o = p.change.offer;
    if (
      a.enabled === o.enabled &&
      String(a.revision) === o.revision &&
      a.trusted_list.key.publisher === o.publisher &&
      String(a.trusted_list.key.id) === o.listId &&
      String(a.trusted_list.revision) === o.listRevision
    )
      return;
  } else {
    const d = data as {
      day: bigint;
      starts_at: string;
      ends_at: string;
      free_minutes: bigint;
    };
    if (
      Number(d.day) === Date.parse(p.change.day + 'T00:00:00Z') / 86400000 &&
      Date.parse(d.starts_at) === p.change.capacity.startsAt &&
      Date.parse(d.ends_at) === p.change.capacity.endsAt &&
      Number(d.free_minutes) === p.change.capacity.freeMinutes
    )
      return;
  }
  throw Error(
    'The wallet parameters differ from the reviewed settings. Refresh and try again.',
  );
}

function Summary({ change }: { change: Change }) {
  if (change.action === 'availability')
    return (
      <div className="stack compact">
        <strong>
          {change.day} · {change.capacity.freeMinutes} free minutes
        </strong>
        <p>
          {change.capacity.reservedMinutes} minutes already reserved. Civil day
          from {new Date(change.capacity.startsAt).toISOString()} to{' '}
          {new Date(change.capacity.endsAt).toISOString()}.
        </p>
      </div>
    );
  const o = change.offer;
  return (
    <div className="stack compact">
      <strong>
        Offer revision {o.revision} ·{' '}
        {o.enabled ? 'Accepting bookings' : 'Paused'}
      </strong>
      <p>
        Trusted list “{change.listName}” · ID {o.listId} · revision{' '}
        {o.listRevision}
      </p>
      <p className="prose">Publisher · {o.publisher}</p>
      <details>
        <summary>{change.members.length} list members</summary>
        <ul>
          {change.members.map((member) => (
            <li key={member}>{member}</li>
          ))}
        </ul>
      </details>
    </div>
  );
}

export function SpecialistSetup({ actor }: { actor: Actor }) {
  return (
    <section className="specialist-setup stack">
      <h2>On-chain booking settings</h2>
      {actor.id.startsWith('wallet:testnet:') ? (
        <WalletSetup key={actor.id} actor={actor} />
      ) : (
        <p>
          This workspace uses local offers. The Testnet workspace lets
          specialists publish trusted auditor list references and daily
          availability with their wallet.
        </p>
      )}
    </section>
  );
}

function WalletSetup({ actor }: { actor: Actor }) {
  const [day, setDay] = useState(localDate);
  const query = useQuery<Setup>(
    '/specialist/setup?day=' + encodeURIComponent(day),
    actor.id,
  );
  const [preview, setPreview] = useState<Preview | null>(null);
  const [edited, setEdited] = useState<{
    revision: string | null;
    publisher: string;
    listId: string;
    listRevision: string;
    enabled: boolean;
  }>();
  const [minutes, setMinutes] = useState<{ day: string; value: string }>();
  const [pending, setPending] = useState<Pending | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const s = query.data;
  const key = s ? pendingKey(actor, s) : '';
  const offerRevision = s?.offer?.revision ?? null;
  const fields =
    edited && edited.revision === offerRevision
      ? edited
      : {
          revision: offerRevision,
          publisher: s?.offer?.publisher || '',
          listId: s?.offer?.listId || '',
          listRevision: s?.offer?.listRevision || '',
          enabled: s?.offer?.enabled ?? true,
        };
  const tracked = pending || (key ? stored(key) : null);
  async function run(f: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      await f();
    } catch (e) {
      setError(message(e));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }
  async function review(
    e: FormEvent<HTMLFormElement>,
    action: Change['action'],
  ) {
    e.preventDefault();
    if (!s) return;
    const f = new FormData(e.currentTarget);
    const bounds = s.capacity || dayBounds(day);
    const body = JSON.stringify(
      action === 'offer'
        ? {
            enabled: f.get('enabled') === 'on',
            publisher: String(f.get('publisher')).trim(),
            listId: String(f.get('listId')).trim(),
            listRevision: String(f.get('listRevision')).trim() || null,
            expectedRevision: s.offer?.revision || '0',
          }
        : {
            day,
            startsAt: bounds.startsAt,
            endsAt: bounds.endsAt,
            freeMinutes: Number(f.get('minutes')),
            expectedFreeMinutes: s.capacity?.freeMinutes ?? null,
            expectedReservedMinutes: s.capacity?.reservedMinutes ?? null,
          },
    );
    await run(async () => {
      const p = await prepare(actor, action, body);
      await verifyParameter(p);
      setPreview(p);
    });
  }
  async function receipt(state: Setup, item: Pending) {
    const { finalized } = await import('../wallet/transactions');
    const ok = await finalized(state, actor, item.hash);
    if (!ok) {
      setPending(null);
      remember(pendingKey(actor, state), null);
      throw Error(
        'The transaction finalized with a rejection. Review the current settings before trying again.',
      );
    }
    const relevantDay =
      item.change.action === 'availability' ? item.change.day : state.day;
    const latest = await api<Setup>(
      '/specialist/setup?day=' + encodeURIComponent(relevantDay),
      {},
      actor.id,
    );
    const matches =
      item.change.action === 'offer'
        ? sameOffer(latest.offer, item.change.offer)
        : latest.capacity?.freeMinutes === item.change.capacity.freeMinutes &&
          latest.capacity.startsAt === item.change.capacity.startsAt &&
          latest.capacity.endsAt === item.change.capacity.endsAt;
    setPending(null);
    remember(pendingKey(actor, state), null);
    setPreview(null);
    if (item.change.action === 'availability') setMinutes(undefined);
    else setEdited(undefined);
    setNotice(
      matches
        ? 'Update finalized and verified on-chain.'
        : 'Transaction finalized. The current on-chain settings have changed since the update.',
    );
    query.reload();
  }
  async function sign() {
    if (!preview || !s) return;
    await run(async () => {
      const next = await prepare(actor, preview.change.action, preview.body);
      if (
        next.schema !== preview.schema ||
        next.parameter !== preview.parameter
      ) {
        setPreview(null);
        throw Error(
          'The prepared settings changed. Review the latest details.',
        );
      }
      await verifyParameter(next);
      const { walletUpdate } = await import('./transaction');
      const hash = await walletUpdate(
        s,
        actor,
        preview.change.action === 'offer' ? 'setOffer' : 'setDayAvailability',
        next.schema,
        next.parameter,
      );
      const item = { hash, change: preview.change };
      setPending(item);
      setPreview(null);
      remember(key, item);
      await receipt(s, item);
    });
  }
  if (query.error)
    return <ErrorBox retry={query.reload}>{query.error}</ErrorBox>;
  if (!s) return <Loading />;
  return (
    <div className="stack">
      {error && (
        <ErrorBox
          label="Refresh settings"
          retry={() => {
            setError('');
            setPreview(null);
            query.reload();
          }}
        >
          {error}
        </ErrorBox>
      )}
      {notice && <p role="status">{notice}</p>}
      {!tracked && !preview && (
        <ListDirectory actor={actor} choose={(list) => setEdited({
          ...fields, publisher: list.publisher, listId: list.id, listRevision: list.revision
        })}/>
      )}
      {tracked ? (
        <div className="stack compact">
          <h3>Submitted transaction</h3>
          <p className="prose">{tracked.hash}</p>
          <button
            className="button secondary fit"
            disabled={busy}
            onClick={() => void run(() => receipt(s, tracked))}
          >
            {busy ? 'Checking finalization…' : 'Check finalization'}
          </button>
        </div>
      ) : preview ? (
        <div className="stack compact">
          <h3>Review update</h3>
          <Summary change={preview.change} />
          <p>Wallet shows the network fee before signing.</p>
          <div className="actions">
            <button
              type="button"
              className="button primary"
              disabled={busy}
              onClick={sign}
            >
              {busy ? 'Waiting for wallet…' : 'Approve update in Wallet'}
            </button>
            <button
              type="button"
              className="button secondary"
              disabled={busy}
              onClick={() => setPreview(null)}
            >
              Back to settings
            </button>
          </div>
        </div>
      ) : (
        <div className="setup-forms">
          <form
            className="stack compact"
            onSubmit={(e) => void review(e, 'offer')}
            key={s.offer?.revision || 'new'}
          >
            <h3>Trusted auditors</h3>
            <p>
              {s.offer
                ? 'Current revision ' +
                  s.offer.revision +
                  ' · ' +
                  (s.offer.enabled ? 'Accepting bookings' : 'Paused')
                : 'Publish an on-chain offer to accept funded bookings.'}
            </p>
            <Field label="List publisher">
              <input
                name="publisher"
                required
                value={fields.publisher}
                onChange={(e) =>
                  setEdited({ ...fields, publisher: e.target.value })
                }
                placeholder="Concordium account address"
              />
            </Field>
            <Fields>
              <Field label="Published list ID">
                <input
                  name="listId"
                  inputMode="numeric"
                  pattern="[0-9]+"
                  required
                  value={fields.listId}
                  onChange={(e) =>
                    setEdited({ ...fields, listId: e.target.value })
                  }
                />
              </Field>
              <Field
                label="List revision"
                help="Leave empty to review the latest published revision."
              >
                <input
                  name="listRevision"
                  inputMode="numeric"
                  pattern="[0-9]+"
                  value={fields.listRevision}
                  onChange={(e) =>
                    setEdited({ ...fields, listRevision: e.target.value })
                  }
                />
              </Field>
            </Fields>
            <label>
              <input
                type="checkbox"
                name="enabled"
                checked={fields.enabled}
                onChange={(e) =>
                  setEdited({ ...fields, enabled: e.target.checked })
                }
              />{' '}
              Accept new bookings
            </label>
            <button className="button secondary fit" disabled={busy}>
              Review offer update
            </button>
          </form>
          <form
            className="stack compact"
            onSubmit={(e) => void review(e, 'availability')}
            key={day + String(s.capacity?.freeMinutes)}
          >
            <h3>Daily availability</h3>
            <Fields>
              <Field label="Civil date">
                <input
                  type="date"
                  required
                  disabled={busy}
                  value={day}
                  onChange={(e) => {
                    if (e.target.value) {
                      setDay(e.target.value);
                      setNotice('');
                      setError('');
                    }
                  }}
                />
              </Field>
              <Field label="Free minutes">
                <input
                  type="number"
                  required
                  name="minutes"
                  min="0"
                  max="4294967295"
                  step="1"
                  value={
                    minutes?.day === day
                      ? minutes.value
                      : (s.capacity?.freeMinutes ?? '')
                  }
                  onChange={(e) => setMinutes({ day, value: e.target.value })}
                />
              </Field>
            </Fields>
            <p>
              {s.capacity
                ? s.capacity.reservedMinutes +
                  ' minutes reserved. The published day boundaries remain fixed.'
                : 'No minutes published. New day boundaries use ' +
                  Intl.DateTimeFormat().resolvedOptions().timeZone +
                  '.'}
            </p>
            <button className="button secondary fit" disabled={busy}>
              Review availability
            </button>
          </form>
        </div>
      )}
    </div>
  );
}
