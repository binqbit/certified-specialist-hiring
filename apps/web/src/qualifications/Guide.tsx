import { useState } from 'react';
import { ArrowUpRight, BookOpen, ChevronDown } from 'lucide-react';
import type { Catalogue } from './model';
import { useQuery } from '../shared/api';
import { ErrorBox, Loading } from '../shared/ui';

export function ProgrammeLinks() {
  const catalogue = useQuery<Catalogue>('/qualifications/recommendations');
  if (catalogue.error)
    return <ErrorBox retry={catalogue.reload}>{catalogue.error}</ErrorBox>;
  if (!catalogue.data) return <Loading />;
  return (
    <div className="catalogue-groups">
      {catalogue.data.specialties.map((s) => (
        <section key={s.id}>
          <h3>{s.title}</h3>
          <ul className="programme-list">
            {s.recommendations.map((p) => (
              <li key={p.programmeId}>
                <h4>{p.title}</h4>
                <p className="programme-issuer">
                  {p.issuer} <code>{p.programmeId}</code>
                </p>
                <p>{p.rationale}</p>
                <div className="inline-links">
                  <a href={p.sourceUrl} target="_blank" rel="noreferrer">
                    Programme <ArrowUpRight size={14} />
                  </a>
                  <a
                    href={p.verificationUrl}
                    target="_blank"
                    rel="noreferrer"
                  >
                    Issuer verification <ArrowUpRight size={14} />
                  </a>
                </div>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
export function ProgrammePanel() {
  const [open, setOpen] = useState(false);
  return (
    <section className="programme-panel">
      <button
        className="disclosure"
        type="button"
        aria-expanded={open}
        aria-controls="programmes"
        onClick={() => setOpen(!open)}
      >
        <BookOpen size={21} />
        <span>
          <strong>Qualification guide</strong>
          <small>
            Explore recommended programmes and issuer verification resources.
          </small>
        </span>
        <ChevronDown size={18} className={open ? 'rotate' : ''} />
      </button>
      {open && (
        <div className="disclosed" id="programmes">
          <p className="muted">
            These recommendations describe programmes. A specialist’s listing is
            a separate claim.
          </p>
          <ProgrammeLinks />
        </div>
      )}
    </section>
  );
}
