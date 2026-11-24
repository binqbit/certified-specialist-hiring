import { useState, type FormEvent, type ReactNode } from 'react';
import { message, type Actor } from '../api';
import { ErrorBox, Field } from '../ui';
import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import {
  bytes,
  dayDate,
  dateDay,
  delivery,
  hex,
  invoiceRef,
  money,
  optional,
  type Action,
  type Preview,
  type Work,
} from './model';
import { FileField, file, upload } from './materials';
import { commitment } from './transaction';
export interface FormProps {
  id: string;
  actor: Actor;
  w: Work;
  preview: Preview;
}
export function WorkForm({
  title,
  children,
  prepare,
  preview,
}: {
  title: string;
  children?: ReactNode;
  prepare: (data: FormData) => Promise<Action> | Action;
  preview: Preview;
}) {
  const [busy, setBusy] = useState(false),
    [error, setError] = useState('');
  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy) return;
    const data = new FormData(e.currentTarget);
    setError('');
    setBusy(true);
    try {
      preview(await prepare(data));
    } catch (cause) {
      setError(message(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <form onSubmit={submit} className="fields">
      {children}
      {error && <ErrorBox>{error}</ErrorBox>}
      <button className="button secondary" disabled={busy}>
        {busy ? 'Preparing…' : title}
      </button>
    </form>
  );
}
export function namedAmount(data: FormData, name: string) {
  return money(String(data.get(name) ?? ''));
}
export function count(data: FormData, name: string, max = 4294967295) {
  const raw = String(data.get(name) ?? '');
  if (!/^\d+$/.test(raw))
    throw Error('Enter a whole number of minutes or days.');
  const value = Number(raw);
  if (!Number.isSafeInteger(value) || value < 0 || value > max)
    throw Error('Value is outside the supported range.');
  return value;
}
export function whole(
  name: string,
  label: string,
  value?: number,
  max = 4294967295,
) {
  return (
    <Field label={label}>
      <input
        name={name}
        type="number"
        step="1"
        min="0"
        max={max}
        defaultValue={value}
        required
      />
    </Field>
  );
}
export function amt(name: string, label: string) {
  return (
    <Field label={label}>
      <input
        name={name}
        inputMode="decimal"
        defaultValue="0"
        pattern="[0-9]+(\.[0-9]{1,6})?"
        required
      />
    </Field>
  );
}
export function DeliveryActions({ id, actor, w, preview }: FormProps) {
  const d = w.latestDelivery,
    editable = w.phase === 'Working' || w.phase === 'CorrectionRequested';
  if (w.role !== 'buyer' && w.role !== 'specialist') return null;
  const late =
    w.phase === 'Disputed' &&
    w.case?.ground === 'Silence' &&
    w.case.delivery === d?.content &&
    !['Decided', 'Settled'].includes(w.case.phase);
  return (
    <section className="record-reading stack">
      <h2>Delivery</h2>
      {d && (
        <div>
          <p className="policy-id">Content {d.content}</p>
          <p>
            Submitted {new Date(d.submittedAt).toLocaleString()}.
            {d.reviewEnds &&
              ' Review ends ' + new Date(d.reviewEnds).toLocaleString() + '.'}
          </p>
        </div>
      )}
      {editable && w.role === 'specialist' && (
        <WorkForm
          title="Review delivery"
          preview={preview}
          prepare={async (data) => {
            const content = await upload(
              id,
              w.agreement,
              'delivery',
              file(data, 'delivery'),
              actor,
            );
            return {
              method: 'submitDelivery',
              title: 'Submit delivery',
              args: {
                id: bytes(w.requestId),
                expected_agreement: bytes(w.agreement),
                previous_delivery: optional(d?.content),
                content: bytes(content),
              },
              details: [['Content', content]],
            };
          }}
        >
          <FileField name="delivery" label="Work file for the client" />
        </WorkForm>
      )}
      {w.phase === 'AwaitingAccess' &&
        d &&
        (w.accessReceipt ? (
          <WorkForm
            title="Review proof of access"
            preview={preview}
            prepare={() => {
              const r = w.accessReceipt!;
              if (
                hex(r.id) !== w.requestId ||
                hex(r.agreement) !== w.agreement ||
                hex(r.content) !== d.content
              )
                throw Error('The access receipt belongs to different work.');
              return {
                method: 'attestAccess',
                title: 'Record proof of client access',
                args: r,
                details: [
                  ['Content', d.content],
                  ['Access granted', new Date(r.granted_at).toLocaleString()],
                ],
              };
            }}
          />
        ) : (
          <p>Waiting for the delivery service to confirm client access.</p>
        ))}
      {w.role === 'buyer' && d && (w.phase === 'Review' || late) && (
        <WorkForm
          title="Review acceptance"
          preview={preview}
          prepare={() => ({
            method: 'acceptDelivery',
            title: 'Accept this delivery',
            args: delivery(w),
            details: [
              ['Content', d.content],
              ['Work price', formatCCD(w.price)],
            ],
          })}
        />
      )}
      {w.role === 'buyer' &&
        d &&
        w.phase === 'Review' &&
        w.corrections < w.maxCorrections &&
        d.reviewEnds &&
        Date.parse(d.reviewEnds) > Date.now() && (
          <details className="revision">
            <summary>Request an included correction</summary>
            <WorkForm
              title="Review correction request"
              preview={preview}
              prepare={async (data) => {
                const reason = await upload(
                  id,
                  w.agreement,
                  'correction',
                  file(data, 'reason'),
                  actor,
                );
                return {
                  method: 'requestCorrection',
                  title: 'Request a correction',
                  args: { delivery: delivery(w), reason: bytes(reason) },
                  details: [
                    ['Delivery', d.content],
                    ['Correction document', reason],
                    [
                      'Correction',
                      String(w.corrections + 1) + ' of ' + w.maxCorrections,
                    ],
                  ],
                };
              }}
            >
              <FileField name="reason" label="Correction instructions" />
            </WorkForm>
          </details>
        )}
    </section>
  );
}
export function Changes({ id, actor, w, preview }: FormProps) {
  const editable = w.phase === 'Working' || w.phase === 'CorrectionRequested';
  const invoice = w.invoice;
  const [overtime, setOvertime] = useState<
    { id: number; date: string; minutes: string }[]
  >([]);
  if (!editable || (w.role !== 'buyer' && w.role !== 'specialist')) return null;
  return (
    <section className="record-reading stack">
      <h2>Changes to the agreement</h2>
      {invoice && w.invoiceHash && (
        <div className="stack compact">
          <p>
            Proposed change · {invoice.added_minutes} additional minutes ·{' '}
            {formatCCD(invoice.surcharge)} surcharge · due{' '}
            {new Date(invoice.deadline).toLocaleString()}.
          </p>
          <p>
            {invoice.remaining_minutes} existing minutes to schedule. Document{' '}
            <span className="policy-id">{hex(invoice.document)}</span>
          </p>
          {invoice.overtime.map((e) => (
            <p key={e.day}>
              Overtime {dayDate(e.day)} · {e.minutes} minutes
            </p>
          ))}
          <WorkForm
            title={
              w.role === 'buyer'
                ? 'Review change approval'
                : 'Review change withdrawal'
            }
            preview={preview}
            prepare={async () => {
              if (
                (await commitment(w, 'proposeChange', invoice)) !==
                w.invoiceHash
              )
                throw Error(
                  'The change details differ from the signed invoice.',
                );
              return w.role === 'buyer'
                ? {
                    method: 'approveChange',
                    title: 'Approve the amended agreement',
                    amount: invoice.surcharge,
                    args: invoiceRef(w),
                    details: [
                      ['Change document', hex(invoice.document)],
                      [
                        'New total work price',
                        formatCCD(
                          (
                            BigInt(w.price) + BigInt(invoice.surcharge)
                          ).toString(),
                        ),
                      ],
                      ['Additional minutes', String(invoice.added_minutes)],
                      ['New deadline', invoice.deadline],
                    ],
                  }
                : {
                    method: 'withdrawChange',
                    title: 'Withdraw the proposed change',
                    args: invoiceRef(w),
                    details: [['Invoice', w.invoiceHash!]],
                  };
            }}
          />
        </div>
      )}
      {w.role === 'specialist' && (
        <details className="revision">
          <summary>Propose an amendment</summary>
          <WorkForm
            title="Review proposed change"
            preview={preview}
            prepare={async (data) => {
              const document = await upload(
                id,
                w.agreement,
                'change',
                file(data, 'document'),
                actor,
              );
              const deadline = new Date(
                String(data.get('deadline')) + 'T23:59:59.999Z',
              ).toISOString();
              const first_day = dateDay(String(data.get('first'))),
                last_day = dateDay(deadline.slice(0, 10));
              if (last_day < first_day || last_day - first_day >= 366)
                throw Error('Choose a work window between one and 366 days.');
              const terms = overtime
                .map((r) => ({
                  day: dateDay(r.date),
                  minutes: Number(r.minutes),
                }))
                .sort((a, b) => a.day - b.day);
              if (
                terms.some(
                  (r, i) =>
                    !Number.isInteger(r.day) ||
                    r.day < first_day ||
                    r.day > last_day ||
                    !Number.isSafeInteger(r.minutes) ||
                    r.minutes < 1 ||
                    r.minutes > 4294967295 ||
                    (i && r.day === terms[i - 1].day),
                )
              )
                throw Error(
                  'Use distinct overtime dates inside the work window and positive whole minutes.',
                );
              const surcharge = namedAmount(data, 'surcharge'),
                added = count(data, 'added'),
                remaining = count(
                  data,
                  'remaining',
                  w.minutes - w.completedMinutes,
                );
              return {
                method: 'proposeChange',
                title: 'Propose new terms',
                args: {
                  id: bytes(w.requestId),
                  agreement: bytes(w.agreement),
                  expected_sequence: w.invoiceSequence,
                  document: bytes(document),
                  remaining_minutes: remaining,
                  added_minutes: added,
                  surcharge,
                  first_day,
                  last_day,
                  deadline,
                  overtime: terms,
                },
                details: [
                  ['Change document', document],
                  ['Remaining minutes', String(remaining)],
                  ['Added minutes', String(added)],
                  ['Surcharge', formatCCD(surcharge)],
                  ['Deadline', deadline],
                  ...terms.map((r): [string, string] => [
                    'Your overtime on ' + dayDate(r.day),
                    r.minutes + ' minutes',
                  ]),
                ],
              };
            }}
          >
            <FileField
              name="document"
              label="Amended scope and acceptance criteria"
            />
            <div className="field-grid">
              {whole(
                'remaining',
                'Remaining existing minutes',
                w.minutes - w.completedMinutes,
                w.minutes - w.completedMinutes,
              )}
              {whole('added', 'Additional minutes', 0)}
              {amt('surcharge', 'Surcharge (CCD)')}
              <Field label="First date for remaining work (UTC)">
                <input
                  type="date"
                  name="first"
                  defaultValue={new Date().toISOString().slice(0, 10)}
                  required
                />
              </Field>
              <Field label="New deadline (UTC)">
                <input
                  type="date"
                  name="deadline"
                  defaultValue={w.deadline.slice(0, 10)}
                  required
                />
              </Field>
            </div>
            {overtime.map((r, i) => (
              <div className="field-grid" key={r.id}>
                <Field label={'Overtime date ' + (i + 1)}>
                  <input
                    type="date"
                    value={r.date}
                    required
                    onChange={(e) =>
                      setOvertime((rows) =>
                        rows.map((v) =>
                          v.id === r.id ? { ...v, date: e.target.value } : v,
                        ),
                      )
                    }
                  />
                </Field>
                <Field label={'Overtime minutes ' + (i + 1)}>
                  <input
                    type="number"
                    step="1"
                    min="1"
                    value={r.minutes}
                    required
                    onChange={(e) =>
                      setOvertime((rows) =>
                        rows.map((v) =>
                          v.id === r.id ? { ...v, minutes: e.target.value } : v,
                        ),
                      )
                    }
                  />
                </Field>
                <button
                  type="button"
                  className="text-link"
                  onClick={() =>
                    setOvertime((rows) => rows.filter((v) => v.id !== r.id))
                  }
                >
                  Remove overtime date
                </button>
              </div>
            ))}
            <button
              className="text-link"
              type="button"
              onClick={() =>
                setOvertime((rows) => [
                  ...rows,
                  { id: (rows.at(-1)?.id ?? 0) + 1, date: '', minutes: '' },
                ])
              }
            >
              Add dated overtime
            </button>
          </WorkForm>
        </details>
      )}
    </section>
  );
}
