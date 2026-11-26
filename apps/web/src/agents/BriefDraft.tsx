import './BriefDraft.css';
import { useState } from 'react';
import type { FormEvent } from 'react';
import { useQuery, useWrite } from '../shared/api';
import type { Actor } from '../accounts/model';
import { ccd, dateLabel } from '../shared/format';
import { ErrorBox, Field, Loading } from '../shared/ui';

export interface DraftSuggestion {
  title: string;
  description: string;
  criteria: string;
  estimatedMinutes: number | null;
  effortRange?: { min: number; max: number } | null;
  suggestedProgrammes?: {
    programmeId: string;
    title: string;
    issuer: string;
    sourceUrl: string;
    rationale: string;
  }[];
  budgetMicroCcd: number | null;
  deadline: string | null;
  questions: string[];
}
interface DraftState {
  jobId: string | null;
  availableModel: string | null;
  status:
    | 'idle'
    | 'pending'
    | 'running'
    | 'completed'
    | 'failed'
    | 'unavailable';
  draft: DraftSuggestion | null;
}
const path = '/agent/brief-draft';
const active = (state: DraftState) =>
  state.status === 'pending' || state.status === 'running';

function RequestDraft({
  actor,
  description,
  setDescription,
  model,
  refresh,
}: {
  actor: Actor;
  description: string;
  setDescription: (s: string) => void;
  model: string;
  refresh: () => void;
}) {
  const action = useWrite(actor);
  async function submit(event: FormEvent) {
    event.preventDefault();
    const job = await action.write<{ jobId: string }>(path, {
      description: description.trim(),
      expectedModel: model,
    });
    if (job) refresh();
  }
  return (
    <form className="fields" onSubmit={submit}>
      <Field
        label="What do you need done?"
        help={`Your description will be sent to OpenAI (${model}) to suggest a private brief.`}
      >
        <textarea
          required
          rows={3}
          maxLength={4000}
          value={description}
          onChange={(event) => setDescription(event.target.value)}
          placeholder="Describe the task, your deadline and any budget you have in mind."
        />
      </Field>
      <button
        type="submit"
        className="button secondary fit"
        disabled={action.busy || action.conflict || !description.trim()}
      >
        {action.busy ? 'Requesting draft…' : 'Generate brief draft'}
      </button>
      {action.error && (
        <ErrorBox
          retry={action.conflict ? refresh : undefined}
          label="Refresh draft settings"
        >
          {action.error}
        </ErrorBox>
      )}
    </form>
  );
}

function DraftPanel({
  actor,
  apply,
  description,
  setDescription,
  applied,
  setApplied,
}: {
  actor: Actor;
  apply: (draft: DraftSuggestion) => void;
  description: string;
  setDescription: (value: string) => void;
  applied: string | null;
  setApplied: (jobId: string | null) => void;
}) {
  const result = useQuery<DraftState>(path, actor.id, active);
  if (result.error)
    return <ErrorBox retry={result.reload}>{result.error}</ErrorBox>;
  const state = result.data;
  if (!state) return <Loading />;
  if (active(state))
    return (
      <p role="status">
        {!state.availableModel
          ? 'Waiting for the AI worker to return. You can still fill in your brief below.'
          : state.status === 'pending'
            ? 'Your draft is queued.'
            : 'Preparing your brief draft…'}
      </p>
    );
  const draft = state.status === 'completed' && state.draft;
  return (
    <div className="stack compact">
      {state.status === 'failed' && (
        <p role="alert">
          Your draft could not be generated. You can try again or fill in the
          brief below.
        </p>
      )}
      {state.status === 'unavailable' && state.availableModel && (
        <p role="status">
          AI was unavailable during your last request. You can generate a new
          draft.
        </p>
      )}
      {draft && (
        <section className="stack compact">
          <h3>Suggested brief</h3>
          <dl className="facts">
            <dt>Title</dt>
            <dd>{draft.title}</dd>
            <dt>Scope</dt>
            <dd>{draft.description}</dd>
            <dt>Acceptance criteria</dt>
            <dd>{draft.criteria}</dd>
            {draft.estimatedMinutes != null && (
              <>
                <dt>Estimated effort</dt>
                <dd>
                  {draft.estimatedMinutes} minutes
                  {draft.effortRange &&
                    draft.effortRange.min !== draft.effortRange.max &&
                    ` (estimated range ${draft.effortRange.min}–${draft.effortRange.max} minutes)`}
                </dd>
              </>
            )}
            {draft.budgetMicroCcd != null && (
              <>
                <dt>Budget limit</dt>
                <dd>{ccd(draft.budgetMicroCcd)} CCD</dd>
              </>
            )}
            {draft.deadline && (
              <>
                <dt>Deadline</dt>
                <dd>{dateLabel(draft.deadline)} UTC</dd>
              </>
            )}
          </dl>
          {!!draft.suggestedProgrammes?.length && (
            <section>
              <h4>Qualifications to consider</h4>
              <p className="muted">
                These suggestions are optional. You choose any required
                programme when setting the brief’s requirements.
              </p>
              <ul>
                {draft.suggestedProgrammes.map((p) => (
                  <li key={p.programmeId}>
                    <a
                      className="text-link"
                      href={p.sourceUrl}
                      target="_blank"
                      rel="noreferrer"
                    >
                      {p.title}
                    </a>{' '}
                    · {p.issuer}
                    <p>{p.rationale}</p>
                  </li>
                ))}
              </ul>
            </section>
          )}
          {draft.questions.length > 0 && (
            <div>
              <h4>Details to clarify</h4>
              <ul>
                {draft.questions.map((question, i) => (
                  <li key={i}>{question}</li>
                ))}
              </ul>
            </div>
          )}
          <button
            type="button"
            className="button secondary fit"
            onClick={() => {
              apply(draft);
              setApplied(state.jobId);
            }}
          >
            Fill empty brief fields
          </button>
          {state.jobId && applied === state.jobId && (
            <p role="status">
              Suggestions applied to empty fields. Review the brief below before
              saving.
            </p>
          )}
        </section>
      )}
      {state.availableModel ? (
        <RequestDraft
          actor={actor}
          description={description}
          setDescription={setDescription}
          model={state.availableModel}
          refresh={result.reload}
          key={state.jobId}
        />
      ) : (
        <p className="muted">
          AI drafting is currently unavailable. You can fill in your brief
          below.{' '}
          <button type="button" className="text-link" onClick={result.reload}>
            Check availability
          </button>
        </p>
      )}
    </div>
  );
}

export function BriefDraft({
  actor,
  apply,
}: {
  actor: Actor;
  apply: (draft: DraftSuggestion) => void;
}) {
  const [open, setOpen] = useState(false);
  const [description, setDescription] = useState('');
  const [applied, setApplied] = useState<string | null>(null);
  return (
    <details
      className="record-reading record-history brief-draft"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>Draft from a description</summary>
      {open && (
        <DraftPanel
          actor={actor}
          apply={apply}
          description={description}
          setDescription={setDescription}
          applied={applied}
          setApplied={setApplied}
        />
      )}
    </details>
  );
}
