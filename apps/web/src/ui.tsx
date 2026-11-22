import { useId, useLayoutEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import {
  ArrowLeft,
  ArrowRight,
  BookOpen,
  BriefcaseBusiness,
  Cloud,
  Database,
  Layers3,
  TriangleAlert,
  X,
} from 'lucide-react';
import type { Offer, Proposal, Qualification } from './api';

export const link = (path: string) => '#' + path;
export function go(path: string) {
  window.location.hash = path;
}
export function Back({ to, children }: { to: string; children: ReactNode }) {
  return (
    <a className="back" href={link(to)}>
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
    <a href={link(to)} className={'button ' + kind}>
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
export function ccd(micro: number) {
  const [whole, fraction] = units(micro).split('.');
  return (
    new Intl.NumberFormat('en').format(BigInt(whole)) +
    (fraction ? '.' + fraction : '')
  );
}
export function units(micro: number) {
  return (
    (BigInt(micro) / 1_000_000n).toString() +
    (micro % 1_000_000
      ? '.' +
        String(micro % 1_000_000)
          .padStart(6, '0')
          .replace(/0+$/, '')
      : '')
  );
}
export function micros(input: string) {
  if (!/^(0|[1-9]\d*)(\.\d{1,6})?$/.test(input))
    throw Error('Enter a CCD amount with up to six decimal places.');
  const [integer, fraction = ''] = input.split('.');
  const value = BigInt(integer) * 1_000_000n + BigInt(fraction.padEnd(6, '0'));
  if (value <= 0n || value > BigInt(Number.MAX_SAFE_INTEGER))
    throw Error('Enter a positive CCD amount within the supported range.');
  return Number(value);
}
export const dateLabel = (s: string) =>
  new Intl.DateTimeFormat('en', {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
    timeZone: 'UTC',
  }).format(new Date(s + 'T00:00:00Z'));
export const today = () => new Date().toISOString().slice(0, 10);
export function duration(minutes: number) {
  const h = Math.floor(minutes / 60),
    m = minutes % 60;
  return [h ? h + 'h' : '', m ? m + 'm' : ''].filter(Boolean).join(' ') || '0m';
}
export const statusLabel: Record<Proposal['status'], string> = {
  invited: 'Brief shared',
  quoted: 'Quote ready',
  agreed: 'Terms agreed',
  declined: 'Closed',
};
export function Status({ value }: { value: Proposal['status'] }) {
  return <span className={'status ' + value}>{statusLabel[value]}</span>;
}
export function specialtyIcon(value: string) {
  const text = value.toLowerCase();
  return text.includes('cloud')
    ? Cloud
    : text.includes('data')
      ? Database
      : text.includes('platform')
        ? Layers3
        : BriefcaseBusiness;
}
export function Specialty({ value }: { value: string }) {
  const Icon = specialtyIcon(value);
  return (
    <span className="specialty">
      <Icon size={15} aria-hidden="true" />
      {value}
    </span>
  );
}
export function initials(name: string) {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((x) => x[0])
    .join('')
    .toUpperCase();
}
function AvatarImage({ src, name }: { src: string; name: string }) {
  const [failed, setFailed] = useState(false);
  return failed
    ? initials(name)
    : <img src={src} alt="" onError={() => setFailed(true)} />;
}
export function Avatar({
  name,
  src,
  small = false,
}: {
  name: string;
  src?: string | null;
  small?: boolean;
}) {
  const color = [...name].reduce((n, c) => n + c.charCodeAt(0), 0) % 5;
  return (
    <span
      aria-hidden="true"
      className={'avatar tone-' + color + (small ? ' small' : '')}
    >
      {src ? <AvatarImage key={src} src={src} name={name} /> : initials(name)}
    </span>
  );
}
export function ClaimList({ claims }: { claims: Qualification[] }) {
  return (
    <ul className="credential-list">
      {claims.map((q, i) => (
        <li key={i}>
          <div>
            <strong>{q.title}</strong>
            <span>{q.issuer}</span>
            {q.policyId && (
              <span className="policy-id">Policy {q.policyId}</span>
            )}
          </div>
          {/^https:\/\//i.test(q.url) && (
            <a
              className="text-link"
              href={q.url}
              target="_blank"
              rel="noreferrer"
            >
              View source <span aria-hidden="true">↗</span>
              <span className="sr-only">
                {' '}
                for {q.title}, opens in a new tab
              </span>
            </a>
          )}
        </li>
      ))}
    </ul>
  );
}
export function Qualifications({ offer }: { offer: Offer }) {
  return (
    <section className="service-qualifications">
      <h2>Qualifications</h2>
      {offer.qualifications.length ? (
        <>
          <p>Listed by the specialist. Check each qualification with its issuer.</p>
          <ClaimList claims={offer.qualifications} />
        </>
      ) : (
        <p>No qualifications listed.</p>
      )}
      <a className="service-guide-link" href={link('/guide')}>
        <BookOpen size={15} />
        Qualification guide
        <ArrowRight size={14} />
      </a>
    </section>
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
