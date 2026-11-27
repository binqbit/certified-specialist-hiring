import { NumberInput } from '../shared/NumberInput';
import { useState } from 'react';
import {
  formatCCD,
  type Overtime,
} from 'qualified-booking-wallet/src/booking.ts';
import type { Booking } from './model';
import { CalendarDays } from 'lucide-react';
import { ChoiceField } from '../shared/ChoiceField';
import { Field } from '../shared/ui';

const utcDay = (date: string) => Date.parse(date + 'T00:00:00Z') / 86_400_000;
const dayLabel = (day: number) =>
  new Date(day * 86_400_000).toISOString().slice(0, 10);

export function ConfirmBooking({
  booking,
  busy,
  hasProof,
  proceed,
}: {
  booking: Booking;
  busy: boolean;
  hasProof: boolean;
  proceed: (overtime: Overtime[]) => void;
}) {
  const [entries, setEntries] = useState<
    { key: number; date: string; minutes: string }[]
  >([]);
  const { capacity } = booking;
  const overtime = entries.map((e) => ({
    day: utcDay(e.date),
    minutes: Number(e.minutes),
  }));
  const total = overtime.reduce((sum, e) => sum + e.minutes, 0);
  const minutesLeft = (capacity?.shortfall ?? 0) - total;
  const valid =
    capacity?.deadlineValid &&
    total === capacity.shortfall &&
    overtime.every(
      (e) =>
        Number.isInteger(e.day) &&
        capacity.eligibleDays.includes(e.day) &&
        Number.isSafeInteger(e.minutes) &&
        e.minutes > 0,
    ) &&
    total <= booking.review!.minutes &&
    new Set(overtime.map((e) => e.day)).size === overtime.length;
  const change = (key: number, field: 'date' | 'minutes', value: string) =>
    setEntries((rows) =>
      rows.map((row) => (row.key === key ? { ...row, [field]: value } : row)),
    );
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        if (valid && !busy) proceed(overtime);
      }}
    >
      <fieldset disabled={busy}>
        <legend>Additional capacity for this booking</legend>
        <p role="status">
          {!capacity
            ? 'Refresh finalized state to read available minutes.'
            : !capacity.deadlineValid
              ? 'The published calendar no longer covers the agreed deadline.'
              : capacity.shortfall === 0
                ? 'Published availability covers the booking. No overtime is required.'
                : !capacity.eligibleDays.length
                  ? 'There are no eligible published dates. Update daily availability before confirming.'
                  : `The finalized calendar is short by ${capacity.shortfall} minutes. Choose where to add those minutes for this booking.`}
        </p>
        {entries.map((entry, i) => (
          <div className="field-grid" key={entry.key}>
            <ChoiceField
              label={'Overtime date ' + (i + 1)}
              required
              disabled={busy}
              value={entry.date}
              options={[
                {
                  value: '',
                  label: 'Choose a published day',
                  icon: CalendarDays,
                },
                ...(capacity?.eligibleDays ?? [])
                  .filter(
                    (day) =>
                      !entries.some(
                        (other) =>
                          other.key !== entry.key &&
                          other.date === dayLabel(day),
                      ),
                  )
                  .map((day) => ({
                    value: dayLabel(day),
                    label: dayLabel(day),
                    icon: CalendarDays,
                  })),
              ]}
              onChange={(value) => change(entry.key, 'date', value)}
            />
            <Field label={'Extra minutes ' + (i + 1)}>
              <NumberInput
                required
                min={1}
                max={booking.review!.minutes}
                step={1}
                value={entry.minutes}
                onChange={(e) => change(entry.key, 'minutes', e.target.value)}
              />
            </Field>
            <button
              type="button"
              className="text-link"
              onClick={() =>
                setEntries((rows) => rows.filter((r) => r.key !== entry.key))
              }
            >
              Remove date {i + 1}
            </button>
          </div>
        ))}
        {capacity &&
          capacity.shortfall > 0 &&
          capacity.deadlineValid &&
          entries.length < capacity.eligibleDays.length && (
            <button
              type="button"
              className="button secondary"
              onClick={() =>
                setEntries((rows) => [
                  ...rows,
                  { key: (rows.at(-1)?.key ?? 0) + 1, date: '', minutes: '' },
                ])
              }
            >
              Add overtime date
            </button>
          )}
      </fieldset>
      {entries.length > 0 && (
        <p role="status">
          {valid
            ? total + ' extra minutes for this request.'
            : minutesLeft < 0
              ? `Remove ${-minutesLeft} extra minutes to match the shortfall.`
              : minutesLeft > 0
                ? `${minutesLeft} extra minutes still to allocate.`
                : 'Choose a published date and enter whole minutes for each entry.'}
        </p>
      )}
      {hasProof ? (
        <p role="status">
          Proof ready. Signing confirms {booking.review!.minutes} minutes of
          work and attaches your {formatCCD(booking.review!.specialistDeposit)}{' '}
          dispute deposit. Wallet shows the network fee separately.
        </p>
      ) : (
        <p>
          First, disclose your qualification code and account binding to the
          verifier. After verification, you can confirm the booking and deposit
          in Wallet.
        </p>
      )}
      <button className="button primary" disabled={busy || !valid}>
        {hasProof
          ? 'Confirm booking and deposit in Wallet'
          : 'Prove qualification in Wallet'}
      </button>
    </form>
  );
}
