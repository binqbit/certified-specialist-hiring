import { cloneElement, useId, useLayoutEffect, useRef, useState } from 'react';
import type { AriaAttributes, ReactElement, ReactNode } from 'react';
import { ArrowLeft, ArrowRight, BriefcaseBusiness, TriangleAlert, X } from 'lucide-react';
import { fieldError, focusFirstInvalid } from './validation';
import { units } from './format';

export function Back({ to, children }: { to: string; children: ReactNode }) {
  return (
    <a className="back" href={to}>
      <ArrowLeft size={16} />
      {children}
    </a>
  );
}
export function GoLink({
  to,
  children,
  kind = 'primary',
}: {
  to: string;
  children: ReactNode;
  kind?: 'primary' | 'secondary' | 'text';
}) {
  return (
    <a href={to} className={'button ' + kind}>
      {children}
      <ArrowRight size={16} />
    </a>
  );
}
export function Loading() {
  return (
    <div className="notice" role="status">
      <span className="spinner" />
      Loading…
    </div>
  );
}
export function ErrorBox({
  children,
  retry,
  label = 'Try again',
}: {
  children: ReactNode;
  retry?: () => void;
  label?: string;
}) {
  return (
    <div className="error-box" role="alert">
      <TriangleAlert size={18} />
      <span>{children}</span>
      {retry && (
        <button type="button" onClick={retry}>
          {label}
        </button>
      )}
    </div>
  );
}
export function Empty({
  title,
  children,
  action,
}: {
  title: string;
  children?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <section className="empty">
      <BriefcaseBusiness size={25} />
      <h2>{title}</h2>
      {children && <p>{children}</p>}
      {action}
    </section>
  );
}
export function Dialog({
  title,
  children,
  onClose,
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-labelledby={id}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        if (e.target === ref.current) onClose();
      }}
    >
      <div className="dialog-box">
        <div className="section-head">
          <h2 id={id}>{title}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label="Close dialog"
            onClick={onClose}
          >
            <X size={20} />
          </button>
        </div>
        {children}
      </div>
    </dialog>
  );
}

export function Fields({ children }: { children: ReactNode }) {
  return <div className="fields">{children}</div>;
}
type FieldProps = AriaAttributes & { id?: string };

export function Field({
  label,
  help,
  children,
}: {
  label: string;
  help?: string;
  children: ReactElement<FieldProps>;
}) {
  const generatedId = useId();
  const id = children.props.id ?? generatedId;
  const [error, setError] = useState('');
  const container = useRef<HTMLDivElement>(null);
  const describedBy = [children.props['aria-describedby'], help && id + '-help', error && id + '-error']
    .filter(Boolean).join(' ') || undefined;

  useLayoutEffect(() => {
    if (!error) return;
    // A new draft or a dependent field can change validity without a keystroke here.
    const field = container.current?.querySelector<HTMLInputElement | HTMLTextAreaElement>('input, textarea');
    setError(field ? fieldError(field) : '');
  });

  return (
    <div className="field" ref={container}
      onInvalid={(event) => {
        const field = event.target;
        if (!(field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement)) return;
        event.preventDefault();
        setError(fieldError(field));
        focusFirstInvalid(field);
      }}
      onInput={(event) => {
        const field = event.target;
        if (error && (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement))
          setError(fieldError(field));
      }}
    >
      <label id={id + '-label'} htmlFor={id}>{label}</label>
      {cloneElement(children, {
        id,
        'aria-invalid': error ? true : children.props['aria-invalid'],
        'aria-describedby': describedBy,
      })}
      {help && <small id={id + '-help'}>{help}</small>}
      {error && <small className="field-error" id={id + '-error'}>{error}</small>}
    </div>
  );
}

export function MoneyInput({
  name,
  value,
  required = true,
  ...fieldProps
}: FieldProps & {
  name: string;
  value?: number;
  required?: boolean;
}) {
  return (
    <input
      {...fieldProps}
      name={name}
      type="text"
      inputMode="decimal"
      required={required}
      maxLength={18}
      pattern="[0-9]+(\.[0-9]{1,6})?"
      aria-description="Enter CCD with up to six decimal places."
      defaultValue={value === undefined ? '' : units(value)}
      placeholder="0.00"
    />
  );
}
