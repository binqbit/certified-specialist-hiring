import { useState } from 'react';
import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import { Field } from '../shared/ui';
import { bytes, dateDay, dayDate, hex, invoiceRef } from './model';
import {
  amt,
  count,
  namedAmount,
  whole,
  WorkForm,
  type FormProps,
} from './forms';
import { file, FileField, upload } from './materials';
import { commitment } from './transaction';

export function Changes({ id, actor, w, preview }: FormProps) {
  const editable = w.phase === 'Working' || w.phase === 'CorrectionRequested';
  const invoice = w.invoice;
  const [overtime, setOvertime] = useState<
    { id: number; date: string; minutes: string }[]
  >([]);
  if (!editable || (w.role !== 'buyer' && w.role !== 'specialist')) return null;
  if (w.role === 'buyer' && !w.invoiceHash) return null;
  return (
    <section className="record-reading stack">
      <h2>Changes to the agreement</h2>
      {w.invoiceHash && !invoice && (
        <p>
          A change is pending. Its terms must be available before you can review
          it. The current agreement still applies.
        </p>
      )}
      {invoice && w.invoiceHash && (
        <div className="stack compact">
          <p>
            {w.role === 'buyer'
              ? 'Only approve if you accept the new terms. Leaving this change unapproved keeps the current agreement in force.'
              : 'The client must approve this change before the new price or schedule takes effect.'}
          </p>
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
