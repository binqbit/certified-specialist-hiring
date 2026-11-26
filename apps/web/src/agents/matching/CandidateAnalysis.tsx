import type { Actor } from '../../accounts/model';
import {
  CandidateRecommendation,
  type Candidate,
} from './CandidateRecommendation';
import '../research.css';
import { useQuery, useWrite } from '../../shared/api';
import { ErrorBox, Loading } from '../../shared/ui';

type AnalysisStatus =
  | 'idle'
  | 'pending'
  | 'running'
  | 'completed'
  | 'unavailable'
  | 'failed'
  | 'stale';
interface Analysis {
  status: AnalysisStatus;
  jobId: string | null;
  availableModel: string | null;
  briefRevision: number;
  candidateCount: number;
  assessedCount: number;
  examinedCount?: number;
  emptyReason?:
    | 'noPublishedOffers'
    | 'noSpecialtyMatch'
    | 'noAcceptedQualification'
    | null;
  checkedAt?: string | null;
  model?: string;
  items?: Candidate[];
}

const emptyReasons = {
  noPublishedOffers:
    'There are no published offers from other specialists in this catalogue.',
  noSpecialtyMatch:
    'No published offers match the specialty required by this brief.',
  noAcceptedQualification:
    'No matching offer lists one of the qualifications accepted by this brief.',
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
              {report.examinedCount !== undefined && report.candidateCount > 0 && (
                <p className="muted">
                  Checked {report.examinedCount} of {report.candidateCount} matching{' '}
                  {report.candidateCount === 1 ? 'offer' : 'offers'}.
                  {report.examinedCount < report.candidateCount &&
                    ' Additional offers may fit this brief.'}
                </p>
              )}
              <ol className="research-results">
                {report.items?.map((item) => (
                  <CandidateRecommendation
                    key={item.offerId}
                    item={item}
                    briefId={id}
                    reasons={reasons}
                  />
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
              {report.emptyReason
                ? emptyReasons[report.emptyReason]
                : 'No published offers meet your catalogue filters.'}{' '}
              {report.emptyReason === 'noPublishedOffers' ? (
                <button
                  type="button"
                  className="text-link"
                  onClick={state.reload}
                >
                  Check the catalogue again
                </button>
              ) : (
                <a
                  className="text-link"
                  href={'/briefs/' + encodeURIComponent(id) + '/edit'}
                >
                  Review brief requirements
                </a>
              )}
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
                    brief’s scope, acceptance criteria and evidence about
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
