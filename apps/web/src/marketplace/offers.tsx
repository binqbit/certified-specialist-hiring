import { useState } from 'react';
import type { FormEvent } from 'react';
import { Plus, Trash2 } from 'lucide-react';
import { message, useQuery, useWrite } from '../shared/api';
import { go } from '../app/navigation';
import { OfferMatchingFields } from './MatchingFields';
import type { Actor } from '../accounts/model';
import type { Offer } from './model';
import type { Qualification } from '../qualifications/model';
import { PortfolioPicker } from '../qualifications/portfolio';
import { Back, ErrorBox, Field, Fields, Loading, MoneyInput } from '../shared/ui';
import { micros } from '../shared/format';

export function EditOffer({ actor, id }: { actor: Actor; id: string }) {
  const q = useQuery<Offer>('/offers/' + id, actor.id);
  if (q.error) return <ErrorBox retry={q.reload}>{q.error}</ErrorBox>;
  if (!q.data) return <Loading />;
  if (q.data.ownerId !== actor.id)
    return <ErrorBox>This offer belongs to another specialist.</ErrorBox>;
  return <OfferForm actor={actor} saved={q.data} reload={q.reload} />;
}
export function OfferForm({
  actor,
  saved,
  reload,
}: {
  actor: Actor;
  saved?: Offer;
  reload?: () => void;
}) {
  const change = useWrite(actor);
  const [inputError, setInputError] = useState('');
  const [quals, setQuals] = useState<(Qualification & { key: string })[]>(
    () =>
      saved?.qualifications.map((q) => ({ ...q, key: crypto.randomUUID() })) ||
      [],
  );
  const [deadlineRates, setRates] = useState(saved?.deadlineRates ?? []);
  const [evidence, setEvidence] = useState(saved?.evidence ?? []);
  const [published, setPublished] = useState(saved?.published ?? false);
  function updateQual(key: string, field: keyof Qualification, value: string) {
    setQuals((old) =>
      old.map((q) => (q.key === key ? { ...q, [field]: value } : q)),
    );
  }
  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    setInputError('');
    const data = new FormData(e.currentTarget);
    try {
      const offer = await change.write<Offer>(
        saved ? '/offers/' + saved.id : '/offers',
        {
          title: data.get('title'),
          specialty: data.get('specialty'),
          description: data.get('description'),
          hourlyRateMicroCcd: micros(String(data.get('rate'))),
          qualifications: quals.map(({ title, issuer, url, policyId }) => ({
            title,
            issuer,
            url,
            ...(policyId ? { policyId } : {}),
          })),
          published,
          deadlineRates: [...deadlineRates].sort(
            (a, b) => a.withinDays - b.withinDays,
          ),
          evidence,
          ...(saved ? { expectedRevision: saved.revision } : {}),
        },
        saved ? 'PUT' : 'POST',
      );
      if (offer) go('/workspace/offers');
    } catch (error) {
      setInputError(message(error));
    }
  }
  return (
    <>
      <Back to="/workspace/offers">My offers</Back>
      <div className="page-title">
        <h1>{saved ? 'Edit offer' : 'Create an offer'}</h1>
        <p>
          Describe your service and give clients sources for your
          qualifications.
        </p>
      </div>
      <form className="form-panel workspace-form" onSubmit={submit}>
        <Fields>
          <Field label="Service title">
            <input
              name="title"
              required
              maxLength={150}
              defaultValue={saved?.title}
            />
          </Field>
          <div className="field-grid">
            <Field label="Specialty">
              <input
                name="specialty"
                required
                maxLength={80}
                defaultValue={saved?.specialty}
              />
            </Field>
            <Field label="Hourly rate (CCD)">
              <MoneyInput name="rate" value={saved?.hourlyRateMicroCcd} />
            </Field>
          </div>
          <Field label="Service description">
            <textarea
              name="description"
              rows={4}
              required
              maxLength={4000}
              defaultValue={saved?.description}
            />
          </Field>
          <section>
            <h2>Qualifications</h2>
            <p className="muted">
              Clients see these as self-declared claims and can inspect each
              source.
            </p>
            {actor.id.startsWith('wallet:testnet:') && quals.length < 16 && (
              <PortfolioPicker
                account={actor.id.slice('wallet:testnet:'.length)}
                used={
                  new Set(
                    quals.flatMap((q) => (q.policyId ? [q.policyId] : [])),
                  )
                }
                onAdd={(q) =>
                  setQuals((old) => [
                    ...old,
                    { ...q, key: crypto.randomUUID() },
                  ])
                }
              />
            )}
            {quals.map((q, i) => (
              <fieldset className="qual-field" key={q.key}>
                <legend>Qualification {i + 1}</legend>
                <Fields>
                  <Field label="Qualification title">
                    <input
                      required
                      maxLength={150}
                      value={q.title}
                      onChange={(e) =>
                        updateQual(q.key, 'title', e.target.value)
                      }
                    />
                  </Field>
                  <Field label="Issuer">
                    <input
                      required
                      maxLength={150}
                      value={q.issuer}
                      onChange={(e) =>
                        updateQual(q.key, 'issuer', e.target.value)
                      }
                    />
                  </Field>
                  <Field label="Source URL">
                    <input
                      type="url"
                      required
                      pattern="https://.+"
                      maxLength={2048}
                      placeholder="https://"
                      value={q.url}
                      onChange={(e) => updateQual(q.key, 'url', e.target.value)}
                    />
                  </Field>
                  <Field
                    label="Web3 ID policy ID (optional)"
                    help="Enter the published 64-character policy ID to make this qualification selectable for a wallet booking."
                  >
                    <input
                      value={q.policyId || ''}
                      pattern="[0-9a-f]{64}"
                      maxLength={64}
                      onChange={(e) =>
                        updateQual(
                          q.key,
                          'policyId',
                          e.target.value.trim().toLowerCase(),
                        )
                      }
                    />
                  </Field>
                  <button
                    type="button"
                    className="button secondary fit"
                    onClick={() =>
                      setQuals((qs) => qs.filter((x) => x.key !== q.key))
                    }
                  >
                    <Trash2 size={14} />
                    Remove qualification
                  </button>
                </Fields>
              </fieldset>
            ))}
            <button
              type="button"
              disabled={quals.length >= 16}
              className="button secondary"
              onClick={() =>
                setQuals([
                  ...quals,
                  { key: crypto.randomUUID(), title: '', issuer: '', url: '' },
                ])
              }
            >
              <Plus size={15} />
              Add qualification
            </button>
          </section>
          <OfferMatchingFields actor={actor}
            rates={deadlineRates}
            changeRates={setRates}
            evidence={evidence}
            changeEvidence={setEvidence}
          />
          <label className="check-box">
            <input
              type="checkbox"
              checked={published}
              onChange={(e) => setPublished(e.target.checked)}
            />
            <span>
              <strong>Publish in directory</strong>
              <small>
                Published offers and their qualifications are visible to
                everyone.
              </small>
            </span>
          </label>
        </Fields>
        {(inputError || change.error) && (
          <ErrorBox
            retry={change.conflict ? reload : undefined}
            label="Discard edits and reload"
          >
            {inputError || change.error}
          </ErrorBox>
        )}
        <div className="form-actions">
          <a className="button secondary" href="/workspace/offers">
            Cancel
          </a>
          <button className="button primary" disabled={change.busy}>
            {change.busy
              ? 'Saving…'
              : published
                ? 'Save published offer'
                : 'Save draft'}
          </button>
        </div>
      </form>
    </>
  );
}
