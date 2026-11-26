import { useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { LockKeyhole } from 'lucide-react';
import { message, useQuery, useWrite } from '../shared/api';
import type { Actor } from '../accounts/model';
import type { Brief } from './model';
import { go } from '../app/navigation';
import { BriefMatchingFields, emptyRequirements } from './MatchingFields';
import { BriefDraft } from '../agents/BriefDraft';
import { ProjectSources } from '../evidence/EvidenceList';
import type { DraftSuggestion } from '../agents/BriefDraft';
import { Back, ErrorBox, Field, Fields, GoLink, Loading, MoneyInput } from '../shared/ui';
import { ccd, dateLabel, micros, today, units } from '../shared/format';

export function BriefView({
  actor,
  id,
  edit,
  offer,
}: {
  actor: Actor;
  id: string;
  edit: boolean;
  offer?: string;
}) {
  const q = useQuery<Brief>('/briefs/' + id, actor.id);
  if (q.error) return <ErrorBox retry={q.reload}>{q.error}</ErrorBox>;
  if (!q.data) return <Loading />;
  const b = q.data;
  if (edit)
    return (
      <BriefForm actor={actor} saved={b} offer={offer} reload={q.reload} />
    );
  return (
    <>
      <Back to="/workspace/briefs">My briefs</Back>
      <article className="work-record">
        <header className="record-heading page-title">
          <span className="quiet">
            <LockKeyhole size={14} />
            Private brief · Revision {b.revision}
          </span>
          <h1>{b.title}</h1>
        </header>
        <div className="record-lead">
          <section className="record-reading stack">
            <div>
              <h2>Scope of work</h2>
              <p className="prose">{b.description}</p>
            </div>
            <div>
              <h2>Acceptance criteria</h2>
              <p className="prose">{b.criteria}</p>
            </div>
            <ProjectSources sources={b.requirements?.sharedEvidence} />
          </section>
          <aside className="record-actions">
            <h2>Brief details</h2>
            <dl className="facts">
              {b.targetBudgetMicroCcd && (
                <>
                  <dt>Private target budget</dt>
                  <dd>{ccd(b.targetBudgetMicroCcd)} CCD</dd>
                </>
              )}
              <dt>Private budget limit</dt>
              <dd>{ccd(b.budgetMicroCcd)} CCD</dd>
              {b.remainingBudgetMicroCcd < b.budgetMicroCcd && (
                <>
                  <dt>Available for new quotes</dt>
                  <dd>{ccd(b.remainingBudgetMicroCcd)} CCD</dd>
                </>
              )}
              <dt>Deadline (UTC)</dt>
              <dd>{dateLabel(b.deadline)}</dd>
            </dl>
            <div className="record-controls">
              <GoLink to={'/?brief=' + encodeURIComponent(b.id)}>
                Find a specialist
              </GoLink>
              <GoLink kind="secondary" to={'/briefs/' + b.id + '/edit'}>
                Edit brief
              </GoLink>
            </div>
          </aside>
        </div>
      </article>
    </>
  );
}
export function BriefForm({
  actor,
  saved,
  offer,
  reload,
}: {
  actor: Actor;
  saved?: Brief;
  offer?: string;
  reload?: () => void;
}) {
  const change = useWrite(actor);
  const form = useRef<HTMLFormElement>(null);
  const [inputError, setInputError] = useState('');
  const [deadline, setDeadline] = useState(saved?.deadline ?? '');
  const [requirements, setRequirements] = useState({
    ...emptyRequirements,
    ...saved?.requirements,
  });
  const returnId = new URLSearchParams(location.search).get('proposal');
  const returnProposal =
    saved && returnId && /^[A-Za-z0-9_-]+$/.test(returnId)
      ? '/proposals/' + returnId
      : null;
  const back =
    returnProposal ||
    (offer
      ? '/share/' + encodeURIComponent(offer) + (saved ? '?brief=' + encodeURIComponent(saved.id) : '')
      : saved
        ? '/briefs/' + saved.id
        : '/workspace/briefs');
  function applyDraft(draft: DraftSuggestion) {
    const suggestedDeadline = draft.deadline;
    if (suggestedDeadline) setDeadline((current) => current || suggestedDeadline);
    const fields = {
      title: draft.title,
      description: draft.description,
      criteria: draft.criteria,
      budget: draft.budgetMicroCcd == null ? null : units(draft.budgetMicroCcd),
    };
    for (const [name, suggestion] of Object.entries(fields)) {
      const field = form.current?.elements.namedItem(name);
      if ((field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement)
        && !field.value.trim() && suggestion) field.value = suggestion;
    }
    if (draft.estimatedMinutes != null) {
      setRequirements(current => ({
        ...current, estimatedMinutes: current.estimatedMinutes ?? draft.estimatedMinutes,
      }));
    }
  }
  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    setInputError('');
    const data = new FormData(e.currentTarget);
    try {
      const budget = micros(String(data.get('budget')));
      const target = data.get('target')
        ? micros(String(data.get('target')))
        : null;
      if (target !== null && target > budget)
        throw Error(
          'Your target budget must fit within your private budget limit.',
        );
      const brief = await change.write<Brief>(
        saved ? '/briefs/' + saved.id : '/briefs',
        {
          title: data.get('title'),
          description: data.get('description'),
          criteria: data.get('criteria'),
          budgetMicroCcd: budget,
          targetBudgetMicroCcd: target,
          deadline: data.get('deadline'),
          requirements,
          ...(saved ? { expectedRevision: saved.revision } : {}),
        },
        saved ? 'PUT' : 'POST',
      );
      if (brief)
        go(
          returnProposal ||
            (offer
              ? '/share/' + encodeURIComponent(offer) + '?brief=' + encodeURIComponent(brief.id)
              : '/briefs/' + brief.id),
        );
    } catch (error) {
      setInputError(message(error));
    }
  }
  return (
    <>
      <Back to={back}>
        {returnProposal
          ? 'Proposal details'
          : offer
            ? 'Share a brief'
            : 'My briefs'}
      </Back>
      <div className="page-title">
        <h1>{saved ? 'Edit brief' : 'Create a brief'}</h1>
        <p>Your brief stays private until you choose an offer and share it.</p>
      </div>
      {!saved && <BriefDraft actor={actor} apply={applyDraft} />}
      <form ref={form} className="form-panel workspace-form" onSubmit={submit}>
        <Fields>
          <Field label="Brief title">
            <input
              name="title"
              required
              maxLength={150}
              defaultValue={saved?.title}
              placeholder="e.g. Review a customer import file"
            />
          </Field>
          <Field label="Scope of work">
            <textarea
              name="description"
              rows={4}
              required
              maxLength={4000}
              defaultValue={saved?.description}
              placeholder="Describe the work and expected deliverables."
            />
          </Field>
          <Field label="Acceptance criteria">
            <textarea
              name="criteria"
              rows={3}
              required
              maxLength={4000}
              defaultValue={saved?.criteria}
              placeholder="How will you decide the work is complete?"
            />
          </Field>
          <div className="field-grid brief-terms">
            <Field
              label="Private target budget (CCD, optional)"
              help="Your preferred price, visible only to you."
            >
              <MoneyInput
                name="target"
                value={saved?.targetBudgetMicroCcd || undefined}
                required={false}
              />
            </Field>
            <Field
              label="Private budget limit (CCD)"
              help="Covers agreed work prices across this brief. You review dispute deposits and network fees separately at booking."
            >
              <MoneyInput name="budget" value={saved?.budgetMicroCcd} />
            </Field>
            <Field label="Deadline (UTC)" help="Through the end of this date.">
              <input
                type="date"
                name="deadline"
                min={today()}
                required
                value={deadline}
                onChange={(event) => setDeadline(event.target.value)}
              />
            </Field>
          </div>
          <BriefMatchingFields actor={actor} deadline={deadline} value={requirements} change={setRequirements} />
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
          <a className="button secondary" href={back}>
            Cancel
          </a>
          <button className="button primary" disabled={change.busy}>
            {change.busy ? 'Saving…' : 'Save private brief'}
          </button>
        </div>
      </form>
    </>
  );
}
