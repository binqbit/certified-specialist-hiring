import { NumberInput } from '../shared/NumberInput';
import { useState, type FormEvent, type ReactNode } from 'react';
import { message } from '../shared/api';
import { type Actor } from '../accounts/model';
import { ErrorBox, Field } from '../shared/ui';
import { money, type Action, type Preview, type Work } from './model';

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
      <NumberInput
        name={name}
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
