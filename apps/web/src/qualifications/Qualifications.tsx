import { ArrowRight, BookOpen } from 'lucide-react';
import type { Offer } from '../marketplace/model';
import type { Qualification } from './model';

export function ClaimList({ claims }: { claims: Qualification[] }) {
  return (
    <ul className="credential-list">
      {claims.map((q, i) => (
        <li key={i}>
          <div>
            <strong>{q.title}</strong>
            <span>{q.issuer}</span>
            {q.policyId && (
              <span className="policy-id">Policy {q.policyId}</span>
            )}
          </div>
          {/^https:\/\//i.test(q.url) && (
            <a
              className="text-link"
              href={q.url}
              target="_blank"
              rel="noreferrer"
            >
              View source <span aria-hidden="true">↗</span>
              <span className="sr-only">
                {' '}
                for {q.title}, opens in a new tab
              </span>
            </a>
          )}
        </li>
      ))}
    </ul>
  );
}
export function Qualifications({ offer }: { offer: Offer }) {
  return (
    <section className="service-qualifications">
      <h2>Qualifications</h2>
      {offer.qualifications.length ? (
        <>
          <p>Listed by the specialist. Check each qualification with its issuer.</p>
          <ClaimList claims={offer.qualifications} />
        </>
      ) : (
        <p>No qualifications listed.</p>
      )}
      <a className="service-guide-link" href="/guide">
        <BookOpen size={15} />
        Qualification guide
        <ArrowRight size={14} />
      </a>
    </section>
  );
}
