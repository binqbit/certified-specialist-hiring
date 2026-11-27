import { useId, useLayoutEffect, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';
import { createPortal } from 'react-dom';
import { ChevronLeft, ChevronRight, Clock3 } from 'lucide-react';
import { Dialog } from './ui';
import { today } from './format';

const monthLabel = new Intl.DateTimeFormat('en', {
  month: 'long',
  year: 'numeric',
  timeZone: 'UTC',
});
const dayLabel = new Intl.DateTimeFormat('en', {
  weekday: 'long',
  day: 'numeric',
  month: 'long',
  year: 'numeric',
  timeZone: 'UTC',
});
const weeks = ['Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa', 'Su'];
const asDate = (iso: string) => new Date(iso + 'T00:00:00Z');
const isoDay = (date: Date) => date.toISOString().slice(0, 10);
const weekday = (date: Date) => (date.getUTCDay() + 6) % 7;
function addDays(day: Date, n: number) {
  const next = new Date(day);
  next.setUTCDate(day.getUTCDate() + n);
  return next;
}
function addMonths(day: Date, n: number) {
  const next = new Date(day);
  next.setUTCDate(1);
  next.setUTCMonth(next.getUTCMonth() + n + 1);
  next.setUTCDate(0);
  next.setUTCDate(Math.min(next.getUTCDate(), day.getUTCDate()));
  return next;
}

interface CalendarProps {
  label: string;
  value: string;
  withTime: boolean;
  min?: string;
  max?: string;
  validate: (value: string) => string;
  choose: (value: string) => void;
  close: () => void;
}

export function CalendarDialog({
  label,
  value,
  withTime,
  min,
  max,
  validate,
  choose,
  close,
}: CalendarProps) {
  const timeId = useId();
  const localNow = new Date();
  const currentDay = withTime
    ? [
        localNow.getFullYear(),
        String(localNow.getMonth() + 1).padStart(2, '0'),
        String(localNow.getDate()).padStart(2, '0'),
      ].join('-')
    : today();
  const first = min?.slice(0, 10) || '0001-01-01';
  const last = max?.slice(0, 10) || '9999-12-31';
  const clamp = (iso: string) => (iso < first ? first : iso > last ? last : iso);
  const [cursor, setCursor] = useState(() => clamp(value.slice(0, 10) || currentDay));
  const [selected, setSelected] = useState(withTime ? cursor : value.slice(0, 10));
  const [time, setTime] = useState(value.slice(11, 16));
  const [error, setError] = useState('');
  const grid = useRef<HTMLDivElement>(null);
  const timeField = useRef<HTMLInputElement>(null);
  const moveFocus = useRef(true);
  const day = asDate(cursor);
  const start = asDate(cursor.slice(0, 7) + '-01');
  const daysInMonth = addDays(addMonths(start, 1), -1).getUTCDate();
  const end = addDays(start, daysInMonth - 1);
  const title = monthLabel.format(day);
  function move(to: Date, focus: boolean) {
    const year = to.getUTCFullYear();
    const next = clamp(year < 1 ? first : year > 9999 ? last : isoDay(to));
    moveFocus.current = focus;
    setCursor(next);
  }
  useLayoutEffect(() => {
    if (moveFocus.current)
      grid.current
        ?.querySelector<HTMLButtonElement>('button[tabindex="0"]')
        ?.focus({ preventScroll: true });
  }, [cursor]);
  function navigate(e: KeyboardEvent<HTMLButtonElement>) {
    const keys: Record<string, () => Date> = {
      ArrowLeft: () => addDays(day, -1),
      ArrowRight: () => addDays(day, 1),
      ArrowUp: () => addDays(day, -7),
      ArrowDown: () => addDays(day, 7),
      Home: () => addDays(day, -weekday(day)),
      End: () => addDays(day, 6 - weekday(day)),
      PageUp: () => addMonths(day, e.shiftKey ? -12 : -1),
      PageDown: () => addMonths(day, e.shiftKey ? 12 : 1),
    };
    if (Object.hasOwn(keys, e.key)) {
      e.preventDefault();
      move(keys[e.key](), true);
    }
  }
  function select(iso: string) {
    if (!withTime) {
      choose(iso);
      return;
    }
    setSelected(iso);
    setCursor(iso);
    setError('');
  }
  const slots: (string | null)[] = [
    ...Array<string | null>(weekday(start)).fill(null),
    ...Array.from({ length: daysInMonth }, (_, index) => isoDay(addDays(start, index))),
  ];
  while (slots.length % 7) slots.push(null);
  return createPortal(
    <Dialog title={label} onClose={close}>
      <div className="date-calendar">
        <div className="calendar-month">
          <button
            type="button"
            className="icon-button"
            aria-label="Previous month"
            disabled={first >= isoDay(start)}
            onClick={() => move(addMonths(day, -1), false)}
          >
            <ChevronLeft size={18} aria-hidden="true" />
          </button>
          <strong aria-live="polite">{title}</strong>
          <button
            type="button"
            className="icon-button"
            aria-label="Next month"
            disabled={last <= isoDay(end)}
            onClick={() => move(addMonths(day, 1), false)}
          >
            <ChevronRight size={18} aria-hidden="true" />
          </button>
        </div>
        <div ref={grid} role="grid" aria-label={title} className="calendar-grid">
          <div role="row" className="calendar-weekdays">
            {weeks.map((d) => (
              <span role="columnheader" key={d}>
                {d}
              </span>
            ))}
          </div>
          {Array.from({ length: slots.length / 7 }, (_, row) => (
            <div role="row" key={row}>
              {slots.slice(row * 7, row * 7 + 7).map((iso, index) =>
                iso ? (
                  <div key={iso} role="gridcell" aria-selected={iso === selected}>
                    <button
                      type="button"
                      aria-label={dayLabel.format(asDate(iso))}
                      aria-current={iso === currentDay ? 'date' : undefined}
                      tabIndex={iso === cursor ? 0 : -1}
                      disabled={iso < first || iso > last}
                      onKeyDown={navigate}
                      onClick={() => select(iso)}
                    >
                      {Number(iso.slice(-2))}
                    </button>
                  </div>
                ) : (
                  <span key={index} role="gridcell" />
                ),
              )}
            </div>
          ))}
        </div>
        {withTime && (
          <div className="field calendar-time">
            <label htmlFor={timeId}>
              <Clock3 size={16} aria-hidden="true" /> Local time (24-hour)
            </label>
            <input
              id={timeId}
              ref={timeField}
              type="text"
              placeholder="HH:MM"
              autoComplete="off"
              maxLength={5}
              value={time}
              aria-invalid={!!error || undefined}
              aria-describedby={error ? timeId + '-error' : undefined}
              onChange={(e) => {
                setTime(e.target.value);
                setError('');
              }}
            />
            {error && (
              <small className="field-error" id={timeId + '-error'} role="alert">
                {error}
              </small>
            )}
          </div>
        )}
        <div className="calendar-actions">
          <button
            type="button"
            className="text-link"
            disabled={currentDay < first || currentDay > last}
            onClick={() => select(currentDay)}
          >
            Today
          </button>
          {withTime && (
            <button
              type="button"
              className="button primary"
              onClick={() => {
                const raw = (selected || cursor) + 'T' + time;
                const invalid = validate(raw);
                if (invalid) {
                  setError(invalid);
                  timeField.current?.focus();
                } else choose(raw);
              }}
            >
              Use date and time
            </button>
          )}
        </div>
      </div>
    </Dialog>,
    document.body,
  );
}
