import { useState } from 'react';
import { useQuery, useWrite } from '../../shared/api';
import { type Actor } from '../../accounts/model';
import { type Proposal } from '../../marketplace/model';
import { EvidenceList, proposalSourceProvenance, type ProposalSourceKind, type ResearchSource } from '../../evidence/EvidenceList';
import { ErrorBox, Loading } from '../../shared/ui';

interface Source extends Omit<ResearchSource, 'label'> {
  kind: ProposalSourceKind;
  title: string;
  suppliedBy?: 'client' | 'specialist';
}
interface Research {
  proposalRevision: number;
  status:
    | 'idle'
    | 'pending'
    | 'running'
    | 'completed'
    | 'stale'
    | 'failed'
    | 'unavailable';
  availableModel: string | null;
  jobId: string | null;
  model?: string | null;
  checkedAt?: string | null;
  report?: {
    role: 'client' | 'specialist';
    summary: string;
    alignments: { briefExcerpt: string; source: Source }[];
    unansweredBriefPoints: string[];
  };
}

const processing = (r: Research) =>
  r.status === 'pending' || r.status === 'running';

type Props = { actor: Actor; proposal: Proposal; refreshProposal: () => void };

function Results({
  actor,
  proposal,
  refreshProposal,
  refreshResearch,
}: Props & {
  refreshResearch: () => void;
}) {
  const path =
    '/proposals/' + encodeURIComponent(proposal.id) + '/agent/research';
  const state = useQuery<Research>(path, actor.id, processing);
  const mutation = useWrite(actor);
  const data = state.data;
  if (state.error)
    return <ErrorBox retry={state.reload}>{state.error}</ErrorBox>;
  if (!data) return <Loading />;
  if (data.proposalRevision !== proposal.revision)
    return (
      <ErrorBox retry={refreshProposal} label="Refresh proposal">
        The proposal changed. Open its current revision to review the evidence.
      </ErrorBox>
    );
  const working = processing(data);
  const report =
    data.status === 'completed' &&
    data.report?.role ===
      (actor.id === proposal.clientId ? 'client' : 'specialist')
      ? data.report
      : null;
  async function request() {
    const response = await mutation.write(path, {
      expectedProposalRevision: proposal.revision,
      expectedModel: data?.availableModel,
    });
    if (response) state.reload();
  }

  return (
    <div className="stack compact">
      {report && (
        <>
          <p>{report.summary}</p>
          {data.checkedAt && (
            <p className="muted">
              Reviewed {new Date(data.checkedAt).toLocaleString()} · revision{' '}
              {data.proposalRevision} · {data.model}
            </p>
          )}
          {report.alignments.length > 0 ? (
            <section>
              <h4>Sources for this scope</h4>
              {report.alignments.map(({ briefExcerpt, source }, index) => (
                <div key={index}>
                  <blockquote>{briefExcerpt}</blockquote>
                  <EvidenceList
                    label="Supporting source"
                    sources={[{ ...source, label: source.title, provenance: proposalSourceProvenance(source) }]}
                  />
                </div>
              ))}
            </section>
          ) : (
            <p>
              The available sources establish no direct match with the requested
              work.
            </p>
          )}
          {!!report.unansweredBriefPoints.length && (
            <section>
              <h4>Points to clarify</h4>
              <ul>
                {report.unansweredBriefPoints.map((point, index) => (
                  <li key={index}>{point}</li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
      {data.status === 'stale' && (
        <p role="status">
          The terms or evidence changed. Run a new comparison to use the current
          information.
        </p>
      )}
      {data.status === 'failed' && (
        <p role="alert">
          The comparison could not be completed. You can retry.
        </p>
      )}
      {data.status === 'unavailable' && data.availableModel && (
        <p role="status">
          The selected model was unavailable for the previous request.
        </p>
      )}
      {working ? (
        <p role="status">
          {data.availableModel
            ? 'Comparing the project and its evidence…'
            : 'Waiting for the research worker…'}
        </p>
      ) : data.availableModel ? (
        <>
          <p className="muted">
            OpenAI ({data.availableModel}) receives excerpts of the shared
            scope, project sources and portfolio, and findings for your role.
            This private comparison grants no authority to negotiate.
          </p>
          <button
            type="button"
            className="button secondary fit"
            disabled={mutation.busy || mutation.conflict}
            onClick={request}
          >
            {mutation.busy
              ? 'Requesting comparison…'
              : data.status === 'idle'
                ? 'Compare evidence with AI'
                : 'Run comparison again'}
          </button>
        </>
      ) : (
        <p className="muted">
          AI research is currently unavailable.{' '}
          <button type="button" className="text-link" onClick={state.reload}>
            Check availability
          </button>
        </p>
      )}
      {mutation.error && (
        <ErrorBox
          retry={mutation.conflict ? refreshResearch : undefined}
          label="Refresh comparison"
        >
          {mutation.error}
        </ErrorBox>
      )}
    </div>
  );
}

export function ProposalResearch(props: Props) {
  const [open, setOpen] = useState(false);
  const [refresh, setRefresh] = useState(0);
  return (
    <details
      className="research-detail"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>Research this proposal with AI</summary>
      {open && (
        <Results
          key={
            props.actor.id +
            ':' +
            props.proposal.id +
            ':' +
            props.proposal.revision +
            ':' +
            refresh
          }
          {...props}
          refreshResearch={() => setRefresh((previous) => previous + 1)}
        />
      )}
    </details>
  );
}
