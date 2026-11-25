import { useState, type FormEvent } from 'react';
import type { Actor } from '../../accounts/model';
import { useQuery, useWrite } from '../../shared/api';
import { ChoiceField } from '../../shared/ChoiceField';
import { ErrorBox, Loading } from '../../shared/ui';
import { safeSource } from '../../evidence/source-url';
import { topics, questionChoices, type AgentContext } from './context';
import { ClarificationReply } from './ClarificationReply';

function AskQuestion({
  ctx,
  actor,
  path,
  refresh,
}: {
  ctx: AgentContext;
  actor: Actor;
  path: string;
  refresh: () => void;
}) {
  const action = useWrite(actor);
  const available = questionChoices(
    ctx.role,
    ctx.revision,
    actor.id,
    ctx.shared.clarifications,
  );
  const [topic, setTopic] = useState('');
  const [details, setDetails] = useState('');
  if (available.length === 0) return null;
  const selected = available.some((option) => option.value === topic)
    ? topic
    : '';
  async function ask(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selected) return;
    const result = await action.write(path + '/clarifications', {
      expectedProposalRevision: ctx.revision,
      topic: selected,
      questionText: details.trim() || null,
    });
    if (result) {
      setDetails('');
      refresh();
    }
  }
  return (
    <form className="stack compact" onSubmit={ask}>
      <ChoiceField
        label="Ask the other participant"
        value={selected}
        options={available}
        onChange={setTopic}
      />
      {selected && (
        <label className="field">
          Question details (optional)
          <textarea
            maxLength={1200}
            rows={2}
            value={details}
            onChange={(event) => setDetails(event.target.value)}
          />
        </label>
      )}
      <button
        className="button secondary fit"
        type="submit"
        disabled={!selected || action.busy || action.conflict}
      >
        {action.busy ? 'Sharing question…' : 'Share question'}
      </button>
      {action.error && (
        <ErrorBox retry={action.conflict ? refresh : undefined}>
          {action.error}
        </ErrorBox>
      )}
    </form>
  );
}

export function SharedConversation({
  actor,
  proposalId,
  revision,
  refreshProposal,
  onShared,
}: {
  actor: Actor;
  proposalId: string;
  revision: number;
  refreshProposal: () => void;
  onShared: () => void;
}) {
  const path = '/proposals/' + encodeURIComponent(proposalId) + '/agent';
  const query = useQuery<AgentContext>(path + '/context', actor.id);
  if (query.error)
    return <ErrorBox retry={query.reload}>{query.error}</ErrorBox>;
  const ctx = query.data;
  if (!ctx) return <Loading />;
  if (ctx.revision !== revision)
    return (
      <ErrorBox retry={refreshProposal} label="Refresh proposal">
        The proposal changed. Refresh before sharing a question or reply.
      </ErrorBox>
    );
  const counterpart = ctx.role === 'client' ? 'Specialist' : 'Client';
  const open = ctx.status === 'quoted' || ctx.status === 'invited';
  function refresh() {
    query.reload();
    onShared();
  }
  return (
    <div className="agent-content stack">
      <div className="section-head">
        <p>Both participants can read the questions and replies.</p>
        <button className="text-link" type="button" onClick={query.reload}>
          Refresh conversation
        </button>
      </div>
      {ctx.shared.clarifications.length === 0 && (
        <p className="muted">No questions yet.</p>
      )}
      {ctx.shared.clarifications.length > 0 && (
        <section className="stack compact">
          <h3>Shared clarifications</h3>
          {ctx.shared.clarifications.map((q) => {
            const url = safeSource(q.sourceUrl);
            const current = q.proposalRevision === ctx.revision;
            const mine = q.askedBy === actor.id;
            return (
              <div key={q.id} className="shared-question">
                <p className="research-meta">
                  {mine
                    ? q.humanQuestion
                      ? 'You asked'
                      : 'Your agent asked'
                    : counterpart +
                      (q.humanQuestion ? ' asked' : ' agent asked')}{' '}
                  · Revision {q.proposalRevision}
                </p>
                <h4>{topics[q.topic]}</h4>
                {q.questionText && <p className="prose">{q.questionText}</p>}
                {q.answer ? (
                  <div className="clarification-answer">
                    <p>
                      <strong>
                        {
                          {
                            confirmed: 'Confirmed',
                            needsRevision: 'Revision requested',
                            notKnown: 'Still unknown',
                          }[q.answer]
                        }
                      </strong>
                      {q.answeredBy && (
                        <>
                          {' '}
                          ·{' '}
                          {q.answeredBy === actor.id
                            ? q.humanReply
                              ? 'Your reply'
                              : 'Your agent'
                            : q.humanReply
                              ? counterpart + ' reply'
                              : counterpart + ' agent'}
                        </>
                      )}
                    </p>
                    {q.note && <p className="prose">{q.note}</p>}
                    {url && (
                      <a
                        className="text-link"
                        href={url}
                        target="_blank"
                        rel="noreferrer"
                      >
                        Open shared source ↗
                      </a>
                    )}
                    {q.answeredAt && (
                      <small className="research-meta">
                        <time dateTime={q.answeredAt}>
                          {new Date(q.answeredAt).toLocaleString()}
                        </time>
                      </small>
                    )}
                  </div>
                ) : (
                  <p className="muted">
                    {!current || !open
                      ? 'Superseded'
                      : mine
                        ? 'Awaiting reply'
                        : 'Your reply is requested'}
                  </p>
                )}
                {!q.answer && !mine && current && open && (
                  <ClarificationReply
                    actor={actor}
                    path={path}
                    revision={ctx.revision}
                    questionId={q.id}
                    refresh={refresh}
                  />
                )}
              </div>
            );
          })}
        </section>
      )}
      {open && (
        <AskQuestion ctx={ctx} actor={actor} path={path} refresh={refresh} />
      )}
    </div>
  );
}
