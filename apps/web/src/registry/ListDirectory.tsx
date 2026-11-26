import { useState, type FormEvent } from 'react';
import type { Actor } from '../accounts/model';
import { message, useQuery } from '../shared/api';
import { ErrorBox, Field, Fields, Loading } from '../shared/ui';
import { importList } from './model';
import type { ListReference } from './model';

export function ListDirectory({
  actor,
  choose,
}: {
  actor: Actor;
  choose: (list: ListReference) => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <details onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>Browse published auditor lists</summary>
      {open && <Directory actor={actor} choose={choose} />}
    </details>
  );
}
function Directory({
  actor,
  choose,
}: {
  actor: Actor;
  choose: (list: ListReference) => void;
}) {
  const [pages, setPages] = useState(['']);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);
  const path = '/registry/lists' + pages[pages.length - 1];
  const q = useQuery<{
    lists: (ListReference & { memberCount: number })[];
    more: boolean;
  }>(path, actor.id);
  async function lookup(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const data = new FormData(e.currentTarget);
    setError('');
    setLoading(true);
    try {
      choose(
        await importList(
          actor,
          String(data.get('address')),
          String(data.get('id')),
        ),
      );
      setPages(['']);
      q.reload();
    } catch (err) {
      setError(message(err));
    } finally {
      setLoading(false);
    }
  }
  const lists = q.data?.lists || [];
  return (
    <div className="stack compact">
      <p>
        Lists discovered by this workspace. You can also look up a published
        list directly.
      </p>
      {q.error ? (
        <ErrorBox retry={q.reload}>{q.error}</ErrorBox>
      ) : !q.data ? (
        <Loading />
      ) : lists.length ? (
        lists.map((l) => (
          <div className="snapshot" key={l.publisher + '/' + l.id}>
            <strong>{l.name}</strong>
            <p>
              {l.memberCount} members · ID {l.id} · revision {l.revision}
            </p>
            <p className="prose">{l.publisher}</p>
            <button
              type="button"
              className="button secondary fit"
              onClick={() => choose(l)}
            >
              Select {l.name}
            </button>
          </div>
        ))
      ) : (
        <p className="muted">No indexed lists on this page.</p>
      )}
      <div className="actions">
        {pages.length > 1 && (
          <button
            type="button"
            className="button secondary"
            onClick={() => setPages((p) => p.slice(0, -1))}
          >
            Previous lists
          </button>
        )}
        {q.data?.more && (
          <button
            type="button"
            className="button secondary"
            onClick={() => {
              const last = lists[lists.length - 1];
              setPages((p) => [
                ...p,
                '?' +
                  new URLSearchParams({
                    afterPublisher: last.publisher,
                    afterId: last.id,
                  }),
              ]);
            }}
          >
            Next lists
          </button>
        )}
      </div>
      <form className="stack compact" onSubmit={lookup}>
        <Fields>
          <Field label="Publisher to look up">
            <input required name="address" />
          </Field>
          <Field label="List ID to look up">
            <input required name="id" inputMode="numeric" pattern="[0-9]+" />
          </Field>
        </Fields>
        <button className="button secondary fit" disabled={loading}>
          Look up and select list
        </button>
      </form>
      {error && <ErrorBox>{error}</ErrorBox>}
    </div>
  );
}
