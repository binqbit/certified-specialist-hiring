import { ExternalLink } from 'lucide-react';
import { dateLabel } from '../shared/format';
import type { EvidenceSource, GitHubObservation, WebpageObservation } from './model';
import './evidence.css';
import { safeSource } from './source-url';

export interface ResearchSource {
  label: string;
  url?: string | null;
  observedOn?: string | null;
  github?: GitHubObservation | null;
  webpage?: WebpageObservation | null;
  role?: string | null;
  contribution?: string | null;
  issuer?: string | null;
  scope?: string | null;
  excerpt?: string | null;
  provenance?:
    | 'offeredScope'
    | 'offerDeclaration'
    | 'specialistSource'
    | 'registryCheck'
    | 'marketplaceEstimate'
    | 'clientSource'
    | 'participantSource';
}

const provenanceLabels = {
  offeredScope: 'Scope offered by the specialist',
  offerDeclaration: 'Specialist declaration',
  specialistSource: 'Source supplied by specialist',
  clientSource: 'Source shared by client',
  participantSource: 'Source shared in the conversation',
  registryCheck: 'Issuer registry check',
  marketplaceEstimate: 'Marketplace estimate',
};

export type ProposalSourceKind = 'brief' | 'offer' | 'portfolio' | 'qualification' | 'clarification';

const proposalOrigins = {
  brief: 'clientSource',
  offer: 'offeredScope',
  portfolio: 'specialistSource',
  qualification: 'offerDeclaration',
  clarification: 'participantSource',
} as const;

export function proposalSourceProvenance(source: {
  kind: ProposalSourceKind;
  suppliedBy?: 'client' | 'specialist';
}): ResearchSource['provenance'] {
  if (source.kind === 'clarification' && source.suppliedBy) {
    return source.suppliedBy === 'client' ? 'clientSource' : 'specialistSource';
  }
  return proposalOrigins[source.kind];
}

export function SourceObservation({ github }: { github: GitHubObservation }) {
  return (
    <div className="source-observation">
      <strong>
        GitHub record · {github.repository}
        {github.kind === 'pullRequest' && ' #' + github.pullRequest}
      </strong>
      {github.kind === 'pullRequest' ? (
        <span>
          {github.title}
          {github.author && ' · @' + github.author}
          {github.mergedAt
            ? ' · Merged ' + new Date(github.mergedAt).toLocaleDateString()
            : github.state &&
              (github.state === 'open' ? ' · Open' : ' · Closed')}
        </span>
      ) : (
        github.language && <span>Repository language · {github.language}</span>
      )}
      <span>
        Checked{' '}
        <time dateTime={github.checkedAt}>
          {new Date(github.checkedAt).toLocaleString()}
        </time>{' '}
        · Attribution of this work to the marketplace participant requires
        separate evidence.
      </span>
    </div>
  );
}

export function CheckedPage({ page }: { page: WebpageObservation }) {
  const href = safeSource(page.finalUrl);
  return (
    <div className="source-observation">
      <strong>Public page · {page.title || 'Untitled page'}</strong>
      <span>
        Retrieved{' '}
        <time dateTime={page.observedAt}>
          {new Date(page.observedAt).toLocaleString()}
        </time>
      </span>
      {href && (
        <a
          className="research-source-link"
          href={href}
          target="_blank"
          rel="noreferrer"
        >
          {href} <ExternalLink size={13} aria-hidden="true" />
        </a>
      )}
      <blockquote className="source-excerpt">
        <span className="research-meta">Excerpt retrieved from the page</span>
        {page.excerpt}
      </blockquote>
    </div>
  );
}

export function EvidenceList({
  sources,
  label,
}: {
  sources: ResearchSource[];
  label: string;
}) {
  return (
    <ul className="research-sources" aria-label={label}>
      {sources.map((source, i) => {
        const href = safeSource(source.url);
        const provenance =
          source.provenance && provenanceLabels[source.provenance];
        return (
          <li key={i}>
            {href ? (
              <a
                className="research-source-link"
                href={href}
                target="_blank"
                rel="noreferrer"
              >
                {source.label} <ExternalLink size={13} aria-hidden="true" />
              </a>
            ) : (
              <span>{source.label}</span>
            )}
            {(provenance || source.observedOn) && (
              <small className="research-meta">
                {provenance}
                {source.observedOn && (
                  <>
                    {' '}
                    {provenance && '· '}Recorded{' '}
                    <time dateTime={source.observedOn}>
                      {dateLabel(source.observedOn)}
                    </time>
                  </>
                )}
              </small>
            )}
            {source.role && (
              <p>
                <strong>Role</strong> · {source.role}
              </p>
            )}
            {source.issuer && <p>Listed issuer · {source.issuer}</p>}
            {source.scope && <p>{source.scope}</p>}
            {source.contribution && <p>{source.contribution}</p>}
            {source.excerpt && (
              <blockquote className="source-excerpt">
                <span className="research-meta">
                  Excerpt supplied by the participant
                </span>
                {source.excerpt}
              </blockquote>
            )}
            {source.github && <SourceObservation github={source.github} />}
            {source.webpage && <CheckedPage page={source.webpage} />}
          </li>
        );
      })}
    </ul>
  );
}

export function ProjectSources({ sources }: { sources?: EvidenceSource[] }) {
  if (!sources?.length) return null;
  return (
    <section>
      <h3>Project sources</h3>
      <EvidenceList
        label="Project sources"
        sources={sources.map((source) => ({
          ...source,
          label: source.title,
          provenance: 'clientSource',
        }))}
      />
    </section>
  );
}
