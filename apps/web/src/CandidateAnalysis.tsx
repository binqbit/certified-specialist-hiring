import type { Actor } from './api';
import { useQuery, useWrite } from './api';
import { ErrorBox, Loading } from './ui';

type AnalysisStatus =
  | 'idle'
  | 'pending'
  | 'running'
  | 'completed'
  | 'unavailable'
  | 'failed'
  | 'stale';
interface Candidate {
  offerId: string;
  offerRevision: number;
  title: string;
  status: 'feasible' | 'alternative' | 'unknown' | 'infeasible';
  references: {
    kind: 'offer' | 'qualification' | 'source' | 'fit';
    label: string;
    url?: string | null;
  }[];
  briefExcerpt?: string | null;
  reasonCodes: string[];
  finalizedBlock?: string | null;
  checkedAt?: string | null;
}
interface Analysis {
  status: AnalysisStatus;
  jobId: string | null;
  availableModel: string | null;
  briefRevision: number;
  candidateCount: number;
  assessedCount: number;
  checkedAt?: string | null;
  model?: string;
  items?: Candidate[];
}

const fitLabels = {
  feasible: 'Meets the checked requirements',
  alternative: 'Alternative within your flexible deadline',
  unknown: 'Checks incomplete',
  infeasible: 'Requirements not met',
};
const processing = (data: Analysis) =>
  data.status === 'pending' || data.status === 'running';

function RunAnalysis({
  actor,
  path,
  revision,
  model,
  refresh,
  retry,
}: {
  actor: Actor;
  path: string;
  revision: number;
  model: string;
  refresh: () => void;
  retry: boolean;
}) {
  const action = useWrite(actor);
  async function start() {
    const queued = await action.write<{ jobId: string }>(path, {
      expectedBriefRevision: revision,
      expectedModel: model,
    });
    if (queued) refresh();
  }
  return (
    <>
      <button
        type="button"
        className="button secondary fit"
        disabled={action.busy || action.conflict}
        onClick={start}
      >
        {action.busy
          ? 'Starting comparison…'
          : retry
            ? 'Search again with AI'
            : 'Search marketplace with AI'}
      </button>
      {action.error && (
        <ErrorBox
          retry={action.conflict ? refresh : undefined}
          label="Refresh comparison"
        >
          {action.error}
        </ErrorBox>
      )}
    </>
  );
}

export function CandidateAnalysis({
  id,
  actor,
  reasons,
}: {
  id: string;
  actor: Actor;
  reasons: Record<string, string>;
}) {
  const path = '/briefs/' + encodeURIComponent(id) + '/matches/analysis';
  const state = useQuery<Analysis>(path, actor.id, processing);
  const report = state.data;
  return (
    <section className="stack compact" aria-label="Private AI comparison">
      <h3>Private AI comparison</h3>
      {state.error ? (
        <ErrorBox retry={state.reload}>{state.error}</ErrorBox>
      ) : !report ? (
        <Loading />
      ) : (
        <>
          {report.status === 'completed' && (
            <>
              {report.checkedAt && (
                <p className="muted">
                  Comparison snapshot ·{' '}
                  <time dateTime={report.checkedAt}>
                    {new Date(report.checkedAt).toLocaleString()}
                  </time>
                  {report.model && ' · ' + report.model}
                </p>
              )}
              <ol className="agent-receipts">
                {report.items?.map((item) => (
                  <li key={item.offerId}>
                    <a
                      className="text-link"
                      href={
                        '/offers/' +
                        encodeURIComponent(item.offerId) +
                        '?brief=' +
                        encodeURIComponent(id)
                      }
                    >
                      {item.title}
                    </a>
                    <p>
                      <strong>{fitLabels[item.status]}</strong> · Offer revision{' '}
                      {item.offerRevision}
                    </p>
                    {item.briefExcerpt && (
                      <p>
                        <strong>From your brief</strong> · “{item.briefExcerpt}”
                      </p>
                    )}
                    {item.references.length > 0 && (
                      <ul aria-label="Evidence for this comparison">
                        {item.references.map((ref, i) => (
                          <li key={i}>
                            {ref.url && /^https:\/\//i.test(ref.url) ? (
                              <a
                                href={ref.url}
                                target="_blank"
                                rel="noreferrer"
                              >
                                {ref.label}
                              </a>
                            ) : (
                              ref.label
                            )}
                          </li>
                        ))}
                      </ul>
                    )}
                    {item.reasonCodes.map((code) => (
                      <p key={code}>{reasons[code] ?? code}</p>
                    ))}
                    {item.finalizedBlock && (
                      <details>
                        <summary>Verification snapshot</summary>
                        <p>
                          Finalized block <code>{item.finalizedBlock}</code>
                        </p>
                        {item.checkedAt && (
                          <small>
                            {new Date(item.checkedAt).toLocaleString()}
                          </small>
                        )}
                      </details>
                    )}
                  </li>
                ))}
              </ol>
            </>
          )}
          {processing(report) ? (
            <p role="status">
              {!report.availableModel
                ? 'Waiting for the AI worker to return. You can still check offers manually.'
                : report.status === 'pending'
                  ? 'Comparison queued.'
                  : 'Comparing these offers with your brief…'}
            </p>
          ) : report.candidateCount === 0 ? (
            <p>
              No published offers meet your catalogue filters.{' '}
              <a
                className="text-link"
                href={'/briefs/' + encodeURIComponent(id) + '/edit'}
              >
                Review brief requirements
              </a>
            </p>
          ) : (
            <>
              {report.status === 'stale' && (
                <p role="status">
                  The brief or offers have changed since the comparison.
                </p>
              )}
              {report.status === 'failed' && (
                <p role="alert">
                  The comparison could not be completed. You can retry or review
                  the checks below.
                </p>
              )}
              {report.status === 'unavailable' && report.availableModel && (
                <p role="status">
                  AI was unavailable during the last comparison. You can run it
                  again.
                </p>
              )}
              {report.availableModel ? (
                <>
                  <p className="muted">
                    {report.candidateCount} published{' '}
                    {report.candidateCount === 1
                      ? 'offer matches'
                      : 'offers match'}{' '}
                    your catalogue filters. Running the search sends your
                    brief’s scope, acceptance criteria and details of
                    {report.assessedCount === 1
                      ? ' one shortlisted offer'
                      : ' up to ' +
                        report.assessedCount +
                        ' shortlisted offers'}{' '}
                    to OpenAI ({report.availableModel}). You choose whom to
                    contact.
                  </p>
                  <RunAnalysis
                    key={report.jobId ?? 'first'}
                    actor={actor}
                    path={path}
                    revision={report.briefRevision}
                    model={report.availableModel}
                    refresh={state.reload}
                    retry={report.status !== 'idle'}
                  />
                </>
              ) : (
                <p className="muted">
                  AI comparison is currently unavailable. You can review the
                  offer checks below.{' '}
                  <button
                    type="button"
                    className="text-link"
                    onClick={state.reload}
                  >
                    Check availability
                  </button>
                </p>
              )}
            </>
          )}
        </>
      )}
    </section>
  );
}
