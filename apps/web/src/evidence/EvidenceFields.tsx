import { useState } from 'react';
import { useWrite } from '../shared/api';
import type { Actor } from '../accounts/model';
import type { EvidenceSource, GitHubObservation, WebpageObservation } from './model';
import { CheckedPage, SourceObservation } from './EvidenceList';
import { safeSource } from './source-url';
import { Field } from '../shared/ui';
import { today } from '../shared/format';

const githubRecordUrl =
  /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+(?:\/pull\/[1-9]\d*)?\/?$/i;

function GitHubCheck({
  actor,
  source,
  attach,
}: {
  actor: Actor;
  source: EvidenceSource;
  attach: (observation?: GitHubObservation) => void;
}) {
  const action = useWrite(actor);
  const [preview, setPreview] = useState<GitHubObservation>();
  const checked = preview ?? source.github;

  async function check() {
    const result = await action.write<GitHubObservation>('/evidence/github', {
      url: source.url,
    });
    if (result) setPreview(result);
  }

  return (
    <div className="stack compact">
      {checked && <SourceObservation github={checked} />}
      <p className="muted">
        Check this public repository or pull request with GitHub. You choose
        whether to include its record when you save.
      </p>
      <div className="inline-links">
        <button
          type="button"
          className="button secondary fit"
          disabled={action.busy}
          onClick={check}
        >
          {action.busy
            ? 'Checking GitHub…'
            : checked
              ? 'Check GitHub again'
              : 'Check with GitHub'}
        </button>
        {preview && preview.id !== source.github?.id && (
          <button
            type="button"
            className="button secondary fit"
            onClick={() => {
              attach(preview);
              setPreview(undefined);
            }}
          >
            Include checked record
          </button>
        )}
        {source.github && (
          <button
            type="button"
            className="text-link"
            onClick={() => {
              attach();
              setPreview(undefined);
            }}
          >
            Remove checked record
          </button>
        )}
      </div>
      {action.error && <p role="alert">{action.error}</p>}
    </div>
  );
}

function PublicPageCheck({
  actor,
  source,
  attach,
}: {
  actor: Actor;
  source: EvidenceSource;
  attach: (page?: WebpageObservation) => void;
}) {
  const action = useWrite(actor);
  const [preview, setPreview] = useState<WebpageObservation>();
  const [empty, setEmpty] = useState(false);
  const displayed = preview ?? source.webpage;
  async function check() {
    setPreview(undefined);
    setEmpty(false);
    const result = await action.write<WebpageObservation>('/evidence/webpage', {
      url: source.url,
    });
    if (result?.excerpt?.trim()) setPreview(result);
    else if (result) setEmpty(true);
  }
  return (
    <div className="stack compact">
      <p className="muted">
        Let Certified visit this public URL and retrieve a text excerpt. Review
        the passage before including it with your source.
      </p>
      <div className="inline-links">
        <button
          type="button"
          className="button secondary fit"
          disabled={action.busy}
          onClick={check}
        >
          {action.busy
            ? 'Reading public page…'
            : displayed
              ? 'Check public page again'
              : 'Check public page'}
        </button>
        {source.webpage && (
          <button
            type="button"
            className="text-link"
            onClick={() => {
              attach();
              setPreview(undefined);
            }}
          >
            Remove checked page
          </button>
        )}
      </div>
      {(action.error || empty) && (
        <p role="alert">
          {action.error ||
            'No usable text was found on this page. You can still save the source link.'}
        </p>
      )}
      {displayed && (
        <div className="source-preview stack compact" aria-live="polite">
          <CheckedPage page={displayed} />
          {preview && preview.id !== source.webpage?.id ? (
            <div className="inline-links">
              <button
                type="button"
                className="button secondary fit"
                onClick={() => {
                  attach(preview);
                  setPreview(undefined);
                }}
              >
                Include checked page
              </button>
              <button
                type="button"
                className="text-link"
                onClick={() => setPreview(undefined)}
              >
                Discard preview
              </button>
            </div>
          ) : (
            <span className="research-meta">Included with this source</span>
          )}
        </div>
      )}
    </div>
  );
}

function SourceChecks({
  actor,
  source,
  edit,
}: {
  actor: Actor;
  source: EvidenceSource;
  edit: (patch: Partial<EvidenceSource>) => void;
}) {
  const pageCheck = (
    <PublicPageCheck
      actor={actor}
      source={source}
      attach={(webpage) =>
        edit({
          webpage,
          title: source.title || webpage?.title.slice(0, 160) || '',
        })
      }
    />
  );
  if (!githubRecordUrl.test(source.url)) return pageCheck;
  return (
    <div className="stack compact">
      <GitHubCheck
        actor={actor}
        source={source}
        attach={(github) => edit({ github })}
      />
      <details className="research-disclosure">
        <summary>
          {source.webpage
            ? 'Included public page'
            : 'Read text from the public page'}
        </summary>
        {pageCheck}
      </details>
    </div>
  );
}

export function EvidenceFields({
  actor,
  context,
  items,
  change,
}: {
  actor: Actor;
  context: 'offer' | 'brief';
  items: EvidenceSource[];
  change: (items: EvidenceSource[]) => void;
}) {
  function edit(index: number, patch: Partial<EvidenceSource>) {
    change(
      items.map((item, i) => (i === index ? { ...item, ...patch } : item)),
    );
  }

  return (
    <section className="stack compact">
      <h3>
        {context === 'offer' ? 'Portfolio and experience' : 'Project sources'}
      </h3>
      <p className="muted">
        {context === 'offer'
          ? 'Add work samples you can share publicly. Describe your own role and what you delivered.'
          : 'Choose materials you can share with an invited specialist. Describe what each source establishes about the project.'}
      </p>
      {items.map((item, index) => (
        <fieldset key={index} className="qual-field">
          <legend>Source {index + 1}</legend>
          <Field label="What the source documents">
            <input
              required
              maxLength={160}
              value={item.title}
              onChange={(e) => edit(index, { title: e.target.value })}
            />
          </Field>
          <Field label="HTTPS source URL">
            <input
              required
              type="url"
              pattern="https://.+"
              maxLength={2048}
              value={item.url}
              onChange={(e) =>
                edit(index, {
                  url: e.target.value,
                  github: undefined,
                  webpage: undefined,
                })
              }
            />
          </Field>
          {safeSource(item.url) && (
            <SourceChecks
              key={actor.id + ':' + item.url}
              actor={actor}
              source={item}
              edit={(patch) => edit(index, patch)}
            />
          )}
          <Field label="Date you checked the source">
            <input
              required
              type="date"
              max={today()}
              value={item.observedOn}
              onChange={(e) => edit(index, { observedOn: e.target.value })}
            />
          </Field>
          <Field label="Your role (optional)">
            <input
              maxLength={120}
              value={item.role ?? ''}
              onChange={(e) =>
                edit(index, { role: e.target.value || undefined })
              }
            />
          </Field>
          <Field label="Your contribution (optional)">
            <textarea
              rows={2}
              maxLength={800}
              value={item.contribution ?? ''}
              onChange={(e) =>
                edit(index, { contribution: e.target.value || undefined })
              }
            />
          </Field>
          <Field
            label="Excerpt from the source (optional)"
            help="Include a passage you have permission to share. It will be attributed to you as the person supplying it."
          >
            <textarea
              rows={3}
              maxLength={1200}
              value={item.excerpt ?? ''}
              onChange={(e) =>
                edit(index, { excerpt: e.target.value || undefined })
              }
            />
          </Field>
          <button
            type="button"
            className="text-link"
            onClick={() => change(items.filter((_, i) => i !== index))}
          >
            Remove source
          </button>
        </fieldset>
      ))}
      {items.length < 16 && (
        <button
          type="button"
          className="button secondary fit"
          onClick={() =>
            change([...items, { title: '', url: '', observedOn: today() }])
          }
        >
          Add evidence source
        </button>
      )}
    </section>
  );
}
