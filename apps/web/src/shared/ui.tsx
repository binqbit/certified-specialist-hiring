import { useId, useLayoutEffect, useRef } from 'react';
import type { ReactNode } from 'react';
import { ArrowLeft, ArrowRight, BriefcaseBusiness, TriangleAlert, X } from 'lucide-react';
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
export function Field({
  label,
  help,
  children,
}: {
  label: string;
  help?: string;
  children: ReactNode;
}) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
      {help && <small>{help}</small>}
    </label>
  );
}

export function MoneyInput({
  name,
  value,
  required = true,
}: {
  name: string;
  value?: number;
  required?: boolean;
}) {
  return (
    <input
      name={name}
      type="text"
      inputMode="decimal"
      required={required}
      maxLength={18}
      pattern="[0-9]+(\.[0-9]{1,6})?"
      title="Enter CCD with up to six decimal places"
      defaultValue={value === undefined ? '' : units(value)}
      placeholder="0.00"
    />
  );
}
