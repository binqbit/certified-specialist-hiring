import { useEffect, useState } from 'react';
import type { ReactNode, RefObject } from 'react';
import {
  ChevronDown,
  LockKeyhole,
  MessagesSquare,
  type LucideIcon,
} from 'lucide-react';
import type { Actor } from '../../accounts/model';
import type { Proposal } from '../../marketplace/model';
import { useQuery } from '../../shared/api';
import { ErrorBox, Loading } from '../../shared/ui';
import { AgentActivity } from './AgentActivity';
import { NegotiationSettings } from './NegotiationSettings';
import { AgentDialogue } from './AgentDialogue';
import { SharedConversation } from './SharedConversation';
import type { AgentContext } from './context';
import { AgentQueue } from './AgentQueue';
import { NegotiationModel } from './NegotiationModel';
import './AgentNegotiation.css';

const hasModelGrant = (ctx: AgentContext) =>
  !!(ctx.modelNegotiation?.enabled || ctx.modelNegotiation?.authorizedModel);

function NegotiationPanel({
  group,
  panelRef,
  icon: Icon,
  label,
  attention,
  children,
}: {
  group: string;
  panelRef: RefObject<HTMLDetailsElement | null>;
  icon: LucideIcon;
  label: string;
  attention: string;
  children: ReactNode;
}) {
  const [visited, setVisited] = useState(false);
  return (
    <details
      name={group}
      ref={panelRef}
      className="agent-negotiation record-history"
      onToggle={(event) => {
        if (event.currentTarget.open) setVisited(true);
      }}
    >
      <summary>
        <Icon size={19} aria-hidden="true" />
        <span>{label}</span>
        {attention && <small>{attention}</small>}
        <ChevronDown
          className="disclosure-arrow"
          size={17}
          aria-hidden="true"
        />
      </summary>
      {visited && children}
    </details>
  );
}

export function AgentNegotiation({
  panelRef,
  conversationRef,
  proposal,
  actor,
  reloadProposal,
  onSettingsChange,
}: {
  conversationRef: RefObject<HTMLDetailsElement | null>;
  panelRef: RefObject<HTMLDetailsElement | null>;
  onSettingsChange: () => void;
  proposal: Proposal;
  actor: Actor;
  reloadProposal: () => void;
}) {
  const path = '/proposals/' + encodeURIComponent(proposal.id) + '/agent';
  const context = useQuery<AgentContext>(
    path + '/context',
    actor.id,
    hasModelGrant,
  );
  // The parent keys this workspace by participant and revision. Keep forms
  // mounted while refreshing that same snapshot so a reply cannot erase
  // unsaved limits in the other panel.
  const [lastSnapshot, setLastSnapshot] = useState<AgentContext>();
  useEffect(() => {
    if (context.data) setLastSnapshot(context.data);
  }, [context.data]);
  const ctx = context.error ? undefined : (context.data ?? lastSnapshot);
  const [settingsReset, setSettingsReset] = useState(0);
  const [activityVersion, setActivityVersion] = useState(0);
  const [notice, setNotice] = useState('');
  const group = 'discussion-' + proposal.id;
  const negotiating =
    proposal.status === 'quoted' || proposal.status === 'invited';
  const stale =
    !ctx ||
    ctx.revision !== proposal.revision ||
    ctx.status !== proposal.status;
  const questions =
    negotiating && ctx && !stale
      ? ctx.shared.clarifications.filter(
          (q) =>
            !q.answer &&
            q.askedBy !== actor.id &&
            q.proposalRevision === ctx.revision,
        ).length
      : 0;
  const reviews =
    negotiating && ctx && !stale
      ? ctx.ownerReviews.filter(
          (review) => review.proposalRevision === ctx.revision,
        ).length
      : 0;
  const feedback = context.error ? (
    <ErrorBox retry={context.reload}>{context.error}</ErrorBox>
  ) : !ctx ? (
    <Loading />
  ) : stale ? (
    <ErrorBox retry={reloadProposal} label="Refresh proposal">
      The proposal changed. Refresh to review the current revision.
    </ErrorBox>
  ) : null;
  function refresh() {
    context.reload();
    setActivityVersion((version) => version + 1);
    onSettingsChange();
  }
  return (
    <>
      <NegotiationPanel
        group={group}
        panelRef={conversationRef}
        icon={MessagesSquare}
        label="Shared proposal conversation"
        attention={
          questions
            ? `${questions} ${questions === 1 ? 'question' : 'questions'} for you`
            : ''
        }
      >
        {feedback}
        {ctx && !stale && (
          <SharedConversation
            actor={actor}
            ctx={ctx}
            path={path}
            refresh={refresh}
            reload={context.reload}
          />
        )}
      </NegotiationPanel>
      <NegotiationPanel
        group={group}
        panelRef={panelRef}
        icon={LockKeyhole}
        label={
          proposal.specialistId === actor.id
            ? 'Private agent settings and activity'
            : 'Private buyer agent settings and activity'
        }
        attention={
          reviews
            ? `${reviews} ${reviews === 1 ? 'decision' : 'decisions'} for you`
            : ''
        }
      >
        <div className="agent-content stack">
          {notice && <p role="status">{notice}</p>}
          {feedback}
          {ctx && !stale && (
            <>
              <AgentDialogue
                actor={actor}
                path={path}
                ctx={ctx}
                refresh={refresh}
              />
              <NegotiationSettings
                key={[
                  ctx.settings.policyRevision,
                  ctx.settings.mandateRevision,
                  settingsReset,
                ].join(':')}
                ctx={ctx}
                actor={actor}
                path={path}
                refresh={() => {
                  setSettingsReset((n) => n + 1);
                  context.reload();
                }}
                updated={(text) => {
                  setNotice(text);
                  refresh();
                }}
              />
            </>
          )}
          {ctx && (
            <NegotiationModel
              ctx={ctx}
              actor={actor}
              path={path}
              refresh={context.reload}
              stale={stale}
            />
          )}
          {ctx && (
            <AgentQueue
              key={activityVersion}
              actor={actor}
              proposalId={proposal.id}
              enabled={!!ctx.modelNegotiation?.enabled}
            />
          )}
          <AgentActivity key={activityVersion} path={path} actor={actor} />
        </div>
      </NegotiationPanel>
    </>
  );
}
