import { DateField } from '../../shared/DateField';
import { NumberInput } from '../../shared/NumberInput';
import { useEffect, useState } from 'react';
import type { FormEvent } from 'react';
import type { Actor } from '../../accounts/model';
import { message, useWrite } from '../../shared/api';
import { micros, timestamp, today } from '../../shared/format';
import { ErrorBox, Field, MoneyInput } from '../../shared/ui';
import type { AgentContext } from './context';

type Settings = AgentContext['settings'];

export function NegotiationSettings({
  ctx,
  path,
  actor,
  updated,
  refresh,
}: {
  ctx: AgentContext;
  path: string;
  actor: Actor;
  updated: (message: string) => void;
  refresh: () => void;
}) {
  const s = ctx.settings;
  const change = useWrite(actor);
  const [error, setError] = useState('');
  const [editedLimits, setEditedLimits] = useState(false);
  const [expiry, setExpiry] = useState('');
  const [allowTerms, setAllowTerms] = useState(true);
  const [allowClarify, setAllowClarify] = useState(false);
  const [now, setNow] = useState(Date.now);
  const until = Date.parse(s.expiresAt ?? '');
  const selected = Date.parse(expiry);
  const active = (s.canProposeQuote || s.canClarify) && until > now;
  const open = ctx.status === 'invited' || ctx.status === 'quoted';
  const canEnable =
    !editedLimits &&
    s.policyRevision > 0 &&
    !!s.latestDeadline &&
    s.latestDeadline >= today();

  // Update an open panel when the saved permission or the selected time expires.
  useEffect(() => {
    const clock = Date.now();
    const next = Math.min(...[until, selected].filter((t) => t > now));
    if (!Number.isFinite(next)) return;
    const timer = window.setTimeout(
      () => setNow(Date.now()),
      Math.min(2_147_483_647, Math.max(0, next - clock + 1)),
    );
    return () => window.clearTimeout(timer);
  }, [until, selected, now]);

  async function policy(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError('');
    const form = new FormData(event.currentTarget);
    try {
      const minPriceMicroCcd = micros(String(form.get('minPrice')));
      const maxPriceMicroCcd = micros(String(form.get('maxPrice')));
      if (minPriceMicroCcd > maxPriceMicroCcd)
        throw Error('Maximum price must cover the minimum price.');
      const result = await change.write<Settings>(
        path + '/policy',
        {
          expectedProposalRevision: ctx.revision,
          expectedPolicyRevision: s.policyRevision,
          minPriceMicroCcd,
          maxPriceMicroCcd,
          maxMinutes: Number(form.get('minutes')),
          latestDeadline: form.get('deadline'),
        },
        'PUT',
      );
      if (result) updated('Private quote limits saved.');
    } catch (err) {
      setError(message(err));
    }
  }

  async function mandate(allow: boolean) {
    setError('');
    if (allow && !(selected > Date.now())) {
      setError('Choose a future expiry in your local time.');
      return;
    }
    const result = await change.write<Settings>(
      path + '/mandate',
      {
        expectedProposalRevision: ctx.revision,
        expectedPolicyRevision: s.policyRevision,
        expectedMandateRevision: s.mandateRevision,
        allowProposeQuote: allow && allowTerms,
        allowClarification: allow && allowClarify,
        expiresAt: allow ? new Date(selected).toISOString() : null,
      },
      'PUT',
    );
    if (result)
      updated(
        allow ? 'Agent permission enabled.' : 'Agent permission revoked.',
      );
  }

  if (!open)
    return <p className="muted">Negotiation has ended for this proposal.</p>;
  return (
    <>
      <form
        className="fields"
        onSubmit={policy}
        onChange={() => setEditedLimits(true)}
      >
        <h3>Private quote limits</h3>
        <div className="field-grid">
          <Field label="Minimum fixed price (CCD)">
            <MoneyInput
              name="minPrice"
              value={s.minPriceMicroCcd ?? undefined}
            />
          </Field>
          <Field label="Maximum fixed price (CCD)">
            <MoneyInput
              name="maxPrice"
              value={s.maxPriceMicroCcd ?? undefined}
            />
          </Field>
          <Field label="Maximum effort (minutes)">
            <NumberInput
              name="minutes"
              min="1"
              max="2147483647"
              defaultValue={s.maxMinutes ?? ''}
              required
            />
          </Field>
          <DateField
            label="Latest delivery date (UTC)"
            name="deadline"
            min={today()}
            defaultValue={s.latestDeadline ?? ''}
            required
            onChange={() => setEditedLimits(true)}
          />
        </div>
        {active && (
          <p className="muted">
            Saving new limits revokes the current permission.
          </p>
        )}
        <div className="form-actions">
          <button
            className="button secondary"
            disabled={!editedLimits || change.busy || change.conflict}
          >
            Save quote limits
          </button>
        </div>
      </form>
      <section className="stack compact">
        <h3>What your agent may share</h3>
        <p>
          Choose whether your agent may share numeric terms, clarifications, or
          both. Your price and effort limits stay private. Changes to the shared
          scope or acceptance criteria require fresh permission.
        </p>
        {active ? (
          <>
            <p>Enabled until {timestamp(s.expiresAt!)}.</p>
            <p className="muted">
              {[
                s.canProposeQuote && 'Numeric terms',
                s.canClarify && 'Clarification questions and replies',
              ]
                .filter(Boolean)
                .join(' · ')}
            </p>
            <div className="form-actions">
              <button
                className="button secondary"
                disabled={change.busy || change.conflict}
                onClick={() => mandate(false)}
              >
                Revoke permission
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="muted">
              {s.expiresAt && until <= now
                ? 'Permission expired on ' + timestamp(s.expiresAt) + '.'
                : 'Permission is off.'}{' '}
              {!canEnable && 'Save current quote limits to enable it.'}
            </p>
            {canEnable && (
              <form
                className="fields"
                onSubmit={(event) => {
                  event.preventDefault();
                  void mandate(true);
                }}
              >
                <label>
                  <input
                    type="checkbox"
                    checked={allowTerms}
                    onChange={(e) => setAllowTerms(e.target.checked)}
                  />{' '}
                  Propose numeric terms
                </label>
                <label>
                  <input
                    type="checkbox"
                    checked={allowClarify}
                    onChange={(e) => setAllowClarify(e.target.checked)}
                  />{' '}
                  Share clarification questions and replies
                </label>
                <DateField
                  label="Permission expires (your local time)"
                  required
                  type="datetime-local"
                  value={expiry}
                  onChange={setExpiry}
                />
                <div className="form-actions">
                  <button
                    className="button secondary"
                    disabled={
                      change.busy ||
                      change.conflict ||
                      (!allowTerms && !allowClarify) ||
                      !(selected > Date.now())
                    }
                  >
                    Enable selected permissions
                  </button>
                </div>
              </form>
            )}
          </>
        )}
      </section>
      {(error || change.error) && (
        <ErrorBox
          retry={change.conflict ? refresh : undefined}
          label="Discard edits and reload settings"
        >
          {error || change.error}
        </ErrorBox>
      )}
    </>
  );
}
