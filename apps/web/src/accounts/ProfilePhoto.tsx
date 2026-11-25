import { useRef, useState } from 'react';
import { Camera } from 'lucide-react';
import { api, message } from '../shared/api';
import type { Actor } from './model';
import { Avatar } from './Avatar';
import { ErrorBox } from '../shared/ui';

const mimeByExtension: Record<string, string> = {
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  png: 'image/png',
  webp: 'image/webp',
};

export function ProfilePhoto({
  actor,
  onSaved,
}: {
  actor: Actor;
  onSaved: () => Promise<void>;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState('');
  const [error, setError] = useState('');

  async function save(file: File | null) {
    if (busy) return;
    setError('');
    setStatus('');
    const request: RequestInit = { method: 'DELETE' };
    if (file) {
      const extension = file.name.split('.').pop()?.toLowerCase() || '';
      const type = file.type || mimeByExtension[extension];
      if (!Object.values(mimeByExtension).includes(type)) {
        setError('Choose a JPEG, PNG or WebP image.');
        return;
      }
      if (!file.size || file.size > 5 * 1024 * 1024) {
        setError('Choose a non-empty image up to 5 MiB.');
        return;
      }
      request.method = 'PUT';
      request.headers = { 'Content-Type': type };
      request.body = file;
    }
    setBusy(true);
    setStatus(file ? 'Uploading photo…' : 'Removing photo…');
    try {
      await api('/profile/avatar', request, actor.id);
      await onSaved();
      setStatus(file ? 'Photo updated.' : 'Photo removed.');
    } catch (e) {
      setStatus('');
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="profile-photo" aria-labelledby="profile-photo-title">
      <Avatar name={actor.name} src={actor.avatarUrl} />
      <div className="photo-description">
        <h2 id="profile-photo-title">Profile photo</h2>
        <p>Shown with all your public offers. Your initials appear by default.</p>
      </div>
      <div className="photo-controls">
        <div className="photo-actions">
          <input
            hidden
            ref={input}
            type="file"
            aria-label="Choose profile photo"
            accept="image/jpeg,image/png,image/webp"
            disabled={busy}
            onChange={(event) => {
              const file = event.currentTarget.files?.[0];
              event.currentTarget.value = '';
              if (file) void save(file);
            }}
          />
          <button
            type="button"
            className="button secondary"
            aria-describedby="profile-photo-formats"
            disabled={busy}
            onClick={() => input.current?.click()}
          >
            <Camera size={16} />
            {actor.avatarUrl ? 'Change photo' : 'Upload photo'}
          </button>
          {actor.avatarUrl && (
            <button
              type="button"
              className="button text"
              disabled={busy}
              onClick={() => void save(null)}
            >
              Remove photo
            </button>
          )}
        </div>
        <small id="profile-photo-formats">
          JPEG, PNG or WebP · Up to 5 MiB · Cropped to a square
        </small>
      </div>
      <div role="status" className="photo-status">{status}</div>
      {error && <ErrorBox>{error}</ErrorBox>}
    </section>
  );
}
