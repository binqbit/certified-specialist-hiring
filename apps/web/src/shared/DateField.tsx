import { useCallback, useId, useLayoutEffect, useRef, useState } from 'react';
import { CalendarDays } from 'lucide-react';
import { CalendarDialog } from './CalendarDialog';
import { focusFirstInvalid } from './validation';
import './DateField.css';

interface DateFieldProps {
  label: string;
  help?: string;
  type?: 'date' | 'datetime-local';
  name?: string;
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  min?: string;
  max?: string;
  required?: boolean;
  disabled?: boolean;
}

export function DateField({
  label,
  help,
  type = 'date',
  name,
  value,
  defaultValue = '',
  onChange,
  min,
  max,
  required,
  disabled,
}: DateFieldProps) {
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const control = useRef<HTMLDivElement>(null);
  const [opener, setOpener] = useState<HTMLElement | null>(null);
  const dismiss = useCallback(() => setOpener(null), []);
  const open = !!opener && !disabled;
  const [touched, setTouched] = useState(false);
  const [draft, setDraft] = useState(value ?? defaultValue);
  const [previousValue, setPreviousValue] = useState(value);
  const withTime = type === 'datetime-local';
  // The browser parses civil dates and applies calendar constraints. Only the
  // branded editor participates in the form and can receive validation focus.
  const [parser] = useState(() => document.createElement('input'));
  parser.type = type;
  parser.min = min ?? '';
  parser.max = max ?? '';
  parser.required = !!required;
  const parse = (raw: string) => {
    const iso = raw.replace(' ', 'T');
    // Incomplete typed drafts stay in the editor, never in the agreement.
    const complete = withTime ? /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/ : /^\d{4}-\d{2}-\d{2}$/;
    parser.value = complete.test(iso) ? iso : '';
    const canonical = parser.value;
    let error = '';
    if (raw && !canonical)
      error = withTime
        ? 'Enter a valid date and time as YYYY-MM-DD HH:MM.'
        : 'Enter a valid date as YYYY-MM-DD.';
    else if (parser.validity.valueMissing)
      error = withTime ? 'Enter a date and time.' : 'Enter a date.';
    else if (parser.validity.rangeUnderflow)
      error =
        'Choose ' +
        (withTime ? 'a date and time' : 'a date') +
        ' on or after ' +
        min?.replace('T', ' ') +
        '.';
    else if (parser.validity.rangeOverflow)
      error =
        'Choose ' +
        (withTime ? 'a date and time' : 'a date') +
        ' on or before ' +
        max?.replace('T', ' ') +
        '.';
    else if (!parser.validity.valid) error = 'Choose a time to the nearest minute.';
    return { canonical, error };
  };
  const { canonical, error } = parse(draft);
  if (previousValue !== value) {
    setPreviousValue(value);
    if (value !== undefined && canonical !== value) setDraft(value);
  }
  useLayoutEffect(() => {
    input.current?.setCustomValidity(error);
  }, [error]);
  const showError = touched && !disabled && !!error;
  function change(raw: string) {
    setDraft(raw);
    onChange?.(parse(raw).canonical);
  }
  function close() {
    dismiss();
    opener?.focus({ preventScroll: true });
  }
  return (
    <div className="field date-field">
      <label id={id + '-label'} htmlFor={id}>
        {label}
      </label>
      <div ref={control} className="date-control">
        <input
          ref={input}
          id={id}
          type="text"
          name={withTime ? undefined : name}
          value={draft.replace('T', ' ')}
          disabled={disabled}
          required={required}
          autoComplete="off"
          spellCheck={false}
          placeholder={withTime ? 'YYYY-MM-DD HH:MM' : 'YYYY-MM-DD'}
          aria-invalid={showError || undefined}
          aria-describedby={
            [help && id + '-help', showError && id + '-error'].filter(Boolean).join(' ') ||
            undefined
          }
          onFocus={dismiss}
          onChange={(e) => change(e.target.value)}
          onBlur={(event) => {
            if (draft || event.relatedTarget !== trigger.current) setTouched(true);
          }}
          onInvalid={(e) => {
            e.preventDefault();
            setTouched(true);
            focusFirstInvalid(e.currentTarget);
          }}
          onKeyDown={(e) => {
            if (e.altKey && e.key === 'ArrowDown') {
              e.preventDefault();
              setOpener(e.currentTarget);
            }
          }}
        />
        {withTime && name && (
          <input type="hidden" name={name} value={canonical} disabled={disabled} />
        )}
        <button
          ref={trigger}
          type="button"
          className="date-trigger"
          disabled={disabled}
          aria-label="Open calendar"
          aria-describedby={id + '-label'}
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-controls={open ? id + '-calendar' : undefined}
          onClick={(e) => setOpener(open ? null : e.currentTarget)}
        >
          <CalendarDays size={18} aria-hidden="true" />
        </button>
      </div>
      {help && <small id={id + '-help'}>{help}</small>}
      {showError && (
        <small className="field-error" id={id + '-error'}>
          {error}
        </small>
      )}
      {open && (
        <CalendarDialog
          id={id + '-calendar'}
          anchor={control}
          dismiss={dismiss}
          label={label}
          value={canonical}
          withTime={withTime}
          min={min}
          max={max}
          validate={(raw) => parse(raw).error}
          close={close}
          choose={(raw) => {
            change(raw);
            setTouched(true);
            close();
          }}
        />
      )}
    </div>
  );
}
