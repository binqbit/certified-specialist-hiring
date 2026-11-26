import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { UserRound, UsersRound } from 'lucide-react';
import { api, message } from '../shared/api';
import type { Actor } from '../accounts/model';
import type { Proposal } from '../marketplace/model';
import { ChoiceField } from '../shared/ChoiceField';
import { ErrorBox, Field, GoLink } from '../shared/ui';
import {
  formatCCD,
  specialistConfirmation,
  type Overtime,
} from 'qualified-booking-wallet/src/booking.ts';
import { Parameter } from '@concordium/web-sdk/types';
import type { Booking, Prepared, Review } from './model';
import { checkAgreement } from './agreement';
import { confirmFunded, prove, submit } from './transaction';
import { finalized } from '../wallet/transactions';
import {
  useWalletAttempts,
  WalletAttempts,
  type WalletCall,
} from '../wallet/WalletAttempts';
import { ConfirmBooking } from './ConfirmBooking';

function ReviewTerms({ r }: { r: Review }) {
  const money = (label: string, n: string) => (
    <div>
      <dt>{label}</dt>
      <dd>{formatCCD(n)}</dd>
    </div>
  );
  return (
    <div className="stack compact">
      {r.delivery && (
        <section className="stack compact">
          <h3>Delivery and acceptance</h3>
          <p>
            Review within {r.delivery.reviewHours} hours after access is
            recorded. Agreed correction limit: {r.delivery.maxCorrections}.
          </p>
        </section>
      )}
      <dl className="funding-amounts">
        {money('Work price', r.workPrice)}
        {money('Client dispute deposit', r.buyerDeposit)}
        {money('Specialist dispute deposit', r.specialistDeposit)}
        {money('Client funds at submission', r.amount)}
      </dl>
      <p>
        Network fees are shown separately in Wallet. Confirmation reserves{' '}
        {r.minutes} minutes and the specialist deposit.
      </p>
      <p>
        Booking confirmation deadline · {new Date(r.expiresAt).toUTCString()}
        <br />
        Delivery deadline · {new Date(r.deadline).toUTCString()}
      </p>
      <details>
        <summary>Panel, fees and dispute policy</summary>
        <p>
          {r.panel.threshold} of {r.panel.members.length} votes required. First
          round {formatCCD(r.panel.first)}, repeat {formatCCD(r.panel.repeat)},
          fallback {formatCCD(r.panel.fallback.fallback)}.
        </p>
        <ul>
          {r.panel.members.map((m) => (
            <li key={m.account}>
              {m.account} · {formatCCD(m.first)} / {formatCCD(m.repeat)}
            </li>
          ))}
        </ul>
        <p>Fallback · {r.panel.fallback.account}</p>
        <p className="prose">{r.policy}</p>
        <p>
          Response, first round, repeat round, fallback (hours) ·{' '}
          {r.windowsHours.join(' / ')}
        </p>
      </details>
      <details>
        <summary>Request and qualification details</summary>
        <p>Request · {r.requestId}</p>
        <p>Policy ID · {r.policyId}</p>
        <p>Agreement · {r.agreementHash}</p>
        {r.delivery && (
          <p className="break">
            Delivery signing key · {r.delivery.deliveryKey}
          </p>
        )}
      </details>
    </div>
  );
}

function FundingForm({
  s,
  prepare,
  busy,
}: {
  s: Booking;
  prepare: (v: unknown) => Promise<void>;
  busy: boolean;
}) {
  const [error, setError] = useState('');
  const [fallback, setFallback] = useState('');
  const [members, setMembers] = useState<string[]>([]);
  const list = s.list!;
  const minimumVotes = Math.floor(members.length / 2) + 1;
  if (s.workFunding && !s.workFunding.deliveryKey)
    return (
      <p>
        Funding is unavailable until the operator configures the delivery
        signing key.
      </p>
    );
  if (list.members.length < 2)
    return (
      <p>
        The trusted list needs a panel member and a separate fallback who are
        independent of both parties.
      </p>
    );
  async function preview(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    setError('');
    if (!members.length) {
      setError('Select at least one panel member before reviewing funding.');
      e.currentTarget
        .querySelector<HTMLInputElement>('[name="member"]:enabled')
        ?.focus();
      return;
    }
    const amount = (name: string) => {
      const raw = String(f.get(name)).trim();
      if (!/^\d+(\.\d{1,6})?$/.test(raw))
        throw Error(
          'Use a nonnegative CCD amount with at most six decimal places.',
        );
      const [whole, part = ''] = raw.split('.');
      return (
        BigInt(whole) * 1000000n +
        BigInt(part.padEnd(6, '0'))
      ).toString();
    };
    try {
      await prepare({
        members: f.getAll('member'),
        threshold: Number(f.get('threshold')),
        fallback: f.get('fallback'),
        policy: f.get('policy'),
        ...(s.workFunding
          ? {
              delivery: {
                deliveryKey: s.workFunding.deliveryKey,
                reviewHours: Number(f.get('deliveryReviewHours')),
                maxCorrections: Number(f.get('maxCorrections')),
              },
            }
          : {}),
        windowsHours: [
          'Response',
          'First round',
          'Repeat round',
          'Fallback',
        ].map((k) => Number(f.get(k))),
        buyerCompensation: amount('client'),
        specialistCompensation: amount('specialist'),
      });
    } catch (e) {
      setError(message(e));
    }
  }
  return (
    <form className="fields" onSubmit={preview}>
      <p>
        Qualification · {s.qualification?.code} at registry{' '}
        {s.qualification?.registry}
      </p>
      {s.workFunding && (
        <fieldset>
          <legend>Delivery terms</legend>
          <Field label="Client review period (hours after access)">
            <input
              type="number"
              name="deliveryReviewHours"
              min="1"
              max="4294967295"
              required
              defaultValue="72"
            />
          </Field>
          <Field label="Included corrections (0 for none)">
            <input
              type="number"
              name="maxCorrections"
              min="0"
              max="65535"
              required
            />
          </Field>
          <details>
            <summary>Delivery signing key</summary>
            <p className="break">{s.workFunding.deliveryKey}</p>
          </details>
        </fieldset>
      )}
      <fieldset>
        <legend>
          Auditors from {list.name} · revision {list.revision}
        </legend>
        <p>
          Select the panel members. Keep one separate auditor for fallback
          review.
        </p>
        {list.members.map((a) => (
          <label key={a}>
            <input
              type="checkbox"
              name="member"
              value={a}
              checked={members.includes(a)}
              disabled={
                a === fallback ||
                (!members.includes(a) &&
                  members.length >= Math.min(32, list.members.length - 1))
              }
              onChange={(event) =>
                setMembers(
                  event.target.checked
                    ? [...members, a]
                    : members.filter((member) => member !== a),
                )
              }
            />{' '}
            {a}
          </label>
        ))}
      </fieldset>
      <Field
        label="Votes required"
        help={
          members.length
            ? `${members.length} selected. A decision requires ${minimumVotes === members.length ? minimumVotes : minimumVotes + ' to ' + members.length} votes.`
            : 'Select the panel members to see the voting threshold.'
        }
      >
        <input
          required
          type="number"
          name="threshold"
          min={minimumVotes}
          max={members.length || 1}
        />
      </Field>
      <ChoiceField
        name="fallback"
        label="Fallback auditor"
        required
        value={fallback}
        onChange={setFallback}
        options={[
          { value: '', label: 'Choose a separate reviewer', icon: UsersRound },
          ...list.members
            .filter((account) => !members.includes(account))
            .map((account) => ({
              value: account,
              label: account,
              icon: UserRound,
            })),
        ]}
      />
      <Field
        label="Dispute policy"
        help="Both parties can read the text. Only its commitment enters the contract."
      >
        <textarea required name="policy" maxLength={16000} />
      </Field>
      <fieldset>
        <legend>Review windows in hours</legend>
        <div className="field-grid">
          {['Response', 'First round', 'Repeat round', 'Fallback'].map(
            (label) => (
              <Field label={label} key={label}>
                <input
                  name={label}
                  required
                  type="number"
                  min="1"
                  max="4294967295"
                />
              </Field>
            ),
          )}
        </div>
      </fieldset>
      <div className="field-grid">
        {['client', 'specialist'].map((role) => (
          <Field
            key={role}
            label={'Maximum compensation from ' + role + ' (CCD)'}
          >
            <input name={role} required inputMode="decimal" defaultValue="0" />
          </Field>
        ))}
      </div>
      {error && <ErrorBox>{error}</ErrorBox>}
      <button className="button secondary" disabled={busy}>
        Review funding and fees
      </button>
    </form>
  );
}

type Marker = {
  hash: string | null;
  action: string;
  id: string;
  digest: string;
  confirmation?: {
    amount: string;
    parameter: string;
    days: readonly Overtime[];
  };
};
export default function WalletBooking({
  s,
  p,
  actor,
  reload,
}: {
  s: Booking;
  p: Proposal;
  actor: Actor;
  reload: () => void;
}) {
  const [plan, setPlan] = useState<Prepared>();
  const [proof, setProof] = useState<Awaited<ReturnType<typeof prove>>>();
  const [busy, setBusy] = useState(false),
    [error, setError] = useState(''),
    [notice, setNotice] = useState('');
  const lock = useRef(false),
    active = useRef(true);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  const key = JSON.stringify([
    'csh:booking',
    s.genesisHash,
    s.marketplace.index,
    s.marketplace.subindex,
    p.id,
    actor.id,
  ]);
  const [marker, setMarker] = useState<Marker | undefined>(() => {
    try {
      return JSON.parse(localStorage.getItem(key) || 'null') || undefined;
    } catch {
      return undefined;
    }
  });
  const save = (m: Marker | undefined) => {
    if (m) localStorage.setItem(key, JSON.stringify(m));
    else localStorage.removeItem(key);
    if (active.current) setMarker(m);
  };
  const journal = useWalletAttempts(p.id, actor.id, s, s.walletAttempts);
  const client = p.clientId === actor.id;
  async function act(f: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      await f();
    } catch (e) {
      if (active.current) setError(message(e));
    } finally {
      lock.current = false;
      if (active.current) setBusy(false);
    }
  }
  function checkUpdate(m: Marker, hash: string, walletHash: boolean) {
    const expected = m.confirmation && {
      receiveName: 'marketplace.confirmRequest',
      amount: m.confirmation.amount,
      parameter: m.confirmation.parameter,
      walletHash,
    };
    return finalized(s, actor, hash, expected);
  }
  const [recoveryHash, setRecoveryHash] = useState('');
  async function reconcile(m: Marker, justSubmitted = false) {
    const supplied = m.hash || (m.confirmation && recoveryHash.trim());
    if (supplied && (m.confirmation || justSubmitted)) {
      if (!/^[a-f0-9]{64}$/i.test(supplied))
        throw Error('Enter the transaction hash from Wallet.');
      if (!(await checkUpdate(m, supplied, !!m.hash))) {
        save(undefined);
        throw Error(
          'Wallet transaction rejected. Refresh the booking before trying again.',
        );
      }
    }
    const fresh = await api<Booking>(
      '/proposals/' + p.id + '/booking',
      {},
      actor.id,
    );
    const expected: Record<string, string[]> = {
      fund: ['Pending', 'Confirmed', 'Withdrawn', 'Expired'],
      confirm: ['Confirmed'],
      withdraw: ['Withdrawn'],
      expire: ['Expired'],
    };
    if (
      fresh.requestId === m.id &&
      fresh.request?.termsDigest === m.digest &&
      expected[m.action]?.includes(fresh.request.status)
    ) {
      save(undefined);
      if (active.current) reload();
      return;
    }
    if (
      !m.confirmation &&
      !justSubmitted &&
      m.hash &&
      !(await finalized(s, actor, m.hash))
    ) {
      save(undefined);
      throw Error(
        'Wallet transaction rejected. Refresh the booking before trying again.',
      );
    }
    if (active.current)
      setNotice(
        'The expected change is not visible at the finalized block yet. Check wallet activity and refresh the result.',
      );
  }
  async function send(
    sign: (reserve: (update: WalletCall) => Promise<void>) => Promise<string>,
  ) {
    let id: string | undefined;
    const hash = await sign(async (update) => {
      id = await journal.begin(s, update);
    });
    if (!id) throw Error('The wallet action was not prepared.');
    await journal.attach(id, hash);
  }
  const r = s.request;
  return (
    <div className="stack compact">
      <p>
        Concordium Testnet · Marketplace &lt;{s.marketplace.index},
        {s.marketplace.subindex}&gt;
      </p>
      {r && (
        <>
          <h3>
            {r.status === 'Pending'
              ? 'Funded · awaiting confirmation'
              : r.status}
          </h3>
          <p>
            Held by the contract · work {formatCCD(r.reserves.work)}, client{' '}
            {formatCCD(r.reserves.client)}, specialist{' '}
            {formatCCD(r.reserves.specialist)}.
          </p>
          {s.review && <ReviewTerms r={s.review} />}
          {r.status === 'Confirmed' && s.workAvailable && (
            <GoLink to={'/proposals/' + p.id + '/work'}>
              Open work and review
            </GoLink>
          )}
        </>
      )}
      <WalletAttempts journal={journal} reload={reload} signing={busy} />
      {journal.pending ? null : marker ? (
        <div className="stack compact">
          <p role="status">
            An earlier wallet action needs checking. Request {marker.id}
            {marker.hash && <> · Transaction {marker.hash}</>}
          </p>
          {marker.confirmation && (
            <>
              <p>
                Specialist deposit {formatCCD(marker.confirmation.amount)}.{' '}
                {marker.confirmation.days.length
                  ? 'Dated overtime for this request:'
                  : 'No overtime was requested.'}
              </p>
              {marker.confirmation.days.length > 0 && (
                <ul>
                  {marker.confirmation.days.map((e) => (
                    <li key={e.day}>
                      {new Date(e.day * 86400000).toISOString().slice(0, 10)} ·{' '}
                      {e.minutes} minutes
                    </li>
                  ))}
                </ul>
              )}
              {!marker.hash && (
                <Field label="Transaction hash from Wallet (if available)">
                  <input
                    value={recoveryHash}
                    onChange={(e) => setRecoveryHash(e.target.value)}
                  />
                </Field>
              )}
            </>
          )}
          <button
            className="button secondary"
            disabled={busy}
            onClick={() => act(() => reconcile(marker))}
          >
            Check finalized result
          </button>
          {!marker.hash && (
            <button
              className="button secondary"
              disabled={busy}
              onClick={() => {
                save(undefined);
                reload();
              }}
            >
              I checked Wallet activity · review again
            </button>
          )}
        </div>
      ) : !r ? (
        p.status === 'legacyReview' ? (
          <p>New funding requires both owners’ approval.</p>
        ) : client ? (
          <>
            {' '}
            {plan && (
              <>
                <ReviewTerms r={plan.review} />
                <div className="form-actions">
                  <button
                    className="button secondary"
                    disabled={busy}
                    onClick={() => setPlan(undefined)}
                  >
                    Edit selection
                  </button>
                  <button
                    className="button primary"
                    disabled={busy}
                    onClick={() =>
                      act(() =>
                        send((reserve) =>
                          submit(
                            s,
                            actor,
                            plan.method ?? 'submitAuditableRequest',
                            plan,
                            reserve,
                          ),
                        ),
                      )
                    }
                  >
                    Fund request in Wallet
                  </button>
                </div>
              </>
            )}{' '}
            <div hidden={!!plan}>
              <FundingForm
                s={s}
                busy={busy}
                prepare={(v) =>
                  act(async () => {
                    const prepared = await api<Prepared>(
                      '/proposals/' + p.id + '/booking/prepare',
                      { method: 'POST', body: JSON.stringify(v) },
                      actor.id,
                    );
                    await checkAgreement(p, prepared.review);
                    setPlan(prepared);
                  })
                }
              />
            </div>
          </>
        ) : (
          <p>
            The client prepares and funds the request before you confirm it.
          </p>
        )
      ) : (
        r.status === 'Pending' &&
        s.review && (
          <div className="stack compact">
            {Date.now() >= Date.parse(r.expiresAt) ? (
              <button
                className="button secondary"
                disabled={busy}
                onClick={() =>
                  act(() =>
                    send((reserve) =>
                      submit(s, actor, 'expireRequest', undefined, reserve),
                    ),
                  )
                }
              >
                Return expired request funds in Wallet
              </button>
            ) : client ? (
              <button
                className="button secondary"
                disabled={busy}
                onClick={() =>
                  act(() =>
                    send((reserve) =>
                      submit(s, actor, 'withdrawRequest', undefined, reserve),
                    ),
                  )
                }
              >
                Withdraw pending request in Wallet
              </button>
            ) : (
              <ConfirmBooking
                booking={s}
                busy={busy}
                hasProof={!!proof}
                proceed={(days) =>
                  act(async () => {
                    if (proof) {
                      const reviewed = specialistConfirmation(
                        proof.challenge,
                        proof.auth,
                        s.confirmSchema,
                        days,
                      );
                      await send((reserve) =>
                        confirmFunded(s, actor, proof, days, () =>
                          reserve({
                            receiveName: 'marketplace.confirmRequest',
                            amount: proof.auth.specialistDeposit,
                            parameter: Parameter.toHexString(
                              reviewed.parameter,
                            ),
                          }),
                        ),
                      );
                    } else {
                      setProof(await prove(s, p, actor));
                    }
                  })
                }
              />
            )}
          </div>
        )
      )}
      {notice && <p role="status">{notice}</p>}
      {error && <ErrorBox>{error}</ErrorBox>}
      <button className="button text" disabled={busy} onClick={reload}>
        Refresh finalized state
      </button>
    </div>
  );
}
