import { ArrowRight } from 'lucide-react';
import { ccd, dateLabel } from '../../shared/format';
import { EvidenceList, type ResearchSource } from '../../evidence/EvidenceList';

const fitLabels = {
  feasible: 'Meets the checked requirements',
  alternative: 'Alternative within your flexible deadline',
  unknown: 'Checks incomplete',
  infeasible: 'Requirements not met',
};

const recommendations = {
  considerInvitation: 'Consider inviting this specialist',
  discussAlternative: 'Discuss an alternative date',
  verifyBeforeInviting: 'Verify the open questions before inviting',
  requirementsNotMet: 'Look for another match under these requirements',
  clarifyFit: 'Ask how their experience fits the task',
};

export interface Candidate {
  offerId: string;
  offerRevision: number;
  title: string;
  status: keyof typeof fitLabels;
  recommendation?: keyof typeof recommendations;
  references: ResearchSource[];
  alignments?: { briefExcerpt: string; reference: ResearchSource }[];
  unansweredBriefPoints?: string[];
  experienceEvidence?: ResearchSource[];
  briefExcerpt?: string | null;
  reasonCodes: string[];
  blockers?: string[];
  unknowns?: string[];
  holderProof?: string;
  estimate?: { deadline: string; priceMicroCcd: number | null } | null;
  alternative?: {
    deadline: string;
    priceMicroCcd: number | null;
    needsDeadlineChange: boolean;
  } | null;
  finalizedBlock?: string | null;
  checkedAt?: string | null;
}

export function CandidateRecommendation({
  item,
  briefId,
  reasons,
}: {
  item: Candidate;
  briefId: string;
  reasons: Record<string, string>;
}) {
  const paired = item.alignments ?? [];
  const sameSource = (a: ResearchSource, b: ResearchSource) =>
    a.label === b.label && a.url === b.url;
  const unpairedRefs = item.references.filter(
    (ref) => !paired.some((match) => sameSource(ref, match.reference)),
  );
  const additional = (item.experienceEvidence ?? []).filter(
    (source) => !item.references.some((ref) => sameSource(ref, source)),
  );
  const reasonLabel = (code: string) =>
    ({
      taskRelevanceUnestablished:
        'The available evidence does not establish a specific fit with this brief.',
      experienceNotSupplied:
        'The specialist has not supplied evidence describing their role and contribution.',
      ...reasons,
    })[code] ?? code;
  return (
    <li className="candidate-result">
      <h4>
        <a
          className="research-source-link"
          href={
            '/offers/' +
            encodeURIComponent(item.offerId) +
            '?brief=' +
            encodeURIComponent(briefId)
          }
        >
          {item.title} <ArrowRight size={15} aria-hidden="true" />
        </a>
      </h4>
      {item.recommendation && (
        <p className="research-recommendation">
          {recommendations[item.recommendation]}
        </p>
      )}
      <p className="research-meta">
        {fitLabels[item.status]} · Offer revision {item.offerRevision}
      </p>
      {item.estimate?.priceMicroCcd != null && (
        <p>
          Estimated work price · {ccd(item.estimate.priceMicroCcd)} CCD for{' '}
          {dateLabel(item.estimate.deadline)}
        </p>
      )}
      {item.alternative && (
        <p>
          {item.alternative.needsDeadlineChange
            ? 'Alternative requiring a deadline change'
            : 'Alternative within your date range'}{' '}
          · {dateLabel(item.alternative.deadline)}
          {item.alternative.priceMicroCcd != null && (
            <> · {ccd(item.alternative.priceMicroCcd)} CCD</>
          )}
        </p>
      )}
      {paired.length > 0 && (
        <section className="fit-alignments">
          <h5>How the evidence fits your brief</h5>
          {paired.map((match, i) => (
            <div className="fit-alignment" key={i}>
              <blockquote>“{match.briefExcerpt}”</blockquote>
              <EvidenceList
                label="Supporting source"
                sources={[match.reference]}
              />
            </div>
          ))}
        </section>
      )}
      {!paired.length && item.briefExcerpt && (
        <blockquote>
          <strong>From your brief</strong> · “{item.briefExcerpt}”
        </blockquote>
      )}
      {unpairedRefs.length > 0 && (
        <EvidenceList
          label="Evidence for this comparison"
          sources={unpairedRefs}
        />
      )}
      {additional.length > 0 && (
        <details className="research-disclosure">
          <summary>More experience sources ({additional.length})</summary>
          <EvidenceList
            label="Additional experience sources"
            sources={additional}
          />
        </details>
      )}
      {item.blockers !== undefined || item.unknowns !== undefined ? (
        <div className="research-checks">
          {[
            { title: 'Blocking requirements', codes: item.blockers },
            { title: 'Still to verify', codes: item.unknowns },
          ].map(
            ({ title, codes }) =>
              codes &&
              codes.length > 0 && (
                <section key={title}>
                  <h5>{title}</h5>
                  <ul>
                    {codes.map((code) => (
                      <li key={code}>{reasonLabel(code)}</li>
                    ))}
                  </ul>
                </section>
              ),
          )}
        </div>
      ) : (
        item.reasonCodes.map((code) => <p key={code}>{reasonLabel(code)}</p>)
      )}
      {!!item.unansweredBriefPoints?.length && (
        <section className="fit-alignments">
          <h5>Ask for evidence on these brief requirements</h5>
          <ul>
            {item.unansweredBriefPoints.map((point) => (
              <li key={point}>{point}</li>
            ))}
          </ul>
        </section>
      )}
      {item.holderProof === 'presentationRequiredAtBooking' && (
        <p className="research-meta">
          The specialist presents their credential when confirming a booking.
        </p>
      )}
      {item.finalizedBlock && (
        <details className="research-disclosure">
          <summary>Verification snapshot</summary>
          <p>
            Finalized block <code>{item.finalizedBlock}</code>
          </p>
          {item.checkedAt && (
            <time dateTime={item.checkedAt}>
              {new Date(item.checkedAt).toLocaleString()}
            </time>
          )}
        </details>
      )}
    </li>
  );
}
