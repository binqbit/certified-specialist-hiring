import type { Actor } from '../../accounts/model';
import type { Proposal } from '../../marketplace/model';
import { useQuery } from '../../shared/api';
import { EvidenceList, proposalSourceProvenance, type ProposalSourceKind, type ResearchSource } from '../../evidence/EvidenceList';
import { ErrorBox, Loading } from '../../shared/ui';
import '../research.css';
import { ProposalResearch } from './ProposalResearch';

interface Assessment {
  role: 'client' | 'specialist';
  proposalRevision: number;
  checkedAt: string;
  finalizedBlock: string | null;
  recommendation: keyof typeof recommendations;
  summary: string;
  findings: {
    state: 'known' | 'blocker' | 'unknown';
    topic: string;
    detail: string;
  }[];
  sources: (Omit<ResearchSource, 'label' | 'provenance'> & {
    kind: ProposalSourceKind;
    suppliedBy?: 'client' | 'specialist';
    title: string;
  })[];
}

const recommendations = {
  discussTerms: 'Discuss terms',
  requestClarification: 'Clarify before proceeding',
  renegotiate: 'Revise the proposed terms',
  resolveBlockers: 'Resolve the outstanding requirements',
  reviewQuote: 'Review the current quote',
  closed: 'Negotiation closed',
};

const groups = [
  { state: 'blocker', label: 'What needs to change' },
  { state: 'unknown', label: 'What is still unknown' },
  { state: 'known', label: 'What is known' },
] as const;

export function ProposalAssessment({
  proposal,
  actor,
  showControls,
  showConversation,
  showActions,
  refreshProposal,
}: {
  proposal: Proposal;
  actor: Actor;
  showControls: () => void;
  showConversation: () => void;
  showActions: () => void;
  refreshProposal: () => void;
}) {
  const role = proposal.clientId === actor.id ? 'client' : 'specialist';
  const state = useQuery<Assessment>(
    '/proposals/' + encodeURIComponent(proposal.id) + '/agent/assessment',
    actor.id,
  );
  const result = state.data;
  const title =
    role === 'client' ? 'Your hiring assessment' : 'Your project assessment';
  const canQuote =
    role === 'specialist' &&
    (result?.recommendation === 'discussTerms' ||
      result?.recommendation === 'renegotiate');
  return (
    <section
      className="proposal-assessment record-reading record-history"
      aria-label={title}
    >
      <div className="section-head">
        <h2>{title}</h2>
        {result && (
          <button className="text-link" type="button" onClick={state.reload}>
            Refresh assessment
          </button>
        )}
      </div>
      {state.error ? (
        <ErrorBox retry={state.reload}>{state.error}</ErrorBox>
      ) : !result ? (
        <Loading />
      ) : result.role !== role ||
        result.proposalRevision !== proposal.revision ? (
        <ErrorBox retry={refreshProposal} label="Refresh proposal">
          The proposal changed. Refresh to review the current assessment.
        </ErrorBox>
      ) : (
        <>
          <p className="research-meta">
            Private to you · Revision {result.proposalRevision} · Checked{' '}
            <time dateTime={result.checkedAt}>
              {new Date(result.checkedAt).toLocaleString()}
            </time>
          </p>
          <div className="assessment-advice">
            <h3>{recommendations[result.recommendation]}</h3>
            <p>{result.summary}</p>
            {canQuote ? (
              <a
                className="text-link"
                href={
                  '/proposals/' + encodeURIComponent(proposal.id) + '/quote'
                }
              >
                {proposal.versions.length > 0
                  ? 'Open quote editor'
                  : 'Draft terms for this brief'}
              </a>
            ) : result.recommendation === 'reviewQuote' ? (
              <button className="text-link" type="button" onClick={showActions}>
                Review proposal actions
              </button>
            ) : result.recommendation === 'requestClarification' ||
              result.recommendation === 'resolveBlockers' ? (
              <button
                className="text-link"
                type="button"
                onClick={showConversation}
              >
                Open shared conversation
              </button>
            ) : (
              (result.recommendation === 'renegotiate' ||
                result.recommendation === 'discussTerms') && (
                <button
                  className="text-link"
                  type="button"
                  onClick={showControls}
                >
                  Open negotiation workspace
                </button>
              )
            )}
          </div>
          <div className="assessment-findings">
            {groups.map(({ state, label }) => {
              const findings = result.findings.filter((f) => f.state === state);
              return (
                findings.length > 0 && (
                  <section key={state}>
                    <h3>{label}</h3>
                    <ul>
                      {findings.map((f, i) => (
                        <li key={f.topic + i}>{f.detail}</li>
                      ))}
                    </ul>
                  </section>
                )
              );
            })}
          </div>
          {result.sources.length > 0 && (
            <details className="research-disclosure">
              <summary>
                Sources for this assessment ({result.sources.length})
              </summary>
              <EvidenceList
                label="Assessment sources"
                sources={result.sources.map((s) => ({
                  ...s,
                  label: s.title,
                  provenance: proposalSourceProvenance(s),
                }))}
              />
            </details>
          )}
          {(proposal.status === 'invited' || proposal.status === 'quoted') && (
            <ProposalResearch
              actor={actor}
              proposal={proposal}
              refreshProposal={refreshProposal}
            />
          )}
          {result.finalizedBlock && (
            <details className="research-disclosure">
              <summary>Finalized block</summary>
              <code>{result.finalizedBlock}</code>
            </details>
          )}
        </>
      )}
    </section>
  );
}
