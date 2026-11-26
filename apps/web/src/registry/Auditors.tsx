import { AccountAddress } from '@concordium/web-sdk/types';
import { useState } from 'react';
import type { FormEvent } from 'react';
import type { Actor } from '../accounts/model';
import { Field, Fields, ErrorBox } from '../shared/ui';
import { message } from '../shared/api';
import { bytes, decimalCcd, money } from '../wallet/values';
import {
  bounded,
  digest,
  inspectList,
  nextRevision,
  unsigned,
  type AuditorList,
  type Publisher,
} from './model';

function canonical(address: string) {
  return AccountAddress.toBase58(
    AccountAddress.getAlias(AccountAddress.fromBase58(address.trim()), 0),
  );
}

export function AuditorSettings({ account, publish }: Publisher) {
  const current = account.auditor;
  return (
    <form
      className="stack compact"
      onSubmit={(e) => {
        e.preventDefault();
        const data = new FormData(e.currentTarget);
        const fee = (name: string) => money(String(data.get(name)));
        publish(() => ({
          method: 'setAuditor',
          args: {
            revision: nextRevision(current?.revision),
            active: data.has('active'),
            terms_hash: bytes(digest(String(data.get('termsHash')))),
            fees: {
              first_round: fee('first'),
              repeat_round: fee('repeat'),
              fallback: fee('fallback'),
            },
          },
        }));
      }}
    >
      <p>
        {current
          ? 'Current terms revision ' + current.revision + '.'
          : 'Register this wallet account as an auditor.'}{' '}
        These are gross rewards for submitted reports. Allow for the network cost
        of submitting each report and withdrawing the reward for a booking.
      </p>
      <Fields>
        {(
          [
            ['first', 'First round', current?.firstRound],
            ['repeat', 'Repeat round', current?.repeatRound],
            ['fallback', 'Fallback arbitrator', current?.fallback],
          ] as const
        ).map(([key, label, value]) => (
          <Field key={key} label={label + ' fee (CCD)'}>
            <input
              required
              inputMode="decimal"
              name={key}
              defaultValue={value === undefined ? '' : decimalCcd(value)}
            />
          </Field>
        ))}
      </Fields>
      <Field
        label="Published terms SHA-256"
        help="Use the hash of the exact terms document shared with clients."
      >
        <input
          required
          name="termsHash"
          pattern="[a-fA-F0-9]{64}"
          defaultValue={current?.termsHash}
        />
      </Field>
      <label>
        <input
          type="checkbox"
          name="active"
          defaultChecked={current?.active ?? true}
        />{' '}
        Available for new panels
      </label>
      <button className="button primary fit">
        {current
          ? 'Update auditor terms in Wallet'
          : 'Register as auditor in Wallet'}
      </button>
    </form>
  );
}

export function ListSettings({ actor, publish }: Publisher) {
  const publisher = actor.id.replace(/^wallet:testnet:/, '');
  const [id, setId] = useState('');
  const [loaded, setLoaded] = useState<{
    id: string;
    list: AuditorList | null;
  }>();
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  async function load(e: FormEvent) {
    e.preventDefault();
    setError('');
    setBusy(true);
    setLoaded(undefined);
    try {
      const key = unsigned(id.trim()).toString();
      const list = await inspectList(actor, publisher, key);
      setId(key);
      setLoaded({ id: key, list });
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }
  const list = loaded?.list;
  return (
    <div className="stack compact">
      <p>
        Publish a named list from your account or open an existing list to
        update its members.
      </p>
      <form className="stack compact" onSubmit={load}>
        <Field label="Your list ID">
          <input
            required
            pattern="[0-9]+"
            inputMode="numeric"
            value={id}
            disabled={busy}
            onChange={(e) => {
              setId(e.target.value);
              setLoaded(undefined);
            }}
          />
        </Field>
        <button className="button secondary fit" disabled={busy}>
          {busy ? 'Checking list…' : 'Open list ID'}
        </button>
      </form>
      {error && <ErrorBox>{error}</ErrorBox>}
      {loaded && (
        <form
          key={loaded.id + ':' + (list?.revision || '0')}
          className="stack compact"
          onSubmit={(e) => {
            e.preventDefault();
            const data = new FormData(e.currentTarget);
            publish(() => {
              const members = String(data.get('members'))
                .trim()
                .split(/[,\s]+/)
                .map(canonical);
              if (
                members.length > 128 ||
                new Set(members).size !== members.length
              )
                throw Error(
                  'Enter up to 128 distinct registered auditor accounts.',
                );
              const revision = nextRevision(list?.revision);
              return {
                method: 'publishList',
                listId: loaded.id,
                listRevision: revision.toString(),
                args: {
                  id: unsigned(loaded.id),
                  revision,
                  name: bounded(String(data.get('name')), 80, 'List name'),
                  members,
                },
              };
            });
          }}
        >
          <p>
            {list ? 'Editing revision ' + list.revision : 'New list'} · ID{' '}
            {loaded.id}
          </p>
          <Field label="List name">
            <input
              required
              name="name"
              defaultValue={list?.name}
              maxLength={80}
            />
          </Field>
          <Field
            label="Registered auditor addresses"
            help="Enter one Concordium account per line. Each member must have registered their terms."
          >
            <textarea
              required
              name="members"
              rows={4}
              defaultValue={list?.members.join('\n')}
            />
          </Field>
          <button className="button primary fit">Publish list in Wallet</button>
        </form>
      )}
    </div>
  );
}
