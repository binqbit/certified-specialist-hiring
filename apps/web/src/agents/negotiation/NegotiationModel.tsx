import type { Actor } from '../../accounts/model';
import { useWrite } from '../../shared/api';
import type { AgentContext } from './context';
import { ErrorBox } from '../../shared/ui';

export function NegotiationModel({
  ctx,
  path,
  actor,
  refresh,
  stale,
}: {
  ctx: AgentContext;
  path: string;
  actor: Actor;
  refresh: () => void;
  stale: boolean;
}) {
  const change = useWrite(actor);
  const model = ctx.modelNegotiation;
  if (!model) return null;
  const { enabled, remainingTurns, availableModel, authorizedModel } = model;
  const paused = !enabled && !!authorizedModel;
  const settings = ctx.settings;
  const open = ctx.status === 'invited' || ctx.status === 'quoted';
  const granted =
    (settings.canClarify || settings.canProposeQuote) &&
    Date.parse(settings.expiresAt ?? '') > Date.now();
  async function toggle(start: boolean) {
    const updated = await change.write(path + '/model', {
      enabled: start,
      ...(start && { expectedModel: availableModel }),
      expectedProposalRevision: ctx.revision,
      expectedPolicyRevision: settings.policyRevision,
      expectedMandateRevision: settings.mandateRevision,
    });
    if (updated) refresh();
  }
  if (!enabled && !paused && !open) return null;
  return (
    <section className="stack compact" aria-label="AI negotiation">
      <h3>AI negotiation</h3>
      {enabled || paused ? (
        <>
          <p role="status">
            {paused && availableModel
              ? `Paused · You authorized ${authorizedModel}. The worker now uses ${availableModel}. Stop this session to choose the new model.`
              : availableModel
                ? `Active · ${availableModel} · ${remainingTurns} ${remainingTurns === 1 ? 'turn' : 'turns'} remaining`
                : 'The agent is enabled, but the AI worker is currently unavailable.'}
          </p>
          <button
            type="button"
            className="button secondary fit"
            disabled={change.busy}
            onClick={() => toggle(false)}
          >
            Stop AI negotiation
          </button>
        </>
      ) : !availableModel ? (
        <p className="muted">
          AI negotiation is currently unavailable.{' '}
          <button type="button" className="text-link" onClick={refresh}>
            Check availability
          </button>
        </p>
      ) : (
        <>
          <p>
            OpenAI ({availableModel}) can choose up to three negotiation turns
            for you using the shared brief, quotes, answers, evidence about the
            work, and your private limits
            {ctx.role === 'client' ? ', including your budget' : ''}. Your agent
            can share questions and numeric terms within your permissions. Both
            people approve the final terms.
          </p>
          {!granted && (
            <p className="muted">
              Set your limits and enable quote or clarification permission to
              start.
            </p>
          )}
          <button
            type="button"
            className="button secondary fit"
            disabled={!granted || stale || change.busy || change.conflict}
            onClick={() => toggle(true)}
          >
            Start AI negotiation
          </button>
        </>
      )}
      {change.error && (
        <ErrorBox
          retry={
            change.conflict
              ? () => {
                  change.resetError();
                  refresh();
                }
              : undefined
          }
          label="Refresh settings"
        >
          {change.error}
        </ErrorBox>
      )}
    </section>
  );
}
