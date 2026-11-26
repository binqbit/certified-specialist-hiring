import { Check, FilePlus2 } from 'lucide-react';
import { accountPath, walletAddress } from '../accounts/account-links';
import { Avatar } from '../accounts/Avatar';
import type { Actor } from '../accounts/model';
import { EvidenceList } from '../evidence/EvidenceList';
import { Qualifications } from '../qualifications/Qualifications';
import { PortfolioPanel } from '../qualifications/portfolio';
import { useQuery } from '../shared/api';
import { ccd } from '../shared/format';
import { Back, ErrorBox, GoLink, Loading } from '../shared/ui';
import { Specialty } from './labels';
import type { Offer } from './model';
import './service-detail.css';

export default function OfferDetail({
  id,
  actor,
  requireSignIn,
  params,
}: {
  id: string;
  actor: Actor | null;
  requireSignIn?: (path: string) => void;
  params: URLSearchParams;
}) {
  const directoryParams = new URLSearchParams(params);
  if (!actor) directoryParams.delete('brief');
  const directoryPath =
    '/' + (directoryParams.size ? '?' + directoryParams.toString() : '');
  const query = directoryParams.size ? '?' + directoryParams.toString() : '';
  const q = useQuery<Offer>('/offers/' + id, actor?.id);
  if (q.error)
    return (
      <>
        <Back to={directoryPath}>Directory</Back>
        <ErrorBox retry={q.reload}>{q.error}</ErrorBox>
      </>
    );
  if (!q.data) return <Loading />;
  const o = q.data;
  const own = o.ownerId === actor?.id;
  const account = walletAddress(o.ownerId);
  return (
    <>
      <Back to={directoryPath}>Directory</Back>
      <article className="service-sheet" aria-labelledby="service-title">
        <header className="service-masthead">
          <div className="service-identity">
            <div className="service-context">
              <Specialty value={o.specialty} />
              <span>Offer revision {o.revision}</span>
            </div>
            <h1 id="service-title">{o.title}</h1>
            <div className="service-specialist">
              <Avatar
                name={o.ownerName}
                src={own ? actor.avatarUrl : o.ownerAvatarUrl}
              />
              <div>
                <strong>
                  {account ? (
                    <a className="participant-link" href={accountPath(account)}>{o.ownerName}</a>
                  ) : o.ownerName}
                </strong>
                {o.ownerId.startsWith('local:') && <small>Local account</small>}
              </div>
            </div>
          </div>
          <section className="service-terms" aria-labelledby="service-terms-title">
            <h2 id="service-terms-title">Service terms</h2>
            <p className="service-rate">
              <strong>{ccd(o.hourlyRateMicroCcd)} CCD</strong> per hour
            </p>
            <p className="service-quote-note">
              The specialist quotes a fixed price after reviewing your brief.
            </p>
            {!!o.deadlineRates?.length && (
              <details>
                <summary>Rates by deadline</summary>
                <ul>{o.deadlineRates.map(r => (
                  <li key={r.withinDays}>Due within {r.withinDays} days · {r.multiplierBps / 100}% of the hourly rate</li>
                ))}</ul>
              </details>
            )}
            <div className="service-action">
              {own ? (
                <GoLink to={'/offers/' + id + '/edit'}>Edit offer</GoLink>
              ) : o.published && requireSignIn ? (
                <button
                  className="button primary"
                  onClick={() => requireSignIn('/share/' + id + query)}
                >
                  <FilePlus2 size={16} />
                  Share a brief
                </button>
              ) : (
                <p>{o.published ? 'This workspace is open for browsing only.' : 'Unpublished'}</p>
              )}
              {own && o.published && (
                <span className="quiet">
                  <Check size={14} />
                  Published in directory
                </span>
              )}
            </div>
          </section>
        </header>
        <div className="service-information">
          <section className="service-overview">
            <h2>Service overview</h2>
            <p className="prose">{o.description}</p>
            {!!o.evidence?.length && <section>
              <h3>Portfolio and experience</h3>
              <EvidenceList label="Specialist’s sources" sources={o.evidence.map(item => ({
                ...item, label: item.title, provenance: 'specialistSource',
              }))} />
            </section>}
          </section>
          <Qualifications offer={o} />
        </div>
        {account && <PortfolioPanel account={account} />}
      </article>
    </>
  );
}
