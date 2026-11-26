import '../shared/file-input.css';
import { useState } from 'react';
import { api, message } from '../shared/api';
import { type Actor } from '../accounts/model';
import { ErrorBox, Field } from '../shared/ui';
import type { Material, MaterialKind, Work } from './model';
import { hex } from './model';
export const workPath = (id: string) =>
  '/proposals/' + encodeURIComponent(id) + '/work';
export async function upload(
  id: string,
  agreement: string,
  kind: MaterialKind,
  file: File,
  actor: Actor,
) {
  if (!file.size || file.size > 16 * 1024 * 1024)
    throw Error('Choose a nonempty file of up to 16 MiB.');
  const content = await file.arrayBuffer();
  const digest = hex(
    new Uint8Array(await crypto.subtle.digest('SHA-256', content)),
  );
  const result = await api<{ digest: string }>(
    workPath(id) + '/materials/' + agreement + '/' + kind + '/' + digest,
    {
      method: 'PUT',
      headers: { 'Content-Type': 'application/octet-stream' },
      body: content,
    },
    actor.id,
  );
  if (result.digest !== digest)
    throw Error('The stored material does not match this file.');
  return digest;
}
export function FileField({ name, label }: { name: string; label: string }) {
  return (
    <Field
      label={label}
      help="Up to 16 MiB. Reviewing shares the file with the booking parties before you sign."
    >
      <input required className="document-file" type="file" name={name} />
    </Field>
  );
}
export function file(data: FormData, name: string) {
  const item = data.get(name);
  if (!(item instanceof File) || !item.size)
    throw Error('Choose a file for ' + name + '.');
  return item;
}
export async function readMaterial(id: string, digest: string, actor: Actor) {
  const response = await fetch('/api' + workPath(id) + '/materials/' + digest, {
    credentials: 'same-origin',
    cache: 'no-store',
    headers: { 'X-CSH-Actor': actor.id },
  });
  if (!response.ok) throw Error('Could not retrieve this private material.');
  const content = await response.arrayBuffer();
  if (
    hex(new Uint8Array(await crypto.subtle.digest('SHA-256', content))) !==
    digest
  )
    throw Error('The downloaded content differs from its commitment.');
  return content;
}
export function Materials({
  id,
  work,
  actor,
}: {
  id: string;
  work: Work;
  actor: Actor;
}) {
  const [error, setError] = useState('');
  const [busy, setBusy] = useState('');
  async function download(item: Material) {
    setError('');
    setBusy(item.digest);
    try {
      const content = await readMaterial(id, item.digest, actor);
      const url = URL.createObjectURL(
        new Blob([content], { type: 'application/octet-stream' }),
      );
      const link = document.createElement('a');
      link.href = url;
      link.download = item.kind + '-' + item.digest + '.bin';
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (cause) {
      setError(message(cause));
    } finally {
      setBusy('');
    }
  }
  if (!work.materials.length) return null;
  return (
    <section className="record-reading">
      <h2>Private materials</h2>
      <ul className="agent-receipts">
        {work.materials.map((m) => (
          <li key={[m.agreement, m.kind, m.digest, m.uploader].join('/')}>
            <strong>
              {m.kind === 'delivery' &&
              m.digest === work.latestDelivery?.content
                ? 'Current delivery'
                : m.kind === 'correction' && m.digest === work.correctionReason
                  ? 'Current correction instructions'
                  : m.kind}
            </strong>{' '}
            · {m.bytes.toLocaleString()} bytes
            {m.uploader && (
              <p className="policy-id">
                Uploaded by{' '}
                {m.uploader === actor.id
                  ? 'you'
                  : m.uploader.replace(/^wallet:testnet:/, '')}
              </p>
            )}
            <p className="policy-id">{m.digest}</p>
            <button
              className="text-link"
              onClick={() => download(m)}
              disabled={!!busy}
            >
              {busy === m.digest ? 'Checking file…' : 'Download verified file'}
            </button>
          </li>
        ))}
      </ul>
      {error && <ErrorBox>{error}</ErrorBox>}
    </section>
  );
}
